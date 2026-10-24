# Owner review of the Stet rewrite

2026-09-28. Based on the eight requested entry documents, approved brief/plan/handoff, relevant reuse/migration/evaluation sections, historical index, actual P0 source and an independent headless test run. This is a project/execution review, not a full source-security audit or new desktop qualification.

## Assessment

**The direction is sound; execution needs tighter control.** A separate V2, preserving V1, selective reuse, feasibility proofs and a safe end-to-end slice are sensible responses to the maintenance problems described in the old audit. Rust alone does not prove better usability or maintainability. Success still depends on the same editing, native-input and model behavior working in the assembled product.

Documentation is worth keeping, but the previous handoff made the next agent reconstruct project state from repeated narratives. The rewrite is still at its first feasibility gate. Twenty-six passing state tests do not mean the product is close to release. No defensible percentage-complete or delivery-date estimate is available.

## Findings and changes

| Finding | Evidence / implication | Action in this revision |
|---|---|---|
| Folder was not independently usable as a handoff | Current docs depended on two sibling folders for authority/design; another agent could miss the binding brief | Copied approved package, historical Markdown and selected complete design assets into reference; original paths/hashes retained |
| Multiple checkpoints disagreed about what was current | Root files carried 13/16-test snapshots; docs carried 26; HANDOFF still had a 16-test command paragraph | Root files now point to one current STATUS; old copies preserved |
| Immediate plan lagged code | Old plan instructed removing bottom buttons after inline proof, despite source already having removed them | Next task verifies the existing repair and fixes only remaining evidenced failures |
| UI evidence was weaker than test counts suggested | State tests bypass parts of event dispatch; injected inputs failed their own control; earlier 100k screenshots were mislabeled and corrected | Physical worksheet requires visible mode/control check, exact revision and pass/fail/unverified outcomes |
| P0 could consume unbounded effort | Repeated UI patches, failed automation/provider attempts and persistent mixed-DPI defects | One falsifiable experiment per task, three-failed-hypothesis stop, explicit next experiment/fallback decision; no implied endless retry |
| Package boundaries could encourage unsafe deferral | Slice needs native/structural/readiness safety, while later package titles sound like first implementation of those concerns | Clarified that package 3 includes mandatory safety; 4/5 broaden behavior and proof |
| Model integration risk needs an early signal | Existing evaluation plan already specifies eight integration cases, distinct from the later comparison | Run that smoke when the real path exists; keep model/prompt winner selection at package 8 |
| No V2 version history at root | Git reported no repository | Recorded source hashes; recommend scoped local version-control setup before further source changes |
| Handoff carried harness-specific operational baggage | Old provider failures, model preferences and permissions mixed with current work | Preserve history separately; current instructions depend on actual tools, without mandatory delegation/provider setup |

## What I would keep as the project owner

- Preserve V1 until the replacement earns cutover through evidence.
- Keep UI feasibility before committing to a full product framework.
- Require representative native editor/browser/Electron automatic replacement, plus safe refusal and recovery.
- Build one safe Full Correction path before expanding settings/chat/modes.
- Keep exact protected structure and protocol completeness as runtime gates, and prose quality as an evaluation responsibility.
- Keep frozen comparative evaluation and read-only migration/rollback before release.
- Keep the Mac boundary now and its hardware release later.

The existing plan already avoids some common rewrite mistakes: no bulk native-code transplant, no empty production crate forest, no model winner based on filenames, and no migration that destroys the old profile. Those constraints should survive the handoff.

## What I would manage differently

**Measure progress by risk retired and working journeys.** At the end of a session, ask which gate closed, which hypothesis was falsified, or which precise external observation is missing. More tests and more documents are supporting work; they do not replace a demonstrated user journey.

**Use a short physical verification session now.** The current repair is present. Obtain the missing interaction result before patching it again. Combine checks that share the same setup, and identify the binary so results do not drift between revisions.

**Keep framework investment conditional.** Iced is a candidate. Preserve the required interaction and multi-monitor behavior, then decide from actual proof. A failed criterion can justify the approved fallback experiment; it cannot justify calling a clipped or unselectable interface accepted.

**Keep the first product milestone narrow in breadth and complete in safety.** Package 3 should demonstrate the ordinary Full Correction journey and honest recovery. It does not need every settings surface, but it must not defer native/structural integrity to later packages.

**Do not broaden the rewrite while feasibility is unresolved.** No new framework, dependency, extra architecture layer or feature is introduced here. If schedule or budget later requires reduced scope, make that an explicit product decision with affected requirements listed.

## Next management checkpoint

Review P0-02/03 physical results and P0-04 diagnostic evidence. The lead should return one of:

1. Repaired behavior passes; finish the remaining P0 matrix.
2. Specific remaining failure, falsifiable hypothesis and bounded next experiment.
3. Evidence that warrants the approved fallback proof.
4. Missing physical setup/context, with exact steps needed to obtain it.

Package 2 remains blocked until P0 is accepted. Scope and gate changes require an explicit recorded decision. This review does not approve shipping or reduce your requirements.

## Practical handoff

Give the receiving agent the whole `Stet v2` folder and say:

> Execute docs/GOAL.md. Start from docs/HANDOFF.md and continue the full rewrite automatically across accepted tasks and packages. Pause only for a prepared owner dependency or a verification step the owner can resolve materially more efficiently. Preserve all gates and resume the same goal after my reply.

The folder contains enough context and fixture source to resume P0. Later V1 reuse/migration/evaluation dependencies are disclosed in [reference/README](reference/README.md). Build environments still need the pinned toolchain/dependencies; packaged references do not include model weights, backend binaries or personal data.

