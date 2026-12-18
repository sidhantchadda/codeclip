//! Narration artifact and validation used by the unified story stage.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NarrationScript {
    pub target_duration_seconds: u32,
    pub sections: Vec<NarrationSection>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NarrationSection {
    // Read old artifacts without carrying their paragraph-level restrictions forward.
    #[serde(default, skip_serializing)]
    #[schemars(skip)]
    pub source_ids: Vec<String>,
    pub spoken_text: String,
    #[serde(default)] // Historical stories predate visual planning.
    pub animation_plan: String,
}

pub fn render_script(script: &NarrationScript) -> String {
    let mut narration = script
        .sections
        .iter()
        .map(|section| section.spoken_text.trim())
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n");
    narration.push('\n');
    narration
}

pub(crate) fn validate_script(script: &NarrationScript) -> Vec<String> {
    let mut errors = Vec::new();
    if script.sections.is_empty() {
        errors.push("narration must contain at least one paragraph".to_string());
    }
    for (index, section) in script.sections.iter().enumerate() {
        if section.spoken_text.trim().is_empty() {
            errors.push(format!("narration section {} is empty", index + 1));
        }
        if contains_non_narration_markup(&section.spoken_text) {
            errors.push(format!(
                "narration section {} contains Markdown or production labels",
                index + 1
            ));
        }
    }
    errors
}

fn contains_non_narration_markup(text: &str) -> bool {
    text.lines().any(|line| {
        let line = line.trim();
        line.starts_with('#')
            || line.starts_with("- ")
            || line.starts_with("* ")
            || line.starts_with("Narrator:")
            || line.starts_with("Voiceover:")
            || line.starts_with("Visual:")
            || line.starts_with("Scene:")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_section_sources_load_but_are_absent_from_output_and_model_schema() {
        let script: NarrationScript = serde_json::from_value(serde_json::json!({
            "target_duration_seconds": 30,
            "sections": [{"spoken_text": "Narration.", "source_ids": ["E1"]}]
        }))
        .unwrap();
        assert_eq!(script.sections[0].source_ids, vec!["E1"]);
        assert!(
            !serde_json::to_string(&script)
                .unwrap()
                .contains("source_ids")
        );
        assert!(
            !serde_json::to_string(&schemars::schema_for!(NarrationScript))
                .unwrap()
                .contains("source_ids")
        );
    }

    #[test]
    fn rendered_script_contains_only_spoken_text() {
        let script = NarrationScript {
            target_duration_seconds: 30,
            sections: vec![NarrationSection {
                source_ids: vec![],
                animation_plan: "Show the edit being saved.".into(),
                spoken_text: "This is the actual narration.".into(),
            }],
        };

        assert_eq!(render_script(&script), "This is the actual narration.\n");
    }
}
