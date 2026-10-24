# DOCS CLEANUP — what to do with the old planning documents

> Status: `DECISION` — recommendation below, not yet executed. Nothing has been moved or
> deleted. Purpose: answer "do I delete the old rewrite docs from `docs/`?" with a
> safe, reversible procedure.
>
> **Rule that decides everything here:** V1 still runs in production from this tree, and
> its documentation is *load-bearing* until the Python is deleted. Reference material for
> the live app is not stale — it is current. Only **superseded planning** is stale.

---

## 1. The superseded planning docs (safe to retire)

These are the two documents the new `rewrite/` folder replaces. They were the drafts the
user described as "very brief, probably wrong, probably needs an entire overhaul".

| File | Size | Status |
|---|---:|---|
| `docs/V2_RUST_REWRITE_PLAN.md` | 22 KB | **SUPERSEDED** by `rewrite/PLAN-V2.md` + the specs |
| `docs/V2_TRANSLATION_PACK.md` | 16 KB | **SUPERSEDED** by `rewrite/specs/01-llm-layer.md` §2-§4, `§7-templates.md`, and the manifests |

**Recommendation: retire both, but do not delete them.** They contain raw recon worth
keeping as provenance (exact prompt texts, the first-pass bridge death-list), and one
prediction from them is now **falsified** — the §3.6 claim that single-pass streaming
truncates long documents, disproved by measurement (`bench/chunking/RESULTS.md` §3.1).
Keeping them is what makes that falsification auditable.

**Procedure (reversible):**

```powershell
# Move, never delete. Mirrors this project's existing convention (archive/docs-YYYY-MM-DD/).
New-Item -ItemType Directory -Force -Path docs\archive-2026-09-13\ | Out-Null
Move-Item docs\V2_RUST_REWRITE_PLAN.md  docs\archive-2026-09-13\
Move-Item docs\V2_TRANSLATION_PACK.md   docs\archive-2026-09-13\
```

If you would rather they vanish from the tree entirely, send them to the Recycle Bin
instead of `Move-Item` — but the archive move is better here, because `rewrite/` already
**cites** both files (see §3).

---

## 2. Docs that must NOT be touched — they document the live app

Deleting any of these loses working knowledge the rewrite still depends on:

| File | Why it stays |
|---|---|
| `docs/PROJECT_PIPELINE.md` | Canonical V1 backend pipeline + locked constraints |
| `docs/PROJECT_PIPELINE_FRONTEND.md` | Canonical V1 UI reference |
| `docs/architecture.md` | Module map, key classes, build system |
| `docs/living-notes.md` | Open issues and hard-won gotchas — several of which the rewrite exists to fix |
| `docs/decisions.md` | ADR log, D1–D45. **V2 decisions reference these** (`D-V2-*` supersede individual entries) |
| `docs/SESSION_LOG.md` | Chronological history; cited as evidence by `specs/07-templates.md` |
| `docs/BACKEND_UPDATE_GUIDE.md` | Used today to update llama.cpp |
| `docs/DEPLOY.md`, `docs/macos.md` | Release + platform procedures |
| `docs/HANDOFF_enter_paste_regression.md` | Contains the paste-regression root cause (`FINDINGS.md` F2/F3 evidence) |

**They get archived only at cutover** (`PLAN-V2.md` §9), together with the Python tree they
describe. Retiring them now would leave the still-running V1 undocumented.

---

## 3. Dead references to fix (found during this sync)

| Location | Problem | Fix |
|---|---|---|
| `CONTEXT.md:136` | Cites **`docs/REWRITE_PLAN.md`** as "the canonical master specification" — **that file does not exist** | Correct it to `rewrite/PLAN-V2.md` (§4) |
| `CONTEXT.md:12` | Points the current goal at `docs/REWRITE_PLAN.md` | Same fix |
| `docs/decisions.md:759,767,772,776,793` | Cites `REWRITE_PLAN.md` — historically accurate, since that was the plan at the time | **Leave alone.** These are historical ADR entries; rewriting them would falsify the record |
| `docs/SESSION_LOG.md:26,33` | Same | **Leave alone** — historical |
| `rewrite/specs/04-rust-inventory.md:166,283` | Cites `docs/V2_RUST_REWRITE_PLAN.md:192-212` and `:115-145` to critique the draft's crate graph | **Leave, but note the doc moves.** If §1's archive move happens, these paths break |
| `rewrite/bench/chunking/HARNESS.md:23`, `RESULTS.md:60` | Cite `docs/V2_RUST_REWRITE_PLAN.md:115-131` as "the prior measured claim this benchmark tests" | **Leave, but note the move** — this is the falsification trail |

**Recommendation on the conflict:** either **keep the two drafts in place** (simplest —
`rewrite/` keeps citing them accurately), or **archive them and update the four `rewrite/`
citations** to the new path. Do not archive them and leave the citations pointing at a
path that no longer exists.

**Preferred:** archive, then update those four citations, because `rewrite/` should be
self-consistent and the drafts are genuinely dead as *plans*.

---

## 4. The `CONTEXT.md` correction (do this regardless)

`CONTEXT.md` is the project's "start here" file and it currently sends a new agent to a
**nonexistent document**. That is the most damaging stale reference in the tree, because it
is the first thing anyone reads.

The fix is two lines:

- **Current Goal** → point at `rewrite/PLAN-V2.md`.
- **Quick Routes** table → replace the `docs/REWRITE_PLAN.md` row with
  `rewrite/INDEX.md` (orientation) and `rewrite/PLAN-V2.md` (master plan).

**Do not rewrite the rest of `CONTEXT.md` now.** Its architecture tree, test counts, and
session log describe V1 accurately and stay true until cutover.

---

## 5. Summary

| Question | Answer |
|---|---|
| Delete the old rewrite docs? | **No — archive them.** Two files: `V2_RUST_REWRITE_PLAN.md`, `V2_TRANSLATION_PACK.md` |
| Delete the other `docs/` files? | **No.** They document the app that still runs. They retire at cutover, with the Python |
| Anything actively broken? | **Yes** — `CONTEXT.md` points at a file that does not exist. That is the one to fix now |
| Anything else stale? | Four citations inside `rewrite/` will break *if* the drafts move; update them in the same commit |
