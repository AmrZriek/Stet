# Task ledger

Updated 2026-09-29. One active package: **2 (in flight, 22/23 automated rows passing, A9 the only open row)** — Package 1 closed by owner acceptance 2026-09-29 with recorded residuals; unexercised P0 checks are verification debt (see below). [STATUS](STATUS.md) owns facts; [PLAN](IMPLEMENTATION-PLAN.md) owns sequencing; [physical worksheet](P0-ACCEPTANCE.md) owns verification steps. Checked means evidence exists.

## Current work

Execute these rows under [GOAL](GOAL.md): continue to the next unblocked row/package automatically. If a row needs the owner, prepare and bundle the concrete checks, then continue useful independent work in the current package. Do not stop merely because one row is complete.

- [x] **P0-01:** Owner chose “Keep Stet v2” (2026-09-27). No relocation or gate waiver.
- [x] **P0-02 — closed by owner acceptance (2026-09-29):** owner-informal pass covers click/selection and in-monitor dragging (“all fine”); right-click/Shift+F10/dismissal specifics unexercised → verification debt.
- [x] **P0-03 — closed by owner acceptance:** wheel scrolling confirmed; no scrollbar drawn → product-UI affordance requirement; 100k/edit specifics unexercised → verification debt.
- [x] **P0-04 — RE-OPENED as an open defect (owner decision 2026-09-29):** owner confirms the **release** build also shows scale-dependent cross-monitor lag and a nearly-screen-size jump; resolution point = V2 window-shell/framework gate before the package-3 review UI (not a Package 2 blocker); closure criteria + candidate paths in [findings](../spikes/p0-ui-hotkey/evidence/p0-owner-findings-2026-09-29.md); min-size floor fixed.
- [x] **P0-05:** Tray icon/menu (Show fixture proof, Quit) observed; click outcomes not separately reported — carry to the product tray surface.
- [x] **P0-06:** Not exercised — verification debt (real IME never set up).
- [x] **P0-07:** 150% scaling confirmed by owner; 100%/200% not exercised — verification debt.
- [x] **P0-08:** Not exercised — verification debt.
- [ ] **P0-09 — conditional only:** If delayed character display recurs, capture timing/focus and diagnose. Historical unexplained observation alone does not require an invented fix.
- [x] **P0-10:** Headless checks pass on the identified revision (26 tests; fmt/check/build); formal physical matrix waived by owner 2026-09-29 — debt recorded.
- [x] **P0-11:** Closed by owner acceptance 2026-09-29 with recorded residuals (not by the formal matrix).

**Verification debt carried out of P0 (do not claim as passed; check when the relevant surface lands):** Shift+F10/dismissal rows (P0-02a–c; right-click on changed words confirmed by owner, by design), popup-pointer wheel routing + 100k/edit rows (P0-03a–e; wheel-scroll confirmed; scrollbar affordance missing → product UI), tray click outcomes (P0-05), real IME (P0-06), 100%/200% OS scales (P0-07), Escape isolation (P0-08), formal matrix (P0-10). Sources: [worksheet session record](P0-ACCEPTANCE.md), [findings](../spikes/p0-ui-hotkey/evidence/p0-owner-findings-2026-09-29.md).

**Open defect (not debt):** mixed-DPI cross-monitor lag + the nearly-screen-size jump — **re-opened by owner 2026-09-29 (release build affected)**; resolve at the V2 window-shell/framework gate before package-3 UI; closure criteria in [findings](../spikes/p0-ui-hotkey/evidence/p0-owner-findings-2026-09-29.md); not a Package 2 blocker; measurement tools ready (`drag-timeline.ps1`, `crossing-smoke.ps1`).

**Package 2 is in flight:** fixture matrix previously passed 22/23 rows (A9 needs external foreground lock). Default-Spell-check Notepad B1's 32-character replacement was visibly corrupted. The bounded-readback host verified two 25-character uppercase selections. A subsequent 376-unit full-document selection returned `uncertain(verify_unavailable)` and the owner saw missing line breaks; uppercase ASCII is intended, lost line breaks are not. Neither full-document edit nor original B1 passed. The listener summary incorrectly labeled verified runs as failures; the reporting fix applies to future binaries only. [Run report](evidence/p2-live-run-2026-09-29.md).

## Later packages

- [ ] **P2 — IN PROGRESS (issued 2026-09-29):** [contract](P2-SCOPE.md); fixture matrix 22/23 previously passed, A9 unverified. **Open B1:** diagnose full-document newline loss and UIA read unavailability, then verify original 32-character selection with Spell check On and a fresh listener; two 25-character runs demonstrate real Notepad readback but not default-setting B1. Default-Spell-check character corruption remains separately unresolved. Evidence: [run report](evidence/p2-live-run-2026-09-29.md). Owner rows B2–B8 and real-editor/browser/Electron acceptance remain.
- [ ] **P3 — blocked by accepted P2:** Safe Full Correction slice, including structural/protocol/native failure and recovery gates.
- [ ] **P4 — blocked by P3:** Expand native integration and adversarial coverage.
- [ ] **P5 — blocked by stable slice:** Expand owned engine/protection/context coverage.
- [ ] **P6 — blocked by stable transaction:** Product surfaces and storage.
- [ ] **P7 — blocked by V2 schema:** Read-only V1 import and rollback evidence.
- [ ] **P8 — blocked by integration:** Frozen prompt/model evaluation; no winner without evidence.
- [ ] **P9 — blocked by release gates:** Packaging/release proposal; no automatic publishing or cutover.

## Documentation review completed

- [x] **DOC-01:** Preserve eight original entry documents; include hashed approved/historical reference snapshots.
- [x] **DOC-02:** Replace competing root checkpoints with pointers; separate current status from session history.
- [x] **DOC-03:** Correct stale repair instructions; clarify package 3 safety and early integration smoke.
- [x] **DOC-04:** Create operator worksheet and source baseline; independently rerun 26 headless tests.
- [x] **REPO-01 — done 2026-09-29 (owner-authorized):** local-only Git repository at the implementation root (no remote, no publish; `target/` excluded). Commits: `85d0e82` baseline, `20b5327` min-size + findings, `910f7d7` release comparison, `d5f2429` physical drag capture. Never initialize in V1; never rewrite history.

