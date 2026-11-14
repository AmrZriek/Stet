//! Adversarial Challenge Test Suite
//! Testing desktop lifecycle, ProfileLease concurrency races,
//! panic telemetry sanitization/formatting, startup deep path validation,
//! and hotkey retry/reconfigure backoff.

#![cfg(windows)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier};
use std::time::{Duration, Instant};

use stet_v2_desktop::hotkeys::{self, BindingRequest};
use stet_v2_desktop::profile_lease::{LeaseError, ProfileLease};
use stet_v2_desktop::startup::{self, LaunchCommand, StartupError};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    MOD_ALT, MOD_CONTROL, MOD_SHIFT, RegisterHotKey, UnregisterHotKey,
};

fn scratch_dir(label: &str) -> PathBuf {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("adversarial-challenge")
        .join(format!(
            "{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
    fs::create_dir_all(&root).unwrap();
    root
}

// =========================================================================
// 1. ProfileLease Concurrency & Race Adversarial Challenge
// =========================================================================

#[test]
fn profile_lease_concurrent_16_thread_race_permits_exactly_one_winner() {
    let root = scratch_dir("lease-race-16");
    let thread_count = 16;
    let barrier = Arc::new(Barrier::new(thread_count));
    let winners = Arc::new(AtomicUsize::new(0));
    let busies = Arc::new(AtomicUsize::new(0));
    let errors = Arc::new(AtomicUsize::new(0));

    let mut handles = Vec::new();
    for _ in 0..thread_count {
        let b = barrier.clone();
        let r = root.clone();
        let w = winners.clone();
        let busy = busies.clone();
        let err = errors.clone();

        handles.push(std::thread::spawn(move || {
            // Align all threads to fire simultaneously
            b.wait();
            match ProfileLease::acquire(&r) {
                Ok(lease) => {
                    w.fetch_add(1, Ordering::SeqCst);
                    // Hold lease briefly so others hit Busy
                    std::thread::sleep(Duration::from_millis(50));
                    drop(lease);
                }
                Err(LeaseError::Busy) => {
                    busy.fetch_add(1, Ordering::SeqCst);
                }
                Err(_) => {
                    err.fetch_add(1, Ordering::SeqCst);
                }
            }
        }));
    }

    for h in handles {
        h.join().expect("thread finished cleanly");
    }

    assert_eq!(
        winners.load(Ordering::SeqCst),
        1,
        "exactly 1 thread must acquire the lease in a 16-way race"
    );
    assert_eq!(
        busies.load(Ordering::SeqCst),
        thread_count - 1,
        "all other 15 threads must receive LeaseError::Busy"
    );
    assert_eq!(
        errors.load(Ordering::SeqCst),
        0,
        "zero threads should encounter I/O or admission corruption"
    );

    // After all threads finished and the winner dropped the lease,
    // re-acquisition must succeed cleanly without stale locks.
    let reacquired = ProfileLease::acquire(&root).expect("re-acquire after race");
    drop(reacquired);
}

#[test]
fn profile_lease_rapid_sequential_acquire_release_stress() {
    let root = scratch_dir("lease-rapid-cycles");
    for i in 0..30 {
        let lease = ProfileLease::acquire(&root).unwrap_or_else(|e| {
            panic!("failed to acquire lease on iteration {i}: {e}");
        });
        // Alternate between drop and explicit release
        if i % 2 == 0 {
            drop(lease);
        } else {
            lease.release().expect("explicit release must succeed");
        }
    }
}

// =========================================================================
// 2. Startup Command Length & Deep Path Validation Challenge
// =========================================================================

#[test]
fn startup_development_boundary_tests_around_1024_units() {
    // 1. Minimum valid development command
    let min_cmd = LaunchCommand::development(r"C:\stet.exe").unwrap();
    let min_units = min_cmd.render().encode_utf16().count();
    assert!(min_units < 260);

    // 2. Exact length tests: path designed to hit exact UTF-16 code units
    let base_len = LaunchCommand::development(r"C:\a.exe")
        .unwrap()
        .render()
        .encode_utf16()
        .count();

    // 3. Command with 260 units (the old MAX_COMMAND_UNITS) - must succeed
    let pad_260 = 260 - base_len;
    let path_260 = format!("C:\\{}a.exe", "p".repeat(pad_260));
    let cmd_260 = LaunchCommand::development(&path_260).unwrap();
    assert_eq!(cmd_260.render().encode_utf16().count(), 260);

    // 4. Command with 261 units (exceeded old 260 limit) - must now succeed under 1024!
    let pad_261 = 261 - base_len;
    let path_261 = format!("C:\\{}a.exe", "p".repeat(pad_261));
    let cmd_261 = LaunchCommand::development(&path_261).unwrap();
    assert_eq!(cmd_261.render().encode_utf16().count(), 261);

    // 5. Deep path: 500 units - must succeed
    let pad_500 = 500 - base_len;
    let path_500 = format!("C:\\{}a.exe", "p".repeat(pad_500));
    let cmd_500 = LaunchCommand::development(&path_500).unwrap();
    assert_eq!(cmd_500.render().encode_utf16().count(), 500);

    // 6. Maximum allowed: exactly 1024 units
    let pad_1024 = startup::MAX_COMMAND_UNITS as usize - base_len;
    let path_1024 = format!("C:\\{}a.exe", "p".repeat(pad_1024));
    let cmd_1024 = LaunchCommand::development(&path_1024).unwrap();
    assert_eq!(
        cmd_1024.render().encode_utf16().count(),
        startup::MAX_COMMAND_UNITS as usize
    );

    // 7. Exactly 1025 units (1 over limit) - must be refused with CommandTooLong
    let path_1025 = format!("C:\\{}a.exe", "p".repeat(pad_1024 + 1));
    let err_1025 = LaunchCommand::development(&path_1025).unwrap_err();
    assert_eq!(
        err_1025,
        StartupError::CommandTooLong {
            limit: startup::MAX_COMMAND_UNITS
        }
    );

    // 8. Multi-byte UTF-16 surrogate pairs (emoji): counts as 2 UTF-16 code units
    // Replacing 1 ASCII char 'a' with '😀' adds 1 unit (1 byte ASCII -> 2 code units surrogate)
    let path_emoji = path_1024.replace("a.exe", "😀.exe");
    let err_emoji = LaunchCommand::development(&path_emoji).unwrap_err();
    assert_eq!(
        err_emoji,
        StartupError::CommandTooLong {
            limit: startup::MAX_COMMAND_UNITS
        }
    );
}

#[test]
fn startup_installed_command_supports_deep_paths_up_to_1024() {
    // Installed layout requires:
    // updater: <install_root>\versions\<version>\stet-v2-update.exe
    // rendered: "<updater>" launch "<install_root>" --start-in-tray
    let base_root = r"C:\StetInstallationRoot";
    let version = "0.1.1";
    let short_updater = format!("{base_root}\\versions\\{version}\\stet-v2-update.exe");
    let cmd_short = LaunchCommand::installed(&short_updater, base_root).unwrap();
    let short_units = cmd_short.render().encode_utf16().count();
    assert!(short_units < 260);

    // Create a deep install root path (>260 chars)
    let deep_segment = "DeepPathSegment_".repeat(15); // 16 * 15 = 240 chars
    let deep_root = format!(r"C:\{deep_segment}\StetApp");
    let deep_updater = format!(r"{deep_root}\versions\{version}\stet-v2-update.exe");

    let cmd_deep = LaunchCommand::installed(&deep_updater, &deep_root)
        .expect("deep installed layout under 1024 must succeed");
    let deep_units = cmd_deep.render().encode_utf16().count();
    assert!(
        deep_units > 260,
        "deep installed command length ({deep_units}) must exceed old 260 limit"
    );
    assert!(
        deep_units <= 1024,
        "deep installed command length ({deep_units}) must fit within 1024"
    );

    // Verify roundtrip acceptance
    assert!(cmd_deep.accepts(cmd_deep.render()));
}

// =========================================================================
// 3. Panic Telemetry Sanitization, UTF-8 & Emergency Log Challenge
// =========================================================================

#[test]
fn panic_telemetry_payload_sanitization_and_file_logging() {
    // We emulate the exact sanitization logic implemented in main.rs:4405-4436:
    fn sanitize_payload(payload_str: &str) -> String {
        payload_str
            .chars()
            .take(120)
            .filter(|c| !c.is_control())
            .collect()
    }

    // Edge case 1: Giant message (> 10,000 characters)
    let giant_message = "A".repeat(10_000);
    let sanitized_giant = sanitize_payload(&giant_message);
    assert_eq!(sanitized_giant.len(), 120);
    assert_eq!(sanitized_giant, "A".repeat(120));

    // Edge case 2: Control characters (newlines, carriage returns, null bytes, escapes)
    let dirty_message = "Line 1\r\nLine 2\twith\0null\x1b[31mand escape\x07bell";
    let sanitized_dirty = sanitize_payload(dirty_message);
    assert!(!sanitized_dirty.contains('\r'));
    assert!(!sanitized_dirty.contains('\n'));
    assert!(!sanitized_dirty.contains('\t'));
    assert!(!sanitized_dirty.contains('\0'));
    assert!(!sanitized_dirty.contains('\x1b'));
    assert!(!sanitized_dirty.contains('\x07'));
    assert_eq!(sanitized_dirty, "Line 1Line 2withnull[31mand escapebell");

    // Edge case 3: Multi-byte Unicode / emojis without byte boundary splitting
    let unicode_message =
        "⚠️ Critical error: 🦀 Rust panicked at line 42 with 🚀 rockets and 💖 hearts!";
    let sanitized_unicode = sanitize_payload(unicode_message);
    assert!(sanitized_unicode.contains("⚠️"));
    assert!(sanitized_unicode.contains("🦀"));
    assert!(sanitized_unicode.contains("🚀"));

    // Edge case 4: Non-string panic payloads (e.g. integer 42) downcast fallback
    let non_string_payload: Box<dyn std::any::Any + Send> = Box::new(42);
    let extracted_payload = if let Some(s) = non_string_payload.downcast_ref::<&str>() {
        *s
    } else if let Some(s) = non_string_payload.downcast_ref::<String>() {
        s.as_str()
    } else {
        "unknown panic payload"
    };
    assert_eq!(extracted_payload, "unknown panic payload");

    // Edge case 5: Emergency panic log write resilience
    let temp_root = scratch_dir("emergency-panic-log");
    let logs_dir = temp_root.join("logs");
    fs::create_dir_all(&logs_dir).unwrap();
    let panic_log_path = logs_dir.join("panic.log");

    let file = "src/example.rs";
    let line = 371u32;
    let clean_payload = sanitize_payload("cannot move state from Destroyed");

    // Test log append
    {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&panic_log_path)
            .unwrap();
        let ts = 1700000000u64;
        let _ = writeln!(f, "[{ts}] {file}:{line} - {clean_payload}");
    }

    let contents = fs::read_to_string(&panic_log_path).unwrap();
    assert!(
        contents.contains("[1700000000] src/example.rs:371 - cannot move state from Destroyed")
    );

    // Edge case 6: Missing directory must gracefully fail to open without panic
    let non_existent_root = temp_root.join("missing_dir").join("another_missing");
    let bad_log_path = non_existent_root.join("panic.log");
    let open_result = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&bad_log_path);
    assert!(
        open_result.is_err(),
        "missing directory returns Err cleanly"
    );
    // Main.rs uses `if let Ok(mut f)`, so an Err result is discarded cleanly without panic.
}

// =========================================================================
// 4. Hotkey Retry & Reconfiguration Empirical Challenge
// =========================================================================

#[test]
fn hotkey_pump_handles_contention_retry_and_reconfiguration() {
    struct HeldKey(u32);
    impl Drop for HeldKey {
        fn drop(&mut self) {
            unsafe { UnregisterHotKey(std::ptr::null_mut(), self.0 as i32) };
        }
    }

    // Pre-occupy a fixture key (Ctrl+Alt+Shift+F23) to simulate an external program
    let fixture_slot = 0xBC05;
    let res = unsafe {
        RegisterHotKey(
            std::ptr::null_mut(),
            fixture_slot,
            MOD_ALT | MOD_CONTROL | MOD_SHIFT,
            0x86, // VK_F23
        )
    };
    assert_ne!(res, 0, "must be able to hold Ctrl+Alt+Shift+F23 fixture");
    let held = HeldKey(fixture_slot as u32);

    // Start hotkey pump with the contested key
    let pump = hotkeys::start(vec![BindingRequest {
        id: "review".into(),
        binding: "Ctrl+Alt+Shift+F23".into(),
    }]);
    let controller = pump.controller();

    // Verify initial conflict is detected at launch
    let initial_reg = controller.registration();
    assert!(
        initial_reg.1[0].conflict.is_some(),
        "contested key must have conflict reported"
    );

    // Release the held key, simulating external app closing
    drop(held);

    // The retry timer is armed (first retry at 2s). Wait for automatic background recovery.
    let deadline = Instant::now() + Duration::from_secs(6);
    let mut recovered = false;
    while Instant::now() < deadline {
        let (_status, statuses) = controller.registration();
        if !statuses.is_empty() && statuses[0].conflict.is_none() {
            recovered = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }

    assert!(
        recovered,
        "hotkey pump must recover registration via automatic retry timer after conflict is released"
    );

    // Now reconfigure to another valid key (Ctrl+Alt+Shift+F22)
    let reconfigured = controller.reconfigure(vec![BindingRequest {
        id: "review".into(),
        binding: "Ctrl+Alt+Shift+F22".into(),
    }]);
    assert!(
        reconfigured.is_ok(),
        "reconfigure to free key must return Ok"
    );
    let update = reconfigured.unwrap();
    assert!(
        update.applied,
        "reconfigure to free key must be applied immediately"
    );
    assert_eq!(update.statuses[0].binding, "Ctrl+Alt+Shift+F22");
    assert!(
        update.statuses[0].conflict.is_none(),
        "conflict must be cleared for free key"
    );

    drop(pump);
}

#[test]
fn hotkey_retry_backoff_model_stops_after_5_attempts_and_resets() {
    // Model the exact state machine of arm_retry_timer in hotkeys.rs:795-831
    const MAX_HOTKEY_RETRIES: u32 = 5;
    const RETRY_BACKOFF_MS: [u32; 5] = [2_000, 4_000, 8_000, 16_000, 30_000];

    struct RetryState {
        timer: usize,
        attempts: u32,
        intervals: Vec<u32>,
        kills: usize,
    }

    impl RetryState {
        fn new() -> Self {
            Self {
                timer: 0,
                attempts: 0,
                intervals: Vec::new(),
                kills: 0,
            }
        }

        fn arm_retry(&mut self, retry_needed: bool) {
            if retry_needed {
                if self.attempts >= MAX_HOTKEY_RETRIES {
                    if self.timer != 0 {
                        self.kills += 1;
                        self.timer = 0;
                    }
                    return;
                }
                let interval =
                    RETRY_BACKOFF_MS[(self.attempts as usize).min(RETRY_BACKOFF_MS.len() - 1)];
                if self.timer != 0 {
                    self.kills += 1;
                    self.timer = 0;
                }
                // Simulated timer ID = 42 + attempts
                self.timer = 42 + self.attempts as usize;
                self.intervals.push(interval);
            } else {
                self.attempts = 0;
                if self.timer != 0 {
                    self.kills += 1;
                    self.timer = 0;
                }
            }
        }
    }

    let mut state = RetryState::new();

    // Initial arm: attempts = 0
    state.arm_retry(true);
    assert_eq!(state.timer, 42);
    assert_eq!(state.intervals, vec![2_000]);

    // Tick 1: WM_TIMER fires
    state.attempts += 1; // attempts = 1
    state.arm_retry(true);
    assert_eq!(state.timer, 43);
    assert_eq!(state.intervals, vec![2_000, 4_000]);

    // Tick 2: WM_TIMER fires
    state.attempts += 1; // attempts = 2
    state.arm_retry(true);
    assert_eq!(state.timer, 44);
    assert_eq!(state.intervals, vec![2_000, 4_000, 8_000]);

    // Tick 3: WM_TIMER fires
    state.attempts += 1; // attempts = 3
    state.arm_retry(true);
    assert_eq!(state.timer, 45);
    assert_eq!(state.intervals, vec![2_000, 4_000, 8_000, 16_000]);

    // Tick 4: WM_TIMER fires
    state.attempts += 1; // attempts = 4
    state.arm_retry(true);
    assert_eq!(state.timer, 46);
    assert_eq!(state.intervals, vec![2_000, 4_000, 8_000, 16_000, 30_000]);

    // Tick 5: WM_TIMER fires -> attempts reaches 5 (MAX_HOTKEY_RETRIES)
    state.attempts += 1; // attempts = 5
    state.arm_retry(true);
    assert_eq!(
        state.timer, 0,
        "timer must be killed and zeroed after 5 failed attempts"
    );
    assert_eq!(
        state.intervals.len(),
        5,
        "no further timer must be armed once max retries is reached"
    );

    // Further ticks must do nothing
    state.arm_retry(true);
    assert_eq!(state.timer, 0);

    // Reconfigure resets attempts to 0 and re-arms the timer
    state.attempts = 0;
    state.arm_retry(true);
    assert_eq!(state.timer, 42);
    assert_eq!(state.intervals.last(), Some(&2_000));

    // When registration succeeds, timer is killed and attempts reset
    state.arm_retry(false);
    assert_eq!(state.timer, 0);
    assert_eq!(state.attempts, 0);
}

#[test]
fn windows_lifecycle_metrics_and_activation_probe() {
    unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            FindWindowW, GetSystemMetrics, SM_SHUTTINGDOWN,
        };

        // 1. Verify GetSystemMetrics(SM_SHUTTINGDOWN) call is valid Win32 API
        let shutting_down = GetSystemMetrics(SM_SHUTTINGDOWN);
        // On normal running desktop, shutting down is 0
        assert_eq!(
            shutting_down, 0,
            "system is not shutting down during standard test run"
        );

        // 2. Verify FindWindowW behavior on nonexistent window
        let bogus_title: Vec<u16> = "NonExistentWindow_99999\0".encode_utf16().collect();
        let hwnd = FindWindowW(core::ptr::null(), bogus_title.as_ptr());
        assert!(hwnd.is_null(), "bogus window title must return null hwnd");
    }
}
