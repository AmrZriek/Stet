//! Native correctness gate. Clipboard cases run only in fresh, verified private
//! stations/desktops. A separate interactive worker registers real hotkeys but
//! never accesses the clipboard or sends input. No private case falls back.

use std::ffi::c_void;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{
    CloseHandle, GetLastError, GlobalFree, HANDLE, HGLOBAL, HWND, LPARAM, LRESULT, SetLastError,
    WAIT_OBJECT_0, WIN32_ERROR, WPARAM,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardSequenceNumber, IsClipboardFormatAvailable,
    OpenClipboard, SetClipboardData,
};
use windows::Win32::System::IO::CancelSynchronousIo;
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject, TerminateJobObject,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::Win32::System::StationsAndDesktops::{
    CloseDesktop, CloseWindowStation, CreateDesktopW, CreateWindowStationW, DESKTOP_CONTROL_FLAGS,
    GetProcessWindowStation, GetThreadDesktop, GetUserObjectInformationW, HDESK, HWINSTA,
    OpenDesktopW, OpenWindowStationW, SetProcessWindowStation, SetThreadDesktop, UOI_FLAGS,
    UOI_NAME, USEROBJECTFLAGS,
};
use windows::Win32::System::Threading::{
    CreateEventW, EVENT_MODIFY_STATE, GetCurrentThreadId, OpenEventW, OpenProcess,
    PROCESS_SYNCHRONIZE, SetEvent, WaitForSingleObject,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, MSG, PostThreadMessageW,
    RegisterClassW, TranslateMessage, WM_HOTKEY, WM_RENDERFORMAT, WNDCLASSW, WS_POPUP, WSF_VISIBLE,
};
use windows::core::{PCWSTR, w};

use crate::clip::{self, ClipError, PasteSession, RestoreDecision, SeedMode, Snapshot};
use crate::hotkey::{self, Admission, BindingRole};
use crate::json::{self, Json};
use crate::sidecar::{Deadline, SidecarClient, SidecarConfig, SidecarError};

pub const ENV_EXPECTED_STATION: &str = "STET_EXPECTED_WINDOW_STATION";
pub const ENV_EXPECTED_DESKTOP: &str = "STET_EXPECTED_DESKTOP";
const ENV_PROVIDER_ENTERED: &str = "STET_REGRESS_PROVIDER_ENTERED";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const WORKER_BUDGET: Duration = Duration::from_secs(15);
const CLEANUP_BUDGET: Duration = Duration::from_secs(2);
const RENDEZVOUS_BUDGET: Duration = Duration::from_secs(5);
const LOG_CAP: usize = 1024 * 1024;
const PUMP_CHECK_NAME: &str = "pump_queued_busy_cancel";
static STATION_COUNTER: AtomicU64 = AtomicU64::new(0);
type Check = fn() -> Result<(), String>;

const NATIVE_CHECKS: &[(&str, Check)] = &[
    ("child_context", helper_protocol_without_clipboard),
    ("empty_rich_roundtrip", empty_rich_roundtrip),
    ("unsupported_private_oversize", unsupported_private_oversize),
    ("prealloc_failure", prealloc_failure),
    ("recoverable_rollback", recoverable_rollback),
    (
        "persistent_restoration_failure",
        persistent_restoration_failure,
    ),
    ("competing_publication", competing_publication),
    ("copy_after_snapshot", copy_after_snapshot),
    ("copy_after_publication_close", copy_after_publication_close),
    ("copy_before_restore", copy_before_restore),
    (
        "materialization_receipt_honesty",
        materialization_receipt_honesty,
    ),
    ("settlement_caps", settlement_caps),
    ("runner_timeout_cleanup", runner_timeout_cleanup),
    ("expired_session", expired_session),
    ("delayed_provider", delayed_provider),
    ("hung_provider", hung_provider),
];

fn object_name(handle: HANDLE) -> Result<String, String> {
    let mut needed = 0;
    unsafe { GetUserObjectInformationW(handle, UOI_NAME, None, 0, Some(&mut needed)) }.ok();
    if needed == 0 || needed % 2 != 0 {
        return Err(format!("invalid UOI_NAME size {needed}"));
    }
    let mut buffer = vec![0u16; needed as usize / 2];
    unsafe {
        GetUserObjectInformationW(
            handle,
            UOI_NAME,
            Some(buffer.as_mut_ptr().cast::<c_void>()),
            needed,
            Some(&mut needed),
        )
    }
    .map_err(|error| error.to_string())?;
    let end = buffer
        .iter()
        .position(|unit| *unit == 0)
        .ok_or_else(|| "unterminated UOI_NAME".to_string())?;
    String::from_utf16(&buffer[..end]).map_err(|error| error.to_string())
}

/// Normal production helpers have no isolation environment. Test helpers must
/// prove both inherited objects and a noninteractive station before any read.
pub fn validate_helper_station() -> Result<(), String> {
    let expected = match std::env::var(ENV_EXPECTED_STATION) {
        Err(std::env::VarError::NotPresent) => return Ok(()),
        Ok(expected) if !expected.is_empty() => expected,
        _ => return Err("invalid expected window station".to_string()),
    };
    let expected_desktop = std::env::var(ENV_EXPECTED_DESKTOP)
        .map_err(|_| "missing expected private desktop".to_string())?;
    let station = unsafe { GetProcessWindowStation() }.map_err(|error| error.to_string())?;
    validate_station_handle(station, &expected)?;
    let desktop =
        unsafe { GetThreadDesktop(GetCurrentThreadId()) }.map_err(|error| error.to_string())?;
    let actual_desktop = object_name(HANDLE(desktop.0))?;
    if !actual_desktop.eq_ignore_ascii_case(&expected_desktop) {
        return Err(format!(
            "private desktop mismatch: expected={expected_desktop} actual={actual_desktop}"
        ));
    }
    Ok(())
}

fn validate_station_handle(station: HWINSTA, expected: &str) -> Result<(), String> {
    let actual = object_name(HANDLE(station.0))?;
    let mut flags = USEROBJECTFLAGS::default();
    unsafe {
        GetUserObjectInformationW(
            HANDLE(station.0),
            UOI_FLAGS,
            Some((&mut flags as *mut USEROBJECTFLAGS).cast::<c_void>()),
            std::mem::size_of::<USEROBJECTFLAGS>() as u32,
            None,
        )
    }
    .map_err(|error| error.to_string())?;
    if actual.eq_ignore_ascii_case("WinSta0")
        || flags.dwFlags & WSF_VISIBLE as u32 != 0
        || !actual.eq_ignore_ascii_case(expected)
    {
        return Err(format!(
            "private station mismatch: expected={expected} actual={actual}"
        ));
    }
    Ok(())
}

fn require_private_context() -> Result<(), String> {
    if std::env::var(ENV_EXPECTED_STATION).is_err() {
        return Err("private fixture requires an expected station".to_string());
    }
    validate_helper_station()
}

fn require_interactive_context() -> Result<(), String> {
    if std::env::var_os(ENV_EXPECTED_STATION).is_some()
        || std::env::var_os(ENV_EXPECTED_DESKTOP).is_some()
    {
        return Err(
            "interactive pump refuses private-context environment; no station switching"
                .to_string(),
        );
    }
    let station = unsafe { GetProcessWindowStation() }.map_err(|error| error.to_string())?;
    let actual = object_name(HANDLE(station.0))?;
    let mut flags = USEROBJECTFLAGS::default();
    unsafe {
        GetUserObjectInformationW(
            HANDLE(station.0),
            UOI_FLAGS,
            Some((&mut flags as *mut USEROBJECTFLAGS).cast::<c_void>()),
            std::mem::size_of::<USEROBJECTFLAGS>() as u32,
            None,
        )
    }
    .map_err(|error| error.to_string())?;
    if !actual.eq_ignore_ascii_case("WinSta0") || flags.dwFlags & WSF_VISIBLE as u32 == 0 {
        return Err(format!(
            "hotkey pump requires interactive WinSta0; actual={actual}; no station switching"
        ));
    }
    Ok(())
}

/// Standard-library subprocesses need not inherit USER handles. Attach an
/// otherwise untouched fixture/helper explicitly, validating the opened
/// station BEFORE selecting it and both objects BEFORE clipboard access.
/// No environment means normal production startup, with no changes.
pub fn attach_private_context() -> Result<Option<AttachedContext>, String> {
    let expected = match std::env::var(ENV_EXPECTED_STATION) {
        Err(std::env::VarError::NotPresent) => return Ok(None),
        Ok(value) if !value.is_empty() => value,
        _ => return Err("invalid private station context".to_string()),
    };
    if validate_helper_station().is_ok() {
        return Ok(None);
    }
    let desktop_name = std::env::var(ENV_EXPECTED_DESKTOP).map_err(|error| error.to_string())?;
    let previous_station =
        unsafe { GetProcessWindowStation() }.map_err(|error| error.to_string())?;
    let previous_desktop =
        unsafe { GetThreadDesktop(GetCurrentThreadId()) }.map_err(|error| error.to_string())?;
    let wide: Vec<u16> = expected.encode_utf16().chain([0]).collect();
    let station = unsafe { OpenWindowStationW(PCWSTR(wide.as_ptr()), false, 0x037F) }
        .map_err(|error| error.to_string())?;
    let mut context = AttachedContext {
        station,
        desktop: HDESK::default(),
        previous_station,
        previous_desktop,
    };
    validate_station_handle(station, &expected)?;
    unsafe { SetProcessWindowStation(station) }.map_err(|error| error.to_string())?;
    let wide: Vec<u16> = desktop_name.encode_utf16().chain([0]).collect();
    context.desktop = unsafe {
        OpenDesktopW(
            PCWSTR(wide.as_ptr()),
            DESKTOP_CONTROL_FLAGS(0),
            false,
            0x01FF,
        )
    }
    .map_err(|error| error.to_string())?;
    unsafe { SetThreadDesktop(context.desktop) }.map_err(|error| error.to_string())?;
    validate_helper_station()?;
    Ok(Some(context))
}

pub struct AttachedContext {
    station: HWINSTA,
    desktop: HDESK,
    previous_station: HWINSTA,
    previous_desktop: HDESK,
}

impl Drop for AttachedContext {
    fn drop(&mut self) {
        unsafe {
            let _ = SetProcessWindowStation(self.previous_station);
            let _ = SetThreadDesktop(self.previous_desktop);
            if !self.desktop.is_invalid() {
                let _ = CloseDesktop(self.desktop);
            }
            let _ = CloseWindowStation(self.station);
        }
    }
}

struct PrivateStation {
    station: HWINSTA,
    desktop: HDESK,
    previous_station: HWINSTA,
    previous_desktop: HDESK,
}

impl PrivateStation {
    fn create() -> Result<Self, String> {
        let previous_station =
            unsafe { GetProcessWindowStation() }.map_err(|error| error.to_string())?;
        let previous_desktop =
            unsafe { GetThreadDesktop(GetCurrentThreadId()) }.map_err(|error| error.to_string())?;
        let serial = STATION_COUNTER.fetch_add(1, Ordering::Relaxed);
        // New USER threads choose this station's Default desktop. It is not
        // WinSta0\\Default; the independently checked station is fresh/private.
        let desktop_name = "Default";
        let security = windows::Win32::Security::SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<windows::Win32::Security::SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: std::ptr::null_mut(),
            bInheritHandle: true.into(),
        };
        // Only an elevated token can create a uniquely named station.
        // CWF_CREATE_ONLY prevents sharing any pre-existing clipboard.
        let name = format!(
            "StetP0_{}_{}_{}",
            std::process::id(),
            serial,
            clip::now_ms()
        );
        let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
        let station = unsafe {
            CreateWindowStationW(
                PCWSTR(wide.as_ptr()),
                windows::Win32::UI::WindowsAndMessaging::CWF_CREATE_ONLY,
                windows::Win32::UI::WindowsAndMessaging::WINSTA_ALL_ACCESS as u32,
                Some(&security),
            )
        }
        .map_err(|error| format!("CreateWindowStationW: {error}"))?;
        let mut owned = Self {
            station,
            desktop: HDESK::default(),
            previous_station,
            previous_desktop,
        };
        let name = object_name(HANDLE(station.0))?;
        unsafe { SetProcessWindowStation(station) }.map_err(|error| error.to_string())?;
        let wide_desktop: Vec<u16> = desktop_name.encode_utf16().chain([0]).collect();
        owned.desktop = unsafe {
            CreateDesktopW(
                PCWSTR(wide_desktop.as_ptr()),
                PCWSTR::null(),
                None,
                DESKTOP_CONTROL_FLAGS(0),
                0x01FF,
                Some(&security),
            )
        }
        .map_err(|error| format!("CreateDesktopW: {error}"))?;
        unsafe { SetThreadDesktop(owned.desktop) }.map_err(|error| error.to_string())?;
        // This fresh worker has not created threads. The environment is set
        // before any helper/provider spawn or STA creation.
        unsafe {
            std::env::set_var(ENV_EXPECTED_STATION, &name);
            std::env::set_var(ENV_EXPECTED_DESKTOP, desktop_name);
        }
        require_private_context()?;
        println!("private station={name} desktop={desktop_name}");
        Ok(owned)
    }
}

impl Drop for PrivateStation {
    fn drop(&mut self) {
        unsafe {
            let _ = SetProcessWindowStation(self.previous_station);
            let _ = SetThreadDesktop(self.previous_desktop);
            if !self.desktop.is_invalid() {
                let _ = CloseDesktop(self.desktop);
            }
            let _ = CloseWindowStation(self.station);
        }
    }
}

pub fn run_regress(isolated: bool, case: Option<&str>, worker: bool) -> Result<(), String> {
    if worker {
        let mut release = [0u8; 3];
        std::io::stdin()
            .read_exact(&mut release)
            .map_err(|error| error.to_string())?;
        if &release != b"GO\n" {
            return Err("worker requires its parent's containment handshake".to_string());
        }
        if case == Some(PUMP_CHECK_NAME) {
            if isolated {
                return Err("interactive pump cannot use --isolated-clipboard".to_string());
            }
            return pump_queued_busy_cancel();
        }
        if case == Some("timeout-worker") {
            let _context = attach_private_context()?;
            require_private_context()?;
            let _provider = spawn_provider(false, None)?;
            println!("descendant={}", _provider.child.id());
            std::io::stdout()
                .flush()
                .map_err(|error| error.to_string())?;
            loop {
                std::thread::park();
            }
        }
        if matches!(case, Some("provider-ready" | "provider-hang")) {
            return provider_entry(case == Some("provider-hang"));
        }
        let (_, check) = NATIVE_CHECKS
            .iter()
            .find(|(name, _)| Some(*name) == case)
            .ok_or_else(|| "unknown/missing isolated worker case".to_string())?;
        let _station = PrivateStation::create()?;
        clip::regression_hooks::enable_for_regression().map_err(|error| error.describe())?;
        return check();
    }
    if isolated {
        if case == Some(PUMP_CHECK_NAME) {
            return Err(format!(
                "{PUMP_CHECK_NAME} is interactive and non-clipboard; use regress --case {PUMP_CHECK_NAME} without --isolated-clipboard"
            ));
        }
        if !unsafe { windows::Win32::UI::Shell::IsUserAnAdmin() }.as_bool() {
            return Err(
                "isolated clipboard gate requires an elevated token to create a fresh named window station; no WinSta0 fallback"
                    .to_string(),
            );
        }
        if case.is_some_and(|case| !NATIVE_CHECKS.iter().any(|(name, _)| *name == case)) {
            return Err("unknown isolated case".to_string());
        }
        println!(
            "private clipboard checks only; full qualification also requires regress (interactive pump and broker checks)"
        );
        let exe = std::env::current_exe().map_err(|error| error.to_string())?;
        let mut failed = Vec::new();
        for (name, _) in NATIVE_CHECKS
            .iter()
            .filter(|(name, _)| case.is_none_or(|case| *name == case))
        {
            let mut command = Command::new(&exe);
            command.args(["regress", "--worker", "--case", name]);
            let result = RunningProcess::spawn(command, true).and_then(|mut process| {
                process.input(b"GO\n".to_vec())?;
                process.wait_success(WORKER_BUDGET)
            });
            report(name, result, &mut failed);
        }
        finish_checks(failed)
    } else {
        if case.is_some_and(|name| name != PUMP_CHECK_NAME) {
            return Err(format!(
                "private --case requires --isolated-clipboard; interactive pump uses regress --case {PUMP_CHECK_NAME}"
            ));
        }
        println!(
            "non-clipboard checks only; full qualification also requires regress --isolated-clipboard"
        );
        let mut failed = Vec::new();
        for (name, check) in [
            ("broker_three_restarts", broker_three_restarts as Check),
            ("broker_restart_exhaustion", broker_restart_exhaustion),
            ("broker_framing_eof_shutdown", broker_framing_eof_shutdown),
            (
                "helper_protocol_without_clipboard",
                helper_protocol_without_clipboard,
            ),
            (PUMP_CHECK_NAME, bounded_pump_check),
        ]
        .into_iter()
        .filter(|(name, _)| case.is_none_or(|case| *name == case))
        {
            report(name, check(), &mut failed);
        }
        finish_checks(failed)
    }
}

fn report(name: &str, result: Result<(), String>, failed: &mut Vec<String>) {
    match result {
        Ok(()) => println!("PASS {name}"),
        Err(error) => {
            eprintln!("FAIL {name}: {error}");
            failed.push(format!("{name}: {error}"));
        }
    }
}

fn finish_checks(failed: Vec<String>) -> Result<(), String> {
    if failed.is_empty() {
        Ok(())
    } else {
        Err(failed.join("\n"))
    }
}

/// Owned subprocess and bounded pipe pumps. A reader is joined only after its
/// kernel thread terminates; a deadline/error always terminates the child.
/// Descendants inherit this non-breakaway job. Workers cannot start fixtures
/// before the parent's GO handshake, so assignment has no spawn race.
struct ProcessJob(HANDLE);

impl ProcessJob {
    fn create() -> Result<Self, String> {
        let job = Self(
            unsafe { CreateJobObjectW(None, PCWSTR::null()) }.map_err(|error| error.to_string())?,
        );
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        unsafe {
            SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast::<c_void>(),
                std::mem::size_of_val(&limits) as u32,
            )
        }
        .map_err(|error| error.to_string())?;
        Ok(job)
    }
}

impl Drop for ProcessJob {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

struct RunningProcess {
    child: Child,
    job: ProcessJob,
    lines: mpsc::Receiver<Result<Option<String>, String>>,
    stderr: Arc<Mutex<Vec<u8>>>,
    threads: Vec<JoinHandle<()>>,
    log: String,
}

impl RunningProcess {
    fn spawn(mut command: Command, stdin: bool) -> Result<Self, String> {
        command
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(if stdin { Stdio::piped() } else { Stdio::null() })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let job = ProcessJob::create()?;
        let mut child = command.spawn().map_err(|error| error.to_string())?;
        if let Err(error) =
            unsafe { AssignProcessToJobObject(job.0, HANDLE(child.as_raw_handle())) }
        {
            let _ = child.kill();
            return Err(format!("fixture job assignment failed: {error}"));
        }
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "missing child stdout".to_string())?;
        let stderr_pipe = child
            .stderr
            .take()
            .ok_or_else(|| "missing child stderr".to_string())?;
        let (send, lines) = mpsc::sync_channel(8);
        let stdout_thread = std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                let mut bytes = Vec::new();
                let result = reader
                    .by_ref()
                    .take((LOG_CAP + 2) as u64)
                    .read_until(b'\n', &mut bytes);
                match result {
                    Ok(0) => {
                        let _ = send.send(Ok(None));
                        return;
                    }
                    Ok(_) if bytes.len() > LOG_CAP + 1 || bytes.last() != Some(&b'\n') => {
                        let _ = send.send(Err("oversize/unterminated fixture output".to_string()));
                        return;
                    }
                    Ok(_) => {
                        bytes.pop();
                        if bytes.last() == Some(&b'\r') {
                            bytes.pop();
                        }
                        let line = String::from_utf8(bytes).map_err(|error| error.to_string());
                        if send.send(line.map(Some)).is_err() {
                            return;
                        }
                    }
                    Err(error) => {
                        let _ = send.send(Err(error.to_string()));
                        return;
                    }
                }
            }
        });
        let stderr = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&stderr);
        let stderr_thread = std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let _ = stderr_pipe.take(LOG_CAP as u64).read_to_end(&mut bytes);
            *sink.lock().unwrap_or_else(|error| error.into_inner()) = bytes;
        });
        Ok(Self {
            child,
            job,
            lines,
            stderr,
            threads: vec![stdout_thread, stderr_thread],
            log: String::new(),
        })
    }

    fn input(&mut self, bytes: Vec<u8>) -> Result<(), String> {
        let mut stdin = self
            .child
            .stdin
            .take()
            .ok_or_else(|| "missing child stdin".to_string())?;
        self.threads.push(std::thread::spawn(move || {
            let _ = stdin.write_all(&bytes).and_then(|()| stdin.flush());
        }));
        Ok(())
    }

    fn line(&mut self) -> Result<String, String> {
        match self
            .lines
            .recv_timeout(RENDEZVOUS_BUDGET)
            .map_err(|error| error.to_string())??
        {
            Some(line) => Ok(line),
            None => {
                self.stop()?;
                let stderr = self
                    .stderr
                    .lock()
                    .unwrap_or_else(|error| error.into_inner());
                Err(format!(
                    "unexpected fixture EOF: {}",
                    String::from_utf8_lossy(&stderr)
                ))
            }
        }
    }

    fn drain(&mut self) -> Result<(), String> {
        while let Ok(line) = self.lines.try_recv() {
            if let Some(line) = line? {
                if self.log.len() + line.len() > LOG_CAP {
                    return Err("fixture log cap exceeded".to_string());
                }
                self.log.push_str(&line);
                self.log.push('\n');
            }
        }
        Ok(())
    }

    fn wait_success(&mut self, budget: Duration) -> Result<(), String> {
        let deadline = Instant::now() + budget;
        loop {
            self.drain()?;
            if let Some(status) = self.child.try_wait().map_err(|error| error.to_string())? {
                self.stop()?;
                let stderr = self
                    .stderr
                    .lock()
                    .unwrap_or_else(|error| error.into_inner());
                return if status.success() {
                    Ok(())
                } else {
                    Err(format!(
                        "exit={status}; stdout={}; stderr={}",
                        self.log,
                        String::from_utf8_lossy(&stderr)
                    ))
                };
            }
            if Instant::now() >= deadline {
                self.stop()?;
                return Err(format!("fixture exceeded {} ms", budget.as_millis()));
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn stop(&mut self) -> Result<(), String> {
        // Kill descendants even if the direct worker has already exited.
        unsafe { TerminateJobObject(self.job.0, 1) }.map_err(|error| error.to_string())?;
        let deadline = Instant::now() + CLEANUP_BUDGET;
        let cancel_at = Instant::now() + CLEANUP_BUDGET / 2;
        let mut io_error = None;
        loop {
            if let Err(error) = self.drain() {
                io_error.get_or_insert(error);
            }
            let exited = self
                .child
                .try_wait()
                .map_err(|error| error.to_string())?
                .is_some();
            if Instant::now() >= cancel_at {
                for thread in &self.threads {
                    if !thread.is_finished() {
                        let _ = unsafe { CancelSynchronousIo(HANDLE(thread.as_raw_handle())) };
                    }
                }
            }
            if exited && self.threads.iter().all(JoinHandle::is_finished) {
                for thread in self.threads.drain(..) {
                    thread
                        .join()
                        .map_err(|_| "fixture pipe worker panicked".to_string())?;
                }
                if let Err(error) = self.drain() {
                    io_error.get_or_insert(error);
                }
                return io_error.map_or(Ok(()), Err);
            }
            if Instant::now() >= deadline {
                return Err("fixture process/pipe cleanup did not complete".to_string());
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

impl Drop for RunningProcess {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

fn broker_config() -> Result<SidecarConfig, String> {
    Ok(SidecarConfig {
        exe: crate::scenario::sibling_exe(None, "stet-p0-native-uia")?,
        args: Vec::new(),
        first_response_budget_ms: crate::sidecar::FIRST_RESPONSE_BUDGET_MS,
    })
}

fn broker_three_restarts() -> Result<(), String> {
    let mut client = SidecarClient::start(broker_config()?).map_err(|error| error.describe())?;
    for cycle in 1..=3 {
        match client.call_simple("hang", Deadline::after(Duration::from_millis(100))) {
            Err(SidecarError::Timeout { .. }) => {}
            other => return Err(format!("expected timeout in cycle {cycle}, got {other:?}")),
        }
        if client.restarts_used() != cycle {
            return Err("restart accounting mismatch".to_string());
        }
        let frame = client
            .call_simple("ping", Deadline::after(Duration::from_millis(500)))
            .map_err(|error| error.describe())?;
        if !frame.ok {
            return Err("restarted broker rejected ping".to_string());
        }
    }
    client.shutdown();
    Ok(())
}

fn broker_restart_exhaustion() -> Result<(), String> {
    let mut client = SidecarClient::start(broker_config()?).map_err(|error| error.describe())?;
    for _ in 0..3 {
        if !matches!(
            client.call_simple("hang", Deadline::after(Duration::from_millis(100))),
            Err(SidecarError::Timeout { .. })
        ) {
            return Err("missing pre-exhaustion timeout".to_string());
        }
    }
    if !matches!(
        client.call_simple("hang", Deadline::after(Duration::from_millis(100))),
        Err(SidecarError::HungBroker { restarts: 3 })
    ) {
        return Err("missing exhaustion refusal".to_string());
    }
    if !matches!(
        client.call_simple("ping", Deadline::after(Duration::from_millis(100))),
        Err(SidecarError::HungBroker { .. })
    ) {
        return Err("exhausted broker restarted again".to_string());
    }
    Ok(())
}

fn broker_framing_eof_shutdown() -> Result<(), String> {
    let mut command = Command::new(broker_config()?.exe);
    let mut process = RunningProcess::spawn(command, true)?;
    let mut input = b"{\"id\":1,\"op\":\"ping\"}\n".to_vec();
    input.extend(std::iter::repeat_n(
        b'x',
        crate::sidecar::MAX_LINE_BYTES + 1,
    ));
    input.extend_from_slice(b"\n{invalid}\n{\"id\":2,\"op\":\"ping\"}\n");
    process.input(input)?;
    for (id, error) in [
        (Some(1), None),
        (None, Some("E_OVERSIZE_LINE")),
        (None, Some("E_BAD_REQUEST")),
        (Some(2), None),
    ] {
        let frame = json::parse(&process.line()?).map_err(|error| error.to_string())?;
        if frame.get("id").and_then(Json::as_i64) != id
            || frame.get("error").and_then(Json::as_str) != error
            || frame.get("ok").and_then(Json::as_bool) != Some(error.is_none())
        {
            return Err(format!("unexpected actual broker frame: {frame}"));
        }
    }
    process.wait_success(RENDEZVOUS_BUDGET)?;
    command = Command::new(broker_config()?.exe);
    let mut process = RunningProcess::spawn(command, true)?;
    process.input(b"{\"id\":3,\"op\":\"shutdown\"}\n".to_vec())?;
    let frame = json::parse(&process.line()?).map_err(|error| error.to_string())?;
    if frame.get("id").and_then(Json::as_i64) != Some(3)
        || frame.get("ok").and_then(Json::as_bool) != Some(true)
    {
        return Err("shutdown was not acknowledged".to_string());
    }
    process.wait_success(RENDEZVOUS_BUDGET)
}

fn helper_protocol_without_clipboard() -> Result<(), String> {
    let mut command = Command::new(std::env::current_exe().map_err(|error| error.to_string())?);
    command.arg("clip-materialize");
    let mut process = RunningProcess::spawn(command, true)?;
    // Unknown operations exercise the real pipe/parser without clipboard reads.
    process.input(b"{\"id\":7,\"op\":\"invalid\"}\n".to_vec())?;
    let frame = json::parse(&process.line()?).map_err(|error| error.to_string())?;
    if frame.get("ok").and_then(Json::as_bool) != Some(false)
        || frame.get("error").and_then(Json::as_str) != Some("protocol")
    {
        return Err("helper accepted an unknown operation".to_string());
    }
    process.wait_success(RENDEZVOUS_BUDGET)
}

fn snapshot() -> Result<Arc<Snapshot>, String> {
    clip::live_snapshot()
        .map(Arc::new)
        .map_err(|error| error.describe())
}
fn seed() -> Result<Arc<Snapshot>, String> {
    clip::live_seed(SeedMode::SupportedSet).map_err(|error| error.describe())?;
    snapshot()
}

fn same_blobs(before: &Arc<Snapshot>, after: &Arc<Snapshot>) -> Result<(), String> {
    let mut left: Vec<_> = before.blobs.iter().collect();
    let mut right: Vec<_> = after.blobs.iter().collect();
    left.sort_unstable_by_key(|blob| blob.format);
    right.sort_unstable_by_key(|blob| blob.format);
    if before.empty != after.empty
        || left.len() != right.len()
        || left
            .iter()
            .zip(&right)
            .any(|(a, b)| a.format != b.format || a.name != b.name || a.bytes != b.bytes)
    {
        let describe = |blobs: &[&clip::FormatBlob]| {
            blobs
                .iter()
                .map(|blob| {
                    format!(
                        "{}:{}:{}:{}",
                        blob.format,
                        blob.name,
                        blob.bytes.len(),
                        blob.sha256_hex()
                    )
                })
                .collect::<Vec<_>>()
                .join(", ")
        };
        return Err(format!(
            "clipboard format IDs/names/bytes changed: before=[{}]; after=[{}]",
            describe(&left),
            describe(&right)
        ));
    }
    Ok(())
}

fn expect_restore(decision: RestoreDecision) -> Result<(), String> {
    if decision == RestoreDecision::Restore {
        Ok(())
    } else {
        Err(format!("expected restore, got {decision:?}"))
    }
}

fn empty_rich_roundtrip() -> Result<(), String> {
    let empty = snapshot()?;
    if !empty.empty || !empty.blobs.is_empty() {
        return Err("fresh station clipboard was not empty".to_string());
    }
    let publication =
        clip::live_publish_text("EMPTY ROUNDTRIP").map_err(|error| error.describe())?;
    expect_restore(clip::live_restore(&empty, &publication).map_err(|error| error.describe())?)?;
    same_blobs(&empty, &snapshot()?)?;
    let original = seed()?;
    let publication =
        clip::live_publish_text("RICH ROUNDTRIP").map_err(|error| error.describe())?;
    expect_restore(clip::live_restore(&original, &publication).map_err(|error| error.describe())?)?;
    same_blobs(&original, &snapshot()?)
}

fn unsupported_private_oversize() -> Result<(), String> {
    for mode in [SeedMode::PrivateUnsupported, SeedMode::Oversize] {
        clip::live_seed(mode).map_err(|error| error.describe())?;
        let before = clip::sequence_now();
        match (mode, clip::live_snapshot()) {
            (SeedMode::PrivateUnsupported, Err(ClipError::UnsupportedFormat { .. }))
            | (SeedMode::Oversize, Err(ClipError::SnapshotTooLarge { .. })) => {}
            (_, result) => return Err(format!("wrong refusal: {result:?}")),
        }
        if clip::sequence_now() != before {
            return Err("refusal mutated clipboard sequence".to_string());
        }
    }
    Ok(())
}

fn prealloc_failure() -> Result<(), String> {
    let original = seed()?;
    for format in ["CF_UNICODETEXT", clip::MARKER_FORMAT_NAME] {
        let scope =
            clip::regression_hooks::set_faults(format, "").map_err(|error| error.describe())?;
        if clip::live_publish_text("MUST NOT PUBLISH").is_ok() {
            return Err("allocation fault was ignored".to_string());
        }
        drop(scope);
        let after = snapshot()?;
        if after.seq != original.seq {
            return Err("preallocation failure changed sequence".to_string());
        }
        same_blobs(&original, &after)?;
    }
    Ok(())
}

fn recoverable_rollback() -> Result<(), String> {
    let original = seed()?;
    let scope = clip::regression_hooks::set_faults("", clip::MARKER_FORMAT_NAME)
        .map_err(|error| error.describe())?;
    if !matches!(
        clip::live_publish_text("PARTIAL PUBLICATION"),
        Err(ClipError::PartialPublication { .. })
    ) {
        return Err("failed publication was not reported".to_string());
    }
    drop(scope);
    same_blobs(&original, &snapshot()?)
}

fn persistent_restoration_failure() -> Result<(), String> {
    let original = seed()?;
    let publication =
        clip::live_publish_text("RESTORE WILL FAIL").map_err(|error| error.describe())?;
    let scope = clip::regression_hooks::set_faults("", "CF_UNICODETEXT")
        .map_err(|error| error.describe())?;
    let error_snapshot = match clip::live_restore(&original, &publication) {
        Err(ClipError::RestoreFailed {
            missing, snapshot, ..
        }) if !missing.is_empty() => snapshot,
        result => return Err(format!("persistent failure was not honest: {result:?}")),
    };
    drop(scope);
    same_blobs(&original, &error_snapshot)?;
    if clip::live_publish_text("MUST NOT REPLACE RECOVERY").is_ok() {
        return Err("unresolved recovery did not block a new publication".to_string());
    }
    let retained = clip::take_retained_recovery()
        .ok_or_else(|| "original recovery was dropped".to_string())?;
    same_blobs(&original, &retained)?;
    if !Arc::ptr_eq(&retained, &error_snapshot) {
        return Err("recovery copied or replaced original snapshot".to_string());
    }
    Ok(())
}

fn competing_publication() -> Result<(), String> {
    let original = snapshot()?;
    let first = clip::live_publish_text("FIRST").map_err(|error| error.describe())?;
    let first_snapshot = snapshot()?;
    let second = clip::live_publish_text("SECOND NEW COPY").map_err(|error| error.describe())?;
    let newer = snapshot()?;
    if clip::live_restore(&original, &first).map_err(|error| error.describe())?
        != RestoreDecision::SkipNewerCopy
    {
        return Err("older publication overwrote newer copy".to_string());
    }
    let after = snapshot()?;
    if after.seq != newer.seq {
        return Err("competing copy sequence changed".to_string());
    }
    same_blobs(&newer, &after)?;
    let text = after
        .blobs
        .iter()
        .find(|blob| blob.format == u32::from(CF_UNICODETEXT.0))
        .ok_or_else(|| "competitor Unicode representation disappeared".to_string())?;
    let expected: Vec<u8> = "SECOND NEW COPY"
        .encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect();
    if text.bytes != expected {
        return Err("competitor text was not preserved".to_string());
    }
    expect_restore(
        clip::live_restore(&first_snapshot, &second).map_err(|error| error.describe())?,
    )?;
    let restored = snapshot()?;
    if restored
        .blobs
        .iter()
        .any(|blob| clip::is_probe_marker_name(&blob.name))
    {
        return Err("restore reissued an obsolete publication marker".to_string());
    }
    // Restore every original representation, but never another publication's
    // authorization marker. Keep the competing-copy comparison above strict.
    let mut expected: Vec<_> = first_snapshot
        .blobs
        .iter()
        .filter(|blob| !clip::is_probe_marker_name(&blob.name))
        .collect();
    let mut actual: Vec<_> = restored.blobs.iter().collect();
    expected.sort_unstable_by_key(|blob| blob.format);
    actual.sort_unstable_by_key(|blob| blob.format);
    if first_snapshot.empty != restored.empty || expected != actual {
        return Err("second publication did not restore its original representations".to_string());
    }
    Ok(())
}

struct Event(HANDLE);
impl Event {
    fn new(name: PCWSTR) -> Result<Self, String> {
        unsafe { CreateEventW(None, true, false, name) }
            .map(Self)
            .map_err(|error| error.to_string())
    }
    fn signal(&self) -> Result<(), String> {
        unsafe { SetEvent(self.0) }.map_err(|error| error.to_string())
    }
    fn wait(&self) -> Result<(), String> {
        if unsafe { WaitForSingleObject(self.0, RENDEZVOUS_BUDGET.as_millis() as u32) }
            == WAIT_OBJECT_0
        {
            Ok(())
        } else {
            Err("native rendezvous did not enter".to_string())
        }
    }
}
impl Drop for Event {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn copy_after_snapshot() -> Result<(), String> {
    seed()?;
    let entered = Event::new(PCWSTR::null())?;
    let release = Event::new(PCWSTR::null())?;
    let scope = clip::regression_hooks::set_gate(
        clip::regression_hooks::GATE_AFTER_SNAPSHOT,
        entered.0,
        release.0,
    )
    .map_err(|error| error.describe())?;
    let task = std::thread::spawn(|| PasteSession::begin("STALE CAPTURE"));
    entered.wait()?;
    let newer = seed()?;
    release.signal()?;
    while !task.is_finished() {
        std::thread::yield_now();
    }
    match task
        .join()
        .map_err(|_| "publication thread panicked".to_string())?
    {
        Err(ClipError::ClipboardChanged) => {}
        _ => return Err("copy after snapshot did not refuse publication".to_string()),
    }
    drop(scope);
    let after = snapshot()?;
    if after.seq != newer.seq {
        return Err("new copy was overwritten before publication".to_string());
    }
    same_blobs(&newer, &after)
}

fn copy_after_publication_close() -> Result<(), String> {
    seed()?;
    let entered = Event::new(PCWSTR::null())?;
    let release = Event::new(PCWSTR::null())?;
    let scope = clip::regression_hooks::set_gate(
        clip::regression_hooks::GATE_AFTER_PUBLICATION_CLOSE,
        entered.0,
        release.0,
    )
    .map_err(|error| error.describe())?;
    let task = std::thread::spawn(|| clip::live_publish_text("DO NOT ADOPT NEW COPY"));
    entered.wait()?;
    let newer = seed()?;
    release.signal()?;
    match task
        .join()
        .map_err(|_| "publication thread panicked".to_string())?
    {
        Err(ClipError::ClipboardChanged) => {}
        result => {
            return Err(format!(
                "publication adopted an intervening copy: {result:?}"
            ));
        }
    }
    drop(scope);
    let after = snapshot()?;
    if after.seq != newer.seq {
        return Err("publication seal changed the newer copy sequence".to_string());
    }
    same_blobs(&newer, &after)
}

fn copy_before_restore() -> Result<(), String> {
    let original = seed()?;
    let publication =
        clip::live_publish_text("OLD PUBLICATION").map_err(|error| error.describe())?;
    let entered = Event::new(PCWSTR::null())?;
    let release = Event::new(PCWSTR::null())?;
    let scope = clip::regression_hooks::set_gate(
        clip::regression_hooks::GATE_BEFORE_RESTORE,
        entered.0,
        release.0,
    )
    .map_err(|error| error.describe())?;
    let task = std::thread::spawn(move || clip::live_restore(&original, &publication));
    entered.wait()?;
    let newer = seed()?;
    release.signal()?;
    while !task.is_finished() {
        std::thread::yield_now();
    }
    if task
        .join()
        .map_err(|_| "restore thread panicked".to_string())?
        .map_err(|error| error.describe())?
        != RestoreDecision::SkipNewerCopy
    {
        return Err("restore overwrote intervening copy".to_string());
    }
    drop(scope);
    let after = snapshot()?;
    if after.seq != newer.seq {
        return Err("new copy sequence changed during restore".to_string());
    }
    same_blobs(&newer, &after)
}

fn materialization_receipt_honesty() -> Result<(), String> {
    let original = seed()?;
    let mut early = PasteSession::begin("EARLY READ").map_err(|error| error.describe())?;
    snapshot()?;
    early.mark_injected();
    early.mark_chord_failed();
    let result = early.finish().map_err(|error| error.describe())?;
    if result.receipt {
        return Err("pre-admission render counted as receipt".to_string());
    }
    same_blobs(&original, &snapshot()?)?;
    let mut eligible = PasteSession::begin("ELIGIBLE READ").map_err(|error| error.describe())?;
    if eligible
        .commit_injection(|| true, || 4)
        .map_err(|error| error.describe())?
        != Some(4)
    {
        return Err("fixture admission failed".to_string());
    }
    snapshot()?;
    let result = eligible.finish().map_err(|error| error.describe())?;
    if !result.receipt {
        return Err("successful post-admission Unicode render not counted".to_string());
    }
    same_blobs(&original, &snapshot()?)?;
    let mut failed = PasteSession::begin("FAILED RENDER").map_err(|error| error.describe())?;
    failed
        .commit_injection(|| true, || 4)
        .map_err(|error| error.describe())?;
    let scope = clip::regression_hooks::set_faults("", "CF_UNICODETEXT")
        .map_err(|error| error.describe())?;
    if clip::live_snapshot().is_ok() {
        return Err("failed render returned a snapshot".to_string());
    }
    drop(scope);
    failed.mark_chord_failed();
    if failed.finish().map_err(|error| error.describe())?.receipt {
        return Err("failed render counted as receipt".to_string());
    }
    same_blobs(&original, &snapshot()?)
}

fn settlement_caps() -> Result<(), String> {
    let original = seed()?;
    for inserted in 0..=4 {
        let mut session =
            PasteSession::begin("NO KEYBOARD INPUT").map_err(|error| error.describe())?;
        session
            .commit_injection(|| true, || inserted)
            .map_err(|error| error.describe())?;
        // Force the exact publication cap without sleeping to generate a race.
        clip::regression_hooks::expire_session(&session).map_err(|error| error.describe())?;
        let result = session.finish().map_err(|error| error.describe())?;
        if result.receipt {
            return Err("no-read/partial fixture fabricated receipt".to_string());
        }
        expect_restore(result.restore)?;
        same_blobs(&original, &snapshot()?)?;
        let expected = crate::inject::resolution_for_insertion(4, inserted);
        if inserted == 0 && !matches!(expected, Some(crate::state::Resolution::Failed(_)))
            || inserted > 0
                && inserted < 4
                && !matches!(
                    expected,
                    Some(crate::state::Resolution::Uncertain(
                        crate::state::UncertainReason::PartialInput
                    ))
                )
        {
            return Err("incorrect partial input accounting".to_string());
        }
    }
    let mut cancelled = PasteSession::begin("CANCELLED").map_err(|error| error.describe())?;
    let mut sent = false;
    if cancelled
        .commit_injection(
            || false,
            || {
                sent = true;
                4
            },
        )
        .map_err(|error| error.describe())?
        .is_some()
        || sent
    {
        return Err("cancelled admission sent input".to_string());
    }
    cancelled.finish().map_err(|error| error.describe())?;
    same_blobs(&original, &snapshot()?)
}

fn expired_session() -> Result<(), String> {
    let original = seed()?;
    let mut session = PasteSession::begin("EXPIRED").map_err(|error| error.describe())?;
    clip::regression_hooks::expire_session(&session).map_err(|error| error.describe())?;
    let mut admitted = false;
    let mut sent = false;
    if !matches!(
        session.commit_injection(
            || {
                admitted = true;
                true
            },
            || {
                sent = true;
                4
            }
        ),
        Err(ClipError::ClipboardChanged)
    ) || admitted
        || sent
    {
        return Err("expired publication admitted input".to_string());
    }
    session.finish().map_err(|error| error.describe())?;
    same_blobs(&original, &snapshot()?)
}

fn bounded_pump_check() -> Result<(), String> {
    require_interactive_context()?;
    println!(
        "interactive pump briefly registers F9 (Ctrl+Alt+F8 fallback), Shift+F9 and F10; no input or clipboard access; close active Stet listeners or conflicting bindings or this required check fails"
    );
    let exe = std::env::current_exe().map_err(|error| error.to_string())?;
    let mut command = Command::new(exe);
    command.args(["regress", "--worker", "--case", PUMP_CHECK_NAME]);
    let mut process = RunningProcess::spawn(command, true)?;
    process.input(b"GO\n".to_vec())?;
    process.wait_success(WORKER_BUDGET)?;
    print!("{}", process.log);
    Ok(())
}

// Registration and queue handling are real; messages are posted directly to
// the registered pump thread. This worker has no clipboard or input path.
fn pump_queued_busy_cancel() -> Result<(), String> {
    require_interactive_context()?;
    let pump = hotkey::start();
    println!(
        "interactive hotkey registration: {}",
        pump.status.describe()
    );
    if pump.thread_id == 0
        || [
            BindingRole::Capture,
            BindingRole::Repeat,
            BindingRole::Cancel,
        ]
        .into_iter()
        .any(|role| {
            pump.status
                .role(role)
                .is_none_or(|binding| !binding.is_active())
        })
    {
        return Err(format!(
            "required hotkey registration unavailable; close conflicting listeners/bindings and rerun: {}",
            pump.status.describe()
        ));
    }
    for id in [
        hotkey::ID_CAPTURE,
        hotkey::ID_REPEAT,
        hotkey::ID_CAPTURE,
        hotkey::ID_CANCEL,
    ] {
        unsafe { PostThreadMessageW(pump.thread_id, WM_HOTKEY, WPARAM(id as usize), LPARAM(0)) }
            .map_err(|error| error.to_string())?;
    }
    // A FIFO ping confirms all four messages reached the real message pump
    // before any activation is consumed; Busy/cancel must already be fixed.
    pump.request_tick();
    let queued = pump
        .ticks
        .recv_timeout(RENDEZVOUS_BUDGET)
        .map_err(|error| error.to_string())?;
    if queued.queue_depth != 4 || pump.queue_depth() != 4 {
        return Err(format!(
            "pump did not retain exactly four queued activations: ping={} current={}",
            queued.queue_depth,
            pump.queue_depth()
        ));
    }
    if !pump.control.is_cancelled() || pump.control.claim_injection() {
        return Err("queued cancellation lost the commit boundary".to_string());
    }
    for (role, expected) in [
        (BindingRole::Capture, Admission::Run),
        (BindingRole::Repeat, Admission::Busy),
        (BindingRole::Capture, Admission::Busy),
        (BindingRole::Cancel, Admission::Cancelled),
    ] {
        let actual = pump
            .receiver
            .recv_timeout(RENDEZVOUS_BUDGET)
            .map_err(|error| error.to_string())?;
        if actual.role != role || actual.admission != expected {
            return Err(format!(
                "pump expected {role:?}/{expected:?}, got {:?}/{:?}",
                actual.role, actual.admission
            ));
        }
        pump.activation_consumed();
    }
    pump.request_tick();
    let drained = pump
        .ticks
        .recv_timeout(RENDEZVOUS_BUDGET)
        .map_err(|error| error.to_string())?;
    if drained.queue_depth != 0 || pump.queue_depth() != 0 {
        return Err("pump retained unexpected queued activations".to_string());
    }
    match pump.receiver.try_recv() {
        Err(mpsc::TryRecvError::Empty) => Ok(()),
        other => Err(format!(
            "unexpected activation/channel after queue drain: {other:?}"
        )),
    }
}

static PROVIDER_HANG: AtomicBool = AtomicBool::new(false);
static PROVIDER_ENTERED: AtomicIsize = AtomicIsize::new(0);
const PROVIDER_TEXT: &str = "NATIVE DELAYED PROVIDER";

unsafe extern "system" fn provider_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_RENDERFORMAT && wparam.0 == usize::from(CF_UNICODETEXT.0) {
        if PROVIDER_HANG.load(Ordering::SeqCst) {
            let event = HANDLE(PROVIDER_ENTERED.load(Ordering::SeqCst) as *mut c_void);
            if !event.is_invalid() {
                let _ = unsafe { SetEvent(event) };
            }
            // Only this owned fixture blocks. Parent terminates it; no global
            // or owner application is killed by the production helper.
            loop {
                std::thread::park();
            }
        }
        let units: Vec<u16> = PROVIDER_TEXT.encode_utf16().chain([0]).collect();
        if let Ok(memory) = unsafe { GlobalAlloc(GMEM_MOVEABLE, units.len() * 2) } {
            let pointer = unsafe { GlobalLock(memory) };
            if !pointer.is_null() {
                unsafe {
                    std::ptr::copy_nonoverlapping(
                        units.as_ptr(),
                        pointer.cast::<u16>(),
                        units.len(),
                    )
                };
                let _ = unsafe { GlobalUnlock(memory) };
                if unsafe { SetClipboardData(u32::from(CF_UNICODETEXT.0), Some(HANDLE(memory.0))) }
                    .is_ok()
                {
                    return LRESULT(0);
                }
            }
            let _ = unsafe { GlobalFree(Some(HGLOBAL(memory.0))) };
        }
        return LRESULT(0);
    }
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}

fn provider_entry(hang: bool) -> Result<(), String> {
    let _context = attach_private_context()?;
    require_private_context()?;
    PROVIDER_HANG.store(hang, Ordering::SeqCst);
    let entered = if hang {
        let name = std::env::var(ENV_PROVIDER_ENTERED).map_err(|error| error.to_string())?;
        let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
        let handle = unsafe { OpenEventW(EVENT_MODIFY_STATE, false, PCWSTR(wide.as_ptr())) }
            .map_err(|error| error.to_string())?;
        PROVIDER_ENTERED.store(handle.0 as isize, Ordering::SeqCst);
        Some(Event(handle))
    } else {
        None
    };
    let class = WNDCLASSW {
        lpfnWndProc: Some(provider_proc),
        lpszClassName: w!("StetP0RegressionProvider"),
        ..Default::default()
    };
    if unsafe { RegisterClassW(&class) } == 0 {
        return Err("provider class registration failed".to_string());
    }
    let hwnd = unsafe {
        CreateWindowExW(
            Default::default(),
            class.lpszClassName,
            w!(""),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            None,
            None,
        )
    }
    .map_err(|error| error.to_string())?;
    unsafe {
        OpenClipboard(Some(hwnd)).map_err(|error| error.to_string())?;
        let result = EmptyClipboard();
        if result.is_ok() {
            SetLastError(WIN32_ERROR(0));
            let _ = SetClipboardData(u32::from(CF_UNICODETEXT.0), None);
        }
        let error = GetLastError();
        let _ = CloseClipboard();
        result.map_err(|error| error.to_string())?;
        if error.0 != 0 || IsClipboardFormatAvailable(u32::from(CF_UNICODETEXT.0)).is_err() {
            return Err(format!("provider delayed promise failed: {}", error.0));
        }
    }
    println!("provider-ready");
    std::io::stdout()
        .flush()
        .map_err(|error| error.to_string())?;
    let mut message = MSG::default();
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
        let _ = unsafe { TranslateMessage(&message) };
        unsafe { DispatchMessageW(&message) };
    }
    drop(entered);
    Ok(())
}

fn spawn_provider(hang: bool, event: Option<&str>) -> Result<RunningProcess, String> {
    let mut command = Command::new(std::env::current_exe().map_err(|error| error.to_string())?);
    command.args([
        "regress",
        "--worker",
        "--case",
        if hang {
            "provider-hang"
        } else {
            "provider-ready"
        },
    ]);
    if let Some(event) = event {
        command.env(ENV_PROVIDER_ENTERED, event);
    }
    let mut process = RunningProcess::spawn(command, true)?;
    process.input(b"GO\n".to_vec())?;
    if process.line()? != "provider-ready" {
        return Err("provider did not become ready in inherited private context".to_string());
    }
    Ok(process)
}

fn runner_timeout_cleanup() -> Result<(), String> {
    let mut command = Command::new(std::env::current_exe().map_err(|error| error.to_string())?);
    command.args(["regress", "--worker", "--case", "timeout-worker"]);
    let mut process = RunningProcess::spawn(command, true)?;
    process.input(b"GO\n".to_vec())?;
    let pid: u32 = process
        .line()?
        .strip_prefix("descendant=")
        .ok_or_else(|| "missing timeout descendant PID".to_string())?
        .parse()
        .map_err(|error: std::num::ParseIntError| error.to_string())?;
    match process.wait_success(Duration::from_millis(100)) {
        Err(error) if error == "fixture exceeded 100 ms" => {}
        other => {
            return Err(format!(
                "timeout fixture did not time out cleanly: {other:?}"
            ));
        }
    }
    require_process_exit(pid)
}

fn delayed_provider() -> Result<(), String> {
    let mut provider = spawn_provider(false, None)?;
    let captured = snapshot()?;
    let expected: Vec<u8> = PROVIDER_TEXT
        .encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect();
    let unicode = captured
        .blobs
        .iter()
        .find(|blob| blob.format == u32::from(CF_UNICODETEXT.0))
        .ok_or_else(|| "responsive delayed Unicode format missing".to_string())?;
    if unicode.bytes != expected {
        return Err("responsive provider bytes mismatched".to_string());
    }
    provider.stop()
}

fn hung_provider() -> Result<(), String> {
    let name = format!("Local\\StetP0ProviderEntered_{}", std::process::id());
    let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
    let entered = Event::new(PCWSTR(wide.as_ptr()))?;
    let mut provider = spawn_provider(true, Some(&name))?;
    let before = unsafe { GetClipboardSequenceNumber() };
    let task = std::thread::spawn(clip::live_snapshot);
    entered.wait()?;
    while !task.is_finished() {
        std::thread::yield_now();
    }
    if !matches!(
        task.join()
            .map_err(|_| "snapshot thread panicked".to_string())?,
        Err(ClipError::MaterializationTimeout { .. })
    ) {
        return Err("hung provider did not time out".to_string());
    }
    if unsafe { GetClipboardSequenceNumber() } != before {
        return Err("timeout mutated delayed clipboard".to_string());
    }
    let pid = clip::regression_hooks::last_helper_pid()
        .ok_or_else(|| "helper PID not observed".to_string())?;
    require_process_exit(pid)?;
    provider.stop()
}

fn require_process_exit(pid: u32) -> Result<(), String> {
    match unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) } {
        Ok(handle) => {
            let exited = unsafe { WaitForSingleObject(handle, 0) };
            let _ = unsafe { CloseHandle(handle) };
            if exited != WAIT_OBJECT_0 {
                return Err(format!("owned child {pid} is still running"));
            }
        }
        Err(_) if unsafe { GetLastError() }.0 == 87 => {}
        Err(error) => return Err(format!("cannot prove child {pid} exit: {error}")),
    }
    Ok(())
}
