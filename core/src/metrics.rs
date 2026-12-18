use crate::config::PricingConfig;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunMetrics {
    pub started_at_unix_ms: u128,
    pub target_wall_time_ms: Option<u128>,
    pub elapsed_ms: u128,
    pub within_target: Option<bool>,
    pub phases: BTreeMap<String, PhaseMetrics>,
    pub model_calls: Vec<ModelCallMetrics>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub structured_output_diagnostics: Vec<StructuredOutputDiagnostic>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub incomplete_response_diagnostics: Vec<IncompleteResponseDiagnostic>,
    /// Persistent files containing rejected animation source and exact diagnostics.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub animation_diagnostic_paths: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub animation_source_diagnostics: Vec<String>,
    #[serde(default)]
    pub model_usage: ModelUsageMetrics,
    #[serde(default)]
    pub cost: RunCostMetrics,
    pub tts_calls: Vec<TtsCallMetrics>,
    pub repository: RepositoryMetrics,
    pub exploration: ExplorationMetrics,
    pub evidence: EvidenceMetrics,
    pub script: ScriptMetrics,
    pub scene_plan: ScenePlanMetrics,
    pub visual_specs: VisualSpecMetrics,
    pub tts: TtsMetrics,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PhaseMetrics {
    pub elapsed_ms: u128,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelCallMetrics {
    pub stage: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub reasoning_effort: String,
    pub elapsed_ms: u128,
    pub success: bool,
    pub timed_out: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service_tier: Option<String>,
    pub response_status: Option<String>,
    pub incomplete: bool,
    pub input_tokens: Option<u64>,
    #[serde(default)]
    pub cached_input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IncompleteResponseDiagnostic {
    pub stage: String,
    pub response: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StructuredOutputDiagnostic {
    pub stage: String,
    pub model: String,
    pub schema_name: String,
    pub recovered: bool,
    pub parse_error: String,
    pub raw_output: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ModelUsageMetrics {
    pub total: TokenUsageMetrics,
    pub by_pipeline_stage: BTreeMap<String, TokenUsageMetrics>,
    pub by_model: BTreeMap<String, TokenUsageMetrics>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TokenUsageMetrics {
    pub calls: u64,
    pub successful_calls: u64,
    pub failed_calls: u64,
    pub calls_with_usage: u64,
    pub input_tokens: u64,
    pub cached_input_tokens: u64,
    pub output_tokens: u64,
    pub total_tokens: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RunCostMetrics {
    pub currency: String,
    pub rate_card_date: String,
    pub estimated_total: f64,
    pub pricing_complete: bool,
    pub by_provider: BTreeMap<String, f64>,
    pub by_model: BTreeMap<String, f64>,
    pub unpriced_usage: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TtsCallMetrics {
    pub stage: String,
    pub elapsed_ms: u128,
    pub success: bool,
    pub timed_out: bool,
    pub provider: String,
    pub model: String,
    pub voice: String,
    pub response_format: String,
    pub input_characters: usize,
    pub output_bytes: Option<usize>,
    pub aligned_words: Option<usize>,
    pub duration_ms: Option<u64>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RepositoryMetrics {
    pub inventoried_files: usize,
    pub source_lines: u64,
    pub source_bytes: u64,
    pub skipped_large_files: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ExplorationMetrics {
    #[serde(default)]
    pub source_diagnostics: Vec<String>,
    #[serde(default)]
    pub planner_fallback_reason: Option<String>,
    #[serde(default)]
    pub followup_reads: Vec<FollowupReadMetrics>,
    pub planned_investigators: usize,
    pub completed_investigators: usize,
    pub failed_investigators: usize,
    pub findings_before_deduplication: usize,
    pub findings_after_deduplication: usize,
    pub findings_selected_for_report: usize,
    pub files_read: usize,
    pub source_bytes_read: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FollowupReadMetrics {
    pub investigator: String,
    pub material_gap: String,
    pub requested_paths: Vec<String>,
    pub read_paths: Vec<String>,
    pub source_bytes: usize,
    pub model_call_started: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EvidenceMetrics {
    #[serde(default)]
    pub located_findings: usize,
    pub direct_findings: usize,
    pub inferred_findings: usize,
    pub unverified_findings: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ScriptMetrics {
    pub generated: bool,
    pub beat_count: usize,
    pub rough_duration_seconds: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ScenePlanMetrics {
    pub generated: bool,
    pub timing_applied: bool,
    pub narration_duration_ms: u64,
    pub beat_count: usize,
    pub animation_count: usize,
    pub custom_animation_count: usize,
    pub continued_beat_count: usize,
    pub validation_errors: Vec<String>,
    pub revision_cycles_completed: usize,
    pub review_rounds: usize,
    pub quality_passed: bool,
    pub stop_reason: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct VisualSpecMetrics {
    pub generated: bool,
    pub animation_count: usize,
    pub composed_scene_count: usize,
    pub custom_module_count: usize,
    pub total_duration_ms: u64,
    pub validation_errors: Vec<String>,
    pub revision_cycles_completed: usize,
    pub review_rounds: usize,
    pub quality_passed: bool,
    pub stop_reason: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TtsMetrics {
    pub generated: bool,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub voice: Option<String>,
    pub response_format: Option<String>,
    pub input_characters: usize,
    pub output_bytes: usize,
    pub timing_generated: bool,
    pub aligned_words: usize,
    pub duration_ms: Option<u64>,
}

#[derive(Clone)]
pub struct MetricsRecorder {
    inner: Arc<Mutex<RunMetrics>>,
    pricing: Arc<PricingConfig>,
}

impl MetricsRecorder {
    pub fn new(target: Option<Duration>) -> Self {
        Self::new_with_pricing(target, PricingConfig::default())
    }

    pub fn new_with_pricing(target: Option<Duration>, pricing: PricingConfig) -> Self {
        let started_at_unix_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        Self {
            inner: Arc::new(Mutex::new(RunMetrics {
                started_at_unix_ms,
                target_wall_time_ms: target.map(|duration| duration.as_millis()),
                elapsed_ms: 0,
                within_target: None,
                phases: BTreeMap::new(),
                model_calls: Vec::new(),
                structured_output_diagnostics: Vec::new(),
                incomplete_response_diagnostics: Vec::new(),
                animation_diagnostic_paths: Vec::new(),
                animation_source_diagnostics: Vec::new(),
                model_usage: ModelUsageMetrics::default(),
                cost: RunCostMetrics::default(),
                tts_calls: Vec::new(),
                repository: RepositoryMetrics::default(),
                exploration: ExplorationMetrics::default(),
                evidence: EvidenceMetrics::default(),
                script: ScriptMetrics::default(),
                scene_plan: ScenePlanMetrics::default(),
                visual_specs: VisualSpecMetrics::default(),
                tts: TtsMetrics::default(),
            })),
            pricing: Arc::new(pricing),
        }
    }

    pub fn record_phase(&self, name: impl Into<String>, elapsed: Duration) {
        self.inner.lock().unwrap().phases.insert(
            name.into(),
            PhaseMetrics {
                elapsed_ms: elapsed.as_millis(),
            },
        );
    }

    pub fn record_model_call(&self, call: ModelCallMetrics) {
        self.inner.lock().unwrap().model_calls.push(call);
    }

    pub fn record_tts_call(&self, call: TtsCallMetrics) {
        self.inner.lock().unwrap().tts_calls.push(call);
    }

    pub fn update(&self, update: impl FnOnce(&mut RunMetrics)) {
        update(&mut self.inner.lock().unwrap());
    }

    pub fn finish(&self, elapsed: Duration) -> RunMetrics {
        let mut metrics = self.inner.lock().unwrap();
        metrics.elapsed_ms = elapsed.as_millis();
        metrics.within_target = metrics
            .target_wall_time_ms
            .map(|target| metrics.elapsed_ms <= target);
        metrics.model_usage = summarize_model_usage(&metrics.model_calls);
        metrics.cost = summarize_cost(&metrics.model_calls, &metrics.tts_calls, &self.pricing);
        metrics.clone()
    }
}

fn summarize_cost(
    model_calls: &[ModelCallMetrics],
    tts_calls: &[TtsCallMetrics],
    pricing: &PricingConfig,
) -> RunCostMetrics {
    let mut cost = RunCostMetrics {
        currency: pricing.currency.clone(),
        rate_card_date: pricing.rate_card_date.clone(),
        pricing_complete: true,
        ..RunCostMetrics::default()
    };

    for call in model_calls {
        // Use the actual response tier. Premium requests may be served at a lower tier.
        let rate_key = match call.service_tier.as_deref() {
            None | Some("default" | "standard") => call.model.clone(),
            Some("fast" | "priority") => format!("{}:fast", call.model),
            Some(tier) => format!("{}:{tier}", call.model),
        };
        let Some(rate) = pricing.openai_models.get(&rate_key) else {
            cost.unpriced_usage.push(format!(
                "openai model '{}' used by '{}' has no configured price",
                rate_key, call.stage
            ));
            continue;
        };
        if call.input_tokens.is_none() && call.output_tokens.is_none() {
            cost.unpriced_usage.push(format!(
                "openai model '{}' used by '{}' returned no token usage",
                call.model, call.stage
            ));
            continue;
        }

        let input = call.input_tokens.unwrap_or_default();
        let cached = call.cached_input_tokens.unwrap_or_default().min(input);
        let uncached = input - cached;
        let output = call.output_tokens.unwrap_or_default();
        let amount = uncached as f64 / 1_000_000.0 * rate.input_per_million_tokens_usd
            + cached as f64 / 1_000_000.0 * rate.cached_input_per_million_tokens_usd
            + output as f64 / 1_000_000.0 * rate.output_per_million_tokens_usd;
        add_cost(&mut cost, "openai", &call.model, amount);
    }

    for call in tts_calls {
        let provider = call.provider.to_ascii_lowercase();
        if provider == "macos" {
            add_cost(&mut cost, &provider, &call.model, 0.0);
            continue;
        }
        if provider != "elevenlabs" {
            cost.unpriced_usage.push(format!(
                "TTS provider '{}' model '{}' has no configured price",
                call.provider, call.model
            ));
            continue;
        }
        let Some(rate) = pricing
            .elevenlabs_tts_per_thousand_characters
            .get(&call.model)
        else {
            cost.unpriced_usage.push(format!(
                "ElevenLabs model '{}' has no configured price",
                call.model
            ));
            continue;
        };
        let amount = call.input_characters as f64 / 1_000.0 * rate;
        add_cost(&mut cost, "elevenlabs", &call.model, amount);
    }

    cost.estimated_total = rounded(cost.by_provider.values().sum());
    cost.pricing_complete = cost.unpriced_usage.is_empty();
    cost
}

fn add_cost(cost: &mut RunCostMetrics, provider: &str, model: &str, amount: f64) {
    *cost.by_provider.entry(provider.to_string()).or_default() += amount;
    *cost.by_model.entry(model.to_string()).or_default() += amount;
    cost.by_provider
        .values_mut()
        .for_each(|value| *value = rounded(*value));
    cost.by_model
        .values_mut()
        .for_each(|value| *value = rounded(*value));
}

fn rounded(value: f64) -> f64 {
    (value * 100_000_000.0).round() / 100_000_000.0
}

fn summarize_model_usage(calls: &[ModelCallMetrics]) -> ModelUsageMetrics {
    let mut summary = ModelUsageMetrics::default();
    for call in calls {
        add_call(&mut summary.total, call);
        add_call(
            summary
                .by_pipeline_stage
                .entry(pipeline_stage(&call.stage).to_string())
                .or_default(),
            call,
        );
        add_call(
            summary.by_model.entry(call.model.clone()).or_default(),
            call,
        );
    }
    summary
}

fn add_call(usage: &mut TokenUsageMetrics, call: &ModelCallMetrics) {
    usage.calls += 1;
    if call.success {
        usage.successful_calls += 1;
    } else {
        usage.failed_calls += 1;
    }
    if call.input_tokens.is_some() || call.output_tokens.is_some() {
        usage.calls_with_usage += 1;
    }
    usage.input_tokens += call.input_tokens.unwrap_or_default();
    usage.cached_input_tokens += call.cached_input_tokens.unwrap_or_default();
    usage.output_tokens += call.output_tokens.unwrap_or_default();
    usage.total_tokens = usage.input_tokens + usage.output_tokens;
}

fn pipeline_stage(stage: &str) -> &'static str {
    if stage == "story" {
        return "story";
    }
    if stage == "planner" {
        "exploration-planning"
    } else if stage.starts_with("investigator:") {
        "investigation"
    } else if stage == "synthesis" {
        "technical-report"
    } else if stage == "segmentation" {
        "scene-plan"
    } else if stage.starts_with("animation_generation.") {
        "animation-generation"
    } else {
        "other"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model_call(
        stage: &str,
        model: &str,
        success: bool,
        input: u64,
        output: u64,
    ) -> ModelCallMetrics {
        ModelCallMetrics {
            stage: stage.to_string(),
            model: model.to_string(),
            reasoning_effort: "none".to_string(),
            elapsed_ms: 10,
            success,
            timed_out: false,
            service_tier: None,
            response_status: Some("completed".to_string()),
            incomplete: false,
            input_tokens: Some(input),
            cached_input_tokens: Some(input / 2),
            output_tokens: Some(output),
            error: None,
        }
    }

    #[test]
    fn finish_summarizes_model_tokens_by_pipeline_stage_and_model() {
        let recorder = MetricsRecorder::new(None);
        recorder.record_model_call(model_call(
            "investigator:context",
            "test-model",
            true,
            100,
            20,
        ));
        recorder.record_model_call(model_call("segmentation", "test-model", false, 50, 10));

        let metrics = recorder.finish(Duration::from_secs(1));

        assert_eq!(metrics.model_usage.total.calls, 2);
        assert_eq!(metrics.model_usage.total.successful_calls, 1);
        assert_eq!(metrics.model_usage.total.failed_calls, 1);
        assert_eq!(metrics.model_usage.total.input_tokens, 150);
        assert_eq!(metrics.model_usage.total.cached_input_tokens, 75);
        assert_eq!(metrics.model_usage.total.output_tokens, 30);
        assert_eq!(metrics.model_usage.total.total_tokens, 180);
        assert_eq!(
            metrics.model_usage.by_pipeline_stage["investigation"].total_tokens,
            120
        );
        assert_eq!(
            metrics.model_usage.by_pipeline_stage["scene-plan"].total_tokens,
            60
        );
        assert_eq!(metrics.model_usage.by_model["test-model"].total_tokens, 180);
        assert!(!metrics.cost.pricing_complete);
    }

    #[test]
    fn finish_estimates_combined_openai_and_elevenlabs_cost() {
        let recorder = MetricsRecorder::new(None);
        recorder.record_model_call(model_call(
            "animation_generation.scene-1",
            "gpt-6.1-sol",
            true,
            1_000_000,
            1_000_000,
        ));
        recorder.record_tts_call(TtsCallMetrics {
            stage: "tts".to_string(),
            elapsed_ms: 10,
            success: true,
            timed_out: false,
            provider: "elevenlabs".to_string(),
            model: "eleven_multilingual_v2".to_string(),
            voice: "voice".to_string(),
            response_format: "mp3".to_string(),
            input_characters: 1_000,
            output_bytes: Some(100),
            aligned_words: None,
            duration_ms: None,
            error: None,
        });

        let metrics = recorder.finish(Duration::from_secs(1));

        assert!(metrics.cost.pricing_complete);
        assert_eq!(metrics.cost.by_provider["openai"], 11.05);
        assert_eq!(metrics.cost.by_provider["elevenlabs"], 0.1);
        assert_eq!(metrics.cost.estimated_total, 11.15);
    }

    #[test]
    fn luna_cost_uses_discounted_cached_input() {
        let recorder = MetricsRecorder::new(None);
        recorder.record_model_call(model_call("segmentation", "gpt-6-luna", true, 2_000, 1_000));
        let metrics = recorder.finish(Duration::ZERO);
        assert!(metrics.cost.pricing_complete);
        assert!((metrics.cost.estimated_total - 0.00061).abs() < 1e-10);
    }

    #[test]
    fn recorded_tier_controls_cost_even_after_a_downgrade() {
        for (tier, expected) in [
            ("ultrafast", 0.03315),
            ("fast", 0.0221),
            ("priority", 0.0221),
            ("default", 0.01105),
        ] {
            let mut call = model_call("story", "gpt-6.2-sol", true, 1000, 1000);
            call.service_tier = Some(tier.into());
            let cost = summarize_cost(&[call], &[], &PricingConfig::default());
            assert!(cost.pricing_complete);
            assert_eq!(cost.estimated_total, expected);
        }
        let mut call = model_call("repair", "gpt-6-luna", true, 2000, 1000);
        call.service_tier = Some("fast".into());
        assert_eq!(
            summarize_cost(&[call], &[], &PricingConfig::default()).estimated_total,
            0.00122
        );
    }

    #[test]
    fn missing_usage_or_rate_marks_cost_as_incomplete() {
        let recorder = MetricsRecorder::new(None);
        let mut call = model_call("script", "unknown-model", true, 10, 10);
        call.input_tokens = None;
        call.output_tokens = None;
        recorder.record_model_call(call);

        let metrics = recorder.finish(Duration::ZERO);

        assert!(!metrics.cost.pricing_complete);
        assert_eq!(metrics.cost.estimated_total, 0.0);
        assert_eq!(metrics.cost.unpriced_usage.len(), 1);
    }
}
