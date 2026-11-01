# On-screen status size on a mixed-DPI desktop — 2026-11-01

## What the owner reported

The status card is "too large sometimes and normal other times". No message text changed
between those appearances, so the difference had to come from the display.

The owner's desktop is the precondition: one 2560×1440 display at 100% (`0,0`) and one
2560×1440 display at 150% (`2560,0`, work area `2560,0..5120,1368`), measured with
`GetDpiForMonitor` from a per-monitor-DPI-aware process.

## Cause: a physical size applied before a cross-DPI move

`osd::show()` set the window size in **physical** pixels and then moved the window to the
monitor under the pointer. Moving a window onto a display with a different factor makes
Windows send `WM_DPICHANGED`, and tao answers it by re-deriving the inner size from the
window's *current physical* size — old factor down to logical, new factor back up
(`tao-0.35.3/src/platform_impl/windows/event_loop.rs:1937-1985`, the
`old_physical_inner_size.to_logical(old_scale_factor).to_physical(new_scale_factor)` step).
A physical size computed for the *target* display was therefore scaled a second time.

Moving the pointer from the 100% display to the 150% one took a 220×44 logical card
(330×66 physical) to 497×100 measured client pixels — 1.5× of the intended size plus the
window frame offset (495×99 is the arithmetic). Shows that stayed on the display the window
was already sized for had no DPI change to survive, which is why the card looked normal on
those. That is the report: too large sometimes, normal other times.

The reverse crossing was not measured: when it was attempted, the 150% display had already
been detached, and the probe window was clamped onto the primary (only `DISPLAY6`,
2560×1440 at 100%, enumerated). By the same formula the old order would have set a 220-pixel
physical size and then derived `220 / 1.5 ≈ 147`, i.e. too small — untested, and not claimed
here.

## Probe receipt

A throwaway tao 0.35.3 window (the same window toolkit Tauri 2.11.5 uses here), created on the
100% display, sized, moved to the 150% display, left hidden during the move and shown
afterwards — the same order as the status window. Both displays were attached for these runs:

| Sequence | Requested | Window client size after the move |
|---|---|---|
| physical size, then move (the order that shipped the bug) | 330×66 | **497×100** |
| move, then physical size | 330×66 | 330×66 |
| logical size, then move | 220×44 logical | 332×67 |
| move, then logical size (shipped) | 220×44 logical | 330×66 |

`ScaleFactorChanged` fired during the move in every run, which is the message the old order
lost to. A later re-run with the second display detached reproduced nothing (`330×66`,
`scale_factor=1`), which is the control that shows the size difference needs two displays.

## Fix and tests

`osd::Placement` now carries a physical position and a `LogicalSize<f64>`: the card's size
stays logical so it looks the same on every display, and `show()` positions before it sizes so
the size is applied after the DPI message has updated the window's factor.

`crates/stet-desktop/tests/osd.rs` + the module's own test: 15 pass, including
`one_notice_keeps_one_size_on_every_display_scale` (one notice, one logical size at 100%,
125%, 150%, 175% and 200%), `the_work_area_clamps_the_card_in_logical_units_on_a_scaled_display`
(the clamp compares against the work area in logical units) and
`a_scale_factor_that_cannot_be_used_falls_back_to_one` (0, negative, NaN, infinity).

Limits: the probe exercised tao, not the installed app, and the suite pins `placement()` only —
no test constructs a window, so the position-before-size ordering is not covered by a test.
Reverting to a physical `Placement` fails to compile, which is the real guard. Native
acceptance of the installed build on the owner's pair of displays remains the owner's, and it
needs the 150% display attached again.

## Related defect found while testing

`docs/evidence/model-answer-refusal-2026-11-01.md` records the separate failure the owner
reported in the same session: a small model answered the selected text instead of correcting
it, and the app refused the result.
