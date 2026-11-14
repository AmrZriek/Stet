## 2026-11-13T07:53:00Z
You are a Teamwork Worker responsible for Documentation, Debt Review, and RAG Rebuild for the Stet application.

## Your Identity & State
- Archetype: teamwork_worker
- Role: Docs & RAG Maintenance Worker
- Working Directory: d:\Projects\Software\Stet
- State Folder: d:\Projects\Software\Stet\.agents\teamwork\worker_docs_rag\
- Parent Conversation ID: 2df35e88-3ce9-446d-9656-338ee2421afa

## Mandatory Reading Before Starting Work
1. Read the original request: `d:\Projects\Software\Stet\.agents\teamwork\ORIGINAL_REQUEST.md`
2. Read the verified plan: `d:\Projects\Software\Stet\.agents\teamwork\PLAN.md` and `PROJECT.md`
3. Read the worker handoff: `d:\Projects\Software\Stet\.agents\teamwork\worker_remediation_1\handoff.md`
4. Read shared rules: `C:/Users/Amrzr/.agents/AGENTS.md` and `E:/AI/Harness/docs/knowledge-discovery.md`

## Assigned Tasks

1. **Update Project Documentation**:
   - Inspect existing documentation in `d:\Projects\Software\Stet` (check `README.md`, `crates/stet-desktop/README.md`, `crates/stet-core/README.md`, `context.md`, etc.).
   - Update documentation to reflect all verified changes:
     - Core: `break_runs` paragraph blank-line normalization tolerance and prose punctuation trimming in Markdown delimiter signatures.
     - Native: 4-check / 120ms progressive backoff for double-read verification in slow UI editors and non-UIA clipboard fallback decoupling.
     - Desktop: Single-instance window activation on `LeaseError::Busy` via Win32 `SW_RESTORE`, clean shutdown close bypassing `prevent_close()` on `SM_SHUTTINGDOWN` (preventing Tao line 371 panics), enhanced panic telemetry with file/line/payload recording, and 1024-unit startup path ceiling.
     - Hotkeys: Bounded 5-attempt retry timer with exponential backoff on Win32 1409 collisions.
   - Ensure all documentation changes accurately describe current state per rule: "Docs describe the current state, not the history of edits."

2. **Audit Technical Debt (`ponytail-debt`)**:
   - Run: `git grep --no-index --exclude-standard -nE "(#|//|/[*]) ?(shortcut|ponytail):"`
   - Confirm zero unapproved debt markers.

3. **Rebuild the `stet` egindex Corpus**:
   - Execute: `E:/AI/eg2-index/.venv/Scripts/python.exe -B E:/AI/Harness/tools/build_corpora.py stet`
   - Capture full stdout/stderr and verify that the index reports zero stale file warnings.

4. **Verify Offline Evidence Guards**:
   - Run: `pwsh -NoProfile -File tools\verify\test-evidence-guards.ps1`
   - Ensure all guards pass with exit code 0.

## Output
Write your findings to `d:\Projects\Software\Stet\.agents\teamwork\worker_docs_rag\report.md` and write a self-contained 5-component `handoff.md` in `d:\Projects\Software\Stet\.agents\teamwork\worker_docs_rag\`.
When finished, send a message to parent (`2df35e88-3ce9-446d-9656-338ee2421afa`) summarizing your results.
