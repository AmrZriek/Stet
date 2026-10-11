//! Shared private pipe launcher: bounded handles, suspended containment, owned cleanup.
use crate::sidecar::{SidecarError, build_command_line};
use std::path::Path;
use windows::Win32::Foundation::{
    CloseHandle, HANDLE, HANDLE_FLAG_INHERIT, HANDLE_FLAGS, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows::Win32::Security::SECURITY_ATTRIBUTES;
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject,
};
use windows::Win32::System::Pipes::CreatePipe;
use windows::Win32::System::Threading::{
    CREATE_NO_WINDOW, CREATE_SUSPENDED, CreateProcessW, DeleteProcThreadAttributeList,
    EXTENDED_STARTUPINFO_PRESENT, InitializeProcThreadAttributeList, LPPROC_THREAD_ATTRIBUTE_LIST,
    PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROCESS_INFORMATION, ResumeThread, STARTF_USESTDHANDLES,
    STARTUPINFOEXW, STARTUPINFOW, TerminateProcess, UpdateProcThreadAttribute, WaitForSingleObject,
};
use windows::core::{PCWSTR, PWSTR};

/// Aligned attribute storage remains live through CreateProcessW. Only the
/// explicitly listed child pipe ends may cross the process boundary.
struct HandleList {
    _storage: Vec<usize>,
    list: LPPROC_THREAD_ATTRIBUTE_LIST,
}
impl HandleList {
    fn new(handles: &[HANDLE]) -> Result<Self, SidecarError> {
        let mut bytes = 0;
        unsafe {
            let _ = InitializeProcThreadAttributeList(None, 1, None, &mut bytes);
        }
        if bytes == 0 {
            return Err(SidecarError::Spawn(
                "attribute list size unavailable".into(),
            ));
        }
        let mut storage = vec![0usize; bytes.div_ceil(std::mem::size_of::<usize>())];
        let list = LPPROC_THREAD_ATTRIBUTE_LIST(storage.as_mut_ptr().cast());
        unsafe { InitializeProcThreadAttributeList(Some(list), 1, None, &mut bytes) }
            .map_err(|e| SidecarError::Spawn(format!("InitializeProcThreadAttributeList: {e}")))?;
        let attributes = Self {
            _storage: storage,
            list,
        };
        unsafe {
            UpdateProcThreadAttribute(
                list,
                0,
                PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
                Some(handles.as_ptr().cast()),
                std::mem::size_of_val(handles),
                None,
                None,
            )
        }
        .map_err(|e| SidecarError::Spawn(format!("UpdateProcThreadAttribute(handle list): {e}")))?;
        Ok(attributes)
    }
}
impl Drop for HandleList {
    fn drop(&mut self) {
        unsafe {
            DeleteProcThreadAttributeList(self.list);
        }
    }
}

/// Owned Win32 handle that closes itself.
pub(crate) struct OwnedHandle(pub(crate) HANDLE);

// Owned kernel process/pipe/job handles are thread independent. Moving this
// wrapper transfers its sole closing responsibility; access is serialized by
// the host's NativeSession mutex. No COM interface crosses this boundary.
unsafe impl Send for OwnedHandle {}

impl OwnedHandle {
    pub(crate) fn into_std_file(self) -> std::fs::File {
        use std::os::windows::io::FromRawHandle;
        let raw = self.0.0;
        std::mem::forget(self);
        unsafe { std::fs::File::from_raw_handle(raw) }
    }
}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
}

/// Create an anonymous pipe, returning `(read, write)` with the child ends
/// inheritable exactly as `CreatePipe` documents.
pub(crate) fn anonymous_pipe() -> Result<(OwnedHandle, OwnedHandle), SidecarError> {
    let mut read = HANDLE::default();
    let mut write = HANDLE::default();
    let attributes = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: std::ptr::null_mut(),
        // The child must inherit its ends; the parent ends are detached
        // below so `bInheritHandles = TRUE` does not leak them onward.
        bInheritHandle: true.into(),
    };
    unsafe { CreatePipe(&mut read, &mut write, Some(&attributes), 0) }
        .map_err(|err| SidecarError::Spawn(format!("CreatePipe failed: {err}")))?;
    Ok((OwnedHandle(read), OwnedHandle(write)))
}

fn detach_from_inheritance(handle: HANDLE) -> Result<(), SidecarError> {
    unsafe {
        windows::Win32::Foundation::SetHandleInformation(
            handle,
            HANDLE_FLAG_INHERIT.0,
            HANDLE_FLAGS(0),
        )
    }
    .map_err(|err| SidecarError::Spawn(format!("SetHandleInformation failed: {err}")))
}

/// A live sidecar process plus its stdin pipe.
pub(crate) struct Child {
    pub(crate) process: OwnedHandle,
    _job: OwnedHandle,
    pub(crate) stdin: Option<std::fs::File>,
    pid: u32,
}

impl Child {
    /// Spawn the child and hand back its stdout/stderr pipes for the reader
    /// threads to own.
    pub(crate) fn spawn(
        exe: &Path,
        args: &[String],
    ) -> Result<(Child, std::fs::File, std::fs::File), SidecarError> {
        // `anonymous_pipe` returns `(read, write)`. The child *reads* stdin,
        // so the parent keeps the write end; the child *writes* stdout and
        // stderr, so the parent keeps the read end. Reversing any of these
        // hands a handle the wrong access and every transfer fails with
        // ERROR_ACCESS_DENIED.
        let (child_stdin_read, parent_stdin_write) = anonymous_pipe()?;
        let (parent_stdout_read, child_stdout_write) = anonymous_pipe()?;
        let (parent_stderr_read, child_stderr_write) = anonymous_pipe()?;

        // Parent ends must not be inherited by the child; the child ends
        // must be, for `STARTF_USESTDHANDLES` to connect them.
        detach_from_inheritance(parent_stdin_write.0)?;
        detach_from_inheritance(parent_stdout_read.0)?;
        detach_from_inheritance(parent_stderr_read.0)?;

        let mut command_line = build_command_line(exe, args);
        let job = OwnedHandle(
            unsafe { CreateJobObjectW(None, PCWSTR::null()) }
                .map_err(|e| SidecarError::Spawn(format!("CreateJobObject: {e}")))?,
        );
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        unsafe {
            SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                &limits as *const _ as *const core::ffi::c_void,
                std::mem::size_of_val(&limits) as u32,
            )
        }
        .map_err(|e| SidecarError::Spawn(format!("SetInformationJobObject: {e}")))?;
        let inherited = [
            child_stdin_read.0,
            child_stdout_write.0,
            child_stderr_write.0,
        ];
        let attributes = HandleList::new(&inherited)?;
        let startup = STARTUPINFOEXW {
            StartupInfo: STARTUPINFOW {
                cb: std::mem::size_of::<STARTUPINFOEXW>() as u32,
                dwFlags: STARTF_USESTDHANDLES,
                hStdInput: child_stdin_read.0,
                hStdOutput: child_stdout_write.0,
                hStdError: child_stderr_write.0,
                // `STARTF_USESHOWWINDOW` is not set, so this field is ignored;
                // `CREATE_NO_WINDOW` is what keeps the probe windowless.
                wShowWindow: 0,
                ..Default::default()
            },
            lpAttributeList: attributes.list,
        };
        let mut info = PROCESS_INFORMATION::default();
        unsafe {
            CreateProcessW(
                PCWSTR::null(),
                Some(PWSTR(command_line.as_mut_ptr())),
                None,
                None,
                // Documented: required for the child to receive the pipe
                // handles named in STARTUPINFOW.
                true,
                CREATE_NO_WINDOW | CREATE_SUSPENDED | EXTENDED_STARTUPINFO_PRESENT,
                None,
                PCWSTR::null(),
                &startup.StartupInfo,
                &mut info,
            )
        }
        .map_err(|err| {
            SidecarError::Spawn(format!("CreateProcessW({}) failed: {err}", exe.display()))
        })?;

        let process = OwnedHandle(info.hProcess);
        let thread = OwnedHandle(info.hThread);
        if let Err(error) = unsafe { AssignProcessToJobObject(job.0, process.0) } {
            unsafe {
                let _ = TerminateProcess(process.0, 1);
                WaitForSingleObject(process.0, 1000);
            }
            return Err(SidecarError::Spawn(format!(
                "AssignProcessToJobObject: {error}"
            )));
        }
        if unsafe { ResumeThread(thread.0) } == u32::MAX {
            unsafe {
                let _ = TerminateProcess(process.0, 1);
                WaitForSingleObject(process.0, 1000);
            }
            return Err(SidecarError::Spawn("ResumeThread failed".into()));
        }
        // The child's ends belong to the child; dropping the parent's copies
        // closes them (the child's descriptors stay open in the child).
        drop(child_stdin_read);
        drop(child_stdout_write);
        drop(child_stderr_write);
        drop(thread);

        Ok((
            Child {
                process,
                _job: job,
                stdin: Some(parent_stdin_write.into_std_file()),
                pid: info.dwProcessId,
            },
            parent_stdout_read.into_std_file(),
            parent_stderr_read.into_std_file(),
        ))
    }

    pub(crate) fn kill(&mut self) {
        unsafe {
            let _ = TerminateProcess(self.process.0, 1);
            // Bounded wait so the probe never hangs on a deaf child.
            WaitForSingleObject(self.process.0, 1000);
        }
    }

    pub(crate) fn id(&self) -> u32 {
        self.pid
    }
    pub(crate) fn terminate(&self) -> std::io::Result<()> {
        unsafe { TerminateProcess(self.process.0, 1) }.map_err(std::io::Error::other)
    }
    pub(crate) fn try_wait(&self) -> std::io::Result<Option<()>> {
        match unsafe { WaitForSingleObject(self.process.0, 0) } {
            WAIT_OBJECT_0 => Ok(Some(())),
            WAIT_TIMEOUT => Ok(None),
            _ => Err(std::io::Error::last_os_error()),
        }
    }
}
