//! Native transaction adapter promoted from the qualified Package 2 boundary.
//! The host owns this API. Displayed text never constitutes target authority.
#![cfg(windows)]

// The promoted private modules retain pure policy/test helpers. No fixture
// runner or CLI is exposed by this API.
#[allow(dead_code)]
mod clip;
#[allow(dead_code)]
mod clip_materialize;
#[allow(dead_code)]
mod focus;
pub use focus::{FocusSnapshot, poll_focus};
#[allow(dead_code)]
mod inject;
#[allow(dead_code)]
mod json;
#[allow(dead_code)]
mod process;
mod seam;
#[allow(dead_code)]
mod sha256;
#[allow(dead_code)]
mod sidecar;
#[allow(dead_code)]
mod state;
#[allow(dead_code)]
mod token;
mod transaction;
#[allow(dead_code)]
mod verify;

pub use focus::Epochs as NativeEpochs;
pub use sidecar::{SidecarClient, SidecarConfig, SidecarError};
pub use transaction::{Cancellation, CapturedTarget, Delivery, NativeSession, copy_to_clipboard};

/// Windows uptime clock shared with native undo deadlines; never a Unix timestamp.
pub use clip::now_ms as monotonic_ms;

/// Clipboard restore decision surface, re-exported so the physical-gate tests
/// can assert the newer-copy / same-text attribution rule against a live
/// clipboard. Production callers use `NativeSession`; tests use these.
pub use clip::{OwnerClaim, RestoreDecision, decide_restore, sequence_now};

/// An unresolved prior clipboard is retained in RAM. The host must offer an
/// explicit recovery/keep-current choice before allowing another publication.
pub fn clipboard_recovery_available() -> bool {
    clip::retained_recovery_available()
}

pub fn restore_clipboard_recovery() -> Result<RestoreDecision, String> {
    clip::restore_retained_recovery().map_err(|error| error.describe())
}

/// Explicitly keep the current clipboard and release its prior RAM snapshot.
pub fn keep_current_clipboard() -> bool {
    clip::take_retained_recovery().is_some()
}

#[doc(hidden)]
pub fn clipboard_helper_entry() -> i32 {
    clip_materialize::helper_entry()
}

#[cfg(feature = "test-support")]
pub use seam::TestWindow;

#[cfg(feature = "test-support")]
pub use clip::test_support;
