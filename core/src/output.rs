use crate::metrics::RunMetrics;
use anyhow::{Context, Result};
use std::fs;
use std::path::Path;

pub fn write_metrics(path: &Path, metrics: &RunMetrics) -> Result<()> {
    fs::write(path, serde_json::to_vec_pretty(metrics)?)
        .with_context(|| format!("failed to write metrics {}", path.display()))
}
