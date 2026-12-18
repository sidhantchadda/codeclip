//! Repository investigation, narration, scene generation and local HTML export.
pub mod animation_generation;
pub mod cli;
pub mod config;
pub mod deadline;
pub mod exploration;
pub mod focus;
pub mod inventory;
pub mod local;
pub mod metrics;
pub mod openai;
pub mod output;
mod pr_diff;
pub mod renderer;
pub mod scene_plan;
pub mod script;
pub mod segmentation;
pub mod stages;
pub mod story;
pub mod tts;

pub use exploration::run_exploration as generate_report;
pub use exploration::run_to_script as generate_script_package;

pub mod sources;

pub use exploration::run_to_report as investigate_repository;
