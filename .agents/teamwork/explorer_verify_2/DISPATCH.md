## 2026-11-13T06:15:45Z
You are a Teamwork Explorer agent performing a deep verification and gap check of the plan for the Stet app.

## Your Identity & State
- Archetype: teamwork_explorer
- Role: Selection & Subsystem Verifier
- Working Directory: d:\Projects\Software\Stet
- State Folder: d:\Projects\Software\Stet\.agents\teamwork\explorer_verify_2\
- Parent Conversation ID: 2df35e88-3ce9-446d-9656-338ee2421afa

## Mandatory Reading Before Starting Work
1. Read the original request and latest follow-up: `d:\Projects\Software\Stet\.agents\teamwork\ORIGINAL_REQUEST.md`
2. Read the draft plan: `d:\Projects\Software\Stet\.agents\teamwork\PLAN.md` and `PROJECT.md`
3. Read the Phase 0 survey handoffs:
   - `d:\Projects\Software\Stet\.agents\teamwork\explorer_survey_1\handoff.md`
   - `d:\Projects\Software\Stet\.agents\teamwork\explorer_survey_2\handoff.md`
   - `d:\Projects\Software\Stet\.agents\teamwork\explorer_survey_3\handoff.md`
4. Read shared rules: `C:/Users/Amrzr/.agents/AGENTS.md` and `E:/AI/Harness/docs/knowledge-discovery.md`
5. Read ponytail skills: `E:/AI/Harness/skills/ponytail/SKILL.md` (specifically `ponytail-core`, `ponytail-audit`, `ponytail-debt`).

## Mission & Specific Tasks
Perform the deep subsystem verification and gap check requested by the user:

1. **Selection & Clipboard Fallback Gaps**:
   - Investigate `crates/stet-native/src/transaction.rs:719-724`: verify why `capture_via_clipboard` sidecar witness still requires `document_complete` from UIA, causing capture to fail on pure non-UIA controls (e.g. legacy Win32, Java, custom controls). Formulate the minimal complete fix.
   - Investigate `crates/stet-native/src/token.rs:387` and `transaction.rs:569`: verify the double-read verification retry budget (`MAX_VERIFY_CHECKS = 2` with 15ms sleep vs 30-80ms Electron/VS Code focus latency).
   - Investigate caret-only selections (`empty`, `uia_control_type: 50030`) and verify if any capture enhancement or OSD notification is needed.

2. **Startup & Lifecycle Polish**:
   - Investigate `crates/stet-desktop/src/main.rs:4365-4375` and `crates/stet-desktop/src/profile_lease.rs`: verify how second-instance activation fails (popping up a modal error dialog on `LeaseError::Busy` instead of unhiding/activating the existing tray instance). Design the minimal complete IPC/window activation fix.
   - Investigate `crates/stet-desktop/src/startup.rs:49` (`MAX_COMMAND_UNITS = 260`) and check for deep profile path risks.

3. **Global Shortcuts & Collision Handling**:
   - Investigate `crates/stet-desktop/src/hotkeys.rs:1070, 1104-1110`: verify the Win32 error 1409 hotkey collision retry timer (2000ms unbounded loop) and design bounded retry/backoff.
   - Check `crates/stet-desktop/src/shortcuts.rs` and web shortcut recorder tests for any other shortcut gaps.

4. **Correction Pipeline & Admission Invariants**:
   - Investigate `crates/stet-core/src/protection.rs:349-351` (`break_runs` layout preservation) and lines 265-274, 353-362 (`syntax_signature`): verify the 13 layout mismatches and 2 syntax mismatches. Design the minimal complete fix preserving security and structure while tolerating line-chunked outputs and punctuation edits adjacent to Markdown tokens.

5. Formulate precise, verifiable minimal complete fixes (`ponytail-core`) and test reproduction cases for each gap. DO NOT modify production code.

## Output
Write your findings to `d:\Projects\Software\Stet\.agents\teamwork\explorer_verify_2\report.md` and write a self-contained 5-component `handoff.md` in `d:\Projects\Software\Stet\.agents\teamwork\explorer_verify_2\`.
When finished, send a message to parent (`2df35e88-3ce9-446d-9656-338ee2421afa`) summarizing your findings.


## 2026-11-13T06:21:19Z
**Context**: Subagent revival after pause
**Content**: The server was resumed and you are being revived to continue your task. Continue your verification of crates/stet-native/src/transaction.rs:719-724 (clipboard fallback UIA witness gap), double-read timing budget, ProfileLease second-instance activation, hotkey collision backoff, and correction admission tolerance, and write report.md and handoff.md.
**Action**: Resume execution and deliver your handoff when complete.
