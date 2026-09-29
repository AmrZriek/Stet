# Task ledger

Updated 2026-09-29. One active package: **2 (in flight, 19/23 automated rows passing)** — Package 1 closed by owner acceptance 2026-09-29 with recorded residuals; unexercised P0 checks are verification debt (see below). [STATUS](STATUS.md) owns facts; [PLAN](IMPLEMENTATION-PLAN.md) owns sequencing; [physical worksheet](P0-ACCEPTANCE.md) owns verification steps. Checked means evidence exists.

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

**Package 2 is in flight:** contract issued 2026-09-29 as [P2-SCOPE](P2-SCOPE.md). The `spikes/p0-native/` workspace is **complete**: host (pump, epochs, token, sidecar client, clipboard engine, injection, verification, 23 scenario rows, CLI, `listen`), UIA sidecar, disposable fake target, Electron fixture 44.4.5, evidence writers. Gates green (lead-verified): `cargo fmt`, `cargo clippy` (0 warnings), 174 headless tests (114 host, 15 target, 45 sidecar). The first live run found and fixed five real defects (see [the run report](evidence/p2-live-run-2026-09-29.md)): the sidecar pipe direction was swapped (child died silently, `Access is denied`); the capture path had no ValuePattern support and mislabelled a missing pattern as `E_UIA_ERROR` instead of `unsupported`; a bare Win32 `EDIT` exposes no UIA TextPattern and this build's `EM_GETSEL` writes only the end position (fixture's text control now RichEdit 2.0, `RICHEDIT50W`); this RichEdit's UIA endpoints don't resolve against its `DocumentRange` (offsets now resolved by locating the selected text in the document text, exactly one occurrence, raw values kept as `endpoints_raw`); and three host design defects (capture payload parsed only for the `selected` outcome per §9.1, `focused_signature` re-read live from the sidecar, transaction writes its own §10 evidence). **Automated matrix: 19 of 23 rows pass** (A1–A8, A11–A20, A22; A15/A18 pass after the clipboard-engine fixes, though A15 currently passes by snapshotting whatever the live clipboard holds rather than its named format set); A1 passes repeatedly (4 consecutive runs) with full-path evidence; A9, A10, A23 being fixed. **No real editor measured yet** (the Notepad attempt never obtained a foreground window); B1–B8 owner rows not run.

## Later packages

- [ ] **P2 — IN PROGRESS (issued 2026-09-29):** contract = [P2-SCOPE](P2-SCOPE.md) (plan row 2 + native detail, brief §§6–11, audit rows L16–L21/L31–L35/L53–L55); workspace complete at `spikes/p0-native/` (`windows` 0.61.3, Rust 1.98.1): host, UIA sidecar, disposable fake target, Electron fixture 44.4.5, evidence writers; gates green (`fmt`, clippy 0 warnings, 174 headless tests). Live run found/fixed five defects; **19 of 23 automated rows pass** (A1–A8, A11–A20, A22; A15/A18 pass after the clipboard-engine fixes, though A15 currently passes by snapshotting whatever the live clipboard holds rather than its named format set). Remaining: finish A9/A10/A23, re-run the full automated set, then the owner runbook for B1–B8. Exit only on native editor/browser/Electron success plus refusal/race/format/deadline evidence.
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

