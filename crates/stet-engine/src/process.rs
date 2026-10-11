//! Suspended startup + kill-on-close job follows V1 stet-win32/launcher.rs.
//! Uses Microsoft bindings, no inherited handles or public IPC endpoint.
use crate::EngineError;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows_sys::Win32::System::JobObjects::*;
use windows_sys::Win32::System::Threading::*;

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
pub struct OwnedProcess {
    job: Handle,
    process: Handle,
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

impl OwnedProcess {
    pub fn spawn(executable: &Path, args: &[String], secret: &str) -> Result<Self, EngineError> {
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
        env.push(("LLAMA_API_KEY".into(), secret.into()));
        env.sort_by_key(|(key, _)| key.to_ascii_uppercase());
        let mut environment = Vec::new();
        for (key, value) in env {
            environment.extend(format!("{key}={value}").encode_utf16());
            environment.push(0);
        }
        environment.push(0);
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
            let mut startup: STARTUPINFOW = std::mem::zeroed();
            startup.cb = std::mem::size_of_val(&startup) as u32;
            let mut info: PROCESS_INFORMATION = std::mem::zeroed();
            if CreateProcessW(
                exe.as_ptr(),
                line.as_mut_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                0,
                CREATE_SUSPENDED | CREATE_NO_WINDOW | CREATE_UNICODE_ENVIRONMENT,
                environment.as_ptr() as _,
                std::ptr::null(),
                &startup,
                &mut info,
            ) == 0
            {
                return Err(EngineError::Spawn);
            }
            let process = Handle(info.hProcess);
            let thread = Handle(info.hThread);
            if AssignProcessToJobObject(job.0, process.0) == 0 {
                TerminateProcess(process.0, 1);
                WaitForSingleObject(process.0, 1000);
                return Err(EngineError::Spawn);
            }
            let result = Self { job, process };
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
}
impl Drop for OwnedProcess {
    fn drop(&mut self) {
        unsafe {
            TerminateJobObject(self.job.0, 0);
            WaitForSingleObject(self.process.0, 1000);
        }
    }
}
