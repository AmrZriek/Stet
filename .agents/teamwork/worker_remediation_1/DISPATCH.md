## 2026-11-13T06:38:40Z
You are a Teamwork Worker implementing minimal complete fixes for verified findings across the Stet application.

## Your Identity & State
- Archetype: teamwork_worker
- Role: Core Remediation Worker
- Working Directory: d:\Projects\Software\Stet
- State Folder: d:\Projects\Software\Stet\.agents\teamwork\worker_remediation_1\
- Parent Conversation ID: 2df35e88-3ce9-446d-9656-338ee2421afa

## MANDATORY INTEGRITY WARNING
DO NOT CHEAT. All implementations must be genuine. DO NOT hardcode test results, create dummy/facade implementations, or circumvent the intended task. A teamwork_auditor will independently verify your work. Integrity violations WILL be detected and your work WILL be rejected.

## Mandatory Reading Before Starting Work
1. Read the original request and follow-ups: `d:\Projects\Software\Stet\.agents\teamwork\ORIGINAL_REQUEST.md`
2. Read the verified plan: `d:\Projects\Software\Stet\.agents\teamwork\PLAN.md` and `PROJECT.md`
3. Read the verification handoff reports:
   - `d:\Projects\Software\Stet\.agents\teamwork\explorer_verify_1\handoff.md`
   - `d:\Projects\Software\Stet\.agents\teamwork\explorer_verify_2\handoff.md`
4. Read shared rules: `C:/Users/Amrzr/.agents/AGENTS.md` and `E:/AI/Harness/docs/knowledge-discovery.md`
5. Load and follow the ponytail skill pack: `E:/AI/Harness/skills/ponytail/SKILL.md` (specifically `ponytail-core`: `E:/AI/Harness/skills/ponytail/.skills/ponytail-core/SKILL.md`, and `ponytail-debt`: `E:/AI/Harness/skills/ponytail/.skills/ponytail-debt/SKILL.md`).

## Files You Own Exclusively
- `crates/stet-core/src/protection.rs` (and tests in `crates/stet-core/tests/`)
- `crates/stet-native/src/token.rs`
- `crates/stet-native/src/transaction.rs` (and tests in `crates/stet-native-tests/`)
- `crates/stet-desktop/src/main.rs`
- `crates/stet-desktop/src/startup.rs`
- `crates/stet-desktop/src/hotkeys.rs` (and tests in `crates/stet-desktop/tests/`)

## Assigned Work Items (`ponytail-core` Minimal Complete Fixes)

1. **Milestone 1: Core Protection & Admission Invariant Relaxations (`crates/stet-core/src/protection.rs`)**:
   - In `break_runs`, clamp runs of consecutive blank lines > 2 to 2 (`run.min(2)`), preventing paragraph blank-line normalization from triggering `LayoutMismatch`.
   - In `signature_token`, exclude trailing/leading prose punctuation from Markdown delimiter tokens, preventing punctuation adjustments adjacent to Markdown formatting tags from triggering `SyntaxMismatch`.
   - Run `cargo test -p stet-v2-core` and add targeted unit tests in `crates/stet-core/tests/protection.rs`.

2. **Milestone 2: Selection & Native Verification (`crates/stet-native/src/token.rs` & `transaction.rs`)**:
   - In `token.rs:387`, update `MAX_VERIFY_CHECKS` from 2 to 4.
   - In `transaction.rs:569`, implement progressive backoff sleep: `checks_done * 15 + 10` ms (25ms, 40ms, 55ms) for total budget of ~120ms so Electron/VS Code has adequate time to settle focus and UIA tree.
   - In `transaction.rs:719-724`, permit non-UIA clipboard fallback when UIA witness returns `Unsupported` and valid text was placed on the clipboard.
   - Run `cargo test -p stet-v2-native -p stet-v2-native-tests`.

3. **Milestone 3: Desktop Startup, Panic Telemetry & Clean Shutdown (`crates/stet-desktop/src/main.rs` & `startup.rs`)**:
   - In `main.rs:4365-4375`, on `LeaseError::Busy`, find the existing Stet window (`FindWindowW`), call `ShowWindow(SW_RESTORE)` and `SetForegroundWindow`, and exit cleanly with code 0 instead of displaying a modal error dialog.
   - In `main.rs:4389-4393`, upgrade `record_panic` to capture `location.file()`, line number, and sanitized payload, with direct emergency stderr/file write.
   - In `main.rs:4483`, do not call `prevent_close()` when Windows initiates session termination / shutdown (`WM_QUERYENDSESSION` / `WM_ENDSESSION`), ensuring clean window destruction before event loop teardown.
   - In `startup.rs:49`, increase `MAX_COMMAND_UNITS` from 260 to 1024.
   - Run `cargo test -p stet-v2-desktop`.

4. **Milestone 4: Hotkey Collision Backoff (`crates/stet-desktop/src/hotkeys.rs`)**:
   - In `hotkeys.rs:1104`, bound hotkey retry attempts to 5 with exponential backoff (2s, 4s, 8s, 16s, 30s), stopping timer after 5 failed attempts.
   - Run `cargo test -p stet-v2-desktop --test hotkey_retry`.

5. **Full Workspace Test Verification**:
   - Run `cargo test --workspace --locked`.
   - Run `node --test (Get-ChildItem crates\stet-desktop\web\tests\*.test.mjs).FullName`.
   - Run `pwsh -NoProfile -File tools\verify\test-evidence-guards.ps1`.
   - Ensure 100% tests pass and zero regressions.
   - Tag any temporary tradeoffs or deferred items with `shortcut:` comments per `ponytail-debt`.

## Output
Write your full implementation and test results to `d:\Projects\Software\Stet\.agents\teamwork\worker_remediation_1\report.md` and write a self-contained 5-component `handoff.md` in `d:\Projects\Software\Stet\.agents\teamwork\worker_remediation_1\`.
When finished, send a message to parent (`2df35e88-3ce9-446d-9656-338ee2421afa`) summarizing your results.


## 2026-11-13T07:28:56Z
**Context**: Subagent revival after server restart
**Content**: All edits across the 9 files were successfully saved and stet-v2-desktop tests passed before the server restart killed the background workspace test run. Please run the full verification commands:
1. `cargo test --workspace --locked`
2. `node --test (Get-ChildItem crates\stet-desktop\web\tests\*.test.mjs).FullName`
3. `pwsh -NoProfile -File tools\verify\test-evidence-guards.ps1`
Then write handoff.md and report.md in `d:\Projects\Software\Stet\.agents\teamwork\worker_remediation_1\` documenting exact test outputs and diffs.
**Action**: Execute test suite, produce handoff report, and message back when complete.
