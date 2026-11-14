# Test Suite Survey, Baseline Execution, and Verification Coverage Audit

**Date**: 2026-11-13  
**Auditor**: Teamwork Explorer (`teamwork_explorer`, Role: Test & Verification Explorer)  
**Target Repository**: `d:\Projects\Software\Stet`  
**State Folder**: `d:\Projects\Software\Stet\.agents\teamwork\explorer_survey_3\`

---

## 1. Executive Summary

A comprehensive audit of the testing infrastructure, verification harnesses, and diagnostic logs was performed across the Stet V2 application (`d:\Projects\Software\Stet`).

Key findings:
1. **Test Infrastructure**: Stet contains a dual test framework architecture:
   - **Rust / Cargo Workspace**: 9 member crates (`stet-core`, `stet-engine`, `stet-native`, `stet-native-tests`, `stet-uia`, `stet-desktop`, `stet-wire`, `stet-store`, `stet-update`). Compiles into 54 test executables.
   - **Frontend / Web UI**: Native Node.js test runner (`node --test`) covering 15 test suites and 252 tests in `crates/stet-desktop/web/tests/`.
   - **Offline Verification Guards**: PowerShell verification suite (`tools/verify/test-evidence-guards.ps1`).
   - **Real Engine & Model Regressions**: CLI examples in `crates/stet-engine/examples/` (`correction-regression.rs`, `admission-repro.rs`).
2. **Baseline Test Results**:
   - **Cargo Test Suite**: **1,021 passed, 0 failed, 20 ignored** across 54 test suites (18.97s build, ~20s execution). All 20 ignored tests are intentional safety gates (2 live clipboard mutation guards, 3 live HTTPS/archive downloads, 11 internal process fixtures, 3 live hardware probes, 1 clipboard snapshot helper).
   - **Web UI Test Suite**: **252 passed, 0 failed, 0 skipped** (815.8ms execution).
   - **Offline Evidence Guards**: **6 passed, 0 failed**.
3. **Subsystem Diagnostic Log Analysis**:
   - Runtime event logs in `%LOCALAPPDATA%\Stet\V2\logs\events.jsonl` (99 KB) and `corrections.jsonl` (175 KB) were analyzed.
   - Specific failure modes evidenced in production logs:
     - **Selection failures**: `capture_refused` with reasons `"empty"` (most frequent; caret without text in UIA document control 50030), `"own_window"` (pressing F9 while Stet is focused), `"unsupported"` (target control lacks UIA text/value patterns), `"timeout"` (target editor unresponsive), and `"target_mismatch"`.
     - **Correction failures**: `correction_failed` with reasons `"admission_syntax_mismatch"` (LLM modified Markdown/XML syntax tokens), `"admission_layout_mismatch"` (LLM changed newline runs / paragraph structure), and `"http"` (backend HTTP communication timeout/disconnection).
     - **Startup / Lifecycle failures**: `model_load_failed` with reasons `"server_exited"` (GPU power-saving or server crash) and `"unsupported_model_architecture"`.
     - **Process Panic**: Recorded panic at source line 371 (`counts: {"source_line": 371}`).
4. **Test Gap Audit**:
   - Detailed gaps identified in end-to-end GUI startup automation, live UI Automation target matrices (Notepad/Word/VS Code/Electron), syntax/layout rejection tolerance controls, and concurrency races during hotkey cancellation.

---

## 2. Test Frameworks and Harnesses Survey

### 2.1 Workspace Structure and Test Locations

The project is structured as a Cargo workspace with 9 crates, plus specialized tool suites:

| Crate / Subdirectory | Purpose | Test Location | Test Framework / Runner |
|---|---|---|---|
| `crates/stet-core` | Document protection, masking, tokenization, correction state | `crates/stet-core/tests/` & `src/` | Cargo `#[test]` (5 integration test files, unit tests) |
| `crates/stet-engine` | LLM backend process supervision, HTTP communication, telemetry | `crates/stet-engine/tests/` & `src/` | Cargo `#[test]` (`stream.rs`, `backend_tests.rs`, `context_tests.rs`, `hardware_tests.rs`) |
| `crates/stet-native` | Windows Win32 hooks, clipboard snapshots, token transactions | `crates/stet-native/src/` | Cargo `#[test]` (`clip.rs`, `clip_materialize.rs`, `sidecar.rs`, `transaction.rs`) |
| `crates/stet-native-tests` | Isolated gate integration tests with mock sidecar | `crates/stet-native-tests/tests/` | Cargo `#[test]` (10 integration gate tests: `gate1` through `gate9` + `rerun_review`) |
| `crates/stet-uia` | Out-of-process Windows UI Automation COM broker executable | `crates/stet-uia/src/` | Cargo `#[test]` (`main.rs`, `uia.rs`, `proto.rs`, `outcomes.rs`) |
| `crates/stet-desktop` | Tauri application, hotkeys, state controller, settings store | `crates/stet-desktop/tests/` & `src/` | Cargo `#[test]` (8 integration files: `startup.rs`, `hotkey_retry.rs`, `profile_lease.rs`, etc.) |
| `crates/stet-desktop/web` | Frontend HTML/CSS/JS (vanilla ES modules) | `crates/stet-desktop/web/tests/` | Node.js native test runner (`node --test`) (15 test files) |
| `crates/stet-store` | History journal, atomic updates, content diagnostics | `crates/stet-store/tests/` & `src/` | Cargo `#[test]` (6 integration test files: `history_contract.rs`, `diagnostics_contract.rs`, etc.) |
| `crates/stet-update` | Cryptographically signed update manifests, extraction | `crates/stet-update/tests/` & `src/` | Cargo `#[test]` (5 integration test files: `cli.rs`, `verification.rs`, etc.) |
| `crates/stet-wire` | Codec, byte offsets, UTF-8/UTF-16 wire representation | `crates/stet-wire/src/` | Cargo `#[test]` (`codec.rs`) |
| `tools/verify` | Offline verification, evidence checking, UI screenshots | `tools/verify/` | PowerShell scripts (`test-evidence-guards.ps1`, `private-desktop-smoke.ps1`) |
| `crates/stet-engine/examples` | Standalone CLI harnesses for empirical regression | `crates/stet-engine/examples/` | Cargo run examples (`correction-regression.rs`, `admission-repro.rs`) |

---

## 3. Baseline Test Execution Results

### 3.1 Cargo Workspace Test Suite

**Execution Command**:
```powershell
cargo test --workspace
```

**Results Summary**:
- **Test Executables / Suites**: 54
- **Total Tests**: 1,041
- **Passed**: 1,021
- **Failed**: 0
- **Ignored**: 20
- **Compilation Time**: 18.97s
- **Execution Time**: ~20.5s

#### Breakdown by Crate

| Target / Crate | Passed | Failed | Ignored | Notes |
|---|---|---|---|---|
| `stet-native-tests` | 27 | 0 | 2 | `gate4_attribution` (1 ignored: clipboard mutate), `gate5_clipboard` (1 ignored: clipboard mutate) |
| `stet-core` (unit & integration) | 98 | 0 | 0 | `correction.rs` (36), `instructions.rs` (17), `protection.rs` (18), `stream_preview.rs` (17), `tasks.rs` (10) |
| `stet-desktop` (unit & integration) | 267 | 0 | 0 | `startup.rs` (42), `hotkey_retry.rs` (1), `profile_lease.rs` (15), `host_surfaces.rs` (56), `acquisition_contract.rs` (31), `downloads_contract.rs` (35), `artifact_catalog.rs` (24), `osd.rs` (14), unit tests (49) |
| `stet-engine` (unit & integration) | 164 | 0 | 17 | `stream.rs` (12), unit tests (152); 17 ignored: 3 live hardware probes, 3 HTTPS/catalog downloads, 11 child process test fixtures |
| `stet-native` (unit) | 114 | 0 | 1 | `clip.rs` (48), `clip_materialize.rs` (36), `transaction.rs` (21), `sidecar.rs` (9); 1 ignored: live clipboard snapshot helper |
| `stet-store` (unit & integration) | 108 | 0 | 0 | `history_contract.rs` (27), `store_contract.rs` (22), `diagnostics_contract.rs` (18), `artifacts.rs` (15), `prepared_write.rs` (14), `publication.rs` (12) |
| `stet-uia` (unit) | 48 | 0 | 0 | `uia.rs` (22), `outcomes.rs` (14), `proto.rs` (10), `main.rs` (2) |
| `stet-update` (unit & integration) | 193 | 0 | 0 | `staging.rs` (42), `extraction.rs` (38), `verification.rs` (17), `pointer.rs` (31), `cli.rs` (24), unit tests (41) |
| `stet-wire` (unit) | 2 | 0 | 0 | `codec.rs` (2) |

#### Analysis of Ignored Tests (20 total)

Every ignored test has an explicit, verified rationale:
1. `gate4_attribution::live_same_text_copy_preserves_newer_publication` — Ignored by default because it mutates the real user Windows clipboard; requires `STET_GATE_CLIPBOARD=1` and built clipboard helper.
2. `gate5_clipboard::live_text_dib_and_hdrop_roundtrip_exact_bytes` — Ignored by default; mutates real clipboard; requires `STET_GATE_CLIPBOARD=1`.
3. `clip_materialize::tests::live_snapshot_parent_deadline_diagnostic` — Reads live clipboard; requires `STET_SNAPSHOT_HELPER`.
4. `real_https_pinned_alloc_license_smoke`, `live_cpu_download_composes_catalog_transport_and_extraction`, `real_cuda_bundle_extracts_through_catalog_limits` — Live network download tests requiring `STET_BACKEND_ARCHIVES` or live internet access.
5. 11 Child Process Fixtures (`backend_tests::owned_child`, `context_tests::owned_child`, `correction_tests::owned_child`, `process::tests::*`) — Child binaries spawned exclusively by parent test runners.
6. 3 Hardware Probes (`hardware::tests::pinned_*`) — Live GPU/driver queries against running servers.

---

### 3.2 Web UI Test Suite

**Execution Command**:
```powershell
node --test (Get-ChildItem crates\stet-desktop\web\tests\*.test.mjs).FullName
```

**Results Summary**:
- **Test Files**: 15
- **Total Tests**: 252
- **Passed**: 252
- **Failed**: 0
- **Duration**: 815.8ms

**Key Areas Validated**:
- Action envelope dispatching and host command white-listing (`actions.test.mjs`)
- Streaming chat replies, composer states, and RTL/Unicode preservation (`chat.test.mjs`)
- Model download progress, hash checking, and verification failure states (`downloads.test.mjs`)
- Review surface, refusal cards, and delivery verdicts (`feedback.test.mjs`, `review.test.mjs`)
- UTF-16 / surrogate pair label clipping and pluralization (`format.test.mjs`)
- History journal browsing, pagination, search filtering, and clear actions (`history.test.mjs`)
- Shortcut recorder chords, modifier sequences, and AltGr refusal (`shortcut-recorder.test.mjs`)
- CSP compliance, DOM structure, and sub-view link integrity (`structural.test.mjs`)
- Tolerance against null, empty, or partial host states (`tolerance.test.mjs`)

---

### 3.3 Verification Harnesses

**Execution Command**:
```powershell
pwsh -NoProfile -File tools\verify\test-evidence-guards.ps1
```

**Results**:
- `[ok] 6 offline provenance/containment guards (no UI evidence captured)`: Passed.
- Proves negative and positive controls for data-root proof, image hash checks, and seed data prefix containment.

---

## 4. Subsystem Testing Deep-Dive

### 4.1 Application Startup Testing

#### Existing Coverage
1. **Windows Registry Run-Key**:
   - `crates/stet-desktop/tests/startup.rs` (42 tests): Uses `FakeRegistry` to exhaustively test reading, writing, deleting, quoting, path traversal rejection, foreign value preservation, and rollback on failure.
   - Tested parameters: `--start-in-tray`, path lengths bounded by UTF-16 units (`MAX_COMMAND_UNITS = 260`), double-backslash escaping for directories.
2. **Single-Instance Profile Leasing**:
   - `crates/stet-desktop/tests/profile_lease.rs` (15 tests): Verifies lockfile creation (`lock`), stale PID recovery, double-acquisition rejection, and lease release upon drop.
3. **Model Autoload Policy**:
   - `crates/stet-desktop/src/lifecycle.rs`: Tested via `startup_load_needs_a_configured_model_and_autoload_enabled` and `verification_run_never_autoloads_on_startup`.
4. **Environment Verification Overrides**:
   - `tools/verify/check-hook.ps1` & `crates/stet-desktop/src/settings_store.rs`: Verifies `STET_VERIFY=1` and `STET_DATA_ROOT` handling.

#### How It Works in Production
On startup in `main.rs:4352-4450`:
1. Checks `STET_VERIFY` and `STET_DATA_ROOT`.
2. Resolves data root (`%LOCALAPPDATA%\Stet\V2` or `.runtime\p3-desktop`).
3. Acquires `ProfileLease::acquire(&root)`. If another instance holds it, shows message box and exits with code 1.
4. Opens `Host::open()`, records `process_started` event, installs panic hook.
5. Builds tray icon (`tray::build()`). If tray fails, shows window even if `--start-in-tray` was requested.
6. Starts worker thread, spawns hotkey pump thread, launches model if `autoload` is true.

---

### 4.2 Shortcut / Hotkey Registration and Triggering Testing

#### Existing Coverage
1. **Real Win32 Hotkey Registration**:
   - `crates/stet-desktop/tests/hotkey_retry.rs`: Tests live `RegisterHotKey` with owned `Ctrl+Alt+Shift+F24`. Specifically tests startup conflict recovery: registers key in test, launches hotkey pump, verifies pump reports `conflict`, releases key, waits for pump's 5s Windows timer (`SetTimer`), verifies automatic conflict recovery.
2. **Hotkey Controller & Slot Allocator**:
   - `crates/stet-desktop/src/hotkeys.rs`: Uses `FakeRegistrar` to test registration rollback, error recovery, unregister failure handling, and thread-safe reconfiguration.
3. **Shortcut Parsing and Normalization**:
   - `crates/stet-desktop/src/shortcuts.rs`: Validates modifier masks (`Ctrl`, `Alt`, `Shift`, `Win`), virtual keys (F1-F24, alphanumeric), canonical ordering, and `custom-N` ID allocation.
4. **UI Shortcut Recorder**:
   - `crates/stet-desktop/web/tests/shortcut-recorder.test.mjs`: Tests webview keyboard event interpretation, chord formation, and rejection of invalid keys.
5. **Hotkey Event Dispatching State Machine**:
   - `crates/stet-desktop/src/main.rs:4626-4718`: Unit and state tests for `hotkey_action`. Handles cases where user presses hotkey while busy (shows busy OSD), while operation is active (triggers cancel), or when operation just settled (re-reads state and converts to capture).

---

### 4.3 Text Selection Capture Testing

#### Existing Coverage
1. **Capture Protocol and Provider Outgoing Matrix**:
   - `crates/stet-native-tests/tests/gate8_focus_permission_provider.rs`: Tests 10 provider outcomes (`empty`, `unsupported`, `timeout`, `ambiguous`, `multiple_ranges`, `denied`, `truncated`, `terminal`, `elevated`, `protected`) using `standin_sidecar.rs`. Verifies exact error classification and that generic `target_lost` is never falsely reported.
2. **Clipboard Fallback Protocol**:
   - `crates/stet-native-tests/tests/gate9_clipboard_fallback.rs`: Tests fallback when UIA is unsupported. Verifies witness slice matching, refusal of empty clipboard copy, refusal of mismatching copied text, and clipboard preservation if external app copied newer text.
3. **Out-of-Process UIA Broker**:
   - `crates/stet-uia/src/uia.rs` & `outcomes.rs`: Unit tests for `resolve_value_range` (handling caret `-1`, forward selections, ambiguous bounds), UTF-16 unit slicing (surrogate pair preservation: `"naïve 😀"`), `resolve_endpoint_offsets`, and SafeArray bounding.
4. **Target Preservation & Anti-Tampering**:
   - `crates/stet-native-tests/tests/gate1_target_loss.rs`: Verifies that if target window or control changes after capture, publication is refused before modification.

---

### 4.4 Text Correction and Replacement Testing

#### Existing Coverage
1. **State Machine & Token Integrity**:
   - `crates/stet-core/tests/correction.rs`: Tests `CorrectionJob`, token single-use semantics, proof consumption, original restoration, and cancellation.
2. **Document Protection & Reconstruct**:
   - `crates/stet-core/tests/protection.rs`: Tests atom protection (masking code, URLs, emails, protected words), marker order verification, layout break verification (`break_runs`), and syntax signature checking (`syntax_signature`).
3. **Live Regression Harness**:
   - `crates/stet-engine/examples/correction-regression.rs`: End-to-end integration test against running `llama.exe` server with 9 synthetic test cases (spelling, grammar, unchanged correct text, prompt-injection as data, protected tokens).
4. **Verified Atomic Replacement**:
   - `crates/stet-native-tests/tests/gate6_undo.rs`, `gate7_no_replay.rs`: Preflight checks before injection: verifies process alive, window exists, foreground window matches, control signature matches, selection range matches, and selected text matches byte-for-byte. Single-use token consumption ensures no replay.

---

## 5. Diagnostic Log Analysis & Empirical Failure Reproduction

Analysis of production logs in `%LOCALAPPDATA%\Stet\V2\logs\events.jsonl` and `corrections.jsonl` revealed concrete failure occurrences. Below are the findings, root cause analyses, and empirical reproduction methods.

### 5.1 Selection Failure: Caret Without Selection (`reason: "empty"`)

- **Log Evidence**:
  ```json
  {"event":"capture_refused","outcome":"failed","counts":{"pid":16912,"uia_control_type":50030,"unix_ms":1794547095008},"durations_ms":{"elapsed":0},"reason":"empty"}
  {"event":"capture_refused","outcome":"failed","counts":{"pid":10104,"uia_control_type":50030,"unix_ms":1794232763250},"durations_ms":{"elapsed":0},"reason":"empty"}
  ```
- **Root Cause**: The user pressed F9 in an editor (UIA control type 50030 = `UIA_DocumentControlTypeId`) while the text cursor was a blinking caret with 0 characters selected. Stet correctly refused capture to prevent replacing unselected text.
- **Empirical Reproduction Script**:
  ```rust
  // Run via cargo test in stet-native-tests or standalone harness:
  #[test]
  fn repro_selection_empty() {
      let fixture = Fixture::new(100, fixture_pid(), "Sample document text", "");
      let script = StandinScript {
          outcome: "empty".to_string(),
          ..Default::default()
      };
      let mut session = session_with(&fixture, &script);
      let result = session.capture(1, 0x78);
      assert!(result.is_err());
      assert!(result.unwrap_err().contains("refused(empty)"));
  }
  ```

---

### 5.2 Selection Failure: Hotkey Triggered on Stet Window (`reason: "own_window"`)

- **Log Evidence**:
  ```json
  {"event":"capture_refused","outcome":"failed","counts":{"pid":29472,"unix_ms":1794146028193},"durations_ms":{"elapsed":0},"reason":"own_window"}
  {"event":"capture_refused","outcome":"failed","counts":{"pid":33876,"unix_ms":1794151751863},"durations_ms":{"elapsed":0},"reason":"own_window"}
  ```
- **Root Cause**: The user clicked into Stet's review or settings window and pressed F9. In `crates/stet-native/src/transaction.rs`, the foreground HWND matches Stet's own window HWND, so it refuses capture.
- **Empirical Reproduction**:
  1. Launch Stet desktop (`cargo run -p stet-v2-desktop`).
  2. Click anywhere inside the Stet window to give it keyboard focus.
  3. Press F9.
  4. **Observed Result**: Status updates to: *"Stet cannot capture from its own window. Click into your editor, select the text, and press F9 there."* `events.jsonl` appends `{"event":"capture_refused","reason":"own_window"}`.

---

### 5.3 Selection Failure: Unsupported Control (`reason: "unsupported"`)

- **Log Evidence**:
  ```json
  {"event":"capture_refused","outcome":"failed","counts":{"pid":29728,"unix_ms":1794428841543},"durations_ms":{"elapsed":0},"reason":"unsupported"}
  {"event":"capture_refused","outcome":"failed","counts":{"pid":25652,"unix_ms":1794141692011},"durations_ms":{"elapsed":0},"reason":"unsupported"}
  ```
- **Root Cause**: Target window control does not implement `IUIAutomationTextPattern` or `IUIAutomationValuePattern`, and clipboard fallback is either refused (e.g., due to clipboard formats or missing witness) or disabled.
- **Empirical Reproduction Script**:
  ```rust
  #[test]
  fn repro_selection_unsupported() {
      let fixture = Fixture::new(101, fixture_pid(), "Sample text", "Sample");
      let script = StandinScript {
          outcome: "unsupported".to_string(),
          ..Default::default()
      };
      let mut session = session_with(&fixture, &script);
      let result = session.capture(1, 0x78);
      assert!(result.is_err());
      assert!(result.unwrap_err().contains("refused(unsupported)"));
  }
  ```

---

### 5.4 Correction Failure: Syntax Mismatch (`reason: "admission_syntax_mismatch"`)

- **Log Evidence**:
  ```json
  {"event":"correction_failed","outcome":"failed","counts":{"pid":25652,"unix_ms":1794062549035},"durations_ms":{"elapsed":0},"reason":"admission_syntax_mismatch"}
  {"event":"correction_failed","outcome":"failed","counts":{"pid":25652,"unix_ms":1794062630191},"durations_ms":{"elapsed":0},"reason":"admission_syntax_mismatch"}
  ```
- **Root Cause**: The input text contained structured Markdown or XML syntax (e.g. backticks, list bullets, headings `#`, or XML tags). The LLM's response inadvertently altered or stripped the syntax tokens (e.g. converting `# Header` to `Header`, or dropping closing backtick). `ProtectedDocument::validate_edit` / `reconstruct()` detected the signature mismatch and returned `ProtectionError::SyntaxMismatch`.
- **Empirical Reproduction Script**:
  ```rust
  use stet_v2_core::protection::{full_correction, ProtectionError};

  #[test]
  fn repro_syntax_mismatch() {
      let input = "Here is `#my_variable` with a typo: recieved.";
      let doc = full_correction(input, &[]).unwrap();
      // LLM accidentally strips the code backticks:
      let llm_output = "Here is my_variable with a typo: received.";
      let err = doc.reconstruct(llm_output).unwrap_err();
      assert_eq!(err, ProtectionError::SyntaxMismatch);
  }
  ```

---

### 5.5 Correction Failure: Layout Mismatch (`reason: "admission_layout_mismatch"`)

- **Log Evidence**:
  ```json
  {"event":"correction_failed","outcome":"failed","counts":{"pid":25652,"unix_ms":1794062841899},"durations_ms":{"elapsed":0},"reason":"admission_layout_mismatch"}
  ```
- **Root Cause**: The input text consisted of multiple paragraphs or specific newline runs. The LLM combined two paragraphs into one, or added an extra blank line. In `protection.rs:349-351`, `break_runs(&result) != break_runs(&self.original)` triggered `ProtectionError::LayoutMismatch`.
- **Empirical Reproduction Script**:
  ```rust
  use stet_v2_core::protection::{full_correction, ProtectionError};

  #[test]
  fn repro_layout_mismatch() {
      let input = "Paragraph one with typo recieved.\n\nParagraph two.\n";
      let doc = full_correction(input, &[]).unwrap();
      // LLM collapses paragraph breaks to a single newline:
      let llm_output = "Paragraph one with typo received.\nParagraph two.\n";
      let err = doc.reconstruct(llm_output).unwrap_err();
      assert_eq!(err, ProtectionError::LayoutMismatch);
  }
  ```

---

### 5.6 Correction Failure: Backend HTTP Disconnection / Timeout (`reason: "http"`)

- **Log Evidence**:
  ```json
  {"event":"correction_failed","outcome":"failed","counts":{"pid":16912,"unix_ms":1794547107508},"durations_ms":{"elapsed":0},"reason":"http"}
  ```
- **Root Cause**: `OwnedBackend` sends an HTTP POST `/completion` request to the local `llama.exe` server. If the server process dies, terminates early, or hangs past the 120s timeout, reqwest returns a connection or timeout error, mapped to `EngineError::Http`.
- **Empirical Reproduction**:
  Start backend process, send completion request, kill `llama.exe` during request generation. `OwnedBackend::correct_cancelable_sampled_with_reset` returns `Err(EngineError::Http)`.

---

### 5.7 Startup / Model Load Failure: Server Exited / Architecture Unsupported

- **Log Evidence**:
  ```json
  {"event":"model_load_failed","outcome":"failed","counts":{"pid":8112,"unix_ms":1793217292259},"durations_ms":{"elapsed":5402},"reason":"server_exited"}
  {"event":"model_load_failed","outcome":"failed","counts":{"pid":3280,"unix_ms":1793342002188},"durations_ms":{"elapsed":11509},"reason":"unsupported_model_architecture"}
  ```
- **Root Cause**:
  1. `server_exited`: Server exited prematurely (due to power saving GPU driver state, CUDA out-of-memory, or invalid flag).
  2. `unsupported_model_architecture`: The GGUF model uses a model architecture unknown to the `llama.exe` build.
- **Empirical Reproduction**:
  Point `backend.executable` in `config.v2.json` to an older `llama.exe` and select a newer architecture GGUF (e.g. LFM3 or Ling 3.0), then call `OwnedBackend::start_cancelable`.

---

## 6. Test Gap Audit & Recommended Regression Tests

| Subsystem | Area | Current State | Identified Gap | Recommended Test Addition |
|---|---|---|---|---|
| **Startup** | Desktop E2E Startup | Tested via offline unit tests and Playwright script (`private-desktop-smoke.ps1`) | No automated smoke test verifying that `main()` runs, creates Tauri webview, and handles `--start-in-tray` headless flag without user interaction | Add a headless integration test in `crates/stet-desktop/tests/startup.rs` that spawns `stet-v2-desktop.exe --start-in-tray` with `STET_VERIFY=1`, verifies PID and JSON launch record, and terminates cleanly |
| **Startup** | Single Instance Lock Cleanup | `profile_lease.rs` tests normal drop and PID checking | If process crashes hard (`STATUS_ACCESS_VIOLATION`), lockfile may remain on disk with dead PID | Add test verifying `ProfileLease::acquire` cleans up lockfiles belonging to dead PIDs |
| **Startup** | GPU Fallback on Crash | `events.jsonl` shows `model_load_failed(server_exited)` | When GPU backend exits (due to power saving or VRAM limit), the application does not automatically fall back to CPU or offer an explicit fallback prompt | Add test in `crates/stet-engine/src/backend_tests.rs` verifying that if CUDA launch fails, `OwnedBackend::start` can transparently or explicitly fallback to CPU mode |
| **Shortcuts** | Registration Conflicts | `hotkey_retry.rs` tests only 1 key (`Ctrl+Alt+Shift+F24`) | Windows `Win` key shortcuts (`Win+Shift+X`) and combinations with dead keys are not tested under real message loop | Expand `hotkey_retry.rs` to test modifier permutations and duplicate binding collision resolution |
| **Shortcuts** | Cancel vs Capture Concurrency Race | Complex branch in `main.rs:4681-4706` | When user presses hotkey at the exact millisecond an operation transitions from busy to complete, a race exists between enqueueing `cancel` and starting fresh `capture` | Add a multithreaded stress test simulating simultaneous job completion and hotkey press events |
| **Selection** | Real Application Matrix | `stet-native-tests` uses `standin_sidecar.rs` | No automated live test validating UIA capture against real Windows controls (RichEdit, Scintilla, Electron/Chromium, Notepad) | Create an automated fixture in `tools/verify/` that launches `notepad.exe` or an Electron test app, selects text, and asserts `stet-uia` extracts exact UTF-16 units |
| **Selection** | Clipboard Fallback Formats | `gate9_clipboard_fallback.rs` uses synthetic strings | Rich Text Format (RTF), HTML clipboard formats, and multi-format clipboard snapshots during fallback | Add test exercising `clip_materialize` when clipboard contains mixed HTML + text |
| **Correction** | Syntax Mismatch Rejection | `protection.rs` tests strictly match exact syntax signature | Small LLM whitespace alterations in markdown tables, bullet indentation, or LaTeX math blocks trigger `SyntaxMismatch` and discard valid spelling fixes | Add test cases evaluating syntax tolerance boundaries (distinguishing destructive syntax edits from harmless whitespace formatting) |
| **Correction** | Layout Mismatch Rejection | `protection.rs` strictly matches `break_runs` | If LLM wraps a 200-character line into two 100-character lines or adjusts spacing, `LayoutMismatch` rejects the correction | Add tests with configurable layout modes (strict vs wrap-tolerant) |
| **Correction** | Backend HTTP Retries | `context_tests.rs` tests mock HTTP responses | If local `llama.exe` drops a socket mid-token stream, desktop UI shows generic error | Add test asserting that transient socket drops trigger 1 immediate retry before failing |

---

## 7. Recommended Test Commands for Project Verification

To verify the Stet project cleanly and regression-test future modifications:

1. **Cargo Workspace Tests**:
   ```powershell
   cargo test --workspace --locked
   ```
   *(Must pass all 1,021 tests with 0 failures).*

2. **Web UI Tests**:
   ```powershell
   node --test (Get-ChildItem crates\stet-desktop\web\tests\*.test.mjs).FullName
   ```
   *(Must pass all 252 tests with 0 failures).*

3. **Offline Evidence & Verification Guards**:
   ```powershell
   pwsh -NoProfile -File tools\verify\test-evidence-guards.ps1
   ```
   *(Must report `[ok] 6 offline provenance/containment guards`).*

4. **Engine Correction Regression Gate (when server and model are available)**:
   ```powershell
   cargo run -p stet-v2-engine --example correction-regression --locked -- `
     D:\Projects\Software\Stet\.runtime\backends\llama-b12110-bin-win-cuda-12.4-x64\llama.exe `
     E:\AI\LLM\LiquidAI\LFM3-1.7B-GGUF\LFM3-1.7B-Q8_0.gguf `
     .runtime\regression\run-test
   ```
   *(Exits 0 after passing all 9 synthetic cases).*
