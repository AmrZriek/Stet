//! Shared harness for the Phase 4 physical-gate tests.
//!
//! Builds a `NativeSession` backed by the test-only sidecar stand-in and
//! captures a scripted fixture target. Every gate composes these primitives so
//! the per-gate tests stay small and read as the outcome they assert.

use std::path::PathBuf;
use std::process::Command;
use std::sync::Mutex;

use stet_v2_native::{NativeSession, SidecarConfig};

/// The stand-in sidecar exe, built by cargo as a `CARGO_BIN_EXE_*` env var at
/// test-compile time. The example is `standin_sidecar`.
pub fn standin_exe() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_standin_sidecar"))
}
/// Serialize tests that mutate process-wide env / the foreground seam. Cargo
/// runs tests in parallel by default; the seam and the stand-in env are
/// process-global, so gate tests must not interleave.
pub static GATE_LOCK: Mutex<()> = Mutex::new(());

/// A captured fixture's identity, shared with the stand-in via env.
#[derive(Clone)]
pub struct Fixture {
    pub hwnd: u64,
    pub pid: u32,
    pub document: String,
    pub sel_start: i32,
    pub sel_end: i32,
}

impl Fixture {
    /// A minimal edit control with `original` selected in `document`.
    pub fn new(hwnd: u64, pid: u32, document: &str, original: &str) -> Self {
        let byte_at = document
            .find(original)
            .map(|b| document[..b].chars().count() as i32);
        let start = byte_at.unwrap_or(0);
        let end = start + original.chars().count() as i32;
        Fixture {
            hwnd,
            pid,
            document: document.to_string(),
            sel_start: start,
            sel_end: end,
        }
    }
}

/// Env applied to the stand-in process for one capture.
pub struct StandinScript {
    pub outcome: String,
    pub is_password: bool,
    pub hang: bool,
    pub crash_after_ping: bool,
    pub foreground_hwnd: u64,
}

impl Default for StandinScript {
    fn default() -> Self {
        StandinScript {
            outcome: "selected".to_string(),
            is_password: false,
            hang: false,
            crash_after_ping: false,
            foreground_hwnd: 0,
        }
    }
}

/// Start a session whose sidecar is the stand-in configured by `script` against
/// `fixture`, and whose foreground seam reports `script.foreground_hwnd`.
///
/// The seam (`STET_TEST_FOREGROUND_HWND`) makes `NativeSession` see the fixture
/// window as foreground without creating a real one; the stand-in's env makes
/// `capture` succeed against the same identity. Caller holds `GATE_LOCK`.
pub fn session_with(fixture: &Fixture, script: &StandinScript) -> NativeSession {
    // Foreground seam: the fixture window appears foreground. A pid must own a
    // live process, so use the test process's own pid and a real window handle
    // only when the gate needs foreground identity; otherwise the token pid is
    // validated against OpenProcess and we use our own live pid.
    let fg = if script.foreground_hwnd != 0 {
        script.foreground_hwnd
    } else {
        fixture.hwnd
    };
    unsafe {
        std::env::set_var("STET_TEST_FOREGROUND_HWND", fg.to_string());
    }
    let config = SidecarConfig {
        exe: standin_exe(),
        args: Vec::new(),
        first_response_budget_ms: 250,
    };
    // The stand-in reads its script from env at startup; pass it through the
    // child environment by setting it before spawn (SidecarClient inherits).
    set_standin_env(fixture, script);
    NativeSession::start_with_config(config).expect("session starts against the stand-in")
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
        std::env::set_var("STET_STANDIN_HWND", fixture.hwnd.to_string());
        std::env::set_var("STET_STANDIN_PID", fixture.pid.to_string());
        std::env::set_var("STET_STANDIN_DOCUMENT", &fixture.document);
        std::env::set_var(
            "STET_STANDIN_SELECTION_START",
            fixture.sel_start.to_string(),
        );
        std::env::set_var("STET_STANDIN_SELECTION_END", fixture.sel_end.to_string());
    }
}

/// Spawn a throwaway child and return its pid, for fixtures that need a *live*
/// second process (e.g. hwnd reuse by another process). Uses PowerShell's
/// `Start-Process` on a sleeping child so the pid stays alive for the test and
/// writes no console noise.
pub fn spawn_live_pid() -> u32 {
    let child = Command::new("powershell")
        .args([
            "-NoProfile",
            "-Command",
            "$p = Start-Process cmd -ArgumentList '/C','timeout /T 60 /NOBREAK' -PassThru -WindowStyle Hidden; $p.Id",
        ])
        .output()
        .expect("spawn a live helper process");
    String::from_utf8_lossy(&child.stdout)
        .trim()
        .parse()
        .expect("a numeric pid")
}
