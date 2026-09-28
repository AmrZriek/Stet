# Implementation plan

Revised 2026-09-28 under the owner's request to review and improve continuation. This replaces the earlier continuation ledger, **preserving the approved product scope, package order and safety gates**. Full later-package contracts remain in the [approved baseline plan](reference/std-v2/IMPLEMENTATION-PLAN.md).

## Outcome and success

Deliver a maintainable Rust Stet that captures selected text, corrects it through an owned local backend, presents selectable inline review (or the approved silent mode), and safely replaces the intended selection once or explains recovery. Preserve V1 and user-authored data. Windows ships first; Mac has a shared-policy/native-adapter boundary and a later hardware gate.

The first useful product milestone is package 3's safe Full Correction path. P0 only answers whether the UI and native transaction can support that path. Full UI polish, migration and release are subsequent work. Completion is demonstrated behavior, not code volume, test counts or documents.

## Current package: 1, UI/hotkey feasibility

**State:** repair exists; real interaction remains unverified. Start with P0-02/03 in [TODO](TODO.md), using [P0-ACCEPTANCE](P0-ACCEPTANCE.md).

**Write scope:** fixture `src/main.rs`, `src/proof.rs`, `src/hotkeys.rs`, existing tests/fixtures, README/evidence, and current continuation docs. Build output is allowed. Manifest/toolchain/lock changes need a concrete justified task; do not introduce dependencies as a guess. The lead may record a necessary narrow source-file addition. No production scaffold, model, OS clipboard, capture, user config or V1 changes.

### A. Establish one reproducible physical result

1. Inspect source and compare [baseline hashes](evidence/source-baseline-2026-09-28.json). Run format/check/tests/build and identify the exact executable.
2. Have a physical operator first exercise a visible safe control, then check inline click/selection/menu behavior and small/100k scrolling. Record actual mode/status and expected versus actual result.
3. If the current repaired UI passes, record it and proceed. If it fails, state one evidenced hypothesis, make the smallest fix, then rerun the affected path and relevant regressions.
4. The bottom change-button row and preview-local popup have already been removed. Do not redo them. Unit tests that pre-seed state cannot establish the physical event path.
5. If automated input does not change the control's visible state, stop that input route for this session. It has not measured the feature. Request a physical result instead of increasing injection delays or retrying providers.

### B. Diagnose mixed-DPI behavior independently

Treat first-drag stall/flicker and title-bar Maximize overflow as distinct failures. With the existing display configuration, capture timestamp, cursor position, window rectangle, monitor identity and window DPI during one ordinary drag both ways; correlate scale events if available. Measure Maximize/restore separately.

Repeated DPI/monitor transitions support a boundary-oscillation hypothesis; stable transitions during the stall would falsify it. Read the pinned source before attributing causality. A related upstream issue does not establish the same bug. No OS setting change, custom unsafe window hook, forced size clamp or disabled Maximize as a speculative fix.

Record each hypothesis, observation and disposition in one evidence report. After **three failed hypotheses**, stop that investigation and ask for the missing context/logs. After each session without a gate closing, explicitly choose the next falsifiable experiment or document why a framework fallback proof is warranted. Do not authorize endless patching by repeatedly rewriting the plan.

### C. Make the framework decision with evidence

Iced remains first candidate. An observed failed criterion permits assessing the already approved Slint fallback. Before switching, the lead must show a small isolated proof of selectable, colored inline diff with real selection, hit testing, Unicode/IME and the previously failed desktop behavior. Styling alone is insufficient. Record candidate scope and evidence; preserve the iced spike.

If neither candidate can pass, keep P0 unaccepted and present the failed requirements and concrete options to the owner. Do not waive the owner's Maximize requirement or introduce a different framework silently. No calendar deadline or performance threshold has been invented in this review.

### D. Complete and accept P0

Collect tray, real IME, 200% OS scale, Escape isolation and responsive hotkey evidence. The owner controls any display-setting changes. A missing setup is “unverified,” not a pass.

After relevant fixes, run the required four Rust checks and the physical regression matrix on identified source/binary versions. The lead records each criterion as pass/fail/unverified and an explicit overall verdict. All mandatory criteria must pass. Only then begin package 2.

## Delivery milestones and later work

| Package | Deliverable | Start / exit gate | Required reading |
|---|---|---|---|
| 2 | Disposable native capture/clipboard/target probe | Accepted UI P0; issue exact probe files and disposable apps/documents. Exit only with native editor/browser/Electron success and refusal/race/format/deadline evidence | Baseline plan row 2 and native-probe detail; brief §§6–11; relevant audit rows |
| 3 | Safe Full Correction end to end | Both P0s accepted. Capture → exact protection → owned backend → exact restoration → review → one verified commit or explicit recovery. Missing/loading/ready, cancel, target mismatch and uncertainty must work now | Baseline row 3; REUSE-MAP; brief §§5–15 |
| 4 | Expand native integration coverage | Package 3 already enforces native safety. Extend adversarial/focus/clipboard/process-lifetime/platform coverage without weakening contracts | Baseline row 4 and audit map |
| 5 | Expand engine/protection/context coverage | Package 3 already enforces readiness, exact reconstruction and complete output. Expand lifecycle/template/context/chunk cases and task coverage | Baseline row 5; prompt review; brief §§12–16 |
| 6 | Complete product UI and storage | Stable safe transaction. All strengths/templates/settings/chat/tray/history and requested/effective states work; visual reference guides design | Baseline row 6; brief §§17–22; MIGRATION-MAP surface inventory |
| 7 | Read-only V1 import and rollback | V2 schema ready. Preserve custom values, unknown keys and history consent; interrupted/corrupt/idempotent import and unchanged V1 hashes | Baseline row 7; full MIGRATION-MAP |
| 8 | Frozen prompt/model comparison | Integrated engine works. Run prescribed development/held-out comparison; no invented winner | Baseline row 8; EVALUATION-PLAN; PROMPT-ENGINEERING-REVIEW |
| 9 | Packaging and release proposal | Earlier release gates pass. Prove installer/update/rollback, provenance and Windows desktop support; publish/cutover only with separate authorization | Baseline row 9 and full release checklist |

These rows are an execution map, not a reduction of the baseline contracts. Read the full corresponding baseline row before issuing each task. Native, structural and protocol safety cannot be deferred from package 3 to packages 4/5. Package 4 broadens native proof; package 5 broadens engine behavior.

After the engine path exists, run the prescribed eight-case **integration smoke** at the first applicable integration checkpoint. This detects template/protection/framing errors before building all product surfaces. The frozen prompt/model competition remains package 8; early smoke is not permission to promote a new default.

## Work contract for every package

The [full-goal execution contract](GOAL.md) governs continuation. Task/package boundaries are checkpoints, not automatic stopping points. Once required evidence passes, the lead records acceptance and issues the next scoped package without another owner confirmation. Preserve all safety and physical gates. Request owner involvement only for a specific dependency or demonstrably wasteful verification route, after preparing the concrete check and continuing useful independent work where possible.

Before editing, name one outcome, prerequisites, exact files, hypothesis if debugging, test/desktop evidence and exit criterion. Use one lead and optional independent bounded review when permitted; no computer-use subagents. Lead owns source integration and acceptance. Routine engineering within authorized scope proceeds without asking for repeated approval.

After each task, record source/binary identity, observed platform, commands/results, behavior evidence, failed criteria and next action. Keep detailed attempts in one report. Preserve V1, untracked work and all prior evidence. Avoid permanent deletion and unrelated refactoring.

Before copying V1 modules or implementing migration, obtain and inspect the required original source/profile under the [transfer contract](reference/README.md). A map is not a source checkout.

Production crate boundaries and release commands are already specified in the baseline plan: create only the crates needed by the slice. No empty architecture scaffolding before its gate. Physical tests are explicit opt-in tasks, never hidden in ordinary headless tests.

## Owner control

No product scope was cut by this review. Keep the multi-monitor gate, mandatory inline review, no clean-view toggle/duplicate ledger, read-only migration and separate release approval. If feasibility work shows the intended scope cannot be delivered, present the evidence and a concrete change proposal; do not label a reduced product “complete.”

