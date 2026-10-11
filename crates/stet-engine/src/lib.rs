//! Owned local backend and complete-result admission. No desktop input authority.
mod metadata;
#[cfg(windows)]
mod process;
pub mod stream;

use reqwest::{Client, Response};
use serde_json::{Value, json};
use std::net::TcpListener;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use stet_v2_core::correction::{CorrectionError, CorrectionJob, Identity};
pub use tokio_util::sync::CancellationToken;

// Explicit wire resource bound, independent of model context capacity.
const MAX_RESPONSE: u64 = 4 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineError {
    Configuration,
    Spawn,
    Exited(u32),
    LoadingDeadline,
    Http,
    ResponseTooLarge,
    Protocol,
    UnsupportedTemplate,
    ContextOverflow,
    Cancelled,
    Admission(CorrectionError),
    ModelMetadata,
    TemplateMismatch,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackendState {
    Missing,
    Unloaded,
    Loading,
    Ready,
    Error(EngineError),
    Stopping,
}

#[derive(Debug, Clone)]
pub struct BackendConfig {
    pub executable: PathBuf,
    pub model: PathBuf,
    pub context: usize,
    pub loading_budget: Duration,
    pub request_budget: Duration,
}

/// Contract scheduling reservation; no semantic output-length classification.
pub const SAFETY_TOKENS: usize = 64;
pub fn output_reservation(selected_content_tokens: usize) -> Result<usize, EngineError> {
    selected_content_tokens
        .checked_mul(2)
        .map(|n| n.max(256))
        .ok_or(EngineError::ContextOverflow)
}

async fn cancel_or<T>(
    cancel: &CancellationToken,
    operation: impl std::future::Future<Output = Result<T, EngineError>>,
) -> Result<T, EngineError> {
    tokio::select! { biased;
        _ = cancel.cancelled() => Err(EngineError::Cancelled),
        result = operation => result,
    }
}

/// No constructor accepts an arbitrary external endpoint.
#[cfg(windows)]
pub struct OwnedBackend {
    process: Option<process::OwnedProcess>,
    state: BackendState,
    _model_file: Option<std::fs::File>,
    pub template_sha256: String,
    client: Client,
    url: String,
    secret: String,
    config: BackendConfig,
    pub properties: Value,
    /// Explicit opt-in diagnostic access; never emitted to routine logs.
    pub last_run: Option<Value>,
}

async fn bounded_json(mut response: Response) -> Result<Value, EngineError> {
    if !response.status().is_success() {
        return Err(EngineError::Http);
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| EngineError::Http)? {
        if bytes.len() + chunk.len() > MAX_RESPONSE as usize {
            return Err(EngineError::ResponseTooLarge);
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).map_err(|_| EngineError::Protocol)
}

#[cfg(windows)]
impl OwnedBackend {
    pub fn start(config: BackendConfig) -> Result<Self, EngineError> {
        tokio::runtime::Runtime::new()
            .map_err(|_| EngineError::Spawn)?
            .block_on(Self::start_cancelable(config, CancellationToken::new()))
    }
    /// Cancelling loading drops and reaps only the owned process.
    pub async fn start_cancelable(
        config: BackendConfig,
        cancel: CancellationToken,
    ) -> Result<Self, EngineError> {
        if Instant::now().checked_add(config.loading_budget).is_none() {
            return Err(EngineError::Configuration);
        }
        let budget = config.loading_budget;
        cancel_or(&cancel, async {
            tokio::time::timeout(budget, Self::start_inner(config))
                .await
                .map_err(|_| EngineError::LoadingDeadline)?
        })
        .await
    }
    async fn start_inner(config: BackendConfig) -> Result<Self, EngineError> {
        if !config.executable.is_file()
            || !config.model.is_file()
            || config.context <= 256 + SAFETY_TOKENS
            || config.loading_budget.is_zero()
            || config.request_budget.is_zero()
        {
            return Err(EngineError::Configuration);
        }
        let model = config.model.clone();
        let offline = tokio::task::spawn_blocking(move || metadata::read(&model))
            .await
            .map_err(|_| EngineError::ModelMetadata)??;
        let mut random = [0_u8; 32];
        getrandom::fill(&mut random).map_err(|_| EngineError::Spawn)?;
        let secret: String = random.iter().map(|b| format!("{b:02x}")).collect();
        let socket = TcpListener::bind(("127.0.0.1", 0)).map_err(|_| EngineError::Spawn)?;
        let port = socket.local_addr().map_err(|_| EngineError::Spawn)?.port();
        // Another process winning this bind causes startup/identity refusal, never attachment.
        drop(socket);
        let args = vec![
            "--model".into(),
            config.model.to_string_lossy().into_owned(),
            "--host".into(),
            "127.0.0.1".into(),
            "--port".into(),
            port.to_string(),
            "--ctx-size".into(),
            config.context.to_string(),
            "--parallel".into(),
            "1".into(),
            "--fit".into(),
            "on".into(),
            "--jinja".into(),
            "--reasoning".into(),
            "off".into(),
            "--reasoning-budget".into(),
            "0".into(),
            "--no-webui".into(),
            "--log-disable".into(),
        ];
        let process = process::OwnedProcess::spawn(&config.executable, &args, &secret)?;
        let client = Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(config.request_budget)
            .build()
            .map_err(|_| EngineError::Http)?;
        let mut backend = Self {
            process: Some(process),
            state: BackendState::Loading,
            _model_file: Some(offline.file),
            template_sha256: offline.sha256,
            client,
            url: format!("http://127.0.0.1:{port}"),
            secret,
            config,
            properties: Value::Null,
            last_run: None,
        };
        let deadline = Instant::now() + backend.config.loading_budget;
        loop {
            if let Some(code) = backend
                .process
                .as_ref()
                .ok_or(EngineError::Configuration)?
                .exit_code()?
            {
                return Err(EngineError::Exited(code));
            }
            if Instant::now() >= deadline {
                return Err(EngineError::LoadingDeadline);
            }
            let health = backend
                .client
                .get(format!("{}/health", backend.url))
                .bearer_auth(&backend.secret)
                .timeout(
                    deadline
                        .saturating_duration_since(Instant::now())
                        .min(Duration::from_secs(1)),
                )
                .send()
                .await;
            if let Ok(response) = health
                && response.status().is_success()
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        backend.properties = backend.get("/props").await?;
        let props = &backend.properties;
        if props["model_path"].as_str() != Some(backend.config.model.to_string_lossy().as_ref())
            || props["total_slots"].as_u64() != Some(1)
        {
            return Err(EngineError::Protocol);
        }
        if props["chat_template"].as_str().is_none_or(str::is_empty) {
            return Err(EngineError::UnsupportedTemplate);
        }
        if props["chat_template"].as_str() != Some(offline.template.as_str()) {
            return Err(EngineError::TemplateMismatch);
        }
        // Probe the actual transformation message roles/tokenizer before Ready allows capture.
        let probe_document = stet_v2_core::protection::ProtectedDocument::from_spans(
            "Stet readiness probe.",
            vec![],
        )
        .map_err(|error| EngineError::Admission(CorrectionError::Protection(error)))?;
        let probe = stet_v2_core::correction::messages(&probe_document);
        let turns =
            json!([{"role":"system","content":probe.system},{"role":"user","content":probe.user}]);
        let rendered = backend
            .post("/apply-template", &json!({"messages":turns}))
            .await?;
        let rendered = rendered["prompt"]
            .as_str()
            .ok_or(EngineError::UnsupportedTemplate)?;
        if !rendered.contains(&probe.system) || !rendered.contains(&probe.user) {
            return Err(EngineError::UnsupportedTemplate);
        }
        let tokens = backend
            .post(
                "/tokenize",
                &json!({"content":rendered,"add_special":true,"parse_special":true}),
            )
            .await?;
        if tokens["tokens"]
            .as_array()
            .is_none_or(|tokens| tokens.is_empty() || tokens.iter().any(|v| v.as_u64().is_none()))
        {
            return Err(EngineError::Protocol);
        }
        // Every supported endpoint must require the ephemeral child-only secret.
        let unauthenticated = backend
            .client
            .get(format!("{}/props", backend.url))
            .send()
            .await
            .map_err(|_| EngineError::Http)?;
        if unauthenticated.status().as_u16() != 401 {
            return Err(EngineError::Protocol);
        }
        backend.state = BackendState::Ready;
        Ok(backend)
    }

    async fn get(&self, endpoint: &str) -> Result<Value, EngineError> {
        bounded_json(
            self.client
                .get(format!("{}{endpoint}", self.url))
                .bearer_auth(&self.secret)
                .send()
                .await
                .map_err(|_| EngineError::Http)?,
        )
        .await
    }

    async fn post(&self, endpoint: &str, body: &Value) -> Result<Value, EngineError> {
        bounded_json(
            self.client
                .post(format!("{}{endpoint}", self.url))
                .bearer_auth(&self.secret)
                .json(body)
                .send()
                .await
                .map_err(|_| EngineError::Http)?,
        )
        .await
    }

    /// Runs the same public correction job used by future host composition.
    /// Streaming callback receives display text, never replacement eligibility.
    pub fn correct(
        &mut self,
        job: &mut CorrectionJob,
        identity: Identity,
        display: impl FnMut(&str) -> bool,
    ) -> Result<Value, EngineError> {
        tokio::runtime::Runtime::new()
            .map_err(|_| EngineError::Spawn)?
            .block_on(self.correct_cancelable(job, identity, CancellationToken::new(), display))
    }
    pub fn state(&self) -> BackendState {
        if self.state == BackendState::Ready {
            if let Some(process) = &self.process {
                match process.exit_code() {
                    Ok(Some(code)) => return BackendState::Error(EngineError::Exited(code)),
                    Err(error) => return BackendState::Error(error),
                    Ok(None) => {}
                }
            } else {
                return BackendState::Unloaded;
            }
        }
        self.state.clone()
    }
    pub fn config(&self) -> &BackendConfig {
        &self.config
    }
    pub fn stop(&mut self) {
        self.state = BackendState::Stopping;
        drop(self.process.take());
        drop(self._model_file.take());
        self.state = BackendState::Unloaded;
    }
    /// Cancellation wins every transport wait, including stalled headers and bodies.
    /// A cancelled generation stops the owned child; restart establishes a fresh ready identity.
    pub async fn correct_cancelable(
        &mut self,
        job: &mut CorrectionJob,
        identity: Identity,
        cancel: CancellationToken,
        display: impl FnMut(&str) -> bool,
    ) -> Result<Value, EngineError> {
        self.last_run = None;
        job.begin_generation(identity)
            .map_err(EngineError::Admission)?;
        if self.state != BackendState::Ready {
            return Err(EngineError::Configuration);
        }
        let result = cancel_or(&cancel, self.correct_inner(job, identity, display)).await;
        if let Err(error) = &result {
            if *error == EngineError::Cancelled {
                job.cancel();
                self.stop();
            } else if !matches!(
                error,
                EngineError::Admission(_) | EngineError::ContextOverflow
            ) {
                self.state = BackendState::Error(error.clone());
            }
        }
        result
    }
    async fn correct_inner(
        &mut self,
        job: &mut CorrectionJob,
        identity: Identity,
        mut display: impl FnMut(&str) -> bool,
    ) -> Result<Value, EngineError> {
        let messages = job
            .begin_generation(identity)
            .map_err(EngineError::Admission)?;
        if let Some(code) = self
            .process
            .as_ref()
            .ok_or(EngineError::Configuration)?
            .exit_code()?
        {
            return Err(EngineError::Exited(code));
        }
        let turns = json!([{"role":"system", "content":messages.system}, {"role":"user", "content":messages.user}]);
        let template = self
            .post("/apply-template", &json!({"messages":turns}))
            .await?;
        let prompt = template["prompt"]
            .as_str()
            .ok_or(EngineError::UnsupportedTemplate)?;
        if !prompt.contains(&messages.system) || !prompt.contains(&messages.user) {
            return Err(EngineError::UnsupportedTemplate);
        }
        let tokenized = self
            .post(
                "/tokenize",
                &json!({"content":prompt, "add_special":true, "parse_special":true}),
            )
            .await?;
        let input_tokens = tokenized["tokens"]
            .as_array()
            .ok_or(EngineError::Protocol)?
            .len();
        let selected = self
            .post(
                "/tokenize",
                &json!({"content":job.original(),"add_special":false,"parse_special":false}),
            )
            .await?;
        let selected_content_tokens = selected["tokens"]
            .as_array()
            .ok_or(EngineError::Protocol)?
            .len();
        let output_tokens = output_reservation(selected_content_tokens)?;
        let slots = self.get("/slots").await?;
        let capacity = slots
            .as_array()
            .filter(|s| s.len() == 1)
            .and_then(|s| s[0]["n_ctx"].as_u64())
            .ok_or(EngineError::Protocol)? as usize;
        if input_tokens
            .checked_add(output_tokens)
            .and_then(|n| n.checked_add(SAFETY_TOKENS))
            .is_none_or(|n| n > capacity)
        {
            // Explicit diagnostic consumers can inspect measured admission
            // evidence in RAM. Rejected text never becomes a corrected proof.
            self.last_run = Some(json!({
                "messages":turns, "rendered_prompt":prompt,
                "input_tokens":input_tokens, "selected_content_tokens":selected_content_tokens,
                "slot_capacity":capacity, "template_sha256":self.template_sha256,
                "requested":{"output_tokens":output_tokens,"margin_tokens":SAFETY_TOKENS},
                "admission":"context_overflow", "raw_output":null, "finish_reason":null
            }));
            return Err(EngineError::ContextOverflow);
        }
        let mut response = self
            .client
            .post(format!("{}/v1/chat/completions", self.url))
            .bearer_auth(&self.secret)
            .json(
                &json!({"messages":turns, "stream":true, "temperature":0.0, "top_k":1,
                "max_tokens":output_tokens, "stream_options":{"include_usage":true}}),
            )
            .send()
            .await
            .map_err(|_| EngineError::Http)?;
        if !response.status().is_success() {
            return Err(EngineError::Http);
        }
        let content_type = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        if !content_type.starts_with("text/event-stream") {
            return Err(EngineError::Protocol);
        }
        let mut decoder = stream::Decoder::new(MAX_RESPONSE as usize);
        let output = loop {
            let chunk = response
                .chunk()
                .await
                .map_err(|_| EngineError::Http)?
                .ok_or(EngineError::Protocol)?;
            if let Some(output) = decoder.push(&chunk, |chunk| display(chunk))? {
                break output;
            }
        };
        let report = json!({"messages": turns, "rendered_prompt":prompt, "raw_output":output.text, "finish_reason":output.finish,
            "input_tokens":input_tokens, "selected_content_tokens":selected_content_tokens, "slot_capacity":capacity, "usage":output.usage,
            "template_sha256":self.template_sha256,
            "requested": {"temperature":0.0,"top_k":1,"output_tokens":output_tokens,
                "margin_tokens":SAFETY_TOKENS,"reasoning":"off","reasoning_budget":0}});
        self.last_run = Some(report.clone());
        job.complete(identity, &output.text, &output.finish, false)
            .map_err(|error| {
                // These error types contain enum codes only, never user content.
                self.last_run.as_mut().expect("saved report")["admission_error"] =
                    json!(format!("{error:?}"));
                EngineError::Admission(error)
            })?;
        Ok(report)
    }
}

#[cfg(test)]
mod cancellation_tests {
    use super::*;
    use std::io::{Read, Write};
    /// Real sockets hold either response headers or a partial JSON body indefinitely.
    /// The production cancellation combinator must finish without response completion.
    async fn stalled(body: bool) {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let address = listener.local_addr().unwrap();
        let cancel = CancellationToken::new();
        let server_cancel = cancel.clone();
        let (release, held) = std::sync::mpsc::channel();
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                let mut byte = [0];
                socket.read_exact(&mut byte).unwrap();
                request.push(byte[0]);
            }
            if body {
                socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\nContent-Type: application/json\r\n\r\n{").unwrap();
                socket.flush().unwrap();
            }
            if !body {
                server_cancel.cancel();
            }
            // Socket remains open until the operation has returned its cancellation verdict.
            held.recv().unwrap();
        });
        let client = Client::builder().no_proxy().build().unwrap();
        let result = cancel_or(&cancel, async {
            let mut response = client
                .get(format!("http://{address}/"))
                .send()
                .await
                .map_err(|_| EngineError::Http)?;
            if body {
                assert_eq!(response.chunk().await.unwrap().unwrap().as_ref(), b"{");
                let cancel = cancel.clone();
                tokio::spawn(async move {
                    tokio::task::yield_now().await;
                    cancel.cancel();
                });
            }
            bounded_json(response).await
        })
        .await;
        assert_eq!(result, Err(EngineError::Cancelled));
        release.send(()).unwrap();
        server.join().unwrap();
    }
    #[tokio::test]
    async fn cancelled_while_headers_stall() {
        stalled(false).await;
    }
    #[tokio::test]
    async fn cancelled_while_body_stalls() {
        stalled(true).await;
    }
}

#[cfg(test)]
mod reservation_tests {
    use super::*;
    #[test]
    fn reservation_uses_selected_content_tokens_and_contract_floor() {
        assert_eq!(output_reservation(1), Ok(256));
        assert_eq!(output_reservation(128), Ok(256));
        assert_eq!(output_reservation(129), Ok(258));
        assert_eq!(output_reservation(1024), Ok(2048));
        assert_eq!(
            output_reservation(usize::MAX),
            Err(EngineError::ContextOverflow)
        );
        assert_eq!(SAFETY_TOKENS, 64);
    }
}

#[cfg(all(test, windows))]
mod correction_tests {
    use super::*;
    use std::io::{Read, Write};
    use stet_v2_core::protection::{ProtectionError, full_correction};

    #[test]
    #[ignore = "spawned only as an owned process fixture"]
    fn owned_child() {
        std::thread::sleep(Duration::from_secs(60));
    }

    fn job(number: u64, original: &str) -> CorrectionJob {
        CorrectionJob::new(
            Identity {
                job: number,
                model: 1,
                config: 1,
            },
            full_correction(original, &[]).unwrap(),
        )
    }

    fn replies(job: &CorrectionJob, capacity: usize, status: u16, output: &str) -> Vec<String> {
        let messages = job.messages();
        let mut responses = [
            json!({"prompt":format!("{}\n{}", messages.system, messages.user)}),
            json!({"tokens":[1]}),
            json!({"tokens":[1]}),
            json!([{"n_ctx":capacity}]),
        ]
        .into_iter()
        .map(|body| response(200, "application/json", &body.to_string()))
        .collect::<Vec<_>>();
        if capacity >= 321 {
            let wire = format!(
                "data: {}\n\ndata: [DONE]\n\n",
                json!({"choices":[{"index":0,"delta":{"content":output},"finish_reason":"stop"}]})
            );
            responses.push(response(status, "text/event-stream", &wire));
        }
        responses
    }

    fn response(status: u16, content_type: &str, body: &str) -> String {
        format!(
            "HTTP/1.1 {status} Test\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    fn backend(responses: Vec<String>) -> (OwnedBackend, std::thread::JoinHandle<()>) {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let address = listener.local_addr().unwrap();
        listener.set_nonblocking(true).unwrap();
        let server = std::thread::spawn(move || {
            for response in responses {
                let deadline = Instant::now() + Duration::from_secs(5);
                let mut socket = loop {
                    match listener.accept() {
                        Ok((socket, _)) => break socket,
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                            assert!(Instant::now() < deadline, "missing fixture request");
                            std::thread::sleep(Duration::from_millis(1));
                        }
                        Err(error) => panic!("fixture accept: {error}"),
                    }
                };
                socket.set_nonblocking(false).unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut headers = Vec::new();
                while !headers.ends_with(b"\r\n\r\n") {
                    let mut byte = [0];
                    socket.read_exact(&mut byte).unwrap();
                    headers.push(byte[0]);
                }
                let length = std::str::from_utf8(&headers)
                    .unwrap()
                    .lines()
                    .find_map(|line| {
                        line.to_ascii_lowercase()
                            .strip_prefix("content-length: ")
                            .and_then(|value| value.parse::<usize>().ok())
                    })
                    .unwrap_or(0);
                socket.read_exact(&mut vec![0; length]).unwrap();
                socket.write_all(response.as_bytes()).unwrap();
            }
        });
        let executable = std::env::current_exe().unwrap();
        let process = process::OwnedProcess::spawn(
            &executable,
            &[
                "--exact".into(),
                "correction_tests::owned_child".into(),
                "--ignored".into(),
            ],
            "fixture",
        )
        .unwrap();
        (
            OwnedBackend {
                process: Some(process),
                state: BackendState::Ready,
                _model_file: None,
                template_sha256: "fixture".into(),
                client: Client::builder()
                    .no_proxy()
                    .timeout(Duration::from_secs(5))
                    .build()
                    .unwrap(),
                url: format!("http://{address}"),
                secret: "fixture".into(),
                config: BackendConfig {
                    executable,
                    model: PathBuf::new(),
                    context: 8192,
                    loading_budget: Duration::from_secs(5),
                    request_budget: Duration::from_secs(5),
                },
                properties: Value::Null,
                last_run: None,
            },
            server,
        )
    }

    #[tokio::test]
    async fn rejected_completed_output_preserves_typed_error_and_ready_backend_for_next_job() {
        let mut rejected = job(1, "teh `code`");
        let mut next = job(2, "teh package");
        let responses = [
            replies(&rejected, 8192, 200, "the code"),
            replies(&next, 8192, 200, "the package"),
        ]
        .concat();
        let (mut backend, server) = backend(responses);
        let error = backend
            .correct_cancelable(
                &mut rejected,
                Identity {
                    job: 1,
                    model: 1,
                    config: 1,
                },
                CancellationToken::new(),
                |_| true,
            )
            .await;
        assert_eq!(
            error,
            Err(EngineError::Admission(CorrectionError::Protection(
                ProtectionError::MarkerMismatch
            )))
        );
        assert_eq!(backend.state(), BackendState::Ready);
        assert_eq!(rejected.original(), "teh `code`");
        assert_eq!(rejected.corrected(), None);
        assert_eq!(
            rejected.take_replacement(rejected.identity()),
            Err(CorrectionError::NotComplete)
        );
        assert_eq!(
            backend.last_run.as_ref().unwrap()["admission_error"],
            "Protection(MarkerMismatch)"
        );
        let identity = next.identity();
        assert!(
            backend
                .correct_cancelable(&mut next, identity, CancellationToken::new(), |_| true)
                .await
                .is_ok()
        );
        assert_eq!(next.corrected(), Some("the package"));
        assert_eq!(backend.state(), BackendState::Ready);
        backend.stop();
        server.join().unwrap();
    }

    #[tokio::test]
    async fn token_limit_refuses_replacement_and_preserves_backend_for_a_fresh_job() {
        let mut rejected = job(1, "teh package");
        let mut next = job(2, "teh package");
        let mut responses = replies(&rejected, 8192, 200, "unfinished correction");
        let limited = responses.last_mut().unwrap();
        assert!(limited.contains("\"finish_reason\":\"stop\""));
        *limited = limited.replace("\"finish_reason\":\"stop\"", "\"finish_reason\":\"length\"");
        // The HTTP fixture must describe the modified body length accurately.
        let (headers, body) = limited.split_once("\r\n\r\n").unwrap();
        let content_type = headers
            .lines()
            .find(|line| line.starts_with("Content-Type:"))
            .unwrap();
        *limited = response(200, content_type.trim_start_matches("Content-Type: "), body);
        responses.extend(replies(&next, 8192, 200, "the package"));
        let (mut backend, server) = backend(responses);
        let identity = rejected.identity();
        assert_eq!(
            backend
                .correct_cancelable(&mut rejected, identity, CancellationToken::new(), |_| true)
                .await,
            Err(EngineError::Admission(CorrectionError::IncompleteOutput))
        );
        assert_eq!(rejected.original(), "teh package");
        assert_eq!(rejected.corrected(), None);
        assert_eq!(
            rejected.take_replacement(identity),
            Err(CorrectionError::NotComplete)
        );
        assert_eq!(backend.state(), BackendState::Ready);
        let identity = next.identity();
        assert!(
            backend
                .correct_cancelable(&mut next, identity, CancellationToken::new(), |_| true)
                .await
                .is_ok()
        );
        assert_eq!(next.corrected(), Some("the package"));
        backend.stop();
        server.join().unwrap();
    }

    #[tokio::test]
    async fn overflow_invalidates_previous_proof_but_preserves_ready_backend() {
        let mut rejected = job(1, "teh package");
        rejected
            .complete(rejected.identity(), "the package", "stop", false)
            .unwrap();
        let (mut backend, server) = backend(replies(&rejected, 320, 200, "unused"));
        let identity = rejected.identity();
        assert_eq!(
            backend
                .correct_cancelable(&mut rejected, identity, CancellationToken::new(), |_| true)
                .await,
            Err(EngineError::ContextOverflow)
        );
        assert_eq!(backend.state(), BackendState::Ready);
        assert_eq!(rejected.corrected(), None);
        assert_eq!(
            rejected.take_replacement(identity),
            Err(CorrectionError::NotComplete)
        );
        assert_eq!(
            backend.last_run.as_ref().unwrap()["raw_output"],
            Value::Null
        );
        backend.stop();
        server.join().unwrap();
    }

    #[tokio::test]
    async fn transport_protocol_failure_still_errors_and_callback_cancel_stops_backend() {
        for (status, output, cancel, expected) in [
            (500, "the package", false, EngineError::Http),
            (200, "", false, EngineError::Protocol),
            (200, "the package", true, EngineError::Cancelled),
        ] {
            let mut rejected = job(1, "teh package");
            let (mut backend, server) = backend(replies(&rejected, 8192, status, output));
            let identity = rejected.identity();
            assert_eq!(
                backend
                    .correct_cancelable(&mut rejected, identity, CancellationToken::new(), |_| {
                        !cancel
                    })
                    .await,
                Err(expected.clone())
            );
            assert_eq!(rejected.corrected(), None);
            if cancel {
                assert_eq!(backend.state(), BackendState::Unloaded);
                assert!(backend.process.is_none());
                assert_eq!(
                    rejected.take_replacement(identity),
                    Err(CorrectionError::Cancelled)
                );
            } else {
                assert_eq!(backend.state(), BackendState::Error(expected));
                assert_eq!(
                    rejected.take_replacement(identity),
                    Err(CorrectionError::NotComplete)
                );
            }
            backend.stop();
            server.join().unwrap();
        }
    }
}
