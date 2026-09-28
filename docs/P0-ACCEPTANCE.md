# P0 physical acceptance worksheet

Use for P0-02..11. **Blank/unobserved means unverified.** This is a test protocol, not evidence that any step passed. Use fixed fixture text only. No real selection capture, OS clipboard, model or profile access.

## Before the session

Lead/operator records:

- Date, operator, Windows version and physical monitor layout/scale/work areas.
- Source SHA-256 baseline (or Git revision plus dirty changes if Git is established).
- Results of format/check/tests/build; exact executable path and SHA-256.
- Active hotkey and any V1 conflict/fallback. Do not terminate V1.
- Which physical setup is available; do not change OS display settings without owner action/authorization.
- Existing source is already the popup/inline repair. Compare against [current baseline](evidence/source-baseline-2026-09-28.json), not earlier screenshots.

Build from `spikes/p0-ui-hotkey/`. Record the normal executable after `cargo build --locked`, not a test executable. A source hash alone cannot identify an older launched binary.

## One short interaction session first

| ID | Action | Expected observation | Result / evidence |
|---|---|---|---|
| Control | In small mode, use Copy all corrected to memory | Visible status/payload changes; confirms input reaches this instance | Unverified |
| P0-02a | Click an inline change, then right-click it; test Shift+F10 at a change caret | Correct change's floating menu; no bottom shortcut row required | Unverified |
| P0-02b | Double-click a word; drag-select within/across changes; release outside | Actual text selection; no popup action fired by selection gesture, no stale armed click | Unverified |
| P0-02c | Dismiss by outside click/Escape; click unchanged text | No unintended restore/edit/copy, no ghost menu | Unverified |
| P0-03a | Open menu near viewport edges; reach each action and edit controls | All controls visible or intentionally scrollable, correct target maintained | Unverified |
| P0-03b | Edit replacement, press F9, save/reopen, then cancel a second edit | Focus/target/text remain correct; save affects only chosen replacement; cancel discards pending edit | Unverified |
| P0-03c | Switch to 100k; capture visible mode before measurement | Button/state now confirms large mode (button offers Small fixture) | Unverified |
| P0-03d | Wheel over overflowing review, then over open overflowing popup | Review scrolls under review pointer; popup scrolls under popup pointer when overflowing; all actions remain reachable | Unverified |
| P0-03e | Navigate/select deep in large text; Copy all to memory; hotkey | Corrected-only payload, usable selection/scrolling, activation remains responsive; record latency as a sample | Unverified |
| Keys | Enter in review, menu and edit field; Escape during menu/edit | Focus-specific behavior, no accidental accept; no external edit authority in this fixture | Unverified |

For a non-overflowing popup, lack of movement is expected; record geometry and reachability. Do not call it a scroll failure without content overflow. Never claim large-mode results from a small-mode frame.

If synthetic input is used and Control fails, stop that automation route. Subsequent no-ops cannot establish feature pass/fail. Use physical observation.

## Desktop/platform matrix

| ID | Action | Expected observation | Result / evidence |
|---|---|---|---|
| P0-04a | Physically drag between existing monitors both directions | Continuous drag, stable destination scale, no boundary stalling/flicker; record rectangle/monitor/DPI timeline for failures | Unverified |
| P0-04b | Title-bar double-click Maximize, then restore on each display | Controls/menu fit work area; restore remains usable; separate this from normal-size fit | Unverified |
| P0-05 | Real tray icon: Show, then Quit at session end | Show restores/focuses fixture; Quit exits only fixture | Unverified |
| P0-06 | Actual configured IME composition in edit field, mixed Arabic/English and multi-codepoint grapheme; save/reopen/cancel | Composition/caret/selection and saved text behave correctly. Record input method; direct Unicode injection does not prove IME | Unverified |
| P0-07 | Repeat selection/menu/scroll/control checks at actual 100/150/200% OS scales | No clipping or unusable targets; record available scales individually. Owner changes/restores settings if needed | Unverified |
| P0-08 | With disposable second app available, focus fixture menu and press Escape; record foreground before/after | Fixture dismisses its menu; no unwanted effect in other app. Also verify Escape sent while other app owns focus is not treated as a fixture command | Unverified |
| P0-09 | Observe edit keystrokes during tests | Investigate delayed display only if reproduced; record timing/focus/screens | Conditional |

Missing IME/hardware/scale availability remains unverified. A normal 150% window fit is not a Maximize pass. F9 pump latency is not physical-key-to-display latency.

## Evidence record and verdict

Create one dated report in `spikes/p0-ui-hotkey/evidence/`:

```text
Task / source inputs / binary SHA-256:
Environment and physical operator:
Exact steps and expected result:
Observed result:
Pass / fail / unverified:
Screenshot or observation reference:
Hypothesis (if any), evidence for/against, disposition:
Commands and exits:
Remaining issue and next action:
```

P0-10 requires current headless checks and complete physical evidence. P0-11 is the lead's explicit overall verdict against the [approved criterion](reference/std-v2/HANDOFF.md#first-coding-task-isolated-uihotkey-fixture-proof), this worksheet and owner amendments. All mandatory criteria must pass; no criterion is waived by a blank row, screenshot, test count or missing operator.

## Session record — 2026-09-29 (owner, informal — not a row-by-row run)

- Operator: owner. Setup: DISPLAY6 2560x1440@100% (primary); DISPLAY1 2560x1440@150% at (2560,0); Windows 11 26340.
- Owner observations: clicks and in-monitor dragging fine; 150% scaling fine; “Copy all corrected to memory” correctly non-clipboard (in-memory payload by design); min-size defect found (window could shrink until controls disappeared) → fixed (`min_size` 560x440 logical; floor captures `spikes/p0-ui-hotkey/evidence/minsize-floor-*.png`); cross-monitor movement occasionally sticks / snap-pins — captured timeline `spikes/p0-ui-hotkey/evidence/drag-physical-debug-2026-09-29.csv` (crossing UI-thread stalls 78/109/78/47 ms debug; release comparison in `p0-owner-findings-2026-09-29.md`).
- Owner verdict: “tested and it's fine” — P0 closed for continuation. Rows above that were not exercised remain **unverified / verification debt** and must not be claimed as passed. (Cross-monitor adequacy was later revised — see follow-up bullet.)
- Fixture revision at closure: source [baseline](evidence/source-baseline-2026-09-29.json); debug exe `e5de5d3a…b337`; release exe `433e9772…3f0a`.
- Follow-up (same day): wheel scrolling works; **no scrollbar drawn**; right-click menu works on changed words only (by design); tray icon/menu (**Show fixture proof**, **Quit**) observed. **Cross-monitor revised:** scale-dependent lag and one nearly-screen-size window jump persist; owner confirms the release build is also affected → **re-opened as an open defect** with closure criteria in `p0-owner-findings-2026-09-29.md`.

