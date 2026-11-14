# Stet Codebase Architecture Survey & Quality Audit Report

**Author**: `explorer_survey_2` (Architecture & Audit Explorer)  
**Date**: 2026-11-13  
**Target Repository**: `d:\Projects\Software\Stet`  
**Methodology**: `ponytail-audit`, `ponytail-debt`, `codebase_memory`, `egindex`  
**Parent Conversation ID**: `2df35e88-3ce9-446d-9656-338ee2421afa`  

---

## Executive Summary

Stet is a local Windows writing assistant composed of a multi-crate Rust workspace with a Tauri desktop front-end, an out-of-process COM UI Automation sidecar, and a managed local `llama.exe` inference engine.

This comprehensive architectural survey and quality audit analyzed:
1. **Application lifecycle & startup sequence** (`crates/stet-desktop`, `crates/stet-store`, Windows registry autostart, single-instance lease locking).
2. **Global shortcut registration and event dispatching** (`crates/stet-desktop/src/hotkeys.rs`, `shortcuts.rs`, Win32 `RegisterHotKey` message pump).
3. **Text selection capture mechanism** (`crates/stet-uia`, `crates/stet-native`, UIA TextPattern and guarded clipboard fallback).
4. **Correction pipeline** (`crates/stet-core`, `crates/stet-engine`, LFM3 adapter, chunking, admission gates, and replacement/undo).

Correlating these architectural components with live production diagnostics (`%LOCALAPPDATA%\Stet\V2\logs\events.jsonl` and `corrections.jsonl`) confirms that while Stet possesses a 100% passing test baseline (1,279 automated tests across Rust and Node.js), real-world operational frictions arise from:
- **Rigid admission invariants**: 13 `admission_layout_mismatch` and 2 `admission_syntax_mismatch` failures caused by overly strict whitespace run-length and Markdown token boundary checks.
- **Premature target mismatch timeouts**: 6 `target_mismatch` capture refusals caused by a tight 15 ms single-retry limit when target editors perform UI micro-animations.
- **Single-instance UX**: Second-instance launches display a blocking modal error dialog ("Stet could not open this profile") rather than activating the running window from the system tray.
- **Transient loopback disconnects**: 1 `http` error caused by GPU sleep/wake socket closure that required manual re-triggering instead of auto-retry.

A repository-wide technical debt scan under `ponytail-debt` confirmed zero temporary shortcuts or deferred markers: `No shortcut debt. Clean ledger.`

---

## 1. Architectural Component Mapping

### 1.1 Application Lifecycle & Startup Sequence

```mermaid
flowchart TD
    A[stet-v2-desktop.exe main] --> B[settings_store::data_root]
    B --> C[ProfileLease::acquire]
    C -->|Lease Held| D[MessageDialog Error & Exit 1]
    C -->|Acquired| E[Host::open settings, logs, events]
    E --> F[startup_status registry check]
    F --> G[tauri::Builder::setup]
    G --> H[fit_window & on_window_event prevent_close]
    G --> I[tray::build System Tray]
    G --> J[std::thread::spawn worker]
    G --> K[std::thread::spawn hotkey_pump]
    J --> L[stet-v2-uia.exe NativeSession::start]
    J --> M[autoload model if configured]
    G --> N[app.run Event Loop]
```

#### Entry Point & Initialization (`crates/stet-desktop/src/main.rs:4352-4460`)
- **Profile Lease Lock**: Stet acquires a thread-affine Windows named mutex (`Global\StetV2.ProfileWriter.<hash>`) keyed by the profile directory's volume serial and 128-bit file ID (`crates/stet-desktop/src/profile_lease.rs:155`). If another desktop instance is running, `ProfileLease::acquire` returns `LeaseError::Busy`. `main.rs` shows an `rfd::MessageDialog` and exits immediately with code 1.
- **Host & Events**: `Host::open` loads `config.v2.json`, `diagnostics` (`corrections.jsonl`), `history.v2.jsonl`, and `events.jsonl`.
- **Diagnostics Setup**: Checks `diagnostics.content_recording` (persisted as `true`). Installs a panic hook via `std::panic::set_hook` that calls `events.record_panic(info.location().line())`.
- **Window Management & Tray**: If started with `--start-in-tray`, the main window is configured hidden (`window.visible = false`). In all cases, `WindowEvent::CloseRequested` intercepts close requests (`api.prevent_close()`), hides the window, and sets `windowDismissed = true`, maintaining execution in the Windows system tray.
- **Worker Thread**: Spawns a dedicated OS thread running `fn worker(...)` with an unbounded MPSC channel receiving `Request` commands (`capture`, `replace`, `undo`, `load`, `settings_set`, etc.). The worker establishes a pipe connection to `stet-v2-uia.exe`.

#### Windows Autostart Registration (`crates/stet-desktop/src/startup.rs`)
- **Registry Key**: `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\StetV2`.
- **Command Resolution**: For installed builds, resolves `<root>\current\stet-v2-update.exe launch <root> --start-in-tray`. For development builds, resolves `"<host.exe>" --start-in-tray`.
- **Safety Rules**: Refuses relative paths, parent traversal, NUL bytes, and unquoted paths. Enforces `MAX_COMMAND_UNITS = 260` characters. `apply_and_save` atomically tests the write, verifies the entry, and rolls back on error.

---

### 1.2 Global Shortcut Registration & Event Dispatching Subsystem

```mermaid
sequenceDiagram
    participant User
    participant OS as Win32 OS
    participant Pump as hotkeys::pump_thread
    participant Main as hotkey_handle Thread
    participant Worker as worker Thread
    participant Webview as Tauri Webview

    User->>OS: Press F9
    OS->>Pump: WM_HOTKEY (slot, lParam)
    Pump->>Pump: Check active registration & record timestamp
    Pump->>Main: HotkeyEvent { id, binding, received_at }
    Main->>Main: hotkey_action(job, busy, operation, retry)
    alt Stet Busy & Silent Shortcut (F10)
        Main->>Worker: Enqueue Cancel Request
    alt Stet Busy & Panel Shortcut (F9)
        Main->>Webview: Show Busy OSD
    else Stet Idle
        Main->>Worker: Enqueue Capture Request
    end
```

#### Dedicated Message Pump Thread (`crates/stet-desktop/src/hotkeys.rs`)
- **Registration**: Calls Win32 `RegisterHotKey(NULL, slot, modifiers, vk)`. Each binding receives an integer slot ID.
- **Pump Loop**: A dedicated OS thread runs a Win32 message loop (`GetMessageW`). It handles:
  - `WM_HOTKEY`: Identifies slot, verifies modifiers match `lParam`, extracts optional keystroke recording session, and posts `HotkeyEvent` to an MPSC channel.
  - `WM_RECONFIGURE`: Receives `Command` from settings changes, calls `UnregisterHotKey` for retired slots and `RegisterHotKey` for new ones.
  - `WM_TIMER`: Fired by `SetTimer` (`RETRY_INTERVAL_MS = 2000`) whenever a shortcut encounters Win32 error 1409 (`ERROR_HOTKEY_ALREADY_REGISTERED`), retrying until successful.
- **Dispatching Logic (`crates/stet-desktop/src/main.rs:4596-4720`)**:
  - The hotkey listener reads a consolidated atomic snapshot of `(job, busy, retryArmed, operation)`.
  - Calls `hotkey_action()`:
    - If Stet is `busy` and the shortcut is silent (`F10`), it translates the press into a `Cancel` request.
    - If Stet is `busy` and the shortcut is a panel shortcut (`F9`), it displays "Stet is busy" via OSD and avoids canceling user work.
    - If Stet is idle, it enqueues a `capture` (or `retry_capture`) request to the worker thread.

---

### 1.3 Text Selection Capture Mechanism

```mermaid
flowchart TD
    A[Capture Request] --> B[Check Foreground HWND]
    B -->|Own Window| C[Refuse: own_window]
    B -->|PID Changed| D[Refuse: target_lost]
    B -->|Valid Foreign HWND| E[wait_release trigger key]
    E --> F[sidecar.capture HWND, PID, 1000ms]
    F -->|UIA Success| G[Extract single_range & document_text]
    G --> H[DocumentExpectation verify range in doc]
    H --> I[token::verify_before_injection double-read]
    I -->|Match| J[CapturedTarget Minted]
    I -->|Mismatch 1st time| K[Sleep 15ms & Retry once]
    K -->|Mismatch 2nd time| L[Refuse: target_mismatch]
    F -->|UIA Unsupported| M[Guarded Clipboard Fallback]
    M --> N[Snapshot existing clipboard]
    N --> O[SendInput Ctrl+C]
    O --> P[Wait for clipboard sequence change]
    P --> Q[Read copied text & sidecar.witness]
    Q --> R[Restore original clipboard snapshot]
    R --> J
```

#### Out-of-Process UIA Sidecar (`crates/stet-uia`)
- `stet-v2-uia.exe` runs as a separate 64-bit process communicating over anonymous pipes using length-prefixed JSON protocol (`crates/stet-uia/src/proto.rs`).
- Uses Windows UI Automation COM APIs (`IUIAutomation`, `IUIAutomationTextPattern`, `IUIAutomationTextRange`).
- `resolve_capture_element` locates the focused element under the target HWND and checks:
  - `is_password`: Refuses password fields.
  - `GetSelection()`: Returns text ranges. If range length is 0, returns `Outcome::Empty`.
  - `document_range`: Reads full document text and calculates `document_complete`.

#### Guarded Clipboard Fallback (`crates/stet-native/src/transaction.rs:580-740`)
- When UIA returns `Outcome::Unsupported` (e.g. controls lacking native `TextPattern`), Stet enters the clipboard fallback:
  1. Snapshots current Windows clipboard formats and text.
  2. Synthesizes `Ctrl+C` keystrokes via Win32 `SendInput`.
  3. Polls `GetClipboardSequenceNumber` with a 1,000 ms budget (`CAPTURE_COPY_BUDGET_MS`).
  4. Reads copied unicode text.
  5. Requests a `witness` call from `stet-v2-uia.exe` to verify focus and document slice.
  6. Restores the prior clipboard snapshot so the user's clipboard is unchanged.

#### Double-Read Verification (`crates/stet-native/src/token.rs:443-512`)
- Before admitting any capture, `verify_before_injection` verifies:
  1. No physical modifier keys held down (`observed.keys_down.is_empty()`).
  2. Window and process still alive.
  3. Foreground window matches target HWND.
  4. Focused control signature (`control_type`, `class_name`) matches.
  5. `element_runtime_id` matches.
  6. Selection range and text match.
  7. Full document SHA-256 matches.

---

### 1.4 Correction Pipeline

```mermaid
flowchart LR
    A[CapturedTarget] --> B[Protection Masking]
    B --> C[CorrectionJob::with_options]
    C --> D[Model Selection LFM3 / GGUF]
    D --> E[chunk::each_line or whole doc]
    E --> F[llama.exe HTTP completion]
    F --> G[decode_review JSON parse]
    G --> H[Protection Reconstruction]
    H --> I[break_runs & syntax_signature check]
    I -->|Mismatch| J[Rejected: admission_layout_mismatch]
    I -->|Match| K[Admitted: Review Created]
    K --> L[Replace Selection via SendInput]
    L --> M[Post-paste verification & Undo Token]
```

#### Hazard Protection & Masking (`crates/stet-core/src/protection.rs`)
- Identifies Markdown hazards (code blocks, inline backticks, markdown links, URLs, emails, XML tags, camelCase identifiers, semantic versions).
- Replaces protected atoms with unique markers (`__STET_<id>_<nonce>__`).
- Computes `syntax_signature` for Markdown/XML structures.

#### Model Execution & LFM3 Adapter (`crates/stet-engine/src/lfm3.rs`)
- For LFM3 models, Stet formats prompts using a two-pass JSON schema contract:
  - System prompt instructs JSON output: `{"errors": [...], "text": "..."}`.
  - Multi-line text is split into line units via `chunk::each_line`.
  - For each non-empty line, LFM3 generates corrections; empty lines are preserved verbatim.
  - Line outputs are reassembled with exact original newline endings (`chunk::restore_trailing`).

#### Admission Verification & Layout Preservation (`crates/stet-core/src/protection.rs:281-364`)
- `reconstruct` verifies:
  - All protected markers exist in exact original order.
  - Reconstructed output line break runs (`break_runs`) match original byte-for-byte.
  - `syntax_signature` matches original Markdown/XML syntax tree.
- If the model alters line counts or wraps lines, admission fails with `ProtectionError::LayoutMismatch`.
- If the model alters Markdown formatting tokens, admission fails with `ProtectionError::SyntaxMismatch`.

#### Replacement & Undo Settlement (`crates/stet-native/src/transaction.rs:3420-3530`)
- Replacement requires active target authority (`CapturedTarget`).
- Injects replacement via clipboard chord (`Ctrl+V`) and verifies focus, document state, and character count.
- Records live undo token with a monotonic deadline. `undo` restores original text and marks history entry as undone.

---

## 2. Technical Debt Scan (`ponytail-debt`)

Per `ponytail-debt`, the codebase was scanned for developer deferrals and temporary shortcuts:
- Command: `git grep -nE '(#|//|/\*) ?(shortcut|ponytail):'`
- Hits: `0`
- Case-insensitive search: `0`
- `TODO` / `FIXME` comments: 2 benign non-debt occurrences (documentation reference in `UI-CONTRACT.md` and test string in `token.rs`).

**Debt Ledger Status**: `No shortcut debt. Clean ledger.`

---

## 3. Repository Quality Audit (`ponytail-audit`)

**What this repo does**: Stet is a local Windows writing assistant that captures text selections from any application via UI Automation or guarded clipboard fallback, generates proofread corrections via local GGUF models (`llama.exe`), and verifies target authority before replacing text.  
**Assumed load**: Single-user desktop interactive application on Windows 10/11 running local LLM inference under varied host application environments (browsers, text editors, Office, electron apps).

---

### Group 1: Must Fix (Bugs, Failures Under Real Load, Data/UX Loss)

#### 1. Second-instance launch shows modal error dialog instead of activating running app (`crates/stet-desktop/src/main.rs:4365-4375`, `crates/stet-desktop/src/profile_lease.rs`)
- **What this is**: Stet enforces single-instance execution via a Windows named mutex (`Global\StetV2.ProfileWriter.<hash>`).
- **Problem**: When Stet is already running (e.g. in system tray), launching Stet again from the Start menu causes `ProfileLease::acquire` to return `LeaseError::Busy`. `main.rs` pops up an alarming modal error dialog ("Stet could not open this profile. Stet is already using this profile.") and terminates with exit code 1. It never signals the running instance to show its window.
- **Fix**: Before displaying an error, use a Win32 broadcast message, named event, or local socket to signal the existing instance's main window (`window.show(); window.set_focus();`), then exit cleanly with code 0.
- **If we skip it**: Users who minimize Stet to the tray and later click its Start menu icon will continue seeing error dialogs that read like an application crash.

#### 2. Strict double-read verification causes false `target_mismatch` on modern editors (`crates/stet-native/src/transaction.rs:558-572`, `crates/stet-native/src/token.rs:387, 565`)
- **What this is**: Before finalizing capture or replacement, `verify_before_injection` re-reads the target control to ensure focus and identity did not shift.
- **Problem**: `MAX_VERIFY_CHECKS` is hardcoded to 2 with a single 15 ms sleep. Modern editors (VS Code, Chrome, Electron apps) perform caret animations and UIA element re-parenting that take 30–80 ms. Failing after 15 ms produced 6 recorded `target_mismatch` refusals in production logs.
- **Fix**: Increase retry attempts to 4 iterations with a 30 ms delay (total window 120 ms) before declaring a target mismatch.
- **If we skip it**: Users in VS Code and web editors will continue experiencing intermittent "The text control changed since the selection was read" refusals.

#### 3. Overly rigid `break_runs` layout check rejects valid corrections (`crates/stet-core/src/protection.rs:349-351, 375-390`)
- **What this is**: `break_runs` checks that the exact sequence and count of newlines between non-whitespace text is identical before and after correction.
- **Problem**: If an LLM reformats a multi-line selection by wrapping a very long line or slightly adjusting blank line padding, `break_runs` triggers `ProtectionError::LayoutMismatch`. This accounted for 13 out of 16 correction failures in the production log.
- **Fix**: In line-by-line mode (`each_line`), line boundaries are already guaranteed by `chunk::each_line`. Relax `break_runs` on per-line chunks to evaluate trimmed line content rather than rejecting the entire multi-line document.
- **If we skip it**: Multi-line selections will continue having high failure rates (over 80% of recorded correction failures).

#### 4. Panic hook omits source file name from telemetry (`crates/stet-desktop/src/main.rs:4389-4393`)
- **What this is**: Application panic handler records panic occurrences into `events.jsonl`.
- **Problem**: Line 4391 calls `events.record_panic(info.location().map_or(0, |l| l.line()))`, capturing only the line number (`source_line: 371`) while discarding `location().file()`.
- **Fix**: Update `record_panic` to store the source file stem/path alongside the line number (e.g. `main.rs:371`).
- **If we skip it**: Production crashes like the two line-371 panics in `events.jsonl` remain ambiguous to triage.

---

### Group 2: Should Fix (Risks, Missing Tests, Architectural Flaws)

#### 5. Windows Run registry command ceiling blocks long user profile paths (`crates/stet-desktop/src/startup.rs:49, 142`)
- **What this is**: `ensure_command_fits` validates that the autostart command string fits within `MAX_COMMAND_UNITS = 260` characters.
- **Problem**: For users with long corporate usernames or deep installation directories, `"<updater>" launch "<install_root>" --start-in-tray` exceeds 260 characters, causing `apply_startup` to fail with `CommandTooLong`.
- **Fix**: Resolve short path names (`GetShortPathNameW`) if rendered length exceeds 240 characters, or allow command lengths up to the true Windows Registry capacity (`MAX_VALUE_BYTES = 32768`).
- **If we skip it**: Users installed in deep paths cannot enable startup with Windows.

#### 6. Infinite 2-second retry timer on hotkey registration conflicts (`crates/stet-desktop/src/hotkeys.rs:1070, 1104-1110`)
- **What this is**: When a shortcut key is already registered by another application (Win32 error 1409), `arm_retry_timer` sets a Win32 timer to retry registration every 2 seconds.
- **Problem**: If the competing software runs continuously, Stet fires `WM_TIMER` and calls `RegisterHotKey` every 2 seconds indefinitely, wasting CPU cycles and thread wakeups.
- **Fix**: Cap retries with exponential backoff (e.g. 5 attempts doubling from 2s to 32s, then pause until settings change or user requests re-check).
- **If we skip it**: Stet continuously polls the Windows hotkey table in the background when a shortcut conflict exists.

#### 7. Caret-only selection yields confusing `empty` refusal (`crates/stet-native/src/transaction.rs:524-526`, `crates/stet-uia/src/uia.rs:663`)
- **What this is**: When F9 is pressed with only a blinking cursor and no text selected.
- **Problem**: UIA returns range length 0, which Stet rejects as `known_empty`. While safe, it accounted for 5 capture refusals in production logs.
- **Fix**: Provide an immediate desktop OSD notice: "No text highlighted — select text before pressing F9" and keep the editor focused without opening the review window.
- **If we skip it**: Users repeatedly hit F9 wondering why the review panel does not appear.

#### 8. Clipboard fallback requires UIA TextPattern witness, failing on legacy editors (`crates/stet-native/src/transaction.rs:719-724`)
- **What this is**: The fallback when a control does not support native accessibility text selection.
- **Problem**: `capture_via_clipboard` injects `Ctrl+C` but then calls `self.sidecar.witness(...)`, requiring `document_complete` from UIA. For non-UIA controls (legacy Win32, terminals, custom canvases), this witness fails, meaning the clipboard fallback is ineffective for non-UIA apps.
- **Fix**: Allow clipboard fallback to capture in "copy-only / external paste" mode when UIA witness cannot confirm document boundaries.
- **If we skip it**: Users in legacy or non-accessible Windows editors cannot use Stet even with manual copy fallback.

#### 9. Transient loopback socket closure after sleep triggers unnecessary failure (`crates/stet-engine/src/lib.rs:1258-1290`)
- **What this is**: HTTP transport between Stet desktop and `llama.exe`.
- **Problem**: When Windows wakes from sleep, existing TCP connections to loopback are reset. The first user request fails immediately with `EngineError::Http` before the supervisor restarts the backend.
- **Fix**: In `correct_attempt`, classify connection resets as transient, attempt an immediate health check / backend reload, and retry the request once before reporting failure.
- **If we skip it**: The first correction attempted after resuming a PC from sleep will always fail with `http` error.

#### 10. `syntax_signature` rejects punctuation corrections near Markdown delimiters (`crates/stet-core/src/protection.rs:265-274, 353-362`)
- **What this is**: Structural validation ensuring Markdown formatting tags are not corrupted.
- **Problem**: Correcting typos immediately adjacent to delimiters (e.g. `*word *` -> `*word*`) causes `syntax_signature` to differ, triggering `ProtectionError::SyntaxMismatch`.
- **Fix**: Normalize boundary whitespace inside formatted spans before computing syntax signatures.
- **If we skip it**: Corrections fixing space-before-asterisk or link delimiter typos will be rejected.

---

### Group 3: Nice to Have (Lean, Speed, Cleaner Structure)

#### 11. Eliminate duplicated JSON redaction routines (`crates/stet-store/src/diagnostics.rs`, `crates/stet-desktop/src/runtime_events.rs`)
- **What this is**: Redaction of sensitive user content from diagnostics.
- **Problem**: Both `stet-store` and `stet-desktop` maintain separate string scanning and replacement helpers for redaction markers.
- **Fix**: Centralize redaction into `stet_v2_store::diagnostics::redact_line`.
- **If we skip it**: Maintenance duplication across crates.

#### 12. Consolidate LFM3 line chunking with core chunking (`crates/stet-engine/src/lfm3.rs:289`, `crates/stet-engine/src/chunk.rs`)
- **What this is**: Chunking text into line units for model consumption.
- **Problem**: `lfm3.rs` performs bespoke line iteration that largely duplicates `chunk::each_line`.
- **Fix**: Use `chunk::each_line` directly in `lfm3.rs`.
- **If we skip it**: Minor code redundancy (~30 lines).

---

## 4. Synthesis with Explorer Findings

| Subsystem / Metric | Explorer 1 (Deep Log Analyst) | Explorer 2 (Architecture & Audit) | Explorer 3 (Test & Verification) | Synthesized Finding |
|---|---|---|---|---|
| **Test Baseline** | Not run | Analyzed architecture | 1,279 automated tests passing (1021 Cargo + 252 Node + 6 offline) | Codebase is structurally healthy; failures are integration/edge-case boundaries. |
| **Selection Failures** | 30 refusals (11 `own_window`, 6 `target_mismatch`, 5 `empty`, 4 `unsupported`) | Identified 15ms retry limit in `token.rs` & caret-only zero-range UIA response | Identified lack of live Windows app tests | Target mismatch is a fixable timeout issue (15ms -> 120ms); empty is user education. |
| **Correction Failures** | 13 `layout_mismatch`, 2 `syntax_mismatch`, 1 `http` | Traced `break_runs` run-length check & Markdown syntax signature mismatch | Identified absence of layout relaxation tests | Overly rigid admission invariants reject valid text fixes; relaxation needed for line chunks. |
| **Startup & Panics** | Line 371 panics recorded twice; 5 server exits early on | Traced single-instance lock dialog & line-number-only panic hook | Profile lease tested with fake registry | Single-instance needs window activation; panic hook needs file logging. |
| **GPU Exclusions** | Verified Nov 13 05:18:27 `http` error was post-sleep D3 state | Traced backend restart recovery (healed in 7.1s) | Documented power-state loopback disconnect | Explicitly excluded per user instructions; auto-retry on reconnect recommended. |
| **Technical Debt** | Not scanned | Clean ledger: 0 markers | Clean ledger: 0 markers | Zero technical debt comments (`shortcut:` / `ponytail:`). |

---

## 5. Verdict & Remediation Roadmap

- **Verdict**: **Structurally sound architecture with overly rigid admission gates and single-instance friction.** Core logic, security containment, and test suites are exceptionally high quality. Operational failures are concentrated in boundary handoffs: strict layout matching, short double-read verification timeouts, and single-instance activation.
- **Lean impact**: `-65 lines` possible through redaction and chunking deduplication.
- **Recommended Remediation Plan**:
  1. **Phase 1 (Admission & Correction)**: Relax `break_runs` on per-line chunks to eliminate `admission_layout_mismatch`; add tolerance for whitespace near Markdown syntax boundaries.
  2. **Phase 2 (Selection & Capture)**: Increase double-read verification window from 15 ms (1 retry) to 120 ms (4 retries) to resolve `target_mismatch` in VS Code/Electron; improve OSD messaging for `empty` caret presses.
  3. **Phase 3 (Lifecycle & Startup)**: Add window activation signaling for second-instance launches to replace the blocking error dialog; update panic hook to record source file names; cap hotkey 1409 retry timers with exponential backoff.
