# Refusal codes and the Settings About panel

Date: 2026-10-25, Asia/Dubai. Baseline source: `cf61ba9`. This record covers two
owner-reported defects: correction failures that looked identical in the logs, and
Settings -> About & Diagnostics showing a redirect button instead of the panel.

## What the owner's logs showed

`logs/events.jsonl` held six `correction_failed` events, all with the same reason,
`admission_marker_mismatch`, between 08:49 and 17:41 UTC. The one content record that
diagnostics captured (17:41:42 UTC) showed a three-paragraph selection returned as one
paragraph: two newlines in the original, none in the reply. Its evidence carried
`admission_error: "Protection(MarkerMismatch)"`.

The refusal itself is correct. `reconstruct` compares ordered line-break runs and refuses
a merge or split before anything is applied. The defect was the diagnosis: marker loss,
line-break changes and formatted-syntax changes all shared one code, so neither the
routine log nor the UI could say which contract failed. Rerunning was also the first
suggestion even when the cause was deterministic layout drift.

Content logs remain opt-in and session-bounded. The routine event log always carries the
code and never carries selected text.

## Change

`stet-core::protection::ProtectionError` now separates:

| Variant | Cause | Event code | UI clause |
|---|---|---|---|
| `MarkerMismatch` | a protected atom was dropped, duplicated, reordered or changed | `admission_marker_mismatch` | protected term, link, code span or marker changed |
| `LayoutMismatch` | line-break runs or the tail gained, lost or moved breaks | `admission_layout_mismatch` | line breaks or layout changed |
| `SyntaxMismatch` | markdown/XML/entity form changed without a break change | `admission_syntax_mismatch` | formatted syntax or markup changed |

The checks themselves are unchanged; only the reported subtype is more specific. A
`LayoutMismatch` refusal now says the model changed line breaks and suggests a different
model or strength, or a smaller selection, instead of leading with Rerun.

A marker-shaped invention in a foreign namespace (`__STET_7_9__` when this document uses
`__STET_0_`) still reaches admission as new text and is refused by the syntax check; the
core test now states that distinction explicitly.

## Settings About

`41f9ad9` moved the About panel to a separate `about` view and replaced the Settings page
with a lead line and an **Open About & Diagnostics** button. The design draft keeps the
full panel in Settings, so the panel is now mounted at `settings-about-mount` again and
the redirect is gone. `about-mount` remains the Help-surface mount; both are built from
the same `buildAboutMount`/`renderAboutMount` pair, using role-scoped queries rather than
duplicate element IDs. A navigation test fails if Settings -> About becomes a redirect
again.

## Test harness race

The full-workspace gate failed once on `abandoned_child_exit_releases_the_lease` with an
empty read while the same test passed alone. The cause was in the test helper, not the
lease: the child writes its readiness marker with a create-then-write pair, and `wait_for`
returned as soon as the file existed, so a loaded machine could read it empty. `wait_for`
now polls for the expected token and reports the value it actually saw. The lease
behaviour, the refusal checks and the product code are untouched. Five consecutive
`--test-threads=16` runs of that binary then passed.

## Verification

- `cargo test --workspace --locked`: 952 passed, 0 failed, 19 ignored across 54 binaries.
- `cargo clippy --workspace --all-targets --locked -- -D warnings` and
  `cargo fmt --all -- --check` pass.
- `node crates/stet-desktop/web/tests/run.mjs`: 226 passed, 0 failed.
- Admission subtype test asserts unique content-free codes and the exact
  `admission_layout_mismatch` / `admission_syntax_mismatch` strings.
- Core layout tests cover merged, split and added breaks, reordered paragraph
  separators and a foreign marker-shaped invention.

## Published build

`dist/build-6b00959-20261025T223022` is built from `6b00959` and is the current build.
Desktop SHA-256 `b7f6f3fe335a96fce2f5b9deb4c706b3f8a6b6f170b42fa30afd24c717c99499`; the
three helper hashes are in the build `MANIFEST.json` and `dist/current.json`. The tree was
dirty only at `crates/stet-core/prompts/base-v1-full.txt`, an inherited edit that is not
part of this work, and the MANIFEST records exactly that one path.

The owner profile (`%LOCALAPPDATA%/Stet/V2`) logged `build_identity` with that hash on its
first start, kept its 8 history entries and its unchanged `config.v2.json`, and reached
`model_ready`. Settings -> About & Diagnostics was opened in that instance through UI
Automation and showed the full panel (Application, Diagnostics, Support, Known limitations)
with no redirect button. Screenshots: `.runtime/scratch/owner-build-6b00959/`.

## Limits

- The exact owner selection was not re-run through the model for this record. Its
  behavior is deterministic at the configured sampling and the captured reply already
  shows the two-break-to-zero shape; the new subtype is unit-tested on that shape.
- The routine log records the subtype, not the before/after break counts. The opt-in
  content record keeps the full evidence for a captured failure.
