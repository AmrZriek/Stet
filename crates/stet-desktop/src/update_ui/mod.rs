//! Installed update orchestration.
//!
//! Windows keeps the pointer-derived versioned install layout in `windows.rs`.
//! macOS uses a signed update archive containing a complete `Stet.app` and swaps
//! it with the installed bundle in `macos.rs` after verifying the Ed25519 manifest
//! under the compile-time pinned key and re-checking the bundle's code signature.

#[cfg(not(target_os = "macos"))]
mod windows;
#[cfg(not(target_os = "macos"))]
pub use windows::UpdateState;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::{
    CheckJob, CheckResult, InstallFailure, InstallJob, SwapReport, UpdateState, check_latest,
    run_install_job,
};
