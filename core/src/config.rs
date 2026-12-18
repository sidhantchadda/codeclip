use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RunConfig {
    pub run: DeadlineConfig,
    pub exploration: ExplorationConfig,
    pub evidence: EvidenceConfig,
    #[serde(alias = "outline")]
    pub story: StoryConfig,
    pub model: ModelConfig,
    pub tts: TtsConfig,
    pub scene_planning: ScenePlanningConfig,
    pub rendering: RenderingConfig,
    pub pricing: PricingConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ScenePlanningConfig {
    pub mode: ScenePlanningMode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "kebab-case")]
pub enum ScenePlanningMode {
    Segments,
    Paragraphs,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RenderingConfig {
    pub generation_model: String,
    pub generation_reasoning_effort: String,
    pub repair_model: String,
    pub repair_reasoning_effort: String,
    pub generation_max_output_tokens: u32,
    pub generation_request_timeout_seconds: u64,
    pub max_parallel_generations: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PricingConfig {
    pub currency: String,
    pub rate_card_date: String,
    pub openai_models: BTreeMap<String, OpenAiModelPrice>,
    pub elevenlabs_tts_per_thousand_characters: BTreeMap<String, f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct OpenAiModelPrice {
    pub input_per_million_tokens_usd: f64,
    pub cached_input_per_million_tokens_usd: f64,
    pub output_per_million_tokens_usd: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DeadlineConfig {
    pub target_wall_time_seconds: Option<u64>,
    pub synthesis_reserve_seconds: u64,
    pub story_reserve_seconds: u64,
    pub scene_plan_reserve_seconds: u64,
    pub tts_reserve_seconds: u64,
    pub shutdown_buffer_seconds: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ExplorationConfig {
    pub max_parallel_agents: usize,
    pub max_investigators: usize,
    pub max_files_per_agent: usize,
    pub max_source_bytes_per_agent: usize,
    pub max_followup_files: usize,
    pub max_followup_bytes: usize,
    pub inventory_preview_files: usize,
    pub max_report_findings: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct EvidenceConfig {
    pub max_findings: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct StoryConfig {
    pub target_duration_seconds: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ModelConfig {
    /// None lets the provider choose a tier.
    #[serde(rename = "speed", skip_serializing_if = "Option::is_none")]
    pub local_speed: Option<LocalSpeed>,
    pub name: String,
    pub story_name: String,
    pub story_reasoning_effort: String,
    pub reasoning_effort: String,
    pub api_key_env: String,
    pub base_url: String,
    pub request_timeout_seconds: u64,
    pub max_output_tokens: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct TtsConfig {
    /// Only resolved by local CLI entry points. Hosted workers always use ElevenLabs.
    #[serde(skip)]
    pub macos_voice: Option<&'static str>,
    pub model: String,
    pub voice: String,
    pub response_format: String,
    pub speed: f32,
    pub api_key_env: String,
    pub base_url: String,
    pub request_timeout_seconds: u64,
}

impl Default for DeadlineConfig {
    fn default() -> Self {
        Self {
            target_wall_time_seconds: None,
            synthesis_reserve_seconds: 30,
            story_reserve_seconds: 60,
            scene_plan_reserve_seconds: 25,
            tts_reserve_seconds: 30,
            shutdown_buffer_seconds: 5,
        }
    }
}

impl Default for ExplorationConfig {
    fn default() -> Self {
        Self {
            max_parallel_agents: 4,
            max_investigators: 4,
            max_files_per_agent: 24,
            max_source_bytes_per_agent: 250_000,
            max_followup_files: 8,
            max_followup_bytes: 100_000,
            inventory_preview_files: 160,
            max_report_findings: 24,
        }
    }
}

impl Default for EvidenceConfig {
    fn default() -> Self {
        Self { max_findings: 40 }
    }
}

impl Default for StoryConfig {
    fn default() -> Self {
        Self {
            target_duration_seconds: 60,
        }
    }
}

impl StoryConfig {
    pub fn set_target_duration_seconds(&mut self, seconds: u32) {
        self.target_duration_seconds = seconds.max(1);
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LocalSpeed {
    Fastest,
    Fast,
    CostSaving,
}

impl ModelConfig {
    /// Resolve after the stage selects its model, including when Sol hands a repair to Luna.
    pub fn service_tier(&self) -> Option<&'static str> {
        match self.local_speed? {
            LocalSpeed::CostSaving => Some("default"),
            LocalSpeed::Fast => Some("fast"),
            LocalSpeed::Fastest => match self.name.as_str() {
                "gpt-6.2-sol" | "gpt-6.1-sol" | "gpt-6.2-astra" | "gpt-6-astra" => {
                    Some("ultrafast")
                }
                "gpt-6-luna" | "gpt-6.1-terra" | "gpt-6.3-astra" | "gpt-6-sol" => Some("fast"),
                // Custom models may not implement OpenAI's tier parameter.
                _ => None,
            },
        }
    }
}

impl Default for ModelConfig {
    fn default() -> Self {
        Self {
            local_speed: None,
            name: "gpt-6-luna".to_string(),
            story_name: "gpt-6.2-sol".to_string(),
            story_reasoning_effort: "medium".to_string(),
            reasoning_effort: "none".to_string(),
            api_key_env: "OPENAI_API_KEY".to_string(),
            base_url: "https://api.openai.com/v1".to_string(),
            request_timeout_seconds: 180,
            max_output_tokens: 4_000,
        }
    }
}

impl Default for TtsConfig {
    fn default() -> Self {
        Self {
            macos_voice: None,
            model: "eleven_v4".to_string(),
            voice: "r1KmysJdVYZjJCm4mL3b".to_string(),
            response_format: "mp3_44100_128".to_string(),
            speed: 1.0,
            api_key_env: "ELEVENLABS_API_KEY".to_string(),
            base_url: "https://api.elevenlabs.io/v1".to_string(),
            request_timeout_seconds: 180,
        }
    }
}

impl Default for ScenePlanningConfig {
    fn default() -> Self {
        Self {
            mode: ScenePlanningMode::Segments,
        }
    }
}

impl Default for RenderingConfig {
    fn default() -> Self {
        Self {
            generation_model: "gpt-6.2-sol".to_string(),
            generation_reasoning_effort: "high".to_string(),
            repair_model: "gpt-6-luna".to_string(),
            repair_reasoning_effort: "medium".to_string(),
            generation_max_output_tokens: 40_000,
            generation_request_timeout_seconds: 300,
            max_parallel_generations: 8,
        }
    }
}

impl Default for PricingConfig {
    fn default() -> Self {
        Self {
            currency: "USD".to_string(),
            rate_card_date: "2026-12-17".to_string(),
            openai_models: BTreeMap::from([
                (
                    "gpt-6.1-terra".to_string(),
                    OpenAiModelPrice {
                        input_per_million_tokens_usd: 1.0,
                        cached_input_per_million_tokens_usd: 0.05,
                        output_per_million_tokens_usd: 5.0,
                    },
                ),
                (
                    "gpt-6-luna:fast".to_string(),
                    OpenAiModelPrice {
                        input_per_million_tokens_usd: 0.2,
                        cached_input_per_million_tokens_usd: 0.02,
                        output_per_million_tokens_usd: 1.0,
                    },
                ),
                // Promotional short-context rates through February 28, 2027 (Pacific).
                (
                    "gpt-6.2-sol:ultrafast".to_string(),
                    OpenAiModelPrice {
                        input_per_million_tokens_usd: 6.0,
                        cached_input_per_million_tokens_usd: 0.3,
                        output_per_million_tokens_usd: 30.0,
                    },
                ),
                (
                    "gpt-6.2-sol:fast".to_string(),
                    OpenAiModelPrice {
                        input_per_million_tokens_usd: 4.0,
                        cached_input_per_million_tokens_usd: 0.2,
                        output_per_million_tokens_usd: 20.0,
                    },
                ),
                (
                    "gpt-6.2-sol".to_string(),
                    OpenAiModelPrice {
                        input_per_million_tokens_usd: 2.0,
                        cached_input_per_million_tokens_usd: 0.1,
                        output_per_million_tokens_usd: 10.0,
                    },
                ),
                (
                    "gpt-6.1-sol".to_string(),
                    OpenAiModelPrice {
                        input_per_million_tokens_usd: 2.0,
                        cached_input_per_million_tokens_usd: 0.10,
                        output_per_million_tokens_usd: 10.0,
                    },
                ),
                (
                    "gpt-6-luna".to_string(),
                    OpenAiModelPrice {
                        input_per_million_tokens_usd: 0.10,
                        cached_input_per_million_tokens_usd: 0.01,
                        output_per_million_tokens_usd: 0.50,
                    },
                ),
            ]),
            elevenlabs_tts_per_thousand_characters: BTreeMap::from([
                // Standard rate; temporary launch promotions are not baked into defaults.
                ("eleven_v4".to_string(), 0.08),
                ("eleven_multilingual_v2".to_string(), 0.10),
                ("eleven_v3".to_string(), 0.10),
                ("eleven_flash_v2".to_string(), 0.05),
                ("eleven_flash_v2_5".to_string(), 0.05),
                ("eleven_turbo_v2".to_string(), 0.05),
                ("eleven_turbo_v2_5".to_string(), 0.05),
            ]),
        }
    }
}

impl Default for OpenAiModelPrice {
    fn default() -> Self {
        Self {
            input_per_million_tokens_usd: 0.0,
            cached_input_per_million_tokens_usd: 0.0,
            output_per_million_tokens_usd: 0.0,
        }
    }
}

impl RunConfig {
    pub fn local(path: Option<&Path>, fast: bool, cost_saving: bool) -> Result<Self> {
        let mut config = path.map(Self::from_path).transpose()?.unwrap_or_default();
        config.model.local_speed = Some(if cost_saving {
            LocalSpeed::CostSaving
        } else if fast {
            LocalSpeed::Fast
        } else {
            config.model.local_speed.unwrap_or(LocalSpeed::Fastest)
        });
        Ok(config)
    }

    pub fn from_path(path: &Path) -> Result<Self> {
        let contents = fs::read_to_string(path)
            .with_context(|| format!("failed to read config {}", path.display()))?;
        toml::from_str(&contents)
            .with_context(|| format!("failed to parse config {}", path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::{ModelConfig, RunConfig, ScenePlanningMode, StoryConfig};

    #[test]
    fn gsap_generation_and_segmentation_are_the_defaults() {
        let config = RunConfig::default();

        assert_eq!(config.rendering.generation_model, "gpt-6.2-sol");
        assert_eq!(config.rendering.max_parallel_generations, 8);
        assert_eq!(config.scene_planning.mode, ScenePlanningMode::Segments);
        assert_eq!(config.model.name, "gpt-6-luna");
        assert_eq!(
            config.pricing.openai_models["gpt-6.1-sol"].output_per_million_tokens_usd,
            10.0
        );
        assert_eq!(
            config.pricing.elevenlabs_tts_per_thousand_characters["eleven_multilingual_v2"],
            0.10
        );
    }

    #[test]
    fn model_defaults_to_gpt_6_luna_without_reasoning() {
        let config = ModelConfig::default();

        assert_eq!(config.name, "gpt-6-luna");
        assert_eq!(config.story_name, "gpt-6.2-sol");
        assert_eq!(config.story_reasoning_effort, "medium");
        assert_eq!(config.reasoning_effort, "none");
        assert_eq!(config.request_timeout_seconds, 180);
    }

    #[test]
    fn local_tiers_are_opt_in_for_library_users_and_skip_unrecognized_models() {
        assert_eq!(RunConfig::default().model.service_tier(), None);
        let mut model = RunConfig::local(None, false, false).unwrap().model;
        model.name = "custom".into();
        assert_eq!(model.service_tier(), None);
        model.name = "gpt-6.2-sol".into();
        assert_eq!(model.service_tier(), Some("ultrafast"));
        model.local_speed = None;
        assert_eq!(model.service_tier(), None);
    }

    #[test]
    fn local_speed_flags_override_the_file_and_invalid_speeds_fail() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("models.toml");
        let tier = |fast, saving| {
            RunConfig::local(Some(&path), fast, saving)
                .unwrap()
                .model
                .service_tier()
        };
        std::fs::write(
            &path,
            "[model]\nname = 'gpt-6.2-sol'\nspeed = 'cost-saving'",
        )
        .unwrap();
        assert_eq!(tier(false, false), Some("default"));
        assert_eq!(tier(true, false), Some("fast"));
        std::fs::write(&path, "[model]\nspeed = 'fast'").unwrap();
        assert_eq!(tier(false, true), Some("default"));
        std::fs::write(&path, "[model]\nspeed = 'typo'").unwrap();
        assert!(RunConfig::local(Some(&path), false, false).is_err());
    }

    #[test]
    fn story_duration_accepts_legacy_config_name() {
        let current: RunConfig = toml::from_str("[story]\ntarget_duration_seconds = 90").unwrap();
        let legacy: RunConfig = toml::from_str("[outline]\ntarget_duration_seconds = 90").unwrap();
        assert_eq!(current.story.target_duration_seconds, 90);
        assert_eq!(legacy.story.target_duration_seconds, 90);
    }

    #[test]
    fn story_defaults_to_sixty_seconds() {
        let config = StoryConfig::default();

        assert_eq!(config.target_duration_seconds, 60);
    }

    #[test]
    fn changing_story_target_updates_the_planning_hint() {
        let mut config = StoryConfig::default();

        config.set_target_duration_seconds(240);

        assert_eq!(config.target_duration_seconds, 240);
    }

    #[test]
    fn removed_settings_are_rejected() {
        for input in [
            "[rendering]\ntest_mode = true",
            "[agent_loops]\neditorial_min_revision_cycles = 1",
            "[model]\noutline_name = 'obsolete'",
            "[model]\nscript_name = 'obsolete'",
            "[outline]\nmin_sections = 4",
            "[outline]\nmax_sections = 9",
            "[run]\neditorial_reserve_seconds = 15",
            "[run]\noutline_reserve_seconds = 25",
            "[run]\nscript_reserve_seconds = 20",
        ] {
            assert!(
                toml::from_str::<RunConfig>(input)
                    .unwrap_err()
                    .to_string()
                    .contains("unknown field"),
                "{input}"
            );
        }
    }

    #[test]
    fn example_config_includes_a_valid_rate_card() {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../codeclip.example.toml");
        let config = RunConfig::from_path(&path).expect("example config should parse");

        assert_eq!(config.pricing.currency, "USD");
        let defaults = RunConfig::default();
        assert_eq!(config.model.name, defaults.model.name);
        assert_eq!(config.model.story_name, defaults.model.story_name);
        assert_eq!(
            config.rendering.generation_model,
            defaults.rendering.generation_model
        );
        assert_eq!(config.rendering.generation_reasoning_effort, "high");
        for model in [
            &config.model.name,
            &config.model.story_name,
            &config.rendering.generation_model,
            &config.rendering.repair_model,
        ] {
            assert!(config.pricing.openai_models.contains_key(model));
            assert!(
                config
                    .pricing
                    .openai_models
                    .contains_key(&format!("{model}:fast"))
            );
        }
        assert_eq!(config.rendering.repair_model, "gpt-6-luna");
        assert_eq!(config.rendering.repair_reasoning_effort, "medium");
        assert_eq!(
            serde_json::to_value(&config.pricing.openai_models).unwrap(),
            serde_json::to_value(&defaults.pricing.openai_models).unwrap()
        );
        assert_eq!(
            config.pricing.openai_models["gpt-6-luna"].input_per_million_tokens_usd,
            0.10
        );
    }
}
