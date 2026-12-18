use serde_json::{Value, json};
use std::{
    fs,
    io::{Read, Write},
    net::TcpListener,
    path::Path,
    process::Output,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

pub struct Provider {
    pub url: String,
    pub requests: Arc<Mutex<Vec<Value>>>,
    stop: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
}
impl Provider {
    pub fn new(supported: bool) -> Self {
        Self::with_incomplete_report(supported, false)
    }
    pub fn with_incomplete_report(supported: bool, incomplete_report: bool) -> Self {
        Self::with_planner_suffix(supported, incomplete_report, "")
    }
    pub fn with_planner_suffix(
        supported: bool,
        incomplete_report: bool,
        suffix: &'static str,
    ) -> Self {
        Self::with_followup(supported, incomplete_report, suffix, false)
    }
    pub fn with_followup(
        supported: bool,
        incomplete_report: bool,
        suffix: &'static str,
        followup: bool,
    ) -> Self {
        Self::with_planner_status(supported, incomplete_report, suffix, followup, None)
    }
    pub fn with_planner_status(
        supported: bool,
        incomplete_report: bool,
        suffix: &'static str,
        followup: bool,
        planner_reason: Option<&'static str>,
    ) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        listener.set_nonblocking(true).unwrap();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let captured = requests.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let finished = stop.clone();
        let worker = thread::spawn(move || {
            while !finished.load(Ordering::Relaxed) {
                let (mut stream, _) = match listener.accept() {
                    Ok(value) => value,
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                        continue;
                    }
                    Err(e) => panic!("{e}"),
                };
                // Accepted sockets can inherit the listener's nonblocking mode on macOS.
                stream.set_nonblocking(false).unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(10)))
                    .unwrap();
                let mut bytes = Vec::new();
                let request: Value = loop {
                    let mut buffer = [0; 4096];
                    let n = stream.read(&mut buffer).unwrap();
                    assert!(n > 0);
                    bytes.extend_from_slice(&buffer[..n]);
                    if let Some(split) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
                        let header = String::from_utf8_lossy(&bytes[..split]);
                        let length: usize = header
                            .lines()
                            .find_map(|line| {
                                line.to_lowercase()
                                    .strip_prefix("content-length:")
                                    .map(|v| v.trim().parse().unwrap())
                            })
                            .unwrap();
                        if bytes.len() >= split + 4 + length {
                            break serde_json::from_slice(&bytes[split + 4..split + 4 + length])
                                .unwrap();
                        }
                    }
                };
                if request["model_id"].is_string() {
                    use base64::{Engine, engine::general_purpose::STANDARD};
                    let text = request["text"].as_str().unwrap();
                    let chars: Vec<_> = text.chars().collect();
                    let times: Vec<_> = (0..=chars.len()).map(|i| i as f64 * 0.05).collect();
                    // Silent MPEG-1 Layer III frames at 128 kbps / 44.1 kHz.
                    let mut frame = [0_u8; 417];
                    frame[..4].copy_from_slice(&[0xff, 0xfb, 0x90, 0x00]);
                    let body = json!({"audio_base64":STANDARD.encode(frame.repeat(125)),
                        "alignment":{"characters":chars,"character_start_times_seconds":times[..chars.len()],
                        "character_end_times_seconds":times[1..]}}).to_string();
                    write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap();
                    continue;
                }
                let assessment = json!({"supported":supported, "supporting_findings":if supported {vec!["Retries are bounded at three attempts"]} else {vec![]}, "material_gaps":if supported {vec![]} else {vec!["No implementation evidence for the requested topic"]}});
                let response = match request["text"]["format"]["name"].as_str().unwrap() {
                    "exploration_plan" => {
                        json!({"tasks":[{"id":"jobs","title":"Retry flow","goal":"Trace retry limits","path_prefixes":["src/jobs.rs"]}]})
                    }
                    "investigation_findings" => {
                        json!({"findings":[{"topic":"Retries","claim":"Retries are bounded at three attempts","importance":"critical","confidence":"high","source_refs":[{"path":"src/jobs.rs","start_line":1,"end_line":1}]}],"unresolved_questions":[], "followup":if followup {json!({"material_gap":"Need the actual retry policy implementation", "paths":["src/policy.rs"]})} else {Value::Null}})
                    }
                    "investigation_findings_final" => {
                        assert!(
                            request["input"]
                                .as_str()
                                .unwrap()
                                .contains("POLICY_FOLLOWUP_MARKER")
                        );
                        assert!(
                            request["input"]
                                .as_str()
                                .unwrap()
                                .contains("Initial findings and open questions")
                        );
                        json!({"findings":[{"topic":"Retries","claim":"Retries are bounded at three attempts","importance":"critical","confidence":"high","source_refs":[{"path":"src/policy.rs","start_line":1,"end_line":1}]}],"unresolved_questions":[]})
                    }
                    "focused_report" => {
                        json!({"report":"# Job processing\n\n## System context\n\nThis service processes jobs.\n\n## Retries\n\nJobs retry up to three times [E1].", "assessment":assessment})
                    }
                    "story_package" => json!({
                        "assessment":assessment,
                        "script":{"target_duration_seconds":20,"sections":[{"animation_plan":"Show a failed job returning to the queue.","spoken_text":"This service processes jobs. Failed jobs retry up to three times.", "source_ids":["E1"]}]}
                    }),
                    "generated_gsap_clip" => {
                        let job: Value =
                            serde_json::from_str(request["input"].as_str().unwrap()).unwrap();
                        let id = job["id"].as_str().unwrap();
                        json!({
                            "clip_ts": "import type {GsapClipVisual} from '../../clip-contract'; import {createToolkit} from '../../toolkit'; import './style.css'; const clip: GsapClipVisual = {buildScene({root,timeline}) {createToolkit(root); const box=root.ownerDocument.createElement('div'); box.className='retry'; box.textContent='Retry queue'; root.append(box); timeline.to(box,{x:50,duration:2}); }}; export default clip;",
                            "style_css": format!("[data-clip-id='{id}'] .retry {{ opacity: 1; }}")
                        })
                    }
                    other => panic!("Unexpected downstream call: {other}"),
                };
                let planner_incomplete = planner_reason.is_some()
                    && request["text"]["format"]["name"] == "exploration_plan";
                let status = if planner_incomplete
                    || incomplete_report && request["text"]["format"]["name"] == "focused_report"
                {
                    "incomplete"
                } else {
                    "completed"
                };
                let mut response_text = response.to_string();
                if request["text"]["format"]["name"] == "exploration_plan" {
                    response_text.push_str(suffix);
                }
                if planner_incomplete {
                    response_text = "{\"tasks\":[{\"id\":\"truncated".into();
                }
                let service_tier = request["service_tier"].clone();
                captured.lock().unwrap().push(request);
                let content = if planner_incomplete && planner_reason == Some("refusal") {
                    json!([{ "type":"refusal", "refusal":"Declined" }])
                } else {
                    json!([{ "type":"output_text", "text":response_text }])
                };
                let body = json!({"status":status,"service_tier":service_tier,
                    "incomplete_details":{"reason":if planner_reason == Some("refusal") {Some("max_output_tokens")} else {planner_reason}},
                    "output":[{"type":"message","content":content}]}).to_string();
                write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap();
            }
        });
        Self {
            url,
            requests,
            stop,
            worker: Some(worker),
        }
    }
    pub fn config(&self, directory: &Path) -> std::path::PathBuf {
        let path = directory.join("config.toml");
        fs::write(&path, format!("[model]\nbase_url = {:?}\napi_key_env = 'PATH'\n[exploration]\nmax_investigators = 1\n", self.url)).unwrap();
        path
    }
}
impl Drop for Provider {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.worker.take().unwrap().join().unwrap();
    }
}
pub fn success(result: Output) {
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}
pub fn repository(path: &Path) {
    fs::create_dir_all(path.join("src")).unwrap();
    fs::write(
        path.join("README.md"),
        "A service processing background jobs.",
    )
    .unwrap();
    fs::write(
        path.join("src/jobs.rs"),
        "// Retries are bounded at three attempts\nconst RETRIES: usize = 3;\n",
    )
    .unwrap();
}
