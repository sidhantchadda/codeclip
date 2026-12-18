use crate::config::RunConfig;
use crate::deadline::RunDeadline;
use crate::metrics::MetricsRecorder;
use crate::output::write_metrics;
use crate::renderer::write_gsap_renderer_bundle;
use crate::scene_plan::render_scene_plan;
use crate::tts::{self, load_narration_timing};
use anyhow::{Context, Result};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub struct TtsStageResult {
    pub audio_path: PathBuf,
    pub timing_path: PathBuf,
    pub metrics_path: PathBuf,
    pub elapsed_ms: u128,
}

pub struct ScenePlanStageResult {
    pub scene_plan_path: PathBuf,
    pub review_path: PathBuf,
    pub metrics_path: PathBuf,
    pub elapsed_ms: u128,
}

pub struct VisualSpecStageResult {
    pub manifest_path: PathBuf,
    pub artifact_paths: Vec<PathBuf>,
    pub review_path: PathBuf,
    pub metrics_path: PathBuf,
    pub elapsed_ms: u128,
}

pub async fn run_tts_stage(
    script_path: &Path,
    output_path: &Path,
    metrics_path: &Path,
    config: RunConfig,
) -> Result<TtsStageResult> {
    let narration = fs::read_to_string(script_path)
        .with_context(|| format!("failed to read script {}", script_path.display()))?;
    let deadline = RunDeadline::new(&config.run);
    let metrics = MetricsRecorder::new_with_pricing(
        config.run.target_wall_time_seconds.map(Duration::from_secs),
        config.pricing.clone(),
    );
    let timing_path = output_path.with_file_name("narration-timing.json");

    for path in [output_path, timing_path.as_path(), metrics_path] {
        if let Some(parent) = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            fs::create_dir_all(parent)?;
        }
    }

    let synthesis =
        tts::synthesize(&config.tts, &narration, deadline.tts_remaining(), &metrics).await;
    match synthesis {
        Ok(synthesis) => {
            fs::write(output_path, &synthesis.audio)
                .with_context(|| format!("failed to write audio {}", output_path.display()))?;
            fs::write(&timing_path, serde_json::to_vec_pretty(&synthesis.timing)?)
                .with_context(|| format!("failed to write timing {}", timing_path.display()))?;
            let elapsed = deadline.elapsed();
            write_metrics(metrics_path, &metrics.finish(elapsed))?;
            Ok(TtsStageResult {
                audio_path: output_path.to_path_buf(),
                timing_path,
                metrics_path: metrics_path.to_path_buf(),
                elapsed_ms: elapsed.as_millis(),
            })
        }
        Err(error) => {
            let elapsed = deadline.elapsed();
            write_metrics(metrics_path, &metrics.finish(elapsed))?;
            Err(error)
        }
    }
}

pub async fn run_scene_plan_stage(
    script_path: &Path,
    timing_path: &Path,
    output_path: &Path,
    review_path: &Path,
    metrics_path: &Path,
    config: RunConfig,
) -> Result<ScenePlanStageResult> {
    let narration = fs::read_to_string(script_path)
        .with_context(|| format!("failed to read script {}", script_path.display()))?;
    let timing = load_narration_timing(timing_path)?;
    let deadline = RunDeadline::new(&config.run);
    let metrics = MetricsRecorder::new_with_pricing(
        config.run.target_wall_time_seconds.map(Duration::from_secs),
        config.pricing.clone(),
    );
    let phase = Instant::now();
    let story_path = script_path.with_file_name("story.json");
    let story: Option<crate::story::StoryPackage> = match fs::read(&story_path) {
        Ok(bytes) => Some(serde_json::from_slice(&bytes).context("invalid story checkpoint")?),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error.into()),
    };
    let (plan, review_value) = crate::segmentation::segment(
        story.as_ref().map(|s| &s.script),
        &narration,
        &timing,
        &config,
        &deadline,
        &metrics,
    )
    .await?;
    let sources =
        crate::sources::SourceRegistry::load(script_path.parent().unwrap_or(Path::new(".")))?;
    sources.save(output_path.parent().unwrap_or(Path::new(".")))?;
    let review = serde_json::to_vec_pretty(&review_value)?;
    metrics.record_phase("scene_plan", phase.elapsed());

    for path in [output_path, review_path, metrics_path] {
        if let Some(parent) = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            fs::create_dir_all(parent)?;
        }
    }
    fs::write(review_path, review)
        .with_context(|| format!("failed to write scene review {}", review_path.display()))?;

    let elapsed = deadline.elapsed();
    let final_metrics = metrics.finish(elapsed);
    write_metrics(metrics_path, &final_metrics)?;

    fs::write(output_path, render_scene_plan(&plan)?)
        .with_context(|| format!("failed to write scene plan {}", output_path.display()))?;

    Ok(ScenePlanStageResult {
        scene_plan_path: output_path.to_path_buf(),
        review_path: review_path.to_path_buf(),
        metrics_path: metrics_path.to_path_buf(),
        elapsed_ms: elapsed.as_millis(),
    })
}

pub async fn run_visual_spec_stage(
    scene_plan_path: &Path,
    report_path: &Path,
    output_dir: &Path,
    review_path: &Path,
    metrics_path: &Path,
    config: RunConfig,
) -> Result<VisualSpecStageResult> {
    let sources =
        crate::sources::SourceRegistry::load(scene_plan_path.parent().unwrap_or(Path::new(".")))?;
    let technical_report = crate::sources::load_report(report_path, &sources)?;
    anyhow::ensure!(
        !technical_report.trim().is_empty(),
        "technical report must not be empty"
    );
    let plan = crate::scene_plan::load_scene_plan(scene_plan_path)?;
    if plan.schema_version != 2 || plan.animations.is_empty() || plan.narration_duration_ms == 0 {
        anyhow::bail!("scene plan must be a non-empty, timed schema-version-2 plan");
    }
    let deadline = RunDeadline::new(&config.run);
    let metrics = MetricsRecorder::new_with_pricing(
        config.run.target_wall_time_seconds.map(Duration::from_secs),
        config.pricing.clone(),
    );
    {
        for path in [output_dir, review_path, metrics_path] {
            if let Some(parent) = path
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
            {
                fs::create_dir_all(parent)?;
            }
        }
        fs::create_dir_all(output_dir)?;
        let phase = Instant::now();
        let written = write_gsap_renderer_bundle(
            output_dir,
            &plan,
            &config.rendering,
            &technical_report,
            &sources,
        )?;
        let dir = scene_plan_path.parent().unwrap_or(Path::new("."));
        let audio = if dir.join("narration.wav").exists()
            && (!dir.join("narration.mp3").exists()
                || load_narration_timing(&dir.join("narration-timing.json"))?.provider == "macos")
        {
            dir.join("narration.wav")
        } else {
            dir.join("narration.mp3")
        };
        if audio.exists() {
            crate::animation_generation::bind_narration(&written.manifest_path, &audio)?;
        }
        let animation_count = written.animation_count;
        let animation_duration_ms = written.duration_ms;
        metrics.record_phase("gsap_renderer_jobs", phase.elapsed());
        metrics.update(|run| {
            run.visual_specs.generated = true;
            run.visual_specs.animation_count = animation_count;
            run.visual_specs.total_duration_ms = animation_duration_ms;
            run.visual_specs.quality_passed = true;
            run.visual_specs.stop_reason = Some("gsap_one_shot_jobs".to_string());
        });
        fs::write(
            review_path,
            serde_json::to_vec_pretty(&serde_json::json!({
                "renderer": "gsap",
                "generation_mode": "parallel-one-shot-jobs",
                "generation_model": config.rendering.generation_model,
                "generation_reasoning_effort": config.rendering.generation_reasoning_effort,
                "model_calls": 0,
                "animation_count": animation_count,
                "animation_duration_ms": animation_duration_ms,
            }))?,
        )?;
        let elapsed = deadline.elapsed();
        write_metrics(metrics_path, &metrics.finish(elapsed))?;
        return Ok(VisualSpecStageResult {
            manifest_path: written.manifest_path,
            artifact_paths: written.artifact_paths,
            review_path: review_path.to_path_buf(),
            metrics_path: metrics_path.to_path_buf(),
            elapsed_ms: elapsed.as_millis(),
        });
    }
}
