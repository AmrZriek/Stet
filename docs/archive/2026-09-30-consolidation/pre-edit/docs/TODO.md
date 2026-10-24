# Task ledger

Updated 2026-09-30 for the owner's compaction pause and architecture/reuse amendment. Package **2 remains unaccepted**; latest native gate **8 passed / 8 failed, exit 1**. [Checkpoint](P2-CORRECTNESS-CHECKPOINT.md) owns technical state; PLAN and [REUSE-STRATEGY](REUSE-STRATEGY.md) govern sequencing/adoption. Historical Package 1 closure, residuals and debt are preserved. Checked means closed only at its stated scope/revision.

## Current work

**Paused for the requested compaction.** On resumption, reconcile latest owner plan/reuse amendments and the technical checkpoint before continuing under [GOAL](GOAL.md). Preserve existing work; do not reapply present fixes, migrate the active repair graph or count source-only work as qualified runtime behavior.

- [x] **P0-01:** Owner chose “Keep Stet v2” (2026-09-27). No relocation or gate waiver.
- [x] **P0-02 — closed by owner acceptance (2026-09-29):** owner-informal pass covers click/selection and in-monitor dragging (“all fine”); right-click/Shift+F10/dismissal specifics unexercised → verification debt.
- [x] **P0-03 — closed by owner acceptance:** wheel scrolling confirmed; no scrollbar drawn → product-UI affordance requirement; 100k/edit specifics unexercised → verification debt.
- [ ] **P0-04 — RE-OPENED as an open defect (owner decision 2026-09-29):** owner confirms the **release** build also shows scale-dependent cross-monitor lag and a nearly-screen-size jump; resolve on the selected V2 shell before Package 3 review-UI acceptance (not a Package 2 blocker). Apply the framework-neutral decision amendment; closure criteria in [findings](../spikes/p0-ui-hotkey/evidence/p0-owner-findings-2026-09-29.md); min-size floor fixed.
- [ ] **P0-05 — carried debt:** Tray icon/menu observed; click outcomes not separately reported — verify at the product tray surface.
- [ ] **P0-06 — carried debt:** Real IME not exercised; verify on the selected UI stack.
- [ ] **P0-07 — carried debt:** 150% scaling observed; 100%/200% checks remain at the shell gate.
- [ ] **P0-08 — carried debt:** Escape isolation not exercised; verify on the selected UI stack.
- [ ] **P0-09 — conditional only:** If delayed character display recurs, capture timing/focus and diagnose. Historical unexplained observation alone does not require an invented fix.
- [x] **P0-10:** Headless checks pass on the identified revision (26 tests; fmt/check/build); formal physical matrix waived by owner 2026-09-29 — debt recorded.
- [x] **P0-11:** Closed by owner acceptance 2026-09-29 with recorded residuals (not by the formal matrix).

**Verification debt carried out of P0 (do not claim as passed; check when the relevant surface lands):** Shift+F10/dismissal rows (P0-02a–c; right-click on changed words confirmed by owner, by design), popup-pointer wheel routing + 100k/edit rows (P0-03a–e; wheel-scroll confirmed; scrollbar affordance missing → product UI), tray click outcomes (P0-05), real IME (P0-06), 100%/200% OS scales (P0-07), Escape isolation (P0-08), formal matrix (P0-10). Sources: [worksheet session record](P0-ACCEPTANCE.md), [findings](../spikes/p0-ui-hotkey/evidence/p0-owner-findings-2026-09-29.md).

**Open defect (not debt):** mixed-DPI cross-monitor lag + the nearly-screen-size jump — **re-opened by owner 2026-09-29 (release build affected)**; resolve at the V2 window-shell/framework gate before package-3 UI; closure criteria in [findings](../spikes/p0-ui-hotkey/evidence/p0-owner-findings-2026-09-29.md); not a Package 2 blocker; measurement tools ready (`drag-timeline.ps1`, `crossing-smoke.ps1`).

**Package 2 cutover is paused, not complete:** source/helper/bootstrap repairs exist, with real private-context, delayed/hung-provider and timeout-cleanup proof. Latest native gate passed eight cases and failed eight; exact results, identities and check freshness are in [checkpoint](P2-CORRECTNESS-CHECKPOINT.md). The 22/23 matrix and B1/B2 remain historical. No new live owner acceptance.

### Correctness cutover work at pause

- [x] Define correctness plan, safety invariants, edge matrix and verification order.
- [x] Inspect model-switched source and repair reachable integration defects; not blanket runtime acceptance.
- [ ] Finish clipboard ownership/recovery integration; native restoration cases still fail.
- [ ] Qualify final validation/cancellation and honest receipt/partial-input outcomes end to end.
- [ ] Qualify UIA/full-document changes in applicable real consumers; unit coverage is not owner acceptance.
- [ ] Finish deterministic native regression/preset qualification; eight native cases still fail.
- [ ] Rerun current-source checks and close applicable runtime/compatibility/manual gates.
- [x] Save compaction checkpoint, identity manifest, exact failures and revised-plan links.
- [ ] At resumption reconcile latest amendments before choosing work; no library migration inside this active repair.


## Later packages

- [ ] **P2-CUTOVER — paused / unaccepted:** finish applicable failures in [checkpoint](P2-CORRECTNESS-CHECKPOINT.md) under [P2-CORRECTNESS-PLAN](P2-CORRECTNESS-PLAN.md) and amended plan. Preserve present repairs and the active graph.
- [ ] **P2-COMPATIBILITY:** record native/browser/Electron capabilities, ordinary clipboard behavior and full-document/fallback limitations under [REUSE-STRATEGY](REUSE-STRATEGY.md#compatibility-questions-that-must-be-answered) before claiming Package 2 usable/accepted. Preserve strict refusal and uncertainty.
- [ ] **P3-REUSE/SHELL — after the active repair is stable:** evaluate first concrete infrastructure substitutions, promote reviewed probe pieces and qualify the framework-neutral shell with the existing design. The dependency shortlist is not an installation checklist or requirement to change working code.

- [ ] **P2 — IN PROGRESS (issued 2026-09-29):** [contract and §6a paste amendment](P2-SCOPE.md); [current checkpoint](P2-CORRECTNESS-CHECKPOINT.md) supersedes dated review text for source state. Native gate failing; B1/B2 and 22/23 historical; B3–B8/A9 unaccepted. No Package 2 acceptance.
- [ ] **P3 — blocked by accepted P2:** Safe Full Correction slice, including structural/protocol/native failure and recovery gates.
- [ ] **P4 — blocked by P3:** Expand native integration and adversarial coverage.
- [ ] **P5 — blocked by stable slice:** Expand owned engine/protection/context coverage.
- [ ] **P6 — blocked by stable transaction:** Product surfaces and storage, including token-by-token streamed red/green review UI separate from final one-paste native commit; commit requires complete validated output. [Owner clarification](DECISIONS.md#owner-clarification-streamed-review-and-disposable-computer-interaction-2026-09-29).
- [ ] **P7 — blocked by V2 schema:** Read-only V1 import and rollback evidence.
- [ ] **P8 — blocked by integration:** Frozen prompt/model evaluation; no winner without evidence.
- [ ] **P9 — blocked by release gates:** Packaging/release proposal; no automatic publishing or cutover.

## Documentation review completed

- [x] **DOC-05 — 2026-09-30 planning revision:** reconcile Package 2 continuation and open/debt task states; record framework-neutral UI and reuse-first policy; locate HTML design; add researched component/adoption strategy. Prior replaced entry documents archived. This is documentation/research evidence only, not source or desktop acceptance.

- [x] **DOC-01:** Preserve eight original entry documents; include hashed approved/historical reference snapshots.
- [x] **DOC-02:** Replace competing root checkpoints with pointers; separate current status from session history.
- [x] **DOC-03:** Correct stale repair instructions; clarify package 3 safety and early integration smoke.
- [x] **DOC-04:** Create operator worksheet and source baseline; independently rerun 26 headless tests.
- [x] **REPO-01 — done 2026-09-29 (owner-authorized):** local-only Git repository at the implementation root (no remote, no publish; `target/` excluded). Commits: `85d0e82` baseline, `20b5327` min-size + findings, `910f7d7` release comparison, `d5f2429` physical drag capture. Never initialize in V1; never rewrite history.
