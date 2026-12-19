mod common;
use common::{Provider, repository, success};
use serde_json::Value;
use std::{fs, path::Path, process::Command};

fn cli() -> Command {
    Command::new(
        std::env::var_os("CODECLIP_TEST_BIN")
            .unwrap_or_else(|| env!("CARGO_BIN_EXE_codeclip").into()),
    )
}

#[test]
fn help_separates_common_and_advanced_flags() {
    for args in [vec![], vec!["help"], vec!["help", "generate"]] {
        let result = cli().args(args).output().unwrap();
        assert!(result.status.success());
        let help = String::from_utf8_lossy(&result.stdout);
        assert!(help.contains("--help-advanced"));
        assert!(!help.contains("--animation-model"));
    }
    for prefix in [vec![], vec!["generate"]] {
        for flag in ["--help", "--help-advanced"] {
            let output = cli().args(&prefix).arg(flag).output().unwrap();
            let text = String::from_utf8_lossy(&output.stdout);
            assert!(output.status.success(), "{text}");
            for name in [
                "--agents",
                "--duration",
                "--cheap",
                "--deep",
                "--voice",
                "--help-advanced",
            ] {
                assert!(text.contains(name), "{text}");
            }
            assert_eq!(
                text.contains("--animation-model"),
                flag == "--help-advanced"
            );
        }
    }
}

#[test]
fn accidental_commands_fail_before_generation() {
    for args in [
        vec!["genrate"],
        vec!["."],
        vec!["--cheap"],
        vec!["--cheap", "generate"],
    ] {
        let result = cli()
            .args(&args)
            .env_remove("OPENAI_API_KEY")
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(2), "{args:?}");
    }
}

#[test]
fn question_cli_exports_with_mock_providers() {
    check_export(true);
}

#[test]
fn standalone_cli_exports_with_mock_providers() {
    check_export(false);
}

fn check_export(short: bool) {
    let provider = Provider::new(true);
    let tmp = tempfile::tempdir().unwrap();
    let work = tmp.path();
    repository(&work.join("repo"));
    fs::write(work.join("question.md"), "Explain the retry queue").unwrap();
    let args = if short {
        vec![
            "Explain the retry queue",
            "--repo",
            "repo",
            "--agents",
            "1",
            "--duration",
            "90",
            "--cheap",
            "--deep",
            "-o",
            "out",
        ]
    } else {
        vec![
            "generate",
            "repo",
            "--brief",
            "question.md",
            "--max-investigators",
            "1",
            "--max-parallel-agents",
            "1",
            "--video-length-seconds",
            "90",
            "--output",
            "out",
        ]
    };
    let result = cli()
        .args(args)
        .current_dir(work)
        .env_remove("CODECLIP_VISUALS_DIR")
        .env("OPENAI_API_KEY", "test-only-model-key")
        .env("ELEVENLABS_API_KEY", "test-only-voice-key")
        .args([
            "--model-base-url",
            &provider.url,
            "--tts-base-url",
            &provider.url,
            "--animation-model",
            "gpt-6-luna",
            "--animation-reasoning-effort",
            "low",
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
    {
        let requests = provider.requests.lock().unwrap();
        let story = requests
            .iter()
            .find(|r| r["text"]["format"]["name"] == "story_package")
            .unwrap();
        assert_eq!(story["model"], "gpt-6.2-sol");
        assert_eq!(
            story["service_tier"],
            if short { "default" } else { "ultrafast" }
        );
        let input: Value = serde_json::from_str(story["input"].as_str().unwrap()).unwrap();
        assert_eq!(input["reference_duration_seconds"], 90);
        let animation = requests.last().unwrap();
        assert_eq!(animation["model"], "gpt-6-luna");
        assert_eq!(animation["reasoning"]["effort"], "low");
        assert_eq!(
            animation["service_tier"],
            if short { "default" } else { "fast" }
        );
    }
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
