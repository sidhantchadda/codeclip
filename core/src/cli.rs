//! Command-line interface shared by Codeclip and its hosted adapters.
use crate::config::{
    ExplorationConfig, ModelConfig, RenderingConfig, RunConfig, StoryConfig, TtsConfig,
};
use anyhow::{Context, Result, ensure};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(clap::Args)]
pub struct GenerateArgs {
    /// Repository to investigate.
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
    /// Emit newline-delimited JSON events.
    #[arg(long)]
    pub json: bool,
    #[command(flatten)]
    pub options: LocalOptions,
}

fn positive(value: &str) -> Result<usize, String> {
    value
        .parse::<usize>()
        .ok()
        .filter(|n| (1..=tokio::sync::Semaphore::MAX_PERMITS).contains(n))
        .ok_or_else(|| "expected a positive count within the supported range".into())
}

fn speech_rate(value: &str) -> Result<f32, String> {
    value
        .parse::<f32>()
        .ok()
        .filter(|n| (0.7..=1.2).contains(n))
        .ok_or_else(|| "expected a speaking rate between 0.7 and 1.2".into())
}

#[derive(clap::Args)]
#[group(id = "local_options", multiple = true)]
pub struct LocalOptions {
    /// Use standard rates. By default Codeclip requests the fastest supported tier.
    #[arg(long, conflicts_with = "fast")]
    cost_saving: bool,
    /// Request Fast for every model instead of Ultrafast where available.
    #[arg(long)]
    fast: bool,

    /// Total investigation tasks, including repository context.
    #[arg(long, help_heading = "Investigation", value_parser = positive, default_value_t = ExplorationConfig::default().max_investigators)]
    max_investigators: usize,
    /// Investigators running at once, up to --max-investigators.
    #[arg(long, help_heading = "Investigation", value_parser = positive, default_value_t = ExplorationConfig::default().max_parallel_agents)]
    max_parallel_agents: usize,
    /// Files per investigator on the first read.
    #[arg(long, help_heading = "Investigation", value_parser = positive, default_value_t = ExplorationConfig::default().max_files_per_agent)]
    max_files_per_agent: usize,
    /// Source bytes per investigator on the first read.
    #[arg(long, help_heading = "Investigation", value_parser = positive, default_value_t = ExplorationConfig::default().max_source_bytes_per_agent)]
    max_source_bytes_per_agent: usize,
    /// Extra files per investigator. Set to 0 to skip follow-up reads.
    #[arg(long, help_heading = "Investigation", default_value_t = ExplorationConfig::default().max_followup_files)]
    max_followup_files: usize,
    /// Source bytes for each follow-up read.
    #[arg(long, help_heading = "Investigation", default_value_t = ExplorationConfig::default().max_followup_bytes)]
    max_followup_bytes: usize,
    /// Model for investigation and report synthesis.
    #[arg(long, visible_alias = "investigation-model", help_heading = "Investigation", default_value_t = ModelConfig::default().name)]
    model: String,
    #[arg(long, alias = "investigation-reasoning-effort", help_heading = "Investigation", default_value_t = ModelConfig::default().reasoning_effort)]
    reasoning_effort: String,

    /// Target clip length. Actual duration follows the narration.
    #[arg(long, help_heading = "Story and narration", value_parser = clap::value_parser!(u32).range(1..), default_value_t = StoryConfig::default().target_duration_seconds)]
    video_length_seconds: u32,
    /// Model for the script and scene plan.
    #[arg(long, help_heading = "Story and narration", default_value_t = ModelConfig::default().story_name)]
    story_model: String,
    #[arg(long, help_heading = "Story and narration", default_value_t = ModelConfig::default().story_reasoning_effort)]
    story_reasoning_effort: String,
    /// Defaults to ElevenLabs with a key, otherwise Zoe or Ava Premium on macOS.
    #[arg(long, value_enum, help_heading = "Story and narration")]
    tts: Option<crate::tts::LocalTts>,
    /// ElevenLabs model.
    #[arg(long, help_heading = "Story and narration", default_value_t = TtsConfig::default().model)]
    tts_model: String,
    /// ElevenLabs voice ID.
    #[arg(long, help_heading = "Story and narration", default_value_t = TtsConfig::default().voice)]
    voice: String,
    /// Speaking rate from 0.7 to 1.2.
    #[arg(long, help_heading = "Story and narration", value_parser = speech_rate, default_value_t = TtsConfig::default().speed)]
    tts_speed: f32,
    /// ElevenLabs output format.
    #[arg(long, help_heading = "Story and narration", value_parser = crate::tts::SUPPORTED_FORMATS, default_value_t = TtsConfig::default().response_format)]
    audio_format: String,

    /// Scenes generated concurrently, independent of investigator count.
    #[arg(long, visible_alias = "max-parallel-animations", help_heading = "Animation", value_parser = positive, default_value_t = RenderingConfig::default().max_parallel_generations)]
    max_parallel_generations: usize,
    #[arg(long, alias = "generation-model", help_heading = "Animation", default_value_t = RenderingConfig::default().generation_model)]
    animation_model: String,
    #[arg(long, alias = "generation-reasoning-effort", help_heading = "Animation", default_value_t = RenderingConfig::default().generation_reasoning_effort)]
    animation_reasoning_effort: String,
    /// Model for scene validation and compilation fixes.
    #[arg(long, help_heading = "Animation", default_value_t = RenderingConfig::default().repair_model)]
    repair_model: String,
    #[arg(long, help_heading = "Animation", default_value_t = RenderingConfig::default().repair_reasoning_effort)]
    repair_reasoning_effort: String,

    /// Trusted model API endpoint. Receives OPENAI_API_KEY and source excerpts.
    #[arg(long, help_heading = "Provider endpoints", default_value_t = ModelConfig::default().base_url)]
    model_base_url: String,
    /// Trusted speech endpoint. Receives ELEVENLABS_API_KEY and narration.
    #[arg(long, help_heading = "Provider endpoints", default_value_t = TtsConfig::default().base_url)]
    tts_base_url: String,
}

impl LocalOptions {
    fn config(self) -> Result<RunConfig> {
        let mut c = RunConfig::local(None, self.fast, self.cost_saving)?;
        c.exploration.max_investigators = self.max_investigators;
        c.exploration.max_parallel_agents = self.max_parallel_agents;
        c.exploration.max_files_per_agent = self.max_files_per_agent;
        c.exploration.max_source_bytes_per_agent = self.max_source_bytes_per_agent;
        c.exploration.max_followup_files = self.max_followup_files;
        c.exploration.max_followup_bytes = self.max_followup_bytes;
        c.model.name = self.model;
        c.model.reasoning_effort = self.reasoning_effort;
        c.model.story_name = self.story_model;
        c.model.story_reasoning_effort = self.story_reasoning_effort;
        c.model.base_url = self.model_base_url;
        c.story.target_duration_seconds = self.video_length_seconds;
        c.tts.model = self.tts_model;
        c.tts.voice = self.voice;
        c.tts.speed = self.tts_speed;
        c.tts.response_format = self.audio_format;
        c.tts.base_url = self.tts_base_url;
        c.rendering.max_parallel_generations = self.max_parallel_generations;
        c.rendering.generation_model = self.animation_model;
        c.rendering.generation_reasoning_effort = self.animation_reasoning_effort;
        c.rendering.repair_model = self.repair_model;
        c.rendering.repair_reasoning_effort = self.repair_reasoning_effort;
        Ok(c)
    }
}

impl GenerateArgs {
    pub async fn run(self) -> Result<()> {
        self.run_with_player(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../visuals"))
            .await
    }

    /// Source builds can supply their own checkout's trusted player assets.
    pub async fn run_with_player(self, player: &Path) -> Result<()> {
        let Self {
            repository,
            prompt,
            brief,
            output,
            options,
            json,
        } = self;
        let prompt = read_brief(prompt, brief.as_deref())?;
        let focus = crate::focus::FocusContext::resolve(prompt)?;
        let tts = options.tts;
        let config = options.config()?;
        let progress = |stage: &str| {
            if json {
                emit_event(serde_json::json!({"type":"progress","stage":stage}));
            } else {
                eprintln!("  {stage}…");
            }
        };
        let video =
            crate::local::generate(&repository, &focus, output, config, tts, &progress, player)
                .await?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[derive(Parser)]
    struct TestCli {
        #[command(flatten)]
        args: GenerateArgs,
    }

    #[test]
    fn local_defaults_match_the_engine() {
        let config = TestCli::parse_from(["generate"])
            .args
            .options
            .config()
            .unwrap();
        let defaults = RunConfig::local(None, false, false).unwrap();
        assert_eq!(
            serde_json::to_value(config).unwrap(),
            serde_json::to_value(defaults).unwrap()
        );
    }

    #[test]
    fn separate_limits_models_and_narration() {
        let options = TestCli::parse_from([
            "generate",
            "--max-investigators",
            "12",
            "--max-parallel-agents",
            "6",
            "--max-parallel-generations",
            "3",
            "--video-length-seconds",
            "90",
            "--max-followup-files",
            "0",
            "--cost-saving",
            "--model",
            "reader",
            "--reasoning-effort",
            "low",
            "--story-model",
            "writer",
            "--story-reasoning-effort",
            "high",
            "--animation-model",
            "artist",
            "--animation-reasoning-effort",
            "medium",
            "--repair-model",
            "fixer",
            "--repair-reasoning-effort",
            "low",
            "--voice",
            "my-voice",
            "--tts-speed",
            "1.1",
            "--tts-model",
            "narrator",
            "--audio-format",
            "mp3_44100_192",
        ])
        .args
        .options;
        let config = options.config().unwrap();
        assert_eq!(config.model.service_tier(), Some("default"));
        assert_eq!(config.exploration.max_investigators, 12);
        assert_eq!(config.exploration.max_parallel_agents, 6);
        assert_eq!(config.exploration.max_followup_files, 0);
        assert_eq!(config.rendering.max_parallel_generations, 3);
        assert_eq!(config.story.target_duration_seconds, 90);
        assert_eq!(config.model.name, "reader");
        assert_eq!(config.model.reasoning_effort, "low");
        assert_eq!(config.model.story_name, "writer");
        assert_eq!(config.model.story_reasoning_effort, "high");
        assert_eq!(config.rendering.generation_model, "artist");
        assert_eq!(config.rendering.generation_reasoning_effort, "medium");
        assert_eq!(config.rendering.repair_model, "fixer");
        assert_eq!(config.rendering.repair_reasoning_effort, "low");
        assert_eq!(config.tts.voice, "my-voice");
        assert_eq!(config.tts.speed, 1.1);
        assert_eq!(config.tts.model, "narrator");
        assert_eq!(config.tts.response_format, "mp3_44100_192");
    }

    #[test]
    fn reject_invalid_flags_before_starting() {
        for (flag, value) in [
            ("--max-investigators", "0"),
            ("--max-parallel-agents", "0"),
            ("--max-parallel-generations", "0"),
            ("--video-length-seconds", "0"),
            ("--tts-speed", "1.3"),
            ("--tts-speed", "NaN"),
            ("--fast", "--cost-saving"),
            ("--config", "settings.toml"),
        ] {
            assert!(
                TestCli::try_parse_from(["generate", flag, value]).is_err(),
                "{flag}"
            );
        }
    }
}
