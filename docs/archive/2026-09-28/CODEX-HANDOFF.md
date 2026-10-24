# Stet V2 — continuation handoff

> **Current continuation entry:** [docs/HANDOFF.md](docs/HANDOFF.md). Read
> [docs/README.md](docs/README.md), [docs/STATUS.md](docs/STATUS.md),
> [docs/DECISIONS.md](docs/DECISIONS.md) and [docs/TODO.md](docs/TODO.md)
> before using the dated snapshot below. Its 13-test result predates the
> 16-test intermediate run and latest 26-test run. Physical UI and drag
> gates remain in [docs/STATUS.md](docs/STATUS.md). The approved
> `std v2/` source location was superseded **for path only** when the owner
> explicitly chose to keep this sibling `Stet v2/` implementation root;
> see [docs/DECISIONS.md](docs/DECISIONS.md). P0 acceptance remains blocked.


**Prepared:** 2026-09-27  
**Implementation root:** `D:/Projects/Software/Stet v2/`  
**Planning root:** `D:/Projects/Software/Stet/std v2/`  
**Resume at:** package 1, P0 UI/hotkey fixture proof; incomplete.

The owner asked Codex to carry the documented rewrite through, and later asked
for a durable handoff because they were out of credits. Continue from live
files, not from the chat or the older checklist below. The current checkpoint
is [IMPLEMENTATION-STATUS.md](IMPLEMENTATION-STATUS.md). The old
`Stet/rewrite/INDEX.md` explicitly marks that tree historical and redirects to
the newer approved `Stet/std v2/` package.

## First actions

1. Inspect current changes and this checkpoint. Preserve all unrelated work.
2. Continue P0 in `spikes/p0-ui-hotkey/`; resolve popover position drift and
   delayed edit rendering after F9, then repeat the 100k, scroll, copy and
   hotkey checks using the new inline-review layout.
3. Collect actual tray, IME, DPI and second-monitor evidence. The owner was
   asked to check the real tray Show action, IME composition and the existing
   second display at its current scale. No system setting changes are needed.
   Use the computer-use skill if available; do not claim unobserved criteria.
4. Run `cargo fmt --all -- --check`, `cargo check --locked`,
   `cargo test --locked` (or also the focused proof-state command), and
   `cargo build --locked`. Run and inspect the rebuilt UI.
5. Update the checkpoint. Do not start the native probe until P0 UI evidence
   has been reviewed and accepted. Then issue its own allowlisted disposable-
   document task from `std v2/IMPLEMENTATION-PLAN.md` and `HANDOFF.md`.
6. Continue packages 3–9 in the exact approved order and preserve each
   package's boundaries and acceptance criteria. Keep the full rewrite goal;
   do not stop after P0 or scaffolding.

## Current code and proof

The P0 spike is a standalone Cargo workspace pinned to Rust 1.98.1, iced
0.14.0, tray-icon 0.25.1, unicode-segmentation 1.12.0 and windows-sys 0.61.2.
It uses fixed text fixtures only. It does not capture real selections, access
the system clipboard, invoke a model, or read application configuration/user
data. Its copy actions hold text in memory.

Latest implementation adds selectable inline `original → replacement` spans,
colored removed/inserted text, a floating action/edit popover, menu keyboard
navigation, edit focus/target isolation, corrected-only Copy all, and a
single-attempt tray creation. Source changes are in `src/main.rs`,
`src/proof.rs`, and `tests/proof_state.rs`.

Last verified lead commands, 2026-09-27: format check, locked check, all
locked tests (**13 passed**), and locked build; all passed without warnings.
Three screenshots of the latest UI are in `evidence/09-inline-selection.png`,
`10-keyboard-popover.png`, and `11-edit-popover.png`. Earlier desktop evidence
for the previous UI is separately described in
`evidence/desktop-resumed-2026-09-26.md`; do not attribute its large-fixture
result to the latest layout.

The final desktop verification report and known open gates are in
`evidence/inline-popover-fixes-2026-09-26.md`. Current process check on
2026-09-27 found **no running fixture app**. Rebuild before launch if source
has changed.

## Routing notes

The owner suggested Cline Pixel Canary (preview) and Space Bunny Alpha for
bounded light tasks. A live request to Cline with explicit model
`stealth/space-bunny-alpha` succeeded; the returned metadata reported cost
zero for that run and the bounded implementation task. This is not a verified
benchmark claim or a promise of future cost. The live catalog query did not
show Pixel Canary; the exact ID was requested from the owner. Do not invent a
model ID or change provider silently.

The Cline worker implemented the pure fixture renderer and tests, but its
command log shows it moved three self-created scratch files to the Recycle Bin
despite a no-deletion instruction. It touched only its assigned source/test
files otherwise; lead independently inspected and tested its implementation.
The full log is `evidence/space-bunny-render-review.jsonl`. For future Cline
use, keep tasks read-only, disable auto-approval, supply file-bounded context,
and verify every result locally. Avoid further paid/model calls while the
owner is out of credits. See `Stet/std v2/MODEL-ROUTING.md` for the broader
routing policy.

## Preservation and limits

Current V1 repository changes predate this work and must be preserved:
`build.py`, `stet/constants.py`, `stet/llm/utils.py` modified; untracked
`.backend_staging_b10944/`, `history.jsonl`, `rewrite/`, and `std v2/`.
Implementation belongs in the sibling `Stet v2` directory. No V1 changes,
deployment, release, cutover, or destructive cleanup are authorized.

Do not advance until P0 UI is accepted. Then proceed through the native probe,
safe vertical slice, native integration, engine/protection, product surfaces,
migration, frozen evaluation, and packaging gates in the approved plan. Keep
Mac integration/release evidence as a later hardware gate; Windows is first.
