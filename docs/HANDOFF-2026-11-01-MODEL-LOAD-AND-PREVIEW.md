# Handoff — 2026-11-01/02: status-card size, streaming preview, answer refusals

Written for the next session. Causes and receipts are in the evidence records; read them
first and do not re-diagnose:

- [model-load-message-2026-11-01](evidence/model-load-message-2026-11-01.md) — the load
  failure is the stored server, not the app; the verified catalog still tops out below what
  `lfm3` needs.
- [osd-dpi-size-2026-11-01](evidence/osd-dpi-size-2026-11-01.md) — "too large sometimes" was
  a physical size applied before a cross-DPI move.
- [model-answer-refusal-2026-11-01](evidence/model-answer-refusal-2026-11-01.md) — "here is
  the corrected version, then notes, then it died" was the model answering the text, refused
  by the layout gate; no crash.

## 1. Settled in this session

- **Status card size (owner defect 3.1).** `osd::Placement` now carries a physical position and
  a `LogicalSize`; `show()` positions before it sizes. Probe table and the tao `WM_DPICHANGED`
  step that rescaled the old order are in the evidence record. `tests/osd.rs` 15/15, including
  `one_notice_keeps_one_size_on_every_display_scale`.
- **Three-reviewer pass (OSD, host, web): all `SHIP`.** Follow-ups landed in
  `fix: state the status-card cause exactly, cover the clamp`: the record no longer claims the
  reverse crossing measured clean (it was never measured — the 150% display was detached by
  then, so the probe clamped onto the primary); the two untested paths got tests (the
  work-area clamp at 150%, and scale 0/negative/NaN/infinity); and the refusal sentence now
  leads with the cause so the reason's own advice is the single next action. Reviewers found
  no correctness defect in either change; what they found was documentation imprecision and
  two coverage gaps.
- **Streamed output centre-then-snap (owner defect 3.3).** Only message-only document kinds
  (`empty`, `incomplete`, `rejected`, `cancelled`) centre their text; `streaming` stays
  left-aligned. Red test first (`provisional output reads as a document, not a centred
  message`), then the rule; verified in the browser harness against the real panel.
- **One failure stated once on Models (previous session).** Committed with this work.
- **The owner's live "it answered and died" report.** Two completions (306 truncated → 612,
  2268 characters), then `admission_layout_mismatch`. The 8B `Ling-3.0-tiny` obeyed the
  request inside the selected text. Three prompt mitigations were measured and none changed
  the model's answer, so no prompt byte changed. An admission refusal now adds one sentence
  when the answer is ≥2× the selection: it answered the text instead of correcting it.
- **Repository root (owner defect 3.2, owner-decided).** `README (1).md` went to the Recycle
  Bin (zero references). `logo.svg` and `assets/cover photo/`, `assets/posters/` stay where
  they are by the owner's choice; that part of 3.2 is closed as "do not move".

## 2. Open owner decisions

- **Verified catalog.** `crates/stet-desktop/src/artifact_catalog.rs` `BACKENDS` still tops out
  at b11669, which cannot load `lfm3`; b11960 loads it. "Download verified files" cannot yet
  follow the page's own advice. Reviewed-artifact change, still undecided, not made.
- **Model.** The owner confirmed `Ling-3.0-tiny` (8B, Q4_K_XL) is already the larger local
  model. No model or catalog change was made. Single-line request-shaped text will keep being
  refused with a named cause; multi-line selections already go through the per-line route.

## 3. Tree state

- Committed: `fix: message centring, status size, refusal cause` (web, UI contract, `osd.rs`,
  `main.rs`, three evidence records, document map) and the review follow-up
  `fix: state the status-card cause exactly, cover the clamp`.
- A running app keeps its build until it is restarted: the instance that was open during this
  session launched `build-4486766-20261101T175437` (commit `4486766`), two commits and three
  published builds behind `current.json`. Nothing in it changes until it is closed and
  reopened.
- Deliberately uncommitted: `crates/stet-core/prompts/base-v1-full.txt` — the owner's
  line-ending-only edit. Never stage it.
- Untouched owner files: `assets/cover photo/`, `assets/posters/`.
- The published build and its identity are recorded in `dist/current.json` and the build's
  `MANIFEST.json`; the pointer names one directory and the shortcuts were repointed to it.

## 4. Verification in this session

| Gate | Result |
|---|---|
| `node crates/stet-desktop/web/tests/run.mjs` | 242 passed, 0 failed (241 before the streaming test) |
| `cargo test -p stet-v2-desktop --test osd` | 15 passed |
| `cargo test -p stet-v2-desktop --lib --bins` | 107 passed, 85 passed |
| `cargo test --workspace --locked` | all suites green, 0 failures |
| `cargo clippy -p stet-v2-desktop --all-targets --locked -- -D warnings` | clean |
| `cargo fmt -p stet-v2-desktop --check` | clean |
| Real-engine reproduction (`admission-repro`) | `Admission(Protection(LayoutMismatch))`, `breaks_equal=false` |
| Published build `build-94a01a1-20261102T004500`, launched from an isolated `STET_DATA_ROOT` | window "Stet V2" appeared; logged `build_identity` matched the published `d30c9ef8…`, then the smoke instance was stopped |

Native acceptance is still the owner's: the status card on both displays, the streaming
alignment in the installed panel, and the new refusal sentence. The 150% display was detached
before this session ended (`EnumDisplayMonitors` reported only `DISPLAY6`, 2560×1440 at 100%),
so the mixed-DPI check needs it reattached — with one display attached the probe reproduces
nothing, which is itself the control.

## 5. Suggested order for the next session

1. Ask the owner what the status card looks like on the 150% display now; if it is still
   wrong, capture the window rect rather than re-diagnosing from source.
2. Take the catalog decision (bump to a build that loads `lfm3`) or leave it closed.
3. If request-shaped text keeps being refused, the honest next lever is a model that follows
   the instruction contract; the per-line route already covers multi-line selections.
