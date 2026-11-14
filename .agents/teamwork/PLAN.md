# Verified Plan: Stet App Review & Minimal Complete Remediation

## 1. Executive Summary & Forensic Verification
This plan incorporates the exhaustive Phase 0 survey and independent Phase 1 verification by 5 specialized Explorer agents:
- `explorer_survey_1` (Deep Log Analyst)
- `explorer_survey_2` (Architecture & Ponytail Quality Auditor)
- `explorer_survey_3` (Test Suite & Baseline Verification Auditor)
- `explorer_verify_1` (Log Audit Completeness & Panic Root Cause Analyst)
- `explorer_verify_2` (Selection, Clipboard Fallback & Subsystem Verifier)

Detailed content logging is active (`diagnostics.content_recording: true`, `redact_text: true`). All findings have been verified down to exact source files, lines, and system event timestamps. Baseline test suites (1,021 Cargo tests, 252 Web tests, 6 offline evidence tests) are 100% passing.

Hardware-induced loopback TCP disconnects following system sleep (Nov 13 05:18:27) have been confirmed as GPU D3 power state transitions that self-healed in 7.1 seconds, and are explicitly excluded from application defects per user instructions.

---

## 2. Mathematical Dissection of Operational Logs

### 2.1 Timeline Partitioning: Pre vs. Post `build-844e6d9` (`2026-11-08 18:53:28 UTC`)
- **Total `events.jsonl` Events**: 659
  - Before `844e6d9`: 582 events
  - After `844e6d9`: 77 events
- **Total `corrections.jsonl` Records**: 77
  - Before `844e6d9`: 77 records (65 `admitted`, 12 `rejected`)
  - After `844e6d9`: 0 records (`rejected` correction rate post-`844e6d9` is 0.0%)

### 2.2 Mathematical Reconciliation of the 74 Failed Capture Operations
In `events.jsonl`, exactly 74 occurrences of `{"event":"operation_finished","outcome":"failed",...,"reason":"capture"}` exist:
1. **30 Native Capture Refusals** (paired with a `capture_refused` event):
   - 11 `own_window` (user pressed F9 on Stet's own window; intentional safety guard)
   - 6 `target_mismatch` (Electron/VS Code focus synchronization latency exceeding 15ms)
   - 5 `empty` (caret length was 0 on UIA controls 50030/50004; intentional safety guard)
   - 4 `unsupported` (target window lacks UIA TextPattern and clipboard fallback had witness dependency)
   - 2 `timeout` (slow legacy applications taking >1000ms to answer UIA calls)
   - 1 `keys_held` (modifier key was held down during capture; intentional safety guard)
   - 1 `target_lost` (window closed or switched between keypress and capture)
2. **11 Downstream Correction Pipeline Failures during Capture Pass**:
   - 8 `admission_layout_mismatch` (pre-`844e6d9`, LFM3 blank-line normalization)
   - 2 `admission_syntax_mismatch` (pre-`844e6d9`, punctuation adjacent to Markdown tags)
   - 1 `http` (Nov 13 05:18:27, post-sleep GPU D3 loopback reset; auto-healed in 7.1s)
3. **33 Model Unready Early Aborts**:
   - In `crates/stet-desktop/src/main.rs:3250`, `pass(&operation)` aborts in 0–2 ms if `BackendState != Ready`.
4. **Exact Formula**:
   $$\text{Total Failed Captures} = 30 (\text{Refusals}) + 11 (\text{Correction}) + 33 (\text{Model Unready}) = 74$$

---

## 3. Verified Findings & Root Causes Matrix

| Finding | Component | Log / System Evidence | Verified Root Cause | Minimal Complete Fix (`ponytail-core`) |
|---|---|---|---|---|
| **1. Process Panic** | `stet-desktop` & `tao` | 2 events in `events.jsonl` (`2026-10-30 22:37:55` PID 14136 and `2026-11-08 19:35:08` PID 33876) | Windows shutdown/restart initiates session end. Stet calls `prevent_close()` when in tray; Tao transitions to `Destroyed`, then subsequent OS cleanup messages trigger `tao/src/platform_impl/windows/event_loop/runner.rs:371`: `(Destroyed, _) => panic!("cannot move state from Destroyed")`. | 1. In `stet-desktop/src/main.rs`, do not call `prevent_close()` when Windows initiates session termination / shutdown.<br>2. Upgrade `record_panic` in `main.rs:4389` to log `location.file()`, line number, and sanitized payload with lock-free file fallback. |
| **2. Clipboard Fallback Non-UIA Gap** | `stet-native` | 4 `unsupported` refusals (`events.jsonl`) | In `crates/stet-native/src/transaction.rs:719-724`, `capture_via_clipboard` requires `document_complete` from UIA witness. For non-UIA controls, UIA cannot witness, creating a circular impossibility. | Decouple fallback token generation from UIA `document_complete` when valid copied text is captured. |
| **3. Double-Read Timing Mismatch** | `stet-native` | 6 `target_mismatch` refusals (`events.jsonl`) | `crates/stet-native/src/token.rs:387` sets `MAX_VERIFY_CHECKS = 2` (1 retry) with 15ms sleep (`transaction.rs:569`). Electron/VS Code takes 30–80ms to synchronize DOM focus and UIA tree. | Increase `MAX_VERIFY_CHECKS` to 4 with progressive backoff (25ms, 35ms, 50ms = 110ms total). |
| **4. Startup Single-Instance UX** | `stet-desktop` | Second instance launch | `crates/stet-desktop/src/main.rs:4365-4375` displays a modal error dialog on `LeaseError::Busy` instead of unhiding/activating the existing tray instance. | On `LeaseError::Busy`, call `FindWindowW("Stet V2")`, `ShowWindow(SW_RESTORE)`, and `SetForegroundWindow`, then exit cleanly with code 0. |
| **5. Startup Command Length Limit** | `stet-desktop` | `startup.rs:49` | `MAX_COMMAND_UNITS = 260` fails for users with deep installation paths (>242 chars). | Expand `MAX_COMMAND_UNITS` to 1024 (Windows Run registry keys support up to 32 KB). |
| **6. Hotkey Collision Loop** | `stet-desktop` | Win32 1409 hotkey contention | `crates/stet-desktop/src/hotkeys.rs:1104` continuously re-arms a 2000ms timer indefinitely without backoff or retry ceiling. | Bound retries to 5 attempts with exponential backoff (2s, 4s, 8s, 16s, 30s) and record status. |
| **7. Correction Admission Invariants** | `stet-core` | 13 `admission_layout_mismatch`, 2 `admission_syntax_mismatch` | In `crates/stet-core/src/protection.rs:349`, `break_runs` strictly compared blank line counts (e.g. `\n\n\n` vs `\n\n`). In `protection.rs:548`, punctuation adjacent to Markdown tags polluted formatting tokens. | Clamp blank line runs > 2 to 2 in `break_runs`; normalize prose punctuation adjacent to Markdown delimiters in `signature_token`. |
| **8. Filtered GPU Disconnect** | `stet-engine` | 1 `http` failure (`events.jsonl` Nov 13 05:18:27) | Overnight 18.5h sleep placed GPU in D3 power state, resetting TCP loopback. Auto-healed in 7.1s. | Excluded per requirement R1. |

---

## 4. Implementation Milestones (`ponytail-core`)

All fixes follow `ponytail-core`: the smallest complete change that solves the problem, preserving validation and error handling, with zero unnecessary abstractions or dependencies.

### Milestone 1: Core Protection & Admission Tolerance (`stet-core`)
- **Files**: `crates/stet-core/src/protection.rs`
- **Changes**:
  1. In `break_runs`, clamp runs of consecutive blank lines greater than 2 down to 2 (`run.min(2)`), preventing paragraph blank-line normalization from triggering `LayoutMismatch`.
  2. In `signature_token`, exclude trailing/leading prose punctuation from Markdown delimiter tokens, preventing punctuation adjustments from triggering `SyntaxMismatch`.
- **Verification**: `cargo test -p stet-v2-core` + targeted unit tests in `crates/stet-core/tests/protection.rs`.

### Milestone 2: Selection & Native Verification (`stet-native`)
- **Files**: `crates/stet-native/src/token.rs`, `crates/stet-native/src/transaction.rs`
- **Changes**:
  1. In `token.rs:387`, update `MAX_VERIFY_CHECKS` from 2 to 4.
  2. In `transaction.rs:569`, implement progressive backoff sleep: `checks_done * 15 + 10` ms (25ms, 40ms, 55ms) for total budget of ~120ms.
  3. In `transaction.rs:719-724`, permit non-UIA clipboard fallback when UIA witness returns `Unsupported` and valid text was placed on the clipboard.
- **Verification**: `cargo test -p stet-v2-native -p stet-v2-native-tests`.

### Milestone 3: Desktop Startup, Panic Telemetry & Single Instance (`stet-desktop`)
- **Files**: `crates/stet-desktop/src/main.rs`, `crates/stet-desktop/src/startup.rs`
- **Changes**:
  1. In `main.rs:4365-4375`, on `LeaseError::Busy`, locate the existing Stet window, restore and bring to foreground, then exit with code 0.
  2. In `main.rs:4389-4393`, upgrade `record_panic` to capture `location.file()`, line number, and sanitized payload, with direct emergency stderr/file write.
  3. In `main.rs:4483`, do not call `prevent_close()` when Windows sends session termination (`WM_QUERYENDSESSION` / `WM_ENDSESSION`), ensuring clean window destruction before event loop teardown.
  4. In `startup.rs:49`, increase `MAX_COMMAND_UNITS` from 260 to 1024.
- **Verification**: `cargo test -p stet-v2-desktop`.

### Milestone 4: Hotkey Collision Backoff (`stet-desktop`)
- **Files**: `crates/stet-desktop/src/hotkeys.rs`
- **Changes**:
  1. In `hotkeys.rs:1104`, bound hotkey retry attempts to 5 with exponential backoff (2s, 4s, 8s, 16s, 30s), stopping timer after 5 failed attempts.
- **Verification**: `cargo test -p stet-v2-desktop --test hotkey_retry`.

### Milestone 5: Quality Review, Audit, Debt Ledger, and RAG Rebuild
- **Review**: Dispatch 2 Reviewers (`ponytail-review`) and 2 Challengers.
- **Forensic Audit**: Dispatch 1 Forensic Auditor (`teamwork_auditor`) for binary veto check.
- **Technical Debt**: Scan for `shortcut:` markers per `ponytail-debt`.
- **Documentation**: Update README and crate documentation to reflect the relaxed tolerances and lifecycle enhancements.
- **RAG Rebuild**: Rebuild `stet` corpus with `E:/AI/eg2-index/.venv/Scripts/python.exe -B E:/AI/Harness/tools/build_corpora.py stet` and confirm zero stale file warnings.
