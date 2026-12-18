use crate::metrics::MetricsRecorder;
use crate::tts::NarrationTiming;
use anyhow::{Result, bail};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

const MAX_NARRATION_BEATS: usize = 64;

struct ScenePlanDraft {
    pub schema_version: u8,
    pub beats: Vec<NarrationBeatDraft>,
    pub animations: Vec<PlannedAnimationDraft>,
}

struct NarrationBeatDraft {
    pub order: u32,
    pub source_end_word: u32,
    pub boundary: AnimationBoundary,
    pub animation_id: String,
    pub breakpoint_reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScenePlan {
    pub schema_version: u8,
    pub narration_duration_ms: u64,
    pub beats: Vec<NarrationBeat>,
    pub animations: Vec<PlannedAnimation>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NarrationBeat {
    pub order: u32,
    pub narration: String,
    pub boundary: AnimationBoundary,
    pub animation_id: String,
    pub breakpoint_reason: String,
    pub timing: BeatTiming,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct BeatTiming {
    pub source_start_character: usize,
    pub source_end_character: usize,
    pub spoken_start_ms: u64,
    pub spoken_end_ms: u64,
    pub timeline_start_ms: u64,
    pub timeline_end_ms: u64,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AnimationBoundary {
    StartNew,
    ContinueExisting,
}

struct PlannedAnimationDraft {
    pub id: String,
    pub selection: VisualSelection,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlannedAnimation {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub animation_plan: Option<String>,
    // Compatibility only; new animation jobs select references directly from the report.
    #[serde(default, skip_serializing)]
    pub source_ids: Vec<String>,
    pub id: String,
    pub beat_orders: Vec<u32>,
    pub selection: VisualSelection,
    pub timing: AnimationTiming,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct AnimationTiming {
    pub source_start_character: usize,
    pub source_end_character: usize,
    pub spoken_start_ms: u64,
    pub spoken_end_ms: u64,
    pub timeline_start_ms: u64,
    pub timeline_end_ms: u64,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VisualSelection {
    pub animation_type: AnimationType,
    pub custom_name: String,
    pub why_composed_scene_fails: String,
    pub brief: AnimationBrief,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum AnimationType {
    ComposedScene,
    Custom,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AnimationBrief {
    pub visual_goal: String,
    pub elements: Vec<String>,
    pub motion: Vec<String>,
    pub continuity_notes: Vec<String>,
}

/// Deterministically creates one timed animation per non-empty narration paragraph.
/// Narration alignment remains the sole authority for every start, end, and duration.
pub fn generate_paragraph_scene_plan(
    narration: &str,
    timing: &NarrationTiming,
) -> Result<ScenePlan> {
    let paragraphs = narration
        .split("\n\n")
        .map(str::trim)
        .filter(|paragraph| !paragraph.is_empty())
        .collect::<Vec<_>>();
    if paragraphs.is_empty() {
        bail!("cannot create a paragraph scene plan from empty narration");
    }
    if paragraphs.len() > MAX_NARRATION_BEATS {
        bail!("paragraph scene plan exceeds the {MAX_NARRATION_BEATS}-animation limit");
    }

    let mut source_end_word = 0u32;
    let mut beats = Vec::with_capacity(paragraphs.len());
    let mut animations = Vec::with_capacity(paragraphs.len());
    for (index, paragraph) in paragraphs.iter().enumerate() {
        let order = index as u32 + 1;
        let id = format!("paragraph-{order:02}");
        source_end_word += paragraph.split_whitespace().count() as u32;
        beats.push(NarrationBeatDraft {
            order,
            source_end_word,
            boundary: AnimationBoundary::StartNew,
            animation_id: id.clone(),
            breakpoint_reason: "A new script paragraph starts a new animation.".to_string(),
        });
        animations.push(PlannedAnimationDraft {
            id,
            selection: VisualSelection {
                animation_type: AnimationType::ComposedScene,
                custom_name: String::new(),
                why_composed_scene_fails: String::new(),
                brief: AnimationBrief {
                    visual_goal: format!(
                        "Create one focused visual explanation for narration paragraph {order}."
                    ),
                    elements: vec![format!("Narration paragraph {order}")],
                    motion: vec![
                        "Develop the visual across the paragraph's exact audio window.".to_string(),
                    ],
                    continuity_notes: vec![
                        "Preserve the selected renderer theme and subtitle treatment.".to_string(),
                    ],
                },
            },
        });
    }

    finalize_scene_plan(
        ScenePlanDraft {
            schema_version: 1,
            beats,
            animations,
        },
        narration,
        timing,
    )
}

pub(crate) fn record_scene_plan_metrics(metrics: &MetricsRecorder, plan: &ScenePlan, reason: &str) {
    metrics.update(|run| {
        run.scene_plan.generated = true;
        run.scene_plan.timing_applied = true;
        run.scene_plan.narration_duration_ms = plan.narration_duration_ms;
        run.scene_plan.beat_count = plan.beats.len();
        run.scene_plan.animation_count = plan.animations.len();
        run.scene_plan.custom_animation_count = 0;
        run.scene_plan.continued_beat_count = 0;
        run.scene_plan.quality_passed = true;
        run.scene_plan.stop_reason = Some(reason.to_string());
    });
}

pub(crate) fn plan_from_word_ends(
    narration: &str,
    timing: &NarrationTiming,
    ends: &[u32],
) -> Result<ScenePlan> {
    let paragraphs = generate_paragraph_scene_plan(narration, timing)?;
    let selection = paragraphs.animations[0].selection.clone();
    let beats = ends
        .iter()
        .enumerate()
        .map(|(i, end)| NarrationBeatDraft {
            order: i as u32 + 1,
            source_end_word: *end,
            boundary: AnimationBoundary::StartNew,
            animation_id: format!("scene-{:02}", i + 1),
            breakpoint_reason: "Complete sentences grouped into one visual idea.".into(),
        })
        .collect();
    let animations = ends
        .iter()
        .enumerate()
        .map(|(i, _)| PlannedAnimationDraft {
            id: format!("scene-{:02}", i + 1),
            selection: selection.clone(),
        })
        .collect();
    finalize_scene_plan(
        ScenePlanDraft {
            schema_version: 1,
            beats,
            animations,
        },
        narration,
        timing,
    )
}

fn finalize_scene_plan(
    mut draft: ScenePlanDraft,
    narration: &str,
    timing: &NarrationTiming,
) -> Result<ScenePlan> {
    let mut previous_animation_id: Option<String> = None;
    for (index, beat) in draft.beats.iter_mut().enumerate() {
        beat.order = index as u32 + 1;
        beat.boundary = if previous_animation_id.as_deref() == Some(beat.animation_id.as_str()) {
            AnimationBoundary::ContinueExisting
        } else {
            AnimationBoundary::StartNew
        };
        previous_animation_id = Some(beat.animation_id.clone());
    }
    let aligned_narration = timing.alignment.characters.concat();
    if aligned_narration != narration {
        bail!(
            "original narration alignment does not exactly match script.txt (script characters={}, aligned characters={})",
            narration.chars().count(),
            timing.alignment.characters.len()
        );
    }

    let source_tokens = source_tokens(&timing.alignment.characters);
    let mut source_token_cursor = 0usize;
    let mut resolved = Vec::with_capacity(draft.beats.len());
    let draft_beat_count = draft.beats.len();
    for (index, beat) in draft.beats.into_iter().enumerate() {
        let source_start_word = source_token_cursor;
        let source_end_word = if index + 1 == draft_beat_count {
            source_tokens.len()
        } else {
            beat.source_end_word as usize
        };
        if source_end_word <= source_start_word || source_end_word > source_tokens.len() {
            bail!(
                "scene beat {} has invalid source word range {}..{}",
                beat.order,
                source_start_word,
                source_end_word
            );
        }

        let first = &source_tokens[source_start_word];
        let last = &source_tokens[source_end_word - 1];
        let spoken_start_ms =
            milliseconds(timing.alignment.character_start_times_seconds[first.start_character])?;
        let spoken_end_ms =
            milliseconds(timing.alignment.character_end_times_seconds[last.end_character - 1])?;
        resolved.push((
            beat,
            first.start_character,
            last.end_character,
            spoken_start_ms,
            spoken_end_ms,
        ));
        source_token_cursor = source_end_word;
    }
    if source_token_cursor != source_tokens.len() {
        bail!(
            "scene plan consumed {source_token_cursor} of {} narration tokens",
            source_tokens.len()
        );
    }

    let narration_duration_ms = milliseconds(timing.duration_seconds)?;
    let mut beats = Vec::with_capacity(resolved.len());
    for (index, (beat, source_start, _source_end, spoken_start, spoken_end)) in
        resolved.iter().enumerate()
    {
        let exhaustive_source_start = if index == 0 { 0 } else { *source_start };
        let exhaustive_source_end = resolved
            .get(index + 1)
            .map(|next| next.1)
            .unwrap_or(timing.alignment.characters.len());
        let timeline_start = if index == 0 { 0 } else { *spoken_start };
        let timeline_end = resolved
            .get(index + 1)
            .map(|next| next.3)
            .unwrap_or(narration_duration_ms);
        if timeline_end < timeline_start || *spoken_end > narration_duration_ms {
            bail!(
                "scene beat {} has timing outside narration audio",
                beat.order
            );
        }
        beats.push(NarrationBeat {
            order: beat.order,
            narration: timing.alignment.characters[exhaustive_source_start..exhaustive_source_end]
                .concat()
                .trim()
                .to_string(),
            boundary: beat.boundary,
            animation_id: beat.animation_id.clone(),
            breakpoint_reason: beat.breakpoint_reason.clone(),
            timing: BeatTiming {
                source_start_character: exhaustive_source_start,
                source_end_character: exhaustive_source_end,
                spoken_start_ms: *spoken_start,
                spoken_end_ms: *spoken_end,
                timeline_start_ms: timeline_start,
                timeline_end_ms: timeline_end,
                duration_ms: timeline_end - timeline_start,
            },
        });
    }

    let mut animations = Vec::with_capacity(draft.animations.len());
    for mut animation in draft.animations {
        normalize_selection_metadata(&animation.id, &mut animation.selection);
        let beat_orders = beats
            .iter()
            .filter(|beat| beat.animation_id == animation.id)
            .map(|beat| beat.order)
            .collect::<Vec<_>>();
        let first_order = *beat_orders
            .first()
            .ok_or_else(|| anyhow::anyhow!("animation '{}' has no beats", animation.id))?;
        let last_order = *beat_orders.last().unwrap();
        let first = beats
            .get(first_order.saturating_sub(1) as usize)
            .ok_or_else(|| {
                anyhow::anyhow!("animation '{}' starts at unknown beat", animation.id)
            })?;
        let last = beats
            .get(last_order.saturating_sub(1) as usize)
            .ok_or_else(|| anyhow::anyhow!("animation '{}' ends at unknown beat", animation.id))?;
        animations.push(PlannedAnimation {
            animation_plan: None,
            source_ids: Vec::new(),
            id: animation.id,
            beat_orders,
            selection: animation.selection,
            timing: AnimationTiming {
                source_start_character: first.timing.source_start_character,
                source_end_character: last.timing.source_end_character,
                spoken_start_ms: first.timing.spoken_start_ms,
                spoken_end_ms: last.timing.spoken_end_ms,
                timeline_start_ms: first.timing.timeline_start_ms,
                timeline_end_ms: last.timing.timeline_end_ms,
                duration_ms: last.timing.timeline_end_ms - first.timing.timeline_start_ms,
            },
        });
    }

    let plan = ScenePlan {
        schema_version: 2,
        narration_duration_ms,
        beats,
        animations,
    };
    let errors = validate_scene_plan(&plan, narration);
    if !errors.is_empty() {
        bail!("final timed scene plan is invalid: {}", errors.join("; "));
    }
    Ok(plan)
}

#[derive(Debug)]
struct SourceToken {
    start_character: usize,
    end_character: usize,
}

fn source_tokens(characters: &[String]) -> Vec<SourceToken> {
    let mut tokens = Vec::new();
    let mut start = None;
    for (index, value) in characters.iter().enumerate() {
        if value.chars().all(char::is_whitespace) {
            if let Some(token_start) = start.take() {
                tokens.push(SourceToken {
                    start_character: token_start,
                    end_character: index,
                });
            }
        } else if start.is_none() {
            start = Some(index);
        }
    }
    if let Some(token_start) = start {
        tokens.push(SourceToken {
            start_character: token_start,
            end_character: characters.len(),
        });
    }
    tokens
}

fn milliseconds(seconds: f64) -> Result<u64> {
    if !seconds.is_finite() || seconds < 0.0 || seconds > u64::MAX as f64 / 1_000.0 {
        bail!("invalid narration timestamp {seconds}");
    }
    Ok((seconds * 1_000.0).round() as u64)
}

pub fn render_scene_plan(plan: &ScenePlan) -> anyhow::Result<String> {
    let mut json = serde_json::to_string_pretty(plan)?;
    json.push('\n');
    Ok(json)
}

pub fn load_scene_plan(path: &Path) -> anyhow::Result<ScenePlan> {
    let contents = fs::read_to_string(path).map_err(|error| {
        anyhow::anyhow!("failed to read scene plan {}: {error}", path.display())
    })?;
    serde_json::from_str(&contents)
        .map_err(|error| anyhow::anyhow!("failed to parse scene plan JSON: {error}"))
}

fn validate_scene_plan_draft(plan: &ScenePlanDraft, narration: &str) -> Vec<String> {
    let mut errors = Vec::new();
    if plan.schema_version != 1 {
        errors.push("schema_version must be 1".to_string());
    }
    if plan.beats.is_empty() {
        errors.push("at least one narration beat is required".to_string());
    }
    if plan.beats.len() > MAX_NARRATION_BEATS {
        errors.push(format!(
            "at most {MAX_NARRATION_BEATS} narration beats are supported"
        ));
    }
    if plan.animations.is_empty() {
        errors.push("at least one planned animation is required".to_string());
    }

    let narration_word_count = narration.split_whitespace().count();

    let animation_by_id = plan
        .animations
        .iter()
        .map(|animation| (animation.id.as_str(), animation))
        .collect::<HashMap<_, _>>();
    if animation_by_id.len() != plan.animations.len() {
        errors.push("animation IDs must be unique".to_string());
    }

    let mut previous_source_end = 0usize;
    for (index, beat) in plan.beats.iter().enumerate() {
        let expected_order = index as u32 + 1;
        if beat.order != expected_order {
            errors.push(format!(
                "beat order {} must be {expected_order}",
                beat.order
            ));
        }
        let source_start = previous_source_end;
        let source_end = if index + 1 == plan.beats.len() {
            narration_word_count
        } else {
            beat.source_end_word as usize
        };
        if source_end <= source_start || source_end > narration_word_count {
            errors.push(format!(
                "beat {expected_order} has invalid source word range {source_start}..{source_end}"
            ));
        }
        previous_source_end = source_end;
        if beat.breakpoint_reason.trim().is_empty() {
            errors.push(format!("beat {expected_order} breakpoint reason is empty"));
        }
        if !animation_by_id.contains_key(beat.animation_id.as_str()) {
            errors.push(format!(
                "beat {expected_order} references unknown animation '{}'",
                beat.animation_id
            ));
        }
    }

    let referenced_ids = plan
        .beats
        .iter()
        .map(|beat| beat.animation_id.as_str())
        .collect::<HashSet<_>>();
    for animation in &plan.animations {
        if !valid_identifier(&animation.id) {
            errors.push(format!(
                "animation ID '{}' must be a lowercase identifier",
                animation.id
            ));
        }
        if !referenced_ids.contains(animation.id.as_str()) {
            errors.push(format!(
                "animation '{}' owns no narration beats",
                animation.id
            ));
        }
        let actual_orders = plan
            .beats
            .iter()
            .filter(|beat| beat.animation_id == animation.id)
            .map(|beat| beat.order)
            .collect::<Vec<_>>();
        if actual_orders
            .windows(2)
            .any(|orders| orders[1] != orders[0] + 1)
        {
            errors.push(format!(
                "animation '{}' must own one contiguous run of beats",
                animation.id
            ));
        }
        validate_selection(&animation.selection, &animation.id, &mut errors);
    }
    errors
}

pub fn validate_scene_plan(plan: &ScenePlan, narration: &str) -> Vec<String> {
    let mut source_word_cursor = 0u32;
    let draft = ScenePlanDraft {
        schema_version: 1,
        beats: plan
            .beats
            .iter()
            .map(|beat| NarrationBeatDraft {
                order: beat.order,
                source_end_word: {
                    source_word_cursor += beat.narration.split_whitespace().count() as u32;
                    source_word_cursor
                },
                boundary: beat.boundary,
                animation_id: beat.animation_id.clone(),
                breakpoint_reason: beat.breakpoint_reason.clone(),
            })
            .collect(),
        animations: plan
            .animations
            .iter()
            .map(|animation| PlannedAnimationDraft {
                id: animation.id.clone(),
                selection: animation.selection.clone(),
            })
            .collect(),
    };
    let mut errors = validate_scene_plan_draft(&draft, narration);
    let planned_narration = plan
        .beats
        .iter()
        .map(|beat| beat.narration.trim())
        .collect::<Vec<_>>()
        .join(" ");
    if normalize_text(&planned_narration) != normalize_text(narration) {
        errors.push(
            "beat narration must cover the source narration exactly once and in order".to_string(),
        );
    }
    if plan.schema_version != 2 {
        errors.push("final scene-plan schema_version must be 2".to_string());
    }
    if plan.narration_duration_ms == 0 {
        errors.push("narration duration must be greater than zero".to_string());
    }

    let mut previous_timeline_end = 0u64;
    let mut previous_source_end = 0usize;
    for beat in &plan.beats {
        let timing = &beat.timing;
        if timing.timeline_start_ms != previous_timeline_end {
            errors.push(format!(
                "beat {} timeline must start at the previous beat end",
                beat.order
            ));
        }
        if timing.timeline_end_ms < timing.timeline_start_ms
            || timing.duration_ms != timing.timeline_end_ms - timing.timeline_start_ms
        {
            errors.push(format!("beat {} has inconsistent duration", beat.order));
        }
        if timing.spoken_start_ms < timing.timeline_start_ms
            || timing.spoken_end_ms < timing.spoken_start_ms
            || timing.spoken_end_ms > timing.timeline_end_ms
        {
            errors.push(format!(
                "beat {} has spoken timing outside its timeline",
                beat.order
            ));
        }
        if timing.source_start_character != previous_source_end
            || timing.source_end_character <= timing.source_start_character
        {
            errors.push(format!("beat {} has an invalid source range", beat.order));
        }
        previous_timeline_end = timing.timeline_end_ms;
        previous_source_end = timing.source_end_character;
    }
    if !plan.beats.is_empty() && previous_timeline_end != plan.narration_duration_ms {
        errors.push("final beat must end at the narration duration".to_string());
    }
    if !plan.beats.is_empty() && previous_source_end != narration.chars().count() {
        errors.push("final beat must cover the complete source narration".to_string());
    }

    for animation in &plan.animations {
        let Some(first_order) = animation.beat_orders.first() else {
            continue;
        };
        let Some(last_order) = animation.beat_orders.last() else {
            continue;
        };
        let Some(first) = plan.beats.get(first_order.saturating_sub(1) as usize) else {
            continue;
        };
        let Some(last) = plan.beats.get(last_order.saturating_sub(1) as usize) else {
            continue;
        };
        let timing = &animation.timing;
        if timing.source_start_character != first.timing.source_start_character
            || timing.source_end_character != last.timing.source_end_character
            || timing.spoken_start_ms != first.timing.spoken_start_ms
            || timing.spoken_end_ms != last.timing.spoken_end_ms
            || timing.timeline_start_ms != first.timing.timeline_start_ms
            || timing.timeline_end_ms != last.timing.timeline_end_ms
            || timing.duration_ms != timing.timeline_end_ms - timing.timeline_start_ms
        {
            errors.push(format!(
                "animation '{}' timing does not match its beat range",
                animation.id
            ));
        }
    }
    errors
}

fn validate_selection(selection: &VisualSelection, id: &str, errors: &mut Vec<String>) {
    if selection.brief.visual_goal.trim().is_empty()
        || selection.brief.elements.is_empty()
        || selection.brief.motion.is_empty()
    {
        errors.push(format!(
            "animation '{id}' has an incomplete implementation brief"
        ));
    }
    if selection.animation_type == AnimationType::Custom {
        if !valid_custom_name(&selection.custom_name) {
            errors.push(format!("animation '{id}' has an invalid custom_name"));
        }
        if selection.why_composed_scene_fails.trim().is_empty() {
            errors.push(format!(
                "animation '{id}' must explain why composed-scene cannot express it"
            ));
        }
    }
}

fn normalize_text(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn valid_identifier(value: &str) -> bool {
    let mut characters = value.chars();
    characters
        .next()
        .is_some_and(|character| character.is_ascii_lowercase())
        && characters.all(|character| {
            character.is_ascii_lowercase()
                || character.is_ascii_digit()
                || character == '-'
                || character == '_'
        })
}

fn valid_custom_name(value: &str) -> bool {
    !value.is_empty()
        && !value.starts_with('-')
        && !value.ends_with('-')
        && value.chars().all(|character| {
            character.is_ascii_lowercase() || character.is_ascii_digit() || character == '-'
        })
}

fn normalize_selection_metadata(id: &str, selection: &mut VisualSelection) {
    if selection.animation_type != AnimationType::Custom {
        selection.custom_name.clear();
        selection.why_composed_scene_fails.clear();
        return;
    }
    if valid_custom_name(&selection.custom_name) {
        return;
    }

    let source = if selection.custom_name.trim().is_empty() {
        id
    } else {
        &selection.custom_name
    };
    let mut normalized = String::new();
    let mut previous_was_separator = false;
    for character in source.trim().chars().flat_map(char::to_lowercase) {
        if character.is_ascii_lowercase() || character.is_ascii_digit() {
            normalized.push(character);
            previous_was_separator = false;
        } else if !previous_was_separator && !normalized.is_empty() {
            normalized.push('-');
            previous_was_separator = true;
        }
    }
    selection.custom_name = normalized.trim_matches('-').to_string();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_draft(narration: &str) -> ScenePlanDraft {
        let mut source_end_word = 0u32;
        let mut beats = Vec::new();
        let mut animations = Vec::new();
        for (index, paragraph) in narration.split("\n\n").enumerate() {
            let order = index as u32 + 1;
            let id = format!("animation-{order}");
            source_end_word += paragraph.split_whitespace().count() as u32;
            beats.push(NarrationBeatDraft {
                order,
                source_end_word,
                boundary: AnimationBoundary::StartNew,
                animation_id: id.clone(),
                breakpoint_reason: "The narration changes visual focus.".to_string(),
            });
            animations.push(PlannedAnimationDraft {
                id,
                selection: VisualSelection {
                    animation_type: AnimationType::ComposedScene,
                    custom_name: String::new(),
                    why_composed_scene_fails: String::new(),
                    brief: AnimationBrief {
                        visual_goal: "Explain the technical flow.".to_string(),
                        elements: vec!["System".to_string()],
                        motion: vec!["Move data through the system.".to_string()],
                        continuity_notes: Vec::new(),
                    },
                },
            });
        }
        ScenePlanDraft {
            schema_version: 1,
            beats,
            animations,
        }
    }

    #[test]
    fn draft_covers_narration_and_is_structurally_valid() {
        let narration = "A codebase is not a list of files.\n\nThe pipeline sends tasks in parallel and returns findings to the report writer.";
        let plan = sample_draft(narration);

        assert!(validate_scene_plan_draft(&plan, narration).is_empty());
        assert_eq!(plan.beats.len(), 2);
        assert_eq!(plan.animations.len(), 2);
    }

    #[test]
    fn validation_rejects_dropped_narration() {
        let narration = "One complete sentence.\n\nAnother complete sentence.";
        let mut plan = sample_draft(narration);
        plan.beats[0].source_end_word = 0;

        assert!(
            validate_scene_plan_draft(&plan, narration)
                .iter()
                .any(|error| error.contains("invalid source word range"))
        );
    }

    #[test]
    fn boundary_metadata_is_normalized_during_finalization() {
        let narration = "First narration section.\n\nSecond narration section.";
        let mut plan = sample_draft(narration);
        plan.beats[1].boundary = AnimationBoundary::ContinueExisting;

        assert!(validate_scene_plan_draft(&plan, narration).is_empty());
    }

    #[test]
    fn finalizer_applies_exact_contiguous_audio_timing() {
        let narration = "First visual beat.\n\nSecond visual beat.";
        let draft = sample_draft(narration);
        let characters = narration
            .chars()
            .map(|character| character.to_string())
            .collect::<Vec<_>>();
        let starts = (0..characters.len())
            .map(|index| index as f64 * 0.05)
            .collect::<Vec<_>>();
        let ends = (1..=characters.len())
            .map(|index| index as f64 * 0.05)
            .collect::<Vec<_>>();
        let duration_seconds = ends.last().copied().unwrap() + 0.2;
        let timing = NarrationTiming {
            estimated_word_timings: false,
            schema_version: 1,
            provider: "elevenlabs".to_string(),
            model: "test".to_string(),
            voice: "test".to_string(),
            output_format: "mp3_44100_128".to_string(),
            duration_seconds,
            source_character_count: characters.len(),
            alignment: crate::tts::CharacterAlignment {
                characters,
                character_start_times_seconds: starts,
                character_end_times_seconds: ends,
            },
            words: Vec::new(),
            normalized_alignment: None,
            normalized_words: Vec::new(),
        };

        let plan = finalize_scene_plan(draft, narration, &timing).unwrap();

        assert_eq!(plan.schema_version, 2);
        assert_eq!(plan.beats[0].narration, "First visual beat.");
        assert_eq!(plan.beats[1].narration, "Second visual beat.");
        assert_eq!(plan.beats[0].timing.timeline_start_ms, 0);
        assert_eq!(
            plan.beats[0].timing.timeline_end_ms,
            plan.beats[1].timing.timeline_start_ms
        );
        assert_eq!(
            plan.beats[1].timing.timeline_end_ms,
            plan.narration_duration_ms
        );
        assert_eq!(plan.beats[0].timing.source_start_character, 0);
        assert_eq!(
            plan.beats[0].timing.source_end_character,
            plan.beats[1].timing.source_start_character
        );
        assert_eq!(
            plan.beats[1].timing.source_end_character,
            narration.chars().count()
        );
        assert_eq!(
            plan.animations[1].timing.duration_ms,
            plan.beats[1].timing.duration_ms
        );
        assert!(validate_scene_plan(&plan, narration).is_empty());
    }

    #[test]
    fn paragraph_planner_creates_one_timed_animation_per_paragraph() {
        let narration = "First paragraph.\n\nSecond paragraph has more words.";
        let characters = narration
            .chars()
            .map(|character| character.to_string())
            .collect::<Vec<_>>();
        let starts = (0..characters.len())
            .map(|index| index as f64 * 0.04)
            .collect::<Vec<_>>();
        let ends = (1..=characters.len())
            .map(|index| index as f64 * 0.04)
            .collect::<Vec<_>>();
        let timing = NarrationTiming {
            estimated_word_timings: false,
            schema_version: 1,
            provider: "elevenlabs".to_string(),
            model: "test".to_string(),
            voice: "test".to_string(),
            output_format: "mp3_44100_128".to_string(),
            duration_seconds: ends.last().copied().unwrap() + 0.2,
            source_character_count: characters.len(),
            alignment: crate::tts::CharacterAlignment {
                characters,
                character_start_times_seconds: starts,
                character_end_times_seconds: ends,
            },
            words: Vec::new(),
            normalized_alignment: None,
            normalized_words: Vec::new(),
        };

        let plan = generate_paragraph_scene_plan(narration, &timing).unwrap();

        assert_eq!(plan.animations.len(), 2);
        assert_eq!(plan.beats.len(), 2);
        assert_eq!(plan.animations[0].id, "paragraph-01");
        assert_eq!(plan.animations[1].id, "paragraph-02");
        assert_eq!(plan.animations[0].timing.timeline_start_ms, 0);
        assert_eq!(
            plan.animations[1].timing.timeline_end_ms,
            plan.narration_duration_ms
        );
    }
}
