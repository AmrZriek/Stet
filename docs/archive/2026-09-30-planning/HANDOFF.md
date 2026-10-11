# Continue Stet V2

**Checkpoint: 2026-09-30 cautious review.** Package **1** (isolated P0 UI/hotkey fixture) remains closed by owner acceptance with recorded residuals; **Package 2 — native capture/clipboard/target probe — remains in flight**. Current checks: 189 native workspace tests, 26 UI tests, builds/format/Clippy and non-mutating runtime proof. Historical B1/B2 acceptance is preserved; B3–B8/A9 remain unaccepted. Packages 3–9 have not started.

## Exact next action

**Run contract:** [GOAL](GOAL.md) assigns the complete rewrite, not a single task. Continue automatically through passed gates and subsequent packages. Stop only at completion, a genuine owner dependency, or a hard harness limit; follow the goal's preparation and pause-report rules. Do not ask for routine “continue” approval.

**Review checkpoint:** the requested cautious review is complete, not a new Package 2 acceptance. Read the bounded fixes and unresolved delayed-provider, restore, receipt, UIA-range and final-validation blockers in [STATUS](STATUS.md#cautious-code-review-2026-09-30). Resolve those native correctness blockers before another live clipboard acceptance run; do not weaken safety to continue the matrix.

**P0 closed by owner acceptance (2026-09-29), with recorded residuals.** The owner exercised the fixture physically and directed continuation (“tested and it's fine”): clicks/selection, in-monitor dragging and 150% scaling are fine. Residuals: mixed-DPI cross-monitor movement keeps a hitch (debug 47–109 ms per crossing; release ~16–31 ms extra) and a rare snap-pin; the min-size defect was reported and fixed (`min_size` 560x440 logical; floor captures in `spikes/p0-ui-hotkey/evidence/`). The formal P0-02..08 worksheet rows were **not** run — unexercised checks are verification debt and must not be claimed as passed ([worksheet](P0-ACCEPTANCE.md) session record). Fixture revision at closure: [baseline](evidence/source-baseline-2026-09-29.json); debug exe `e5de5d3a…b337`; release exe `433e9772…3f0a`. Evidence: [P0-04 diagnosis](../spikes/p0-ui-hotkey/evidence/p0-04-diagnosis-2026-09-28.md), [owner findings](../spikes/p0-ui-hotkey/evidence/p0-owner-findings-2026-09-29.md).

**Package 2 is in flight:** [contract](P2-SCOPE.md), [measured run report](evidence/p2-live-run-2026-09-29.md). The fixture previously passed 22/23 automated rows; A9 needs an external foreground lock. With Notepad Spell check originally On, the owner saw corrupted `R` repetitions after a 32-character B1 attempt. Four Spell-check-off runs selected a different 24-character phrase and were read mid-insertion by the older host. The newer bounded-readback host verified two **25-character** Notepad selections after four reads each; the owner saw uppercase text, the intended `to_ascii_uppercase()` probe transform. A third activation selected the whole 376-unit current document and queued all 752 input events, but UIA returned no read-back and the owner saw uppercase text with missing line breaks. That is an unverified, visibly incorrect edit, not a successful full-document replacement. Original B1 and Spell check restoration were not established. B2–B8 remain unrun.
The preceding paragraph is the **historical Unicode-input failure**; the paste result below supersedes it for B1.

**Package 2 next action:** owner-run real Notepad B1 passed on the safe Rust paste binary. `spikes/p0-native/evidence/p2-1790703838-listen/act-{1..4}/` shows four `verified verdict=pass` activations, each with four/four paste-chord events, UIA readback, clipboard read receipt and `restore=restored`. Act 1 selected exact original 32-character phrase at `152..184` with after SHA matching the uppercase intention; act 2 selected 33 characters; acts 3/4 selected the entire 384-unit document and matched intended logical uppercase. Owner observed near-instant edits, intact formatting and line spacing; uppercase ASCII is intended probe transform. Spell check toggle state was not separately recorded. Before that, disposable A1 and three-line F9 smoke passed; fresh matrix 22/23, with A9 remaining `unverified(focus_lost-restore-succeeded)` under this desktop's foreground lock. **Package 2 is not accepted:** perform owner-assisted B2–B8 (Edge, Electron, IME, elevated, user-copy race, held modifiers, focus loss) and A9 with external lock where feasible. Full record: [run report](evidence/p2-live-run-2026-09-29.md); scope: [P2-SCOPE](P2-SCOPE.md).
**Owner follow-up on Notepad settings:** after the four recorded paste activations, the owner reported a further fast, line-preserving edit with Spell check, autocorrect and writing tools all **enabled**, and another with all three **disabled**. No activation IDs accompanied this settings comparison; cite it as owner-observed evidence, not a new JSONL-backed row. Safe to compact: the accepted B1 and remaining P2 gates are checkpointed here, in [STATUS](STATUS.md), [TODO](TODO.md) and the [run report](evidence/p2-live-run-2026-09-29.md).

**Package 2 — next action after review:** resolve the source-backed correctness blockers in STATUS. B1 and both B2 controls remain accepted historically (`p2-1790703838-listen/act-{1..4}`, `p2-1790705369-listen/act-1`, `p2-1790706808-listen/act-1`); the reviewed binary has no new live owner acceptance. The prior next manual package is B3 Electron, followed by B4–B8/A9. [CONTINUE](../CONTINUE.md#historical-next-manual-package-b3-electron) retains that preparation. Inspect current processes and clipboard state rather than inheriting older claims that a listener, Electron window or authorized disposable clipboard is still present. One listener only; Chromium private formats must still refuse publication.

**Diagnosis record:** [Package 2 live report](evidence/p2-live-run-2026-09-29.md#edge-browser-attempt-and-paste-verification-ordering) contains the Zen-versus-Edge first attempts, Edge's pre-receipt readback race and fix, AI dry-run safety refusals, F9 conflict and `DataObject` refusal. A9 still needs an external foreground lock; B3–B8 remain.

## Startup

1. Read [STATUS](STATUS.md), the active rows of [TODO](TODO.md), and [DECISIONS](DECISIONS.md). Use [README](README.md) for authority.
2. Read package 1 in [IMPLEMENTATION-PLAN](IMPLEMENTATION-PLAN.md), the [acceptance worksheet](P0-ACCEPTANCE.md), and the relevant approved [handoff criterion](reference/std-v2/HANDOFF.md#first-coding-task-isolated-uihotkey-fixture-proof).
3. Inspect `spikes/p0-ui-hotkey/src/main.rs`, `proof.rs`, `hotkeys.rs` and `tests/proof_state.rs` only as needed. Check applicable local instructions and actual files. This root is a **local-only Git repository** since 2026-09-29 (owner-authorized, no remote; `.gitignore` excludes `target/`): `85d0e82` baseline → `20b5327` min-size + findings → `910f7d7` release comparison → `d5f2429` physical drag capture. Preserve source snapshots/hashes; never initialize or commit to V1.
4. The [2026-09-29 source baseline](evidence/source-baseline-2026-09-29.json) identifies the historical owner-accepted revision, not the reviewed source. Use the 2026-09-30 checks/evidence in STATUS for the current review. The owner's informal physical pass is in [p0-owner-findings-2026-09-29](../spikes/p0-ui-hotkey/evidence/p0-owner-findings-2026-09-29.md); no new formal physical worksheet or live clipboard acceptance was run.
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

P0 is closed; unexercised specifics (menu/wheel/100k rows, tray, IME, 100%/200% scale, Escape isolation, the formal matrix) are verification debt — carry them into the later phases where the relevant surface lands and never claim them as passed. Package 2 is in flight; its current state is the "Exact next action" section above.

