use crate::config::TtsConfig;
use crate::metrics::{MetricsRecorder, TtsCallMetrics};
use anyhow::{Context, Result, anyhow, bail};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

#[cfg(target_os = "macos")]
mod macos;

#[derive(Clone, Copy, Debug, clap::ValueEnum)]
pub enum LocalTts {
    Macos,
    Elevenlabs,
}

pub(crate) fn premium_voice(name: &str) -> bool {
    name.eq_ignore_ascii_case("zoe") || name.eq_ignore_ascii_case("ava")
}

pub fn prepare_local(config: &mut TtsConfig, requested: Option<LocalTts>) -> Result<()> {
    let has_key = std::env::var(&config.api_key_env).is_ok_and(|v| !v.trim().is_empty());
    let use_mac = match requested {
        Some(LocalTts::Macos) => true,
        Some(LocalTts::Elevenlabs) => false,
        None => cfg!(target_os = "macos") && !has_key,
    };
    if use_mac {
        #[cfg(not(target_os = "macos"))]
        bail!("Apple narration requires macOS. Set ELEVENLABS_API_KEY to use ElevenLabs.");
        #[cfg(target_os = "macos")]
        {
            let name =
                (config.voice != TtsConfig::default().voice).then_some(config.voice.as_str());
            let voice = macos::select_voice(name)?;
            config.macos_voice = Some(voice);
            eprintln!(
                "Using {} Premium on this Mac. Personal, non-commercial use only. Do not share publicly.",
                voice.rsplit('.').next().unwrap()
            );
        }
    } else {
        config.macos_voice = None;
        anyhow::ensure!(
            has_key,
            "Export {} before generating narration with ElevenLabs",
            config.api_key_env
        );
    }
    Ok(())
}

pub fn narration_extension(config: &TtsConfig) -> Result<&'static str> {
    if config.macos_voice.is_some() {
        Ok("wav")
    } else {
        extension_for_format(&config.response_format)
    }
}

pub const MAX_INPUT_CHARACTERS: usize = 10_000;
pub const SUPPORTED_FORMATS: [&str; 6] = [
    "mp3_22050_32",
    "mp3_44100_32",
    "mp3_44100_64",
    "mp3_44100_96",
    "mp3_44100_128",
    "mp3_44100_192",
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CharacterAlignment {
    pub characters: Vec<String>,
    pub character_start_times_seconds: Vec<f64>,
    pub character_end_times_seconds: Vec<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WordTiming {
    pub text: String,
    pub start_seconds: f64,
    pub end_seconds: f64,
    pub alignment_start: usize,
    pub alignment_end: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct NarrationTiming {
    pub schema_version: u32,
    pub provider: String,
    pub model: String,
    pub voice: String,
    pub output_format: String,
    pub duration_seconds: f64,
    pub source_character_count: usize,
    pub alignment: CharacterAlignment,
    pub words: Vec<WordTiming>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub estimated_word_timings: bool,
    pub normalized_alignment: Option<CharacterAlignment>,
    pub normalized_words: Vec<WordTiming>,
}

#[derive(Debug)]
pub struct SynthesisResult {
    pub audio: Vec<u8>,
    pub timing: NarrationTiming,
}

pub async fn synthesize(
    config: &TtsConfig,
    narration: &str,
    available: Duration,
    metrics: &MetricsRecorder,
) -> Result<SynthesisResult> {
    validate_config(config)?;
    let started = Instant::now();
    let result = match config.macos_voice {
        #[cfg(target_os = "macos")]
        Some(voice) => {
            validate_narration(narration)?;
            let timeout = available.min(Duration::from_secs(config.request_timeout_seconds));
            let result = macos::synthesize(voice, narration, config.speed, timeout);
            metrics.record_tts_call(TtsCallMetrics {
                stage: "tts".into(),
                elapsed_ms: started.elapsed().as_millis(),
                success: result.is_ok(),
                timed_out: result.is_err() && started.elapsed() >= timeout,
                provider: "macos".into(),
                model: "AVSpeechSynthesizer".into(),
                voice: voice.into(),
                response_format: "wav".into(),
                input_characters: narration.chars().count(),
                output_bytes: result.as_ref().ok().map(|r| r.audio.len()),
                aligned_words: None,
                duration_ms: result
                    .as_ref()
                    .ok()
                    .map(|r| (r.timing.duration_seconds * 1000.).round() as u64),
                error: result.as_ref().err().map(ToString::to_string),
            });
            result
        }
        #[cfg(not(target_os = "macos"))]
        Some(_) => bail!("Apple narration requires macOS"),
        None => {
            ElevenLabsTtsClient::from_config(config.clone())?
                .synthesize("tts", narration, available, metrics)
                .await
        }
    };
    metrics.record_phase("tts", started.elapsed());
    let result = result?;
    let timing = &result.timing;
    metrics.update(|run| {
        run.tts.generated = true;
        run.tts.provider = Some(timing.provider.clone());
        run.tts.model = Some(timing.model.clone());
        run.tts.voice = Some(timing.voice.clone());
        run.tts.response_format = Some(timing.output_format.clone());
        run.tts.input_characters = timing.source_character_count;
        run.tts.output_bytes = result.audio.len();
        run.tts.timing_generated = true;
        run.tts.aligned_words = if timing.estimated_word_timings {
            0
        } else {
            timing.words.len()
        };
        run.tts.duration_ms = Some((timing.duration_seconds * 1_000.0).round() as u64);
    });
    Ok(result)
}

#[derive(Clone)]
pub struct ElevenLabsTtsClient {
    http: reqwest::Client,
    config: TtsConfig,
    api_key: String,
}

#[derive(Debug, Deserialize)]
struct ElevenLabsTimingResponse {
    audio_base64: String,
    alignment: Option<CharacterAlignment>,
    normalized_alignment: Option<CharacterAlignment>,
}

impl ElevenLabsTtsClient {
    pub fn from_config(config: TtsConfig) -> Result<Self> {
        validate_config(&config)?;
        let api_key = std::env::var(&config.api_key_env).with_context(|| {
            format!(
                "{} is not set; export an ElevenLabs API key before generating narration audio",
                config.api_key_env
            )
        })?;
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(config.request_timeout_seconds))
            .build()?;
        Ok(Self {
            http,
            config,
            api_key,
        })
    }

    pub async fn synthesize(
        &self,
        stage: &str,
        narration: &str,
        available: Duration,
        metrics: &MetricsRecorder,
    ) -> Result<SynthesisResult> {
        let started = Instant::now();
        let input_characters = narration.chars().count();
        if let Err(error) = validate_narration(narration) {
            self.record_call(
                metrics,
                stage,
                started,
                input_characters,
                false,
                &error.to_string(),
            );
            return Err(error);
        }
        if available.is_zero() {
            let error = format!("no time remains for {stage}");
            self.record_call(metrics, stage, started, input_characters, true, &error);
            bail!(error);
        }

        let timeout = available.min(Duration::from_secs(self.config.request_timeout_seconds));
        let request = json!({
            "text": narration,
            "model_id": self.config.model,
            "voice_settings": {
                "speed": self.config.speed,
            },
        });

        let result = tokio::time::timeout(timeout, self.send(request, narration)).await;
        match result {
            Err(_) => {
                let error = format!("timed out after {} ms", timeout.as_millis());
                self.record_call(metrics, stage, started, input_characters, true, &error);
                bail!("{stage} {error}");
            }
            Ok(Err(error)) => {
                let timed_out = error
                    .downcast_ref::<reqwest::Error>()
                    .is_some_and(reqwest::Error::is_timeout);
                self.record_call(
                    metrics,
                    stage,
                    started,
                    input_characters,
                    timed_out,
                    &error.to_string(),
                );
                Err(error)
            }
            Ok(Ok(result)) => {
                metrics.record_tts_call(TtsCallMetrics {
                    stage: stage.to_string(),
                    elapsed_ms: started.elapsed().as_millis(),
                    success: true,
                    timed_out: false,
                    provider: "elevenlabs".to_string(),
                    model: self.config.model.clone(),
                    voice: self.config.voice.clone(),
                    response_format: self.config.response_format.clone(),
                    input_characters,
                    output_bytes: Some(result.audio.len()),
                    aligned_words: Some(result.timing.words.len()),
                    duration_ms: Some((result.timing.duration_seconds * 1_000.0).round() as u64),
                    error: None,
                });
                Ok(result)
            }
        }
    }

    fn record_call(
        &self,
        metrics: &MetricsRecorder,
        stage: &str,
        started: Instant,
        input_characters: usize,
        timed_out: bool,
        error: &str,
    ) {
        metrics.record_tts_call(TtsCallMetrics {
            stage: stage.to_string(),
            elapsed_ms: started.elapsed().as_millis(),
            success: false,
            timed_out,
            provider: "elevenlabs".to_string(),
            model: self.config.model.clone(),
            voice: self.config.voice.clone(),
            response_format: self.config.response_format.clone(),
            input_characters,
            output_bytes: None,
            aligned_words: None,
            duration_ms: None,
            error: Some(error.to_string()),
        });
    }

    async fn send(&self, request: Value, narration: &str) -> Result<SynthesisResult> {
        let url = format!(
            "{}/text-to-speech/{}/with-timestamps",
            self.config.base_url.trim_end_matches('/'),
            self.config.voice
        );
        let response = self
            .http
            .post(url)
            .query(&[("output_format", self.config.response_format.as_str())])
            .header("xi-api-key", &self.api_key)
            .json(&request)
            .send()
            .await?;
        let status = response.status();
        if !status.is_success() {
            let body = response.text().await?;
            let message = elevenlabs_error_message(&body);
            bail!("ElevenLabs speech API returned {status}: {message}");
        }

        let response: ElevenLabsTimingResponse = response
            .json()
            .await
            .context("ElevenLabs speech API returned invalid timing JSON")?;
        build_synthesis_result(response, &self.config, narration)
    }
}

fn build_synthesis_result(
    response: ElevenLabsTimingResponse,
    config: &TtsConfig,
    narration: &str,
) -> Result<SynthesisResult> {
    let alignment = response.alignment.ok_or_else(|| {
        anyhow!("ElevenLabs speech response did not contain original-text alignment")
    })?;
    validate_alignment(&alignment, "original")?;
    if let Some(normalized) = &response.normalized_alignment {
        validate_alignment(normalized, "normalized")?;
    }

    let audio = BASE64_STANDARD
        .decode(response.audio_base64)
        .context("ElevenLabs speech response contained invalid base64 audio")?;
    if audio.is_empty() {
        bail!("ElevenLabs speech response contained empty audio");
    }

    let words = derive_word_timings(&alignment);
    let normalized_words = response
        .normalized_alignment
        .as_ref()
        .map(derive_word_timings)
        .unwrap_or_default();
    let duration_seconds = response
        .normalized_alignment
        .as_ref()
        .unwrap_or(&alignment)
        .character_end_times_seconds
        .last()
        .copied()
        .unwrap_or_default();

    Ok(SynthesisResult {
        audio,
        timing: NarrationTiming {
            schema_version: 1,
            provider: "elevenlabs".to_string(),
            model: config.model.clone(),
            voice: config.voice.clone(),
            output_format: config.response_format.clone(),
            duration_seconds,
            source_character_count: narration.chars().count(),
            alignment,
            words,
            estimated_word_timings: false,
            normalized_alignment: response.normalized_alignment,
            normalized_words,
        },
    })
}

fn elevenlabs_error_message(body: &str) -> String {
    serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|value| {
            value
                .pointer("/detail/message")
                .and_then(Value::as_str)
                .or_else(|| value.get("detail").and_then(Value::as_str))
                .map(str::to_owned)
        })
        .unwrap_or_else(|| body.chars().take(500).collect())
}

pub fn validate_config(config: &TtsConfig) -> Result<()> {
    if config.macos_voice.is_some() {
        anyhow::ensure!(
            (0.7..=1.2).contains(&config.speed) && config.request_timeout_seconds > 0,
            "macOS narration requires speed 0.7–1.2 and a positive timeout"
        );
        return Ok(());
    }
    if config.model.trim().is_empty() {
        bail!("TTS model cannot be empty");
    }
    if config.voice.trim().is_empty() {
        bail!("TTS voice ID cannot be empty");
    }
    if config.voice.contains(['/', '?', '#']) {
        bail!("TTS voice ID contains invalid URL path characters");
    }
    if !SUPPORTED_FORMATS.contains(&config.response_format.as_str()) {
        bail!(
            "unsupported ElevenLabs TTS response format '{}'; expected one of {}",
            config.response_format,
            SUPPORTED_FORMATS.join(", ")
        );
    }
    if !(0.7..=1.2).contains(&config.speed) {
        bail!("ElevenLabs TTS speed must be between 0.7 and 1.2");
    }
    if config.request_timeout_seconds == 0 {
        bail!("TTS request timeout must be greater than zero");
    }
    Ok(())
}

pub fn validate_narration(narration: &str) -> Result<()> {
    let narration = narration.trim();
    if narration.is_empty() {
        bail!("narration script is empty");
    }
    let characters = narration.chars().count();
    if characters > MAX_INPUT_CHARACTERS {
        bail!(
            "narration contains {characters} characters; Codeclip limits narration requests to {MAX_INPUT_CHARACTERS} characters"
        );
    }
    Ok(())
}

pub fn validate_alignment(alignment: &CharacterAlignment, label: &str) -> Result<()> {
    let characters = alignment.characters.len();
    if characters == 0 {
        bail!("{label} alignment is empty");
    }
    if alignment.character_start_times_seconds.len() != characters
        || alignment.character_end_times_seconds.len() != characters
    {
        bail!(
            "{label} alignment arrays have different lengths: characters={characters}, starts={}, ends={}",
            alignment.character_start_times_seconds.len(),
            alignment.character_end_times_seconds.len()
        );
    }

    let mut previous_start = 0.0;
    for (index, (&start, &end)) in alignment
        .character_start_times_seconds
        .iter()
        .zip(&alignment.character_end_times_seconds)
        .enumerate()
    {
        if !start.is_finite() || !end.is_finite() || start < 0.0 || end < start {
            bail!("{label} alignment has invalid timing at index {index}");
        }
        if index > 0 && start < previous_start {
            bail!("{label} alignment is not ordered at index {index}");
        }
        previous_start = start;
    }
    Ok(())
}

pub fn derive_word_timings(alignment: &CharacterAlignment) -> Vec<WordTiming> {
    let mut words = Vec::new();
    let mut word_start = None;

    for (index, value) in alignment.characters.iter().enumerate() {
        if value.chars().all(char::is_whitespace) {
            if let Some(start) = word_start.take() {
                words.push(word_timing(alignment, start, index));
            }
        } else if word_start.is_none() {
            word_start = Some(index);
        }
    }
    if let Some(start) = word_start {
        words.push(word_timing(alignment, start, alignment.characters.len()));
    }

    words
}

fn word_timing(alignment: &CharacterAlignment, start: usize, end: usize) -> WordTiming {
    WordTiming {
        text: alignment.characters[start..end].concat(),
        start_seconds: alignment.character_start_times_seconds[start],
        end_seconds: alignment.character_end_times_seconds[end - 1],
        alignment_start: start,
        alignment_end: end,
    }
}

pub fn extension_for_format(format: &str) -> Result<&'static str> {
    if format.starts_with("mp3_") {
        Ok("mp3")
    } else {
        bail!("unsupported ElevenLabs TTS response format '{format}'")
    }
}

pub fn load_narration_timing(path: &Path) -> Result<NarrationTiming> {
    let contents = fs::read_to_string(path)
        .with_context(|| format!("failed to read narration timing {}", path.display()))?;
    let timing: NarrationTiming = serde_json::from_str(&contents)
        .with_context(|| format!("failed to parse narration timing {}", path.display()))?;
    if timing.schema_version != 1 {
        bail!(
            "unsupported narration timing schema {}",
            timing.schema_version
        );
    }
    if !matches!(timing.provider.as_str(), "elevenlabs" | "macos") {
        bail!(
            "unsupported narration timing provider '{}'",
            timing.provider
        );
    }
    validate_alignment(&timing.alignment, "original")?;
    if let Some(normalized) = &timing.normalized_alignment {
        validate_alignment(normalized, "normalized")?;
    }
    Ok(timing)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alignment(text: &str, step: f64) -> CharacterAlignment {
        let characters = text
            .chars()
            .map(|value| value.to_string())
            .collect::<Vec<_>>();
        CharacterAlignment {
            character_start_times_seconds: (0..characters.len())
                .map(|index| index as f64 * step)
                .collect(),
            character_end_times_seconds: (1..=characters.len())
                .map(|index| index as f64 * step)
                .collect(),
            characters,
        }
    }

    #[test]
    fn default_config_is_valid() {
        let config = TtsConfig::default();
        validate_config(&config).unwrap();
        assert_eq!(config.model, "eleven_v4");
        assert_eq!(config.voice, "r1KmysJdVYZjJCm4mL3b");
        assert_eq!(
            crate::config::PricingConfig::default().elevenlabs_tts_per_thousand_characters
                [&config.model],
            0.08
        );
    }

    #[test]
    fn rejects_empty_and_oversized_narration() {
        assert!(validate_narration("   ").is_err());
        let oversized = "a".repeat(MAX_INPUT_CHARACTERS + 1);
        assert!(validate_narration(&oversized).is_err());
    }

    #[test]
    fn character_limit_counts_unicode_characters_not_bytes() {
        let narration = "é".repeat(MAX_INPUT_CHARACTERS);
        validate_narration(&narration).unwrap();
    }

    #[test]
    fn validates_elevenlabs_format_and_speed() {
        let mut config = TtsConfig {
            response_format: "mp3".to_string(),
            ..TtsConfig::default()
        };
        assert!(validate_config(&config).is_err());

        config.response_format = "mp3_44100_128".to_string();
        config.speed = 1.3;
        assert!(validate_config(&config).is_err());
    }

    #[test]
    fn derives_word_timings_from_character_alignment() {
        let alignment = alignment("A codebase is not files.", 0.05);
        let words = derive_word_timings(&alignment);

        assert_eq!(
            words
                .iter()
                .map(|word| word.text.as_str())
                .collect::<Vec<_>>(),
            vec!["A", "codebase", "is", "not", "files."]
        );
        assert_eq!(words[1].alignment_start, 2);
        assert_eq!(words[1].alignment_end, 10);
        assert!((words[1].start_seconds - 0.1).abs() < f64::EPSILON);
        assert!((words[1].end_seconds - 0.5).abs() < f64::EPSILON);
    }

    #[test]
    fn rejects_malformed_alignment() {
        let mut alignment = alignment("hello", 0.05);
        alignment.character_end_times_seconds.pop();

        assert!(validate_alignment(&alignment, "original").is_err());
    }

    #[test]
    fn parses_audio_and_both_alignment_views_from_provider_response() {
        let response = ElevenLabsTimingResponse {
            audio_base64: BASE64_STANDARD.encode(b"fake mp3"),
            alignment: Some(alignment("Version 3", 0.1)),
            normalized_alignment: Some(alignment("Version three", 0.1)),
        };

        let result = build_synthesis_result(response, &TtsConfig::default(), "Version 3").unwrap();

        assert_eq!(result.audio, b"fake mp3");
        assert_eq!(result.timing.words[1].text, "3");
        assert_eq!(result.timing.normalized_words[1].text, "three");
        assert!((result.timing.duration_seconds - 1.3).abs() < f64::EPSILON);
        assert_eq!(result.timing.source_character_count, 9);
    }
}
