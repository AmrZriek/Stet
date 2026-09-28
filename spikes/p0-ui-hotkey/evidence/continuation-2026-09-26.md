# Continuation evidence — 2026-09-26

## Scope and review

Implementation stayed within the sibling Stet v2 spike source allowlist and
checkpoint additions. V1, planning files, configuration and user data were
not edited. No deletion occurred. Existing unrelated V1 Git changes matched
the handoff. `cargo fmt` also formatted proof.rs, hotkeys.rs and proof_state.rs;
behavior changes and three new regression tests are in main.rs.

A native Codex GPT-6 Luna read-only worker successfully reviewed main.rs,
hotkeys.rs and cached iced source. It confirmed stale correction targeting,
right-click targeting, and clipboard binding behavior. External provider
routes were not exercised. Lead retained integration and acceptance.

## Confirmed defects and fixes

- Failed tray creation was retried every 50 ms: track the single attempt.
- Copy payload was only a byte count: display the actual in-memory text in
  a scrollable area.
- Right-click used the old caret: use pointer coordinates with zero editor
  padding to update the caret, then resolve its correction.
- Cursor movement into ordinary text retained the prior correction: clear
  the active correction when hit testing finds none.
- Opening Edit did not focus its field: assign widget IDs and issue focus
  operations when editing starts and saves.
- Cached iced_graphics 0.14.0 editor.rs:283-285 returns cosmic-text cursor.index
  as the column. cosmic-text 0.15.0 cursor.rs:6 documents it as a first-byte
  index. The old grapheme conversion broke correction targeting after Arabic.
  Use byte columns directly; add a Unicode-offset regression test.
- Custom bindings ran even for unfocused editors (iced calls the custom
  callback regardless of focus): check Focused before handling Enter/Escape/
  Shift+F10. Add focus/context and clipboard-shortcut regression tests.

## Commands and actual results

- `cargo fmt --all`: passed; formatting-only changes to other Rust files.
- `cargo fmt --all -- --check`: passed on final source.
- `cargo check --locked`: passed on final source.
- `cargo test --locked --test proof_state`: four passed after initial fixes.
- `cargo test --locked`: final source, three UI-helper tests and four fixture
  tests passed, zero failed. One unused-method warning in the integration test.
- `cargo build --locked`: passed on final source.

## Desktop observations and limits

The first updated executable was launched using Computer Use. The launcher
initially reported no targetable window; a fresh listing found exactly one
proof window. It rendered at roughly 900 by 630 content pixels, with English,
Arabic, café, two colored corrections and change buttons. The status reported
`active: F9 (MOD_NOREPEAT)` and zero activations. This proves registration
reporting, not hotkey delivery or latency. The screenshot was displayed in
the chat but was not exported to an evidence PNG.

Right-click on café moved the caret to café but displayed “Select a corrected
word first.” This reproduced the byte/grapheme bug above. The initial UI was
closed via its Quit button before rebuilding.

On final-build relaunch, Computer Use returned: “Computer Use was stopped
by the user with the physical Escape key.” No further desktop actions were
issued. Final-build runtime state is unverified.

Clipboard source inspection: window_clipboard 0.5.1 Windows connect merely
constructs an object; it does not open/read/write clipboard contents.
iced_widget's native Copy/Cut/Paste paths are intercepted or disabled by the
spike bindings. No live clipboard readback was attempted, because it is
outside this fixture's boundary. Full IME behavior remains unobserved.

## Remaining acceptance matrix

All of these require final-build desktop evidence: selection and exact Copy
payload, click/right-click/Shift+F10 targeting including Unicode, edit/save/
restore/cancel ordering, Enter/Escape in proof/editor/menu, inline before/after
association and editable-popover suitability, RTL/graphemes/IME, 100k text
interaction, tray menu behavior, hotkey delivery/latency during UI work,
100/150/200% DPI, and multiple monitors where available. The current colored
corrected text and lower action/edit panel must not be treated as accepted
inline-diff/popover proof without review. No DPI or system settings were changed.

P0 is incomplete; native probe and production work remain gated.
