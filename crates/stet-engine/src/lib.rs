//! Owned local backend and complete-result admission. No desktop input authority.
//!
//! Per-run sampling is optional and validated, never clamped. `Sampling::default()` is the
//! frozen greedy request every earlier build sent (temperature 0.0, top_k 1, and no
//! top_p/min_p key); `correct_cancelable_sampled` and `converse_cancelable_sampled` carry a
//! caller's values. A non-finite or out-of-range value is `EngineError::Sampling` before any
//! transport, job state or backend-state change, so the previous proof and the state table
//! are preserved.
mod chunk;
mod hardware;
mod lfm3;
mod metadata;
#[cfg(windows)]
mod process;
pub mod stream;
mod telemetry;

pub use hardware::{BackendDevice, BackendLauncher, LaunchRequest, ResolvedLaunch};
#[cfg(windows)]
pub use hardware::{Capability, probe_backend};

/// Why the engine asks the presentation layer to replace its provisional preview.
/// Layout recoveries are not output-limit regenerations and must never be labeled as such.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResetReason {
    /// A length-limited attempt is regenerated with a larger token budget.
    OutputBudget,
    /// One multiline paragraph chunk failed layout admission and is retried line by line.
    ChunkLayout,
    /// Whole-document layout admission failed and the document is retried line by line.
    WholeLayout,
    /// The streamed preview diverged from the admitted chunk and was reconciled.
    PreviewReconciled,
}
use reqwest::{Client, Response};
use serde_json::{Value, json};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use stet_v2_core::correction::{CorrectionError, CorrectionJob, Identity, Messages};
pub use tokio_util::sync::CancellationToken;

// Explicit wire resource bound, independent of model context capacity.
const MAX_RESPONSE: u64 = 4 * 1024 * 1024;

/// Optional per-run sampling for one request. Every field is `None` by default, which is the
/// frozen greedy request: temperature 0.0, top_k 1 and no top_p/min_p key. A supplied value
/// is sent exactly as given; ranges are validated, never clamped, and an invalid value is a
/// typed `EngineError::Sampling` rather than a silent adjustment.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Sampling {
    pub temperature: Option<f64>,
    pub top_k: Option<u64>,
    pub top_p: Option<f64>,
    pub min_p: Option<f64>,
}

/// The sampling value a caller supplied outside its accepted range. The ranges mirror the
/// settings actions (`sampling_set`), so a value the host stored is never refused at run time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SamplingError {
    Temperature,
    TopK,
    TopP,
    MinP,
}

impl Sampling {
    /// Refuse out-of-range or non-finite values; nothing is clamped. An unset field is the
    /// frozen greedy default, not a validation failure.
    pub fn validate(self) -> Result<(), SamplingError> {
        if self
            .temperature
            .is_some_and(|value| !(0.0..=2.0).contains(&value))
        {
            return Err(SamplingError::Temperature);
        }
        if self
            .top_k
            .is_some_and(|value| !(1..=65_536).contains(&value))
        {
            return Err(SamplingError::TopK);
        }
        if self
            .top_p
            .is_some_and(|value| !(0.0..=1.0).contains(&value))
        {
            return Err(SamplingError::TopP);
        }
        if self
            .min_p
            .is_some_and(|value| !(0.0..=1.0).contains(&value))
        {
            return Err(SamplingError::MinP);
        }
        Ok(())
    }

    /// The values actually sent: `temperature`/`top_k` always (the frozen greedy defaults
    /// when unset), so an unset run sends exactly the previous request body.
    fn applied(self) -> (f64, u64) {
        (self.temperature.unwrap_or(0.0), self.top_k.unwrap_or(1))
    }
}

/// The wire keys for one request. `top_p`/`min_p` are sent only when a caller supplied them,
/// so an unset run sends the exact bytes earlier builds sent.
fn with_sampling(mut body: Value, sampling: Sampling) -> Value {
    let (temperature, top_k) = sampling.applied();
    body["temperature"] = json!(temperature);
    body["top_k"] = json!(top_k);
    if let Some(top_p) = sampling.top_p {
        body["top_p"] = json!(top_p);
    }
    if let Some(min_p) = sampling.min_p {
        body["min_p"] = json!(min_p);
    }
    body
}

/// What the request applied, for `last_run` diagnostics: the same values as the wire keys, so
/// a caller can see exactly which sampler value the engine sent.
fn sampling_report(sampling: Sampling) -> Value {
    with_sampling(json!({}), sampling)
}

/// The correction report's `requested` block: the applied sampler values plus the scheduling
/// reservation this request used. Launch hardware is explicitly labelled as requested; the
/// backend's own applied state is not inferred from these flags.
fn requested_report(sampling: Sampling, output_tokens: usize, hardware: LaunchHardware) -> Value {
    let mut requested = sampling_report(sampling);
    requested["output_tokens"] = json!(output_tokens);
    requested["margin_tokens"] = json!(SAFETY_TOKENS);
    requested["reasoning"] = json!("off");
    requested["reasoning_budget"] = json!(0);
    requested["launch_hardware"] = launch_hardware_report(hardware);
    requested
}

/// Requested launch hardware for diagnostics. This block never says "effective": only the
/// backend could report an applied layer count or flash-attention state, and this engine
/// does not read one from launch flags.
fn launch_hardware_report(hardware: LaunchHardware) -> Value {
    json!({
        "status": "requested",
        "gpu_layers": hardware
            .gpu_layers
            .map_or_else(|| json!("auto"), |layers| json!(layers)),
        "flash_attention": hardware.flash_attention.as_flag(),
    })
}

/// Loopback client: no proxy, no redirect following, one request budget.
/// Used for the owned child and for the transient pre-stream retry that is
/// made only while that child is already running.
fn backend_client(request_budget: Duration) -> Result<Client, EngineError> {
    Client::builder()
        .no_proxy()
        .pool_max_idle_per_host(0)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(request_budget)
        .build()
        .map_err(|_| EngineError::Http)
}

/// The single production argument list for the owned child. Auto omits `--device`, preserving
/// the previous launch. CPU and CUDA use the explicit device resolved from capability proof.
/// Logs stay enabled because the owned drain is installed before the child resumes.
fn launch_args(
    config: &BackendConfig,
    port: u16,
    resolved: &ResolvedLaunch,
) -> Result<Vec<String>, EngineError> {
    let mut args = Vec::new();
    if resolved.launcher == BackendLauncher::UnifiedServe {
        args.push("serve".into());
    }
    args.extend([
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
    ]);
    if let Some(device) = resolved.device.as_deref() {
        args.push("--device".into());
        args.push(device.into());
    }
    args.extend([
        "--gpu-layers".into(),
        resolved
            .gpu_layers
            .map_or_else(|| "auto".into(), |layers| layers.to_string()),
        "--flash-attn".into(),
        resolved.flash_attention.as_flag().into(),
        "--jinja".into(),
        "--reasoning".into(),
        "off".into(),
        "--reasoning-budget".into(),
        "0".into(),
        "--no-webui".into(),
        // The reviewed builds hide startup hardware facts at their default
        // verbosity. Keep a stable plain format for the bounded filter; never
        // enable file logging.
        "--log-verbosity".into(),
        "4".into(),
        "--no-log-prefix".into(),
        "--no-log-timestamps".into(),
        "--log-colors".into(),
        "off".into(),
    ]);
    Ok(args)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineError {
    Configuration,
    Spawn,
    Exited(u32),
    /// A fixed startup-log category, without retaining the model name, path or log text.
    UnsupportedArchitecture {
        exit_code: u32,
    },
    LoadingDeadline,
    Http,
    BackendStatus {
        endpoint: &'static str,
        status: u16,
    },
    ResponseTooLarge,
    Protocol,
    UnsupportedTemplate,
    ContextOverflow,
    Cancelled,
    /// A caller-supplied sampler value outside its accepted range: refused, never clamped.
    Sampling(SamplingError),
    Admission(CorrectionError),
    ModelMetadata,
    TemplateMismatch,
    /// The executable did not advertise the launch controls this host emits.
    UnsupportedHardware,
    /// The executable advertised CUDA but returned no exact usable device ID.
    DeviceUnavailable,
    /// CUDA was requested with an explicit zero GPU-layer count.
    HardwareConflict,
}

/// Actionable diagnosis when a previously GPU-backed server loses live CUDA residency.
pub const GPU_LOST_MESSAGE: &str = "The model lost GPU access after sleep or a device change. Load or restart the model to restore GPU acceleration.";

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

/// Requested launch hardware for the owned backend. `gpu_layers: None` is the backend's
/// own `auto` offload policy, never a guessed VRAM fit. These values are what the host
/// asked the backend to use; the engine makes no claim that the backend applied them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LaunchHardware {
    pub gpu_layers: Option<u32>,
    pub flash_attention: FlashAttention,
}

/// Flash-attention request. `Auto` lets the backend decide; `On` and `Off` are explicit.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum FlashAttention {
    #[default]
    Auto,
    On,
    Off,
}

impl FlashAttention {
    fn as_flag(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::On => "on",
            Self::Off => "off",
        }
    }
}

/// Setup-time availability without spawning the owned process. Missing names an absent
/// owned artifact (the setup reason a surface must explain); Unloaded means both are
/// present and a load may begin. Loading/Ready/Error/Stopping describe a running backend.
pub fn availability(config: &BackendConfig) -> BackendState {
    if config.executable.is_file() && config.model.is_file() {
        BackendState::Unloaded
    } else {
        BackendState::Missing
    }
}

/// Contract scheduling reservation; no semantic output-length classification.
pub const SAFETY_TOKENS: usize = 64;
pub fn output_reservation(selected_content_tokens: usize) -> Result<usize, EngineError> {
    selected_content_tokens
        .checked_mul(2)
        .map(|n| n.max(256))
        .ok_or(EngineError::ContextOverflow)
}

/// Actual measured request accounting from the owned server's own tokenizer.
struct Measured {
    prompt: String,
    turns: Value,
    input_tokens: usize,
    selected_content_tokens: usize,
    output_tokens: usize,
    response_format: Option<Value>,
    repeat_penalty: Option<f64>,
}

impl Measured {
    /// The reserved output budget and the margin must fit the per-slot capacity.
    fn fits(&self, capacity: usize) -> bool {
        self.input_tokens
            .checked_add(self.output_tokens)
            .and_then(|total| total.checked_add(SAFETY_TOKENS))
            .is_some_and(|required| required <= capacity)
    }
}
async fn cancel_or<T>(
    cancel: &CancellationToken,
    operation: impl std::future::Future<Output = Result<T, EngineError>>,
) -> Result<T, EngineError> {
    let result = tokio::select! { biased;
        _ = cancel.cancelled() => Err(EngineError::Cancelled),
        result = operation => result,
    };
    // An operation may consume its final buffered frame without yielding after a display
    // callback cancels. Recheck before returning so that completion cannot beat that signal.
    if cancel.is_cancelled() {
        Err(EngineError::Cancelled)
    } else {
        result
    }
}

/// Retryable only when the failure is a failed fresh transport attempt: the response body
/// was never read, so no output could have been displayed. Admission, capacity, cancellation,
/// protocol/cap, spawn, exit and loading-deadline outcomes are never retried here.
fn is_transient(error: &EngineError) -> bool {
    matches!(
        error,
        EngineError::Http
            | EngineError::BackendStatus {
                status: 500..=599,
                ..
            }
    )
}

/// The chat route accepts only plain role/content turns; nothing else is interpreted.
fn valid_conversation(messages: &Value) -> bool {
    messages.as_array().is_some_and(|turns| {
        !turns.is_empty()
            && turns.iter().all(|turn| {
                matches!(turn["role"].as_str(), Some("system" | "user" | "assistant"))
                    && turn["content"].as_str().is_some()
            })
    })
}

/// No constructor accepts an arbitrary external endpoint.
#[cfg(windows)]
pub struct OwnedBackend {
    /// Current run's outbound JSON and template renderings, in RAM only.
    pub requests: Arc<Mutex<Vec<Value>>>,
    backend_help: String,
    arguments: Vec<String>,
    startup_requests: Vec<Value>,
    process: Option<process::OwnedProcess>,
    state: BackendState,
    _model_file: Option<std::fs::File>,
    pub template_sha256: String,
    client: Client,
    url: String,
    secret: String,
    config: BackendConfig,
    hardware: LaunchHardware,
    pub properties: Value,
    /// Explicit opt-in diagnostic access; never emitted to routine logs.
    pub last_run: Option<Value>,
    /// Bounded pre-stream transient retries already used by the current request.
    retries: usize,
    /// This launch asked for CUDA, the probe reported no usable device, and the CPU retry
    /// started the server. Recorded so callers can state the fallback instead of inferring it.
    fell_back_to_cpu: bool,
}

impl OwnedBackend {
    pub fn fell_back_to_cpu(&self) -> bool {
        self.fell_back_to_cpu
    }
}

async fn bounded_json(
    mut response: Response,
    endpoint: &'static str,
) -> Result<Value, EngineError> {
    if !response.status().is_success() {
        return Err(EngineError::BackendStatus {
            endpoint,
            status: response.status().as_u16(),
        });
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
        Self::start_cancelable_request(config, LaunchRequest::default(), cancel).await
    }
    /// Compatibility entry point for callers that only carry layer/flash requests. It is the
    /// Auto device policy; it does not guess a GPU or probe a custom executable.
    pub async fn start_cancelable_hardware(
        config: BackendConfig,
        hardware: LaunchHardware,
        cancel: CancellationToken,
    ) -> Result<Self, EngineError> {
        Self::start_cancelable_request(
            config,
            LaunchRequest {
                hardware,
                device: BackendDevice::Auto,
            },
            cancel,
        )
        .await
    }
    /// Preferred entry point: one shared device choice plus retained per-model layers/flash.
    pub async fn start_cancelable_request(
        config: BackendConfig,
        request: LaunchRequest,
        cancel: CancellationToken,
    ) -> Result<Self, EngineError> {
        if Instant::now().checked_add(config.loading_budget).is_none() {
            return Err(EngineError::Configuration);
        }
        let budget = config.loading_budget;
        let deadline = Instant::now() + budget;
        let started = cancel_or(&cancel, async {
            tokio::time::timeout(budget, Self::start_inner(config.clone(), request, deadline))
                .await
                .map_err(|_| EngineError::LoadingDeadline)?
        })
        .await;
        // An older profile may still request CUDA explicitly. If the server advertises CUDA
        // but reports no usable device, this launch runs on CPU instead of leaving the owner
        // in an error state. The stored request is untouched; only this launch falls back.
        if request.device == BackendDevice::Cuda
            && matches!(&started, Err(EngineError::DeviceUnavailable))
        {
            let retried = cancel_or(&cancel, async {
                tokio::time::timeout(
                    budget,
                    Self::start_inner(
                        config,
                        LaunchRequest {
                            hardware: request.hardware,
                            device: BackendDevice::Cpu,
                        },
                        deadline,
                    ),
                )
                .await
                .map_err(|_| EngineError::LoadingDeadline)?
            })
            .await?;
            let mut retried = retried;
            retried.fell_back_to_cpu = true;
            return Ok(retried);
        }
        started
    }
    async fn start_inner(
        config: BackendConfig,
        request: LaunchRequest,
        deadline: Instant,
    ) -> Result<Self, EngineError> {
        if availability(&config) != BackendState::Unloaded
            || config.context <= 256 + SAFETY_TOKENS
            || config.loading_budget.is_zero()
            || config.request_budget.is_zero()
        {
            return Err(EngineError::Configuration);
        }
        if request.device == BackendDevice::Cuda && request.hardware.gpu_layers == Some(0) {
            return Err(EngineError::HardwareConflict);
        }
        // Every owned launch proves the executable advertises the flags this host emits.
        // Auto keeps the previous arguments and does not need a CUDA device ID, so it skips
        // the expensive `--list-devices` probe; its GPU evidence comes from the child itself.
        let probe_devices = request.device == BackendDevice::Cuda;
        let capability =
            hardware::probe_backend_async(&config.executable, probe_devices, deadline).await?;
        let host_has_cuda = capability.cuda_device.is_some();
        let backend_help = capability.help.clone();
        let resolved = hardware::resolve(request, capability)?;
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
        let args = launch_args(&config, port, &resolved)?;
        let mut process = process::OwnedProcess::spawn_with_launch(
            &config.executable,
            &args,
            &secret,
            resolved.report(),
        )?;
        process.set_hardware_context(host_has_cuda, request.device);
        let client = backend_client(config.request_budget)?;
        let mut backend = Self {
            requests: Arc::new(Mutex::new(Vec::new())),
            backend_help,
            arguments: args,
            startup_requests: Vec::new(),
            process: Some(process),
            state: BackendState::Loading,
            _model_file: Some(offline.file),
            template_sha256: offline.sha256,
            client,
            url: format!("http://127.0.0.1:{port}"),
            secret,
            config,
            hardware: request.hardware,
            properties: Value::Null,
            last_run: None,
            retries: 0,
            fell_back_to_cpu: false,
        };
        loop {
            if let Some(code) = backend
                .process
                .as_ref()
                .ok_or(EngineError::Configuration)?
                .exit_code()?
            {
                return Err(backend
                    .process
                    .as_mut()
                    .ok_or(EngineError::Configuration)?
                    .startup_exit_error(code, deadline));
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
        if !props["chat_template"]
            .as_str()
            .is_some_and(|reported| metadata::server_template_matches(&offline.template, reported))
        {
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
        if let Some(process) = backend.process.as_mut() {
            // Startup hardware evidence is retained only through readiness. The drain keeps
            // running for the child's lifetime but discards every later line.
            process.stop_retaining_hardware();
            let observation = process.hardware_observation();
            let observed_gpu = observation.gpu_model_bytes.is_some_and(|bytes| bytes > 0)
                || observation.layers_on_gpu.is_some_and(|layers| layers > 0)
                || observation
                    .devices
                    .iter()
                    .any(|device| device.starts_with("CUDA"));
            let device = process.device_request();
            if observed_gpu && device != BackendDevice::Cpu {
                // Auto launches skip `--list-devices`; the child's own GPU placement is
                // stronger evidence than a separate probe and keeps residency checks active.
                process.set_hardware_context(true, device);
            }
            if process.host_has_cuda()
                && device != BackendDevice::Cpu
                && (observed_gpu
                    || device == BackendDevice::Cuda
                    || process.probe_gpu_compute() == Some(true))
            {
                process.mark_gpu_compute();
            }
        }
        backend.state = BackendState::Ready;
        backend.startup_requests = backend
            .requests
            .lock()
            .map(|requests| requests.clone())
            .unwrap_or_default();
        Ok(backend)
    }

    async fn get(&self, endpoint: &'static str) -> Result<Value, EngineError> {
        self.trace_request(endpoint, &Value::Null);
        let response = bounded_json(
            self.client
                .get(format!("{}{endpoint}", self.url))
                .bearer_auth(&self.secret)
                .send()
                .await
                .map_err(|_| EngineError::Http)?,
            endpoint,
        )
        .await?;
        if let Ok(mut requests) = self.requests.lock()
            && let Some(last) = requests.last_mut()
        {
            last["response"] = response.clone();
        }
        Ok(response)
    }

    async fn post(&self, endpoint: &'static str, body: &Value) -> Result<Value, EngineError> {
        self.trace_request(endpoint, body);
        let response = bounded_json(
            self.client
                .post(format!("{}{endpoint}", self.url))
                .bearer_auth(&self.secret)
                .json(body)
                .send()
                .await
                .map_err(|_| EngineError::Http)?,
            endpoint,
        )
        .await?;
        if endpoint == "/apply-template"
            && let Some(prompt) = response["prompt"].as_str()
            && let Ok(mut requests) = self.requests.lock()
            && let Some(last) = requests.last_mut()
        {
            last["rendered_prompt"] = json!(prompt);
        }
        Ok(response)
    }

    fn trace_request(&self, endpoint: &str, body: &Value) {
        if let Ok(mut requests) = self.requests.lock() {
            requests.push(json!({"endpoint": endpoint, "body": body}));
        }
    }

    fn clear_requests(&self) {
        if let Ok(mut requests) = self.requests.lock() {
            requests.clear();
        }
    }

    /// Renders the user message through the owned server's own template and counts the
    /// actual templated tokens. The selected source text bounds the output reservation.
    /// A character, byte or UTF-16 heuristic is never substituted for this count.
    async fn measure(
        &self,
        system: &str,
        user: &str,
        selected: &str,
    ) -> Result<Measured, EngineError> {
        self.measure_format(system, user, selected, None).await
    }
    async fn measure_format(
        &self,
        system: &str,
        user: &str,
        selected: &str,
        format: Option<Value>,
    ) -> Result<Measured, EngineError> {
        let turns = json!([{"role":"system","content":system},{"role":"user","content":user}]);
        let mut request = json!({"messages":turns});
        if let Some(format) = &format {
            request["response_format"] = format.clone();
        }
        let template = self.post("/apply-template", &request).await?;
        let prompt = template["prompt"]
            .as_str()
            .ok_or(EngineError::UnsupportedTemplate)?;
        if !prompt.contains(system) || !prompt.contains(user) {
            return Err(EngineError::UnsupportedTemplate);
        }
        let input_tokens = self.token_count(prompt, true).await?;
        let selected_content_tokens = self.token_count(selected, false).await?;
        Ok(Measured {
            prompt: prompt.to_owned(),
            turns,
            input_tokens,
            selected_content_tokens,
            output_tokens: output_reservation(selected_content_tokens)?,
            response_format: format,
            repeat_penalty: None,
        })
    }
    async fn token_count(&self, content: &str, special: bool) -> Result<usize, EngineError> {
        let tokenized = self
            .post(
                "/tokenize",
                &json!({"content":content,"add_special":special,"parse_special":special}),
            )
            .await?;
        tokenized["tokens"]
            .as_array()
            .filter(|tokens| {
                !tokens.is_empty() && tokens.iter().all(|token| token.as_u64().is_some())
            })
            .map(Vec::len)
            .ok_or(EngineError::Protocol)
    }
    /// The pinned server's per-slot capacity. A multi-slot or capacity-free reply is
    /// refused: an already per-slot value is never divided, and none is guessed.
    async fn slot_capacity(&self) -> Result<usize, EngineError> {
        let slots = self.get("/slots").await?;
        slots
            .as_array()
            .filter(|slots| slots.len() == 1)
            .and_then(|slots| slots[0]["n_ctx"].as_u64())
            .map(|capacity| capacity as usize)
            .ok_or(EngineError::Protocol)
    }
    /// One streaming completion request under an already measured admission.
    async fn stream_completion(
        &self,
        measured: &Measured,
        output_tokens: usize,
        sampling: Sampling,
        display: &mut impl FnMut(&str) -> bool,
    ) -> Result<stream::Output, EngineError> {
        let body = with_sampling(
            json!({
                "messages": measured.turns,
                "stream": true,
                "cache_prompt": true,
                "max_tokens": output_tokens,
                "stream_options": {"include_usage": true}
            }),
            sampling,
        );
        let mut body = body;
        if let Some(format) = &measured.response_format {
            body["response_format"] = format.clone();
        }
        if let Some(repeat_penalty) = measured.repeat_penalty {
            body["repeat_penalty"] = json!(repeat_penalty);
        }
        self.trace_request("/v1/chat/completions", &body);
        let response = self
            .client
            .post(format!("{}/v1/chat/completions", self.url))
            .bearer_auth(&self.secret)
            .json(&body)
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
        self.decode_stream_with(
            response,
            display,
            stream::Decoder::for_correction(MAX_RESPONSE as usize),
        )
        .await
    }
    /// One SSE response through the shared decoder. Only a supported complete finish is
    /// returned; partial frames, unknown fields and dropped connections stay typed errors.
    async fn decode_stream(
        &self,
        response: Response,
        display: &mut impl FnMut(&str) -> bool,
    ) -> Result<stream::Output, EngineError> {
        self.decode_stream_with(
            response,
            display,
            stream::Decoder::new(MAX_RESPONSE as usize),
        )
        .await
    }
    async fn decode_stream_with(
        &self,
        mut response: Response,
        display: &mut impl FnMut(&str) -> bool,
        mut decoder: stream::Decoder,
    ) -> Result<stream::Output, EngineError> {
        loop {
            let chunk = response
                .chunk()
                .await
                .map_err(|_| EngineError::Http)?
                .ok_or(EngineError::Protocol)?;
            if let Some(output) = decoder.push(&chunk, |chunk| display(chunk))? {
                return Ok(output);
            }
        }
    }
    /// Additive chat route. Caller-supplied messages go through the same owned template,
    /// tokenizer and SSE decoder; there is no document protection, no marker admission and
    /// no reconstruction. The reply is text only: it never becomes a correction and never
    /// gains replacement eligibility. Cancelling keeps a healthy backend running; only
    /// transport/protocol failures move the state table to Error.
    pub fn converse(
        &mut self,
        messages: &Value,
        temperature: f64,
        top_k: u64,
        display: impl FnMut(&str) -> bool,
    ) -> Result<Value, EngineError> {
        tokio::runtime::Runtime::new()
            .map_err(|_| EngineError::Spawn)?
            .block_on(self.converse_cancelable_sampled(
                messages,
                Sampling {
                    temperature: Some(temperature),
                    top_k: Some(top_k),
                    ..Sampling::default()
                },
                CancellationToken::new(),
                display,
            ))
    }
    pub async fn converse_cancelable(
        &mut self,
        messages: &Value,
        temperature: f64,
        top_k: u64,
        cancel: CancellationToken,
        display: impl FnMut(&str) -> bool,
    ) -> Result<Value, EngineError> {
        self.converse_cancelable_sampled(
            messages,
            Sampling {
                temperature: Some(temperature),
                top_k: Some(top_k),
                ..Sampling::default()
            },
            cancel,
            display,
        )
        .await
    }
    /// The same chat route with caller-supplied sampling. `Sampling::default()` is the frozen
    /// greedy request, so the two compatibility entry points above are exactly this call.
    pub async fn converse_cancelable_sampled(
        &mut self,
        messages: &Value,
        sampling: Sampling,
        cancel: CancellationToken,
        display: impl FnMut(&str) -> bool,
    ) -> Result<Value, EngineError> {
        // Caller-supplied shapes are validated before any transport and never move the
        // backend state table. An invalid sampler value is reported, never clamped.
        sampling.validate().map_err(EngineError::Sampling)?;
        self.last_run = None;
        self.clear_requests();
        if !valid_conversation(messages) {
            return Err(EngineError::Protocol);
        }
        if self.state != BackendState::Ready {
            return Err(EngineError::Configuration);
        }
        let result = cancel_or(&cancel, self.converse_inner(messages, sampling, display)).await;
        if let Err(error) = &result
            && !matches!(
                error,
                EngineError::Cancelled | EngineError::ContextOverflow | EngineError::Admission(_)
            )
        {
            self.state = BackendState::Error(error.clone());
        }
        result
    }
    async fn converse_inner(
        &mut self,
        messages: &Value,
        sampling: Sampling,
        mut display: impl FnMut(&str) -> bool,
    ) -> Result<Value, EngineError> {
        let turns = messages.as_array().ok_or(EngineError::Protocol)?;
        if let Some(code) = self
            .process
            .as_ref()
            .ok_or(EngineError::Configuration)?
            .exit_code()?
        {
            return Err(EngineError::Exited(code));
        }
        let template = self
            .post("/apply-template", &json!({"messages": messages}))
            .await?;
        let prompt = template["prompt"]
            .as_str()
            .ok_or(EngineError::UnsupportedTemplate)?;
        // Every caller-supplied turn must survive the server's own rendering. A template
        // that drops or folds a message is unsupported rather than silently answered.
        for turn in turns {
            let content = turn["content"].as_str().expect("validated role/content");
            if !prompt.contains(content) {
                return Err(EngineError::UnsupportedTemplate);
            }
        }
        let input_tokens = self.token_count(prompt, true).await?;
        let capacity = self.slot_capacity().await?;
        // A bounded share of the slot; the request is admitted only when it fits.
        let output_tokens = (capacity / 4).clamp(256, 2048);
        if input_tokens
            .checked_add(output_tokens)
            .and_then(|total| total.checked_add(SAFETY_TOKENS))
            .is_none_or(|required| required > capacity)
        {
            self.last_run = Some(json!({"chat":true, "messages":messages,
                "rendered_prompt":prompt, "input_tokens":input_tokens,
                "slot_capacity":capacity,
                "requested":{"output_tokens":output_tokens,"margin_tokens":SAFETY_TOKENS,
                    "launch_hardware":launch_hardware_report(self.hardware)},
                "admission":"context_overflow","raw_output":null,"finish_reason":null}));
            return Err(EngineError::ContextOverflow);
        }
        let body = with_sampling(
            json!({"messages":messages, "stream":true, "max_tokens":output_tokens}),
            sampling,
        );
        self.trace_request("/v1/chat/completions", &body);
        let response = self
            .client
            .post(format!("{}/v1/chat/completions", self.url))
            .bearer_auth(&self.secret)
            .json(&body)
            .send()
            .await
            .map_err(|_| EngineError::Http)?;
        if !response.status().is_success() {
            return Err(EngineError::Http);
        }
        let content_type = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("");
        if !content_type.starts_with("text/event-stream") {
            return Err(EngineError::Protocol);
        }
        let output = self.decode_stream(response, &mut display).await?;
        let mut requested = sampling_report(sampling);
        requested["output_tokens"] = json!(output_tokens);
        requested["margin_tokens"] = json!(SAFETY_TOKENS);
        requested["launch_hardware"] = launch_hardware_report(self.hardware);
        let report = json!({"chat":true, "messages":messages, "rendered_prompt":prompt,
            "raw_output":output.text, "finish_reason":output.finish,
            "input_tokens":input_tokens, "slot_capacity":capacity, "usage":output.usage,
            "template_sha256":self.template_sha256,
            "requested":requested,
            "effective":sampling_report(sampling)});
        self.last_run = Some(report.clone());
        if output.text.trim().is_empty() {
            return Err(EngineError::Admission(CorrectionError::Protection(
                stet_v2_core::protection::ProtectionError::EmptyOutput,
            )));
        }
        Ok(report)
    }
    /// Saves measured evidence and admits only a complete supported output. A rejected
    /// admission keeps the typed error; it never becomes a proof.
    fn admit(
        &mut self,
        job: &mut CorrectionJob,
        identity: Identity,
        report: &Value,
        text: &str,
        finish: &str,
    ) -> Result<(), EngineError> {
        self.last_run = Some(report.clone());
        job.complete(identity, text, finish, false)
            .map_err(|error| {
                // These error types contain enum codes only, never user content.
                self.last_run.as_mut().expect("saved report")["admission_error"] =
                    json!(format!("{error:?}"));
                EngineError::Admission(error)
            })
    }
    /// Measured refusal evidence; rejected text never becomes a corrected proof.
    fn overflow_report(&self, whole: &Measured, capacity: usize, chunking: &str) -> Value {
        json!({
            "messages": &whole.turns, "rendered_prompt": &whole.prompt,
            "input_tokens": whole.input_tokens,
            "selected_content_tokens": whole.selected_content_tokens,
            "slot_capacity": capacity, "template_sha256": self.template_sha256.clone(),
            "requested": {"output_tokens": whole.output_tokens, "margin_tokens": SAFETY_TOKENS,
                "launch_hardware": launch_hardware_report(self.hardware)},
            "admission": "context_overflow", "chunking": chunking,
            "raw_output": null, "finish_reason": null
        })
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
            .block_on(self.correct_cancelable_sampled(
                job,
                identity,
                Sampling::default(),
                CancellationToken::new(),
                display,
            ))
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
    fn verify_live_gpu_residency(&mut self) -> bool {
        let Some(process) = self.process.as_mut() else {
            return true;
        };
        if !process.host_has_cuda()
            || process.device_request() == BackendDevice::Cpu
            || (!process.had_gpu_compute() && process.device_request() != BackendDevice::Cuda)
        {
            return true;
        }
        match process.probe_gpu_compute() {
            Some(true) => {
                process.mark_gpu_compute();
                true
            }
            Some(false) => {
                self.stop();
                self.state = BackendState::Error(EngineError::DeviceUnavailable);
                false
            }
            None => true,
        }
    }

    /// Recheck devices used by a live launch after a desktop power or device notification.
    pub async fn recheck_cuda_device(&mut self) -> bool {
        if self.state() != BackendState::Ready {
            return false;
        }
        if !self.verify_live_gpu_residency() {
            return true;
        }
        let Some(process) = &self.process else {
            return false;
        };
        let mut devices = process.hardware_observation().devices;
        devices.retain(|device| device.starts_with("CUDA"));
        if devices.is_empty()
            && let Some(launch) = process.launch_report()
            && let Some(device) = launch["device"].as_str().filter(|d| d.starts_with("CUDA"))
        {
            devices.push(device.to_owned());
        }
        let missing = if !devices.is_empty() {
            let launcher = if self.arguments.first().is_some_and(|arg| arg == "serve") {
                BackendLauncher::UnifiedServe
            } else {
                BackendLauncher::Direct
            };
            hardware::cuda_devices_missing(&self.config.executable, launcher, &devices).await
        } else if process.host_has_cuda()
            && process.device_request() != BackendDevice::Cpu
            && (process.had_gpu_compute() || process.device_request() == BackendDevice::Cuda)
        {
            hardware::probe_backend_async(
                &self.config.executable,
                true,
                Instant::now() + Duration::from_secs(4),
            )
            .await
            .is_ok_and(|capability| capability.cuda_device.is_none())
        } else {
            false
        };
        if missing {
            self.stop();
            self.state = BackendState::Error(EngineError::DeviceUnavailable);
            true
        } else {
            false
        }
    }

    fn child_still_running(&mut self) -> bool {
        let Some(process) = self.process.as_ref() else {
            return false;
        };
        let error = match process.exit_code() {
            Ok(None) => return true,
            Ok(Some(code)) => EngineError::Exited(code),
            Err(error) => error,
        };
        self.state = BackendState::Error(error);
        false
    }

    /// Recover from a transient transport/protocol/status error back to `Ready` when the owned
    /// child is still alive and responds 2xx to an authenticated `/health` probe.
    pub async fn recover_if_healthy(&mut self) -> bool {
        if self.state == BackendState::Ready {
            if !self.child_still_running() {
                return false;
            }
            return self.verify_live_gpu_residency();
        }
        if !matches!(
            self.state,
            BackendState::Error(
                EngineError::Http | EngineError::Protocol | EngineError::BackendStatus { .. }
            )
        ) {
            return false;
        }
        if !self.child_still_running() {
            return false;
        }
        let Ok(client) = backend_client(self.config.request_budget) else {
            return false;
        };
        self.client = client;
        let health = tokio::time::timeout(
            Duration::from_secs(2),
            self.client
                .get(format!("{}/health", self.url))
                .bearer_auth(&self.secret)
                .timeout(Duration::from_secs(2))
                .send(),
        )
        .await;
        if let Ok(Ok(response)) = health
            && response.status().is_success()
            && self.child_still_running()
        {
            if !self.verify_live_gpu_residency() {
                return false;
            }
            self.state = BackendState::Ready;
            true
        } else {
            false
        }
    }
    pub fn config(&self) -> &BackendConfig {
        &self.config
    }
    /// The exact requested flags resolved for this owned launch. Still not an observation.
    pub fn launch_report(&self) -> Value {
        let mut report = self
            .process
            .as_ref()
            .and_then(process::OwnedProcess::launch_report)
            .unwrap_or_else(|| {
                json!({
                    "status": "unknown",
                    "source": Value::Null,
                    "device": Value::Null,
                    "gpu_layers": Value::Null,
                    "flash_attention": Value::Null,
                })
            });
        report["context_size"] = json!(self.config.context);
        report["executable"] = json!(self.config.executable);
        report["backend_options"] = json!(self.backend_help);
        report["arguments"] = json!(self.arguments);
        report["backend_properties"] = self.properties.clone();
        report["startup_requests"] = json!(self.startup_requests);
        report
    }
    pub fn host_has_cuda(&self) -> bool {
        self.process
            .as_ref()
            .is_some_and(process::OwnedProcess::host_has_cuda)
    }

    fn live_gpu_active_for(
        process: &process::OwnedProcess,
        fell_back_to_cpu: bool,
    ) -> Option<bool> {
        if fell_back_to_cpu {
            return Some(false);
        }
        if !process.host_has_cuda() || process.device_request() == BackendDevice::Cpu {
            return None;
        }
        process.probe_gpu_compute()
    }

    /// True when the active launch is running on CPU despite a CUDA-capable host or explicit CUDA request.
    pub fn is_cpu_degraded(&self) -> bool {
        if self.fell_back_to_cpu {
            return true;
        }
        let Some(process) = &self.process else {
            return false;
        };
        if !process.host_has_cuda() || process.device_request() == BackendDevice::Cpu {
            return false;
        }
        let observation = process.hardware_observation();
        observation.placement(false) == "cpu" || process.probe_gpu_compute() == Some(false)
    }

    /// Only facts the backend itself reported at startup; unknown is preserved as null.
    pub fn hardware_observation(&self) -> Value {
        if let Some(process) = &self.process {
            let observation = process.hardware_observation();
            let mut report = observation.report();
            if let Some(object) = report.as_object_mut() {
                object.insert(
                    "placement".into(),
                    json!(observation.placement(self.fell_back_to_cpu)),
                );
                object.insert("fell_back_to_cpu".into(), json!(self.fell_back_to_cpu));
                object.insert(
                    "live_gpu_active".into(),
                    json!(Self::live_gpu_active_for(process, self.fell_back_to_cpu)),
                );
            }
            report
        } else {
            json!({
                "status": "unknown",
                "source": Value::Null,
                "layers_on_gpu": Value::Null,
                "total_layers": Value::Null,
                "device": Value::Null,
                "devices": [],
                "mixed": false,
                "placement": if self.fell_back_to_cpu { "cpu" } else { "unknown" },
                "fell_back_to_cpu": self.fell_back_to_cpu,
                "live_gpu_active": Value::Null,
                "flash_attention": Value::Null,
                "flash_note": Value::Null,
                "cpu_model_bytes": Value::Null,
                "gpu_model_bytes": Value::Null,
            })
        }
    }
    pub fn stop_retaining_hardware(&self) {
        if let Some(process) = self.process.as_ref() {
            process.stop_retaining_hardware();
        }
    }
    /// Begin shutdown. New work is refused while the owned child is reaped, and no
    /// previous run's diagnostic report survives the epoch.
    pub fn begin_stop(&mut self) {
        self.state = BackendState::Stopping;
        self.last_run = None;
        self.clear_requests();
    }
    /// Reap the owned child and the model handle; the backend is then Unloaded.
    pub fn finish_stop(&mut self) {
        drop(self.process.take());
        drop(self._model_file.take());
        self.state = BackendState::Unloaded;
    }
    pub fn stop(&mut self) {
        self.begin_stop();
        self.finish_stop();
    }
    /// Cancellation wins every transport wait, including stalled headers and bodies.
    /// A cancelled generation drops its transport request and keeps a healthy child ready.
    pub async fn correct_cancelable(
        &mut self,
        job: &mut CorrectionJob,
        identity: Identity,
        cancel: CancellationToken,
        display: impl FnMut(&str) -> bool,
    ) -> Result<Value, EngineError> {
        self.correct_cancelable_sampled(job, identity, Sampling::default(), cancel, display)
            .await
    }
    /// The same correction route with caller-supplied sampling. `Sampling::default()` is the
    /// frozen greedy request, so `correct_cancelable` above is exactly this call.
    pub async fn correct_cancelable_sampled(
        &mut self,
        job: &mut CorrectionJob,
        identity: Identity,
        sampling: Sampling,
        cancel: CancellationToken,
        display: impl FnMut(&str) -> bool,
    ) -> Result<Value, EngineError> {
        self.correct_cancelable_sampled_with_reset(job, identity, sampling, cancel, display, |_| {
            true
        })
        .await
    }
    /// Presentation callers reset their displayed text to the supplied completed-chunk
    /// prefix when a length-limited attempt is regenerated. Delta-only callers above
    /// receive diagnostic attempts; only the admitted result is a corrected document.
    pub async fn correct_cancelable_sampled_with_reset(
        &mut self,
        job: &mut CorrectionJob,
        identity: Identity,
        sampling: Sampling,
        cancel: CancellationToken,
        display: impl FnMut(&str) -> bool,
        mut reset: impl FnMut(&str) -> bool,
    ) -> Result<Value, EngineError> {
        self.correct_cancelable_sampled_with_reset_reason(
            job,
            identity,
            sampling,
            cancel,
            display,
            move |prefix, _reason| reset(prefix),
        )
        .await
    }

    /// Reason-aware presentation variant: the reset callback receives the actual cause so
    /// layout recoveries never borrow the output-limit status text.
    pub async fn correct_cancelable_sampled_with_reset_reason(
        &mut self,
        job: &mut CorrectionJob,
        identity: Identity,
        sampling: Sampling,
        cancel: CancellationToken,
        display: impl FnMut(&str) -> bool,
        reset: impl FnMut(&str, ResetReason) -> bool,
    ) -> Result<Value, EngineError> {
        self.correct_routed(job, identity, sampling, cancel, (display, reset), false)
            .await
    }

    /// Explicit line-layout recovery. This never runs automatically after a refusal.
    pub async fn correct_each_line_cancelable_sampled_with_reset(
        &mut self,
        job: &mut CorrectionJob,
        identity: Identity,
        sampling: Sampling,
        cancel: CancellationToken,
        display: impl FnMut(&str) -> bool,
        mut reset: impl FnMut(&str) -> bool,
    ) -> Result<Value, EngineError> {
        self.correct_each_line_cancelable_sampled_with_reset_reason(
            job,
            identity,
            sampling,
            cancel,
            display,
            move |prefix, _reason| reset(prefix),
        )
        .await
    }

    /// Reason-aware explicit line-layout recovery.
    #[allow(clippy::too_many_arguments)]
    pub async fn correct_each_line_cancelable_sampled_with_reset_reason(
        &mut self,
        job: &mut CorrectionJob,
        identity: Identity,
        sampling: Sampling,
        cancel: CancellationToken,
        display: impl FnMut(&str) -> bool,
        reset: impl FnMut(&str, ResetReason) -> bool,
    ) -> Result<Value, EngineError> {
        self.correct_routed(job, identity, sampling, cancel, (display, reset), true)
            .await
    }

    async fn correct_routed(
        &mut self,
        job: &mut CorrectionJob,
        identity: Identity,
        sampling: Sampling,
        cancel: CancellationToken,
        presentation: (
            impl FnMut(&str) -> bool,
            impl FnMut(&str, ResetReason) -> bool,
        ),
        each_line: bool,
    ) -> Result<Value, EngineError> {
        // A caller-supplied value is validated before any state change: an invalid sampler
        // cannot invalidate an existing proof, reach the wire or move the state table.
        sampling.validate().map_err(EngineError::Sampling)?;
        self.last_run = None;
        self.clear_requests();
        job.begin_generation(identity)
            .map_err(EngineError::Admission)?;
        self.retries = 0;
        if self.state != BackendState::Ready {
            return Err(EngineError::Configuration);
        }
        let (mut display, mut reset) = presentation;
        let result = cancel_or(
            &cancel,
            self.correct_attempt(job, identity, sampling, &mut display, &mut reset, each_line),
        )
        .await;
        if let Err(error) = &result {
            if *error == EngineError::Cancelled {
                job.cancel();
                if let Ok(client) = backend_client(self.config.request_budget) {
                    self.client = client;
                }
                let _ = self.child_still_running();
            } else if !matches!(
                error,
                EngineError::Admission(_) | EngineError::ContextOverflow
            ) {
                self.state = BackendState::Error(error.clone());
            }
        }
        result
    }
    /// At most one retry of a fresh transport attempt, and only while the owned child is
    /// still running and no output has been streamed. A retry never reuses a request whose
    /// body may have been half-read, never runs after a callback was made, and never
    /// follows an admission, capacity, cancellation, spawn, exit or deadline outcome.
    /// A request-budget timeout restarts only the transport: a child whose single request
    /// stalled is not terminated for it.
    async fn correct_attempt(
        &mut self,
        job: &mut CorrectionJob,
        identity: Identity,
        sampling: Sampling,
        display: &mut impl FnMut(&str) -> bool,
        reset: &mut impl FnMut(&str, ResetReason) -> bool,
        each_line: bool,
    ) -> Result<Value, EngineError> {
        let streamed = std::cell::Cell::new(false);
        let result = self
            .correct_inner(
                job,
                identity,
                sampling,
                |chunk| {
                    streamed.set(true);
                    display(chunk)
                },
                &mut |prefix, reason| {
                    streamed.set(true);
                    reset(prefix, reason)
                },
                each_line,
            )
            .await;
        if let Err(error) = &result
            && is_transient(error)
            && !streamed.get()
            && self.retries == 0
            && self.child_running()
        {
            self.retries = 1;
            self.last_run = None;
            // A fresh client drops any pooled connection from the failed attempt.
            self.client = backend_client(self.config.request_budget)?;
            return self
                .correct_inner(job, identity, sampling, display, reset, each_line)
                .await;
        }
        result
    }
    /// True only while the owned child exists and has not exited.
    fn child_running(&self) -> bool {
        match &self.process {
            Some(process) => matches!(process.exit_code(), Ok(None)),
            None => false,
        }
    }
    /// A length finish may regenerate one unit once per job. Re-query capacity,
    /// preserve the rejected attempt in RAM, and never splice it into the proof.
    async fn complete_measured(
        &mut self,
        admission: (&Measured, usize),
        sampling: Sampling,
        retried: &mut bool,
        prefix: &str,
        display: &mut impl FnMut(&str) -> bool,
        reset: &mut impl FnMut(&str, ResetReason) -> bool,
    ) -> Result<(stream::Output, usize, Value), EngineError> {
        let (measured, mut capacity) = admission;
        let mut budget = measured.output_tokens;
        let mut attempts = Vec::new();
        loop {
            let output = self
                .stream_completion(measured, budget, sampling, display)
                .await?;
            attempts.push(json!({"output_tokens": budget, "slot_capacity": capacity, "raw_output": output.text,
                "finish_reason": output.finish, "usage": output.usage}));
            if output.finish == "stop" {
                return Ok((output, budget, json!(attempts)));
            }
            self.last_run = Some(json!({"messages": measured.turns,
                "rendered_prompt": measured.prompt, "completion_attempts": attempts,
                "raw_output": output.text, "finish_reason": output.finish,
                "admission_error": "IncompleteOutput", "requested": requested_report(sampling, budget, self.hardware)}));
            if *retried {
                return Err(EngineError::Admission(CorrectionError::IncompleteOutput));
            }
            capacity = self.slot_capacity().await?;
            let available = capacity
                .checked_sub(measured.input_tokens)
                .and_then(|n| n.checked_sub(SAFETY_TOKENS))
                .unwrap_or(0);
            let larger = budget.saturating_mul(2).min(available);
            if larger <= budget {
                return Err(EngineError::Admission(CorrectionError::IncompleteOutput));
            }
            *retried = true;
            if !reset(prefix, ResetReason::OutputBudget) {
                return Err(EngineError::Cancelled);
            }
            budget = larger;
        }
    }
    async fn correct_inner(
        &mut self,
        job: &mut CorrectionJob,
        identity: Identity,
        sampling: Sampling,
        mut display: impl FnMut(&str) -> bool,
        reset: &mut impl FnMut(&str, ResetReason) -> bool,
        each_line: bool,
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
        if lfm3::supports(&self.template_sha256) {
            return self
                .correct_lfm3(job, identity, sampling, each_line, &mut display, reset)
                .await;
        }
        let whole = self
            .measure(&messages.system, &messages.user, job.original())
            .await?;
        let capacity = self.slot_capacity().await?;
        if each_line || !whole.fits(capacity) {
            // Ordinary correction splits only on measured overflow. The separate,
            // explicit line-recovery action can request independent line units.
            return self
                .correct_chunked(
                    job,
                    sampling,
                    &messages,
                    (whole, capacity, each_line),
                    display,
                    reset,
                )
                .await;
        }
        let mut retried = false;
        let (output, output_tokens, attempts) = self
            .complete_measured(
                (&whole, capacity),
                sampling,
                &mut retried,
                "",
                &mut display,
                reset,
            )
            .await?;
        let report = json!({"messages": &whole.turns, "rendered_prompt": &whole.prompt, "raw_output": output.text, "finish_reason": output.finish,
            "input_tokens": whole.input_tokens, "selected_content_tokens": whole.selected_content_tokens,
            "slot_capacity": attempts.as_array().and_then(|entries| entries.last()).map(|last| &last["slot_capacity"]), "usage": output.usage,
            "template_sha256": self.template_sha256,
            "requested": requested_report(sampling, output_tokens, self.hardware), "completion_attempts": attempts});
        match self.admit(job, identity, &report, &output.text, &output.finish) {
            Ok(()) => Ok(report),
            Err(EngineError::Admission(CorrectionError::Protection(
                stet_v2_core::protection::ProtectionError::LayoutMismatch,
            ))) if !job.structured_notes() && job.original().contains(['\r', '\n']) => {
                if !reset("", ResetReason::WholeLayout) {
                    return Err(EngineError::Cancelled);
                }
                self.correct_chunked(
                    job,
                    sampling,
                    &messages,
                    (whole, capacity, true),
                    display,
                    reset,
                )
                .await
            }
            Err(error) => Err(error),
        }
    }
    /// Sequential correction for measured overflow or explicit line-layout recovery.
    /// The masked selection is split only on its own
    /// line breaks; every chunk is measured and admitted against the same per-slot
    /// capacity before it is sent, its exact source trailing whitespace is restored, and no
    /// proof exists unless every chunk finished and the reassembly is byte-exact.
    async fn correct_chunked(
        &mut self,
        job: &mut CorrectionJob,
        sampling: Sampling,
        messages: &Messages,
        admission: (Measured, usize, bool),
        mut display: impl FnMut(&str) -> bool,
        reset: &mut impl FnMut(&str, ResetReason) -> bool,
    ) -> Result<Value, EngineError> {
        let (whole, capacity, each_line) = admission;
        // The identity was checked by `job.begin_generation` in the calling path, so the job
        // itself carries it; re-reading it here avoids a redundant parameter.
        let identity = job.identity();
        let (begin, end, masked) = chunk::split_wrapped(&messages.user)?;
        let masked_source = if each_line {
            job.masked_original().to_owned()
        } else {
            masked.to_owned()
        };
        let masked = masked_source.as_str();
        let chunks = if each_line {
            chunk::each_line(masked)
        } else {
            match self
                .plan_chunks(&messages.system, begin, end, masked, capacity)
                .await
            {
                Ok(chunks) => chunks,
                // Only a measured capacity refusal is overflow evidence. A transport,
                // template or protocol failure while planning keeps its own verdict and
                // records no false context-overflow reason.
                Err(EngineError::ContextOverflow) => {
                    self.last_run =
                        Some(self.overflow_report(&whole, capacity, "no_admissible_split"));
                    return Err(EngineError::ContextOverflow);
                }
                Err(error) => return Err(error),
            }
        };
        let mut assembled = String::new();
        let mut input_tokens = 0_usize;
        let mut chunk_reports = Vec::new();
        let mut retried = false;
        for (chunk_index, planned) in chunks.iter().enumerate() {
            let content = &masked[planned.content.clone()];
            if each_line && content.is_empty() {
                assembled.push_str(&planned.trailing);
                if !display(&planned.trailing) {
                    return Err(EngineError::Cancelled);
                }
                continue;
            }
            let user = chunk::wrap(begin, end, content);
            let mut chunk_transient_retried = false;
            let (measured, output, output_tokens, attempts) = loop {
                let chunk_streamed = std::cell::Cell::new(false);
                let mut chunk_display = |text: &str| {
                    chunk_streamed.set(true);
                    display(text)
                };
                let attempt: Result<(Measured, stream::Output, usize, Value), EngineError> =
                    async {
                        let measured = self.measure(&messages.system, &user, content).await?;
                        if !measured.fits(capacity) {
                            // One chunk that cannot fit alone makes the selection indivisible at this
                            // capacity: a typed too-large refusal, never a partial document.
                            self.last_run =
                                Some(self.overflow_report(&whole, capacity, "chunk_too_large"));
                            return Err(EngineError::ContextOverflow);
                        }
                        let (output, output_tokens, attempts) = self
                            .complete_measured(
                                (&measured, capacity),
                                sampling,
                                &mut retried,
                                &assembled,
                                &mut chunk_display,
                                &mut *reset,
                            )
                            .await?;
                        Ok((measured, output, output_tokens, attempts))
                    }
                    .await;
                match attempt {
                    Ok(done) => break done,
                    Err(error)
                        if chunk_index > 0
                            && !chunk_transient_retried
                            && is_transient(&error)
                            && !chunk_streamed.get()
                            && self.child_running() =>
                    {
                        chunk_transient_retried = true;
                        self.client = backend_client(self.config.request_budget)?;
                        tokio::time::sleep(Duration::from_millis(50)).await;
                    }
                    Err(error) => return Err(error),
                }
            };
            input_tokens = input_tokens.saturating_add(measured.input_tokens);
            let chunk_report = json!({
                "rendered_prompt": &measured.prompt,
                "input_tokens": measured.input_tokens,
                "selected_content_tokens": measured.selected_content_tokens,
                "requested_output_tokens": output_tokens,
                "completion_attempts": attempts,
                "raw_output": output.text,
                "finish_reason": output.finish,
                "usage": output.usage.clone()
            });
            // Preserve the attempted model response before any structural check can
            // refuse it. This remains RAM evidence unless content logging is enabled.
            self.last_run = Some(json!({"messages": &whole.turns,
                "rendered_prompt": &whole.prompt, "chunk_reports": chunk_reports,
                "current_chunk": chunk_report,
                "correction_route": if each_line { "each_line" } else { "context_overflow" }}));
            if each_line && !chunk::same_markers(content, &output.text) {
                return Err(EngineError::Admission(CorrectionError::Protection(
                    stet_v2_core::protection::ProtectionError::MarkerMismatch,
                )));
            }
            // Normalize trailing whitespace/newline drift and reconcile interior chunk
            // breaks so dropped lines fail immediately instead of wasting later chunks.
            let edited = if job.structured_notes() {
                output.text.trim_end().to_owned()
            } else {
                let trimmed = chunk::restore_trailing(&output.text, &planned.trailing)?;
                stet_v2_core::protection::reconcile_chunk_breaks(content, trimmed).ok_or(
                    EngineError::Admission(CorrectionError::Protection(
                        stet_v2_core::protection::ProtectionError::LayoutMismatch,
                    )),
                )?
            };
            if !planned.trailing.is_empty() && !display(&planned.trailing) {
                return Err(EngineError::Cancelled);
            }
            assembled.push_str(&edited);
            assembled.push_str(&planned.trailing);
            chunk_reports.push(chunk_report);
        }
        let report = json!({"messages": &whole.turns, "rendered_prompt": &whole.prompt,
            "raw_output": assembled, "finish_reason": "stop", "input_tokens": input_tokens,
            "selected_content_tokens": whole.selected_content_tokens, "slot_capacity": capacity,
            "usage": Value::Null,
            "template_sha256": self.template_sha256.clone(),
            "requested": requested_report(sampling, whole.output_tokens, self.hardware),
            "chunks": chunks.len(), "chunk_reports": chunk_reports,
            "correction_route": if each_line { "each_line" } else { "context_overflow" }});
        self.admit(job, identity, &report, &assembled, "stop")?;
        Ok(report)
    }
    /// True when one candidate chunk, measured as it would be sent, fits the capacity.
    async fn chunk_fits(
        &self,
        system: &str,
        begin: &str,
        end: &str,
        text: &str,
        capacity: usize,
    ) -> Result<bool, EngineError> {
        let (content, _) = chunk::split_trailing(text);
        let measured = self
            .measure(system, &chunk::wrap(begin, end, content), content)
            .await?;
        Ok(measured.fits(capacity))
    }
    /// Greedy plan: the largest line-break prefix that admits, repeated. Splits only on
    /// measured overflow; a selection with no admissible boundary is refused whole.
    async fn plan_chunks(
        &self,
        system: &str,
        begin: &str,
        end: &str,
        masked: &str,
        capacity: usize,
    ) -> Result<Vec<chunk::Chunk>, EngineError> {
        let boundaries = chunk::boundaries(masked);
        let last = masked.len();
        let mut chunks = Vec::new();
        let mut start = 0_usize;
        while start < last {
            if masked[start..].trim().is_empty() {
                return Err(EngineError::ContextOverflow);
            }
            if self
                .chunk_fits(system, begin, end, &masked[start..], capacity)
                .await?
            {
                let (content, trailing) = chunk::split_trailing(&masked[start..]);
                chunks.push(chunk::Chunk {
                    content: start..start + content.len(),
                    trailing: trailing.to_owned(),
                });
                break;
            }
            let candidates: Vec<usize> = boundaries
                .iter()
                .copied()
                .filter(|offset| {
                    *offset > start
                        && *offset < last
                        && !masked[start..*offset].trim().is_empty()
                        && !masked[*offset..].trim().is_empty()
                })
                .collect();
            let mut low = 0_usize;
            let mut high = candidates.len();
            while low < high {
                let middle = (low + high) / 2;
                let offset = candidates[middle];
                if self
                    .chunk_fits(system, begin, end, &masked[start..offset], capacity)
                    .await?
                {
                    low = middle + 1;
                } else {
                    high = middle;
                }
            }
            let Some(offset) = low.checked_sub(1).map(|index| candidates[index]) else {
                return Err(EngineError::ContextOverflow);
            };
            let (content, trailing) = chunk::split_trailing(&masked[start..offset]);
            chunks.push(chunk::Chunk {
                content: start..start + content.len(),
                trailing: trailing.to_owned(),
            });
            start = offset;
        }
        Ok(chunks)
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
            bounded_json(response, "/fixture").await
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

#[cfg(test)]
mod sampling_tests {
    use super::*;
    #[test]
    fn sampling_ranges_are_validated_and_never_clamped() {
        assert_eq!(Sampling::default().validate(), Ok(()));
        // Accepted boundary values stay exactly as supplied.
        for sampling in [
            Sampling {
                temperature: Some(0.0),
                top_k: Some(1),
                top_p: Some(0.0),
                min_p: Some(0.0),
            },
            Sampling {
                temperature: Some(2.0),
                top_k: Some(65_536),
                top_p: Some(1.0),
                min_p: Some(1.0),
            },
        ] {
            assert_eq!(sampling.validate(), Ok(()));
            assert!(sampling.min_p.is_some() || sampling.top_p.is_some());
        }
        for (sampling, expected) in [
            (
                Sampling {
                    temperature: Some(-0.5),
                    ..Sampling::default()
                },
                SamplingError::Temperature,
            ),
            (
                Sampling {
                    temperature: Some(f64::NAN),
                    ..Sampling::default()
                },
                SamplingError::Temperature,
            ),
            (
                Sampling {
                    top_k: Some(0),
                    ..Sampling::default()
                },
                SamplingError::TopK,
            ),
            (
                Sampling {
                    top_k: Some(65_537),
                    ..Sampling::default()
                },
                SamplingError::TopK,
            ),
            (
                Sampling {
                    top_p: Some(-0.1),
                    ..Sampling::default()
                },
                SamplingError::TopP,
            ),
            (
                Sampling {
                    min_p: Some(1.1),
                    ..Sampling::default()
                },
                SamplingError::MinP,
            ),
        ] {
            assert_eq!(sampling.validate(), Err(expected));
        }
        // An unset run keeps the frozen greedy values: the previous request body.
        assert_eq!(Sampling::default().applied(), (0.0, 1));
        assert_eq!(
            with_sampling(json!({"stream": true}), Sampling::default()),
            json!({"stream": true, "temperature": 0.0, "top_k": 1})
        );
        // Only a caller-supplied key is added, and the report names the applied values.
        assert_eq!(
            with_sampling(
                json!({}),
                Sampling {
                    top_p: Some(0.9),
                    ..Sampling::default()
                }
            ),
            json!({"temperature": 0.0, "top_k": 1, "top_p": 0.9})
        );
        assert_eq!(
            sampling_report(Sampling {
                temperature: Some(0.7),
                ..Sampling::default()
            }),
            json!({"temperature": 0.7, "top_k": 1})
        );
    }
}

#[cfg(all(test, windows))]
mod backend_tests;
#[cfg(all(test, windows))]
mod context_tests;
#[cfg(all(test, windows))]
mod hardware_tests;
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
                fell_back_to_cpu: false,
                requests: Arc::new(Mutex::new(Vec::new())),
                backend_help: String::new(),
                arguments: Vec::new(),
                startup_requests: Vec::new(),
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
                hardware: LaunchHardware::default(),
                properties: Value::Null,
                last_run: None,
                retries: 0,
            },
            server,
        )
    }

    #[tokio::test]
    async fn empty_completion_refuses_replacement_without_poisoning_the_next_job() {
        let mut rejected = job(1, "teh package");
        let mut next = job(2, "teh package");
        let responses = [
            replies(&rejected, 8192, 200, ""),
            replies(&next, 8192, 200, "the package"),
        ]
        .concat();
        let (mut backend, server) = backend(responses);
        let identity = rejected.identity();
        assert_eq!(
            backend
                .correct_cancelable(&mut rejected, identity, CancellationToken::new(), |_| true)
                .await,
            Err(EngineError::Admission(CorrectionError::Protection(
                ProtectionError::EmptyOutput
            )))
        );
        assert_eq!(backend.state(), BackendState::Ready);
        assert_eq!(rejected.corrected(), None);
        assert_eq!(
            rejected.take_replacement(identity),
            Err(CorrectionError::NotComplete)
        );
        let identity = next.identity();
        backend
            .correct_cancelable(&mut next, identity, CancellationToken::new(), |_| true)
            .await
            .unwrap();
        assert_eq!(next.corrected(), Some("the package"));
        assert_eq!(backend.state(), BackendState::Ready);
        backend.stop();
        server.join().unwrap();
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
        // Capacity shrank to exactly the existing reservation: no larger retry fits.
        responses.push(response(
            200,
            "application/json",
            &json!([{"n_ctx":321}]).to_string(),
        ));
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
        // The selection has no line break, so measured overflow has no admissible split:
        // the planner measures the whole remainder once before refusing it.
        let messages = rejected.messages();
        let mut responses = replies(&rejected, 320, 200, "unused");
        responses.extend([
            response(
                200,
                "application/json",
                &json!({"prompt":format!("{}\n{}", messages.system, messages.user)}).to_string(),
            ),
            response(200, "application/json", &json!({"tokens":[1]}).to_string()),
            response(200, "application/json", &json!({"tokens":[1]}).to_string()),
        ]);
        let (mut backend, server) = backend(responses);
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
    async fn transport_protocol_failure_still_errors_and_callback_cancel_keeps_ready_backend() {
        for (status, output, cancel, expected) in [
            (500, "the package", false, EngineError::Http),
            (200, "", false, EngineError::Protocol),
            (200, "the package", true, EngineError::Cancelled),
        ] {
            let mut rejected = job(1, "teh package");
            let mut responses = replies(&rejected, 8192, status, output);
            if status == 200 && !cancel {
                *responses.last_mut().unwrap() =
                    response(200, "text/event-stream", "data: not-json\n\n");
            }
            if status == 500 {
                // The first fresh attempt fails; the single bounded retry is then the
                // verdict that reaches the caller, so exactly two completion requests occur.
                responses = replies(&rejected, 8192, 500, output);
                responses.extend(replies(&rejected, 8192, 500, output));
            }
            let (mut backend, server) = backend(responses);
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
                assert_eq!(backend.state(), BackendState::Ready);
                assert!(backend.process.is_some());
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
