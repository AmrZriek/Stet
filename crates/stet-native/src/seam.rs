//! Test-only seams. Every function here is a thin wrapper whose default
//! behavior is byte-identical to the Win32 call it wraps. The override is a
//! documented, process-wide env var read **once** at first use; when the var is
//! absent (every production run, and every normal test) the wrapper calls the
//! real API and returns exactly what it returned.
//!
//! These exist so the Phase 4 physical acceptance gates (hwnd reuse, lost
//! target) can be driven deterministically without creating, focusing, and
//! destroying real windows or racing the real foreground. Nothing in the
//! shipping path reads these vars, and the seams change no control flow: the
//! override only substitutes the value one Win32 getter would have returned.

use std::sync::LazyLock;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

/// When set, `foreground()` returns this handle value instead of calling
/// `GetForegroundWindow`. Parsed as a `u64`; a malformed value is ignored
/// (the real getter is used), never guessed.
const OVERRIDE: &str = "STET_TEST_FOREGROUND_HWND";

static OVERRIDDEN: LazyLock<Option<u64>> = LazyLock::new(|| {
    std::env::var(OVERRIDE)
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
});

/// The current foreground window handle, honoring the test override.
pub fn foreground() -> HWND {
    OVERRIDDEN
        .map(|raw| HWND(raw as usize as *mut core::ffi::c_void))
        .unwrap_or_else(|| unsafe { GetForegroundWindow() })
}
