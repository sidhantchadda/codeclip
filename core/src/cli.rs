//! Shared local command and structured output.
use anyhow::{Context, Result, ensure};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// Generate a narrated HTML walkthrough with your own provider keys.
#[derive(clap::Parser)]
#[command(name = "codeclip-local", version)]
pub struct LocalArgs {
    #[arg(default_value = ".")]
    pub repository: PathBuf,
    /// What should the clip explain?
    #[arg(long)]
    pub prompt: Option<String>,
    /// Read a UTF-8 Markdown brief up to 32 KiB.
    #[arg(long, conflicts_with = "prompt")]
    pub brief: Option<PathBuf>,
    /// New directory for the exported player and intermediate files.
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Trusted TOML settings for models, speed and providers.
    #[arg(long)]
    pub config: Option<PathBuf>,
    /// Default to ElevenLabs with a key, otherwise Zoe or Ava Premium on macOS.
    #[arg(long, value_enum)]
    pub tts: Option<crate::tts::LocalTts>,
    /// Request Fast throughout. By default Sol uses Ultrafast and Luna uses Fast.
    #[arg(long)]
    pub fast: bool,
    /// Request standard rates instead of premium speed tiers.
    #[arg(long, conflicts_with = "fast")]
    pub cost_saving: bool,
    /// Emit newline-delimited JSON events.
    #[arg(long)]
    pub json: bool,
}

impl LocalArgs {
    pub async fn run(self) -> Result<()> {
        let Self {
            repository,
            prompt,
            brief,
            output,
            tts,
            fast,
            cost_saving,
            config,
            json,
        } = self;
        let prompt = read_brief(prompt, brief.as_deref())?;
        let focus = crate::focus::FocusContext::resolve(prompt)?;
        let config = crate::config::RunConfig::local(config.as_deref(), fast, cost_saving)?;
        let progress = |stage: &str| {
            if json {
                emit_event(serde_json::json!({"type":"progress","stage":stage}));
            } else {
                eprintln!("  {stage}…");
            }
        };
        let video =
            crate::local::generate(&repository, &focus, output, config, tts, &progress).await?;
        if json {
            emit_event(serde_json::json!({"type":"complete","video_path":video}));
        } else {
            println!("  ✓ Your clip is ready  {}", video.display());
        }
        Ok(())
    }
}

/// Each stdout line is a complete versioned event; stderr remains human diagnostics.
pub fn emit_event(mut value: serde_json::Value) {
    use std::io::Write;
    value["schema_version"] = serde_json::json!(1);
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{value}");
    let _ = out.flush();
}

pub fn read_brief(prompt: Option<String>, path: Option<&Path>) -> Result<Option<String>> {
    use std::io::Read;
    let Some(path) = path else {
        return Ok(prompt);
    };
    ensure!(prompt.is_none(), "Use either --prompt or --brief, not both");
    let file = fs::File::open(path).context("Could not open brief")?;
    ensure!(
        file.metadata()?.is_file(),
        "Brief must be a regular UTF-8 Markdown file"
    );
    let mut bytes = Vec::new();
    file.take(32 * 1024 + 1).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() <= 32 * 1024,
        "Brief exceeds 32 KiB; summarize the relevant context"
    );
    let text = String::from_utf8(bytes).context("Brief must be UTF-8")?;
    ensure!(!text.trim().is_empty(), "Brief must not be empty");
    Ok(Some(text))
}
