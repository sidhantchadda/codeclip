use crate::config::RenderingConfig;
use crate::scene_plan::ScenePlan;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Deserialize, Serialize)]
pub struct GsapRendererManifest {
    pub schema_version: u8,
    pub renderer: String,
    pub source_scene_plan_schema_version: u8,
    pub narration_duration_ms: u64,
    #[serde(default)]
    pub source_narration_duration_ms: u64,
    pub theme: String,
    pub generation: AnimationGenerationContract,
    pub animations: Vec<GsapRendererManifestEntry>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct GsapRendererManifestEntry {
    pub id: String,
    pub order: usize,
    pub timeline_start_ms: u64,
    pub timeline_end_ms: u64,
    pub duration_ms: u64,
    pub job_path: String,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct GsapAnimationJob {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub animation_plan: Option<String>,
    pub schema_version: u8,
    pub renderer: String,
    pub id: String,
    pub order: usize,
    pub duration_ms: u64,
    pub timeline_start_ms: u64,
    pub timeline_end_ms: u64,
    pub narration: String,
    #[serde(default)]
    pub technical_report: String,
    #[serde(default)]
    pub source_hints: Vec<crate::sources::SourceHint>,
    #[serde(default)]
    pub previous_context: String,
    #[serde(default)]
    pub next_context: String,
    pub generation: AnimationGenerationContract,
    pub subtitles: Vec<SubtitleJobCue>,
    pub theme: GsapThemeContract,
    pub output_contract: GsapOutputContract,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct AnimationGenerationContract {
    pub mode: String,
    pub model: String,
    pub reasoning_effort: String,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct SubtitleJobCue {
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct GsapThemeContract {
    pub name: String,
    pub primary: String,
    pub secondary: String,
    pub background: String,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct GsapOutputContract {
    pub module: String,
    pub stylesheet: String,
    pub export: String,
    pub isolation: String,
}

pub struct WrittenGsapRendererBundle {
    pub manifest_path: PathBuf,
    pub artifact_paths: Vec<PathBuf>,
    pub animation_count: usize,
    pub duration_ms: u64,
}

/// Writes independent, renderer-ready jobs that can be implemented concurrently in one shot.
pub fn write_gsap_renderer_bundle(
    output_dir: &Path,
    plan: &ScenePlan,
    rendering: &RenderingConfig,
    technical_report: &str,
    sources: &crate::sources::SourceRegistry,
) -> Result<WrittenGsapRendererBundle> {
    sources.save(output_dir)?;
    let jobs_dir = output_dir.join("jobs");
    fs::create_dir_all(&jobs_dir)
        .with_context(|| format!("failed to create GSAP output {}", jobs_dir.display()))?;
    for entry in fs::read_dir(&jobs_dir)? {
        let path = entry?.path();
        if path.is_file()
            && path
                .extension()
                .is_some_and(|extension| extension == "json")
        {
            fs::remove_file(path)?;
        }
    }

    let model_report = sources.model_text(technical_report);
    let report_sources = sources.report_hints(&model_report);
    let mut entries = Vec::with_capacity(plan.animations.len());
    let mut artifact_paths = Vec::with_capacity(plan.animations.len());
    for animation in &plan.animations {
        let order = entries.len() + 1;
        let timeline_end_ms = animation.timing.timeline_end_ms;
        let duration_ms = timeline_end_ms - animation.timing.timeline_start_ms;
        let full_narration = animation
            .beat_orders
            .iter()
            .filter_map(|order| plan.beats.get(order.saturating_sub(1) as usize))
            .map(|beat| beat.narration.trim())
            .collect::<Vec<_>>()
            .join(" ");
        let narration = full_narration;
        let job = GsapAnimationJob {
            animation_plan: animation.animation_plan.clone(),
            schema_version: 1,
            renderer: "gsap".to_string(),
            id: animation.id.clone(),
            order,
            duration_ms,
            timeline_start_ms: animation.timing.timeline_start_ms,
            timeline_end_ms,
            narration: narration.clone(),
            technical_report: model_report.clone(),
            source_hints: report_sources.clone(),
            previous_context: plan
                .beats
                .iter()
                .filter(|b| b.timing.timeline_end_ms <= animation.timing.timeline_start_ms)
                .last()
                .map(|b| b.narration.clone())
                .unwrap_or_default()
                .chars()
                .rev()
                .take(300)
                .collect::<String>()
                .chars()
                .rev()
                .collect(),
            next_context: plan
                .beats
                .iter()
                .find(|b| b.timing.timeline_start_ms >= timeline_end_ms)
                .map(|b| b.narration.chars().take(300).collect())
                .unwrap_or_default(),
            generation: AnimationGenerationContract {
                mode: "one-shot-code".to_string(),
                model: rendering.generation_model.clone(),
                reasoning_effort: rendering.generation_reasoning_effort.clone(),
            },
            subtitles: subtitle_cues(&narration, duration_ms),
            theme: GsapThemeContract {
                name: "dark".to_string(),
                primary: "mint".to_string(),
                secondary: "amber".to_string(),
                background: "shared-dark-gradient".to_string(),
            },
            output_contract: GsapOutputContract {
                module: "visual.ts".to_string(),
                stylesheet: "style.css".to_string(),
                export: "GsapClipVisual default export".to_string(),
                isolation: "query and style only within the provided clip root".to_string(),
            },
        };
        let relative_path = format!("jobs/{:02}-{}.json", order, animation.id);
        let job_path = output_dir.join(&relative_path);
        let mut bytes = serde_json::to_vec_pretty(&job)?;
        bytes.push(b'\n');
        fs::write(&job_path, bytes)?;
        artifact_paths.push(job_path);
        entries.push(GsapRendererManifestEntry {
            id: animation.id.clone(),
            order,
            timeline_start_ms: animation.timing.timeline_start_ms,
            timeline_end_ms,
            duration_ms,
            job_path: relative_path,
        });
    }

    let rendered_duration_ms = entries.last().map_or(0, |entry| entry.timeline_end_ms);
    let manifest = GsapRendererManifest {
        schema_version: 1,
        renderer: "gsap".to_string(),
        source_scene_plan_schema_version: plan.schema_version,
        narration_duration_ms: rendered_duration_ms,
        source_narration_duration_ms: plan.narration_duration_ms,
        theme: "dark".to_string(),
        generation: AnimationGenerationContract {
            mode: "one-shot-code".to_string(),
            model: rendering.generation_model.clone(),
            reasoning_effort: rendering.generation_reasoning_effort.clone(),
        },
        animations: entries,
    };
    let manifest_path = output_dir.join("manifest.json");
    let mut bytes = serde_json::to_vec_pretty(&manifest)?;
    bytes.push(b'\n');
    fs::write(&manifest_path, bytes)?;
    Ok(WrittenGsapRendererBundle {
        manifest_path,
        artifact_paths,
        animation_count: manifest.animations.len(),
        duration_ms: manifest.narration_duration_ms,
    })
}

fn subtitle_cues(narration: &str, duration_ms: u64) -> Vec<SubtitleJobCue> {
    let words = narration.split_whitespace().collect::<Vec<_>>();
    if words.is_empty() {
        return Vec::new();
    }
    let mut chunks = Vec::<String>::new();
    let mut current = Vec::new();
    for word in words {
        current.push(word);
        let ends_thought = word.ends_with('.') || word.ends_with('?') || word.ends_with('!');
        if current.len() >= 14 || (ends_thought && current.len() >= 5) {
            chunks.push(current.join(" "));
            current.clear();
        }
    }
    if !current.is_empty() {
        chunks.push(current.join(" "));
    }

    let total_weight = chunks.iter().map(|chunk| chunk.len().max(1)).sum::<usize>();
    let chunk_count = chunks.len();
    let mut cumulative_weight = 0usize;
    let mut start_ms = 0u64;
    chunks
        .into_iter()
        .enumerate()
        .map(|(index, text)| {
            cumulative_weight += text.len().max(1);
            let end_ms = if index + 1 == chunk_count {
                duration_ms
            } else {
                ((cumulative_weight as f64 / total_weight as f64) * duration_ms as f64).round()
                    as u64
            }
            .max(start_ms + 1)
            .min(duration_ms);
            let cue = SubtitleJobCue {
                start_ms,
                end_ms,
                text,
            };
            start_ms = end_ms;
            cue
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene_plan::{
        AnimationBrief, AnimationTiming, AnimationType, BeatTiming, NarrationBeat,
        PlannedAnimation, VisualSelection,
    };

    fn multi_scene_plan(count: usize, duration_ms: u64) -> ScenePlan {
        let beats = (0..count)
            .map(|index| NarrationBeat {
                order: index as u32 + 1,
                narration: format!(
                    "Scene {} explains one complete idea with enough words to truncate.",
                    index + 1
                ),
                boundary: crate::scene_plan::AnimationBoundary::StartNew,
                animation_id: format!("scene-{:02}", index + 1),
                breakpoint_reason: "Test boundary.".to_string(),
                timing: BeatTiming {
                    source_start_character: index * 64,
                    source_end_character: (index + 1) * 64,
                    spoken_start_ms: index as u64 * duration_ms,
                    spoken_end_ms: (index as u64 + 1) * duration_ms,
                    timeline_start_ms: index as u64 * duration_ms,
                    timeline_end_ms: (index as u64 + 1) * duration_ms,
                    duration_ms,
                },
            })
            .collect::<Vec<_>>();
        let animations = (0..count)
            .map(|index| PlannedAnimation {
                animation_plan: None,
                source_ids: Vec::new(),
                id: format!("scene-{:02}", index + 1),
                beat_orders: vec![index as u32 + 1],
                selection: VisualSelection {
                    animation_type: AnimationType::ComposedScene,
                    custom_name: String::new(),
                    why_composed_scene_fails: String::new(),
                    brief: AnimationBrief {
                        visual_goal: "Explain one idea.".to_string(),
                        elements: vec!["Concept".to_string()],
                        motion: vec!["Develop it.".to_string()],
                        continuity_notes: Vec::new(),
                    },
                },
                timing: AnimationTiming {
                    source_start_character: index * 64,
                    source_end_character: (index + 1) * 64,
                    spoken_start_ms: index as u64 * duration_ms,
                    spoken_end_ms: (index as u64 + 1) * duration_ms,
                    timeline_start_ms: index as u64 * duration_ms,
                    timeline_end_ms: (index as u64 + 1) * duration_ms,
                    duration_ms,
                },
            })
            .collect();
        ScenePlan {
            schema_version: 2,
            narration_duration_ms: count as u64 * duration_ms,
            beats,
            animations,
        }
    }

    #[test]
    fn gsap_bundle_writes_one_independent_job_per_animation() {
        let plan = ScenePlan {
            schema_version: 2,
            narration_duration_ms: 2_000,
            beats: vec![NarrationBeat {
                order: 1,
                narration: "A timed paragraph.".to_string(),
                boundary: crate::scene_plan::AnimationBoundary::StartNew,
                animation_id: "paragraph-01".to_string(),
                breakpoint_reason: "Paragraph boundary.".to_string(),
                timing: BeatTiming {
                    source_start_character: 0,
                    source_end_character: 18,
                    spoken_start_ms: 100,
                    spoken_end_ms: 1_800,
                    timeline_start_ms: 0,
                    timeline_end_ms: 2_000,
                    duration_ms: 2_000,
                },
            }],
            animations: vec![PlannedAnimation {
                animation_plan: None,
                source_ids: Vec::new(),
                id: "paragraph-01".to_string(),
                beat_orders: vec![1],
                selection: VisualSelection {
                    animation_type: AnimationType::ComposedScene,
                    custom_name: String::new(),
                    why_composed_scene_fails: String::new(),
                    brief: AnimationBrief {
                        visual_goal: "Explain the paragraph.".to_string(),
                        elements: vec!["Concept".to_string()],
                        motion: vec!["Develop it.".to_string()],
                        continuity_notes: Vec::new(),
                    },
                },
                timing: AnimationTiming {
                    source_start_character: 0,
                    source_end_character: 18,
                    spoken_start_ms: 100,
                    spoken_end_ms: 1_800,
                    timeline_start_ms: 0,
                    timeline_end_ms: 2_000,
                    duration_ms: 2_000,
                },
            }],
        };
        let directory = tempfile::tempdir().unwrap();

        let rendering = RenderingConfig::default();
        let written = write_gsap_renderer_bundle(
            directory.path(),
            &plan,
            &rendering,
            "Report fixture",
            &crate::sources::SourceRegistry::default(),
        )
        .unwrap();
        let manifest: serde_json::Value =
            serde_json::from_slice(&fs::read(&written.manifest_path).unwrap()).unwrap();
        let job: serde_json::Value =
            serde_json::from_slice(&fs::read(&written.artifact_paths[0]).unwrap()).unwrap();

        assert_eq!(manifest["renderer"], "gsap");
        assert_eq!(manifest["generation"]["model"], "gpt-6.2-sol");
        assert_eq!(manifest["animations"][0]["duration_ms"], 2_000);
        assert_eq!(job["narration"], "A timed paragraph.");
        assert_eq!(job["generation"]["model"], "gpt-6.2-sol");
        assert_eq!(job["technical_report"], "Report fixture");
        assert_eq!(job["generation"]["mode"], "one-shot-code");
        assert_eq!(job["output_contract"]["module"], "visual.ts");
    }

    #[test]
    fn subtitle_chunks_are_short_contiguous_and_fill_the_clip() {
        let cues = subtitle_cues(
            "This sentence explains the input clearly. This next sentence explains the transformation without crowding the screen.",
            8_000,
        );
        assert!(cues.len() >= 2);
        assert_eq!(cues.first().unwrap().start_ms, 0);
        assert_eq!(cues.last().unwrap().end_ms, 8_000);
        for pair in cues.windows(2) {
            assert_eq!(pair[0].end_ms, pair[1].start_ms);
        }
        assert!(
            cues.iter()
                .all(|cue| cue.text.split_whitespace().count() <= 14)
        );
    }

    #[tokio::test]
    async fn standalone_animation_resume_carries_sources_without_leaking_destinations_to_jobs() {
        use crate::sources::{SourceDestination, SourceEntry, SourceRegistry};
        let input = tempfile::tempdir().unwrap();
        let output = tempfile::tempdir().unwrap();
        let mut plan = multi_scene_plan(4, 6_000);
        plan.animations[0].source_ids = vec!["E1".into(), "unknown".into()];
        let mut sources = SourceRegistry::default();
        sources.sources.insert(
            "E1".into(),
            SourceEntry {
                label: "Execution".into(),
                display_path: "src/SENTINEL.rs".into(),
                revision: None,
                destination: SourceDestination::LocalFile {
                    path: "/Users/SENTINEL/src/SENTINEL.rs".into(),
                    start_line: 3,
                    end_line: 8,
                },
            },
        );
        for id in ["E2", "E3"] {
            let mut entry = sources.sources["E1"].clone();
            entry.label = format!("Evidence {id}");
            sources.sources.insert(id.into(), entry);
        }
        sources.save(input.path()).unwrap();
        let scene_path = input.path().join("scene-plan.json");
        let report_path = input.path().join("report.md");
        let mut old_plan = serde_json::to_value(&plan).unwrap();
        old_plan["animations"][0]["source_ids"] = serde_json::json!(["E1", "unknown"]);
        fs::write(&scene_path, serde_json::to_vec(&old_plan).unwrap()).unwrap();
        fs::write(
            &report_path,
            "Execution [E1], another concept [E2], invalid [E999]. /Users/SENTINEL/src/SENTINEL.rs https://example.com/PRIVATE",
        )
        .unwrap();
        let result = crate::stages::run_visual_spec_stage(
            &scene_path,
            &report_path,
            output.path(),
            &output.path().join("review.json"),
            &output.path().join("metrics.json"),
            crate::config::RunConfig::default(),
        )
        .await
        .unwrap();
        let copied = SourceRegistry::load(output.path()).unwrap();
        assert_eq!(copied.sources.len(), 3);
        for path in &result.artifact_paths {
            let job_text = fs::read_to_string(path).unwrap();
            assert!(!job_text.contains("SENTINEL"));
            assert!(!job_text.contains("https://"));
            let job: GsapAnimationJob = serde_json::from_str(&job_text).unwrap();
            assert_eq!(
                job.source_hints
                    .iter()
                    .map(|h| h.id.as_str())
                    .collect::<Vec<_>>(),
                vec!["E1", "E2"]
            );
        }
    }

    #[test]
    fn renderer_preserves_all_scenes_and_full_narration() {
        let plan = multi_scene_plan(4, 6_000);
        let directory = tempfile::tempdir().unwrap();
        let rendering = RenderingConfig::default();

        let written = write_gsap_renderer_bundle(
            directory.path(),
            &plan,
            &rendering,
            "Report fixture",
            &crate::sources::SourceRegistry::default(),
        )
        .unwrap();
        let manifest: GsapRendererManifest =
            serde_json::from_slice(&fs::read(written.manifest_path).unwrap()).unwrap();
        let final_job: GsapAnimationJob =
            serde_json::from_slice(&fs::read(&written.artifact_paths[3]).unwrap()).unwrap();

        assert_eq!(manifest.source_narration_duration_ms, 24_000);
        assert_eq!(manifest.narration_duration_ms, 24_000);
        assert_eq!(manifest.animations.len(), 4);
        assert_eq!(final_job.timeline_start_ms, 18_000);
        assert_eq!(final_job.timeline_end_ms, 24_000);
        assert_eq!(final_job.duration_ms, 6_000);
        assert_eq!(final_job.narration, plan.beats[3].narration);
    }
}
