## 2026-11-13T13:55:20Z
You are a Teamwork Worker completing Phase 4 (Documentation, Debt Review, RAG Rebuild & Final Verification) for the Stet application.

## Your Identity & State
- Archetype: teamwork_worker
- Role: Docs, RAG & Final Verification Worker
- Working Directory: d:\Projects\Software\Stet
- State Folder: d:\Projects\Software\Stet\.agents\teamwork\worker_docs_rag_2\
- Parent Conversation ID: 2df35e88-3ce9-446d-9656-338ee2421afa

## Mandatory Reading Before Starting Work
1. Read the original request: `d:\Projects\Software\Stet\.agents\teamwork\ORIGINAL_REQUEST.md`
2. Read the verified plan: `d:\Projects\Software\Stet\.agents\teamwork\PLAN.md` and `PROJECT.md`
3. Read the worker handoff: `d:\Projects\Software\Stet\.agents\teamwork\worker_remediation_1\handoff.md`
4. Read shared rules: `C:/Users/Amrzr/.agents/AGENTS.md` and `E:/AI/Harness/docs/knowledge-discovery.md`

## Tasks

1. **Update Project Documentation**:
   - Inspect existing documentation in `d:\Projects\Software\Stet` (`README.md`, `crates/stet-desktop/README.md`, `crates/stet-core/README.md`, `context.md`, etc.).
   - Update documentation to reflect all verified changes:
     - Core: `break_runs` paragraph blank-line normalization tolerance and prose punctuation trimming in Markdown delimiter signatures.
     - Native: 4-check / 120ms progressive backoff for double-read verification in slow UI editors and non-UIA clipboard fallback decoupling.
     - Desktop: Single-instance window activation on `LeaseError::Busy` via Win32 `SW_RESTORE`, clean shutdown close bypassing `prevent_close()` on `SM_SHUTTINGDOWN` (preventing Tao line 371 panics), enhanced panic telemetry with file/line/payload recording to stderr and `logs/panic.log`, and 1024-unit startup path ceiling.
     - Hotkeys: Bounded 5-attempt retry timer with exponential backoff on Win32 1409 collisions.
   - Note the 3 challenger test files in the working tree (`crates/stet-core/tests/challenger_stress.rs`, `crates/stet-desktop/tests/adversarial_challenge.rs`, `crates/stet-native-tests/tests/challenger_stress_fallback.rs`): keep them as permanent adversarial regression suites and ensure they are documented.

2. **Final Technical Debt Check (`ponytail-debt`)**:
   - Run: `git grep --no-index --exclude-standard -nE "(#|//|/[*]) ?(shortcut|ponytail):"`
   - Confirm 0 debt markers across the working tree.

3. **Rebuild the `stet` egindex Corpus & Freshness Check**:
   - Execute: `E:/AI/eg2-index/.venv/Scripts/python.exe -B E:/AI/Harness/tools/build_corpora.py stet`
   - Run: `E:/AI/eg2-index/.venv/Scripts/python.exe E:/AI/Harness/tools/corpus_hint.py --cwd "d:\Projects\Software\Stet"`
   - Confirm zero stale file warnings.
   - If available, update `codebase_memory` graph: `codebase-memory-mcp cli index_repository --repo-path "D:/Projects/Software/Stet"`.

4. **Final Workspace Test Verification**:
   - Run: `cargo test --workspace --locked`
   - Run: `node --test (Get-ChildItem crates\stet-desktop\web\tests\*.test.mjs).FullName`
   - Run: `pwsh -NoProfile -File tools\verify\test-evidence-guards.ps1`
   - Verify 100% of all tests pass with zero failures.

## Output
Write your findings to `d:\Projects\Software\Stet\.agents\teamwork\worker_docs_rag_2\report.md` and write a self-contained 5-component `handoff.md` in `d:\Projects\Software\Stet\.agents\teamwork\worker_docs_rag_2\`.
When finished, send a message to parent (`2df35e88-3ce9-446d-9656-338ee2421afa`) summarizing your results.
