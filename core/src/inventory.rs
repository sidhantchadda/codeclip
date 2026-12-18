use anyhow::{Context, Result, bail};
use ignore::{DirEntry, WalkBuilder};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

const HARD_EXCLUDED_DIRS: &[&str] = &[
    ".git",
    "node_modules",
    "target",
    "dist",
    "build",
    "coverage",
    ".venv",
    "venv",
    "vendor",
    ".next",
    ".cache",
    ".codeclip",
    "codeclip-output",
    ".aws",
    ".ssh",
    ".gnupg",
    "__pycache__",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RepositoryInventory {
    pub root: PathBuf,
    pub revision: Option<String>,
    pub files: Vec<FileRecord>,
    pub languages: BTreeMap<String, LanguageStats>,
    pub total_source_lines: u64,
    pub total_source_bytes: u64,
    pub skipped_large_files: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileRecord {
    pub path: PathBuf,
    pub category: FileCategory,
    pub language: Option<String>,
    pub bytes: u64,
    pub lines: u64,
    pub importance_score: i32,
    pub importance_reasons: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileCategory {
    Source,
    Test,
    Manifest,
    Documentation,
    Configuration,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LanguageStats {
    pub files: u64,
    pub lines: u64,
    pub bytes: u64,
}

#[derive(Debug, Clone)]
pub struct SourceDocument {
    pub start_line: usize,
    pub path: PathBuf,
    pub content: String,
}

pub fn build_inventory(repository: &Path) -> Result<RepositoryInventory> {
    build_inventory_for_paths(repository, None)
}

pub(crate) fn build_inventory_for_paths(
    repository: &Path,
    tracked: Option<&std::collections::HashSet<PathBuf>>,
) -> Result<RepositoryInventory> {
    let root = repository
        .canonicalize()
        .with_context(|| format!("repository does not exist: {}", repository.display()))?;
    if !root.is_dir() {
        bail!("repository path is not a directory: {}", root.display());
    }

    let revision = git_revision(&root);
    let mut files = Vec::new();
    let mut languages: BTreeMap<String, LanguageStats> = BTreeMap::new();
    let mut total_source_lines = 0u64;
    let mut total_source_bytes = 0u64;
    let mut skipped_large_files = 0usize;

    let walker = WalkBuilder::new(&root)
        .hidden(false)
        .git_ignore(true)
        .git_global(true)
        .git_exclude(true)
        .filter_entry(|entry| !is_hard_excluded(entry))
        .build();

    for entry in walker {
        let entry = entry.context("failed while walking repository")?;
        if !entry.file_type().is_some_and(|kind| kind.is_file()) {
            continue;
        }
        let absolute = entry.path();
        let relative = absolute
            .strip_prefix(&root)
            .context("walked path escaped repository root")?
            .to_path_buf();
        if tracked.is_some_and(|paths| !paths.contains(&relative))
            || !safe_relative_path(&relative)
            || is_sensitive_or_generated(&relative)
        {
            continue;
        }
        let metadata = entry.metadata().context("failed to read file metadata")?;
        let bytes = metadata.len();
        if bytes > 1_000_000 {
            skipped_large_files += 1;
            continue;
        }
        let Some((category, language)) = classify(&relative) else {
            continue;
        };
        let lines = count_lines(absolute).unwrap_or(0);
        let (importance_score, importance_reasons) = score_file(&relative, category, bytes);
        if matches!(category, FileCategory::Source | FileCategory::Test) {
            total_source_lines += lines;
            total_source_bytes += bytes;
        }
        if let Some(language) = &language {
            let stats = languages.entry(language.clone()).or_default();
            stats.files += 1;
            stats.lines += lines;
            stats.bytes += bytes;
        }
        files.push(FileRecord {
            path: relative,
            category,
            language,
            bytes,
            lines,
            importance_score,
            importance_reasons,
        });
    }

    files.sort_by(|left, right| {
        right
            .importance_score
            .cmp(&left.importance_score)
            .then(left.path.cmp(&right.path))
    });

    Ok(RepositoryInventory {
        root,
        revision,
        files,
        languages,
        total_source_lines,
        total_source_bytes,
        skipped_large_files,
    })
}

pub fn read_documents(
    inventory: &RepositoryInventory,
    candidates: impl IntoIterator<Item = PathBuf>,
    max_files: usize,
    max_bytes: usize,
) -> Vec<SourceDocument> {
    let mut documents = Vec::new();
    let mut bytes_read = 0usize;
    for relative in candidates.into_iter().take(max_files) {
        if !safe_relative_path(&relative)
            || is_sensitive_or_generated(&relative)
            || !inventory.files.iter().any(|file| file.path == relative)
        {
            continue;
        }
        let absolute = inventory.root.join(&relative);
        let Ok(canonical) = absolute.canonicalize() else {
            continue;
        };
        if !canonical.starts_with(&inventory.root) || is_sensitive_or_generated(&canonical) {
            continue;
        }
        let Ok(content) = fs::read_to_string(&canonical) else {
            continue;
        };
        if bytes_read + content.len() > max_bytes {
            continue;
        }
        bytes_read += content.len();
        documents.push(SourceDocument {
            start_line: 1,
            path: relative,
            content,
        });
    }
    documents
}

/// Read a fair share of each requested file, selecting relevant line windows when a
/// whole file cannot fit. Every excerpt keeps original line coordinates for citations.
pub fn read_targeted_documents(
    inventory: &RepositoryInventory,
    paths: Vec<PathBuf>,
    query: &str,
    max_files: usize,
    max_bytes: usize,
) -> Vec<SourceDocument> {
    let paths: Vec<_> = paths.into_iter().take(max_files).collect();
    let mut remaining = max_bytes;
    let mut result = Vec::new();
    let terms: Vec<_> = query
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|s| s.len() >= 4)
        .map(str::to_ascii_lowercase)
        .collect();
    for (index, path) in paths.iter().enumerate() {
        let budget = remaining / (paths.len() - index);
        // Reuse the normal reader's inventory, credential and symlink checks.
        let mut full = read_documents(inventory, [path.clone()], 1, 1_000_000);
        let Some(document) = full.pop() else { continue };
        if document.content.len() <= budget {
            remaining -= document.content.len();
            result.push(document);
            continue;
        }
        let lines: Vec<_> = document.content.split_inclusive('\n').collect();
        let mut windows: Vec<_> = lines
            .chunks(100)
            .enumerate()
            .map(|(i, chunk)| {
                let text = chunk.concat();
                let lower = text.to_ascii_lowercase();
                let score: usize = terms
                    .iter()
                    .map(|term| {
                        let definition = lower.lines().any(|line| {
                            line.starts_with(&format!("{term}("))
                                || line.starts_with(&format!("fn {term}("))
                                || line.starts_with(&format!("def {term}("))
                                || line.starts_with(&format!("function {term}("))
                        });
                        usize::from(definition) * 10_000
                            + lower.matches(term).count() * if term.contains('_') { 10 } else { 1 }
                    })
                    .sum();
                (score, i * 100 + 1, text)
            })
            .collect();
        windows.sort_by_key(|(score, start, _)| (std::cmp::Reverse(*score), *start));
        let mut used = 0;
        for (_, start_line, content) in windows {
            if used + content.len() > budget {
                continue;
            }
            used += content.len();
            result.push(SourceDocument {
                path: path.clone(),
                start_line,
                content,
            });
        }
        remaining -= used;
    }
    // Join adjacent windows so citations can span a continuous supplied range.
    result.sort_by(|a, b| a.path.cmp(&b.path).then(a.start_line.cmp(&b.start_line)));
    let mut merged: Vec<SourceDocument> = Vec::new();
    for document in result {
        if let Some(previous) = merged.last_mut() {
            if previous.path == document.path
                && previous.start_line + previous.content.lines().count() == document.start_line
            {
                previous.content.push_str(&document.content);
                continue;
            }
        }
        merged.push(document);
    }
    merged
}

pub fn line_numbered(document: &SourceDocument) -> String {
    document
        .content
        .lines()
        .enumerate()
        .map(|(index, line)| format!("{:>5} | {line}", index + document.start_line))
        .collect::<Vec<_>>()
        .join("\n")
}

fn is_hard_excluded(entry: &DirEntry) -> bool {
    if entry.depth() == 0 || !entry.file_type().is_some_and(|kind| kind.is_dir()) {
        return false;
    }
    let name = entry.file_name().to_string_lossy();
    let path = entry.path();
    HARD_EXCLUDED_DIRS
        .iter()
        .any(|excluded| name.eq_ignore_ascii_case(excluded))
        || path.join("cloud-run.json").is_file()
        || (path.join("report.context.json").is_file() && path.join("inventory.json").is_file())
}

fn safe_relative_path(path: &Path) -> bool {
    !path.is_absolute()
        && path
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
}

fn is_sensitive_or_generated(path: &Path) -> bool {
    let name = path
        .file_name()
        .map(|value| value.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    matches!(
        name.as_str(),
        ".env"
            | ".env.local"
            | ".env.production"
            | "credentials.json"
            | "secrets.json"
            | "secrets.yaml"
            | "secrets.yml"
            | "id_rsa"
            | "id_ed25519"
    ) || name.starts_with(".env.")
        || name.ends_with(".pem")
        || name.ends_with(".key")
        || name.contains(".min.")
        || name.ends_with(".generated.rs")
        || name.ends_with(".generated.ts")
        || name.ends_with(".generated.js")
}

fn count_lines(path: &Path) -> Result<u64> {
    let bytes = fs::read(path)?;
    if bytes.iter().take(8_192).any(|byte| *byte == 0) {
        return Ok(0);
    }
    Ok(bytes.iter().filter(|byte| **byte == b'\n').count() as u64 + u64::from(!bytes.is_empty()))
}

fn classify(path: &Path) -> Option<(FileCategory, Option<String>)> {
    let name = path.file_name()?.to_string_lossy().to_ascii_lowercase();
    if is_manifest(&name) {
        return Some((FileCategory::Manifest, None));
    }
    if name.starts_with("readme.")
        || matches!(
            name.as_str(),
            "readme" | "readme.md" | "architecture.md" | "contributing.md"
        )
    {
        return Some((FileCategory::Documentation, None));
    }
    let extension = path.extension()?.to_string_lossy().to_ascii_lowercase();
    if matches!(extension.as_str(), "md" | "mdx" | "rst" | "sgml" | "sgm") {
        return Some((FileCategory::Documentation, None));
    }
    if matches!(
        extension.as_str(),
        "toml" | "yaml" | "yml" | "json" | "ini" | "env" | "xml"
    ) {
        return Some((FileCategory::Configuration, None));
    }
    let language = language_for_extension(&extension)?;
    let lower = path.to_string_lossy().to_ascii_lowercase();
    let category = if lower.contains("/test/")
        || lower.contains("/tests/")
        || lower.contains(".test.")
        || lower.contains(".spec.")
        || lower.contains("_test.")
    {
        FileCategory::Test
    } else {
        FileCategory::Source
    };
    Some((category, Some(language.to_string())))
}

fn language_for_extension(extension: &str) -> Option<&'static str> {
    Some(match extension {
        "rs" => "Rust",
        "html" | "htm" => "HTML",
        "ts" | "tsx" => "TypeScript",
        "js" | "jsx" | "mjs" | "cjs" => "JavaScript",
        "py" => "Python",
        "go" => "Go",
        "java" => "Java",
        "kt" | "kts" => "Kotlin",
        "rb" => "Ruby",
        "php" => "PHP",
        "swift" => "Swift",
        "c" | "h" => "C",
        "cc" | "cpp" | "cxx" | "hpp" => "C++",
        "cs" => "C#",
        "ex" | "exs" => "Elixir",
        "scala" => "Scala",
        "sh" | "bash" | "zsh" => "Shell",
        _ => return None,
    })
}

fn is_manifest(name: &str) -> bool {
    matches!(
        name,
        "cargo.toml"
            | "package.json"
            | "pyproject.toml"
            | "go.mod"
            | "pom.xml"
            | "build.gradle"
            | "settings.gradle"
            | "gemfile"
            | "mix.exs"
            | "dockerfile"
            | "compose.yaml"
            | "docker-compose.yml"
    )
}

fn score_file(path: &Path, category: FileCategory, bytes: u64) -> (i32, Vec<String>) {
    let lower = path.to_string_lossy().to_ascii_lowercase();
    let name = path
        .file_name()
        .map(|value| value.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let mut score = match category {
        FileCategory::Manifest => 90,
        FileCategory::Documentation => 55,
        FileCategory::Source => 35,
        FileCategory::Test => 15,
        FileCategory::Configuration => 20,
    };
    let mut reasons = Vec::new();
    if is_manifest(&name) {
        reasons.push("package or runtime manifest".to_string());
    }
    if matches!(
        name.as_str(),
        "main.rs"
            | "lib.rs"
            | "main.py"
            | "app.py"
            | "index.ts"
            | "index.js"
            | "server.ts"
            | "server.js"
    ) {
        score += 45;
        reasons.push("likely entrypoint".to_string());
    }
    for signal in [
        "route",
        "handler",
        "service",
        "domain",
        "model",
        "worker",
        "job",
        "repository",
        "store",
        "engine",
        "runtime",
        "compiler",
        "scheduler",
    ] {
        if lower.contains(signal) {
            score += 8;
            reasons.push(format!("architectural signal: {signal}"));
            break;
        }
    }
    if lower.contains("integration") || lower.contains("e2e") {
        score += 10;
        reasons.push("behavioral integration coverage".to_string());
    }
    if bytes < 80 {
        score -= 20;
    }
    if bytes > 300_000 {
        score -= 25;
        reasons.push("large file; expensive to inspect".to_string());
    }
    (score, reasons)
}

fn git_revision(root: &Path) -> Option<String> {
    let output = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(root)
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn archived_run_sources_never_enter_the_evidence_inventory() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        for dir in [
            "src",
            "runs/live",
            "old-demo/source/src",
            "custom-run/source",
            "codeclip-output/test",
        ] {
            fs::create_dir_all(root.join(dir)).unwrap();
            fs::write(root.join(dir).join("story.rs"), dir).unwrap();
        }
        for marker in [
            "custom-run/cloud-run.json",
            "old-demo/report.context.json",
            "old-demo/inventory.json",
        ] {
            fs::write(root.join(marker), "{}").unwrap();
        }
        let inventory = build_inventory(root).unwrap();
        let mut paths: Vec<_> = inventory
            .files
            .iter()
            .map(|file| file.path.as_path())
            .collect();
        paths.sort();
        assert_eq!(
            paths,
            [Path::new("runs/live/story.rs"), Path::new("src/story.rs")]
        );
        assert!(
            read_documents(
                &inventory,
                [PathBuf::from("old-demo/source/src/story.rs")],
                1,
                1024
            )
            .is_empty()
        );
    }

    #[test]
    fn includes_html_pages_as_citable_source() {
        let temp = tempfile::tempdir().unwrap();
        fs::write(temp.path().join("pricing.html"), "<li>PR videos</li>").unwrap();
        let inventory = build_inventory(temp.path()).unwrap();
        let page = &inventory.files[0];
        assert_eq!(page.category, FileCategory::Source);
        let docs = read_documents(&inventory, [page.path.clone()], 1, 1024);
        assert_eq!(docs[0].content, "<li>PR videos</li>");
    }

    #[test]
    fn discovers_special_readmes_and_sgml() {
        let temp = tempfile::tempdir().unwrap();
        for name in ["README.tuplock", "mvcc.sgml"] {
            fs::write(temp.path().join(name), "tuple locking").unwrap();
        }
        let inventory = build_inventory(temp.path()).unwrap();
        assert_eq!(inventory.files.len(), 2);
        assert!(
            inventory
                .files
                .iter()
                .all(|f| f.category == FileCategory::Documentation)
        );
    }

    #[test]
    fn targeted_reads_find_late_symbols_without_starving_other_files() {
        let temp = tempfile::tempdir().unwrap();
        let mut content = "// unrelated padding to make a large source file\n".repeat(8000);
        content.push_str("void heap_lock_tuple() { /* lock the row */ }\n");
        fs::write(temp.path().join("heap.c"), content).unwrap();
        fs::write(temp.path().join("README.tuplock"), "row locking design\n").unwrap();
        let inventory = build_inventory(temp.path()).unwrap();
        let docs = read_targeted_documents(
            &inventory,
            vec!["heap.c".into(), "README.tuplock".into()],
            "heap_lock_tuple",
            2,
            10000,
        );
        assert!(docs.iter().map(|d| d.content.len()).sum::<usize>() <= 10000);
        let symbol = docs
            .iter()
            .find(|d| d.content.contains("void heap_lock_tuple"))
            .unwrap();
        assert_eq!(symbol.start_line, 8001);
        assert!(line_numbered(symbol).contains("8001 | void heap_lock_tuple"));
        assert!(docs.iter().any(|d| d.path == Path::new("README.tuplock")));
        assert!(
            read_targeted_documents(&inventory, vec!["heap.c".into()], "lock", 1, 0).is_empty()
        );
    }

    #[test]
    fn credentials_are_excluded_without_gitignore_and_cannot_be_requested_directly() {
        let temp = tempfile::tempdir().unwrap();
        for directory in [".codeclip", ".aws", ".ssh"] {
            fs::create_dir(temp.path().join(directory)).unwrap();
            fs::write(temp.path().join(directory).join("session.json"), "secret").unwrap();
        }
        fs::write(temp.path().join(".env.staging"), "secret").unwrap();
        fs::write(temp.path().join("main.rs"), "fn main() {}\n").unwrap();
        let inventory = build_inventory(temp.path()).unwrap();
        assert_eq!(inventory.files.len(), 1);
        let docs = read_documents(
            &inventory,
            [
                ".env.staging",
                ".codeclip/session.json",
                ".aws/session.json",
                "main.rs",
            ]
            .map(PathBuf::from),
            10,
            10000,
        );
        assert_eq!(docs.len(), 1);
        assert_eq!(docs[0].path, Path::new("main.rs"));
    }

    #[test]
    fn inventory_ignores_dependencies_and_prioritizes_entrypoints() {
        let temp = tempfile::tempdir().unwrap();
        fs::create_dir_all(temp.path().join("src")).unwrap();
        fs::create_dir_all(temp.path().join("node_modules/pkg")).unwrap();
        fs::write(temp.path().join("Cargo.toml"), "[package]\nname='demo'\n").unwrap();
        fs::write(temp.path().join("src/main.rs"), "fn main() {}\n").unwrap();
        fs::write(temp.path().join("src/helper.rs"), "fn helper() {}\n").unwrap();
        fs::write(
            temp.path().join("node_modules/pkg/index.js"),
            "ignored();\n",
        )
        .unwrap();

        let inventory = build_inventory(temp.path()).unwrap();
        assert!(
            inventory
                .files
                .iter()
                .all(|file| !file.path.starts_with("node_modules"))
        );
        let main = inventory
            .files
            .iter()
            .find(|file| file.path == Path::new("src/main.rs"))
            .unwrap();
        let helper = inventory
            .files
            .iter()
            .find(|file| file.path == Path::new("src/helper.rs"))
            .unwrap();
        assert!(main.importance_score > helper.importance_score);
    }

    #[test]
    fn document_reads_cannot_escape_repository() {
        let temp = tempfile::tempdir().unwrap();
        fs::write(temp.path().join("main.rs"), "fn main() {}\n").unwrap();
        let inventory = build_inventory(temp.path()).unwrap();
        let docs = read_documents(
            &inventory,
            [PathBuf::from("../secret"), PathBuf::from("main.rs")],
            10,
            10_000,
        );
        assert_eq!(docs.len(), 1);
        assert_eq!(docs[0].path, Path::new("main.rs"));
    }
}
