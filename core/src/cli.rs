//! Command-line interface shared by Codeclip and its hosted adapters.
use crate::config::{
    ExplorationConfig, ModelConfig, RenderingConfig, RunConfig, StoryConfig, TtsConfig,
};
use anyhow::{Context, Result, ensure};
use std::{
    fs,
    path::{Path, PathBuf},
};

// The positional question and the script-oriented generate command converge
// before any repository access, provider selection, or billing.
#[derive(clap::Args)]
struct QuestionArgs {
    /// What should the clip explain?
    question: String,
    /// Repository to investigate.
    #[arg(long, default_value = ".", value_name = "PATH")]
    repo: PathBuf,
    /// Save the clip in a new directory.
    #[arg(short, long, value_name = "DIR")]
    output: Option<PathBuf>,
    /// Emit newline-delimited JSON events.
    #[arg(long, hide_short_help = true)]
    json: bool,
    #[command(flatten)]
    options: LocalOptions,
}

fn help_options(command: clap::Command) -> clap::Command {
    use clap::{Arg, ArgAction};
    command
        .arg(
            Arg::new("help_advanced")
                .long("help-advanced")
                .action(ArgAction::HelpLong)
                .help("Show all generation options"),
        )
        .mut_args(|arg| {
            if arg.get_help_heading().is_some() {
                arg.hide_short_help(true)
            } else {
                arg
            }
        })
}

/// Extend a CLI with local questions without duplicating any subcommand parsing.
pub fn parse_cli<C: clap::Parser>(local: impl FnOnce(GenerateArgs) -> C) -> C {
    use clap::{Args, FromArgMatches, parser::ValueSource};
    let mut command = help_options(QuestionArgs::augment_args(C::command()))
        .disable_help_flag(true)
        .arg(
            clap::Arg::new("help")
                .global(true)
                .short('h')
                .long("help")
                .action(clap::ArgAction::HelpShort)
                .help("Show common options"),
        )
        .subcommand_required(false)
        .subcommand_negates_reqs(true)
        .mut_subcommand("generate", help_options)
        .override_usage("codeclip [OPTIONS] \"QUESTION\"\n       codeclip <COMMAND> [OPTIONS]")
        .after_help("Try  codeclip \"How does login work?\" --cheap");
    // Clap's built-in help subcommand prints long help, including advanced flags.
    let mut args: Vec<_> = std::env::args_os().collect();
    if args.len() == 1 {
        args.push("--help".into());
    } else if args[1] == "help" && (args.len() == 2 || (args.len() == 3 && args[2] == "generate")) {
        args.remove(1);
        args.push("--help".into());
    }
    let mut matches = command
        .try_get_matches_from_mut(args)
        .unwrap_or_else(|e| e.exit());
    if matches.subcommand_name().is_some() {
        // The hosted build also accepts global options before a subcommand.
        if command.get_arguments().any(|a| {
            !a.is_global_set()
                && matches.value_source(a.get_id().as_str()) == Some(ValueSource::CommandLine)
        }) {
            command
                .error(
                    clap::error::ErrorKind::ArgumentConflict,
                    "Put generation flags after the generate command.",
                )
                .exit();
        }
        return C::from_arg_matches_mut(&mut matches).unwrap_or_else(|e| e.exit());
    }
    if command.get_arguments().any(|a| {
        a.is_global_set()
            && matches.value_source(a.get_id().as_str()) == Some(ValueSource::CommandLine)
    }) {
        command
            .error(
                clap::error::ErrorKind::ArgumentConflict,
                "Use an explicit command with global account options.",
            )
            .exit();
    }
    let q = QuestionArgs::from_arg_matches_mut(&mut matches).unwrap_or_else(|e| e.exit());
    // Avoid starting a paid run on a misspelled subcommand, e.g. "genrate".
    if q.question
        .trim()
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "-_./".contains(c))
    {
        command
            .error(
                clap::error::ErrorKind::InvalidSubcommand,
                "Ask a question in quotes or use codeclip generate --prompt for a single word.",
            )
            .exit();
    }
    local(GenerateArgs {
        repository: q.repo,
        prompt: Some(q.question),
        brief: None,
        output: q.output,
        json: q.json,
        options: q.options,
    })
}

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
    /// Plan up to N investigators and allow that many to run at once.
    #[arg(long, value_name = "N", value_parser = positive, conflicts_with_all = ["max_investigators", "max_parallel_agents"])]
    agents: Option<usize>,
    /// Double the default investigation and reading budgets. May cost more.
    #[arg(long)]
    deep: bool,
    /// Aim for this many seconds of narration.
    #[arg(long = "duration", alias = "video-length-seconds", value_name = "SECONDS", value_parser = clap::value_parser!(u32).range(1..), default_value_t = StoryConfig::default().target_duration_seconds)]
    video_length_seconds: u32,
    /// Use standard model rates. Default runs prioritize speed.
    #[arg(long = "cheap", alias = "cost-saving", conflicts_with = "fast")]
    cost_saving: bool,
    /// ElevenLabs voice ID or Zoe/Ava Premium on macOS.
    #[arg(long, value_name = "VOICE")]
    voice: Option<String>,
    /// Request Fast for every model instead of Ultrafast where available.
    #[arg(long, help_heading = "Speed")]
    fast: bool,

    /// Total investigation tasks, including repository context. Defaults to 4, or 8 with --deep.
    #[arg(long, help_heading = "Investigation", value_parser = positive)]
    max_investigators: Option<usize>,
    /// Investigators running at once, up to --max-investigators.
    #[arg(long, help_heading = "Investigation", value_parser = positive, default_value_t = ExplorationConfig::default().max_parallel_agents)]
    max_parallel_agents: usize,
    /// Files per investigator on the first read. Defaults to 24, or 48 with --deep.
    #[arg(long, help_heading = "Investigation", value_parser = positive)]
    max_files_per_agent: Option<usize>,
    /// Initial source bytes per investigator. Defaults to 250000, or 500000 with --deep.
    #[arg(long, help_heading = "Investigation", value_parser = positive)]
    max_source_bytes_per_agent: Option<usize>,
    /// Extra files per investigator. Defaults to 8, or 16 with --deep. Set to 0 to disable.
    #[arg(long, help_heading = "Investigation")]
    max_followup_files: Option<usize>,
    /// Extra bytes per investigator. Defaults to 100000, or 200000 with --deep.
    #[arg(long, help_heading = "Investigation")]
    max_followup_bytes: Option<usize>,
    /// Model for investigation and report synthesis.
    #[arg(long, visible_alias = "investigation-model", help_heading = "Investigation", default_value_t = ModelConfig::default().name)]
    model: String,
    #[arg(long, alias = "investigation-reasoning-effort", help_heading = "Investigation", default_value_t = ModelConfig::default().reasoning_effort)]
    reasoning_effort: String,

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
        let e = &mut c.exploration;
        let scale = if self.deep { 2 } else { 1 };
        e.max_investigators = self
            .agents
            .or(self.max_investigators)
            .unwrap_or(e.max_investigators * scale);
        e.max_parallel_agents = self.agents.unwrap_or(self.max_parallel_agents);
        e.max_files_per_agent = self
            .max_files_per_agent
            .unwrap_or(e.max_files_per_agent * scale);
        e.max_source_bytes_per_agent = self
            .max_source_bytes_per_agent
            .unwrap_or(e.max_source_bytes_per_agent * scale);
        e.max_followup_files = self
            .max_followup_files
            .unwrap_or(e.max_followup_files * scale);
        e.max_followup_bytes = self
            .max_followup_bytes
            .unwrap_or(e.max_followup_bytes * scale);
        c.model.name = self.model;
        c.model.reasoning_effort = self.reasoning_effort;
        c.model.story_name = self.story_model;
        c.model.story_reasoning_effort = self.story_reasoning_effort;
        c.model.base_url = self.model_base_url;
        c.story.target_duration_seconds = self.video_length_seconds;
        c.tts.model = self.tts_model;
        if let Some(voice) = self.voice {
            ensure!(
                !voice.trim().is_empty(),
                "Provide a voice ID or a premium macOS voice name"
            );
            c.tts.voice = voice;
        }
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
        let tts = match (options.tts, options.voice.as_deref()) {
            (None, Some(name)) if crate::tts::premium_voice(name) => {
                Some(crate::tts::LocalTts::Macos)
            }
            (None, Some(_)) => Some(crate::tts::LocalTts::Elevenlabs),
            (explicit, _) => explicit,
        };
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
    fn shortcuts_set_limits_and_preserve_explicit_overrides() {
        let defaults = ExplorationConfig::default();
        let deep = TestCli::parse_from(["generate", "--deep"])
            .args
            .options
            .config()
            .unwrap()
            .exploration;
        assert_eq!(deep.max_investigators, defaults.max_investigators * 2);
        assert_eq!(deep.max_parallel_agents, defaults.max_parallel_agents);
        assert_eq!(deep.max_files_per_agent, defaults.max_files_per_agent * 2);
        assert_eq!(
            deep.max_source_bytes_per_agent,
            defaults.max_source_bytes_per_agent * 2
        );
        assert_eq!(deep.max_followup_files, defaults.max_followup_files * 2);
        assert_eq!(deep.max_followup_bytes, defaults.max_followup_bytes * 2);

        let config = TestCli::parse_from([
            "generate",
            "--agents",
            "12",
            "--duration",
            "90",
            "--deep",
            "--cheap",
            "--max-files-per-agent",
            "3",
            "--max-followup-files",
            "0",
        ])
        .args
        .options
        .config()
        .unwrap();
        assert_eq!(config.exploration.max_investigators, 12);
        assert_eq!(config.exploration.max_parallel_agents, 12);
        assert_eq!(config.exploration.max_files_per_agent, 3);
        assert_eq!(config.exploration.max_followup_files, 0);
        assert_eq!(config.story.target_duration_seconds, 90);
        assert_eq!(config.model.service_tier(), Some("default"));
        for flag in ["--max-investigators", "--max-parallel-agents"] {
            assert!(TestCli::try_parse_from(["generate", "--agents", "12", flag, "6"]).is_err());
        }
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
            ("--agents", "0"),
            ("--duration", "0"),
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
