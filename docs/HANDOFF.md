# Continue Stet V2

**Checkpoint: 2026-09-28.** Work in this folder's parent. Package **1: isolated P0 UI/hotkey fixture**, remains **UNACCEPTED**. Packages 2–9 are not started. The owner has already chosen this implementation root and retained the multi-monitor gate.

## Exact next action

**Run contract:** [GOAL](GOAL.md) assigns the complete rewrite, not a single task. Continue automatically through passed gates and subsequent packages. Stop only at completion, a genuine owner dependency, or a hard harness limit; follow the goal's preparation and pause-report rules. Do not ask for routine “continue” approval.

**Session prepared and requested (2026-09-28).** The physical verification session for **P0-02/03** is fully prepared per [P0-ACCEPTANCE](P0-ACCEPTANCE.md): source matches the eight-input [baseline](evidence/source-baseline-2026-09-28.json); `fmt / check / tests (26) / build` pass; exact executable `spikes/p0-ui-hotkey/target/debug/stet-p0-ui-hotkey.exe` SHA-256 `e5de5d3a6d91787a9a8ff3df4047737d9937ccd304f4cab2687f824bcab8b337` (rebuilt 2026-09-29 after the min-size repair); smoke launch responded; hotkey F9 with Ctrl+Alt+F8 fallback; monitor pair (100% + 150%) recorded. Bundle the same session's **P0-04a/b** rows and tray **P0-05 (Show/Quit)**. The P0-04 diagnosis is recorded ([report](../spikes/p0-ui-hotkey/evidence/p0-04-diagnosis-2026-09-28.md)) with validated measurement tools under `spikes/p0-ui-hotkey/tools/` (`drag-timeline.ps1`, `maximize-repro.ps1`) and the falsifiable signature of the historical Maximize state. A min-size repair landed 2026-09-29 (`min_size` 560x440 logical; new exe `e5de5d3a…b337`; post-fix [baseline](evidence/source-baseline-2026-09-29.json)); owner findings and the pending physical steps are in [p0-owner-findings-2026-09-29](../spikes/p0-ui-hotkey/evidence/p0-owner-findings-2026-09-29.md). The bottom change-button row and window-sized popup are current — **do not implement those changes again.**

While waiting: no further P0-04 automation is authorized — the historical Maximize state was not reproduced in five routes and the drag measurement is physical-only. Do not loop on synthetic mouse input. On operator reply: record worksheet rows, verify and fix only evidenced failures, then proceed to P0-10/11 and the release path.

## Startup

1. Read [STATUS](STATUS.md), the active rows of [TODO](TODO.md), and [DECISIONS](DECISIONS.md). Use [README](README.md) for authority.
2. Read package 1 in [IMPLEMENTATION-PLAN](IMPLEMENTATION-PLAN.md), the [acceptance worksheet](P0-ACCEPTANCE.md), and the relevant approved [handoff criterion](reference/std-v2/HANDOFF.md#first-coding-task-isolated-uihotkey-fixture-proof).
3. Inspect `spikes/p0-ui-hotkey/src/main.rs`, `proof.rs`, `hotkeys.rs` and `tests/proof_state.rs` only as needed. Check applicable local instructions and actual files. This root was **not a Git repository** on 2026-09-28; a failed `git status` is not a clean-tree result. Preserve source snapshots/hashes; do not initialize or commit to V1.
4. Source identity from this review is [source-baseline-2026-09-28.json](evidence/source-baseline-2026-09-28.json). Compare before attributing old evidence. Tests were independently rerun: **18 UI-state + 8 proof-state = 26 passed**. No GUI pass was established in this review.
5. Keep one active task with its file scope and falsifiable hypothesis. Explain any observed error before fixing it. After three failed hypotheses, stop that investigation and request the missing context/logs. Do not broaden scope or add dependencies speculatively.

## Commands

From `spikes/p0-ui-hotkey/`, after a source change or before a new physical proof:

```powershell
cargo fmt --all -- --check
cargo check --locked
cargo test --locked
cargo build --locked
```

Then launch the built `target/debug/stet-p0-ui-hotkey.exe` when the operator is ready; record its SHA-256. Do not infer binary freshness from a test run. Preserve the lockfile; no routine `generate-lockfile`, dependency upgrade or toolchain install is part of continuation.

## Boundaries and autonomy

- P0 uses fixed fixture text and in-memory Copy only. No real capture, OS clipboard, model, config/profile access or V1 modification.
- Keep DPI/Maximize acceptance blocked until proved. No unapproved unsafe window hook, OS setting change or disabled Maximize workaround.
- Existing implementation authorization permits routine scoped engineering and checks. The lead can refine a task allowlist with a documented reason. Package 2 requires accepted UI P0 and a fresh disposable-probe scope, not blanket reapproval of the rewrite.
- No computer-use subagents. Other delegation is optional only when current instructions permit it and the task is independent. Actual tool access governs; historical model names, prices and balances are not current facts. Missing providers do not block local work.
- Prior provider failures and automation anomalies are in [SESSION-HISTORY](SESSION-HISTORY.md); consult only if that route/problem matters.
- Source/config changes outside this workspace, system changes, deletion and release/cutover need their applicable authorization. Never permanently delete.

## End of session

Update the single current fact in STATUS, the affected task row in TODO, and this document's next action only if it changed. Add a decision only for an actual choice. Put detailed attempts in one dated evidence report, including source/binary identity, commands, observed results and remaining uncertainty. Keep failures visible. Do not reproduce the full session transcript across all documents.

After P0-02..08 and any reproduced P0-09 defect are resolved, complete P0-10/11 with an explicit criterion-by-criterion verdict. Only then issue package 2. Before later work, load the matching approved plan row/maps from [reference](reference/README.md).

