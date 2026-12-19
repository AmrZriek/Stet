# Document map — every Markdown file in this workspace

Updated 2026-12-02. This map routes readers to the documents that own
requirements, decisions, gates, plans and evidence.

Start implementation at the [engineering guide](README.md). The latest staged
build and verification are linked from [STATUS](STATUS.md).

[Desktop regressions, 2026-11-08](evidence/desktop-regressions-2026-11-08.md) records
the close-during-load and cold-load repairs, delivery logging and model fixtures
tested in that session.

The [2026-11-02 handoff](HANDOFF-2026-11-02-ENTER-ACCEPT.md) records the Enter
report from the live log, the arriving-window fix and verification from that run.

The [2026-11-01 handoff](HANDOFF-2026-11-01-MODEL-LOAD-AND-PREVIEW.md) owns the status card's
mixed-DPI size, the streaming preview's centring, the answer-instead-of-correction refusals, the
settled model-load diagnosis and the open catalog decision.

The [October 26 public-release handoff](HANDOFF-2026-10-26-PUBLIC-RELEASE.md) and
[October 25 owner handoff](HANDOFF-2026-10-25-OWNER-FOLLOWUPS.md) record the
qualification state at those checkpoints.

The 2026-10-24 workspace consolidation moved the active implementation from
`Stet v2` to `D:/Projects/Software/Stet`. The [workspace archive](../archive/README.md)
owns local V1/reference retention; the [consolidation record](evidence/workspace-consolidation-2026-10-24.md)
records the migration and retired artifacts. Historical receipts retain their
observed paths; an old raw evidence path is not a promise that its files remain.

## 1. Authority tiers

Read in this order. A lower tier never overrides a higher one.

| Tier | Meaning | Files |
|---|---|---|
| 1 | Owner's current explicit instruction and safety rules | not in this repository |
| 2 | Approved product baseline and its amendments | [contracts](contracts/README.md), [DECISIONS](DECISIONS.md) |
| 3 | Execution plan | [IMPLEMENTATION-PLAN](IMPLEMENTATION-PLAN.md), [REUSE-STRATEGY](REUSE-STRATEGY.md) |
| 4 | Startup procedure and work rules | [README](README.md), this map |
| 5 | Evidence and state, never permission | [STATUS](STATUS.md), [TODO](TODO.md), `docs/evidence/`, `spikes/*/evidence/` |
| 6 | Provenance and prior results only | [document archive](archive/README.md), [workspace archive](../archive/README.md) |

## 2. Consolidation verification, 2026-10-04

The 2026-09-30 consolidation moved and re-pointed documents. It deleted nothing. The
original rewrite plan was **relocated and superseded in authority, not rewritten away**.

Recomputed against the recorded manifests:

| Manifest | Entries | Result |
|---|---|---|
| [MOVE-MANIFEST](archive/2026-09-30-consolidation/MOVE-MANIFEST.json) | 71 | all present at the recorded `archived` path, all SHA-256 identical |
| [PRE-EDIT-MANIFEST](archive/2026-09-30-consolidation/PRE-EDIT-MANIFEST.json) | 11 archived + 4 protected | all 11 present and identical |
| [SNAPSHOT-MANIFEST](archive/2026-09-30-consolidation/reference/SNAPSHOT-MANIFEST.json) | 69 | all 69 resolvable and identical |
| [contracts](contracts/README.md) | 5 | byte-identical to the approved 2026-09-26 text |

[SNAPSHOT-MANIFEST](archive/2026-09-30-consolidation/reference/SNAPSHOT-MANIFEST.json)
stores **historical** destination paths, so a naive check reports 61 files "missing".
That is the documented behaviour, not loss; the move manifest carries the present paths.

### What actually changed

| Changed | Superseded by | Still true |
|---|---|---|
| `rewrite/` as planning authority (2026-09-13 to 2026-09-26) | [contracts](contracts/README.md) | its audits, measurements and inventory remain evidence |
| `rewrite/PLAN-V2.md` P0–P7 phase tree | [IMPLEMENTATION-PLAN](IMPLEMENTATION-PLAN.md) packages 1–9 | package order and safety intent are preserved |
| "Extend `crates/` in place, port nothing, delete V1" | independent V2 workspace; selective promotion | reuse-by-review, not wholesale transplant |
| Pure-Rust UI, Iced/Slint only | framework-neutral; Tauri/WebView2 eligible | all functional gates stay |
| macOS out of scope | later gated macOS 13+ hardware release | missing Mac evidence blocks Mac only |
| Semantic output guards (rewrite D-V2-02) | **still binding** | guards stay removed; quality is evaluated offline |

## 3. Active documents

Everything here is current. Nothing here is superseded.

### Root

| File | What it is | Open it when |
|---|---|---|
| [../README.md](../README.md) | Product overview, setup and build commands | Getting started with Stet |
| [../AGENTS.md](../AGENTS.md) | Repository entry points for agents | Resuming work in the checkout |
| [../context.md](../context.md) | System architecture and dated engineering notes | Tracing behavior across components |
| [../dist/README.md](../dist/README.md) | Selected local build, executable identity, helpers, profiles and retention | Launching or testing Stet |
| [../archive/README.md](../archive/README.md) | Workspace archive layout: V1 source/profile reference, superseded V2 handoffs/reviews and migration records | Locating retained pre-consolidation material |

### docs/ — procedure, state and plan

| File | What it is | Open it when |
|---|---|---|
| [README.md](README.md) | **The only implementation entry point.** Startup, continuation, authority, document maintenance, completion and external prerequisites | Every session, first |
| [STATUS.md](STATUS.md) | Latest known evidence, limitations and the next action | Every session, second |
| [STATUS-ARCHIVE-2026-11.md](STATUS-ARCHIVE-2026-11.md) | Verbatim status checkpoints from 2026-10-18 through 2026-11-27 | Tracing older historical builds or fixes |
| [TODO.md](TODO.md) | Task list, open gates, carried debt | Every session, third |
| [OWNER-VERIFICATION.md](OWNER-VERIFICATION.md) | **The only owner-check list**: remaining owner-only checks grouped by surface, with steps, expected observation and the automated evidence that exists; nothing in it is claimed as passed | Before asking the owner to test anything |
| [superpowers/plans/2026-10-17-package-6-product-surfaces.md](superpowers/plans/2026-10-17-package-6-product-surfaces.md) | Execution plan for the Package 6 product-surfaces push | Historical plan, **not a task list** (tasks live in TODO) |
| [IMPLEMENTATION-PLAN.md](IMPLEMENTATION-PLAN.md) | Packages 1–9: inputs, deliverable, exit evidence, shared runtime and release checks | Planning or resuming a package |
| [DECISIONS.md](DECISIONS.md) | Dated owner decisions and amendments that supersede the baseline | Before changing scope, safety or architecture |
| [REUSE-STRATEGY.md](REUSE-STRATEGY.md) | Component selection, adoption records, provenance, notices, UI/design boundary | Choosing or adopting any dependency or component |
| [DESIGN.md](DESIGN.md) | Desktop surface/color roles and the owner's neutral-gray palette amendment | Editing UI colors, borders, document/field surfaces or Review behavior |
| [P2-SCOPE.md](P2-SCOPE.md) | Issued Package 2 native probe scope; execution-only | Investigating a P2 native/clipboard requirement |
| [P2-CORRECTNESS-PLAN.md](P2-CORRECTNESS-PLAN.md) | Package 2 correctness cutover and regression gate; execution-only | Investigating a P2 repair or its invariants |
| [P2-CORRECTNESS-CHECKPOINT.md](P2-CORRECTNESS-CHECKPOINT.md) | Package 2 saved evidence checkpoint; execution-only | Needing a specific prior P2 result |
| [CODEX-COMPUTER-USE-HANDOFF.md](CODEX-COMPUTER-USE-HANDOFF.md) | Owner-requested GPT-6 Luna GUI-testing assignment, 2026-10-01, **complete at its stated scope** | Reading its report or dispatch receipt only. Do not rerun |
| [DOCUMENT-MAP.md](DOCUMENT-MAP.md) | This file | Locating any document |
| [SEMANTIC-INDEX.md](SEMANTIC-INDEX.md) | Shared semantic corpus and code graph, query and refresh commands, and document precedence | Finding the owner of a concept or tracing a symbol |

### docs/contracts — approved baseline with dated additions

Read by task, not end to end. [contracts/README.md](contracts/README.md) explains the
superseded clauses.

| File | What it is | Open it when |
|---|---|---|
| [contracts/README.md](contracts/README.md) | Contract index and interpretation rules | Before reading any contract |
| [contracts/DECISION-BRIEF.md](contracts/DECISION-BRIEF.md) | The approved product, native, engine and data baseline | Implementing any numbered decision |
| [contracts/MIGRATION-MAP.md](contracts/MIGRATION-MAP.md) | Settings/storage coverage and the historical V1 key mapping (import retired 2026-10-24) | Designing storage/UI, or tracing a historical mapping decision |
| [contracts/EVALUATION-PLAN.md](contracts/EVALUATION-PLAN.md) | Preregistration, smoke and held-out evaluation protocol | Running integration smoke or model/prompt qualification |
| [contracts/PROMPT-ENGINEERING-REVIEW.md](contracts/PROMPT-ENGINEERING-REVIEW.md) | Task inventory and candidate prompt/message bodies | Building task messages or prompt fixtures |
| [contracts/REUSE-MAP.md](contracts/REUSE-MAP.md) | Per-module V1 Rust COPY/ADAPT disposition | Considering a specific V1 Rust module |

## 4. Active evidence — docs/evidence/

Dated reports. A report qualifies only the source/binary it names. None of these is a
task list or permission.

| File | What it records |
|---|---|
| [evidence/release-2.0.0-2026-12-19.md](evidence/release-2.0.0-2026-12-19.md) | Stet 2.0.0 review, OSD/README changes, all verification gates, unsigned installer/update-archive hashes, staged build identity and open release steps |
| [evidence/stet-desktop-reliability-2026-11-27.md](evidence/stet-desktop-reliability-2026-11-27.md) | Runtime incident, why the suite stayed green, recovery repairs, exact build verification and open native checks |
| [evidence/audit-2026-11-22-independent-review.md](evidence/audit-2026-11-22-independent-review.md) and [remediation plan](evidence/audit-2026-11-22-remediation-plan.md) | Adjudicated findings and tested acceptance criteria from the prior audit |
| [evidence/review-2026-09-28.md](evidence/review-2026-09-28.md) | Owner-level documentation review and handoff revision |
| [evidence/planning-review-2026-09-30.md](evidence/planning-review-2026-09-30.md) | Architecture/reuse planning revision; documentation evidence only |
| [evidence/p2-live-run-2026-09-29.md](evidence/p2-live-run-2026-09-29.md) | First live native probe run, 2026-09-29 |
| [evidence/p2-qualification-2026-10-02.md](evidence/p2-qualification-2026-10-02.md) | Package 2 qualification continuation, A14/A22 repairs, Luna desktop observations |
| [evidence/p2-prerequisite-audit-2026-10-02.md](evidence/p2-prerequisite-audit-2026-10-02.md) | Remaining Package 2 prerequisites after reachable authorized work |
| [evidence/p3-foundation-2026-10-03.md](evidence/p3-foundation-2026-10-03.md) | Phase 3 core/engine foundation checkpoint; **historical interim evidence** |
| [evidence/p3-journey-2026-10-03.md](evidence/p3-journey-2026-10-03.md) | **Current** Package 3 journey record and open failures |
| [evidence/p3-engine-readiness-budget-2026-10-03.md](evidence/p3-engine-readiness-budget-2026-10-03.md) | Engine readiness and token-budget follow-up |
| [evidence/p6-product-surfaces-2026-10-17.md](evidence/p6-product-surfaces-2026-10-17.md) | Package 6 product-surfaces and wiring: per-card measured gaps, changes, defects before→after, command tails, limitations/PENDING, source appendix; **§11** is the 2026-10-17 build record and **§12** is the 2026-10-18 release correction (tab strip, tray, capture evidence, release hygiene) |
| [evidence/p4-p9-backlog-2026-10-17.md](evidence/p4-p9-backlog-2026-10-17.md) | Packages 4–9 non-blocking backlog: per-card gap, change, defects, commands and remaining owner-observable items; also records the root gate results |
| [evidence/rewrite-review-2026-10-18.md](evidence/rewrite-review-2026-10-18.md) | Comprehensive Package 4–9 review, repaired safety/integration defects, evaluator provenance, final checks and engineering-versus-owner requirement matrix; supersedes the claim that only owner verification remains |
| [evidence/phase4-audit-2026-10-23.md](evidence/phase4-audit-2026-10-23.md) | Original Phase 4–9 audit, with a correction to its initial hotkey fixture; companion JSON preserves original results |
| [evidence/phase4-repairs-2026-10-23.md](evidence/phase4-repairs-2026-10-23.md) | Repairs, regression evidence, independent final review, isolated candidate identity and remaining hang/model/physical acceptance limits; companion JSON preserves command receipts |
| [evidence/ui-review-2026-10-25.md](evidence/ui-review-2026-10-25.md) | UI/native review and owner follow-ups: capture/Undo, instruction editing, request transparency, shortcuts, history boundary, exact candidates and remaining verification matrix |
| [evidence/capture-workbench-final-2026-10-24.md](evidence/capture-workbench-final-2026-10-24.md) | Capture/UI/import-removal completion gates, release candidate hash, isolated live window checks and remaining acceptance limits |
| [evidence/mega-review-verification-2026-10-24.md](evidence/mega-review-verification-2026-10-24.md) | Independent claim-by-claim verification of the supplied consolidated Gemini review, bounded repairs, rejected prescriptions, regression evidence and architectural assessment |
| [evidence/workspace-consolidation-2026-10-24.md](evidence/workspace-consolidation-2026-10-24.md) | V1/V2 Git consolidation, retained local archive, obsolete artifact cleanup, path mappings and verification |
| [evidence/handoff-followup-2026-10-23.md](evidence/handoff-followup-2026-10-23.md) | Owner-reported journey reproduced from the running app's routine log (safe admission refusal, not a crash), real-engine refusal reproduction, loading/refusal/recovery feedback and terminology changes, the one published build, this pass's gates, verified-versus-unverified scope and the owner decisions still open |
| [evidence/v1-import-audit-2026-10-17/REPORT-v1-import-audit-2026-10-17.md](evidence/v1-import-audit-2026-10-17/REPORT-v1-import-audit-2026-10-17.md) | V1 c220ed6d key-mapping audit verdict, the six stale map rules and the fixture corpus decisions |
| [evidence/v1-import-audit-2026-10-17/key-table.md](evidence/v1-import-audit-2026-10-17/key-table.md) | Per-key table: 94 defaults + 2 non-default keys, verdict, cited line and evidence |
| [evidence/v1-import-audit-2026-10-17/map-crosscheck.md](evidence/v1-import-audit-2026-10-17/map-crosscheck.md) | Machine cross-check of every MIGRATION-MAP row against the V1 AST scan |
| [evidence/model-load-message-2026-11-01.md](evidence/model-load-message-2026-11-01.md) | Load-failure message reproduced outside the app against the stored b11554 and catalog b11669 servers (b11960 loads), the catalog gap for `lfm3`, and the one-failure-one-place Models-page repair with its red proof |
| [evidence/osd-dpi-size-2026-11-01.md](evidence/osd-dpi-size-2026-11-01.md) | Status card "too large sometimes": a physical size applied before a cross-DPI move, the tao `WM_DPICHANGED` handler that rescales it, the four-order probe table on the owner's 100%/150% displays, and the logical-size fix with its invariance test |
| [evidence/model-answer-refusal-2026-11-01.md](evidence/model-answer-refusal-2026-11-01.md) | Owner-reported "here is the corrected version, then notes, then it died": the two attempts and layout refusal in the app's own log, no crash, the answer-instead-of-correction cause, three measured prompt mitigations that changed nothing, and the refusal sentence that now names an answer |
| [evidence/backend-b12110-2026-11-04.md](evidence/backend-b12110-2026-11-04.md) | Backend bump to `b12110` (v0.9.0-dev) after LFM3/slowness owner report: acquired and hash-verified CPU/CUDA/cudart archives, full 55/55 matrix on RTX 3060, `-UpdateCatalog -AcceptExtractionBounds` pin applied and the rebuilt app republished (`build-7fb7b4f-20261105T002548`), profile repointed and the running instance re-on-GPU, LFM3 6/8 on the eight-case matrix (typo/protected still refuse), Ling's CPU-bound cause explained |
| [evidence/enter-accept-2026-11-02.md](evidence/enter-accept-2026-11-02.md) | Owner-reported Enter that "does not paste" while the button works: the live log showing three captures and zero replace requests, the measured ~1.3 s window where the panel is on screen before the correction is replaceable, the silent drop in the old keyboard gate, the one-envelope/shared-accept/armed-press fix, its live reproduction and the Dev Drive hard-link refusal that blocked a rerun |
| [evidence/prompt-matrix-2026-11-07.md](evidence/prompt-matrix-2026-11-07.md) | Dedicated prompt matrix after the LFM3 no-op report: the `prompt-matrix` example, four models × seven tasks × seven cases through the shipped wrapper and admission gates, baseline counts, the four refusal classes, 14 candidate bodies (none improved the capable models; the universal line-break/marker rule made refusals worse), and the measured LFM3 verdict (reasoning as content, delimiter echo, no-op on grammar, no content on multiline); per-cell admitted output and refusal reason in `evidence/prompt-matrix-2026-11-07/cells.json` |

Non-Markdown companions in the same directory: `phase4-audit-2026-10-23.json` preserves the original audit snapshot; `phase4-repairs-2026-10-23.json` binds repair sources, test receipts and candidate hashes; `*.sha256` source/evidence manifests,
`source-baseline-2026-09-28.json` / `source-baseline-2026-09-29.json` source-identity
baselines, and under `evidence/v1-import-audit-2026-10-17/` the scan/probe/integrity JSON plus the
Python scripts that reproduce every number in that audit.

## 5. Active code-level documents

| File | What it is |
|---|---|
| [../crates/stet-desktop/UI-CONTRACT.md](../crates/stet-desktop/UI-CONTRACT.md) | **The frozen UI seam**: inspect state keys, action names, views, tray, surface inventory, ownership matrix, the G1–G17 rulings and the verification hook | Before touching desktop host or web surfaces |
| [../crates/stet-desktop/README.md](../crates/stet-desktop/README.md) | Package 3 application host under qualification; the real Full Correction composition |
| [../crates/stet-native/README.md](../crates/stet-native/README.md) | Production native boundary promoted from the qualified Package 2 host |
| [../crates/stet-native-tests/README.md](../crates/stet-native-tests/README.md) | Native orchestration fixtures and explicit live clipboard regressions (G1–G8), with physical acceptance kept separate |
| [../tools/verify/README.md](../tools/verify/README.md) | Launch/screenshot/capture harness and its evidence rules (one binary per set, per-view provenance; dev-harness PNGs are not app evidence). Tray family: `tray-capture.ps1` (the one declared input-using path), `tray-inventory.ps1`, `check-capture-readiness.ps1` and `audit-evidence-set.ps1` |
| [../tools/packaging/README.md](../tools/packaging/README.md) | Installer build/guard scripts, honest unsigned status and the owner clean-machine checklist |
| [../.semantic-index/README.md](../.semantic-index/README.md) | Project entry points for the shared `stet` semantic corpus; index, not authority |
| [../fixtures/eval-2026-10-17/README.md](../fixtures/eval-2026-10-17/README.md) | Frozen 48-case development screen: ids, invariants, corpus digest and the later run command |
| [../fixtures/eval-confirmation-2026-10-18/README.md](../fixtures/eval-confirmation-2026-10-18/README.md) | Frozen independent confirmation sources, provenance and execution sequencing |
| [../fixtures/eval-spelling-2026-10-18/README.md](../fixtures/eval-spelling-2026-10-18/README.md) | Eight-case independent spelling development supplement; leaves baseline and confirmation bytes intact |
| [../tools/evaluation/README.md](../tools/evaluation/README.md) | Confirmation integrity, blinded result packages and paired human-rating analysis commands |
| [../spikes/p0-native/README.md](../spikes/p0-native/README.md) | Package 2 disposable native capture/clipboard/target probe |
| [../spikes/p0-ui-hotkey/README.md](../spikes/p0-ui-hotkey/README.md) | Package 1 Iced UI/hotkey fixture proof |
| [../spikes/p3-shell/README.md](../spikes/p3-shell/README.md) | Package 3 isolated Tauri 2.11.5/WebView2 shell candidate; fixture, not the product |
| [../spikes/p0-native/evidence/README.md](../spikes/p0-native/evidence/README.md) | What the Package 2 evidence hierarchy contains |
| [../spikes/p0-native/fixtures/electron/README.md](../spikes/p0-native/fixtures/electron/README.md) | Disposable Electron selection target |

## 6. Local-only history and retired raw evidence

The owner-supplied [MEGA-REVIEW.md](../archive/workspace-2026-10-24/v2-history/reviews/MEGA-REVIEW.md)
and its supporting census/reproducer notes now live under
`archive/workspace-2026-10-24/v2-history/reviews/`. They are local review input, not
implementation authority. Their independent dispositions are committed in
[the verification report](evidence/mega-review-verification-2026-10-24.md).
The ignored historical `.todo_base.md` moved to that same `v2-history/` collection;
the active list is [TODO](TODO.md). The one-off `.semantic-index/_recycle.ps1` and
its old report are also retained there, under `.semantic-index/`; the recycle
script is retired and must not be used as a current cleanup procedure.

The table below records former raw evidence locations. Root `evidence/`, obsolete
`.runtime` outputs and spike screenshots/browser artifacts were retired during
cleanup; their local-only files are not available in a fresh clone. Retained
Markdown reports and committed `docs/evidence/` conclusions remain historical
evidence. Use the consolidation record for retention details and recapture any
new acceptance evidence against its actual build.

| File | What it records |
|---|---|
| `evidence/p3-journey-2026-10-03/HEADLESS-REPORT.md` | Binary/source hashes and case-level headless engine evidence |
| `evidence/p3-journey-2026-10-03/DESKTOP-REPORT.md` | Isolated-shell desktop observations before interaction stopped |
| `evidence/p3-journey-2026-10-03/TEST-PLAN.md` | Phase 3 gate-to-evidence acceptance matrix |
| `evidence/p3-journey-2026-10-03/REVIEW.md` | Journey review |
| `evidence/p3-shell-2026-10-03/REPORT.md` | Shell proof: change actions, keys, scrolling, window actions, 28.3 ms pump-to-poll |
| `evidence/p3-owner-failure-2026-10-09/headless-run-notes.md` | Bounded capture-failure repair verification; selected and superseded UI harnesses. Tracked conclusions live in `docs/evidence/p3-journey-2026-10-03.md` |

Three historical tracked reports link into that former ignored directory
(`evidence/p3-foundation-2026-10-03.md`, `evidence/p3-journey-2026-10-03.md`,
`evidence/p3-engine-readiness-budget-2026-10-03.md`). See §8.

The former `spikes/p0-native/evidence/` also held nine Luna GUI `REPORT.md` files
(`codex-gui-current`, `luna-gui-capability-20261002`,
`luna-gui-capture-diagnostic-20261002`, `luna-gui-capture-diagnostic-final-20261002`,
`luna-gui-final-gates-20261002`, `luna-gui-first-editable-query-20261002`,
`luna-gui-late-cancel-20261002`, `luna-gui-refusal-20261002`,
`luna-gui-window-focus-20261002`), the completed `reuse-smoke-20261002/REPORT.md`, and
its `evidence/README.md` remains the tracked index. The raw captures it described
were retired; the retained report Markdown does not imply the images still exist.

Tracked evidence in `spikes/p0-ui-hotkey/evidence/`:

| File | What it records |
|---|---|
| [continuation-2026-09-26.md](../spikes/p0-ui-hotkey/evidence/continuation-2026-09-26.md) | P0 fixture continuation observations |
| [desktop-resumed-2026-09-26.md](../spikes/p0-ui-hotkey/evidence/desktop-resumed-2026-09-26.md) | Resumed desktop session |
| [inline-popover-fixes-2026-09-26.md](../spikes/p0-ui-hotkey/evidence/inline-popover-fixes-2026-09-26.md) | Inline popover repair evidence |
| [desktop-proof-2026-09-27.md](../spikes/p0-ui-hotkey/evidence/desktop-proof-2026-09-27.md) | Controlled desktop proof, screenshots 12–30 |
| [p0-04-diagnosis-2026-09-28.md](../spikes/p0-ui-hotkey/evidence/p0-04-diagnosis-2026-09-28.md) | P0 item-04 diagnosis |
| [p0-owner-findings-2026-09-29.md](../spikes/p0-ui-hotkey/evidence/p0-owner-findings-2026-09-29.md) | Owner findings and reopened residuals |

## 7. Archive — docs/archive/

[archive/README.md](archive/README.md) is the collection index. **Nothing here is an
instruction, a task list or current state.** Do not follow a historical handoff, phase
number, provider/model route, deletion instruction or repair list because it exists.

Historical root execution snapshots moved to the local workspace archive. These
links resolve only on the retained local workspace, not in a fresh clone:

| File | What it records |
|---|---|
| [DEEPSEEK-HANDOFF-2026-10-20.md](../archive/workspace-2026-10-24/v2-history/DEEPSEEK-HANDOFF-2026-10-20.md) | The October 20 inherited tree, work packets and artifact/evidence contract; current continuation starts at docs/README, STATUS and TODO |
| [DEEPSEEK-REVIEW-HANDOFF-2026-10-20.md](../archive/workspace-2026-10-24/v2-history/DEEPSEEK-REVIEW-HANDOFF-2026-10-20.md) | The October 20 independent review assignment; provenance, not a current test/build result |

### 7.1 `2026-09-28/` — 8 files

Entry documents and acceptance narratives as they stood before the first owner review.

| File | What it was |
|---|---|
| [IMPLEMENTATION-STATUS.md](archive/2026-09-28/IMPLEMENTATION-STATUS.md) | Status pointer to the then-current checkpoint |
| [CODEX-HANDOFF.md](archive/2026-09-28/CODEX-HANDOFF.md) | Continuation handoff |
| [docs/README.md](archive/2026-09-28/docs/README.md) | Start-here for the then-current package-1 state |
| [docs/STATUS.md](archive/2026-09-28/docs/STATUS.md) | P0 UI/hotkey proof status |
| [docs/TODO.md](archive/2026-09-28/docs/TODO.md) | Task ledger with stable task IDs |
| [docs/IMPLEMENTATION-PLAN.md](archive/2026-09-28/docs/IMPLEMENTATION-PLAN.md) | Continuation ledger |
| [docs/DECISIONS.md](archive/2026-09-28/docs/DECISIONS.md) | Decisions and discrepancies pointer |
| [docs/HANDOFF.md](archive/2026-09-28/docs/HANDOFF.md) | Continuation handoff, 2026-09-27 |

### 7.2 `2026-09-30-planning/` — 5 files

Documents before the library/framework amendment.

| File | What it was |
|---|---|
| [CONTINUE.md](archive/2026-09-30-planning/CONTINUE.md) | Continuation instruction for the next session |
| [HANDOFF.md](archive/2026-09-30-planning/HANDOFF.md) | Cautious-review checkpoint, Package 2 in flight |
| [IMPLEMENTATION-PLAN.md](archive/2026-09-30-planning/IMPLEMENTATION-PLAN.md) | 2026-09-28 continuation revision |
| [IMPLEMENTATION-STATUS.md](archive/2026-09-30-planning/IMPLEMENTATION-STATUS.md) | Status pointer |
| [CODEX-HANDOFF.md](archive/2026-09-30-planning/CODEX-HANDOFF.md) | Continuation pointer |

### 7.3 `2026-09-30-consolidation/` — 70 files

The consolidation record. [REVIEW.md](archive/2026-09-30-consolidation/REVIEW.md) explains
what was done and what was verified.

**Manifests and ledgers**

| File | What it is |
|---|---|
| [REVIEW.md](archive/2026-09-30-consolidation/REVIEW.md) | The consolidation and later-package review report |
| [MOVE-MANIFEST.json](archive/2026-09-30-consolidation/MOVE-MANIFEST.json) | 71 files: original path, archived path, SHA-256 |
| [PRE-EDIT-MANIFEST.json](archive/2026-09-30-consolidation/PRE-EDIT-MANIFEST.json) | 11 pre-edit copies and 4 protected-file hashes |
| [reference/SNAPSHOT-MANIFEST.json](archive/2026-09-30-consolidation/reference/SNAPSHOT-MANIFEST.json) | 69 reference snapshots with historical paths |

**`pre-edit/` — 11 files.** Byte-identical copies of the active documents as they stood
immediately before the consolidation edit. Use only to see what an earlier active document
said.

| File | Copy of |
|---|---|
| [README.md](archive/2026-09-30-consolidation/pre-edit/README.md) | root `README.md` |
| [spikes/p0-ui-hotkey/README.md](archive/2026-09-30-consolidation/pre-edit/spikes/p0-ui-hotkey/README.md) | the Package 1 fixture README |
| [docs/README.md](archive/2026-09-30-consolidation/pre-edit/docs/README.md) | active `docs/README.md` |
| [docs/IMPLEMENTATION-PLAN.md](archive/2026-09-30-consolidation/pre-edit/docs/IMPLEMENTATION-PLAN.md) | active `docs/IMPLEMENTATION-PLAN.md` |
| [docs/DECISIONS.md](archive/2026-09-30-consolidation/pre-edit/docs/DECISIONS.md) | active `docs/DECISIONS.md` |
| [docs/STATUS.md](archive/2026-09-30-consolidation/pre-edit/docs/STATUS.md) | active `docs/STATUS.md` |
| [docs/TODO.md](archive/2026-09-30-consolidation/pre-edit/docs/TODO.md) | active `docs/TODO.md` |
| [docs/REUSE-STRATEGY.md](archive/2026-09-30-consolidation/pre-edit/docs/REUSE-STRATEGY.md) | active `docs/REUSE-STRATEGY.md` |
| [docs/P2-SCOPE.md](archive/2026-09-30-consolidation/pre-edit/docs/P2-SCOPE.md) | active `docs/P2-SCOPE.md` |
| [docs/P2-CORRECTNESS-PLAN.md](archive/2026-09-30-consolidation/pre-edit/docs/P2-CORRECTNESS-PLAN.md) | active `docs/P2-CORRECTNESS-PLAN.md` |
| [docs/P2-CORRECTNESS-CHECKPOINT.md](archive/2026-09-30-consolidation/pre-edit/docs/P2-CORRECTNESS-CHECKPOINT.md) | the compaction checkpoint, before the 2026-10-02 closure section |

**`retired/` — 8 files.** Baseline execution documents replaced by the current plan.

| File | What it was |
|---|---|
| [docs/GOAL.md](archive/2026-09-30-consolidation/retired/docs/GOAL.md) | The original full-goal execution assignment |
| [docs/HANDOFF.md](archive/2026-09-30-consolidation/retired/docs/HANDOFF.md) | Compaction-pause handoff |
| [CONTINUE.md](archive/2026-09-30-consolidation/retired/CONTINUE.md) | Continue-the-rewrite instruction |
| [CODEX-HANDOFF.md](archive/2026-09-30-consolidation/retired/CODEX-HANDOFF.md) | Continuation pointer |
| [IMPLEMENTATION-STATUS.md](archive/2026-09-30-consolidation/retired/IMPLEMENTATION-STATUS.md) | Status pointer |
| [docs/P0-ACCEPTANCE.md](archive/2026-09-30-consolidation/retired/docs/P0-ACCEPTANCE.md) | P0 physical acceptance worksheet |
| [docs/PROJECT-REVIEW.md](archive/2026-09-30-consolidation/retired/docs/PROJECT-REVIEW.md) | Owner's 2026-09-28 project review |
| [docs/SESSION-HISTORY.md](archive/2026-09-30-consolidation/retired/docs/SESSION-HISTORY.md) | Chronological session record through 2026-09-27 |

**[`reference/README.md`](archive/2026-09-30-consolidation/reference/README.md).**
The 2026-09-28 portable-reference index. Read its prose for snapshot interpretation;
**its relative links are historical and do not resolve here** (see §8).

**`reference/std-v2/` — 8 files.** The approved 2026-09-26 planning package that
replaced `rewrite/` as authority. Five of its thirteen documents were promoted
byte-identically into [contracts](contracts/README.md); these eight stayed here.

| File | What it is |
|---|---|
| [README.md](archive/2026-09-30-consolidation/reference/std-v2/README.md) | Planning-package index and decision reconciliation table |
| [HANDOFF.md](archive/2026-09-30-consolidation/reference/std-v2/HANDOFF.md) | The implementation handoff of that period |
| [IMPLEMENTATION-PLAN.md](archive/2026-09-30-consolidation/reference/std-v2/IMPLEMENTATION-PLAN.md) | The old detailed package plan; provenance for current requirements |
| [IMPLEMENTATION-SESSION-PROMPT.md](archive/2026-09-30-consolidation/reference/std-v2/IMPLEMENTATION-SESSION-PROMPT.md) | Original "start implementation" session prompt; retired |
| [MODEL-ROUTING.md](archive/2026-09-30-consolidation/reference/std-v2/MODEL-ROUTING.md) | Old cost-aware model/subagent routing table; retired |
| [ASTRA-SESSION-HANDOFF.md](archive/2026-09-30-consolidation/reference/std-v2/ASTRA-SESSION-HANDOFF.md) | Original planning-request prompt; completed |
| [AUDIT-RESOLUTION.md](archive/2026-09-30-consolidation/reference/std-v2/AUDIT-RESOLUTION.md) | Disposition ledger for every `rewrite/REVIEW-2026-09-24.md` checkbox |
| [EVIDENCE.md](archive/2026-09-30-consolidation/reference/std-v2/EVIDENCE.md) | Source confirmations and corrections behind those dispositions |

**`reference/rewrite/` — 40 files.** This is the original rewrite plan and its audits.
**All 40 are present and byte-identical.** Its own orientation file
[INDEX.md](archive/2026-09-30-consolidation/reference/rewrite/INDEX.md) carries a
document map and trust level; read it before any file below. Its P0–P7 numbering,
in-place-migration, Rust-only-UI and deletion instructions are superseded by
[DECISIONS](DECISIONS.md); its measurements and inventories remain dated evidence.

| File | What it is | Trust |
|---|---|---|
| [INDEX.md](archive/2026-09-30-consolidation/reference/rewrite/INDEX.md) | Orientation: what the rewrite is, decisions, document map, honesty register | Start here |
| [README.md](archive/2026-09-30-consolidation/reference/rewrite/README.md) | Working-folder ground rules | Historical |
| [PLAN-V2.md](archive/2026-09-30-consolidation/reference/rewrite/PLAN-V2.md) | **The original master implementation plan.** Banner: superseded 2026-09-26, do not execute verbatim | Provenance |
| [DECISIONS.md](archive/2026-09-30-consolidation/reference/rewrite/DECISIONS.md) | Rewrite decision log D-V2-01…11 | Superseded by the brief; decisions still cited |
| [CHECKPOINT.md](archive/2026-09-30-consolidation/reference/rewrite/CHECKPOINT.md) | Plain-language status at the planning date | Historical snapshot |
| [FINDINGS.md](archive/2026-09-30-consolidation/reference/rewrite/FINDINGS.md) | Verified V1 defects F1–F9 with evidence | Dated evidence |
| [REVIEWS.md](archive/2026-09-30-consolidation/reference/rewrite/REVIEWS.md) | Independent review outcomes and citation audit | Dated |
| [REVIEW-2026-09-24.md](archive/2026-09-30-consolidation/reference/rewrite/REVIEW-2026-09-24.md) | The audit checklist whose checkboxes `std-v2/AUDIT-RESOLUTION.md` dispositions | Historical |
| [MODELS.md](archive/2026-09-30-consolidation/reference/rewrite/MODELS.md) | Model shortlist and Ling-3.0-tiny analysis | Dated; not a winner |
| [PROMPT-EVAL-DRAFT-2026-09-24.md](archive/2026-09-30-consolidation/reference/rewrite/PROMPT-EVAL-DRAFT-2026-09-24.md) | Older `DRAFT-*` prompt bodies, distinct from the contract's `SOL-*` bodies | Unqualified candidates |
| [TEACHING.md](archive/2026-09-30-consolidation/reference/rewrite/TEACHING.md) | Software-engineering terms explained with Stet examples | Orientation |
| [NOTES.md](archive/2026-09-30-consolidation/reference/rewrite/NOTES.md) | Review notes and backlog | Scratch |

Specs — verified source facts, cited by the findings

| File | What it is | Trust |
|---|---|---|
| [specs/00-boundary.md](archive/2026-09-30-consolidation/reference/rewrite/specs/00-boundary.md) | LOC accounting | Verified |
| [specs/01-llm-layer.md](archive/2026-09-30-consolidation/reference/rewrite/specs/01-llm-layer.md) | LLM layer spec; §5.1 overrides the guard table | Verified |
| [specs/02-core-pipeline.md](archive/2026-09-30-consolidation/reference/rewrite/specs/02-core-pipeline.md) | Core pipeline spec | Verified |
| [specs/03-ui-inventory.md](archive/2026-09-30-consolidation/reference/rewrite/specs/03-ui-inventory.md) | UI file/widget counts | Verified counts |
| [specs/04-rust-inventory.md](archive/2026-09-30-consolidation/reference/rewrite/specs/04-rust-inventory.md) | Rust module inventory, with three corrections to earlier beliefs | Verified |
| [specs/05-test-map.md](archive/2026-09-30-consolidation/reference/rewrite/specs/05-test-map.md) | Per-file test counts | Verified; counts regex-derived |
| [specs/06-capture-defect.md](archive/2026-09-30-consolidation/reference/rewrite/specs/06-capture-defect.md) | Capture-bug hypotheses | Two hypotheses survive |
| [specs/07-templates.md](archive/2026-09-30-consolidation/reference/rewrite/specs/07-templates.md) | Template/prompt inventory with corrected line numbers | Verified |
| [specs/08-eval-harness.md](archive/2026-09-30-consolidation/reference/rewrite/specs/08-eval-harness.md) | Eval harness spec; rubric needs the cuts in `PLAN-V2.md` §8 | Verified |
| [specs/09-ui-design.md](archive/2026-09-30-consolidation/reference/rewrite/specs/09-ui-design.md) | UI design audit measured from real renders and WCAG computation | Measured |

Manifests, research and benchmarks

| File | What it is | Trust |
|---|---|---|
| [manifests/00-KEEP-KILL-TRANSLATE.md](archive/2026-09-30-consolidation/reference/rewrite/manifests/00-KEEP-KILL-TRANSLATE.md) | Disposition of every V1 part | Historical |
| [manifests/01-MIGRATION.md](archive/2026-09-30-consolidation/reference/rewrite/manifests/01-MIGRATION.md) | Config and history compatibility contract | Superseded by contracts/MIGRATION-MAP |
| [manifests/02-TESTS.md](archive/2026-09-30-consolidation/reference/rewrite/manifests/02-TESTS.md) | Test disposition and five regression gates | Historical |
| [manifests/03-DOCS-CLEANUP.md](archive/2026-09-30-consolidation/reference/rewrite/manifests/03-DOCS-CLEANUP.md) | What to do with the old planning documents; never executed | Historical recommendation |
| [research/backends.md](archive/2026-09-30-consolidation/reference/rewrite/research/backends.md) | Backend research | Dated, sourced; recommended llama.cpp |
| [research/models.md](archive/2026-09-30-consolidation/reference/rewrite/research/models.md) | Model research | Dated, sourced |
| [bench/chunking/RESULTS.md](archive/2026-09-30-consolidation/reference/rewrite/bench/chunking/RESULTS.md) | Measured chunking results with harness-defect corrections | Measured |
| [bench/chunking/HARNESS.md](archive/2026-09-30-consolidation/reference/rewrite/bench/chunking/HARNESS.md) | The chunking benchmark harness | Method |
| [bench/chunking/_tables.md](archive/2026-09-30-consolidation/reference/rewrite/bench/chunking/_tables.md) | Generated result tables | Derived |
| [bench/models/ling-3.0-tiny.md](archive/2026-09-30-consolidation/reference/rewrite/bench/models/ling-3.0-tiny.md) | Measured Ling-3.0-tiny offload sweep | Measured |

Design alternatives, reviews and critique

| File | What it is | Trust |
|---|---|---|
| [design/COMPARE.md](archive/2026-09-30-consolidation/reference/rewrite/design/COMPARE.md) | Three-way design comparison, recommendation and measured audit | Historical |
| [design/DIRECTION-MUSE.md](archive/2026-09-30-consolidation/reference/rewrite/design/DIRECTION-MUSE.md) | Alternative direction: "Field Console" | Alternative |
| [design/DIRECTION-DEEPSEEK.md](archive/2026-09-30-consolidation/reference/rewrite/design/DIRECTION-DEEPSEEK.md) | Alternative direction: "Operator's Console" | Alternative |
| [design/DIRECTION-GEMINI.md](archive/2026-09-30-consolidation/reference/rewrite/design/DIRECTION-GEMINI.md) | Alternative direction: "The Proof Desk" | Alternative |
| [reviews/review-correctness.md](archive/2026-09-30-consolidation/reference/rewrite/reviews/review-correctness.md) | Wave-2 independent review | Advisory only |
| [reviews/review-glm.md](archive/2026-09-30-consolidation/reference/rewrite/reviews/review-glm.md) | Wave-2 independent review | Advisory only |
| [reviews/review-muse.md](archive/2026-09-30-consolidation/reference/rewrite/reviews/review-muse.md) | Wave-2 independent review | Advisory only |
| [.impeccable/critique/…proof-workbench-html.md](archive/2026-09-30-consolidation/reference/rewrite/.impeccable/critique/2026-09-25T15-31-15Z__design-ui-draft-proof-workbench-html.md) | Automated design critique of the Proof Workbench HTML | Advisory only |

### 7.4 Files `rewrite/INDEX.md` lists that are **not** in this workspace

Not lost; never transferred. `INDEX.md` §5 and §9 still name them, so treat those rows as
historical.

| Named in `INDEX.md` | Disposition |
|---|---|
| `bench/design/*.png` (18 offscreen renders of V1 widgets) | Not transferred |
| `ui-mockup.html`, `ui-mockup-muse.html`, `ui-mockup-deepseek.html`, `ui-mockup-gemini.html` | Not transferred |
| `_testmap_raw.json`, `_testnames.json`, `bench/design/_throwaway_*.jsonl`, `bench/design/_probe*.py`, `bench/design/bisect_window.py` | Scratch, `INDEX.md` marks them safe to delete |

The approved Proof Workbench **did** survive and now lives in `docs/design/`:
`ui-draft-proof-workbench.html`, `ui-draft-proof-workbench.js` and five
`proof-workbench-*.png` screenshots. The original V1 copy remains at
`archive/stet-v1/rewrite/design/ui-draft-proof-workbench.html` after the
2026-10-24 workspace consolidation (local-only retained V1 reference). `logo.svg` at the root is the current light-blue framed-caret mark (blue
`#dce5ee`), not the earlier amber caret; the older gold
`archive/2026-09-30-consolidation/reference/logo.svg` remains a historical copy made to
satisfy the HTML's relative asset URL.

### 7.5 V1 reference — local workspace archive

The earlier consolidation archived 52 original V1 planning Markdown files in the
former V1 workspace. Its retained source, planning documents, original move
manifest and profile data now live under `archive/stet-v1/`. Read the original
manifest there with that V1 root mapping; it is historical provenance, not a
current instruction. This local archive is not shipped by a fresh clone. V1 Git
history is preserved in the consolidated repository; retained dirty source bytes
remain local reference. See [archive/README.md](../archive/README.md).

## 8. Known navigation defects

Recorded, not silently repaired, because each fix would break a recorded hash or a
stated policy.

| Defect | Why it stands |
|---|---|
| `archive/2026-09-30-consolidation/reference/README.md` has 8 non-resolving links: its five `std-v2/*.md` contract links now live in [contracts](contracts/README.md), its two `rewrite/design/*` visual links now live in `docs/design/`, and `../DECISIONS.md` / `../HANDOFF.md` name retired documents | The file is hash-locked in `MOVE-MANIFEST.json`. §3 and §7.3 above give the current locations |
| `rewrite/INDEX.md`, `rewrite/README.md`, `rewrite/CHECKPOINT.md`, `rewrite/DECISIONS.md`, `rewrite/PLAN-V2.md`, `std-v2/README.md`, `std-v2/HANDOFF.md` link to `../std v2/…`, a folder name that never existed in this workspace | Byte-identical snapshots; `../std v2/` meant the former V1 planning folder, now retained at `archive/stet-v1/std v2/` |
| `evidence/p3-journey-2026-10-03/*.md` and `evidence/p3-shell-2026-10-03/REPORT.md` are linked from tracked documents but are gitignored | These were local-only raw evidence paths, retired during the owner-authorized 2026-10-24 cleanup. Historical report bytes remain unchanged; current conclusions live under `docs/evidence/`. Do not treat a dead local artifact link as current proof |
| `docs/evidence/review-2026-09-28.md` linked `../PROJECT-REVIEW.md` | Repointed to the archived original in this pass |
| Third-party Markdown inside disposable browser profiles under `spikes/p0-native/evidence/` | Not project documents; obsolete browser profiles were retired during cleanup |

## 9. Counts

Historical document-map census, retained for provenance. This table was not
recomputed for the October 24 review repairs and is not a current completeness
claim; the navigation entries above include later additions.

| Location | Markdown files |
|---|---|
| Root | 1 |
| `docs/` active procedure/state/plan, this map included | 13 |
| `docs/contracts/` | 6 |
| `docs/evidence/` | 14 |
| `docs/superpowers/` | 1 |
| `docs/archive/` | 83 |
| `docs/design/` | 3 |
| `crates/` | 5 |
| `fixtures/` | 4 |
| `tools/` | 3 |
| `spikes/` (first-party only) | 11 |
| `.semantic-index/` | 1 |
| `evidence/` (gitignored, not counted) | — |
| **First-party total** | **145** |
| Third-party Markdown in disposable browser profiles | 32, excluded |

## 10. Maintenance

Update this map when a document is added, removed, promoted, archived or renamed, and
when a link target moves. Keep it to navigation: no requirement, decision, plan, gate
count or evidence summary belongs here. If an existing owner can hold a fact clearly,
that owner keeps it and this map only points at it.

Adding a document still requires the test in [README.md](README.md#keep-documents-small-and-current):
add one only when no existing owner can hold the information clearly. The reason this
map exists is a navigation failure, not a shortage of documents.
