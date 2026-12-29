//! Native transaction adapter promoted from the qualified Package 2 boundary.
//! The host owns this API. Displayed text never constitutes target authority.
//!
//! Windows uses the UIA sidecar/clipboard transaction implementation below.
//! macOS uses an in-process Accessibility (AXUIElement) + CGEvent + NSPasteboard
//! backend (`macos.rs`) that preserves the same capture/replace/undo contract.

// The promoted private modules retain pure policy/test helpers. No fixture
// runner or CLI is exposed by this API.
#[cfg(windows)]
#[allow(dead_code)]
mod clip;
#[cfg(windows)]
#[allow(dead_code)]
mod clip_materialize;
#[cfg(windows)]
#[allow(dead_code)]
mod focus;
pub(crate) mod rich_html;
#[cfg(windows)]
pub use focus::{FocusSnapshot, poll_focus};
#[cfg(windows)]
#[allow(dead_code)]
mod inject;
#[cfg(windows)]
#[allow(dead_code)]
mod json;
#[cfg(windows)]
#[allow(dead_code)]
mod process;
#[cfg(windows)]
mod seam;
#[cfg(windows)]
#[allow(dead_code)]
mod sha256;
#[cfg(windows)]
#[allow(dead_code)]
mod sidecar;
#[cfg(windows)]
#[allow(dead_code)]
mod state;
#[cfg(windows)]
#[allow(dead_code)]
mod token;
#[cfg(windows)]
mod transaction;
#[cfg(windows)]
#[allow(dead_code)]
mod verify;

#[cfg(windows)]
pub use focus::Epochs as NativeEpochs;
#[cfg(windows)]
pub use sidecar::{SidecarClient, SidecarConfig, SidecarError};
#[cfg(windows)]
pub use transaction::{Cancellation, CapturedTarget, Delivery, NativeSession, copy_to_clipboard};

/// Windows uptime clock shared with native undo deadlines; never a Unix timestamp.
#[cfg(windows)]
pub use clip::now_ms as monotonic_ms;

/// Clipboard restore decision surface, re-exported so the physical-gate tests
/// can assert the newer-copy / same-text attribution rule against a live
/// clipboard. Production callers use `NativeSession`; tests use these.
#[cfg(windows)]
pub use clip::{OwnerClaim, RestoreDecision, decide_restore, sequence_now};

/// An unresolved prior clipboard is retained in RAM. The host must offer an
/// explicit recovery/keep-current choice before allowing another publication.
#[cfg(windows)]
pub fn clipboard_recovery_available() -> bool {
    clip::retained_recovery_available()
}

/// `(available, restorable)` for the retained prior clipboard. `restorable` is
/// false after a failed restoration where only Keep current clipboard can clear it.
#[cfg(windows)]
pub fn clipboard_recovery_state() -> (bool, bool) {
    clip::retained_recovery_state()
}

#[cfg(windows)]
pub fn restore_clipboard_recovery() -> Result<RestoreDecision, String> {
    clip::restore_retained_recovery().map_err(|error| error.describe())
}

/// Explicitly keep the current clipboard and release its prior RAM snapshot.
#[cfg(windows)]
pub fn keep_current_clipboard() -> bool {
    clip::take_retained_recovery().is_some()
}

#[doc(hidden)]
#[cfg(windows)]
pub fn clipboard_helper_entry() -> i32 {
    clip_materialize::helper_entry()
}

#[cfg(all(feature = "test-support", windows))]
pub use seam::TestWindow;

#[cfg(all(feature = "test-support", windows))]
pub use clip::test_support;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::*;
