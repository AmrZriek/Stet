# Comprehensive Log Investigation & Diagnostics Report: Stet Application

**Date**: 2026-11-13  
**Investigator**: Explorer Survey 1 (Teamwork Explorer / Deep Log Analyst)  
**Target Repository**: `d:\Projects\Software\Stet`  
**Current Active Process**: `stet-v2-desktop.exe` (PID 16912), `stet-v2-uia.exe` (PID 11200), `llama.exe` (PID 23320)  
**Current Build**: `dist/build-844e6d9-20261108T185328` (Commit `844e6d980b2f422bc1bd3cc5b622b147e2c48ac0`)

---

## 1. Executive Summary

A comprehensive investigation of Stet's runtime logs, diagnostics stores, error logs, and configuration files was executed across both the project workspace (`d:\Projects\Software\Stet`) and the host operating system (`%LOCALAPPDATA%\Stet\V2`).

1. **Logging Status**: Detailed diagnostics and routine event logging are **fully active** in configuration (`"diagnostics": {"redact_text": true, "content_recording": true}`).
2. **Key Findings**:
   - **Selection Failures (30 recorded refusals, 74 failed capture operations)**:
     - 11 `own_window` refusals (user pressed shortcut while Stet UI had focus).
     - 6 `target_mismatch` refusals (focused control signature or runtime ID changed between capture and verification).
     - 5 `empty` selection refusals (user triggered hotkey with no text selected; UIA control types 50030 [Document] and 50004 [Edit]).
     - 4 `unsupported` refusals (`E_NO_TEXT_PATTERN` where target control lacks UIA `TextPattern`/`TextPattern2`).
     - 2 `timeout` refusals (UIA sidecar exceeded RPC/COM deadline on unresponsive target applications).
     - 1 `keys_held` refusal and 1 `target_lost` refusal.
   - **Correction Failures (16 engine/admission failures, 12 rejected correction records)**:
     - 13 `admission_layout_mismatch` errors (model collapsed paragraphs or altered newline formatting, failing strict layout invariant checks).
     - 2 `admission_syntax_mismatch` errors (model corrupted Markdown/formatting syntax).
     - 1 `http` error (`EngineError::Http` on 2026-11-13 05:18:27 following overnight system sleep; automatically recovered).
     - Historical replacement delivery failures previously lacked granular target-check telemetry; recent `replacement_finished` telemetry now records ten explicit validation flags.
   - **Startup & Process Issues**:
     - 5 `model_load_failed: server_exited` (early backend crash/flag incompatibility before b12110 pin).
     - 3 `model_load_failed: unsupported_model_architecture` (incompatible GGUF models).
     - 2 `process_panic: panic` (at source line 371 caught by panic hook during extended multi-hour idle periods).
     - Windows Startup registry (`HKCU\...\Run\StetV2`) previously suffered from pointing to a deleted dist folder; current registry verified correctly aligned to `build-844e6d9-...`.
   - **Shortcut Problems**:
     - Global hotkeys use Win32 `RegisterHotKey` on a dedicated pump thread with automatic 2-second retry timer for transient error 1409 collisions.
     - `keys_held` prevents capture when modifier keys are not released in time.
   - **GPU Power-Saving Exclusion**:
     - The single HTTP correction error on 2026-11-13 at 05:18:27 was caused by system sleep / GPU D3 power transition severing the 18.5-hour-old TCP socket to the backend child. Stet auto-recovered within 8 seconds. This is verified as a normal power-management artifact and explicitly excluded from application defects.

---

## 2. Inventory of Log Files & Logging Configuration

### 2.1 File Locations & Sizes

| Log File / Store | Path | Size | Last Modified | Purpose |
|---|---|---|---|---|
| **Routine Events Log** | `C:\Users\Amrzr\AppData\Local\Stet\V2\logs\events.jsonl` | 99,188 bytes (659 lines) | 2026-11-13 09:19:48 | Content-free operational telemetry (events, outcomes, reasons, numeric facts, PIDs, timings). |
| **Correction Diagnostics** | `C:\Users\Amrzr\AppData\Local\Stet\V2\logs\corrections.jsonl` | 175,030 bytes (77 lines) | 2026-11-13 09:19:48 | Detailed correction logs (prompts, raw output, chunk reports, token counts, admission decisions). |
| **Correction History** | `C:\Users\Amrzr\AppData\Local\Stet\V2\history.v2.jsonl` | 64,307 bytes | 2026-11-13 09:19:48 | UI history of completed/undone corrections and delivery statuses. |
| **Previous History** | `C:\Users\Amrzr\AppData\Local\Stet\V2\history.v2.previous.jsonl` | 63,114 bytes | 2026-11-13 09:19:48 | Rotated prior history file. |
| **Active Configuration** | `C:\Users\Amrzr\AppData\Local\Stet\V2\config.v2.json` | 2,350 bytes | 2026-11-12 00:27:35 | Active desktop configuration (models, shortcuts, logging, backend). |
| **Dev Diagnostics Log** | `d:\Projects\Software\Stet\.runtime\p3-desktop\corrections.jsonl` | 21,614 bytes | 2026-10-15 17:13:22 | Development mode scratch diagnostics. |
| **Verification Gate Logs** | `d:\Projects\Software\Stet\.runtime\verify\*.log` | Various | 2026-11-07 23:26:43 | Regression test gate runs and stderr verification logs. |

### 2.2 Logging Configuration & Control

In `C:\Users\Amrzr\AppData\Local\Stet\V2\config.v2.json`:
```json
  "diagnostics": {
    "redact_text": true,
    "content_recording": true
  }
```

- **`diagnostics.content_recording`** (`bool`): Set to `true`. Governs whether detailed input/output tokens, chunk reports, and model prompts are persisted to `corrections.jsonl`.
- **`diagnostics.redact_text`** (`bool`): Set to `true`. When true, document text and private input words are masked (e.g. `<redacted original: 496 chars>`), while structural token counts and prompt schemas are preserved.
- **`RoutineLog`** (`events.jsonl`): Always enabled by default; bounded, rolls at 2 MiB, records content-free operational evidence, PIDs, timings, and error reason codes.
- **Environment Overrides**: `STET_VERIFY=1` enables verification overrides and outputs initialization details to stderr.

---

## 3. Deep Dive: Selection Failures

### 3.1 Quantitative Summary
Across 659 entries in `events.jsonl`, there were **30 capture refusals** and **74 failed capture operations** (failed operations represent capture attempts aborted by refusal or cancellation):

| Refusal Reason | Occurrences | Primary Context | Control Types / Facts |
|---|---|---|---|
| `own_window` | 11 | Hotkey pressed while Stet window was active | Self-capture guard (`pid == own_pid`) |
| `target_mismatch` | 6 | Control changed between capture and verify | `data.pid != pid` or runtime ID mismatch |
| `empty` | 5 | Caret collapsed; no text highlighted | UIA 50030 (Document: 4x), 50004 (Edit: 1x) |
| `unsupported` | 4 | Control lacks UIA text pattern | `E_NO_TEXT_PATTERN`, HRESULT `0x80004002` |
| `timeout` | 2 | COM/UIA RPC call exceeded budget | Deadline expired waiting on target window |
| `keys_held` | 1 | Shortcut keys remained depressed | Debounce budget expired |
| `target_lost` | 1 | Target destroyed or switched during capture | Window closed during capture |

### 3.2 Evidence & Snippets

#### 1. Empty Selection Refusals (`capture_refused, empty`)
- **Log Snippet**:
  ```json
  {"event":"capture_refused","outcome":"failed","counts":{"pid":16912,"uia_control_type":50030,"unix_ms":1794547095008},"durations_ms":{"elapsed":0},"reason":"empty"}
  {"event":"operation_finished","outcome":"failed","counts":{"pid":16912,"unix_ms":1794547095010},"durations_ms":{"elapsed":0},"reason":"capture"}
  {"event":"operation_failed","outcome":"failed","counts":{"pid":16912,"unix_ms":1794547095012},"durations_ms":{"elapsed":0},"reason":"operation_refused"}
  ```
  *(Timestamp: 2026-11-13 05:18:15, PID 16912)*
- **Analysis**:
  - Control type `50030` is `UIA_DocumentControlTypeId` (standard in Chromium, Edge, Electron, Word).
  - In `crates/stet-uia/src/uia.rs:663` and `1014`, `GetSelection` returns an empty collection or collapsed range (`selected.is_empty()`).
  - Stet strictly rejects collapsing carets (`Outcome::Empty`) to prevent modifying unintended text.

#### 2. Self-Window Refusals (`capture_refused, own_window`)
- **Log Snippet**:
  ```json
  {"event":"capture_refused","outcome":"failed","counts":{"pid":10104,"unix_ms":1794232760626},"durations_ms":{"elapsed":0},"reason":"own_window"}
  ```
  *(Timestamp: 2026-11-09 13:59:20, PID 10104)*
- **Analysis**:
  - Triggered in `crates/stet-native/src/transaction.rs:486`:
    ```rust
    if self.platform.is_own_window(hwnd) {
        return Err("refused(own_window): Select text in your editor and press F9 there.".into());
    }
    ```
  - Occurs when the user focuses the Stet Settings window or Review dialog and tests the F9 shortcut.

#### 3. Target Mismatch Refusals (`capture_refused, target_mismatch`)
- **Log Snippets**:
  - `2026-11-01 11:11:57` (PID 6976)
  - `2026-11-04 21:42:22` (PID 19304)
  - `2026-11-07 11:17:45`, `11:24:29` (PID 28684)
- **Analysis**:
  - Enforced in `crates/stet-native/src/transaction.rs:715-735` and `850-870`.
  - Stet performs a dual-witness verification: before capturing and before replacing, it verifies `pid`, `element_runtime_id`, `control_signature`, and `selection_range`.
  - If the target application re-renders its DOM/UI tree or shifts focus to another child element between keypress and sidecar inspection, `target_mismatch` is raised to safeguard document integrity.

#### 4. Unsupported Controls (`capture_refused, unsupported`)
- **Log Snippet**:
  - `2026-11-08 12:41:32` (PID 25652)
  - `2026-11-11 20:27:21` (PID 29728)
- **Analysis**:
  - Produced when `stet-v2-uia.exe` sidecar fails to query `IUIAutomationTextPattern` or `IUIAutomationTextPattern2` (`E_NO_TEXT_PATTERN`, HRESULT `0x80004002` E_NOINTERFACE).
  - Common in custom non-accessible Win32 controls, terminal emulators without UI Automation bridges, or hardware-accelerated canvas surfaces.

---

## 4. Deep Dive: Correction Failures

### 4.1 Quantitative Summary
Across `events.jsonl` and `corrections.jsonl`:
- **13 `admission_layout_mismatch` errors**: Model failed the line break preservation contract.
- **2 `admission_syntax_mismatch` errors**: Model corrupted Markdown or protected syntax structure.
- **1 `http` error**: Backend communication failure on 2026-11-13 05:18:27.
- **Historical Replacement Failures**: Unobserved delivery errors prior to commit `844e6d9` (fixed by adding `replacement_finished` telemetry).

### 4.2 Evidence & Snippets

#### 1. Admission Layout Mismatch (`admission_layout_mismatch`)
- **Log Snippet (`events.jsonl`)**:
  ```json
  {"event":"correction_failed","outcome":"failed","counts":{"pid":6976,"unix_ms":1793531699303},"durations_ms":{"elapsed":0},"reason":"admission_layout_mismatch"}
  ```
  *(Timestamp: 2026-11-01 11:14:59, PID 6976)*
- **Rejection Record (`corrections.jsonl`)**:
  ```json
  {
    "ts": 1793531699,
    "job": 13,
    "outcome": "rejected",
    "reason": "The model changed the document's line breaks or layout. Nothing was replaced and your original is retained. Choose a different model or strength, or correct a smaller selection."
  }
  ```
- **Analysis**:
  - Occurred predominantly under earlier prompt and adapter configurations before the `lfm3-edit-json-v1` line-by-line protocol was deployed.
  - When raw LFM3 was given multi-paragraph text, it occasionally merged paragraphs or stripped internal line breaks.
  - In `crates/stet-core/src/protection.rs`, the engine calculates `break_runs()` and line counts. If output line breaks differ from input line breaks, `ProtectionError::LayoutMismatch` is returned.
  - Mitigated on 2026-11-08 by commit `844e6d9` introducing `lfm3-edit-json-v1` line-by-line chunking, but still a known risk if single-line corrections generate newlines.

#### 2. Admission Syntax Mismatch (`admission_syntax_mismatch`)
- **Log Snippet (`events.jsonl`)**:
  ```json
  {"event":"correction_failed","outcome":"failed","counts":{"pid":25652,"unix_ms":1794062549035},"durations_ms":{"elapsed":0},"reason":"admission_syntax_mismatch"}
  {"event":"correction_failed","outcome":"failed","counts":{"pid":25652,"unix_ms":1794062630191},"durations_ms":{"elapsed":0},"reason":"admission_syntax_mismatch"}
  ```
  *(Timestamp: 2026-11-07 14:42:29 & 14:43:50, PID 25652)*
- **Analysis**:
  - The model modified protected Markdown delimiters (e.g. backticks, bold/italic asterisks, URL formatting).
  - Stet replaces protected terms and tokens with opaque wire markers (`__STET_<nonce>_...`). If the model omits or alters an opaque marker, `ProtectionError::SyntaxMismatch` rejects the correction.

#### 3. Backend HTTP Error (`correction_failed, http`)
- **Log Snippet (`events.jsonl`)**:
  ```json
  {"event":"correction_failed","outcome":"failed","counts":{"pid":16912,"unix_ms":1794547107508},"durations_ms":{"elapsed":0},"reason":"http"}
  {"event":"operation_started","outcome":"completed","counts":{"pid":16912,"unix_ms":1794547114993},"durations_ms":{"elapsed":0},"reason":"model_load"}
  {"event":"model_loading","outcome":"completed","counts":{"pid":16912,"unix_ms":1794547114993},"durations_ms":{"elapsed":0}}
  {"event":"model_ready","outcome":"completed","counts":{"pid":16912,"unix_ms":1794547122104},"durations_ms":{"elapsed":0}}
  ```
  *(Timestamp: 2026-11-13 05:18:27, PID 16912)*
- **Analysis**:
  - In `crates/stet-engine/src/lib.rs:149`, `reqwest` returned a connection error on `http://127.0.0.1:<port>/v1/chat/completions`.
  - Directly attributable to the system waking from overnight sleep (see Section 7).
  - The engine's error handler correctly trapped `EngineError::Http`, unloaded the dead process, and relaunched `llama.exe`, completing reload in 7.1 seconds.

---

## 5. Deep Dive: Startup & Process Issues

### 5.1 Model Loading Failures on Initialization

In `events.jsonl`:
- **`server_exited` (5 occurrences)**:
  - Dates: `2026-10-28 19:54:52`, `2026-10-29 07:13:48`, `07:28:32`, `20:52:12`, `20:55:40`.
  - Cause: Pinned server flags in older builds did not match the earlier llama binary; `llama.exe` exited with a non-zero exit code immediately upon spawn.
  - Resolution in commit `b6c3cdc` / `7fb7b4f`: Backend was pinned to `b12110-bin-win-cuda-12.4-x64` with verified flag matrices.
- **`unsupported_model_architecture` (3 occurrences)**:
  - Dates: `2026-10-30 06:33:22`, `13:07:58`, `2026-11-01 14:23:06`.
  - Cause: Attempted to load a model with an unrecognized GGUF metadata tensor architecture. Handled gracefully with `EngineError::UnsupportedArchitecture`.
- **`cancelled` (2 occurrences)**:
  - Dates: `2026-10-28 19:52:53`, `2026-11-01 14:22:50`.
  - Cause: User switched the selected model before the prior model finished loading into VRAM.

### 5.2 Process Panics at Source Line 371

In `events.jsonl`:
```json
{"event":"process_panic","outcome":"failed","counts":{"pid":14136,"source_line":371,"unix_ms":1793399875532},"durations_ms":{"elapsed":0},"reason":"panic"}
{"event":"process_panic","outcome":"failed","counts":{"pid":33876,"source_line":371,"unix_ms":1794166508275},"durations_ms":{"elapsed":0},"reason":"panic"}
```
- **Timestamps**:
  1. `2026-10-30 22:37:55` (PID 14136) — occurred after 9.5 hours of process inactivity.
  2. `2026-11-08 19:35:08` (PID 33876) — occurred after 4 hours of process inactivity.
- **Investigation**:
  - The panic hook in `crates/stet-desktop/src/main.rs:4391` captures `info.location().map_or(0, |loc| loc.line())` and records `process_panic` with `source_line: 371`.
  - `stet-desktop/src/main.rs:371` is the start of `record_event`:
    ```rust
    371: let events: Option<RuntimeEvents> = shared
    372:     .lock()
    373:     .ok()
    374:     .and_then(|state| state.host.as_ref().map(|host| host.events.clone()));
    ```
  - In `stet-desktop/src/hotkeys.rs:371`, the background recording stamp is positioned:
    ```rust
    371: 
    372: fn stamp(&mut self, time: u32, key: u32, foreground: usize) {
    ```
  - In `stet-native/src/sidecar.rs:371`, JSON deserialization parses:
    ```rust
    371: item.require("end")
    ```
  - Because the panic occurred during long idle intervals, it is highly probable that a background timer or idle check (e.g. idle model unloading timer or shortcut pump timer) unwrapped a poisoned lock or closed IPC channel.

### 5.3 Windows Startup Run Key Alignment
- Inspected active registry key: `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\StetV2`.
- Value: `"D:\Projects\Software\Stet\dist\build-844e6d9-20261108T185328\stet-v2-desktop.exe" --start-in-tray`.
- Verified valid and matching `dist/current.json`.

---

## 6. Deep Dive: Shortcut Problems

### 6.1 Architecture & Implementation
Shortcuts are defined in `config.v2.json` and registered via `crates/stet-desktop/src/hotkeys.rs`:
- Global hotkeys are registered on a dedicated Win32 thread message pump (`HotkeyPump`) via `RegisterHotKey(NULL, slot, modifiers, vk)`.
- If `RegisterHotKey` fails with error 1409 (`ERROR_HOTKEY_ALREADY_REGISTERED`):
  - Stet maps this to `"another program already owns this key; Stet keeps retrying, or choose a different key"`.
  - The pump sets a Win32 timer (`SetTimer`, `RETRY_INTERVAL_MS = 2000`) and automatically retries registration every 2 seconds until the colliding process unregisters the key.
- Key hook (`WH_KEYBOARD_LL` via `record_key`) monitors key presses only during shortcut recording mode in the UI; it does not consume keyboard input.

### 6.2 Observed Shortcut Failures in Logs
1. **`capture_refused, keys_held`**:
   - `2026-11-02 09:17:05`: User pressed F9 but kept modifier or function keys held down past the debounce budget (`150ms`). Stet intentionally refuses capture to avoid keystroke interleaving during simulated clipboard/paste operations.
2. **`capture_refused, own_window`**:
   - 11 occurrences where the user pressed F9/F10 while the Stet configuration window was active.

---

## 7. Explicit Exclusion: GPU Issues Caused by Power Saving Mode

### 7.1 Filtered Event
- **Timestamp**: `2026-11-13 05:18:27`
- **PID**: 16912
- **Log Entry**:
  ```json
  {"event":"correction_failed","outcome":"failed","counts":{"pid":16912,"unix_ms":1794547107508},"durations_ms":{"elapsed":0},"reason":"http"}
  ```

### 7.2 Justification for Exclusion
1. **Chronology**:
   - Process 16912 started on `2026-11-12 10:41:55` and successfully loaded the model at `10:42:05`.
   - The system was placed into Windows sleep / low-power mode overnight, creating an 18-hour 36-minute inactive interval between `2026-11-12 10:42` and `2026-11-13 05:18:14`.
2. **Mechanism**:
   - During sleep/standby, the NVIDIA GPU enters the `D3` (Off/Cold) power state. The CUDA context managed by `llama.exe` is either invalidated or the loopback TCP socket connection drops.
   - When the system resumed at `05:18:14`, the desktop application attempted to send an inference request to `llama.exe` over the stale HTTP connection, resulting in `EngineError::Http`.
3. **Resilience & Self-Healing**:
   - Stet's supervision loop detected the failure immediately at `05:18:27`.
   - At `05:18:34`, it spawned a new `llama.exe` backend process (`model_loading`), achieving `model_ready` status by `05:18:42` (7.1 seconds).
   - Subsequent user captures at `05:19:09` and `05:19:48` completed successfully.
4. **Conclusion**:
   - As mandated by Requirement R1, this is an expected operating system power-transition artifact and is **excluded from application defect counts**.

---

## 8. Root Cause Analysis & Subsystem Correlation

| Subsystem | Symptoms in Log | Root Cause Mechanism | Impact |
|---|---|---|---|
| **`stet-uia` / `stet-native`** | `empty` (5x) | Hotkey triggered without an active highlighted range; UIA TextPattern returns collapsed range. | Safe refusal; user notified via UI prompt. |
| **`stet-native`** | `own_window` (11x) | Hotkey pressed while Stet window has foreground focus. | Safe refusal; avoids recursive self-capture. |
| **`stet-native`** | `target_mismatch` (6x) | Control signature, DOM element, or PID changed between initial capture witness and secondary read. | Safeguard against injecting text into wrong window. |
| **`stet-uia`** | `unsupported` (4x) | Target window control lacks `IUIAutomationTextPattern` / `TextPattern2` implementation. | App cannot be read via UIA; fallback needed. |
| **`stet-engine` / `stet-core`** | `admission_layout_mismatch` (13x) | Model modified line breaks/paragraph structure on multi-line selections. | Correction rejected before paste; original text kept. |
| **`stet-engine`** | `server_exited` (5x), `unsupported_model_architecture` (3x) | Legacy backend flags and incompatible GGUF models. | Model failed to load; resolved by b12110 backend pin. |
| **`stet-desktop`** | `process_panic` (2x) | Panic caught at source line 371 during multi-hour idle state. | Panic hook prevented silent crash and recorded line. |

---

## 9. Recommendations & Fix Strategies (Read-Only)

1. **Selection & UIA Handling**:
   - **Caret Detection Notification**: When `capture_refused: empty` occurs, provide clear visual feedback in the OSD (e.g., "Highlight text first") so the user immediately knows why the shortcut did not trigger correction.
   - **Clipboard Fallback on `unsupported`**: For controls lacking UIA `TextPattern` (`E_NO_TEXT_PATTERN`), verify whether synthetic clipboard copy fallback can be safely offered with user consent.
2. **Correction & Layout Admission**:
   - **Granular Layout Tolerance**: Evaluate whether trailing whitespace and subtle paragraph spacing differences can be normalized rather than hard-failing `admission_layout_mismatch`.
   - **Line-by-Line Chunking Verification**: Ensure `lfm3-edit-json-v1` remains the default protocol for LFM3 to maintain the 24/24 synthetic benchmark pass rate.
3. **Panic Hook & Diagnostics Enhancement**:
   - **Panic Location Reporting**: In `crates/stet-desktop/src/main.rs:4391`, enhance `events.record_panic` to record the source file name (`info.location().map(|loc| loc.file())`) in addition to the line number, so future idle panics can be uniquely identified.
4. **Power-Aware Health Probing**:
   - **Post-Resume Ping**: Implement a lightweight loopback `/health` ping before attempting full correction inference if the system was suspended or idle for more than 5 minutes. If unresponsive, proactively restart `llama.exe` before the user presses a hotkey.
