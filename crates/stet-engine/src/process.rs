//! Suspended startup + kill-on-close job follows V1 stet-win32/launcher.rs.
//!
//! The child receives only three inherited handles: a read-only NUL stdin and the write ends
//! of two anonymous pipes. `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` makes that allowlist
//! explicit; no ambient inheritable handle reaches the child. Both pipes are drained for the
//! entire child lifetime, so verbose output cannot fill a pipe and deadlock startup.
use crate::EngineError;
use crate::telemetry::{HardwareObservation, LineFilter};
use serde_json::Value;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{
    CloseHandle, GENERIC_READ, HANDLE, HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE,
    SetHandleInformation, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING, ReadFile,
};
use windows_sys::Win32::System::IO::CancelSynchronousIo;
use windows_sys::Win32::System::JobObjects::*;
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::Threading::*;

const PROBE_CAPTURE_LIMIT: usize = 128 * 1024;
const DRAIN_CHUNK: u32 = 4096;

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}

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
                // The lock is held while checking retain: stop_retaining clears both buffers
                // under the same locks, so no line can be retained after it returns.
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
    fn start(stdout: Handle, stderr: Handle, mode: CaptureMode) -> Result<Self, EngineError> {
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
        for (handle, stderr) in [(stdout, false), (stderr, true)] {
            let shared = Arc::clone(&telemetry.shared);
            let thread = thread::Builder::new()
                .name(if stderr {
                    "stet-backend-stderr".into()
                } else {
                    "stet-backend-stdout".into()
                })
                .spawn(move || drain(handle, shared, stderr))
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

    /// Join the real drains after a successful exit. Wait only until the caller's absolute
    /// deadline; on expiry cancel the blocked drains and report incomplete. The job has
    /// already been terminated, so a lingering writer is an unexpected external condition,
    /// not a reason to hang the loading path.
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

    /// Bounded cancellation/timeout shutdown. The caller terminates the owned job first.
    fn finish_cancelled(&mut self) {
        self.finish();
    }

    fn finish(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        // Retry cancellation until each thread exits: stop can race the check just
        // before ReadFile, so a single cancellation can arrive before the read starts.
        // Bound the wait so a stuck OS handle cannot hang shutdown indefinitely.
        let deadline = Instant::now() + Duration::from_secs(2);
        while !self.threads.iter().all(JoinHandle::is_finished) && Instant::now() < deadline {
            for thread in &self.threads {
                if !thread.is_finished() {
                    unsafe {
                        CancelSynchronousIo(thread.as_raw_handle() as HANDLE);
                    }
                }
            }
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

fn drain(read: Handle, shared: Arc<CaptureShared>, stderr: bool) {
    let mut buffer = [0_u8; DRAIN_CHUNK as usize];
    while !shared.stop.load(Ordering::Relaxed) {
        let mut count = 0_u32;
        let read_ok = unsafe {
            ReadFile(
                read.0,
                buffer.as_mut_ptr(),
                DRAIN_CHUNK,
                &mut count,
                std::ptr::null_mut(),
            )
        };
        if read_ok == 0 || count == 0 {
            break;
        }
        shared.accept(&buffer[..count as usize], stderr);
    }
    // Close the read end as soon as this drainer leaves. No raw bytes are retained here.
    let _ = &read;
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

pub struct OwnedProcess {
    job: Handle,
    process: Handle,
    telemetry: Telemetry,
    launch: Option<Value>,
    host_has_cuda: bool,
    device_request: crate::BackendDevice,
    had_gpu_compute: bool,
    #[cfg(test)]
    gpu_probe_override: Option<Option<bool>>,
}

// Windows process/job handles are kernel references transferable between threads.
// Ownership remains exclusive; no duplicated mutable users are introduced.
unsafe impl Send for OwnedProcess {}
// Shared access only queries process state; handle closure requires exclusive drop.
unsafe impl Sync for OwnedProcess {}

fn quoted(argument: &str) -> String {
    let mut output = String::from("\"");
    let mut slashes = 0;
    for ch in argument.chars() {
        if ch == '\\' {
            slashes += 1;
            continue;
        }
        output.extend(std::iter::repeat_n(
            '\\',
            if ch == '"' { slashes * 2 + 1 } else { slashes },
        ));
        output.push(ch);
        slashes = 0;
    }
    output.extend(std::iter::repeat_n('\\', slashes * 2));
    output.push('"');
    output
}

fn pipe() -> Result<(Handle, Handle), EngineError> {
    let mut read: HANDLE = std::ptr::null_mut();
    let mut write: HANDLE = std::ptr::null_mut();
    let attributes = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: std::ptr::null_mut(),
        bInheritHandle: 1,
    };
    if unsafe { CreatePipe(&mut read, &mut write, &attributes, 0) } == 0 {
        return Err(EngineError::Spawn);
    }
    let read = Handle(read);
    let write = Handle(write);
    if unsafe { SetHandleInformation(read.0, HANDLE_FLAG_INHERIT, 0) } == 0 {
        return Err(EngineError::Spawn);
    }
    Ok((read, write))
}

fn null_stdin() -> Result<Handle, EngineError> {
    let path: Vec<u16> = "NUL".encode_utf16().chain(Some(0)).collect();
    let attributes = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: std::ptr::null_mut(),
        bInheritHandle: 1,
    };
    let handle = unsafe {
        CreateFileW(
            path.as_ptr(),
            GENERIC_READ,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            &attributes,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            std::ptr::null_mut(),
        )
    };
    if handle.is_null() || handle == INVALID_HANDLE_VALUE {
        return Err(EngineError::Spawn);
    }
    Ok(Handle(handle))
}

struct AttributeList {
    list: LPPROC_THREAD_ATTRIBUTE_LIST,
    _storage: Vec<usize>,
}
impl Drop for AttributeList {
    fn drop(&mut self) {
        unsafe { DeleteProcThreadAttributeList(self.list) };
    }
}

fn attribute_list(handles: &[HANDLE]) -> Result<AttributeList, EngineError> {
    let mut size = 0_usize;
    unsafe {
        InitializeProcThreadAttributeList(std::ptr::null_mut(), 1, 0, &mut size);
    }
    if size == 0 {
        return Err(EngineError::Spawn);
    }
    let mut storage = vec![0_usize; size.div_ceil(std::mem::size_of::<usize>())];
    let list = storage.as_mut_ptr() as LPPROC_THREAD_ATTRIBUTE_LIST;
    if unsafe { InitializeProcThreadAttributeList(list, 1, 0, &mut size) } == 0 {
        return Err(EngineError::Spawn);
    }
    let guard = AttributeList {
        list,
        _storage: storage,
    };
    if unsafe {
        UpdateProcThreadAttribute(
            guard.list,
            0,
            PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
            handles.as_ptr() as *const _,
            std::mem::size_of_val(handles),
            std::ptr::null_mut(),
            std::ptr::null(),
        )
    } == 0
    {
        return Err(EngineError::Spawn);
    }
    Ok(guard)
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
        let exe: Vec<u16> = executable
            .as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect();
        let mut line = std::iter::once(executable.to_string_lossy().into_owned())
            .chain(args.iter().cloned())
            .map(|s| quoted(&s))
            .collect::<Vec<_>>()
            .join(" ")
            .encode_utf16()
            .chain(Some(0))
            .collect::<Vec<_>>();
        // Keep inherited OS/DLL environment, remove ambient llama configuration.
        let mut env: Vec<_> = std::env::vars()
            .filter(|(key, _)| !key.to_ascii_uppercase().starts_with("LLAMA_"))
            .collect();
        if let Some(secret) = secret {
            env.push(("LLAMA_API_KEY".into(), secret.into()));
        }
        for (key, value) in extra_env {
            env.push((key.clone(), value.clone()));
        }
        env.sort_by_key(|(key, _)| key.to_ascii_uppercase());
        let mut environment = Vec::new();
        for (key, value) in env {
            environment.extend(format!("{key}={value}").encode_utf16());
            environment.push(0);
        }
        environment.push(0);

        let (stdout_read, stdout_write) = pipe()?;
        let (stderr_read, stderr_write) = pipe()?;
        let stdin = null_stdin()?;
        let handles = [stdin.0, stdout_write.0, stderr_write.0];
        let attributes = attribute_list(&handles)?;

        unsafe {
            let job = Handle(CreateJobObjectW(std::ptr::null(), std::ptr::null()));
            if job.0.is_null() {
                return Err(EngineError::Spawn);
            }
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                &limits as *const _ as _,
                std::mem::size_of_val(&limits) as u32,
            ) == 0
            {
                return Err(EngineError::Spawn);
            }
            let mut startup: STARTUPINFOEXW = std::mem::zeroed();
            startup.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
            startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
            startup.StartupInfo.hStdInput = stdin.0;
            startup.StartupInfo.hStdOutput = stdout_write.0;
            startup.StartupInfo.hStdError = stderr_write.0;
            startup.lpAttributeList = attributes.list;
            let mut info: PROCESS_INFORMATION = std::mem::zeroed();
            if CreateProcessW(
                exe.as_ptr(),
                line.as_mut_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                1,
                CREATE_SUSPENDED
                    | CREATE_NO_WINDOW
                    | CREATE_UNICODE_ENVIRONMENT
                    | EXTENDED_STARTUPINFO_PRESENT,
                environment.as_ptr() as _,
                std::ptr::null(),
                &startup.StartupInfo,
                &mut info,
            ) == 0
            {
                return Err(EngineError::Spawn);
            }
            // The child now owns its inherited copies; the parent write ends must close for
            // EOF to become visible when the child exits.
            drop(stdout_write);
            drop(stderr_write);
            drop(stdin);
            drop(attributes);

            let process = Handle(info.hProcess);
            let thread = Handle(info.hThread);
            if AssignProcessToJobObject(job.0, process.0) == 0 {
                TerminateProcess(process.0, 1);
                WaitForSingleObject(process.0, 1000);
                return Err(EngineError::Spawn);
            }
            let telemetry = Telemetry::start(stdout_read, stderr_read, mode)?;
            let result = Self {
                job,
                process,
                telemetry,
                launch,
                host_has_cuda: false,
                device_request: crate::BackendDevice::Auto,
                had_gpu_compute: false,
                #[cfg(test)]
                gpu_probe_override: None,
            };
            if ResumeThread(thread.0) == u32::MAX {
                return Err(EngineError::Spawn);
            }
            Ok(result)
        }
    }

    pub fn exit_code(&self) -> Result<Option<u32>, EngineError> {
        unsafe {
            match WaitForSingleObject(self.process.0, 0) {
                WAIT_TIMEOUT => return Ok(None),
                WAIT_OBJECT_0 => (),
                _ => return Err(EngineError::Protocol),
            }
            let mut code = 0;
            if GetExitCodeProcess(self.process.0, &mut code) == 0 {
                return Err(EngineError::Protocol);
            }
            Ok(Some(code))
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

    #[cfg(windows)]
    pub fn process_id(&self) -> u32 {
        unsafe { windows_sys::Win32::System::Threading::GetProcessId(self.process.0) }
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

    #[cfg(windows)]
    pub(crate) fn probe_gpu_compute(&self) -> Option<bool> {
        #[cfg(test)]
        if let Some(override_result) = self.gpu_probe_override {
            return override_result;
        }
        crate::hardware::process_uses_gpu(self.process_id())
    }

    #[cfg(test)]
    pub(crate) fn set_gpu_probe_override(&mut self, value: Option<Option<bool>>) {
        self.gpu_probe_override = value;
    }

    fn terminate_job(&self) -> Result<(), EngineError> {
        if unsafe { TerminateJobObject(self.job.0, 0) } == 0 {
            return Err(EngineError::Spawn);
        }
        Ok(())
    }

    /// Wait for one finite probe child, drain both pipes to EOF, and return bounded output.
    /// A quick exit is not a reason to stop the drains before they have consumed emitted bytes.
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

    /// Finish a probe that exited successfully. Any descendant that could still hold a write
    /// end is killed by the job; the real drains are then allowed to reach EOF, bounded by the
    /// same absolute deadline. A failed native termination is a typed spawn failure, never a
    /// successful probe.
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

    /// Finish a timed-out/cancelled probe with a bounded stop-and-join.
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
        unsafe {
            let _ = TerminateJobObject(self.job.0, 0);
            WaitForSingleObject(self.process.0, 3000);
        }
        self.telemetry.finish();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use windows_sys::Win32::Foundation::GENERIC_WRITE;
    use windows_sys::Win32::Storage::FileSystem::CREATE_ALWAYS;

    fn file_identity(raw: HANDLE) -> Option<String> {
        let mut info =
            windows_sys::Win32::Storage::FileSystem::BY_HANDLE_FILE_INFORMATION::default();
        (unsafe {
            windows_sys::Win32::Storage::FileSystem::GetFileInformationByHandle(raw, &mut info)
        } != 0)
            .then(|| {
                format!(
                    "{}:{}:{}",
                    info.dwVolumeSerialNumber, info.nFileIndexHigh, info.nFileIndexLow
                )
            })
    }

    #[test]
    #[ignore = "spawned only as an owned handle fixture"]
    fn ambient_handle_fixture() {
        let raw = std::env::var("STET_AMBIENT_HANDLE")
            .expect("ambient handle value")
            .parse::<usize>()
            .expect("ambient handle number");
        // Handle numbers are process-local and may be reused by the child's test
        // runtime. Only the same file identity proves actual inheritance.
        let expected = std::env::var("STET_AMBIENT_IDENTITY").expect("ambient identity");
        assert_ne!(
            file_identity(raw as HANDLE).as_deref(),
            Some(expected.as_str()),
            "ambient inheritable handle reached the child"
        );
    }

    #[test]
    #[ignore = "spawned only as an owned reaping fixture"]
    fn job_reap_fixture() {
        let started = std::env::var("STET_REAP_STARTED").expect("reap started marker");
        let survived = std::env::var("STET_REAP_SURVIVED").expect("reap survived marker");
        std::fs::write(started, b"started").unwrap();
        std::thread::sleep(Duration::from_millis(800));
        std::fs::write(survived, b"child survived").unwrap();
    }

    #[test]
    #[ignore = "spawned only as an owned quick-exit fixture"]
    fn quick_exit_fixture() {
        println!("Available devices:");
        println!("  CUDA0: NVIDIA");
        eprintln!("  CUDA0: NVIDIA");
    }

    #[test]
    #[ignore = "spawned only as an owned startup-failure fixture"]
    fn architecture_exit_fixture() {
        eprint!("llama_model_load: error loading model: unknown model architecture: 'lfm3'");
        std::io::stderr().flush().unwrap();
        std::process::exit(1);
    }

    #[test]
    fn quick_startup_exit_keeps_only_the_actionable_architecture_category() {
        let mut process = OwnedProcess::spawn(
            &std::env::current_exe().unwrap(),
            &fixture_args("process::tests::architecture_exit_fixture"),
            "not-a-real-secret",
        )
        .unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        let code = loop {
            if let Some(code) = process.exit_code().unwrap() {
                break code;
            }
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(1));
        };
        assert_eq!(
            process.startup_exit_error(code, deadline),
            EngineError::UnsupportedArchitecture { exit_code: 1 }
        );
        assert!(process.telemetry.probe_output().0.is_empty());
        assert!(process.telemetry.probe_output().1.is_empty());
    }

    #[test]
    #[ignore = "spawned only as an owned large-output fixture"]
    fn large_output_fixture() {
        let text = "x".repeat(200 * 1024);
        println!("{text}");
        eprintln!("{text}");
    }

    #[test]
    #[ignore = "spawned only as an owned pipe fixture"]
    fn pipe_fixture() {
        println!("load_tensors: layer   0 assigned to device CUDA0, is_swa = 0");
        println!("llama_model_loader: offloaded 33/33 layers to GPU");
        println!("llama_model_loader: flash_attn            = 0");
        println!("private prompt/path text must be discarded");
        let _ = std::io::stdout().flush();
        let _ = std::io::stderr().write_all(b"stderr private path must be discarded\n");
        std::thread::sleep(Duration::from_millis(1000));
    }

    fn fixture_args(test: &str) -> Vec<String> {
        vec![
            "--ignored".into(),
            "--exact".into(),
            test.into(),
            "--nocapture".into(),
        ]
    }

    #[tokio::test]
    async fn async_probe_uses_the_global_deadline_and_reaps() {
        let executable = std::env::current_exe().unwrap();
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let started = std::env::temp_dir().join(format!("stet-async-started-{stamp}.txt"));
        let survived = std::env::temp_dir().join(format!("stet-async-survived-{stamp}.txt"));
        let process = OwnedProcess::spawn_with_env(
            &executable,
            &fixture_args("process::tests::job_reap_fixture"),
            "test-secret",
            &[
                ("STET_REAP_STARTED", started.to_str().unwrap()),
                ("STET_REAP_SURVIVED", survived.to_str().unwrap()),
            ],
        )
        .unwrap();
        let start_deadline = Instant::now() + Duration::from_secs(3);
        while !started.exists() && Instant::now() < start_deadline {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(started.exists(), "fixture did not start");
        let began = Instant::now();
        let output =
            crate::hardware::run_probe_async(process, Instant::now() + Duration::from_millis(150))
                .await
                .unwrap();
        assert!(output.timed_out);
        assert!(began.elapsed() < Duration::from_secs(2));
        tokio::time::sleep(Duration::from_millis(1000)).await;
        assert!(
            !survived.exists(),
            "async probe deadline did not reap the job child"
        );
    }

    #[tokio::test]
    async fn dropping_the_async_probe_future_reaps_without_abandoning_a_probe() {
        let executable = std::env::current_exe().unwrap();
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let started = std::env::temp_dir().join(format!("stet-drop-started-{stamp}.txt"));
        let survived = std::env::temp_dir().join(format!("stet-drop-survived-{stamp}.txt"));
        let process = OwnedProcess::spawn_with_env(
            &executable,
            &fixture_args("process::tests::job_reap_fixture"),
            "test-secret",
            &[
                ("STET_REAP_STARTED", started.to_str().unwrap()),
                ("STET_REAP_SURVIVED", survived.to_str().unwrap()),
            ],
        )
        .unwrap();
        let start_deadline = Instant::now() + Duration::from_secs(3);
        while !started.exists() && Instant::now() < start_deadline {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(started.exists(), "fixture did not start");
        let dropped = tokio::time::timeout(
            Duration::from_millis(100),
            crate::hardware::run_probe_async(process, Instant::now() + Duration::from_secs(10)),
        )
        .await;
        assert!(dropped.is_err());
        tokio::time::sleep(Duration::from_millis(1000)).await;
        assert!(
            !survived.exists(),
            "dropped probe future left the child alive"
        );
    }

    #[test]
    fn cancelling_idle_drains_handles_the_startup_read_race() {
        let began = Instant::now();
        for _ in 0..50 {
            let (stdout_read, stdout_write) = pipe().unwrap();
            let (stderr_read, stderr_write) = pipe().unwrap();
            let mut telemetry =
                Telemetry::start(stdout_read, stderr_read, CaptureMode::Probe).unwrap();
            // Keep both writers open and cancel immediately, possibly before either
            // drainer enters its first blocking read.
            telemetry.finish_cancelled();
            assert!(telemetry.threads.is_empty());
            drop(stdout_write);
            drop(stderr_write);
        }
        assert!(began.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn success_drain_returns_at_the_deadline_when_a_write_end_stays_open() {
        let (stdout_read, stdout_write) = pipe().unwrap();
        let (stderr_read, stderr_write) = pipe().unwrap();
        let mut telemetry = Telemetry::start(stdout_read, stderr_read, CaptureMode::Probe).unwrap();
        let began = Instant::now();
        let complete = telemetry.finish_drained_until(began + Duration::from_millis(100));
        assert!(!complete, "an open write end must not look complete");
        assert!(began.elapsed() < Duration::from_secs(2));
        drop(stdout_write);
        drop(stderr_write);
        drop(telemetry);
    }

    #[test]
    fn quick_exit_probe_drains_stdout_and_stderr_for_sixty_children() {
        let executable = std::env::current_exe().unwrap();
        for _ in 0..60 {
            let output = OwnedProcess::spawn_probe(
                &executable,
                &fixture_args("process::tests::quick_exit_fixture"),
            )
            .unwrap()
            .run_probe(Duration::from_secs(5))
            .unwrap();
            assert!(!output.timed_out);
            assert_eq!(output.exit_code, Some(0));
            assert!(output.stdout_lossy().contains("CUDA0: NVIDIA"));
            assert!(output.stderr_lossy().contains("CUDA0: NVIDIA"));
        }
    }

    #[test]
    fn large_probe_output_is_bounded_and_marked_truncated() {
        let executable = std::env::current_exe().unwrap();
        let output = OwnedProcess::spawn_probe(
            &executable,
            &fixture_args("process::tests::large_output_fixture"),
        )
        .unwrap()
        .run_probe(Duration::from_secs(5))
        .unwrap();
        assert!(!output.timed_out);
        assert!(output.truncated);
        assert!(output.stdout.len() <= PROBE_CAPTURE_LIMIT);
        assert!(output.stderr.len() <= PROBE_CAPTURE_LIMIT);
    }

    #[test]
    fn ambient_inheritable_handle_does_not_reach_the_owned_child() {
        let executable = std::env::current_exe().unwrap();
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("stet-ambient-{stamp}.bin"));
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let attributes = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: std::ptr::null_mut(),
            bInheritHandle: 1,
        };
        let raw = unsafe {
            windows_sys::Win32::Storage::FileSystem::CreateFileW(
                wide.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                &attributes,
                CREATE_ALWAYS,
                FILE_ATTRIBUTE_NORMAL,
                std::ptr::null_mut(),
            )
        };
        assert_ne!(raw, INVALID_HANDLE_VALUE);
        let _sentinel = Handle(raw);
        let identity = file_identity(raw).expect("sentinel is an open file");
        let handle = (raw as usize).to_string();
        let process = OwnedProcess::spawn_with_env(
            &executable,
            &fixture_args("process::tests::ambient_handle_fixture"),
            "test-secret",
            &[
                ("STET_AMBIENT_HANDLE", handle.as_str()),
                ("STET_AMBIENT_IDENTITY", identity.as_str()),
            ],
        )
        .unwrap();
        let output = process.run_probe(Duration::from_secs(10)).unwrap();
        assert!(!output.timed_out);
        assert_eq!(output.exit_code, Some(0), "ambient handle was inherited");
    }

    #[test]
    fn timed_out_probe_job_is_reaped_and_cannot_write_later() {
        let executable = std::env::current_exe().unwrap();
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let started = std::env::temp_dir().join(format!("stet-reap-started-{stamp}.txt"));
        let survived = std::env::temp_dir().join(format!("stet-reap-survived-{stamp}.txt"));
        let process = OwnedProcess::spawn_with_env(
            &executable,
            &fixture_args("process::tests::job_reap_fixture"),
            "test-secret",
            &[
                ("STET_REAP_STARTED", started.to_str().unwrap()),
                ("STET_REAP_SURVIVED", survived.to_str().unwrap()),
            ],
        )
        .unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        while !started.exists() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
        assert!(started.exists(), "fixture did not start");
        let output = process.run_probe(Duration::from_millis(150)).unwrap();
        assert!(output.timed_out);
        thread::sleep(Duration::from_millis(1000));
        assert!(!survived.exists(), "job child survived the timeout");
    }

    #[test]
    fn service_pipe_reports_only_narrow_hardware_facts_and_stops_retaining() {
        let executable = std::env::current_exe().unwrap();
        let process = OwnedProcess::spawn(
            &executable,
            &fixture_args("process::tests::pipe_fixture"),
            "not-a-real-secret",
        )
        .unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            if process.hardware_observation().layers_on_gpu.is_some() || Instant::now() >= deadline
            {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        process.stop_retaining_hardware();
        let observed = process.hardware_observation();
        assert_eq!(observed.layers_on_gpu, Some(33));
        assert_eq!(observed.total_layers, Some(33));
        assert_eq!(observed.device(), Some("CUDA0"));
        assert_eq!(observed.flash_attention, Some(crate::FlashAttention::Off));
        assert!(!format!("{observed:?}").contains("private"));
    }

    #[test]
    fn probe_timeout_is_bounded_and_kills_the_owned_fixture() {
        let executable = std::env::current_exe().unwrap();
        let process =
            OwnedProcess::spawn_probe(&executable, &fixture_args("process::tests::pipe_fixture"))
                .unwrap();
        let started = Instant::now();
        let output = process.run_probe(Duration::from_millis(150)).unwrap();
        assert!(output.timed_out);
        assert!(started.elapsed() < Duration::from_secs(2));
        assert!(output.exit_code.is_none());
    }
}
