//! One model response creates narration and an evidence assessment from the report.
use crate::focus::{EvidenceAssessment, FocusContext};
use crate::{
    config::RunConfig,
    deadline::RunDeadline,
    metrics::MetricsRecorder,
    openai::OpenAiClient,
    script::{NarrationScript, render_script, validate_script},
};
use anyhow::{Result, bail};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};

const INSTRUCTIONS: &str = r#"
Tell a technical story that we will animate. Build the script as an ordered array of scenes
in script.sections. Each scene pairs spoken_text with animation_plan. Write these together:
what should the viewer see as these words are spoken? In one or two sentences describe the
visible action or change that makes the idea clear. Plan continuity across scenes when useful.
Keep this a rough creative direction; the animator chooses the layout and choreography.
Choose a new scene when the visual idea changes. Use at most 60 scenes. Ground the story in the report. You may fill explanatory gaps with reasonable inferences from
the reported facts, including in the visual plan. Whenever the explanation relies on a factual inference, signal it in spoken_text where the viewer
hears that claim (for example, “the report suggests” or “this likely means”). Signal each inference once as briefly as possible. State supported facts directly and keep
ordinary examples, visual metaphors, and transitions free of disclaimers. Avoid presenting an unverified implementation
detail as observed behavior.
Use the supplied focus request to select the topic, audience and explanatory angle. Include only
system context needed to understand that topic. Choose one useful throughline and key takeaway;
omit details that distract from understanding.
Give the narration a clear beginning, middle and end. Each script section is one spoken paragraph. Keep visual guidance in animation_plan; never speak evidence IDs or source locations.

Open with what the system IS and what it helps someone do. Explain its input and useful outcome
in concrete, simple language in the first spoken paragraph.
Do not lead with what the system isn't, a caveat, or an obscure internal mechanism.
Walk through a representative path; introduce concepts before naming constraints. Use causal
transitions, short sentences, and one main idea per paragraph. End with a memorable takeaway,
not another subsystem. Avoid dense technical catalogs, hype and repetitive qualifications.

spoken_text must contain only words to speak: no Markdown, headings, citations, speaker labels,
timestamps or visual directions. Complete every sentence.
Choose the overall running time and each scene's pacing to fit the explanation. Use
reference_duration_seconds as a loose target. Aim to finish in under two minutes overall.
This is an editorial preference, so let the explanation finish naturally. A simple idea can finish early; give a
multi-step mechanism more time when the viewer needs to see the transitions. Let scenes
vary in length. Set script.target_duration_seconds to your estimate for the story you wrote.
Return an evidence assessment with supporting report findings and material gaps. Mark supported false
when the requested explanation cannot be supported by the report; do not substitute an unrelated topic.
If a prior assessment is supplied, respect its evidence limits. No critic or second generation pass
follows this response.
"#;

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StoryPackage {
    pub assessment: EvidenceAssessment,
    pub script: NarrationScript,
}

fn validate(package: &StoryPackage) -> Result<()> {
    anyhow::ensure!(
        package.script.sections.len() <= 60,
        "story exceeds 60 scenes"
    );
    anyhow::ensure!(
        package
            .script
            .sections
            .iter()
            .all(|s| !s.animation_plan.trim().is_empty()),
        "each story scene needs an animation plan"
    );
    let errors = validate_script(&package.script);
    if !errors.is_empty() {
        bail!("Invalid story narration: {}", errors.join("; "));
    }
    Ok(())
}

pub async fn generate(
    report: &str,
    sources: &crate::sources::SourceRegistry,
    focus: &FocusContext,
    assessment: Option<&EvidenceAssessment>,
    config: &RunConfig,
    deadline: &RunDeadline,
    metrics: &MetricsRecorder,
) -> Result<StoryPackage> {
    if let Some(assessment) = assessment {
        assessment.ensure_supported()?;
    }
    let mut model = config.model.clone();
    model.name = model.story_name.clone();
    model.reasoning_effort = model.story_reasoning_effort.clone();
    let client = OpenAiClient::from_config(model)?;
    let mut model_input = serde_json::json!({
        "technical_report": report, "focus": focus, "prior_evidence_assessment": assessment,
        "reference_duration_seconds": config.story.target_duration_seconds,
    });
    sources.model_value(&mut model_input);
    let package: StoryPackage = client
        .structured(
            "story",
            INSTRUCTIONS,
            &serde_json::to_string(&model_input)?,
            "story_package",
            deadline.story_remaining(),
            metrics,
        )
        .await?;
    if package.assessment.ensure_supported().is_err() {
        // Caller persists the assessment before the write gate rejects this package.
        return Ok(package);
    }
    validate(&package)?;
    metrics.update(|run| {
        run.script.generated = true;
        run.script.beat_count = package.script.sections.len();
        run.script.rough_duration_seconds =
            (render_script(&package.script).split_whitespace().count() as f64 / 2.5).ceil() as u32;
    });
    Ok(package)
}

pub fn write(package: &StoryPackage, output: &Path) -> Result<()> {
    package.assessment.ensure_supported()?;
    validate(package)?;
    fs::create_dir_all(output)?;
    // A standalone story resume can reuse a historical run directory.
    for obsolete in ["editorial-brief.md", "outline.md"] {
        match fs::remove_file(output.join(obsolete)) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    fs::write(output.join("script.txt"), render_script(&package.script))?;
    fs::write(
        output.join("story.json"),
        serde_json::to_vec_pretty(package)?,
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> StoryPackage {
        serde_json::from_value(serde_json::json!({
            "assessment": {"supported":true,"supporting_findings":["Editing saves files"],"material_gaps":[]},
            "script":{"target_duration_seconds":20,"sections":[{"animation_plan":"Show an edit, then its saved state.","spoken_text":"This editor helps you change a file. It saves the changes."}]}
        })).unwrap()
    }

    #[test]
    fn writes_only_script_and_assessment_artifacts() {
        let story = fixture();
        validate(&story).unwrap();
        let directory = tempfile::tempdir().unwrap();
        fs::write(directory.path().join("editorial-brief.md"), "old brief").unwrap();
        fs::write(directory.path().join("outline.md"), "old outline").unwrap();
        write(&story, directory.path()).unwrap();
        assert_eq!(
            fs::read_to_string(directory.path().join("script.txt")).unwrap(),
            "This editor helps you change a file. It saves the changes.\n"
        );
        assert!(!directory.path().join("editorial-brief.md").exists());
        assert!(!directory.path().join("outline.md").exists());
        let loaded: StoryPackage =
            serde_json::from_slice(&fs::read(directory.path().join("story.json")).unwrap())
                .unwrap();
        validate(&loaded).unwrap();
    }

    #[test]
    fn rejects_empty_narration_and_markup() {
        let mut story = fixture();
        story.script.sections.clear();
        assert!(validate(&story).is_err());
        let mut story = fixture();
        story.script.sections[0].spoken_text = "# Narration".into();
        assert!(validate(&story).is_err());
        let mut story = fixture();
        story.script.sections[0].spoken_text = "   ".into();
        assert!(validate(&story).is_err());
    }
}
