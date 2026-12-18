//! Pull request context uses the merge base and the checked-out head. The
//! changed paths seed discovery; the full tracked source inventory stays readable.
use crate::inventory::RepositoryInventory;
use anyhow::{Context, Result, ensure};
use std::collections::HashSet;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn git(repo: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let output = Command::new("git").current_dir(repo).args(args).output()?;
    ensure!(
        output.status.success(),
        "git {}: {}",
        args[0],
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(output.stdout)
}

fn paths(bytes: &[u8]) -> impl Iterator<Item = PathBuf> + '_ {
    bytes
        .split(|b| *b == 0)
        .filter(|p| !p.is_empty())
        .filter_map(|p| std::str::from_utf8(p).ok())
        .map(PathBuf::from)
}

pub(crate) fn tracked_files(repo: &Path) -> Result<HashSet<PathBuf>> {
    ensure!(
        git(repo, &["rev-parse", "--show-prefix"])?
            .trim_ascii()
            .is_empty(),
        "PR investigation requires the repository root"
    );
    ensure!(
        git(repo, &["status", "--porcelain", "--untracked-files=no"])?.is_empty(),
        "PR investigation requires a clean tracked checkout at the PR head"
    );
    Ok(paths(&git(repo, &["ls-files", "-z"])?).collect())
}

pub(crate) fn context(inventory: &mut RepositoryInventory, base: &str) -> Result<String> {
    let repo = &inventory.root;
    let head = inventory
        .revision
        .as_deref()
        .context("PR head commit unavailable")?;
    let base = git(
        repo,
        &[
            "rev-parse",
            "--verify",
            "--end-of-options",
            &format!("{base}^{{commit}}"),
        ],
    )
    .context("Fetch the PR base revision before investigating")?;
    let ancestor = git(
        repo,
        &["merge-base", std::str::from_utf8(&base)?.trim(), head],
    )
    .context("Fetch enough history to find the PR merge base")?;
    let ancestor = std::str::from_utf8(&ancestor)?.trim();
    let names = git(
        repo,
        &[
            "diff",
            "--no-renames",
            "--name-only",
            "-z",
            ancestor,
            head,
            "--",
        ],
    )?;
    let changed: HashSet<_> = paths(&names).collect();
    ensure!(
        !changed.is_empty(),
        "PR has no changes relative to its merge base"
    );
    inventory.files.sort_by_key(|f| !changed.contains(&f.path));
    let eligible: Vec<_> = inventory
        .files
        .iter()
        .take_while(|f| changed.contains(&f.path))
        .collect();
    ensure!(
        !eligible.is_empty(),
        "PR has no changed source files eligible for head-revision evidence (deleted or excluded files cannot be cited)"
    );
    let mut summary = format!(
        "Merge base: {ancestor}\nHead: {head}\nChanged paths: {}; eligible head files: {}. Deleted and excluded files omitted.\n",
        changed.len(),
        eligible.len()
    );
    // Limit both the command arguments and the model payload on very large PRs.
    const MAX_FILES: usize = 80;
    const MAX_BYTES: usize = 24_000;
    let selected = &eligible[..eligible.len().min(MAX_FILES)];
    for f in selected {
        summary.push_str(&format!("{}\n", f.path.display()));
    }
    if eligible.len() > MAX_FILES {
        summary.push_str("Additional changed files omitted from this preview.\n");
    }
    let mut child = Command::new("git")
        .current_dir(repo)
        .args([
            "--literal-pathspecs",
            "diff",
            "--no-ext-diff",
            "--no-textconv",
            "--no-color",
            "--no-renames",
            ancestor,
            head,
            "--",
        ])
        .args(selected.iter().map(|f| &f.path))
        .stdout(Stdio::piped())
        .spawn()?;
    let mut patch = Vec::new();
    child
        .stdout
        .take()
        .unwrap()
        .take((MAX_BYTES + 1) as u64)
        .read_to_end(&mut patch)?;
    let truncated = patch.len() > MAX_BYTES;
    if truncated {
        let _ = child.kill();
    }
    let status = child.wait()?;
    ensure!(truncated || status.success(), "Could not read the PR patch");
    patch.truncate(MAX_BYTES);
    summary.push_str(&String::from_utf8_lossy(&patch));
    if truncated {
        summary.push_str("\n[Patch excerpt truncated]\n");
    }
    Ok(summary)
}
