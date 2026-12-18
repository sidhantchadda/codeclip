use crate::config::ModelConfig;
use crate::metrics::{MetricsRecorder, ModelCallMetrics, StructuredOutputDiagnostic};
use anyhow::{Context, Result, anyhow, bail};
use schemars::{JsonSchema, schema_for};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

#[derive(Debug)]
pub struct InvalidStructuredOutput(pub String);
impl std::fmt::Display for InvalidStructuredOutput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for InvalidStructuredOutput {}

#[derive(Debug)]
pub(crate) struct IncompleteResponseError {
    stage: String,
    reason: String,
    refused: bool,
}
impl IncompleteResponseError {
    pub(crate) fn is_planner_token_limit(&self) -> bool {
        self.stage == "planner" && self.reason == "max_output_tokens" && !self.refused
    }
}
impl std::fmt::Display for IncompleteResponseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} structured response was incomplete (reason: {}); full response saved in metrics",
            self.stage, self.reason
        )
    }
}
impl std::error::Error for IncompleteResponseError {}

type ResponseFuture = std::pin::Pin<Box<dyn Future<Output = Result<Value>> + Send>>;

#[derive(Clone)]
pub struct OpenAiClient {
    config: ModelConfig,
    send: std::sync::Arc<dyn Fn(Value) -> ResponseFuture + Send + Sync>,
}

impl OpenAiClient {
    /// Use a caller-supplied Responses transport. Credentials stay with the caller.
    /// Timeouts, schema validation, retries and usage accounting stay in this client.
    pub fn with_transport<F, Fut>(config: ModelConfig, send: F) -> Self
    where
        F: Fn(Value) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<Value>> + Send + 'static,
    {
        Self {
            config,
            send: std::sync::Arc::new(move |request| Box::pin(send(request))),
        }
    }

    pub(crate) fn with_model(&self, name: &str, effort: &str) -> Self {
        let mut client = self.clone();
        client.config.name = name.to_owned();
        client.config.reasoning_effort = effort.to_owned();
        client
    }

    pub fn from_config(config: ModelConfig) -> Result<Self> {
        let api_key = std::env::var(&config.api_key_env).with_context(|| {
            format!(
                "{} is not set; export an OpenAI API key before running exploration",
                config.api_key_env
            )
        })?;
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(config.request_timeout_seconds))
            .build()?;
        let url = format!("{}/responses", config.base_url.trim_end_matches('/'));
        Ok(Self::with_transport(config, move |request| {
            send_http(http.post(&url).bearer_auth(&api_key).json(&request))
        }))
    }

    pub async fn structured<T>(
        &self,
        stage: &str,
        instructions: &str,
        input: &str,
        schema_name: &str,
        available: Duration,
        metrics: &MetricsRecorder,
    ) -> Result<T>
    where
        T: DeserializeOwned + JsonSchema,
    {
        self.structured_with_output_limit(
            stage,
            instructions,
            input,
            schema_name,
            available,
            metrics,
            self.config.max_output_tokens,
            None,
        )
        .await
    }

    pub async fn structured_with_min_output_tokens<T>(
        &self,
        stage: &str,
        instructions: &str,
        input: &str,
        schema_name: &str,
        available: Duration,
        metrics: &MetricsRecorder,
        minimum_output_tokens: u32,
    ) -> Result<T>
    where
        T: DeserializeOwned + JsonSchema,
    {
        self.structured_with_output_limit(
            stage,
            instructions,
            input,
            schema_name,
            available,
            metrics,
            self.config.max_output_tokens.max(minimum_output_tokens),
            None,
        )
        .await
    }

    pub async fn structured_with_schema<T: DeserializeOwned + JsonSchema>(
        &self,
        stage: &str,
        instructions: &str,
        input: &str,
        schema_name: &str,
        schema: Value,
        available: Duration,
        metrics: &MetricsRecorder,
    ) -> Result<T> {
        self.structured_with_output_limit(
            stage,
            instructions,
            input,
            schema_name,
            available,
            metrics,
            self.config.max_output_tokens,
            Some(schema),
        )
        .await
    }

    async fn structured_with_output_limit<T>(
        &self,
        stage: &str,
        instructions: &str,
        input: &str,
        schema_name: &str,
        available: Duration,
        metrics: &MetricsRecorder,
        max_output_tokens: u32,
        schema_override: Option<Value>,
    ) -> Result<T>
    where
        T: DeserializeOwned + JsonSchema,
    {
        let started = Instant::now();
        let first = self
            .structured_once(
                stage,
                instructions,
                input,
                schema_name,
                available,
                metrics,
                max_output_tokens,
                schema_override.clone(),
            )
            .await;
        match first {
            Err(error)
                if error.downcast_ref::<InvalidStructuredOutput>().is_some()
                    && started.elapsed() < available =>
            {
                eprintln!("{stage}: model returned malformed JSON; retrying once");
                let retry_instructions = format!(
                    "{instructions}\nReturn exactly one JSON object matching the schema. Do not include commentary, markup, or text before or after the object."
                );
                self.structured_once(
                    stage,
                    &retry_instructions,
                    input,
                    schema_name,
                    available.saturating_sub(started.elapsed()),
                    metrics,
                    max_output_tokens,
                    schema_override,
                )
                .await
            }
            other => other,
        }
    }

    async fn structured_once<T>(
        &self,
        stage: &str,
        instructions: &str,
        input: &str,
        schema_name: &str,
        available: Duration,
        metrics: &MetricsRecorder,
        max_output_tokens: u32,
        schema_override: Option<Value>,
    ) -> Result<T>
    where
        T: DeserializeOwned + JsonSchema,
    {
        if available.is_zero() {
            bail!("no time remains for {stage}");
        }
        let started = Instant::now();
        let timeout = available.min(Duration::from_secs(self.config.request_timeout_seconds));
        let mut schema = match schema_override {
            Some(schema) => schema,
            None => serde_json::to_value(schema_for!(T))?,
        };
        if let Some(object) = schema.as_object_mut() {
            object.remove("$schema");
        }
        enforce_strict_object_requirements(&mut schema);
        let mut request = json!({
            "model": self.config.name,
            "reasoning": {"effort": self.config.reasoning_effort},
            "instructions": instructions,
            "input": input,
            "max_output_tokens": max_output_tokens,
            "store": false,
            "text": {
                "format": {
                    "type": "json_schema",
                    "name": schema_name,
                    "strict": true,
                    "schema": schema
                }
            }
        });

        let requested_tier = self.config.service_tier();
        if let Some(tier) = requested_tier {
            request["service_tier"] = json!(tier);
        }
        let result = tokio::time::timeout(timeout, (self.send)(request)).await;
        match result {
            Err(_) => {
                metrics.record_model_call(ModelCallMetrics {
                    stage: stage.to_string(),
                    model: self.config.name.clone(),
                    reasoning_effort: self.config.reasoning_effort.clone(),
                    elapsed_ms: started.elapsed().as_millis(),
                    success: false,
                    timed_out: true,
                    service_tier: None,
                    response_status: None,
                    incomplete: false,
                    input_tokens: None,
                    cached_input_tokens: None,
                    output_tokens: None,
                    error: Some(format!("timed out after {} ms", timeout.as_millis())),
                });
                bail!("{stage} timed out after {} ms", timeout.as_millis());
            }
            Ok(Err(error)) => {
                let timed_out = error
                    .downcast_ref::<reqwest::Error>()
                    .is_some_and(reqwest::Error::is_timeout);
                metrics.record_model_call(ModelCallMetrics {
                    stage: stage.to_string(),
                    model: self.config.name.clone(),
                    reasoning_effort: self.config.reasoning_effort.clone(),
                    elapsed_ms: started.elapsed().as_millis(),
                    success: false,
                    timed_out,
                    service_tier: None,
                    response_status: None,
                    incomplete: false,
                    input_tokens: None,
                    cached_input_tokens: None,
                    output_tokens: None,
                    error: Some(error.to_string()),
                });
                Err(error)
            }
            Ok(Ok(response)) => {
                let usage = response.get("usage");
                let input_tokens = usage
                    .and_then(|value| value.get("input_tokens"))
                    .and_then(Value::as_u64);
                let cached_input_tokens = usage
                    .and_then(|value| value.pointer("/input_tokens_details/cached_tokens"))
                    .and_then(Value::as_u64);
                let output_tokens = usage
                    .and_then(|value| value.get("output_tokens"))
                    .and_then(Value::as_u64);
                let response_status = response
                    .get("status")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                let incomplete = response_status.as_deref() == Some("incomplete");
                let parsed = if incomplete {
                    let reason = response
                        .pointer("/incomplete_details/reason")
                        .and_then(Value::as_str)
                        .unwrap_or("unknown")
                        .to_string();
                    let refused = response
                        .get("output")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .filter_map(|item| item.get("content").and_then(Value::as_array))
                        .flatten()
                        .any(|part| part.get("type").and_then(Value::as_str) == Some("refusal"));
                    metrics.update(|run| {
                        run.incomplete_response_diagnostics.push(
                            crate::metrics::IncompleteResponseDiagnostic {
                                stage: stage.to_string(),
                                response: response.clone(),
                            },
                        )
                    });
                    Err(IncompleteResponseError {
                        stage: stage.to_string(),
                        reason,
                        refused,
                    }
                    .into())
                } else {
                    extract_output_text(&response).and_then(|text| {
                        parse_structured_output::<T>(
                            &text,
                            stage,
                            &self.config.name,
                            schema_name,
                            metrics,
                        )
                    })
                };
                metrics.record_model_call(ModelCallMetrics {
                    stage: stage.to_string(),
                    model: self.config.name.clone(),
                    reasoning_effort: self.config.reasoning_effort.clone(),
                    elapsed_ms: started.elapsed().as_millis(),
                    success: parsed.is_ok(),
                    timed_out: false,
                    service_tier: response
                        .get("service_tier")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                        .or_else(|| requested_tier.map(|_| "unknown".to_owned())),
                    response_status,
                    incomplete,
                    input_tokens,
                    cached_input_tokens,
                    output_tokens,
                    error: parsed.as_ref().err().map(|error| format!("{error:#}")),
                });
                parsed
            }
        }
    }
}

async fn send_http(request: reqwest::RequestBuilder) -> Result<Value> {
    let response = request.send().await?;
    let status = response.status();
    let body = response.text().await?;
    if !status.is_success() {
        let message = serde_json::from_str::<Value>(&body)
            .ok()
            .and_then(|value| {
                value
                    .pointer("/error/message")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            })
            .unwrap_or_else(|| body.chars().take(500).collect());
        bail!("OpenAI API returned {status}: {message}");
    }
    serde_json::from_str(&body).context("OpenAI API returned invalid JSON")
}

/// OpenAI strict structured outputs require every declared object property to appear in
/// `required`; nullable schemas still let Rust `Option<T>` represent an absent semantic value.
fn enforce_strict_object_requirements(schema: &mut Value) {
    match schema {
        Value::Object(object) => {
            for value in object.values_mut() {
                enforce_strict_object_requirements(value);
            }
            // Schemars annotates Rust numeric types with formats such as `uint64` and
            // `double`; Structured Outputs only supports a small set of string formats.
            object.remove("format");
            // Serde defaults are decoding behavior, not part of the response contract. Schemars
            // may place `default` beside a `$ref`, which the Responses API rejects outright.
            object.remove("default");
            canonicalize_nullable_type(object);
            if let Some(properties) = object.get("properties").and_then(Value::as_object) {
                let required = properties
                    .keys()
                    .cloned()
                    .map(Value::String)
                    .collect::<Vec<_>>();
                object.insert("required".to_string(), Value::Array(required));
            }
        }
        Value::Array(values) => {
            for value in values {
                enforce_strict_object_requirements(value);
            }
        }
        _ => {}
    }
}

fn canonicalize_nullable_type(object: &mut serde_json::Map<String, Value>) {
    let Some(types) = object.get("type").and_then(Value::as_array) else {
        return;
    };
    if types.len() != 2 || !types.iter().any(|value| value == "null") {
        return;
    }
    let Some(non_null_type) = types.iter().find(|value| *value != "null").cloned() else {
        return;
    };

    let mut non_null_branch = object.clone();
    non_null_branch.insert("type".to_string(), non_null_type);
    let title = object.remove("title");
    let description = object.remove("description");
    object.clear();
    if let Some(title) = title {
        object.insert("title".to_string(), title);
    }
    if let Some(description) = description {
        object.insert("description".to_string(), description);
    }
    object.insert(
        "anyOf".to_string(),
        json!([Value::Object(non_null_branch), {"type": "null"}]),
    );
}

fn extract_output_text(response: &Value) -> Result<String> {
    response
        .get("output")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|item| item.get("type").and_then(Value::as_str) == Some("message"))
        .filter_map(|item| item.get("content").and_then(Value::as_array))
        .flatten()
        .find(|part| part.get("type").and_then(Value::as_str) == Some("output_text"))
        .and_then(|part| part.get("text").and_then(Value::as_str))
        .map(str::to_owned)
        .ok_or_else(|| anyhow!("OpenAI response contained no output text"))
}

// Recover only presentation noise around a complete, typed object. Never search for
// an object inside arbitrary prose or repair missing fields / truncated JSON.
fn recover_structured_output<T: DeserializeOwned>(text: &str) -> Result<T> {
    let trimmed = text.trim();
    if let Some(fenced) = trimmed
        .strip_prefix("```json")
        .or_else(|| trimmed.strip_prefix("```"))
    {
        if let Some(body) = fenced.strip_suffix("```") {
            return Ok(serde_json::from_str(body.trim())?);
        }
    }
    anyhow::ensure!(trimmed.starts_with('{'), "expected a JSON object");
    let mut values = serde_json::Deserializer::from_str(trimmed).into_iter::<T>();
    let value = values.next().context("empty structured output")??;
    let suffix = trimmed[values.byte_offset()..].trim();
    // Accept prose only, not a second value, extra delimiters, or a fenced alternative.
    anyhow::ensure!(
        !suffix.is_empty()
            && suffix.chars().next().is_some_and(char::is_alphabetic)
            && !suffix.contains(['{', '}', '[', ']', '`'])
            && serde_json::from_str::<Value>(suffix).is_err(),
        "ambiguous trailing content"
    );
    Ok(value)
}

fn parse_structured_output<T: DeserializeOwned>(
    text: &str,
    stage: &str,
    model: &str,
    schema_name: &str,
    metrics: &MetricsRecorder,
) -> Result<T> {
    match serde_json::from_str::<T>(text) {
        Ok(value) => Ok(value),
        Err(error) => {
            let recovered = recover_structured_output::<T>(text);
            metrics.update(|run| {
                run.structured_output_diagnostics
                    .push(StructuredOutputDiagnostic {
                        stage: stage.to_string(),
                        model: model.to_string(),
                        schema_name: schema_name.to_string(),
                        recovered: recovered.is_ok(),
                        parse_error: error.to_string(),
                        raw_output: text.to_string(),
                    })
            });
            match recovered {
                Ok(value) => {
                    eprintln!(
                        "{stage}: recovered structured JSON formatting; full output saved in metrics diagnostics"
                    );
                    Ok(value)
                }
                Err(_) => Err(InvalidStructuredOutput(format!(
                    "model returned invalid structured JSON: {error}; full output saved in metrics structured_output_diagnostics; output excerpt: {}",
                    diagnostic_excerpt(text)
                )).into()),
            }
        }
    }
}

fn diagnostic_excerpt(value: &str) -> String {
    const MAX_CHARACTERS: usize = 800;
    let compact = value.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut excerpt = compact.chars().take(MAX_CHARACTERS).collect::<String>();
    if compact.chars().count() > MAX_CHARACTERS {
        excerpt.push('…');
    }
    excerpt
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    async fn malformed_planner_output_retries_once_and_retains_both_cost_records() {
        use std::io::{Read, Write};
        for retry_succeeds in [true, false] {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let address = listener.local_addr().unwrap();
            let malformed = "{\"tasks\":[]}</assistant} stray model commentary";
            let responses = [
                malformed,
                if retry_succeeds {
                    "{\"tasks\":[]}"
                } else {
                    malformed
                },
            ];
            let server = std::thread::spawn(move || {
                for text in responses {
                    let (mut socket, _) = listener.accept().unwrap();
                    socket
                        .set_read_timeout(Some(Duration::from_secs(5)))
                        .unwrap();
                    let mut bytes = Vec::new();
                    loop {
                        let mut chunk = [0; 4096];
                        let count = socket.read(&mut chunk).unwrap();
                        assert!(count > 0);
                        bytes.extend_from_slice(&chunk[..count]);
                        if let Some(end) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
                            let header = String::from_utf8_lossy(&bytes[..end]).to_lowercase();
                            let size: usize = header
                                .lines()
                                .find_map(|l| l.strip_prefix("content-length: "))
                                .unwrap()
                                .parse()
                                .unwrap();
                            if bytes.len() >= end + 4 + size {
                                let request: Value =
                                    serde_json::from_slice(&bytes[end + 4..end + 4 + size])
                                        .unwrap();
                                assert_eq!(request["text"]["format"]["strict"], true);
                                break;
                            }
                        }
                    }
                    let body = json!({"status":"completed","output":[{"type":"message","content":[{"type":"output_text","text":text}]}],"usage":{"input_tokens":10,"output_tokens":20}}).to_string();
                    write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap();
                }
            });
            let client = OpenAiClient::from_config(ModelConfig {
                base_url: format!("http://{address}"),
                api_key_env: "PATH".into(),
                ..ModelConfig::default()
            })
            .unwrap();
            let metrics = MetricsRecorder::new(None);
            let result = client
                .structured::<crate::exploration::PlanResponse>(
                    "planner",
                    "Plan tasks",
                    "fixture",
                    "exploration_plan",
                    Duration::from_secs(10),
                    &metrics,
                )
                .await;
            assert_eq!(result.is_ok(), retry_succeeds);
            if let Err(error) = result {
                assert!(error.downcast_ref::<InvalidStructuredOutput>().is_some());
            }
            server.join().unwrap();
            let saved = metrics.finish(Duration::ZERO);
            assert_eq!(saved.model_calls.len(), 2);
            assert_eq!(saved.model_calls[0].output_tokens, Some(20));
            assert_eq!(saved.structured_output_diagnostics[0].raw_output, malformed);
            assert!(!saved.structured_output_diagnostics[0].recovered);
        }
    }

    #[tokio::test]
    async fn injected_transport_uses_no_provider_key_and_shares_request_validation() {
        let config = ModelConfig {
            api_key_env: "CODECLIP_NONEXISTENT_PROVIDER_KEY_FOR_TEST".into(),
            ..Default::default()
        };
        let client = OpenAiClient::with_transport(config, |request| async move {
            assert!(request.get("service_tier").is_none());
            assert_eq!(request["text"]["format"]["strict"], true);
            Ok(
                json!({"status":"completed","output":[{"type":"message","content":[{"type":"output_text","text":"{\"tasks\":[]}"}]}]}),
            )
        });
        let metrics = MetricsRecorder::new(None);
        let plan = client
            .structured::<crate::exploration::PlanResponse>(
                "planner",
                "Plan",
                "test",
                "exploration_plan",
                Duration::from_secs(2),
                &metrics,
            )
            .await
            .unwrap();
        assert!(plan.tasks.is_empty());
        assert_eq!(metrics.finish(Duration::ZERO).model_calls.len(), 1);
    }
    use super::*;

    #[test]
    fn planner_recovers_trailing_prose_and_preserves_full_diagnostics() {
        let metrics = MetricsRecorder::new(None);
        let goal = "Investigate bulk updates and retries. ".repeat(70);
        let value = json!({"tasks": [{"id":"types", "title":"Types", "goal":goal,
            "path_prefixes":["example-service"]}]});
        let text = format!("{value}\nThese tasks cover the requested topic.");
        let plan: crate::exploration::PlanResponse =
            parse_structured_output(&text, "planner", "fixture", "exploration_plan", &metrics)
                .unwrap();
        assert_eq!(plan.tasks[0].goal, goal);
        let saved = serde_json::to_value(metrics.finish(Duration::ZERO)).unwrap();
        let diagnostic = &saved["structured_output_diagnostics"][0];
        assert_eq!(diagnostic["raw_output"], text);
        assert_eq!(diagnostic["recovered"], true);
        assert!(
            diagnostic["parse_error"]
                .as_str()
                .unwrap()
                .contains("trailing characters")
        );
    }

    #[test]
    fn structured_output_accepts_fences_but_rejects_ambiguous_or_invalid_plans() {
        let valid = r#"{"tasks":[]}"#;
        for text in [
            valid.to_string(),
            format!("```json\n{valid}\n```"),
            format!("```\n{valid}\n```"),
        ] {
            let metrics = MetricsRecorder::new(None);
            let _: crate::exploration::PlanResponse =
                parse_structured_output(&text, "planner", "fixture", "exploration_plan", &metrics)
                    .unwrap();
        }
        for text in [
            format!("{valid} {valid}"),
            format!("{valid}}}"),
            format!("{valid} true"),
            format!("{valid} Explanation: {{\"tasks\":[]}}"),
            "{\"tasks\":[".to_string(),
            "{\"wrong\":[]}".to_string(),
            "{\"tasks\":[{\"id\":\"missing-fields\"}]} trailing prose".to_string(),
            format!("Here is the plan: {valid}"),
        ] {
            let metrics = MetricsRecorder::new(None);
            assert!(
                parse_structured_output::<crate::exploration::PlanResponse>(
                    &text,
                    "planner",
                    "fixture",
                    "exploration_plan",
                    &metrics
                )
                .is_err(),
                "{text}"
            );
            let saved = metrics.finish(Duration::ZERO);
            assert_eq!(saved.structured_output_diagnostics[0].raw_output, text);
            assert!(!saved.structured_output_diagnostics[0].recovered);
        }
    }

    #[test]
    fn extracts_text_from_response() {
        let response = json!({
            "output": [{
                "type": "message",
                "content": [{"type": "output_text", "text": "{\"ok\":true}"}]
            }]
        });
        assert_eq!(extract_output_text(&response).unwrap(), "{\"ok\":true}");
    }

    #[test]
    fn strict_schema_requires_nullable_properties_too() {
        let mut schema = json!({
            "type": "object",
            "properties": {
                "name": {"type": "string"},
                "subtitle": {"type": ["string", "null"]}
            },
            "required": ["name"]
        });

        enforce_strict_object_requirements(&mut schema);

        assert_eq!(schema["required"], json!(["name", "subtitle"]));
    }

    #[test]
    fn strict_schema_removes_rust_numeric_formats() {
        let mut schema = json!({"type": "integer", "format": "uint64", "minimum": 0});

        enforce_strict_object_requirements(&mut schema);

        assert!(schema.get("format").is_none());
        assert_eq!(schema["minimum"], 0);
    }

    #[test]
    fn strict_schema_removes_defaults_beside_refs() {
        let mut schema = json!({
            "type": "object",
            "properties": {
                "type": {
                    "$ref": "#/$defs/AnimationType",
                    "default": "sequence"
                }
            }
        });

        enforce_strict_object_requirements(&mut schema);

        assert_eq!(
            schema["properties"]["type"],
            json!({
                "$ref": "#/$defs/AnimationType"
            })
        );
    }

    #[test]
    fn strict_schema_canonicalizes_nullable_arrays() {
        let mut schema = json!({
            "type": ["array", "null"],
            "items": {"type": "string"}
        });

        enforce_strict_object_requirements(&mut schema);

        assert_eq!(
            schema,
            json!({
                "anyOf": [
                    {"type": "array", "items": {"type": "string"}},
                    {"type": "null"}
                ]
            })
        );
    }
}
