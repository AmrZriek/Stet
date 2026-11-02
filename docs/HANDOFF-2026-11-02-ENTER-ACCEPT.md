# Handoff 2026-11-02 — the Enter accept

Written for the next session. The previous handoff
([2026-11-01](HANDOFF-2026-11-01-MODEL-LOAD-AND-PREVIEW.md)) still owns model loading and the
streaming preview.

## State

Task commit `ff99fd5` (`fix: accept the review correction from Enter, not only from the
button`) plus the documentation commit that carries this file. `crates/stet-core/prompts/base-v1-full.txt`
is the owner's uncommitted prompt work and was not staged.

The owner's report — "Enter does not paste the text but the Replace selection button works
fine" — was answered from the live log, not from a guess: three captures at 13:11:35–13:12:04 on
2026-11-02 produced **no replace operation**, and the selected text in the editor never changed,
so no keystroke became a request. The panel is on screen about 1.3 s before the correction is
replaceable, and the old keyboard path returned in silence in that window (it also required
focus to be exactly `document.body` or `#review`).

## What changed

- `crates/stet-desktop/web/app.js`: one `acceptReplacement()` for the control and the keyboard;
  Enter accepted anywhere on Review except inside a control that owns it; one press armed per
  capture while the correction arrives, released once when ready, dropped on a capture, view or
  dialog change; a press that cannot act states the reason.
- Tests: four cases in `web/tests/interactions.test.mjs` (the document-level Enter path had no
  coverage before), frontend suite 246/246.
- Contract §8 Review bullet, OV-CHAT-01, OV-REV-08, DECISIONS, STATUS, TODO, DOCUMENT-MAP,
  [evidence](evidence/enter-accept-2026-11-02.md).

## Verified

Debug build from this tree, isolated `STET_DATA_ROOT`, review bound to **Ctrl+Alt+K**, physical
hotkey capture from Notepad, Enter through CDP trusted input: provisional stream → single Enter
at +6 ms → "Correcting… Enter will replace the selection as soon as the correction is ready." →
"Replacement verified." at +10,484 ms. One press, one replacement.

## Open

1. **Publish to the owner's install.** Their running build is still
   `dist/build-94a01a1-20261102T004500` with the old bundle. That needs
   `cargo build --release --workspace --locked`,
   `tools/release/publish-build.ps1 -BuiltDir … -Commit … -BuiltAt …`, then
   `tools/release/point-shortcuts.ps1`, and it repoints the owner's desktop shortcuts — an
   owner decision, not a routine step.
2. **Owner hands on the real thing.** The acceptance is still F9 then Enter in their editor.
   The status line now names what happened, so a repeat report can be read rather than guessed.
3. **Codex `target_mismatch`** is a separate refusal (zero paste events, untouched clipboard).
   It was not weakened and is still unexplained.
4. **Isolated verification must not use the Dev Drive.** A `STET_DATA_ROOT` under `D:\Projects`
   is deduplicated (DriveDedup), and the store refuses to stage a document with multiple hard
   links ("unsafe storage path … staging document has multiple hard links"). Use a root under
   `%LOCALAPPDATA%\Temp` instead.

## Reproduce or re-verify

`web/tests/run.mjs` for the frontend; the live procedure (isolated root, CDP port, distinct
hotkey, physical capture, CDP-dispatched key) is the managed skill
`verify-stet-native-surface` and is written out in
[evidence/enter-accept-2026-11-02.md](evidence/enter-accept-2026-11-02.md) §4.
