# Owner session findings + min-size repair — 2026-09-29

**Task / source inputs / binary SHA-256**

- Recording the owner's informal physical session (2026-09-28 23:5x–2026-09-29 00:4x) plus the resulting min-size repair and measurements.
- Source after repair: [`docs/evidence/source-baseline-2026-09-29.json`](../../../docs/evidence/source-baseline-2026-09-29.json) (only `src/main.rs` changed: `48CAB4DE…`).
- Binary after repair: `target/debug/stet-p0-ui-hotkey.exe` SHA-256 `e5de5d3a6d91787a9a8ff3df4047737d9937ccd304f4cab2687f824bcab8b337`; `fmt/check/tests (26)/build` pass.
- Prior binary (owner tested): `e679bfd2…aa6b`.

## Owner-reported observations (informal, row-by-row worksheet not yet completed)

1. Clicks and dragging **within** a monitor: fine. Scaling (DPI rendering): fine.
2. Cross-monitor movement: "a bit iffy still, it gets stuck occasionally and tried to pin to the right or left side of the monitor because of it."
3. "Copy all corrected to memory" is not the OS clipboard. **Expected by design**: the fixture contract keeps the OS clipboard untouched on every click; the click sets an in-memory payload only, which the status line and `payload:` counter reflect. This is the worksheet's Control-row requirement, not a defect.
4. Window has no minimum size: the user could shrink the window until controls disappeared (review area first, then bottom-up). Not intentional. Repaired below.

## Min-size repair

- Change: `src/main.rs` window settings — `min_size: Some(Size::new(560.0, 440.0))` (logical; default size stays 900x560).
- Headless verification `tools/minsize-check.ps1`:
  - `WM_GETMINMAXINFO` readback at 96 DPI: `minTrack=(576,479)` (= 560x440 inner + frame); at 144 DPI: `(862,716)`.
  - Floor captures `evidence/minsize-floor-100pct.png` / `minsize-floor-150pct.png`: all controls visible at the floor on both scales.
  - `SetWindowPos` bypasses the clamp (test artifact — `minsize-bypass-*.png` show the below-floor probe); interactive resizing is what the OS clamps, so the physical confirmation is: drag the window edge inward — the window must stop at ~560x440 logical with every control visible.

## Cross-monitor movement measurements (API-driven, no synthetic input)

- `tools/crossing-smoke.ps1 -StepMs 20` (`evidence/crossing-fast-2026-09-29.csv`): the window tracks every requested position; exactly one DPI/size flip per direction; UI-thread ping 0–16 ms throughout — **but the boundary step costs a ~110 ms hitch** (sample gap 31 ms → 140 ms at each crossing) in this debug build.
- Interpretation: consistent with the felt "gets stuck occasionally" — a long boundary frame (winit `WM_DPICHANGED` re-apply + iced relayout + wgpu surface reconfigure + vsync present) executed synchronously at the crossing. Release-build comparison is running to separate "debug build cost" from real cost.
- "Pins to the left/right side": not reproduced by API-driven movement. Candidate contributors: (a) Windows snap zones engaging around the mid-drag geometry jump; (b) winit's `WM_DPICHANGED` handler contains a 1-px-step loop that walks the window back onto its DPI monitor (`event_loop.rs:2388-2418`) — candidate to reproduce with a physical drag.
- Physical measurement still the decisive step: `tools/drag-timeline.ps1 -Seconds 30` while dragging both directions, then inspect `ping_ms`, rect-vs-cursor continuity, and any snap-sized rect jumps.

## Release-build comparison (2026-09-29)

- Release binary `target/release/stet-p0-ui-hotkey.exe` SHA-256 `433e9772a3aef5667aa87f943f3e7718d2f481fdc7165a91af6f22ab0ad73f0a` (same source as the debug binary; profile only).
- Same 20 ms-cadence crossing (`evidence/crossing-release-2026-09-29.csv`): normal step interval ~31 ms; boundary steps 47 ms (to 150%) and 62 ms (back) — boundary extra ≈ 16–31 ms vs ≈ 109–110 ms in the debug build (`crossing-fast-2026-09-29.csv`). UI-thread ping 0 ms throughout.
- Conclusion: most of the measured boundary hitch is debug-build cost. **Physical drag-feel checks should use the release build**; the debug build remains fine for logic rows.

## First physical drag capture (debug build, opportunistically recorded)

- During tool validation (2026-09-29 00:46, operator at machine) a real drag of the fixture was captured by `tools/drag-timeline.ps1` (4 s window, debug build): `evidence/drag-physical-debug-2026-09-29.csv` — 16-column format with `lmb_down=1` throughout.
- Observations:
  - Window tracks the cursor 1:1 within a monitor (e.g., Δcursor 168 px → Δwindow 166 px).
  - Each 96↔144 crossing: one DPI/size flip plus a positional jump while winit re-applies size/position (left edge +2065 → 1876 px while the cursor advanced +186 px); tracking resumes immediately.
  - UI-thread ping spikes at the crossings: 78 ms (out), 109 ms (back), 78 ms (out), 47 ms (back) — matching the API-driven debug measurement; 0 ms during steady drag.
  - No snap-sized (half-screen) rectangle in this capture; the "pin to side" symptom did not occur in this pass.
- The 4 s sample ended mid-drag and the validation script stopped the process; the definitive run is release-build `-Seconds 45` (see next action).

## Owner follow-up report (2026-09-29, later)

- Wheel: scrolling works; **no scrollbar is drawn** — affordance gap recorded for the product UI (reachability criterion unaffected).
- Right-click menu: works on changed words only — **by design** (actions target a change; unchanged text has no menu).
- Tray: icon + menu with **Show fixture proof** and **Quit** observed. Action outcomes not separately reported.
- Cross-monitor (owner revises the earlier "fine"): scale-dependent lag persists; one crossing produced a window nearly the size of the screen. Consistent with winit preserving the logical size across a DPI change (physical 1.5x growth at 150%) plus the measured boundary frame cost. Build attribution open: debug boundary ~110 ms vs release ~16–31 ms extra.
- Build attribution settled (owner, same day): the laggy drags were the debug build, but the **release build shows the same issue** → formally **re-opened as an open defect** (owner decision 2026-09-29). Not a Package 2 blocker; resolution point = V2 window-shell/framework gate before the package-3 review UI. Closure criteria: (1) crossing 100↔150 both ways tracks the cursor continuously (no position jump beyond the proportional model); (2) UI-thread stall per crossing ≤ ~50 ms in the shipping build; (3) post-crossing size = pre-crossing logical size (proportional physical change only); (4) snap only on deliberate edge drags. Candidate paths at that milestone: newest winit/iced in the V2 manifest → plan §C Slint fallback proof → present options. No fixture workaround (no hooks/clamps).

## Remaining issue and next action

- Owner re-check on the repaired binary: (1) drag the window edge inward — floor at ~560x440 logical with all controls visible; (2) run `drag-timeline` during one crossing each way and report; (3) repeat the drag on the release build (`target/release/stet-p0-ui-hotkey.exe`) for the debug-vs-release comparison.
- Then complete the worksheet rows (`docs/P0-ACCEPTANCE.md`) for the record.
