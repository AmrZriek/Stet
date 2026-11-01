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
(330×66 physical) to 495×99 physical — 1.5× too large. Moving back re-derived it to the
intended size, so the card looked normal again. That is the report: too large sometimes,
normal other times, decided by which display the pointer was on.

## Probe receipt

A throwaway tao 0.35.3 window (the same window toolkit Tauri 2.11.5 uses here) created on the
100% display, moved to the 150% display after sizing, left hidden during the move and shown
afterwards — the same order as the status window:

| Sequence | Requested | Window client size after the move |
|---|---|---|
| physical size, then move (the shipped order) | 330×66 | **497×100** |
| move, then physical size | 330×66 | 330×66 |
| logical size, then move | 220×44 logical | 332×67 |
| move, then logical size (shipped) | 220×44 logical | 330×66 |

`ScaleFactorChanged` fired during the move in every run, which is the message the old order
lost to.

## Fix and tests

`osd::Placement` now carries a physical position and a `LogicalSize<f64>`: the card's size
stays logical so it looks the same on every display, and `show()` positions before it sizes,
so a DPI message that lands later still preserves the card's apparent size.

`crates/stet-desktop/tests/osd.rs`: 13 tests pass, including
`one_notice_keeps_one_size_on_every_display_scale`, which pins one notice to one logical size
across 100%, 125%, 150%, 175% and 200% work areas.

Limit: the probe exercised tao, not the installed app. Native acceptance of the installed
build on the owner's pair of displays remains the owner's.

## Related defect found while testing

`docs/evidence/model-answer-refusal-2026-11-01.md` records the separate failure the owner
reported in the same session: a small model answered the selected text instead of correcting
it, and the app refused the result.
