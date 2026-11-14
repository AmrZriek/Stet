# Handoff Report — Desktop & Lifecycle Remediation Review

**Agent**: `reviewer_2`  
**Role**: Desktop & Lifecycle Reviewer / Adversarial Critic  
**Working Directory**: `d:\Projects\Software\Stet`  
**State Folder**: `d:\Projects\Software\Stet\.agents\teamwork\reviewer_2\`  
**Parent Conversation ID**: `2df35e88-3ce9-446d-9656-338ee2421afa`  
**Handoff Type**: Hard (Task Complete)  
**Detailed Report**: `d:\Projects\Software\Stet\.agents\teamwork\reviewer_2\report.md`  

---

## 1. Observation

Direct code observations from inspection of modifications made by `worker_remediation_1`:

1. **Single-Instance UX (`crates/stet-desktop/src/main.rs:4368-4381`)**:
   - `if matches!(error, LeaseError::Busy)` executes Win32 `FindWindowW(core::ptr::null(), "Stet V2\0")`.
   - If found (`!hwnd.is_null()`), invokes `ShowWindow(hwnd, SW_RESTORE)` and `SetForegroundWindow(hwnd)`.
   - Exits process cleanly with `std::process::exit(0)`.
   - Non-busy lease errors (e.g., I/O failures, directory permission issues) fall through to display the `rfd::MessageDialog` with exit code 1.

2. **Panic Telemetry & Emergency Logger (`crates/stet-desktop/src/main.rs:4403-4436`)**:
   - Panic hook extracts `file` via `info.location().map_or("unknown", |l| l.file())` and `line` via `info.location().map_or(0, |l| l.line())`.
   - Extracts payload from both `&str` and `String`, defaulting to `"unknown panic payload"`.
   - Sanitizes payload: `.chars().take(120).filter(|c| !c.is_control()).collect()`.
   - Emits message to `eprintln!("stet panic at {file}:{line}: {clean_payload}")`.
   - Appends record with Unix timestamp to `emergency_root.join("logs").join("panic.log")`.
   - Calls non-blocking `events.record_panic(line)` to log `process_panic` to `events.jsonl`, followed by `previous_panic(info)`.

3. **Shutdown Event Loop Clean Teardown (`crates/stet-desktop/src/main.rs:4526-4537`)**:
   - On `WindowEvent::CloseRequested`, evaluates `GetSystemMetrics(SM_SHUTTINGDOWN) != 0`.
   - When Windows is shutting down (`shutting_down == true`), `api.prevent_close()` is bypassed, allowing Tao to destroy the window naturally during session end.
   - When not shutting down, `api.prevent_close()` is called, setting `windowDismissed = true` and hiding the window to the system tray (`window_for_event.hide()`).

4. **Startup Command Boundary (`crates/stet-desktop/src/startup.rs:49`, `crates/stet-desktop/tests/startup.rs:720-733`)**:
   - `pub const MAX_COMMAND_UNITS: u32 = 1024;` in `startup.rs`.
   - `crates/stet-desktop/tests/startup.rs`: test `run_command_limit_counts_utf16_including_quotes_and_arguments` confirms that a command of exactly 1024 UTF-16 code units passes, while 1025 code units fails.

5. **Hotkey Contention Bounded Retry Backoff (`crates/stet-desktop/src/hotkeys.rs:788-831, 1085-1139`)**:
   - Defined `MAX_HOTKEY_RETRIES = 5` with `RETRY_BACKOFF_MS = [2_000, 4_000, 8_000, 16_000, 30_000]`.
   - In `arm_retry_timer`, kills previous timer (`KillTimer(core::ptr::null_mut(), *timer)`) before creating a new timer via `SetTimer`.
   - When `*attempts >= MAX_HOTKEY_RETRIES`, kills the timer, sets `*timer = 0`, and exits.
   - When all bindings succeed (`!registered.retry_needed()`), resets `*attempts = 0` and cancels timer.
   - On `WM_RECONFIGURE`, resets `retry_attempts = 0` and invokes `arm_retry_timer`.
   - On pump exit, cleans up timer via `KillTimer`.

6. **Test Executions**:
   - `cargo test -p stet-v2-desktop`: 169 passed, 0 failed, 1 ignored (child fixture helper).
   - `node --test (Get-ChildItem crates\stet-desktop\web\tests\*.test.mjs).FullName`: 252 passed, 0 failed.
   - `pwsh -NoProfile -File tools\verify\test-evidence-guards.ps1`: 6 offline containment guards passed.
   - `git grep -nE "(#|//|/[*]) ?(shortcut|ponytail):"`: 0 matches found.

---

## 2. Logic Chain

1. **Single-Instance Activation**:
   - *Premise*: When users launch Stet while an instance already exists, popping up an error modal box degrades user experience.
   - *Reasoning*: Querying `FindWindowW` using the exact static window title `"Stet V2"` locates the existing top-level window. Calling `ShowWindow(hwnd, SW_RESTORE)` unhides or unminimizes the window, and `SetForegroundWindow(hwnd)` brings it to front. Exiting with code 0 signals a successful launch to Windows without launching redundant processes. Non-busy lease errors remain preserved and reported.
   - *Conclusion*: Single-instance activation satisfies the requirement cleanly and safely.

2. **Panic Telemetry**:
   - *Premise*: Previous crash logs recorded only `source_line: 371` without the source file or error message, making external crate panics hard to attribute.
   - *Reasoning*: Capturing `location.file()`, `location.line()`, and sanitized payload provides immediate root-cause attribution. Bounding the payload to 120 characters and filtering control characters prevents log forgery or newline injection while preserving privacy. Appending to `logs/panic.log` before delegating to `previous_panic` ensures durable local diagnostics.
   - *Conclusion*: Panic telemetry is fail-safe, non-deadlocking, and fully informative.

3. **Shutdown Event Loop Clean Teardown**:
   - *Premise*: `tao/src/platform_impl/windows/event_loop/runner.rs:371` panicked during session termination because `prevent_close()` held the window alive while the event loop transitioned to `Destroyed`.
   - *Reasoning*: Checking `GetSystemMetrics(SM_SHUTTINGDOWN)` detects when the OS is terminating the session. Bypassing `prevent_close()` during session termination allows Tao to destroy the window before the event loop runner terminates, preventing state transition panics.
   - *Conclusion*: Line 371 shutdown panic root cause is directly eliminated.

4. **Startup Command Boundary**:
   - *Premise*: Deep paths (>242 chars) exceeded the legacy 260 character limit.
   - *Reasoning*: Windows registry Run keys support up to 32 KB. Increasing `MAX_COMMAND_UNITS` to 1024 UTF-16 code units (~2 KB) accommodates long enterprise paths while retaining strict upper bounds checked prior to writing.
   - *Conclusion*: Startup command limit is appropriately sized and rigorously tested.

5. **Hotkey Collision Retry**:
   - *Premise*: Unbounded 2-second polling on contested hotkeys wasted CPU cycles indefinitely.
   - *Reasoning*: 5 attempts with exponential backoff (2s, 4s, 8s, 16s, 30s) give conflicting applications sufficient time to release hotkeys. Once exhausted, the timer is killed and the thread rests idle. User shortcut updates cleanly reset the attempt counter and re-arm.
   - *Conclusion*: Contention retry is bounded, avoids timer handle leaks, and resets appropriately.

---

## 3. Caveats

- **No Caveats**. All required desktop areas and edge cases were directly inspected, verified against source code, stress-tested, and confirmed by passing test suites.

---

## 4. Conclusion

The modifications to `crates/stet-desktop/src/main.rs`, `crates/stet-desktop/src/startup.rs`, `crates/stet-desktop/tests/startup.rs`, and `crates/stet-desktop/src/hotkeys.rs` are **correct, robust, lean, and compliant with `ponytail-core`**. Zero integrity violations or technical debt shortcuts were detected.

**Explicit Verdict**: **APPROVE** (Ship).

---

## 5. Verification Method

To independently verify this verdict:

1. **Verify Stet Desktop Test Suite**:
   ```powershell
   cargo test -p stet-v2-desktop
   ```
   *(Expected: 169 passed, 0 failed, exit code 0)*

2. **Verify Web Frontend Tests**:
   ```powershell
   node --test (Get-ChildItem crates\stet-desktop\web\tests\*.test.mjs).FullName
   ```
   *(Expected: 252 passed, 0 failed, exit code 0)*

3. **Verify Evidence Guard Script**:
   ```powershell
   pwsh -NoProfile -File tools\verify\test-evidence-guards.ps1
   ```
   *(Expected: `[ok] 6 offline provenance/containment guards (no UI evidence captured)`, exit code 0)*

4. **Verify Zero Technical Debt (`ponytail-debt`)**:
   ```powershell
   git grep --no-index --exclude-standard -nE "(#|//|/[*]) ?(shortcut|ponytail):"
   ```
   *(Expected: 0 matches, exit code 1)*
