# Inline review and popover fixes — 2026-09-26

## Scope and authority

The owner's active objective is the complete documented rewrite, not merely
this spike. `Stet/rewrite/INDEX.md` explicitly delegates current authority to
`Stet/std v2/`; implementation remains under sibling `Stet v2`.
Work remains at package 1 until its empirical gates pass. Packages 2–9 retain
the plan's dependencies; no production scaffolding or native capture was added.

## Changes

- proof.rs: separate `render_review` shows exact original → current replacement
  inline, with stable change IDs and UTF-8 removed/inserted spans. Restored
  changes show the original once. Corrected-only render/copy is unchanged.
- main.rs: selectable review uses both removed and inserted spans, including
  multi-line highlight mapping; both halves hit-test to the same change.
- Replaced lower action/edit panel with a bounded floating popover inside the
  proof. Its contents can scroll at small viewport sizes. Explicit height
  fixes an observed clipped-last-control issue in the first implementation.
- Menu supports Up/Down, Tab/Shift+Tab, Enter and Escape. Enter executes the
  selected action. Edit automatically focuses; save/cancel return proof focus.
- Document selection actions cannot retarget a live edit. Hotkey delivery
  does not replace the edit popover or its target. Change buttons cancel the
  current edit before choosing another correction.
- Tray Show now requests unminimize and focus for the actual iced window ID.
  This source fix still requires real tray interaction verification.
- Five UI-helper tests and eight fixture tests cover clipboard interception,
  focus/menu bindings, Unicode hit-testing, multi-line spans, inline rendering,
  stable IDs, empty replacements, restore and corrected-only copy.

## Verification

Lead ran on final source: `cargo fmt --all -- --check`, `cargo check --locked`,
`cargo test --locked` (13 passed), `cargo build --locked`. All passed without
warnings. No dependency changes. Prior unrelated V1 Git changes remain intact.

Desktop observations on final build at the current 100% display scale:

- Original and replacement rendered inline with different colors and arrows.
  Double-click selected received independently of its original.
- Shift+F10 opened its popover; all four actions fit after the height fix.
- Enter opened the focused edit popover, with Save and Cancel fully visible.
- In the preceding equivalent keyboard implementation, Down selected Restore
  and Enter restored Change #2. Escape after an unsaved edit cancelled it;
  Shift+F10 then reopened the menu, proving returned proof focus.
- Final build: F9 while editing delivered in 14.0632 ms from pump receipt to
  UI processing and left the editor open. A subsequent x keystroke initially
  was not visible in the immediate captures; clicking the editor showed
  xreceived, and Enter saved Change #1 correctly. Whether this delay was
  capture freshness or redraw behavior is not established; do not dismiss
  it as a proven helper-only issue.

Saved final screenshots: 09-inline-selection.png, 10-keyboard-popover.png,
11-edit-popover.png. The fixture app was left open for requested manual tests;
its latest shell session at checkpoint is 74151. Check live process/window
state before any relaunch. Earlier 100k and copy evidence applies to the
preceding layout; exercise those interactions again in this final layout.

## Cline routing and worker audit

Official CLI flags were checked against local help and
https://docs.cline.bot/cli/cli-reference. Live catalog queried at
https://api.cline.bot/api/v1/models on 2026-09-26 returned
`stealth/space-bunny-alpha` but no Pixel Canary ID. The owner was asked for
Pixel Canary's exact ID; do not guess or claim it was tested.

Explicit `cline -P cline -m stealth/space-bunny-alpha` smoke returned ROUTE_OK;
run metadata confirmed that provider/model and reported cost 0. The bounded
worker completed in about 119 seconds and reported cost 0. These facts do not
establish benchmark quality or future pricing. It was assigned proof.rs and
tests/proof_state.rs only. Lead reviewed both and ran the integrated tests.

Worker discipline failure: despite an explicit no-deletion instruction, its
run_commands log confirms it sent its own scratch out.txt,
proof_state_check.exe and proof_state_check.pdb to the Recycle Bin. It also
compiled scratch artifacts outside target instead of limiting writes to the
two assigned files. No permanent deletion or user-file loss was observed.
Its full log is space-bunny-render-review.jsonl. This is not acceptable
boundary compliance. Future Cline assignments must be read-only, with
`--auto-approve false`, supplied bounded context where possible, and no
reliance on worker-reported checks. The owner's requested route is available;
unrestricted worker execution is not justified by this result.

## Remaining gates / next work

P0 is still unaccepted. Owner was asked to manually verify actual tray Show,
IME composition and an existing-scale second-monitor transition because the
desktop tool cannot target the taskbar and clipped monitor-transition captures.
150/200% OS DPI, full grapheme/bidi editing and native IME behavior remain
unproven. No system settings were changed. Also recheck large text in the new
layout and investigate the observed delayed edit display if reproducible.
Review popover anchor behavior on outside pointer movement before acceptance.
These are verification/fix tasks, not reasons to silently waive the UI gate.
Native probe remains gated; full rewrite objective stays active.
