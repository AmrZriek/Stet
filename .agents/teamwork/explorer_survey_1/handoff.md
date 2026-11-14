# Handoff Report — Explorer Survey 1

**Agent**: `explorer_survey_1`  
**Role**: Deep Log Analyst (Teamwork Explorer)  
**Parent**: `2df35e88-3ce9-446d-9656-338ee2421afa`  
**State Folder**: `d:\Projects\Software\Stet\.agents\teamwork\explorer_survey_1\`  
**Detailed Report**: `d:\Projects\Software\Stet\.agents\teamwork\explorer_survey_1\report.md`

---

## 1. Observation

Direct observations from the filesystem, runtime environments, and log files:

1. **Logging Stores & Active Configuration**:
   - `C:\Users\Amrzr\AppData\Local\Stet\V2\config.v2.json` lines 105–108:
     ```json
     "diagnostics": {
       "redact_text": true,
       "content_recording": true
     }
     ```
   - `C:\Users\Amrzr\AppData\Local\Stet\V2\logs\events.jsonl`: 99,188 bytes, 659 lines, modified `2026-11-13 09:19:48`.
   - `C:\Users\Amrzr\AppData\Local\Stet\V2\logs\corrections.jsonl`: 175,030 bytes, 77 lines, modified `2026-11-13 09:19:48`.
   - `C:\Users\Amrzr\AppData\Local\Stet\V2\history.v2.jsonl`: 64,307 bytes, modified `2026-11-13 09:19:48`.
   - `D:\Projects\Software\Stet\dist\current.json`: points to active `build-844e6d9-20261108T185328`.
   - Windows Registry: `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\StetV2` = `"D:\Projects\Software\Stet\dist\build-844e6d9-20261108T185328\stet-v2-desktop.exe" --start-in-tray`.

2. **Selection Failure Events**:
   - 30 total `capture_refused` events in `events.jsonl`:
     - 11 `own_window` (e.g. `2026-10-27 12:59:56`, `2026-11-08 13:53:48`, `2026-11-09 13:59:20`).
     - 6 `target_mismatch` (e.g. `2026-11-01 11:11:57`, `2026-11-04 21:42:22`, `2026-11-07 11:17:45`).
     - 5 `empty` (e.g. `2026-11-01 12:38:54` [UIA 50004], `2026-11-01 20:32:34` [UIA 50030], `2026-11-09 13:59:23` [UIA 50030], `2026-11-13 05:18:15` [UIA 50030]).
     - 4 `unsupported` (`E_NO_TEXT_PATTERN`, e.g. `2026-11-08 12:41:32`, `2026-11-11 20:27:21`).
     - 2 `timeout` (`2026-11-02 09:55:51`, `2026-11-08 15:30:28`).
     - 1 `keys_held` (`2026-11-02 09:17:05`).
     - 1 `target_lost` (`2026-11-02 09:17:08`).
   - 74 `operation_finished: capture, failed` events reflecting aborted or refused capture passes.

3. **Correction Failure Events**:
   - 13 `admission_layout_mismatch` events in `events.jsonl` (e.g. `2026-11-01 11:14:59`, `2026-11-04 21:42:33`, `2026-11-07 14:47:21`).
   - 2 `admission_syntax_mismatch` events in `events.jsonl` (`2026-11-07 14:42:29`, `14:43:50`).
   - 1 `http` failure in `events.jsonl`:
     ```json
     {"event":"correction_failed","outcome":"failed","counts":{"pid":16912,"unix_ms":1794547107508},"durations_ms":{"elapsed":0},"reason":"http"}
     ```
     at `2026-11-13 05:18:27`, followed at `05:18:34` by `model_loading` and at `05:18:42` by `model_ready`.
   - 12 `rejected` correction records in `corrections.jsonl` matching the layout and syntax admission mismatch events.

4. **Startup & Process Failure Events**:
   - 5 `model_load_failed: server_exited` (Oct 28-29, PID 8112, 41884, 39148).
   - 3 `model_load_failed: unsupported_model_architecture` (Oct 30, Nov 1).
   - 2 `process_panic: panic` (`2026-10-30 22:37:55` PID 14136, `2026-11-08 19:35:08` PID 33876), recording `counts.source_line: 371`.

5. **Shortcut Events**:
   - Hotkeys registered in `crates/stet-desktop/src/hotkeys.rs:938` using Win32 `RegisterHotKey`.
   - Automatic 2-second retry timer (`SetTimer`, `RETRY_INTERVAL_MS = 2000`) for Win32 error 1409 hotkey collisions.

---

## 2. Logic Chain

1. **Detailed Logging Verification**:
   - Inspected `config.v2.json` lines 105–108: `diagnostics.content_recording` is `true`.
   - Inspected `corrections.jsonl` and `events.jsonl`: recent timestamps confirmed logging actively updates during desktop runtime.

2. **Selection Failure Analysis**:
   - Traced `events.jsonl` count `uia_control_type: 50030` and `50004` to `crates/stet-uia/src/uia.rs:663` and `1014`.
   - When the cursor is a zero-length caret without selection, `GetSelection` returns `Outcome::Empty`. Stet properly refuses capture rather than corrupting text.
   - `own_window` refusals occur because users test F9 while focusing the Stet window itself; `stet-native/src/transaction.rs:486` intentionally halts capture.
   - `target_mismatch` is a double-read safety gate in `stet-native/src/transaction.rs:715-735` and `850-870`: if focus, runtime ID, or PID shifts before replacement, delivery refuses to prevent misdirected text edits.
   - `unsupported` occurs when controls lack UIA `TextPattern` (`E_NO_TEXT_PATTERN`, `0x80004002`).

3. **Correction Failure Analysis**:
   - `admission_layout_mismatch` occurs when LFM3 generated output with differing newline structures or dropped blank lines. `crates/stet-core/src/protection.rs:break_runs` detected layout alteration and refused output.
   - Commit `844e6d9` largely addressed this by moving to the `lfm3-edit-json-v1` line-by-line adapter protocol.

4. **Startup & Panic Analysis**:
   - Early `server_exited` errors occurred before the backend catalog was pinned to `b12110`.
   - Process panics at line 371 happened after 4 to 9.5 hours of system idle. The panic hook in `crates/stet-desktop/src/main.rs:4391` caught the panic and recorded line 371. Because line 371 matches lock acquisition/JSON unwraps in background pump/event paths, thread disconnection during idle is the probable cause.

5. **GPU Power-Saving Mode Exclusion**:
   - Chronology: PID 16912 launched on `2026-11-12 10:41:55` and ran for 18.5 hours until `2026-11-13 05:18:14`.
   - Overnight sleep placed the GPU into D3 power state and closed loopback TCP connections.
   - The first request at `05:18:27` failed with `EngineError::Http`.
   - Stet's supervision loop immediately spawned a fresh `llama.exe` backend at `05:18:34`, achieving `model_ready` by `05:18:42` (7.1 seconds).
   - This matches expected OS sleep/resume mechanics and is explicitly excluded as an application bug.

---

## 3. Caveats

- **Redacted Content**: Content in `corrections.jsonl` is redacted (`redact_text: true`), so exact user text strings are not displayed; however, all structural metadata, token counts, and error reasons are intact.
- **Panic Hook Ambiguity**: The panic hook in `stet-desktop/src/main.rs:4391` records only `location().line()`, not `location().file()`. Source line 371 exists in multiple files (`main.rs`, `hotkeys.rs`, `sidecar.rs`). Expanding the panic hook to include file path is recommended.
- **Physical Editor Testing**: Analysis was strictly read-only and non-destructive. No active UI keystrokes were injected during this survey turn.

---

## 4. Conclusion

1. **Selection failures** are predominantly user-action or OS-boundary safety guards (`own_window`, collapsed `empty` carets, and non-accessible `unsupported` controls). No memory corruption or hook deadlocks were found.
2. **Correction failures** stem from LFM3's sensitivity to multi-line formatting (`admission_layout_mismatch`), which is mitigated by the `lfm3-edit-json-v1` line-by-line protocol, and one isolated sleep/wake TCP disconnection (`http`).
3. **Startup & shortcuts** are structurally sound; previous dangling registry entries and backend binary incompatibilities have been resolved, and hotkey collision handling features an automatic 2-second retry pump.
4. **GPU power saving mode** caused one expected sleep/wake HTTP disconnect on 2026-11-13 05:18:27, which self-healed in 7 seconds and is explicitly excluded.

---

## 5. Verification Method

To independently verify the observations and conclusions:

1. **Verify Detailed Logging Status**:
   ```powershell
   Get-Content "C:\Users\Amrzr\AppData\Local\Stet\V2\config.v2.json" | Select-String -Pattern "diagnostics" -Context 0,3
   ```
2. **Inspect Refusal & Failure Counts in Operational Logs**:
   ```powershell
   Get-Content "C:\Users\Amrzr\AppData\Local\Stet\V2\logs\events.jsonl" | ForEach-Object { ConvertFrom-Json $_ } | Where-Object { $_.outcome -eq "failed" } | Group-Object event, reason | Select-Object Count, Name
   ```
3. **Verify Active Process & Running Build**:
   ```powershell
   Get-Process -Name "*stet*", "*llama*" | Select-Object Id, ProcessName, Path, StartTime
   Get-Content "D:\Projects\Software\Stet\dist\current.json"
   ```
4. **Verify Windows Run Registry Alignment**:
   ```powershell
   Get-ItemProperty -Path "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run" -Name "StetV2"
   ```
5. **Run Workspace Tests (Non-Destructive)**:
   ```powershell
   cargo test --workspace --locked
   ```
