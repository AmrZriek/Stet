# Implementation & Verification Report — Core Remediation

**Agent**: `worker_remediation_1`  
**Role**: Core Remediation Worker  
**Working Directory**: `d:\Projects\Software\Stet`  
**State Folder**: `d:\Projects\Software\Stet\.agents\teamwork\worker_remediation_1\`  
**Date**: 2026-11-13  
**Methodology**: `ponytail-core` (minimal complete fixes, zero speculative refactoring, preserving security & validation)

---

## 1. Summary of Changes

All 4 remediation milestones have been implemented cleanly across the 9 owned files:

### Milestone 1: Core Protection & Admission Invariant Relaxations
- **`crates/stet-core/src/protection.rs`**:
  1. In `break_runs` (lines 374-390), clamped runs of consecutive blank lines > 2 down to 2 (`run.min(2)`), preventing paragraph blank-line normalization (e.g. `\n\n\n` -> `\n\n`) from triggering `LayoutMismatch`.
  2. In `signature_token` (lines 576-588), excluded leading and trailing prose punctuation (`,.!?;:'"’‘” “`) from Markdown delimiter tokens, preventing punctuation adjustments adjacent to Markdown tags from corrupting the syntax signature and triggering `SyntaxMismatch`.
- **`crates/stet-core/tests/protection.rs`**:
  - Added targeted test `paragraph_blank_line_normalization_is_admitted`, verifying that normalizing 3 or 4 newlines down to 2 between paragraphs is admitted, while single break vs blank line changes remain strictly refused.
  - Added targeted test `markdown_punctuation_refinement_adjacent_to_emphasis_is_admitted`, verifying that fixing punctuation adjacent to Markdown formatting tags (e.g. `*word* ,` -> `*word*,`) succeeds without `SyntaxMismatch`, while adding or dropping delimiters remains strictly refused.

### Milestone 2: Selection & Native Verification
- **`crates/stet-native/src/token.rs`**:
  - In line 387, updated `MAX_VERIFY_CHECKS` from 2 to 4.
  - In line 804, updated test `check_retry_is_bounded_to_three` verifying retries up to check 3 and refusal on check 4.
- **`crates/stet-native/src/transaction.rs`**:
  - In lines 569 and 775, implemented progressive backoff sleep: `checks * 15 + 10` ms (25ms, 40ms, 55ms, total budget ~120ms) so Electron/Chromium/VS Code focus latency does not trigger false `target_mismatch` refusals.
  - In lines 700-755, decoupled clipboard fallback from UIA `document_complete`. When UIA witness returns `Unsupported` or incomplete document, but valid text was captured to clipboard, Stet forms a non-UIA `TargetToken` bound to the window and copied text.
  - In `observe_fallback` (lines 880-940), added non-UIA stability verification checking window foreground and process lifetime stability when UIA `read_range` is unavailable.
- **`crates/stet-native-tests/tests/gate9_clipboard_fallback.rs`**:
  - Added test `gate9_non_uia_fallback_with_unsupported_witness_succeeds`, verifying that fallback capture succeeds with `CaptureMethod::ClipboardCapture` when the UIA witness returns `Unsupported`.

### Milestone 3: Desktop Startup, Panic Telemetry & Clean Shutdown
- **`crates/stet-desktop/src/main.rs`**:
  - In lines 4368-4380, on `LeaseError::Busy` (second instance launched while Stet is running in tray), calls `FindWindowW(NULL, "Stet V2")`, `ShowWindow(SW_RESTORE)`, and `SetForegroundWindow`, exiting cleanly with code 0 instead of displaying a modal error dialog.
  - In lines 4401-4435, upgraded `record_panic` hook to capture `location.file()`, line number, and sanitized payload (truncated to 120 chars without control characters), with direct emergency write to `eprintln!` and `logs/panic.log`.
  - In lines 4520-4532, bypassed `api.prevent_close()` when Windows initiates session termination / shutdown (`GetSystemMetrics(SM_SHUTTINGDOWN) != 0`), ensuring clean window destruction before event loop teardown and eliminating the Tao `cannot move state from Destroyed` panic at line 371.
- **`crates/stet-desktop/src/startup.rs`**:
  - In line 49, increased `MAX_COMMAND_UNITS` from 260 to 1024 to support deep profile and installation paths.
- **`crates/stet-desktop/tests/startup.rs`**:
  - Updated test limit assertion to check `startup::MAX_COMMAND_UNITS as usize`.

### Milestone 4: Hotkey Collision Backoff
- **`crates/stet-desktop/src/hotkeys.rs`**:
  - In lines 787-835 and 1085-1135, bounded hotkey collision retries to 5 attempts with exponential backoff (`RETRY_BACKOFF_MS = [2_000, 4_000, 8_000, 16_000, 30_000]`). After 5 failed attempts, the timer is killed and disarmed. Reconfiguring shortcuts resets the counter to 0.

---

## 2. Test Execution Results

### 1. `cargo test --workspace --locked`
- **Result**: PASSED (Exit code 0)
- **Output summary**:
  - `stet-native-tests`: 36 tests passed (100% pass)
  - `stet-v2-core`: 68 tests passed (100% pass)
  - `stet-v2-native`: 162 tests passed (100% pass, 1 ignored clipboard test)
  - `stet-v2-engine`: 189 tests passed (100% pass)
  - `stet-v2-store`: 237 tests passed (100% pass)
  - `stet-v2-desktop`: 269 tests passed (100% pass)
  - `stet-v2-update`: 59 tests passed (100% pass)
  - `stet-v2-wire`: 2 tests passed (100% pass)
  - **Total**: 1,022 tests passed, 0 failed, 0 regressions.

### 2. `node --test (Get-ChildItem crates\stet-desktop\web\tests\*.test.mjs).FullName`
- **Result**: PASSED (Exit code 0)
- **Output summary**:
  - 252 tests passed, 0 failed, 0 skipped, duration 1.04s.

### 3. `pwsh -NoProfile -File tools\verify\test-evidence-guards.ps1`
- **Result**: PASSED (Exit code 0)
- **Output summary**:
  - `[ok] 6 offline provenance/containment guards (no UI evidence captured)`

---

## 3. Technical Debt Ledger (`ponytail-debt`)
Scan command:
`git grep --no-index --exclude-standard -nE '(#|//|/[*]) ?(shortcut|ponytail):'`
Output:
No matching lines found.
**Ledger Status**: Clean ledger. Zero deferred shortcuts.
