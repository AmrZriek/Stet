#![cfg(windows)]

//! Shared deterministic native-orchestration harness (no physical acceptance).
//!
//! Builds a `NativeSession` backed by the test-only sidecar stand-in and
//! captures a scripted fixture target. Every gate composes these primitives so
//! the per-gate tests stay small and read as the outcome they assert.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;

use stet_v2_native::{NativeSession, SidecarConfig, TestWindow};

/// The stand-in sidecar exe, built by cargo as a `CARGO_BIN_EXE_*` env var at
/// test-compile time. This is a test-only binary.
pub fn standin_exe() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_standin_sidecar"))
}
/// Serialize stand-in environment configuration. Cargo
/// runs tests in parallel by default; stand-in environment updates must not interleave.
pub static GATE_LOCK: Mutex<()> = Mutex::new(());

/// A captured fixture's identity, shared with the stand-in via env.
#[derive(Clone)]
pub struct Fixture {
    pub hwnd: u64,
    pub pid: u32,
    pub document: String,
    pub sel_start: i32,
    pub sel_end: i32,
    pub window: Arc<Mutex<TestWindow>>,
}

impl Fixture {
    /// A minimal edit control with `original` selected in `document`.
    pub fn new(hwnd: u64, pid: u32, document: &str, original: &str) -> Self {
        let byte_at = document
            .find(original)
            .map(|b| document[..b].encode_utf16().count() as i32);
        let start = byte_at.unwrap_or(0);
        let end = start + original.encode_utf16().count() as i32;
        Fixture {
            hwnd,
            pid,
            document: document.to_string(),
            sel_start: start,
            sel_end: end,
            window: Arc::new(Mutex::new(TestWindow {
                hwnd,
                pid,
                process_start: 100,
                exists: true,
                foreground: true,
            })),
        }
    }
}

/// Env applied to the stand-in process for one capture.
pub struct StandinScript {
    pub outcome: String,
    pub is_password: bool,
    pub hang: bool,
    pub crash_after_ping: bool,
    /// A second candidate selection range reported beside the requested one.
    pub multi_range: Option<(i32, i32)>,
    /// Hang on capture-ish requests after this many have been answered.
    pub hang_after: Option<u32>,
    /// Exit on capture-ish requests after this many have been answered.
    pub crash_after: Option<u32>,
}

impl Default for StandinScript {
    fn default() -> Self {
        StandinScript {
            outcome: "selected".to_string(),
            is_password: false,
            hang: false,
            crash_after_ping: false,
            multi_range: None,
            hang_after: None,
            crash_after: None,
        }
    }
}

/// Scripted sidecar plus per-session OS facts. The test-only session refuses
/// all injection; these tests exercise native orchestration, not real windows.
#[allow(dead_code)]
pub fn session_with(fixture: &Fixture, script: &StandinScript) -> NativeSession {
    let config = SidecarConfig {
        exe: standin_exe(),
        args: Vec::new(),
        first_response_budget_ms: 250,
    };
    set_standin_env(fixture, script);
    NativeSession::start_for_test(config, Arc::clone(&fixture.window)).expect("test session starts")
}

/// A simulated session whose UIA capture is `unsupported` and whose clipboard
/// is the explicit script. The witness/read_range paths still answer normally.
#[allow(dead_code)]
pub fn session_with_clipboard(
    fixture: &Fixture,
    script: &StandinScript,
    clipboard: &[&str],
) -> NativeSession {
    let config = SidecarConfig {
        exe: standin_exe(),
        args: Vec::new(),
        first_response_budget_ms: 250,
    };
    set_standin_env(fixture, script);
    unsafe {
        std::env::set_var("STET_STANDIN_CAPTURE_UNSUPPORTED", "1");
    }
    NativeSession::start_for_test_with_clipboard(config, Arc::clone(&fixture.window), clipboard)
        .expect("test session starts")
}

fn set_standin_env(fixture: &Fixture, script: &StandinScript) {
    unsafe {
        std::env::set_var("STET_STANDIN_CAPTURE_OUTCOME", &script.outcome);
        std::env::set_var(
            "STET_STANDIN_IS_PASSWORD",
            if script.is_password { "1" } else { "0" },
        );
        std::env::set_var("STET_STANDIN_HANG", if script.hang { "1" } else { "0" });
        std::env::set_var(
            "STET_STANDIN_CRASH_AFTER_PING",
            if script.crash_after_ping { "1" } else { "0" },
        );
        std::env::set_var(
            "STET_STANDIN_SELECTION_RANGES",
            script
                .multi_range
                .map(|(start, end)| format!("{start},{end}"))
                .unwrap_or_default(),
        );
        std::env::set_var(
            "STET_STANDIN_HANG_AFTER",
            script.hang_after.map(|n| n.to_string()).unwrap_or_default(),
        );
        std::env::set_var(
            "STET_STANDIN_CRASH_AFTER",
            script
                .crash_after
                .map(|n| n.to_string())
                .unwrap_or_default(),
        );
        std::env::set_var("STET_STANDIN_HWND", fixture.hwnd.to_string());
        std::env::remove_var("STET_STANDIN_ELEMENT_HWND");
        std::env::remove_var("STET_STANDIN_PING_DELAY_MS");
        std::env::remove_var("STET_STANDIN_AMBIGUOUS_FIRST");
        std::env::remove_var("STET_STANDIN_READ_RANGE_ERROR");
        std::env::set_var("STET_STANDIN_PID", fixture.pid.to_string());
        std::env::set_var("STET_STANDIN_DOCUMENT", &fixture.document);
        std::env::set_var(
            "STET_STANDIN_SELECTION_START",
            fixture.sel_start.to_string(),
        );
        std::env::set_var("STET_STANDIN_SELECTION_END", fixture.sel_end.to_string());
    }
}

/// OS facts are simulated explicitly; no unrelated background processes.
pub fn fixture_pid() -> u32 {
    4242
}
