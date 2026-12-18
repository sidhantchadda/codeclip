//! One boundary-only model call; the harness owns text, coverage and all timing.
use crate::{
    config::{RunConfig, ScenePlanningMode},
    deadline::RunDeadline,
    metrics::MetricsRecorder,
    openai::OpenAiClient,
    scene_plan::{
        ScenePlan, generate_paragraph_scene_plan, plan_from_word_ends, record_scene_plan_metrics,
    },
    tts::NarrationTiming,
};
use anyhow::{Result, bail};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize)]
struct Sentence {
    id: usize,
    text: String,
    end_word: u32,
    start_seconds: f64,
    end_seconds: f64,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Segments {
    /// Inclusive final sentence ID for each consecutive group, starting at sentence 1.
    end_sentence_ids: Vec<usize>,
}

fn sentences(narration: &str, timing: &NarrationTiming) -> Result<Vec<Sentence>> {
    if timing.alignment.characters.concat() != narration {
        bail!("Narration alignment does not match the script");
    }
    let words: Vec<_> = narration.split_whitespace().collect();
    if words.is_empty() || timing.words.len() != words.len() {
        bail!("Narration word alignment is missing or inconsistent");
    }
    let mut result = Vec::new();
    let mut start = 0;
    for (i, word) in words.iter().enumerate() {
        let tail = word.trim_end_matches(['"', '”', '\'', ')', ']']);
        let abbreviation = ["Mr.", "Mrs.", "Dr.", "e.g.", "i.e.", "vs."].contains(&tail);
        if (!abbreviation && tail.ends_with(['.', '!', '?'])) || i + 1 == words.len() {
            result.push(Sentence {
                id: result.len() + 1,
                text: words[start..=i].join(" "),
                end_word: (i + 1) as u32,
                start_seconds: timing.words[start].start_seconds,
                end_seconds: timing.words[i].end_seconds,
            });
            start = i + 1;
        }
    }
    Ok(result)
}

fn resolve(
    narration: &str,
    timing: &NarrationTiming,
    sentences: &[Sentence],
    groups: &Segments,
) -> Result<ScenePlan> {
    let mut previous = 0;
    let mut ends = Vec::new();
    for &end in &groups.end_sentence_ids {
        if end <= previous || end > sentences.len() {
            bail!("Segment boundaries must increase and reference existing sentences");
        }
        ends.push(sentences[end - 1].end_word);
        previous = end;
    }
    if previous != sentences.len() || ends.is_empty() {
        bail!("Segmentation must cover every sentence");
    }
    plan_from_word_ends(narration, timing, &ends)
}

pub async fn segment(
    script: Option<&crate::script::NarrationScript>,
    narration: &str,
    timing: &NarrationTiming,
    config: &RunConfig,
    deadline: &RunDeadline,
    metrics: &MetricsRecorder,
) -> Result<(ScenePlan, serde_json::Value)> {
    if let Some(script) = script.filter(|s| {
        s.sections
            .iter()
            .any(|scene| !scene.animation_plan.is_empty())
    }) {
        anyhow::ensure!(
            crate::script::render_script(script) == narration,
            "story text does not match the narrated script"
        );
        anyhow::ensure!(
            timing.alignment.characters.concat() == narration,
            "Narration alignment does not match the story"
        );
        let mut end = 0;
        let mut ends = Vec::new();
        for scene in &script.sections {
            anyhow::ensure!(
                !scene.animation_plan.trim().is_empty() && !scene.spoken_text.trim().is_empty(),
                "incomplete story scene"
            );
            end += scene.spoken_text.split_whitespace().count() as u32;
            ends.push(end);
        }
        let mut plan = plan_from_word_ends(narration, timing, &ends)?;
        for (animation, scene) in plan.animations.iter_mut().zip(&script.sections) {
            animation.animation_plan = Some(scene.animation_plan.clone());
            animation.selection.brief.visual_goal = scene.animation_plan.clone();
        }
        record_scene_plan_metrics(metrics, &plan, "story_scenes");
        return Ok((
            plan,
            serde_json::json!({"mode":"story_scenes","model_calls":0}),
        ));
    }
    if config.scene_planning.mode == ScenePlanningMode::Paragraphs {
        let plan = generate_paragraph_scene_plan(narration, timing)?;
        record_scene_plan_metrics(metrics, &plan, "deterministic_paragraphs");
        return Ok((
            plan,
            serde_json::json!({"mode": "paragraphs", "model_calls": 0}),
        ));
    }
    let sentences = sentences(narration, timing)?;
    let client = OpenAiClient::from_config(config.model.clone())?;
    let groups: Segments = client.structured_with_min_output_tokens(
        "segmentation", "Group consecutive sentences into independent visual beats. Aim loosely for 8–15 seconds per group using the supplied audio times. Keep one visual idea per group; a long sentence may stay intact. Return only inclusive end sentence IDs covering all sentences exactly once in order. Do not design visuals, choose layouts, rewrite text, or invent timestamps.",
        &serde_json::to_string(&sentences)?, "sentence_segments",
        deadline.scene_remaining(), metrics, 2000,
    ).await?;
    let plan = resolve(narration, timing, &sentences, &groups)?;
    record_scene_plan_metrics(metrics, &plan, "sentence_segmentation");
    Ok((
        plan,
        serde_json::json!({"mode": "segments", "sentences": sentences, "groups": groups}),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tts::{CharacterAlignment, WordTiming};

    fn fixture(text: &str) -> NarrationTiming {
        let mut cursor = 0;
        let words = text
            .split_whitespace()
            .map(|word| {
                let start = text[cursor..].find(word).unwrap() + cursor;
                cursor = start + word.len();
                WordTiming {
                    text: word.into(),
                    start_seconds: start as f64 * 0.1,
                    end_seconds: cursor as f64 * 0.1,
                    alignment_start: start,
                    alignment_end: cursor,
                }
            })
            .collect();
        NarrationTiming {
            estimated_word_timings: false,
            schema_version: 1,
            provider: "fixture".into(),
            model: "fixture".into(),
            voice: "fixture".into(),
            output_format: "mp3".into(),
            duration_seconds: text.len() as f64 * 0.1,
            source_character_count: text.len(),
            alignment: CharacterAlignment {
                characters: text.chars().map(|c| c.to_string()).collect(),
                character_start_times_seconds: (0..text.len()).map(|i| i as f64 * 0.1).collect(),
                character_end_times_seconds: (1..=text.len()).map(|i| i as f64 * 0.1).collect(),
            },
            words,
            normalized_alignment: None,
            normalized_words: vec![],
        }
    }

    #[tokio::test]
    async fn story_directions_stay_with_their_timed_renderer_jobs() {
        let script = serde_json::from_value(serde_json::json!({
            "target_duration_seconds": 20, "sections": [
                {"spoken_text":"Open it. Read it.", "animation_plan":"Reveal the file contents."},
                {"spoken_text":"Save it.", "animation_plan":"Move the edit to storage."}
            ]
        }))
        .unwrap();
        let narration = crate::script::render_script(&script);
        let timing = fixture(&narration);
        let config = RunConfig::default();
        let (plan, review) = segment(
            Some(&script),
            &narration,
            &timing,
            &config,
            &RunDeadline::new(&config.run),
            &MetricsRecorder::new(None),
        )
        .await
        .unwrap();
        assert_eq!(review["model_calls"], 0);
        assert_eq!(plan.animations.len(), 2);
        assert_eq!(
            plan.beats[1].timing.spoken_start_ms,
            (timing.words[4].start_seconds * 1000.).round() as u64
        );
        let dir = tempfile::tempdir().unwrap();
        let output = crate::renderer::write_gsap_renderer_bundle(
            dir.path(),
            &plan,
            &config.rendering,
            "Technical report.",
            &Default::default(),
        )
        .unwrap();
        let manifest: crate::renderer::GsapRendererManifest =
            serde_json::from_slice(&std::fs::read(output.manifest_path).unwrap()).unwrap();
        for (scene, entry) in script.sections.iter().zip(manifest.animations) {
            let job: crate::renderer::GsapAnimationJob =
                serde_json::from_slice(&std::fs::read(dir.path().join(entry.job_path)).unwrap())
                    .unwrap();
            assert_eq!(job.narration, scene.spoken_text);
            assert_eq!(
                job.animation_plan.as_deref(),
                Some(scene.animation_plan.as_str())
            );
        }
    }

    #[test]
    fn groups_preserve_source_and_exact_audio_coverage() {
        let text = "Dr. Smith opens a file. Then edits it! The tool saves it.";
        let timing = fixture(text);
        let units = sentences(text, &timing).unwrap();
        assert_eq!(units.len(), 3);
        let plan = resolve(
            text,
            &timing,
            &units,
            &Segments {
                end_sentence_ids: vec![1, 3],
            },
        )
        .unwrap();
        assert_eq!(plan.animations.len(), 2);
        assert_eq!(
            plan.beats
                .iter()
                .map(|b| b.narration.as_str())
                .collect::<Vec<_>>()
                .join(" ")
                .split_whitespace()
                .collect::<Vec<_>>(),
            text.split_whitespace().collect::<Vec<_>>()
        );
        assert_eq!(
            plan.animations[0].timing.timeline_end_ms,
            plan.animations[1].timing.timeline_start_ms
        );
        assert_eq!(
            plan.animations[1].timing.timeline_end_ms,
            (timing.duration_seconds * 1000.0).round() as u64
        );
        for ends in [vec![], vec![1], vec![2, 1, 3], vec![1, 1, 3], vec![4]] {
            assert!(
                resolve(
                    text,
                    &timing,
                    &units,
                    &Segments {
                        end_sentence_ids: ends
                    }
                )
                .is_err()
            );
        }
    }
}
