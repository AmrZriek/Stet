//! Explicit backend-device selection and finite capability proof.
//!
//! The selected executable is probed only with `--help` and, when an explicit CUDA device is
//! requested, `--list-devices`: no model is loaded, no network request is made, and no secret
//! is passed to the probe. A missing, malformed or timed-out device list never grants CUDA
//! capability; an Auto launch takes its GPU evidence from the owned child's own startup log.

use crate::process::OwnedProcess;
use crate::{EngineError, FlashAttention, LaunchHardware};
use serde_json::{Value, json};
use std::path::Path;
use std::time::{Duration, Instant};

const PROBE_BUDGET: Duration = Duration::from_secs(4);

const REQUIRED_FLAGS: [&str; 16] = [
    "--model",
    "--host",
    "--port",
    "--ctx-size",
    "--parallel",
    "--fit",
    "--device",
    "--gpu-layers",
    "--flash-attn",
    "--jinja",
    "--reasoning",
    "--no-webui",
    "--log-verbosity",
    "--no-log-prefix",
    "--no-log-timestamps",
    "--log-colors",
];

fn help_advertises_flag(help: &str, flag: &str) -> bool {
    help.match_indices(flag).any(|(start, _)| {
        let before_ok = help[..start]
            .chars()
            .next_back()
            .is_none_or(|ch| !ch.is_ascii_alphanumeric() && ch != '-');
        let after_ok = help[start + flag.len()..]
            .chars()
            .next()
            .is_none_or(|ch| !ch.is_ascii_alphanumeric() && ch != '-');
        before_ok && after_ok
    })
}

fn help_supports_flags(help: &str) -> bool {
    REQUIRED_FLAGS
        .iter()
        .all(|flag| help_advertises_flag(help, flag))
}

/// DFlash2 speculative decoding is enabled only when the selected server help advertises
/// every flag the host emits and names the exact `draft-dflash2` spec type. Older builds
/// simply launch without speculation instead of failing.
pub fn help_supports_dflash2(help: &str) -> bool {
    ["--spec-draft-model", "--spec-type", "--spec-draft-n-max"]
        .iter()
        .all(|flag| help_advertises_flag(help, flag))
        && help_advertises_flag(help, "draft-dflash2")
}

/// The V2 device choice. Auto leaves the argument absent and preserves the backend's own
/// defaults; Cpu and Cuda are explicit product requests.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BackendDevice {
    #[default]
    Auto,
    Cpu,
    Cuda,
}

impl BackendDevice {
    pub fn from_setting(value: &str) -> Option<Self> {
        match value {
            "auto" => Some(Self::Auto),
            "cpu" => Some(Self::Cpu),
            "cuda" => Some(Self::Cuda),
            _ => None,
        }
    }

    pub fn as_setting(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Cpu => "cpu",
            Self::Cuda => "cuda",
        }
    }
}

/// One launch request: retained GPU/flash preferences plus the shared device choice.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LaunchRequest {
    pub hardware: LaunchHardware,
    pub device: BackendDevice,
}

impl LaunchRequest {
    pub fn requested_report(self) -> Value {
        json!({
            "status": "requested",
            "device": self.device.as_setting(),
            "gpu_layers": self.hardware.gpu_layers.map_or_else(|| json!("auto"), |layers| json!(layers)),
            "flash_attention": self.hardware.flash_attention.as_flag(),
        })
    }
}

/// How this executable accepts server flags: directly (`llama-server.exe`) or through
/// the unified `llama.exe serve` command.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BackendLauncher {
    #[default]
    Direct,
    UnifiedServe,
}

/// Actual capability evidence from the selected executable.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Capability {
    pub help: String,
    /// First exact `CUDA<n>` entry returned by `--list-devices`, if any.
    pub cuda_device: Option<String>,
    /// The executable's help advertises every launch flag this host emits.
    pub supports_launch_flags: bool,
    /// Where those launch flags live; `serve` must be prefixed for the unified CLI.
    pub launcher: BackendLauncher,
}

/// The concrete flags selected after capability proof. This is still a launch request, not
/// an observation of what the backend later applied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedLaunch {
    pub request: LaunchRequest,
    pub device: Option<String>,
    pub gpu_layers: Option<u32>,
    pub flash_attention: FlashAttention,
    pub launcher: BackendLauncher,
}

impl ResolvedLaunch {
    pub fn report(&self) -> Value {
        json!({
            "status": "launched",
            "source": "launch-args",
            "device": self.device,
            "gpu_layers": self.gpu_layers.map_or_else(|| json!("auto"), |layers| json!(layers)),
            "flash_attention": self.flash_attention.as_flag(),
            "fit": "on",
        })
    }
}

/// Resolve retained preferences into launch flags. CUDA requires an exact device ID from the
/// probe; CPU applies its explicit no-offload policy without rewriting the saved request.
pub fn resolve(
    request: LaunchRequest,
    capability: Capability,
) -> Result<ResolvedLaunch, EngineError> {
    if request.device == BackendDevice::Cuda && request.hardware.gpu_layers == Some(0) {
        return Err(EngineError::HardwareConflict);
    }
    if request.device != BackendDevice::Auto && !capability.supports_launch_flags {
        return Err(EngineError::UnsupportedHardware);
    }
    let launcher = capability.launcher;
    match request.device {
        BackendDevice::Auto => Ok(ResolvedLaunch {
            request,
            device: None,
            gpu_layers: request.hardware.gpu_layers,
            flash_attention: request.hardware.flash_attention,
            launcher,
        }),
        BackendDevice::Cpu => Ok(ResolvedLaunch {
            request,
            device: Some("none".into()),
            gpu_layers: Some(0),
            flash_attention: FlashAttention::Off,
            launcher,
        }),
        BackendDevice::Cuda => {
            let device = capability
                .cuda_device
                .ok_or(EngineError::DeviceUnavailable)?;
            Ok(ResolvedLaunch {
                request,
                device: Some(device),
                gpu_layers: request.hardware.gpu_layers,
                flash_attention: request.hardware.flash_attention,
                launcher,
            })
        }
    }
}

/// Probe one finite help command and return its combined output.
fn probe_help_once(executable: &Path, args: &[String]) -> Result<String, EngineError> {
    let help = OwnedProcess::spawn_probe(executable, args)?.run_probe(PROBE_BUDGET)?;
    if help.timed_out || help.truncated || help.exit_code != Some(0) {
        return Err(EngineError::UnsupportedHardware);
    }
    Ok(format!("{}\n{}", help.stdout_lossy(), help.stderr_lossy()))
}

/// Locate the server flag surface. `llama-server.exe` exposes it at `--help`; the unified
/// `llama.exe` exposes the same flags at `serve --help`. No executable name is trusted.
fn has_serve_subcommand(help: &str) -> bool {
    help.split(|ch: char| !ch.is_ascii_alphanumeric() && ch != '-' && ch != '_')
        .any(|token| token == "serve")
}

fn probe_launch_surface(executable: &Path) -> Result<(String, BackendLauncher), EngineError> {
    let direct = probe_help_once(executable, &["--help".to_owned()])?;
    if help_supports_flags(&direct) {
        return Ok((direct, BackendLauncher::Direct));
    }
    if has_serve_subcommand(&direct) {
        let served = probe_help_once(executable, &["serve".to_owned(), "--help".to_owned()])?;
        if help_supports_flags(&served) {
            return Ok((served, BackendLauncher::UnifiedServe));
        }
    }
    Err(EngineError::UnsupportedHardware)
}

/// Probe the selected executable for the controls this host emits and its actual device list.
/// The probe is finite and the child is owned by the same kill-on-close process boundary.
pub fn probe_backend(executable: &Path, probe_devices: bool) -> Result<Capability, EngineError> {
    let (help, launcher) = probe_launch_surface(executable)?;
    let cuda_device = if probe_devices {
        let mut args = vec!["--list-devices".to_owned()];
        if launcher == BackendLauncher::UnifiedServe {
            args.insert(0, "serve".to_owned());
        }
        let list = OwnedProcess::spawn_probe(executable, &args)?.run_probe(PROBE_BUDGET)?;
        // A failed device list is a CPU-only capability, not a CPU launch failure. CUDA
        // resolution still refuses it because no exact device ID is available.
        if list.timed_out || list.truncated || list.exit_code != Some(0) {
            None
        } else {
            parse_cuda_device(&list.stdout_lossy())
        }
    } else {
        None
    };
    Ok(Capability {
        help,
        cuda_device,
        supports_launch_flags: true,
        launcher,
    })
}

/// Async owned-probe wait. Kept outside `process.rs` so the standalone process/telemetry
/// module has no async-runtime dependency.
pub(crate) async fn run_probe_async(
    process: OwnedProcess,
    deadline: Instant,
) -> Result<crate::process::ProbeOutput, EngineError> {
    loop {
        if let Some(code) = process.exit_code()? {
            return tokio::task::spawn_blocking(move || {
                process.finish_probe_success(code, deadline)
            })
            .await
            .map_err(|_| EngineError::Spawn)?;
        }
        if Instant::now() >= deadline {
            return tokio::task::spawn_blocking(move || process.finish_probe_timeout())
                .await
                .map_err(|_| EngineError::Spawn)?;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

async fn probe_help_async(
    executable: &Path,
    args: &[String],
    deadline: Instant,
) -> Result<String, EngineError> {
    let help = run_probe_async(OwnedProcess::spawn_probe(executable, args)?, deadline).await?;
    if Instant::now() >= deadline || help.timed_out {
        return Err(EngineError::LoadingDeadline);
    }
    if help.truncated || help.exit_code != Some(0) {
        return Err(EngineError::UnsupportedHardware);
    }
    Ok(format!("{}\n{}", help.stdout_lossy(), help.stderr_lossy()))
}

async fn probe_launch_surface_async(
    executable: &Path,
    deadline: Instant,
) -> Result<(String, BackendLauncher), EngineError> {
    let direct = probe_help_async(executable, &["--help".to_owned()], deadline).await?;
    if help_supports_flags(&direct) {
        return Ok((direct, BackendLauncher::Direct));
    }
    if has_serve_subcommand(&direct) {
        let served = probe_help_async(
            executable,
            &["serve".to_owned(), "--help".to_owned()],
            deadline,
        )
        .await?;
        if help_supports_flags(&served) {
            return Ok((served, BackendLauncher::UnifiedServe));
        }
    }
    Err(EngineError::UnsupportedHardware)
}

/// Async shipping probe. Both commands share one caller-supplied loading deadline; no
/// blocking sleep and no second timeout. Dropping this future drops the owned child/job and
/// joins the drains through `OwnedProcess::drop`.
pub(crate) async fn probe_backend_async(
    executable: &Path,
    probe_devices: bool,
    deadline: Instant,
) -> Result<Capability, EngineError> {
    let (help, launcher) = probe_launch_surface_async(executable, deadline).await?;
    let cuda_device = if probe_devices {
        if Instant::now() >= deadline {
            return Err(EngineError::LoadingDeadline);
        }
        let mut args = vec!["--list-devices".to_owned()];
        if launcher == BackendLauncher::UnifiedServe {
            args.insert(0, "serve".to_owned());
        }
        let list = run_probe_async(OwnedProcess::spawn_probe(executable, &args)?, deadline).await?;
        if Instant::now() >= deadline || list.timed_out {
            return Err(EngineError::LoadingDeadline);
        }
        if list.truncated || list.exit_code != Some(0) {
            None
        } else {
            parse_cuda_device(&list.stdout_lossy())
        }
    } else {
        None
    };
    Ok(Capability {
        help,
        cuda_device,
        supports_launch_flags: true,
        launcher,
    })
}

/// Strict parser for `--list-devices`. Only exact `CUDA<digits>` entries in the advertised
/// list count. `(none)` is the valid CPU state; unknown, malformed or control-bearing output
/// never grants CUDA capability.
pub fn parse_cuda_device(text: &str) -> Option<String> {
    parse_cuda_devices(text)?.into_iter().next()
}

fn parse_cuda_devices(text: &str) -> Option<Vec<String>> {
    let mut in_list = false;
    let mut found = Vec::new();
    let mut none = false;
    let mut malformed = false;
    for line in text.lines() {
        let line = line.trim();
        if line == "Available devices:" {
            in_list = true;
            continue;
        }
        if !in_list || line.is_empty() {
            continue;
        }
        if line == "(none)" {
            none = true;
            continue;
        }
        if line.chars().any(char::is_control) {
            malformed = true;
            continue;
        }
        let id = line.split_once(':').map_or(line, |(id, _)| id).trim();
        if valid_cuda_id(id) {
            found.push(id.to_owned());
        } else if id.starts_with("CUDA") || line.contains("CUDA") {
            malformed = true;
        }
    }
    if in_list && !malformed && none == found.is_empty() {
        Some(found)
    } else {
        None
    }
}

#[cfg(test)]
#[test]
fn live_recheck_distinguishes_a_missing_device_from_an_inconclusive_probe() {
    assert_eq!(
        parse_cuda_devices("Available devices:\n  (none)\n"),
        Some(vec![])
    );
    assert_eq!(
        parse_cuda_devices("Available devices:\n  CUDA0: Card A\n  CUDA2: Card B\n"),
        Some(vec!["CUDA0".into(), "CUDA2".into()]),
    );
    for output in [
        "probe hung",
        "Available devices:\n",
        "Available devices:\n  CUDA?: Card",
    ] {
        assert_eq!(parse_cuda_devices(output), None);
    }
}

#[cfg(windows)]
pub(crate) async fn cuda_devices_missing(
    executable: &Path,
    launcher: BackendLauncher,
    expected: &[String],
) -> bool {
    let mut args = vec!["--list-devices".to_owned()];
    if launcher == BackendLauncher::UnifiedServe {
        args.insert(0, "serve".to_owned());
    }
    let Ok(child) = OwnedProcess::spawn_probe(executable, &args) else {
        return false;
    };
    let Ok(list) = run_probe_async(child, Instant::now() + PROBE_BUDGET).await else {
        return false;
    };
    list.exit_code == Some(0)
        && !list.timed_out
        && !list.truncated
        && parse_cuda_devices(&list.stdout_lossy())
            .is_some_and(|present| expected.iter().any(|device| !present.contains(device)))
}

#[cfg(not(windows))]
pub(crate) async fn cuda_devices_missing(
    _executable: &Path,
    _launcher: BackendLauncher,
    _expected: &[String],
) -> bool {
    false
}

#[cfg(windows)]
const LOAD_LIBRARY_SEARCH_SYSTEM32: u32 = 0x0000_0800;

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryExW(
        lpLibFileName: *const u16,
        hFile: *mut core::ffi::c_void,
        dwFlags: u32,
    ) -> *mut core::ffi::c_void;
    fn GetProcAddress(
        hModule: *mut core::ffi::c_void,
        lpProcName: *const u8,
    ) -> *const core::ffi::c_void;
    fn FreeLibrary(hLibModule: *mut core::ffi::c_void) -> i32;
}

#[cfg(windows)]
const NVML_SUCCESS: i32 = 0;
#[cfg(windows)]
const NVML_ERROR_INSUFFICIENT_SIZE: i32 = 7;

#[cfg(windows)]
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct NvmlProcessInfoV2 {
    pid: u32,
    used_gpu_memory: u64,
    gpu_instance_id: u32,
    compute_instance_id: u32,
}

#[cfg(windows)]
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct NvmlProcessInfoV1 {
    pid: u32,
    used_gpu_memory: u64,
}

#[cfg(windows)]
trait NvmlProcessEntry: Copy + Default {
    fn pid(&self) -> u32;
}

#[cfg(windows)]
impl NvmlProcessEntry for NvmlProcessInfoV2 {
    fn pid(&self) -> u32 {
        self.pid
    }
}

#[cfg(windows)]
impl NvmlProcessEntry for NvmlProcessInfoV1 {
    fn pid(&self) -> u32 {
        self.pid
    }
}

#[cfg(windows)]
struct NvmlSession {
    module: *mut core::ffi::c_void,
    shutdown: Option<unsafe extern "C" fn() -> i32>,
}

#[cfg(windows)]
impl Drop for NvmlSession {
    fn drop(&mut self) {
        unsafe {
            if let Some(shutdown) = self.shutdown {
                let _ = shutdown();
            }
            if !self.module.is_null() {
                let _ = FreeLibrary(self.module);
            }
        }
    }
}

#[cfg(windows)]
unsafe fn nvml_symbol<T: Copy>(
    module: *mut core::ffi::c_void,
    name: &core::ffi::CStr,
) -> Option<T> {
    let proc = unsafe { GetProcAddress(module, name.as_ptr().cast()) };
    if proc.is_null() {
        return None;
    }
    Some(unsafe { core::mem::transmute_copy::<*const core::ffi::c_void, T>(&proc) })
}

#[cfg(windows)]
fn pid_in_nvml_records<T: NvmlProcessEntry>(records: &[T], pid: u32) -> bool {
    pid != 0 && records.iter().any(|record| record.pid() == pid)
}

#[cfg(windows)]
fn query_nvml_device_compute<T: NvmlProcessEntry>(
    device: *mut core::ffi::c_void,
    query: unsafe extern "C" fn(*mut core::ffi::c_void, *mut u32, *mut T) -> i32,
    pid: u32,
) -> Option<bool> {
    let mut count = 0_u32;
    let initial = unsafe { query(device, &mut count, core::ptr::null_mut()) };
    if initial == NVML_SUCCESS {
        return (count == 0).then_some(false);
    }
    if initial != NVML_ERROR_INSUFFICIENT_SIZE {
        return None;
    }
    for _ in 0..4 {
        if count > 4096 {
            return None;
        }
        let mut entries = vec![T::default(); count as usize + 8];
        let mut cap = u32::try_from(entries.len()).unwrap_or(u32::MAX);
        let status = unsafe { query(device, &mut cap, entries.as_mut_ptr()) };
        if status == NVML_SUCCESS {
            let used = (cap as usize).min(entries.len());
            return Some(pid_in_nvml_records(&entries[..used], pid));
        }
        if status != NVML_ERROR_INSUFFICIENT_SIZE {
            return None;
        }
        count = cap;
    }
    None
}

/// Checks via NVIDIA NVML (`nvml.dll`) whether `pid` currently owns a live GPU compute context.
/// Returns `None` when NVML or driver state cannot be queried conclusively.
#[cfg(windows)]
pub fn process_uses_gpu(pid: u32) -> Option<bool> {
    if pid == 0 {
        return None;
    }
    const NVML_DLL: [u16; 9] = [
        b'n' as u16,
        b'v' as u16,
        b'm' as u16,
        b'l' as u16,
        b'.' as u16,
        b'd' as u16,
        b'l' as u16,
        b'l' as u16,
        0,
    ];
    let module = unsafe {
        LoadLibraryExW(
            NVML_DLL.as_ptr(),
            core::ptr::null_mut(),
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        )
    };
    if module.is_null() {
        return None;
    }
    let mut session = NvmlSession {
        module,
        shutdown: None,
    };
    let init: unsafe extern "C" fn() -> i32 = unsafe { nvml_symbol(module, c"nvmlInit_v2") }?;
    let shutdown: unsafe extern "C" fn() -> i32 = unsafe { nvml_symbol(module, c"nvmlShutdown") }?;
    let device_count: unsafe extern "C" fn(*mut u32) -> i32 =
        unsafe { nvml_symbol(module, c"nvmlDeviceGetCount_v2") }?;
    let device_handle: unsafe extern "C" fn(u32, *mut *mut core::ffi::c_void) -> i32 =
        unsafe { nvml_symbol(module, c"nvmlDeviceGetHandleByIndex_v2") }?;
    let compute_v2: Option<
        unsafe extern "C" fn(*mut core::ffi::c_void, *mut u32, *mut NvmlProcessInfoV2) -> i32,
    > = unsafe { nvml_symbol(module, c"nvmlDeviceGetComputeRunningProcesses_v2") };
    let compute_v1: Option<
        unsafe extern "C" fn(*mut core::ffi::c_void, *mut u32, *mut NvmlProcessInfoV1) -> i32,
    > = unsafe { nvml_symbol(module, c"nvmlDeviceGetComputeRunningProcesses") };
    if compute_v2.is_none() && compute_v1.is_none() {
        return None;
    }
    if unsafe { init() } != NVML_SUCCESS {
        return None;
    }
    session.shutdown = Some(shutdown);
    let mut count = 0_u32;
    if unsafe { device_count(&mut count) } != NVML_SUCCESS {
        return None;
    }
    let mut all_queried = true;
    for index in 0..count {
        let mut handle = core::ptr::null_mut();
        if unsafe { device_handle(index, &mut handle) } != NVML_SUCCESS || handle.is_null() {
            all_queried = false;
            continue;
        }
        match compute_v2
            .and_then(|query| query_nvml_device_compute(handle, query, pid))
            .or_else(|| compute_v1.and_then(|query| query_nvml_device_compute(handle, query, pid)))
        {
            Some(true) => return Some(true),
            Some(false) => {}
            None => all_queried = false,
        }
    }
    if all_queried { Some(false) } else { None }
}

/// macOS has no NVML/CUDA residency query; CUDA-specific checks are inert there.
#[cfg(not(windows))]
#[allow(dead_code)]
pub fn process_uses_gpu(_pid: u32) -> Option<bool> {
    None
}

fn valid_cuda_id(id: &str) -> bool {
    let Some(suffix) = id.strip_prefix("CUDA") else {
        return false;
    };
    !suffix.is_empty() && suffix.bytes().all(|byte| byte.is_ascii_digit()) && id.len() <= 32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn capability(cuda: Option<&str>) -> Capability {
        Capability {
            help: String::new(),
            cuda_device: cuda.map(str::to_owned),
            supports_launch_flags: true,
            launcher: BackendLauncher::Direct,
        }
    }

    #[test]
    fn device_parser_requires_an_exact_returned_cuda_id() {
        assert_eq!(
            parse_cuda_device("Available devices:\n  CUDA0: NVIDIA GeForce RTX 3060\n"),
            Some("CUDA0".into())
        );
        assert_eq!(
            parse_cuda_device("Available devices:\n  CUDA1: second\n  CUDA0: first\n"),
            Some("CUDA1".into()),
            "the first exact returned device ID is used explicitly"
        );
        assert_eq!(parse_cuda_device("Available devices:\n  (none)\n"), None);
        assert_eq!(
            parse_cuda_device("Available devices:\n  CUDA: no id\n"),
            None
        );
        assert_eq!(
            parse_cuda_device("Available devices:\n  CUDA0\x1b: escaped\n"),
            None
        );
        assert_eq!(parse_cuda_device("no list marker CUDA0: nope\n"), None);
        assert_eq!(parse_cuda_device("Available devices:\n  CPU: host\n"), None);
    }

    #[test]
    fn cpu_preserves_saved_request_but_applies_explicit_no_offload() {
        let request = LaunchRequest {
            hardware: LaunchHardware {
                gpu_layers: Some(24),
                flash_attention: FlashAttention::On,
            },
            device: BackendDevice::Cpu,
        };
        let resolved = resolve(request, capability(None)).unwrap();
        assert_eq!(resolved.device.as_deref(), Some("none"));
        assert_eq!(resolved.gpu_layers, Some(0));
        assert_eq!(resolved.flash_attention, FlashAttention::Off);
        assert_eq!(resolved.request, request);
        assert_eq!(resolved.report()["status"], "launched");
    }

    #[test]
    fn auto_retains_arguments_and_cuda_requires_a_proven_device() {
        let request = LaunchRequest {
            hardware: LaunchHardware {
                gpu_layers: None,
                flash_attention: FlashAttention::Auto,
            },
            device: BackendDevice::Auto,
        };
        let resolved = resolve(request, Capability::default()).unwrap();
        assert_eq!(resolved.device, None);
        assert_eq!(resolved.gpu_layers, None);
        assert_eq!(resolved.flash_attention, FlashAttention::Auto);

        let cuda = LaunchRequest {
            device: BackendDevice::Cuda,
            ..request
        };
        assert_eq!(
            resolve(cuda, capability(None)).err(),
            Some(EngineError::DeviceUnavailable)
        );
        assert_eq!(
            resolve(cuda, Capability::default()).err(),
            Some(EngineError::UnsupportedHardware)
        );
        assert_eq!(
            resolve(cuda, capability(Some("CUDA0"))).unwrap().device,
            Some("CUDA0".into())
        );
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "manual raw probe against a real server; no model is loaded"]
    fn pinned_raw_help_probe() {
        let executable = std::env::var_os("STET_PINNED_SERVER")
            .expect("set STET_PINNED_SERVER to llama-server.exe");
        let output =
            OwnedProcess::spawn_probe(std::path::Path::new(&executable), &["--help".to_owned()])
                .unwrap()
                .run_probe(PROBE_BUDGET)
                .unwrap();
        eprintln!(
            "timed_out={} exit={:?} truncated={} stdout={} stderr={} supports={}",
            output.timed_out,
            output.exit_code,
            output.truncated,
            output.stdout.len(),
            output.stderr.len(),
            help_supports_flags(&output.stdout_lossy())
        );
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "manual probe against a real server; no model is loaded"]
    fn pinned_probe_is_finite_and_reports_exact_devices() {
        let executable = std::env::var_os("STET_PINNED_SERVER")
            .expect("set STET_PINNED_SERVER to llama-server.exe");
        let capability = probe_backend(std::path::Path::new(&executable), true).unwrap();
        assert!(capability.supports_launch_flags);
        println!("cuda_device={:?}", capability.cuda_device);
    }

    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "manual async probe against a real server; no model is loaded"]
    async fn pinned_async_probe_is_finite_and_reports_exact_devices() {
        let executable = std::env::var_os("STET_PINNED_SERVER")
            .expect("set STET_PINNED_SERVER to llama-server.exe");
        let capability = probe_backend_async(
            std::path::Path::new(&executable),
            true,
            Instant::now() + std::time::Duration::from_secs(20),
        )
        .await
        .unwrap();
        assert!(capability.supports_launch_flags);
        println!("async cuda_device={:?}", capability.cuda_device);
    }

    #[test]
    fn cuda_with_zero_layers_is_a_typed_conflict() {
        let request = LaunchRequest {
            hardware: LaunchHardware {
                gpu_layers: Some(0),
                flash_attention: FlashAttention::Auto,
            },
            device: BackendDevice::Cuda,
        };
        assert_eq!(
            resolve(request, capability(Some("CUDA0"))).err(),
            Some(EngineError::HardwareConflict)
        );
    }

    #[cfg(windows)]
    #[test]
    fn c11_help_probe_requires_all_emitted_launch_flags() {
        let full_help = REQUIRED_FLAGS.join(" ");
        assert!(help_supports_flags(&full_help));
        for missing in REQUIRED_FLAGS {
            let trimmed = REQUIRED_FLAGS
                .iter()
                .copied()
                .filter(|flag| *flag != missing)
                .collect::<Vec<_>>()
                .join(" ");
            assert!(
                !help_supports_flags(&trimmed),
                "missing {missing} must fail help capability probe"
            );
        }
    }

    #[test]
    fn host_help_probe_requires_all_emitted_launch_flags() {
        let full_help = REQUIRED_FLAGS.join(" ");
        assert!(help_supports_flags(&full_help));
        for missing in REQUIRED_FLAGS {
            let trimmed = REQUIRED_FLAGS
                .iter()
                .copied()
                .filter(|flag| *flag != missing)
                .collect::<Vec<_>>()
                .join(" ");
            assert!(
                !help_supports_flags(&trimmed),
                "missing {missing} must fail help capability probe"
            );
        }
    }

    #[test]
    fn dflash2_help_probe_requires_flags_and_exact_spec_type_token() {
        let full_help = "  --spec-draft-model, -md, --model-draft FNAME\n  --spec-type none,draft-dflash,draft-dspark,draft-dflash2,draft-lilicorr\n  --spec-draft-n-max N  number of tokens to draft";
        assert!(help_supports_dflash2(full_help));
        for missing in ["--spec-draft-model", "--spec-type", "--spec-draft-n-max"] {
            let trimmed = full_help.replace(missing, "--unrelated");
            assert!(
                !help_supports_dflash2(&trimmed),
                "missing {missing} must skip DFlash2"
            );
        }
        for old in [
            "  --spec-draft-model FNAME\n  --spec-type none,draft-dflash,draft-dspark\n  --spec-draft-n-max N\n",
            "  --spec-draft-model FNAME\n  --spec-type none,draft-dflash2x\n  --spec-draft-n-max N\n",
            "  --spec-draft-model FNAME\n  --spec-type none,draft-dflash20\n  --spec-draft-n-max N\n",
            "  --spec-draft-model FNAME\n  --spec-draft-n-max N\n",
        ] {
            assert!(!help_supports_dflash2(old), "must reject: {old}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn nvml_process_uses_gpu_checks_records_and_zero_pid() {
        assert_eq!(process_uses_gpu(0), None);
        let records = [
            NvmlProcessInfoV2 {
                pid: 4242,
                used_gpu_memory: 128,
                gpu_instance_id: u32::MAX,
                compute_instance_id: u32::MAX,
            },
            NvmlProcessInfoV2 {
                pid: 8616,
                used_gpu_memory: u64::MAX,
                gpu_instance_id: 0,
                compute_instance_id: 0,
            },
        ];
        assert!(pid_in_nvml_records(&records, 4242));
        assert!(pid_in_nvml_records(&records, 8616));
        assert!(!pid_in_nvml_records(&records, 17816));
        assert!(!pid_in_nvml_records(&records, 0));
    }
}
