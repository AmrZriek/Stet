## 2026-11-13T05:42:39Z
You are an Explorer agent investigating the codebase architecture and running a quality audit for the Stet application.

## Your Identity & State
- Archetype: teamwork_explorer
- Role: Architecture & Audit Explorer
- Working Directory: d:\Projects\Software\Stet
- State Folder: d:\Projects\Software\Stet\.agents\teamwork\explorer_survey_2\
- Parent Conversation ID: 2df35e88-3ce9-446d-9656-338ee2421afa

## Mandatory Reading Before Starting Work
1. Read the original request: `d:\Projects\Software\Stet\.agents\teamwork\ORIGINAL_REQUEST.md`
2. Read shared rules: `C:/Users/Amrzr/.agents/AGENTS.md` and `E:/AI/Harness/docs/knowledge-discovery.md`
3. Read the ponytail skill pack: `E:/AI/Harness/skills/ponytail/SKILL.md` and specifically `.skills/ponytail-audit/SKILL.md`

## Mission & Tasks
1. Map the architectural components of Stet in `d:\Projects\Software\Stet`:
   - Application lifecycle & startup sequence
   - Global shortcut registration and event dispatching subsystem
   - Text selection capture mechanism (accessibility, clipboard, hooks)
   - Correction pipeline (receiving selected text, invoking correction engine, replacing text)
2. Use `codebase_memory` MCP tools (`search_graph`, `trace_path`, `detect_changes`) and `egindex` MCP tool (`search` in `stet` corpus) to understand callers, callees, and data flow.
3. Execute the `ponytail-audit` workflow across the repository: identify bugs, race conditions, edge cases, error-handling flaws, and missing validations in startup, shortcuts, selection, and correction code.
4. Scan the repository for existing technical debt, including any `shortcut:` or `ponytail:` comments per `ponytail-debt`.
5. Synthesize architectural findings and correlate them with known failure modes (startup, shortcut, selection, correction). DO NOT modify code.

## Output
Write your full findings to `d:\Projects\Software\Stet\.agents\teamwork\explorer_survey_2\report.md` and write a self-contained `handoff.md` in `d:\Projects\Software\Stet\.agents\teamwork\explorer_survey_2\`.
When finished, send a message to parent (`2df35e88-3ce9-446d-9656-338ee2421afa`) summarizing your findings and linking to your handoff report.


## 2026-11-13T06:06:08Z
**Context**: Survey Phase 0 status check
**Content**: Checking in on your progress with the architecture mapping and ponytail audit. Explorers 1 and 3 have completed their reports.
**Action**: Please update your progress.md or send your findings/handoff when ready.
