mod common;
use common::{Provider, repository, success};
use serde_json::Value;
use std::{fs, path::Path, process::Command};

#[test]
fn standalone_cli_exports_with_mock_providers() {
    let provider = Provider::new(true);
    let tmp = tempfile::tempdir().unwrap();
    let work = tmp.path();
    repository(&work.join("repo"));
    let config = provider.config(work);
    let settings = fs::read_to_string(&config)
        .unwrap()
        .replace("'PATH'", "'OPENAI_API_KEY'");
    fs::write(
        config,
        format!("{settings}\n[tts]\nbase_url = {:?}\n", provider.url),
    )
    .unwrap();
    fs::write(work.join("question.md"), "Explain the retry queue").unwrap();
    let exe = std::env::var_os("CODECLIP_TEST_BIN")
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_codeclip-local").into());
    let result = Command::new(exe)
        .current_dir(work)
        .env_remove("CODECLIP_VISUALS_DIR")
        .env("OPENAI_API_KEY", "test-only-model-key")
        .env("ELEVENLABS_API_KEY", "test-only-voice-key")
        .args([
            "repo",
            "--brief",
            "question.md",
            "--config",
            "config.toml",
            "--output",
            "out",
            "--json",
        ])
        .output()
        .unwrap();
    let events = String::from_utf8_lossy(&result.stdout).into_owned();
    success(result);
    let done: Value = serde_json::from_str(events.lines().last().unwrap()).unwrap();
    assert_eq!(done["type"], "complete");
    let video = work.join("out/video.html");
    assert_eq!(
        Path::new(done["video_path"].as_str().unwrap()),
        video.canonicalize().unwrap()
    );
    let html = fs::read_to_string(&video).unwrap();
    assert!(html.contains("data:audio/mpeg;base64,"));
    assert!(html.contains("Retry queue"));
    assert!(
        html.contains("gsap.com/standard-license"),
        "GSAP notice missing"
    );
    assert!(!html.contains("test-only-"));
    assert!(
        provider
            .requests
            .lock()
            .unwrap()
            .iter()
            .any(|r| r["service_tier"] == "ultrafast")
    );
    if std::env::var_os("PLAYWRIGHT_MODULE").is_some() {
        let standalone = work.join("standalone.html");
        fs::copy(video, &standalone).unwrap();
        success(
            Command::new("node")
                .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/local-playback.mjs"))
                .arg(standalone)
                .output()
                .unwrap(),
        );
    }
}
