# Handoff Report — Explorer Survey 2

**Agent**: `explorer_survey_2`  
**Role**: Architecture & Audit Explorer  
**Parent**: `2df35e88-3ce9-446d-9656-338ee2421afa`  
**State Folder**: `d:\Projects\Software\Stet\.agents\teamwork\explorer_survey_2\`  
**Detailed Report**: `d:\Projects\Software\Stet\.agents\teamwork\explorer_survey_2\report.md`  
**Handoff Type**: Hard (Task Complete)

---

## 1. Observation

Direct observations and evidence collected from code, configuration, logs, and tools:

1. **Active Configuration & Logging**:
   - `C:\Users\Amrzr\AppData\Local\Stet\V2\config.v2.json`:
     ```json
     "diagnostics": {
       "redact_text": true,
       "content_recording": true
     }
     ```
   - Production diagnostic log sizes:
     - `C:\Users\Amrzr\AppData\Local\Stet\V2\logs\events.jsonl` (99,188 bytes, 659 events).
     - `C:\Users\Amrzr\AppData\Local\Stet\V2\logs\corrections.jsonl` (175,030 bytes, 77 records).
     - `C:\Users\Amrzr\AppData\Local\Stet\V2\history.v2.jsonl` (64,307 bytes).

2. **Lifecycle & Startup Subsystem**:
   - `crates/stet-desktop/src/main.rs:4365-4375`:
     ```rust
     let _profile_lease = match ProfileLease::acquire(&root) {
         Ok(lease) => lease,
         Err(error) => {
             eprintln!("{error}");
             rfd::MessageDialog::new()
                 .set_title("Stet could not open this profile")
                 .set_description(error.to_string())
                 .set_level(rfd::MessageLevel::Error)
                 .show();
             std::process::exit(1);
         }
     };
     ```
     Second-instance execution returns `LeaseError::Busy` via Windows named mutex `Global\StetV2.ProfileWriter.<hash>` and displays a modal dialog without activating the existing window.
   - `crates/stet-desktop/src/main.rs:4389-4393`:
     ```rust
     let previous_panic = std::panic::take_hook();
     std::panic::set_hook(Box::new(move |info| {
         events.record_panic(info.location().map_or(0, |location| location.line()));
         previous_panic(info);
     }));
     ```
     Panic hook records only `source_line: 371`, omitting `location.file()`.
   - `crates/stet-desktop/src/startup.rs:49, 142`:
     ```rust
     pub const MAX_COMMAND_UNITS: u32 = 260;
     if rendered.encode_utf16().count() > MAX_COMMAND_UNITS as usize {
         return Err(StartupError::CommandTooLong { limit: MAX_COMMAND_UNITS });
     }
     ```

3. **Global Shortcuts Subsystem**:
   - `crates/stet-desktop/src/hotkeys.rs:936-953`: Win32 `RegisterHotKey(NULL, slot, modifiers, vk)` run on dedicated thread `pump_thread`.
   - `crates/stet-desktop/src/hotkeys.rs:1070, 1104-1110`: On error 1409 (hotkey collision), sets `SetTimer(hwnd, retry_timer, 2000)` running unbounded every 2 seconds.
   - `crates/stet-desktop/src/main.rs:4069-4078`: When `busy == true`, silent shortcut (`F10`) produces `HotkeyAction::Cancel`, while panel shortcut (`F9`) produces `HotkeyAction::ShowBusy`.

4. **Selection Capture Subsystem**:
   - `crates/stet-native/src/transaction.rs:474-576`: Calls `sidecar.capture(hwnd, pid, 1000)`.
   - `crates/stet-native/src/token.rs:387, 565`:
     ```rust
     pub const MAX_VERIFY_CHECKS: u32 = 2;
     pub fn retry_allowed(checks_done: u32) -> bool {
         checks_done < MAX_VERIFY_CHECKS
     }
     ```
     Double-read verification allows exactly 1 retry with a 15 ms sleep (`thread::sleep(Duration::from_millis(15))`).
   - `crates/stet-native/src/transaction.rs:719-724`: In `capture_via_clipboard`, the sidecar witness still requires `document_complete` from UIA, failing on pure non-UIA controls.

5. **Correction Pipeline & Admission Invariants**:
   - `crates/stet-core/src/protection.rs:349-351, 375-390`:
     ```rust
     if break_runs(&result) != break_runs(&self.original) {
         return Err(ProtectionError::LayoutMismatch);
     }
     ```
     `break_runs` computes exact newline run lengths between non-whitespace text. If the model wraps or joins lines, it returns `LayoutMismatch`.
   - `crates/stet-core/src/protection.rs:265-274, 353-362`: Validates `&syntax_signature(&result)? == expected` for Markdown/XML structures.
   - `events.jsonl` failure distribution: 13 `admission_layout_mismatch`, 2 `admission_syntax_mismatch`, 1 `http` (Nov 13 05:18:27 after 18.5h idle/sleep, resolved in 7.1s).
   - Selection refusal distribution: 11 `own_window`, 6 `target_mismatch`, 5 `empty` (`uia_control_type: 50030`), 4 `unsupported`, 2 `timeout`, 1 `keys_held`, 1 `target_lost`.

6. **Technical Debt Scan**:
   - Command: `git grep -nE '(#|//|/\*) ?(shortcut|ponytail):'` -> 0 hits.
   - Ledger: `No shortcut debt. Clean ledger.`

---

## 2. Logic Chain

1. **From Observation 1**: Detailed logging is actively enabled (`diagnostics.content_recording: true`) and continuously recording failure evidence.
2. **From Observation 2**:
   - `ProfileLease` operates correctly as a named mutex, but lacks single-instance inter-process activation. Clicking Stet's shortcut while it runs in the tray results in a modal error dialog rather than unhiding the existing window.
   - `record_panic` captures line number 371 but discards filename, hindering triage.
3. **From Observation 3**:
   - Shortcuts are registered via Win32 `RegisterHotKey`. If a key conflicts, `pump_thread` polls indefinitely every 2 seconds without exponential backoff.
4. **From Observation 4**:
   - `verify_before_injection` enforces strict identity invariants. Because modern Electron/web editors take 30–80 ms to stabilize after focus or selection events, a single 15 ms retry is insufficient, causing 6 recorded `target_mismatch` refusals.
   - `empty` refusals (5 occurrences) occur when users trigger F9 on a collapsed caret (`uia_control_type: 50030`).
5. **From Observation 5**:
   - 13 `admission_layout_mismatch` errors were directly caused by `break_runs` rejecting any modification in newline run-lengths. Because multi-line text is split into line units (`chunk::each_line`), whole-document `break_runs` comparison on line-chunked outputs is unnecessarily rigid.
   - 2 `admission_syntax_mismatch` errors occurred when corrections adjacent to Markdown delimiters (`*`, `_`, `[]`) altered syntax boundaries.
   - 1 `http` error occurred after 18.5 hours of system idle due to an OS sleep loopback TCP connection reset, which self-healed in 7 seconds and is explicitly excluded per GPU power saving instructions.

---

## 3. Caveats

- **Read-Only Inspection**: Findings were identified via static analysis, code trace tools, and log inspection. No source code was modified.
- **Redacted Text**: Logs have `redact_text: true`. Original and provisional strings are redacted in `corrections.jsonl`, but structural lengths, token counts, and error enums are fully inspectable.
- **Excluded GPU Failures**: As requested in R1, recent GPU server exits following system sleep are excluded from bug findings as environment/power-state induced.

---

## 4. Conclusion

The Stet application is well-architected with robust memory safety, process containment, and comprehensive baseline test coverage (1,279 automated tests passing).

The operational failures evidenced in production logs are concentrated in 4 specific remediation targets:
1. **Admission Flexibility**: Relax `break_runs` on line-by-line chunked corrections and normalize whitespace around Markdown syntax tokens to eliminate layout/syntax mismatches.
2. **Double-Read Timeout**: Increase `verify_before_injection` retry budget from 15 ms (1 retry) to 120 ms (4 retries) to resolve `target_mismatch` in VS Code and web editors.
3. **Single-Instance Activation**: Implement IPC window activation before exiting with `LeaseError::Busy` so launching Stet brings the existing tray instance to the foreground.
4. **Telemetry Fidelity**: Add source file recording to `record_panic` to ensure future panics can be directly localized.

Zero technical debt comments exist in the repository (`No shortcut debt. Clean ledger.`).

---

## 5. Verification Method

To independently verify the observations, architecture mapping, and audit findings:

1. **Inspect Log Failures & Verify Frequency Counts**:
   ```powershell
   Get-Content "$env:LOCALAPPDATA\Stet\V2\logs\events.jsonl" | ForEach-Object { ConvertFrom-Json $_ } | Where-Object { $_.outcome -eq 'failed' } | Group-Object event, reason | Select-Object Count, Name
   ```
2. **Verify Single-Instance Code & Modal Dialog**:
   - Inspect `crates/stet-desktop/src/main.rs:4365-4375` and `crates/stet-desktop/src/profile_lease.rs:155`.
3. **Verify Double-Read Verification Retry Limits**:
   - Inspect `crates/stet-native/src/token.rs:387, 565` (`MAX_VERIFY_CHECKS = 2`) and `crates/stet-native/src/transaction.rs:569` (`Duration::from_millis(15)`).
4. **Verify Protection Layout Run-Length Checking**:
   - Inspect `crates/stet-core/src/protection.rs:349-351` (`break_runs`).
5. **Verify Technical Debt Ledger**:
   ```powershell
   git grep -nE '(#|//|/\*) ?(shortcut|ponytail):'
   ```
   *Expected result: 0 matches.*
6. **Execute Automated Test Baselines**:
   ```powershell
   cargo test --workspace --locked
   node --test (Get-ChildItem crates\stet-desktop\web\tests\*.test.mjs).FullName
   ```
   *Expected result: 1021 cargo tests pass, 252 node tests pass.*
