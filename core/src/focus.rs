//! A resolved explanation request, shared by every upstream stage.
use anyhow::{Context, Result, bail};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub const DEFAULT_PROMPT: &str = "Explain what this system does and how it works. Cover its purpose, main components, and a representative end-to-end flow, including important design decisions and failure behavior supported by the code. Aim the explanation at software engineers unfamiliar with the repository.";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FocusOrigin {
    Default,
    User,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(try_from = "FocusInput")]
pub struct FocusContext {
    prompt: String,
    origin: FocusOrigin,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FocusInput {
    prompt: String,
    origin: FocusOrigin,
}
impl TryFrom<FocusInput> for FocusContext {
    type Error = anyhow::Error;
    fn try_from(input: FocusInput) -> Result<Self> {
        if input.prompt.trim().is_empty() {
            bail!("Focus prompt must not be empty");
        }
        Ok(Self {
            prompt: input.prompt,
            origin: input.origin,
        })
    }
}
impl FocusContext {
    pub fn general() -> Self {
        Self {
            prompt: DEFAULT_PROMPT.into(),
            origin: FocusOrigin::Default,
        }
    }
    pub fn user(prompt: String) -> Result<Self> {
        FocusInput {
            prompt,
            origin: FocusOrigin::User,
        }
        .try_into()
    }
    pub fn resolve(prompt: Option<String>) -> Result<Self> {
        prompt
            .map(Self::user)
            .unwrap_or_else(|| Ok(Self::general()))
    }
    pub fn prompt(&self) -> &str {
        &self.prompt
    }
    pub fn is_custom(&self) -> bool {
        self.origin == FocusOrigin::User
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EvidenceAssessment {
    pub supported: bool,
    pub supporting_findings: Vec<String>,
    pub material_gaps: Vec<String>,
}
#[derive(Debug)]
pub struct InsufficientEvidence(pub Vec<String>);
impl std::fmt::Display for InsufficientEvidence {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Insufficient evidence for the requested explanation: {}",
            self.0.join("; ")
        )
    }
}
impl std::error::Error for InsufficientEvidence {}
impl EvidenceAssessment {
    pub fn ensure_supported(&self) -> Result<()> {
        if !self.supported || self.supporting_findings.is_empty() {
            return Err(InsufficientEvidence(if self.material_gaps.is_empty() {
                vec!["No supporting findings were supplied.".into()]
            } else {
                self.material_gaps.clone()
            })
            .into());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReportContext {
    pub focus: FocusContext,
    pub assessment: Option<EvidenceAssessment>,
}
impl ReportContext {
    pub fn new(focus: FocusContext) -> Self {
        Self {
            focus,
            assessment: None,
        }
    }
    pub fn path(report: &Path) -> PathBuf {
        report.with_extension("context.json")
    }
    pub fn load(report: &Path) -> Result<Self> {
        let path = Self::path(report);
        match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .with_context(|| format!("Malformed report context {}", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                Ok(Self::new(FocusContext::general()))
            }
            Err(e) => Err(e.into()),
        }
    }
    pub fn save(&self, report: &Path) -> Result<()> {
        fs::write(Self::path(report), serde_json::to_vec_pretty(self)?)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resolves_and_validates() {
        assert_eq!(
            FocusContext::resolve(None).unwrap().prompt(),
            DEFAULT_PROMPT
        );
        assert!(FocusContext::user(" \n".into()).is_err());
        assert!(serde_json::from_str::<FocusContext>(r#"{"prompt":" ","origin":"user"}"#).is_err());
    }
    #[test]
    fn persists_and_loads_legacy() {
        let dir = tempfile::tempdir().unwrap();
        let report = dir.path().join("report.md");
        assert_eq!(
            ReportContext::load(&report).unwrap().focus.prompt(),
            DEFAULT_PROMPT
        );
        ReportContext::new(FocusContext::user("Explain retries".into()).unwrap())
            .save(&report)
            .unwrap();
        assert_eq!(
            ReportContext::load(&report).unwrap().focus.prompt(),
            "Explain retries"
        );
        fs::write(ReportContext::path(&report), "broken").unwrap();
        assert!(ReportContext::load(&report).is_err());
    }
}
