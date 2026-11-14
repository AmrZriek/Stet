# Handoff Report — Test Suite Survey, Baseline Execution, and Verification Coverage Audit

**Agent Identity**: `teamwork_explorer` (Role: Test & Verification Explorer)  
**State Folder**: `d:\Projects\Software\Stet\.agents\teamwork\explorer_survey_3\`  
**Target Repository**: `d:\Projects\Software\Stet`  
**Handoff Type**: Hard (Task Complete)

---

## 1. Observation

1. **Cargo Workspace Tests**:
   - Command: `cargo test --workspace`
   - Result:
     ```
     Total suites: 54, Passed: 1021, Failed: 0, Ignored: 20
     ```
   - Build duration: 18.97s; execution duration: ~20.5s.
   - All 20 ignored tests are deliberate:
     - 2 clipboard tests requiring `STET_GATE_CLIPBOARD=1` to prevent mutating user clipboard (`gate4_attribution.rs:18`, `gate5_clipboard.rs:10`).
     - 3 live HTTPS/archive backend download tests requiring explicit archives (`stream.rs:25`, `acquisition_contract.rs:40`).
     - 11 child process test fixtures (`backend_tests.rs`, `context_tests.rs`, `process.rs`).
     - 3 live hardware probes (`hardware.rs:364`).
     - 1 clipboard snapshot helper diagnostic test (`clip_materialize.rs:1061`).

2. **Web UI Test Suite**:
   - Command: `node --test (Get-ChildItem crates\stet-desktop\web\tests\*.test.mjs).FullName`
   - Result:
     ```
     ℹ tests 252
     ℹ suites 0
     ℹ pass 252
     ℹ fail 0
     ℹ cancelled 0
     ℹ skipped 0
     ℹ todo 0
     ℹ duration_ms 815.8368
     ```

3. **Offline Evidence Guards**:
   - Command: `pwsh -NoProfile -File tools\verify\test-evidence-guards.ps1`
   - Result: `[ok] 6 offline provenance/containment guards (no UI evidence captured)`.

4. **Production Diagnostic Logs (`%LOCALAPPDATA%\Stet\V2\logs\events.jsonl` & `corrections.jsonl`)**:
   - **Selection Failures**:
     - Verbatim log line: `{"event":"capture_refused","outcome":"failed","counts":{"pid":16912,"uia_control_type":50030,"unix_ms":1794547095008},"durations_ms":{"elapsed":0},"reason":"empty"}`
     - Verbatim log line: `{"event":"capture_refused","outcome":"failed","counts":{"pid":29472,"unix_ms":1794146028193},"durations_ms":{"elapsed":0},"reason":"own_window"}`
     - Verbatim log line: `{"event":"capture_refused","outcome":"failed","counts":{"pid":29728,"unix_ms":1794428841543},"durations_ms":{"elapsed":0},"reason":"unsupported"}`
     - Verbatim log line: `{"event":"capture_refused","outcome":"failed","counts":{"pid":33876,"unix_ms":1794151828657},"durations_ms":{"elapsed":0},"reason":"timeout"}`
     - Verbatim log line: `{"event":"capture_refused","outcome":"failed","counts":{"pid":28684,"unix_ms":1794050669793},"durations_ms":{"elapsed":0},"reason":"target_mismatch"}`
   - **Correction Failures**:
     - Verbatim log line: `{"event":"correction_failed","outcome":"failed","counts":{"pid":25652,"unix_ms":1794062549035},"durations_ms":{"elapsed":0},"reason":"admission_syntax_mismatch"}`
     - Verbatim log line: `{"event":"correction_failed","outcome":"failed","counts":{"pid":25652,"unix_ms":1794062841899},"durations_ms":{"elapsed":0},"reason":"admission_layout_mismatch"}`
     - Verbatim log line: `{"event":"correction_failed","outcome":"failed","counts":{"pid":16912,"unix_ms":1794547107508},"durations_ms":{"elapsed":0},"reason":"http"}`
   - **Startup / Lifecycle Failures**:
     - Verbatim log line: `{"event":"model_load_failed","outcome":"failed","counts":{"pid":8112,"unix_ms":1793217292259},"durations_ms":{"elapsed":5402},"reason":"server_exited"}`
     - Verbatim log line: `{"event":"model_load_failed","outcome":"failed","counts":{"pid":3280,"unix_ms":1793342002188},"durations_ms":{"elapsed":11509},"reason":"unsupported_model_architecture"}`
   - **Process Panic**:
     - Verbatim log line: `{"event":"process_panic","outcome":"failed","counts":{"pid":33876,"source_line":371,"unix_ms":1794166508275},"durations_ms":{"elapsed":0},"reason":"panic"}`

5. **Subsystem Test Locations**:
   - Startup: `crates/stet-desktop/tests/startup.rs` (42 tests), `crates/stet-desktop/tests/profile_lease.rs` (15 tests), `crates/stet-desktop/src/lifecycle.rs`, `tools/verify/private-desktop-smoke.ps1`.
   - Shortcuts: `crates/stet-desktop/tests/hotkey_retry.rs` (1 test), `crates/stet-desktop/src/hotkeys.rs` (unit tests), `crates/stet-desktop/src/shortcuts.rs`, `crates/stet-desktop/web/tests/shortcut-recorder.test.mjs`.
   - Selection Capture: `crates/stet-native-tests/tests/gate1_target_loss.rs` to `gate9_clipboard_fallback.rs` (27 tests), `crates/stet-uia/src/uia.rs` & `outcomes.rs` (48 tests).
   - Correction and Replacement: `crates/stet-core/tests/correction.rs`, `protection.rs`, `instructions.rs`, `tasks.rs` (98 tests); `crates/stet-engine/tests/stream.rs` (12 tests); `crates/stet-engine/examples/correction-regression.rs`.

---

## 2. Logic Chain

1. From Observation 1, 2, and 3: The baseline test suites compile cleanly and pass 100% of non-ignored unit and integration tests (1,021 Cargo tests + 252 Node tests + 6 offline evidence tests = 1,279 automated tests passing). The codebase is structurally sound with no pre-existing test breakages.
2. From Observation 4 (log lines in `events.jsonl`): Despite passing all unit tests, runtime diagnostic logs reveal real failure modes occurring during actual user sessions:
   - Selection capture frequently refuses with `"empty"` because users hit the shortcut when only a caret is present (`uia_control_type: 50030`). This is working by design (Stet refuses to guess or capture unselected text), but UX could benefit from clearer OSD signaling.
   - Hotkey triggering while Stet itself is focused returns `"own_window"` (by design, prevented self-capture).
   - Target controls lacking UIA text patterns produce `"unsupported"`.
   - Correction fails with `"admission_syntax_mismatch"` and `"admission_layout_mismatch"` because `ProtectedDocument::validate_edit` and `reconstruct()` strictly enforce identical Markdown/XML syntax trees and newline counts (`break_runs`). When the LLM modifies Markdown formatting or collapses newlines, Stet rejects the entire response.
   - `model_load_failed` occurred with `"server_exited"` and `"unsupported_model_architecture"`. When GPU driver encounters power saving or crash, server exits, leaving model unavailable until restart.
3. From Observation 5 and Section 6 of `report.md`: Comparing existing test suites against evidenced runtime failures reveals several critical gaps:
   - There are no automated live integration tests for UIA capture across real Windows applications (Notepad, VS Code, Office, Chrome).
   - There are no tests for layout relaxation or syntax tolerance (distinguishing accidental markdown mangling from intentional punctuation fixes).
   - There are no tests for automatic CPU fallback when GPU backend exits unexpectedly.
   - The desktop GUI launch has no automated headless test runner in `cargo test`.

---

## 3. Caveats

1. Recent GPU errors in `events.jsonl` (e.g. `server_exited`) caused by GPU power saving mode were identified in logs but, per requirement R1, are explicitly excluded from investigation findings as hardware/environment-induced rather than logic defects.
2. The 20 ignored Cargo tests were not executed with active environment overrides (`STET_GATE_CLIPBOARD=1` or live archive downloads) to avoid modifying the host desktop clipboard or downloading gigabyte-sized models during explorer analysis.
3. No production code was modified during this exploration turn, adhering strictly to read-only investigation rules.

---

## 4. Conclusion

The Stet application possesses a mature, high-discipline test suite (1,279 automated tests passing across Rust and Node.js). However, the test suites primarily exercise mock sidecars (`standin_sidecar.rs`) and in-memory fakes (`FakeRegistry`), leaving blind spots in:
1. Real Windows UI Automation interaction matrix.
2. Overly rigid rejection in text protection (`admission_syntax_mismatch`, `admission_layout_mismatch`) when LLMs reformat whitespace or Markdown elements.
3. Robust GPU-to-CPU failure recovery upon server crash.
4. Concurrency races between shortcut in-flight cancellation and job completion.

Concrete reproduction scripts and regression test recommendations are documented in `d:\Projects\Software\Stet\.agents\teamwork\explorer_survey_3\report.md`.

---

## 5. Verification Method

To independently verify all findings in this report:

1. **Verify Cargo Baseline**:
   ```powershell
   cargo test --workspace --locked
   ```
   *Expected outcome: 54 suites, 1021 passed, 0 failed, 20 ignored.*

2. **Verify Web UI Baseline**:
   ```powershell
   node --test (Get-ChildItem crates\stet-desktop\web\tests\*.test.mjs).FullName
   ```
   *Expected outcome: 252 tests passed, 0 failed, duration < 1s.*

3. **Verify Offline Provenance Guards**:
   ```powershell
   pwsh -NoProfile -File tools\verify\test-evidence-guards.ps1
   ```
   *Expected outcome: `[ok] 6 offline provenance/containment guards (no UI evidence captured)`.*

4. **Inspect Production Diagnostic Logs**:
   - `C:\Users\Amrzr\AppData\Local\Stet\V2\logs\events.jsonl`
   - `C:\Users\Amrzr\AppData\Local\Stet\V2\logs\corrections.jsonl`
   *Verify verbatim lines quoted in Section 1.*

5. **Inspect Full Survey Report**:
   - `d:\Projects\Software\Stet\.agents\teamwork\explorer_survey_3\report.md`
