# P0 UI/hotkey fixture proof

**Continuation and current gates:** [docs/README.md](../../docs/README.md),
[docs/STATUS.md](../../docs/STATUS.md) and [docs/TODO.md](../../docs/TODO.md).
The 2026-09-27 repair removed the separate `Change #` buttons and moved
the action/edit popup into a window-sized layer above the selectable review.
`cargo fmt --all -- --check`, `cargo check --locked`, `cargo test --locked`
(26 passed) and `cargo build --locked` passed on this source. The rebuilt
initial window shows the button row gone, but injected desktop input did
not pass its in-app control, so inline click, popup reachability, selection
and wheel behavior need a physical check. **P0 is not accepted.**
Earlier observations below describe prior source revisions where noted.

Standalone, non-shipping Rust/iced spike. All text comes from fixed fixtures;
Copy writes to application memory. No model calls, real selection capture,
user-data/config access, or application clipboard read/write is implemented.

## Run and verify

From this directory in PowerShell:

```powershell
cargo fmt --all -- --check
cargo check --locked
cargo test --locked --test proof_state
cargo test --locked
cargo build --locked
cargo run --locked
```

Pinned toolchain: Rust 1.98.1. Direct versions: iced 0.14.0, tray-icon
0.25.1, unicode-segmentation 1.12.0, windows-sys 0.61.2. Cargo.lock retains
transitive versions, including iced_widget 0.14.2 and iced_winit 0.14.1.
No dependency versions changed during this continuation.

## Controls

Select text in the proof; Ctrl+C stores selection in memory. Copy all and
Copy change store their payload in memory and update status.
Right-click a correction or use Shift+F10/Enter at its caret to open actions.
Inline changed-word click is wired in source but not yet physically verified;
there is no longer a separate `Change #` button row. Edit opens a focused
field; Enter saves and Escape cancels. Restore uses the exact original bytes.
Cut/paste and edit-field clipboard copy are disabled for this fixture proof.
100k fixture switches to exactly 100,000 Unicode scalars.

The separate Windows hotkey thread registers F9, with Ctrl+Alt+F8 fallback
if registration fails. Its status is visible; existing Stet instances remain
untouched. Displayed latency measures pump receipt to UI processing, not
physical-key-to-screen latency. Tray creation is attempted once per run.

## Status, 2026-09-27

An earlier revision passed 16 tests and fit the normal-sized window on
the 150%-scaled secondary display; it still clipped controls after
title-bar Maximize. The current source passed 26 tests after the popup
and inline-action repair, but no reliable physical click, popup, wheel
or mixed-DPI drag check has been completed for that new revision.

The controlled desktop runs below refer to **earlier code**:
- Popover anchor stationary under outside pointer movement (screenshot 13).
- Controlled edit popover F9 delivery: baseline frame 14 and post-F9 frame 15 bitwise identical
  editor pixels (`received`), and 'q' inserted without requiring an extra click (screenshot 16a);
  the earlier delayed 'x' cause remains unknown.
- Large 100k fixture in current inline-diff layout: initial render vs deep scroll (screenshots 18/19),
  145,934-byte corrected-only copy payload (screenshot 20), and F9 activation #6 in ~17.61 ms (screenshot 21).
- Secondary display (150% physical scaling, 144 DPI on `DISPLAY1`): moving the final binary without size
  override (`SWP_NOSIZE`) measures `rect=(2600, 10, 3972, 906)`, fitting cleanly inside the 912 px work area
  with all controls and popover visible (screenshots 28/29). Default initial sizing is thus resolved.
- Multi-monitor maximize limitation: real titlebar double-click Maximize on `DISPLAY1` produces
  `rect=(2549, -11, 5131, 1379)` (`W=2582, H=1390`), scaling to primary monitor bounds and pushing lower
  controls off-screen (screenshot 30); restore returns cleanly to the fitted window. Iced 0.14.0 / winit 0.30.13
  therefore fails unrestricted multi-monitor maximize.
- Framework evaluation (research only, not a framework switch): Slint documentation was evaluated provisionally;
  `StyledText` documents styled spans but no text selection, while `TextEdit` supports selection for plain text
  only (sources: https://docs.slint.dev/latest/docs/slint/reference/elements/styledtext/ and
  https://docs.slint.dev/latest/docs/slint/reference/std-widgets/views/textedit/ ). No framework replacement is
  qualified to replace iced. Official `winit #4600` discusses related mixed-DPI drag anomalies, but does not prove
  an identical root cause.

**P0 remains unaccepted and Package 2 blocked.** Owner-reported first-drag
stall with scale flicker, Maximize overflow, preview scrolling and menu
reachability remain gates until checked on the rebuilt binary. Other manual
gates: real Windows tray Show/Quit, native IME/Arabic/grapheme editing,
200% OS scaling and cross-app Escape isolation. Agents did not change OS
display settings. See [docs/STATUS.md](../../docs/STATUS.md) for current
evidence and [docs/HANDOFF.md](../../docs/HANDOFF.md) for next actions;
the older [desktop proof report](evidence/desktop-proof-2026-09-27.md)
and [inline popover report](evidence/inline-popover-fixes-2026-09-26.md)
are historical observations. Native P0 waits for reviewed UI proof.
