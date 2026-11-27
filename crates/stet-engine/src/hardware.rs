//! Explicit backend-device selection and finite capability proof.
//!
//! The selected executable is probed only with `--help` and `--list-devices`: no model is
//! loaded, no network request is made, and no secret is passed to the probe. A missing,
//! malformed or timed-out device list never grants CUDA capability.

#[cfg(windows)]
use crate::process::OwnedProcess;
use crate::{EngineError, FlashAttention, LaunchHardware};
use serde_json::{Value, json};
#[cfg(windows)]
use std::path::Path;
#[cfg(windows)]
use std::time::{Duration, Instant};

#[cfg(windows)]
const PROBE_BUDGET: Duration = Duration::from_secs(4);

#[cfg(windows)]
const REQUIRED_FLAGS: [&str; 7] = [
    "--device",
    "--gpu-layers",
    "--flash-attn",
    "--log-verbosity",
    "--no-log-prefix",
    "--no-log-timestamps",
    "--log-colors",
];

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
#[cfg(windows)]
fn probe_help_once(executable: &Path, args: &[String]) -> Result<String, EngineError> {
    let help = OwnedProcess::spawn_probe(executable, args)?.run_probe(PROBE_BUDGET)?;
    if help.timed_out || help.truncated || help.exit_code != Some(0) {
        return Err(EngineError::UnsupportedHardware);
    }
    Ok(format!("{}\n{}", help.stdout_lossy(), help.stderr_lossy()))
}

/// Locate the server flag surface. `llama-server.exe` exposes it at `--help`; the unified
/// `llama.exe` exposes the same flags at `serve --help`. No executable name is trusted.
#[cfg(windows)]
fn probe_launch_surface(executable: &Path) -> Result<(String, BackendLauncher), EngineError> {
    let direct = probe_help_once(executable, &["--help".to_owned()])?;
    if REQUIRED_FLAGS.iter().all(|flag| direct.contains(flag)) {
        return Ok((direct, BackendLauncher::Direct));
    }
    if direct.contains("serve") {
        let served = probe_help_once(executable, &["serve".to_owned(), "--help".to_owned()])?;
        if REQUIRED_FLAGS.iter().all(|flag| served.contains(flag)) {
            return Ok((served, BackendLauncher::UnifiedServe));
        }
    }
    Err(EngineError::UnsupportedHardware)
}

/// Probe the selected executable for the controls this host emits and its actual device list.
/// The probe is finite and the child is owned by the same kill-on-close process boundary.
#[cfg(windows)]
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
#[cfg(windows)]
pub(crate) async fn run_probe_async(
    process: OwnedProcess,
    deadline: Instant,
) -> Result<crate::process::ProbeOutput, EngineError> {
    loop {
        if let Some(code) = process.exit_code()? {
            return process.finish_probe_success(code, deadline);
        }
        if Instant::now() >= deadline {
            return process.finish_probe_timeout();
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

#[cfg(windows)]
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

#[cfg(windows)]
async fn probe_launch_surface_async(
    executable: &Path,
    deadline: Instant,
) -> Result<(String, BackendLauncher), EngineError> {
    let direct = probe_help_async(executable, &["--help".to_owned()], deadline).await?;
    if REQUIRED_FLAGS.iter().all(|flag| direct.contains(flag)) {
        return Ok((direct, BackendLauncher::Direct));
    }
    if direct.contains("serve") {
        let served = probe_help_async(
            executable,
            &["serve".to_owned(), "--help".to_owned()],
            deadline,
        )
        .await?;
        if REQUIRED_FLAGS.iter().all(|flag| served.contains(flag)) {
            return Ok((served, BackendLauncher::UnifiedServe));
        }
    }
    Err(EngineError::UnsupportedHardware)
}

/// Async shipping probe. Both commands share one caller-supplied loading deadline; no
/// blocking sleep and no second timeout. Dropping this future drops the owned child/job and
/// joins the drains through `OwnedProcess::drop`.
#[cfg(windows)]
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
            REQUIRED_FLAGS
                .iter()
                .all(|flag| output.stdout_lossy().contains(flag))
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
}
