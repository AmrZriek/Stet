# Stet V2 — start here

**Checkpoint:** 2026-09-27. **Current state:** P0 UI/hotkey fixture is running code, not an accepted product UI; package 2 and all later packages are blocked by the P0 gate. This folder is the single continuation index for work in `D:/Projects/Software/Stet v2/`. Read [STATUS.md](STATUS.md) and [TODO.md](TODO.md) before doing anything else.

## The three similarly named locations

| Location | Role | Authority |
|---|---|---|
| `D:/Projects/Software/Stet/rewrite/` | Earlier audit, notes, specs, visual draft, screenshots. Its [INDEX](../../Stet/rewrite/INDEX.md#L1-L3) and [CHECKPOINT](../../Stet/rewrite/CHECKPOINT.md#L1-L3) now label the old planning authority superseded. **Do not delete or edit its assets.** | Historical evidence and still-useful independently editable visual reference, not the current execution order. |
| `D:/Projects/Software/Stet/std v2/` | Planning package created 2026-09-26. [README](../../Stet/std%20v2/README.md), [DECISION-BRIEF](../../Stet/std%20v2/DECISION-BRIEF.md), [HANDOFF](../../Stet/std%20v2/HANDOFF.md), [IMPLEMENTATION-PLAN](../../Stet/std%20v2/IMPLEMENTATION-PLAN.md), [IMPLEMENTATION-SESSION-PROMPT](../../Stet/std%20v2/IMPLEMENTATION-SESSION-PROMPT.md), [MODEL-ROUTING](../../Stet/std%20v2/MODEL-ROUTING.md). | **Binding product, safety, package-order and gate requirements.** It supersedes conflicting older `rewrite/` instructions. |
| `D:/Projects/Software/Stet v2/` | Owner-confirmed implementation root containing the actual isolated Rust P0 fixture at [spikes/p0-ui-hotkey](../spikes/p0-ui-hotkey/) and this documentation. | Live implementation and evidence; the `std v2` package remains the binding product and gate authority. |

**Recorded implementation-root amendment (2026-09-27):** The authoritative `std v2/HANDOFF.md:13-30` and `IMPLEMENTATION-SESSION-PROMPT.md:7-9,25-36` originally specify `D:/Projects/Software/Stet/std v2/spikes/p0-ui-hotkey/` and a status file there. The owner explicitly chose **“Keep Stet v2”** for subsequent implementation after this discrepancy was presented. The working spike, checkpoint and continuation docs therefore stay in `D:/Projects/Software/Stet v2/`; `Stet/std v2/` remains the product/planning authority. Its empty spike subdirectories are historical, **not** a second implementation. No files were moved or deleted, no native probe or V1 edit was authorized. See [DECISIONS.md](DECISIONS.md).

## Where to read for the present work

| File | Purpose |
|---|---|
| [STATUS.md](STATUS.md) | Observed checks, user-reported failures, exact code/evidence links, unresolved P0 acceptance. Update after every meaningful observation. |
| [TODO.md](TODO.md) | Ordered, independently verifiable tasks, blocked dependencies and owner-only physical checks. Tick only after evidence. |
| [DECISIONS.md](DECISIONS.md) | Binding decisions versus historical claims, current user choice, proposed but **not** approved changes. |
| [IMPLEMENTATION-PLAN.md](IMPLEMENTATION-PLAN.md) | Immediate P0 repair/review sequence and navigation to all nine later packages; does not replace the authoritative plan. |
| [HANDOFF.md](HANDOFF.md) | Executable fresh-agent startup and end-of-session update protocol. |

## Visual reference versus proof fixture

The latest illustrative [HTML workbench](../../Stet/rewrite/design/ui-draft-proof-workbench.html#L62-L84) puts clickable changes **inside** the text and a floating change-action menu beside them; whole-document actions sit along the review footer. It has no `Change #1`/`Change #2` button row under the reading pane. The [desktop screenshot](../../Stet/rewrite/design/proof-workbench-desktop.png) shows the intended arrangement. This is an illustrative, separately editable visual study, not permission to fake model, clipboard or native input integration. The binding [decision brief §19–21](../../Stet/std%20v2/DECISION-BRIEF.md#L31-L33) retains selectable inline diff, click/right-click/keyboard actions and **no duplicate change ledger**; full product visuals are a later package. The initial P0 fixture wrongly used bottom buttons and a preview-clipped popup. A repaired source revision removed the buttons and moved the popup to a window-sized overlay; **the new interaction has not yet passed a physical GUI check** and is not an accepted preview of the shipped UI.

## Non-negotiable safety and scope

P0 UI uses fixed fixture text only. No real selection capture, system clipboard mutation, model call, user config/data access or V1 edits. Do not alter OS scaling or user windows for a probe without owner authorization. No permanent deletion. Package 2 native probes require accepted P0 UI and a separate allowlist, using deliberately disposable documents. Production package 3 cannot start until **both** P0 proofs pass. Keep older rewrite docs, source, screenshots and user work intact; no release/cutover until a separate authorization.
