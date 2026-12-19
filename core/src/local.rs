//! Local runs use direct provider credentials and an isolated copy of the GSAP player.
use crate::{
    animation_generation::{bind_narration, run_animation_generation_stage},
    config::RunConfig,
    exploration::run_exploration_with_progress,
    focus::FocusContext,
};
use anyhow::{Context, Result, ensure};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

pub async fn generate(
    repository: &Path,
    focus: &FocusContext,
    output: Option<PathBuf>,
    mut config: RunConfig,
    tts: Option<crate::tts::LocalTts>,
    progress: &(dyn Fn(&str) + Sync),
    checkout_player: &Path,
) -> Result<PathBuf> {
    ensure!(repository.is_dir(), "Repository must be a directory");
    let key = &config.model.api_key_env;
    ensure!(
        env::var(key).is_ok_and(|v| !v.trim().is_empty()),
        "Export {key} before local generation"
    );
    crate::tts::prepare_local(&mut config.tts, tts)?;

    // Never discover executable player code in the repository being investigated.
    let visuals = player_directory(checkout_player)?;
    let script = visuals.join("local.mjs");
    ensure!(
        script.is_file(),
        "Local player unavailable. Set CODECLIP_VISUALS_DIR to your Codeclip checkout's visuals directory"
    );
    let workspace = tempfile::Builder::new()
        .prefix("codeclip-player-")
        .tempdir()?;
    let model_key = config.model.api_key_env.clone();
    let voice_key = config.tts.api_key_env.clone();
    let player = |action: &str, destination: Option<&Path>| -> Result<()> {
        let mut command = Command::new("node");
        command
            .arg(&script)
            .arg(action)
            .arg(workspace.path())
            .env_remove(&model_key)
            .env_remove(&voice_key);
        if let Some(path) = destination {
            command.arg(path);
        }
        let result = command
            .output()
            .context("Install Node.js to run the local player")?;
        ensure!(
            result.status.success(),
            "Player {action} failed. Check Node.js and run pnpm --dir {} install --frozen-lockfile.\n{}",
            visuals.display(),
            String::from_utf8_lossy(&result.stderr)
        );
        Ok(())
    };
    player("prepare", None)?;

    // A fresh directory keeps retries and concurrent runs from mixing evidence and audio.
    let output = match output {
        Some(path) => {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::create_dir(&path).with_context(|| {
                format!(
                    "Choose a new output directory. Could not create {}",
                    path.display()
                )
            })?;
            path
        }
        None => {
            fs::create_dir_all("codeclip-output")?;
            tempfile::Builder::new()
                .prefix("local-")
                .tempdir_in("codeclip-output")?
                .keep()
        }
    };
    let output = output.canonicalize()?;
    let run =
        run_exploration_with_progress(repository, focus, &output, config.clone(), Some(progress))
            .await?;
    let manifest = run
        .renderer_manifest_path
        .context("Missing animation manifest")?;
    bind_narration(&manifest, &run.narration_path)?;
    progress("Generate animations");
    run_animation_generation_stage(
        &manifest,
        &workspace.path().join("experiments/gsap"),
        &output.join("animation-generation-metrics.json"),
        config,
    )
    .await?;
    progress("Export standalone player");
    let video = output.join("video.html");
    player("export", Some(&video))?;
    Ok(video)
}

fn player_directory(checkout_player: &Path) -> Result<PathBuf> {
    if let Some(path) = env::var_os("CODECLIP_VISUALS_DIR") {
        return Ok(PathBuf::from(path));
    }
    // The installer places the executable and its matching assets together.
    // Never fall back to a developer checkout for an installed executable.
    player_for_executable(&env::current_exe()?, checkout_player)
}

fn player_for_executable(executable: &Path, checkout_player: &Path) -> Result<PathBuf> {
    // macOS can return the bin/ symlink rather than the bundle path.
    let exe = executable.canonicalize()?;
    if let Some(dir) = exe.parent().filter(|dir| dir.ends_with("libexec/codeclip")) {
        return Ok(dir.join("visuals"));
    }
    Ok(checkout_player.to_owned())
}

#[cfg(all(test, unix))]
#[test]
fn installed_symlink_uses_the_bundled_player() {
    let root = tempfile::tempdir().unwrap();
    let bundle = root.path().join("libexec/codeclip");
    let bin = root.path().join("bin");
    fs::create_dir_all(&bundle).unwrap();
    fs::create_dir(&bin).unwrap();
    fs::write(bundle.join("codeclip"), []).unwrap();
    let link = bin.join("codeclip");
    std::os::unix::fs::symlink("../libexec/codeclip/codeclip", &link).unwrap();
    assert_eq!(
        player_for_executable(&link, Path::new("unused")).unwrap(),
        bundle.canonicalize().unwrap().join("visuals")
    );
}
