Run a full review of the Stet app, producing a verified `/plan` first before making changes, and implement fixes for all verified findings. Check detailed logs first and foremost to diagnose immediate issues (selection failures, correction failures, startup issues, and shortcut problems, ignoring recent GPU issues due to power saving mode), follow the ponytail skill pack, keep documentation up to date, and maintain and use the egindex RAG system.

Working directory: d:\Projects\Software\Stet
Integrity mode: development

## Requirements

### R1. Deep Log Investigation and Verified Planning
Review the application by checking deep logs first and foremost to diagnose immediate issues, ensuring detailed logging is enabled and examined for selection failures, correction failures, startup issues, and shortcut problems (ignoring recent GPU issues caused by power saving mode). Produce a comprehensive `/plan` detailing all identified issues and independently verify every finding before making any code changes.

### R2. Remediation and Quality Standards
Load and follow the `ponytail` skill pack (`E:/AI/Harness/skills/ponytail/SKILL.md` or `C:/Users/Amrzr/.agents/skills/ponytail/`), applying `ponytail-audit` for whole-repo quality auditing, `ponytail-core` for minimal complete fixes preserving errors and validation, `ponytail-review` for reviewing modifications, and `ponytail-debt` for tracking any `shortcut:` markers. Implement verified fixes for the identified startup issues, selection failures, correction failures, and shortcut problems in `d:\Projects\Software\Stet`.

### R3. RAG Maintenance and Documentation
Adhere to the shared rules in `C:/Users/Amrzr/.agents/AGENTS.md` and `E:/AI/Harness/docs/knowledge-discovery.md`, actively using `egindex` (specifically the `stet` and `skills` corpora), `codebase_memory`, and `mnemosyne`. Keep all project documentation up to date alongside code modifications, and rebuild the `stet` corpus with `E:/AI/eg2-index/.venv/Scripts/python.exe -B E:/AI/Harness/tools/build_corpora.py stet` after substantive changes.

## Acceptance Criteria

### Audit, Planning, and Verification
- [ ] Detailed logs have been checked and deep logging confirmed active for failure diagnosis
- [ ] A written `/plan` is produced and all findings (selection failures, correction failures, startup issues, shortcut problems) are independently verified before any code edits begin
- [ ] Recent GPU errors associated with power saving mode are explicitly excluded from investigation findings
- [ ] The `ponytail` skill pack is loaded and its audit, core, review, and debt workflows are executed

### Remediation
- [ ] Verified selection failures, correction failures, startup issues, and shortcut problems are resolved with minimal complete fixes
- [ ] All existing and new tests pass, with no regressions in app startup or shortcut execution
- [ ] Any temporary compromises or deferred items are tagged with `shortcut:` comments per `ponytail-debt`

### Documentation and RAG Freshness
- [ ] Documentation and project notes are updated to reflect the findings and changes made
- [ ] The `stet` index is rebuilt via `E:/AI/eg2-index/.venv/Scripts/python.exe -B E:/AI/Harness/tools/build_corpora.py stet` and reports zero stale file warnings
- [ ] No files are permanently deleted; any required file removal follows the Windows Recycle Bin protocol
