//! Unix (macOS) owned-process lifecycle for the local llama.cpp backend.
//!
//! Mirrors the Windows `process.rs` interface: the child is placed in its own process
//! group (the Unix equivalent of the kill-on-close Job Object), stdout/stderr are drained
//! on dedicated threads for the child's entire lifetime, and the environment removes
//! ambient `LLAMA_*` configuration before the ephemeral API secret is added.

use crate::EngineError;
use crate::telemetry::{HardwareObservation, LineFilter};
use serde_json::Value;
use std::io::Read;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const PROBE_CAPTURE_LIMIT: usize = 128 * 1024;
const DRAIN_CHUNK: usize = 4096;

#[derive(Clone, Copy, PartialEq, Eq)]
enum CaptureMode {
    Service,
    Probe,
}

#[derive(Default)]
struct ProbeCapture {
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    truncated: bool,
}

struct CaptureShared {
    stop: AtomicBool,
    retain: AtomicBool,
    mode: CaptureMode,
    filters: [Mutex<LineFilter>; 2],
    probe: Mutex<ProbeCapture>,
}

impl CaptureShared {
    fn accept(&self, bytes: &[u8], stderr: bool) {
        match self.mode {
            CaptureMode::Service => {
                let filter = &self.filters[if stderr { 1 } else { 0 }];
                if let Ok(mut filter) = filter.lock()
                    && self.retain.load(Ordering::Relaxed)
                {
                    filter.push(bytes);
                }
            }
            CaptureMode::Probe => {
                let Ok(mut probe) = self.probe.lock() else {
                    return;
                };
                let target = if stderr {
                    &mut probe.stderr
                } else {
                    &mut probe.stdout
                };
                let remaining = PROBE_CAPTURE_LIMIT.saturating_sub(target.len());
                if bytes.len() > remaining {
                    target.extend_from_slice(&bytes[..remaining]);
                    probe.truncated = true;
                } else {
                    target.extend_from_slice(bytes);
                }
            }
        }
    }
}

struct Telemetry {
    shared: Arc<CaptureShared>,
    threads: Vec<JoinHandle<()>>,
}

impl Telemetry {
    fn start(
        stdout: impl Read + Send + 'static,
        stderr: impl Read + Send + 'static,
        mode: CaptureMode,
    ) -> Result<Self, EngineError> {
        let shared = Arc::new(CaptureShared {
            stop: AtomicBool::new(false),
            retain: AtomicBool::new(true),
            mode,
            filters: [
                Mutex::new(LineFilter::default()),
                Mutex::new(LineFilter::default()),
            ],
            probe: Mutex::new(ProbeCapture::default()),
        });
        let mut telemetry = Self {
            shared,
            threads: Vec::new(),
        };
        for (reader, stderr) in [
            (Box::new(stdout) as Box<dyn Read + Send>, false),
            (Box::new(stderr) as Box<dyn Read + Send>, true),
        ] {
            let shared = Arc::clone(&telemetry.shared);
            let thread = thread::Builder::new()
                .name(if stderr {
                    "stet-backend-stderr".into()
                } else {
                    "stet-backend-stdout".into()
                })
                .spawn(move || drain(reader, shared, stderr))
                .map_err(|_| EngineError::Spawn)?;
            telemetry.threads.push(thread);
        }
        Ok(telemetry)
    }

    fn stop_retaining(&self) {
        self.shared.retain.store(false, Ordering::Relaxed);
        for filter in &self.shared.filters {
            if let Ok(mut filter) = filter.lock() {
                filter.abandon();
            }
        }
    }

    fn finish_drained_until(&mut self, deadline: Instant) -> bool {
        while !self.threads.iter().all(JoinHandle::is_finished) {
            if Instant::now() >= deadline {
                self.finish();
                return false;
            }
            thread::sleep(Duration::from_millis(1));
        }
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
        if self.shared.mode == CaptureMode::Service {
            for filter in &self.shared.filters {
                if let Ok(mut filter) = filter.lock() {
                    filter.finish();
                }
            }
        }
        true
    }

    fn finish_cancelled(&mut self) {
        self.finish();
    }

    fn finish(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        // The owned process group has already been terminated; readers reach EOF as the
        // kernel closes the child's write ends. Bound the join so a stuck descriptor
        // cannot hang shutdown indefinitely.
        let deadline = Instant::now() + Duration::from_secs(2);
        while !self.threads.iter().all(JoinHandle::is_finished) && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(1));
        }
        for thread in self.threads.drain(..) {
            if thread.is_finished() {
                let _ = thread.join();
            }
        }
    }

    fn observation(&self) -> HardwareObservation {
        let stdout = self.shared.filters[0]
            .lock()
            .map(|filter| filter.observation().clone())
            .unwrap_or_default();
        let stderr = self.shared.filters[1]
            .lock()
            .map(|filter| filter.observation().clone())
            .unwrap_or_default();
        HardwareObservation::merge(&stdout, &stderr)
    }

    fn probe_output(&self) -> (Vec<u8>, Vec<u8>, bool) {
        self.shared
            .probe
            .lock()
            .map(|probe| (probe.stdout.clone(), probe.stderr.clone(), probe.truncated))
            .unwrap_or_default()
    }
}

impl Drop for Telemetry {
    fn drop(&mut self) {
        self.finish();
    }
}

fn drain(mut reader: Box<dyn Read + Send>, shared: Arc<CaptureShared>, stderr: bool) {
    let mut buffer = [0_u8; DRAIN_CHUNK];
    while !shared.stop.load(Ordering::Relaxed) {
        match reader.read(&mut buffer) {
            Ok(0) | Err(_) => break,
            Ok(count) => shared.accept(&buffer[..count], stderr),
        }
    }
}

/// Output of one finite probe child. It is parsed and dropped; it is never written to a log.
pub(crate) struct ProbeOutput {
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub exit_code: Option<u32>,
    pub timed_out: bool,
    pub truncated: bool,
}

impl ProbeOutput {
    pub(crate) fn stdout_lossy(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }

    pub(crate) fn stderr_lossy(&self) -> String {
        String::from_utf8_lossy(&self.stderr).into_owned()
    }
}

struct ChildState {
    child: Child,
    status: Option<Option<u32>>,
}

pub struct OwnedProcess {
    pid: u32,
    state: Mutex<ChildState>,
    telemetry: Telemetry,
    launch: Option<Value>,
    host_has_cuda: bool,
    device_request: crate::BackendDevice,
    had_gpu_compute: bool,
    #[cfg(test)]
    gpu_probe_override: Option<Option<bool>>,
}

fn kill_group(pid: u32) -> Result<(), EngineError> {
    // Negative pid targets the whole process group created by `process_group(0)`.
    let result = unsafe { libc::kill(-(pid as i32), libc::SIGKILL) };
    if result == 0 {
        return Ok(());
    }
    let error = std::io::Error::last_os_error();
    if error.raw_os_error() == Some(libc::ESRCH) {
        return Ok(());
    }
    Err(EngineError::Spawn)
}

impl OwnedProcess {
    #[cfg(test)]
    pub fn spawn(executable: &Path, args: &[String], secret: &str) -> Result<Self, EngineError> {
        Self::spawn_mode(
            executable,
            args,
            Some(secret),
            CaptureMode::Service,
            None,
            &[],
        )
    }

    #[cfg(test)]
    pub fn spawn_with_env(
        executable: &Path,
        args: &[String],
        secret: &str,
        extra_env: &[(&str, &str)],
    ) -> Result<Self, EngineError> {
        let extra: Vec<(String, String)> = extra_env
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect();
        Self::spawn_mode(
            executable,
            args,
            Some(secret),
            CaptureMode::Service,
            None,
            &extra,
        )
    }

    pub(crate) fn spawn_with_launch(
        executable: &Path,
        args: &[String],
        secret: &str,
        launch: Value,
    ) -> Result<Self, EngineError> {
        Self::spawn_mode(
            executable,
            args,
            Some(secret),
            CaptureMode::Service,
            Some(launch),
            &[],
        )
    }

    pub(crate) fn spawn_probe(executable: &Path, args: &[String]) -> Result<Self, EngineError> {
        Self::spawn_mode(executable, args, None, CaptureMode::Probe, None, &[])
    }

    fn spawn_mode(
        executable: &Path,
        args: &[String],
        secret: Option<&str>,
        mode: CaptureMode,
        launch: Option<Value>,
        extra_env: &[(String, String)],
    ) -> Result<Self, EngineError> {
        let mut command = Command::new(executable);
        command.args(args);
        // Keep the inherited OS environment, removing ambient llama configuration.
        for (key, _) in std::env::vars() {
            if key.to_ascii_uppercase().starts_with("LLAMA_") {
                command.env_remove(&key);
            }
        }
        if let Some(secret) = secret {
            command.env("LLAMA_API_KEY", secret);
        }
        for (key, value) in extra_env {
            command.env(key, value);
        }
        command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        // Own process group: killing the group reaps the server and any descendants.
        command.process_group(0);
        let mut child = command.spawn().map_err(|_| EngineError::Spawn)?;
        let pid = child.id();
        let stdout = child.stdout.take().ok_or(EngineError::Spawn)?;
        let stderr = child.stderr.take().ok_or(EngineError::Spawn)?;
        let telemetry = Telemetry::start(stdout, stderr, mode)?;
        Ok(Self {
            pid,
            state: Mutex::new(ChildState {
                child,
                status: None,
            }),
            telemetry,
            launch,
            host_has_cuda: false,
            device_request: crate::BackendDevice::Auto,
            had_gpu_compute: false,
            #[cfg(test)]
            gpu_probe_override: None,
        })
    }

    pub fn exit_code(&self) -> Result<Option<u32>, EngineError> {
        let mut state = self.state.lock().map_err(|_| EngineError::Protocol)?;
        if let Some(code) = state.status {
            return Ok(code);
        }
        match state.child.try_wait().map_err(|_| EngineError::Protocol)? {
            Some(status) => {
                let code = status.code().map(|code| code as u32);
                state.status = Some(code);
                Ok(code)
            }
            None => Ok(None),
        }
    }

    /// Startup can exit before its drain consumes the last fatal line. Stop any owned
    /// descendants, allow a bounded EOF drain, then return only a typed category/code.
    pub(crate) fn startup_exit_error(&mut self, code: u32, deadline: Instant) -> EngineError {
        let drained = self.terminate_job().is_ok()
            && self
                .telemetry
                .finish_drained_until(deadline.min(Instant::now() + Duration::from_millis(250)));
        let unsupported = drained
            && self.telemetry.shared.filters.iter().any(|filter| {
                filter
                    .lock()
                    .is_ok_and(|filter| filter.unsupported_architecture())
            });
        if unsupported {
            EngineError::UnsupportedArchitecture { exit_code: code }
        } else {
            EngineError::Exited(code)
        }
    }

    pub fn stop_retaining_hardware(&self) {
        self.telemetry.stop_retaining();
    }

    pub fn hardware_observation(&self) -> HardwareObservation {
        self.telemetry.observation()
    }

    pub fn launch_report(&self) -> Option<Value> {
        self.launch.clone()
    }

    #[allow(dead_code)]
    pub fn process_id(&self) -> u32 {
        self.pid
    }

    pub(crate) fn set_hardware_context(
        &mut self,
        host_has_cuda: bool,
        device_request: crate::BackendDevice,
    ) {
        self.host_has_cuda = host_has_cuda;
        self.device_request = device_request;
    }

    pub(crate) fn host_has_cuda(&self) -> bool {
        self.host_has_cuda
    }

    pub(crate) fn device_request(&self) -> crate::BackendDevice {
        self.device_request
    }

    pub(crate) fn had_gpu_compute(&self) -> bool {
        self.had_gpu_compute
    }

    pub(crate) fn mark_gpu_compute(&mut self) {
        self.had_gpu_compute = true;
    }

    pub(crate) fn probe_gpu_compute(&self) -> Option<bool> {
        #[cfg(test)]
        if let Some(override_result) = self.gpu_probe_override {
            return override_result;
        }
        // NVML is a Windows/NVIDIA check; macOS uses Metal and has no CUDA residency query.
        None
    }

    #[cfg(test)]
    pub(crate) fn set_gpu_probe_override(&mut self, value: Option<Option<bool>>) {
        self.gpu_probe_override = value;
    }

    fn terminate_job(&self) -> Result<(), EngineError> {
        kill_group(self.pid)
    }

    /// Wait for one finite probe child, drain both pipes to EOF, and return bounded output.
    pub(crate) fn run_probe(self, budget: Duration) -> Result<ProbeOutput, EngineError> {
        let deadline = Instant::now() + budget;
        loop {
            if let Some(code) = self.exit_code()? {
                return self.finish_probe_success(code, deadline);
            }
            if Instant::now() >= deadline {
                return self.finish_probe_timeout();
            }
            thread::sleep(Duration::from_millis(5));
        }
    }

    pub(crate) fn finish_probe_success(
        mut self,
        code: u32,
        deadline: Instant,
    ) -> Result<ProbeOutput, EngineError> {
        if self.terminate_job().is_err() {
            self.telemetry.finish_cancelled();
            return Err(EngineError::Spawn);
        }
        let complete = self.telemetry.finish_drained_until(deadline);
        let (stdout, stderr, truncated) = self.telemetry.probe_output();
        Ok(ProbeOutput {
            stdout,
            stderr,
            exit_code: Some(code),
            timed_out: !complete,
            truncated,
        })
    }

    pub(crate) fn finish_probe_timeout(mut self) -> Result<ProbeOutput, EngineError> {
        if self.terminate_job().is_err() {
            self.telemetry.finish_cancelled();
            return Err(EngineError::Spawn);
        }
        self.telemetry.finish_cancelled();
        let (stdout, stderr, truncated) = self.telemetry.probe_output();
        Ok(ProbeOutput {
            stdout,
            stderr,
            exit_code: None,
            timed_out: true,
            truncated,
        })
    }
}

impl Drop for OwnedProcess {
    fn drop(&mut self) {
        let _ = kill_group(self.pid);
        if let Ok(mut state) = self.state.lock() {
            let _ = state.child.wait();
        }
        self.telemetry.finish();
    }
}
