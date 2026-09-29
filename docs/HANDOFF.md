# Continue Stet V2

**Checkpoint: 2026-09-29.** Work in this folder's parent. Package **1** (isolated P0 UI/hotkey fixture) is **closed by owner acceptance** with recorded residuals; **Package 2 — disposable native capture/clipboard/target probe — is in flight** (22 of 23 automated rows passing, A9 `focus-lost` the only open row). Packages 3–9 are not started. The owner has already chosen this implementation root and retained the multi-monitor gate.

## Exact next action

**Run contract:** [GOAL](GOAL.md) assigns the complete rewrite, not a single task. Continue automatically through passed gates and subsequent packages. Stop only at completion, a genuine owner dependency, or a hard harness limit; follow the goal's preparation and pause-report rules. Do not ask for routine “continue” approval.

**P0 closed by owner acceptance (2026-09-29), with recorded residuals.** The owner exercised the fixture physically and directed continuation (“tested and it's fine”): clicks/selection, in-monitor dragging and 150% scaling are fine. Residuals: mixed-DPI cross-monitor movement keeps a hitch (debug 47–109 ms per crossing; release ~16–31 ms extra) and a rare snap-pin; the min-size defect was reported and fixed (`min_size` 560x440 logical; floor captures in `spikes/p0-ui-hotkey/evidence/`). The formal P0-02..08 worksheet rows were **not** run — unexercised checks are verification debt and must not be claimed as passed ([worksheet](P0-ACCEPTANCE.md) session record). Fixture revision at closure: [baseline](evidence/source-baseline-2026-09-29.json); debug exe `e5de5d3a…b337`; release exe `433e9772…3f0a`. Evidence: [P0-04 diagnosis](../spikes/p0-ui-hotkey/evidence/p0-04-diagnosis-2026-09-28.md), [owner findings](../spikes/p0-ui-hotkey/evidence/p0-owner-findings-2026-09-29.md).

**Package 2 is in flight:** [contract](P2-SCOPE.md), [measured run report](evidence/p2-live-run-2026-09-29.md). The fixture previously passed 22/23 automated rows; A9 needs an external foreground lock. With Notepad Spell check originally On, a fresh-binary 32-character B1 activation queued all input but read after only 8 characters landed; the owner later saw corrupted `R` repetitions. After temporarily turning Spell check Off, the owner reported settled uppercase text in four further F9 runs, yet all four read-back checks were mid-insertion and uncertain. These selected a different **24-character** phrase, `hello world from scratch`; acts 2/3 began uppercase. No original B1 pass is proven. B2–B8 remain unrun. Spell check restoration to On was not reported.

**Package 2 next action:** the delegated Spacebunny/Gemini follow-ups both failed on backend DNS (`getaddrinfo ENOTFOUND opencode.ai`); no delegated code was applied. Inline, a **bounded exact-text + document-length readback candidate** was built at `spikes/p0-native/target/readback-check/debug/` and passed 186 tests, clippy, format check and disposable fixture A1; it has **not** passed Notepad B1. The owner closes the old `live-verify` listener (Ctrl+C), restores Spell check to its original On state if needed, discards altered scratch text and reopens the original `fixtures/notepad-scratch.txt`, selects exactly `hello world from notepad scratch` (32 characters), and presses F9 **once** with the new `readback-check` listener. Read the `act-…` evidence and the final visible text; do not call the result passed from 48/64 inserted events alone. The default-setting Notepad character corruption remains separately open. A9/B2–B8 follow B1; P0 drag is separate.

## Startup

1. Read [STATUS](STATUS.md), the active rows of [TODO](TODO.md), and [DECISIONS](DECISIONS.md). Use [README](README.md) for authority.
2. Read package 1 in [IMPLEMENTATION-PLAN](IMPLEMENTATION-PLAN.md), the [acceptance worksheet](P0-ACCEPTANCE.md), and the relevant approved [handoff criterion](reference/std-v2/HANDOFF.md#first-coding-task-isolated-uihotkey-fixture-proof).
3. Inspect `spikes/p0-ui-hotkey/src/main.rs`, `proof.rs`, `hotkeys.rs` and `tests/proof_state.rs` only as needed. Check applicable local instructions and actual files. This root is a **local-only Git repository** since 2026-09-29 (owner-authorized, no remote; `.gitignore` excludes `target/`): `85d0e82` baseline → `20b5327` min-size + findings → `910f7d7` release comparison → `d5f2429` physical drag capture. Preserve source snapshots/hashes; never initialize or commit to V1.
4. Current source identity is [source-baseline-2026-09-29.json](evidence/source-baseline-2026-09-29.json) (only `main.rs` differs from the 2026-09-28 baseline: the min-size floor). Compare before attributing old evidence. Tests were independently rerun: **18 UI-state + 8 proof-state = 26 passed**. The owner's informal physical pass is in [p0-owner-findings-2026-09-29](../spikes/p0-ui-hotkey/evidence/p0-owner-findings-2026-09-29.md); no formal worksheet matrix was run.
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

