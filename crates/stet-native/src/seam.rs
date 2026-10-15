//! Native observations. Normal builds always use Win32; an explicit nondefault
//! test feature permits per-session fixture facts, never process-wide overrides.
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowThreadProcessId, IsWindow,
};

#[derive(Default)]
pub(crate) struct Platform {
    #[cfg(feature = "test-support")]
    pub fixture: Option<std::sync::Arc<std::sync::Mutex<TestWindow>>>,
}

#[cfg(feature = "test-support")]
#[derive(Clone, Debug)]
pub struct TestWindow {
    pub hwnd: u64,
    pub pid: u32,
    pub process_start: u64,
    pub exists: bool,
    pub foreground: bool,
}

impl Platform {
    #[cfg(feature = "test-support")]
    fn fixture(&self) -> Option<TestWindow> {
        self.fixture
            .as_ref()
            .map(|window| window.lock().expect("test fixture lock").clone())
    }
    pub fn foreground(&self) -> HWND {
        #[cfg(feature = "test-support")]
        if let Some(w) = self.fixture() {
            return HWND(if w.foreground {
                w.hwnd as usize as *mut _
            } else {
                std::ptr::null_mut()
            });
        }
        unsafe { GetForegroundWindow() }
    }
    pub fn pid(&self, hwnd: HWND) -> u32 {
        #[cfg(feature = "test-support")]
        if let Some(w) = self.fixture() {
            return if w.exists && w.hwnd == hwnd.0 as usize as u64 {
                w.pid
            } else {
                0
            };
        }
        let mut pid = 0;
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
        }
        pid
    }
    pub fn exists(&self, hwnd: u64) -> bool {
        #[cfg(feature = "test-support")]
        if let Some(w) = self.fixture() {
            return w.exists && w.hwnd == hwnd;
        }
        unsafe { IsWindow(Some(HWND(hwnd as usize as *mut _))) }.as_bool()
    }
    pub fn process_start(&self, pid: u32) -> Option<u64> {
        #[cfg(feature = "test-support")]
        if let Some(w) = self.fixture() {
            return (w.pid == pid && w.exists).then_some(w.process_start);
        }
        crate::transaction::process_start(pid)
    }
    pub fn simulated(&self) -> bool {
        #[cfg(feature = "test-support")]
        if self.fixture.is_some() {
            return true;
        }
        false
    }
}
