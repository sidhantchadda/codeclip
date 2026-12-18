//! Source destinations are host data; models receive only IDs and short descriptions.
use crate::exploration::Finding;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum SourceDestination {
    LocalFile {
        path: String,
        start_line: u32,
        end_line: u32,
    },
    Https {
        url: String,
    },
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourceEntry {
    pub label: String,
    pub display_path: String,
    pub revision: Option<String>,
    pub destination: SourceDestination,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourceRegistry {
    pub schema_version: u32,
    pub sources: BTreeMap<String, SourceEntry>,
}
impl Default for SourceRegistry {
    fn default() -> Self {
        Self {
            schema_version: 1,
            sources: BTreeMap::new(),
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct SourceHint {
    pub id: String,
    pub label: String,
}

impl SourceRegistry {
    pub fn github_links(&mut self, slug: &str) -> Result<()> {
        for entry in self.sources.values_mut() {
            if let SourceDestination::LocalFile {
                start_line,
                end_line,
                ..
            } = entry.destination
            {
                let rev = entry
                    .revision
                    .as_deref()
                    .context("Missing evidence revision")?;
                ensure!(
                    rev.len() == 40 && rev.bytes().all(|b| b.is_ascii_hexdigit()),
                    "Invalid evidence revision"
                );
                let mut url = reqwest::Url::parse("https://github.com")?;
                url.path_segments_mut()
                    .unwrap()
                    .extend(slug.split('/'))
                    .push("blob")
                    .push(rev)
                    .extend(entry.display_path.split('/'));
                url.set_fragment(Some(&format!("L{start_line}-L{end_line}")));
                entry.destination = SourceDestination::Https { url: url.into() };
            }
        }
        Ok(())
    }

    pub fn load(directory: &Path) -> Result<Self> {
        let path = directory.join("sources.json");
        if !path.exists() {
            return Ok(Self::default());
        }
        let registry: Self = serde_json::from_slice(&fs::read(&path)?)
            .with_context(|| format!("invalid source registry {}", path.display()))?;
        ensure!(
            registry.schema_version == 1,
            "unsupported source registry version"
        );
        Ok(registry)
    }
    pub fn save(&self, directory: &Path) -> Result<()> {
        fs::create_dir_all(directory)?;
        fs::write(
            directory.join("sources.json"),
            serde_json::to_vec_pretty(self)?,
        )?;
        Ok(())
    }
    /// Every animator may select evidence cited in the report, independent of narration sections.
    pub fn report_hints(&self, report: &str) -> Vec<SourceHint> {
        let citations = regex::Regex::new(r"\[(E[1-9][0-9]*)\]").unwrap();
        let mut ids: Vec<String> = citations
            .captures_iter(report)
            .map(|c| c[1].to_string())
            .collect();
        self.retain_ids(&mut ids);
        self.hints(&ids)
    }

    pub fn hints(&self, ids: &[String]) -> Vec<SourceHint> {
        ids.iter()
            .filter_map(|id| {
                self.sources.get(id).map(|s| SourceHint {
                    id: id.clone(),
                    label: self.model_text(&s.label),
                })
            })
            .collect()
    }
    pub fn retain_ids(&self, ids: &mut Vec<String>) {
        let mut seen = BTreeSet::new();
        ids.retain(|id| self.sources.contains_key(id) && seen.insert(id.clone()));
    }
    /// Replace known source destinations before applying generic URL/absolute-path redaction.
    pub fn model_text(&self, text: &str) -> String {
        let mut replacements = Vec::new();
        for (id, entry) in &self.sources {
            replacements.push((entry.display_path.clone(), format!("[{id}]")));
            match &entry.destination {
                SourceDestination::LocalFile { path, .. } => {
                    replacements.push((path.clone(), format!("[{id}]")))
                }
                SourceDestination::Https { url } => {
                    replacements.push((url.clone(), format!("[{id}]")))
                }
            }
        }
        replacements.sort_by_key(|(path, _)| std::cmp::Reverse(path.len()));
        let mut result = text.to_string();
        for (path, id) in replacements {
            if !path.is_empty() {
                result = result.replace(&path, &id);
            }
        }
        // Preserve prose and symbols, remove destinations even from legacy reports and source snippets.
        let urls = regex::Regex::new(r#"(?i)[a-z][a-z0-9+.-]*://[^\s<>"'`\)\]]+"#).unwrap();
        let result = urls.replace_all(&result, "[source location]");
        let paths = regex::Regex::new(
            r#"(?im)(^|[\s"'`(])(?:[a-z]:[\\/]|/)[^/*\s<>"'`\)\]][^\s<>"'`\)\]]*"#,
        )
        .unwrap();
        paths
            .replace_all(&result, "${1}[source location]")
            .into_owned()
    }
    pub fn model_value(&self, value: &mut serde_json::Value) {
        match value {
            serde_json::Value::String(s) => *s = self.model_text(s),
            serde_json::Value::Array(items) => {
                for item in items {
                    self.model_value(item);
                }
            }
            serde_json::Value::Object(items) => {
                for item in items.values_mut() {
                    self.model_value(item);
                }
            }
            _ => {}
        }
    }
    pub fn human_report(&self, report: &str) -> String {
        let mut result = report.to_string();
        for (id, entry) in &self.sources {
            let location = match &entry.destination {
                SourceDestination::LocalFile {
                    start_line,
                    end_line,
                    ..
                } => format!("{}:{}–{}", entry.display_path, start_line, end_line),
                SourceDestination::Https { url } => url.clone(),
            };
            result = result.replace(&format!("[{id}]"), &format!("[{id}: {location}]"));
        }
        result
    }
}

pub fn register(root: &Path, findings: &mut [Finding]) -> SourceRegistry {
    let mut registry = SourceRegistry::default();
    let locations: BTreeSet<_> = findings
        .iter()
        .flat_map(|f| f.evidence.iter())
        .map(|e| (e.path.clone(), e.start_line, e.end_line))
        .collect();
    for (index, (path, start_line, end_line)) in locations.into_iter().enumerate() {
        let id = format!("E{}", index + 1);
        let absolute = root.join(&path);
        let revision = absolute
            .parent()
            .and_then(|parent| {
                std::process::Command::new("git")
                    .arg("-C")
                    .arg(parent)
                    .args(["rev-parse", "HEAD"])
                    .output()
                    .ok()
            })
            .filter(|out| out.status.success())
            .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string());
        let label = findings
            .iter()
            .find(|f| {
                f.evidence
                    .iter()
                    .any(|e| e.path == path && e.start_line == start_line && e.end_line == end_line)
            })
            .map(|f| f.topic.clone())
            .unwrap_or_default();
        registry.sources.insert(
            id.clone(),
            SourceEntry {
                label,
                display_path: path.clone(),
                revision,
                destination: SourceDestination::LocalFile {
                    path: absolute.to_string_lossy().into_owned(),
                    start_line,
                    end_line,
                },
            },
        );
        for evidence in findings.iter_mut().flat_map(|f| &mut f.evidence) {
            if evidence.path == path
                && evidence.start_line == start_line
                && evidence.end_line == end_line
            {
                evidence.id = id.clone();
            }
        }
    }
    registry
}

pub fn load_report(path: &Path, registry: &SourceRegistry) -> Result<String> {
    // Sidecar is tied to the report filename, so unrelated reports cannot inherit it.
    let model_path = path.with_extension("model.md");
    let text = fs::read_to_string(if model_path.exists() {
        &model_path
    } else {
        path
    })?;
    Ok(registry.model_text(&text))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exploration::{Confidence, Evidence, EvidenceStatus, Importance};
    fn finding(path: &str, line: u32) -> Finding {
        Finding {
            topic: "Execution".into(),
            claim: "Routes requests".into(),
            importance: Importance::High,
            confidence: Confidence::High,
            evidence_status: EvidenceStatus::Located,
            evidence: vec![Evidence {
                id: String::new(),
                path: path.into(),
                start_line: line,
                end_line: line,
                preview: "code".into(),
            }],
        }
    }
    #[test]
    fn stable_ids_deduplicate_locations_and_roundtrip_destinations() {
        let directory = tempfile::tempdir().unwrap();
        let mut first = vec![finding("b.rs", 2), finding("a.rs", 1), finding("b.rs", 2)];
        let registry = register(directory.path(), &mut first);
        let mut reversed = first.clone();
        reversed.reverse();
        let other = register(directory.path(), &mut reversed);
        assert_eq!(
            serde_json::to_value(&registry).unwrap(),
            serde_json::to_value(&other).unwrap()
        );
        assert_eq!(registry.sources.len(), 2);
        assert_eq!(first[0].evidence[0].id, first[2].evidence[0].id);
        registry.save(directory.path()).unwrap();
        assert_eq!(
            SourceRegistry::load(directory.path())
                .unwrap()
                .sources
                .len(),
            2
        );
    }
    #[test]
    fn projections_strip_destinations_without_corrupting_animation_imports_or_markup() {
        let registry = register(
            Path::new("/Users/SENTINEL"),
            &mut [finding("src/private.rs", 1)],
        );
        let text = registry.model_text("See /Users/SENTINEL/src/private.rs and src/private.rs and https://example.com/SECRET#line");
        assert!(!text.contains("SENTINEL"));
        assert!(!text.contains("private.rs"));
        assert!(!text.contains("example.com"));
        let code = "// A new entry travels.\n//No-space comment\n/* Block comment */\nimport type {X} from '../../clip-contract'; root.innerHTML = `<div></div>`; const n = 4 / 2;";
        assert_eq!(registry.model_text(code), code);
        assert_eq!(
            SourceRegistry::default().model_text("See /Users/OTHER/file.rs"),
            "See [source location]"
        );
    }
    #[test]
    fn report_hints_use_only_cited_known_ids_in_report_order() {
        let registry = register(
            Path::new("/repo"),
            &mut [finding("a.rs", 1), finding("b.rs", 1)],
        );
        let hints =
            registry.report_hints("Second [E2], first [E1], repeated [E2], unknown [E999].");
        assert_eq!(
            hints.iter().map(|h| h.id.as_str()).collect::<Vec<_>>(),
            vec!["E2", "E1"]
        );
        assert!(
            registry
                .report_hints("Legacy report without citations")
                .is_empty()
        );
        assert!(!serde_json::to_string(&hints).unwrap().contains("/repo"));
    }
}
