# Desktop Fixture Proof Observations — 2026-09-27 (Controlled Run)

## Environment and Hardware
- OS: Windows 11 Build 10.0.26340 (x64)
- Primary Monitor (`\\.\DISPLAY6`): Bounds (0, 0, 2560, 1440), 96 DPI (100% scale factor)
- Secondary Monitor (`\\.\DISPLAY1`): Bounds (2560, 0, 1707, 960), Working Area (2560, 0, 1707, 912), 144 DPI (150% physical scaling)
- Binary: `spikes/p0-ui-hotkey/target/debug/stet-p0-ui-hotkey.exe`
- Verification Method: Win32 API / .NET screen capture, Win32 P/Invoke (`GetForegroundWindow`, `GetWindowRect`, `SetWindowPos`, `GetDpiForWindow`, `mouse_event`, `keybd_event`)

---

## 1. Edit Popover, F9 Hotkey, and Keystroke Focus Investigation

### Setup & Baseline
- Target HWND: `2361608`, Thread ID: `21616`.
- Foreground Window: HWND `2361608` (`IsTarget = True`).
- Navigated to Change #1 and opened the edit popover.
- Observed text in `evidence/14-edit-baseline-focused.png`: Direct pixel comparison shows the editor region contains 8-character `"received"` (active text bounding box width 57 px); the earlier visual reading of a pre-existing `'q'` was an empirical misreading.
- Focus query: `GetForegroundWindow() == 2361608`. `GetGUIThreadInfo` returned top-level focus; `hwndCaret` was 0 (iced uses internal custom software caret rendering, so widget-level caret/focus is not exposed via Win32 caret API).

### Event Sequence & Observations
1. **Baseline Capture**:
   - Screenshot: `evidence/14-edit-baseline-focused.png`.
   - Visible edit text: `"received"` (width 57 px).
2. **F9 Trigger**:
   - Sent `VK_F9` (down + up); waited 80 ms for pump receipt.
   - Screenshot: `evidence/15-edit-after-f9.png`.
   - Visible edit text: `"received"`. Direct pixel array comparison confirms the editor bounding box pixels in frame 15 are **bit-for-bit identical** to frame 14 (`np.array_equal == True`, width 57 px). The only pixels changed in frame 15 are in rows 504..545 (status line displaying F9 hotkey delivery).
3. **Typing 'Q' Without Click**:
   - Sent `'Q'` (`VK_Q = 0x51` down + up) via `keybd_event`.
   - Immediate capture: `evidence/16a-edit-f9-typed-immediate.png`. Visible edit text: `"qreceived"`. Text pixel width grew by exactly 9 px (from 57 px to 66 px) on the unique `'q'`.
   - +500 ms capture: `evidence/16b-edit-f9-typed-500ms.png`. Visible edit text: `"qreceived"`.
4. **Finding & Conclusion**:
   - **EDIT KEYSTROKE AND FOCUS BEHAVIOR (THIS RUN)**: Direct pixel measurement establishes that frames 14 and 15 are bit-identical 8-character `"received"` (zero pre-existing `'q'`), and frame 16a grew by 9 px upon typing `'q'`.
   - Win32 API cannot inspect internal iced widget focus directly (`hwndCaret == 0`), but visible insertion of `'q'` without requiring an extra mouse click is verified for this run.
   - The previous delayed `'x'` observation in earlier continuation runs remains not globally explained (remains under investigation across compositor/capture timing vs redraw behavior).
---

## 2. Popover Pointer Anchor Invariance
- Opened action popover on Change #1 at anchor coordinates X=36..399, Y=150..305.
- Moved pointer to distant screen coordinates (X=838, Y=411).
- Popover remained completely stationary at anchor coordinates. Zero drift observed.
- Evidence: `evidence/13-popover-anchor-mouse-moved.png`.

---

## 3. Escape Key Dismissal
- Pressed Escape from edit popover.
- Popover dismissed completely (0 popover pixels remaining). Focus returned cleanly to review area.
- Evidence: `evidence/17-popover-escaped.png`.

---

## 4. 100k Fixture Switch, Visible Scrolling, Copy All, and F9

1. **100k Toggle**:
   - Clicked "100k fixture" button.
   - Button label toggled to `"Small fixture"`.
   - Review area rendered the 100k repetitive fixture text starting with line 1: `"I recieved → received a note. مرحبا ... café!"`.
   - Screenshot: `evidence/18-100k-initial.png`.
2. **Visible Deep Scrolling**:
   - Positioned cursor inside the review viewport and scrolled 120 notches down (`mouse_event(WHEEL)`).
   - The first line (`"I recieved → received a note."`) scrolled completely off-screen; viewport filled with subsequent repetitive text blocks.
   - Screenshot: `evidence/19-100k-scrolled.png`. Comparison of `18` vs `19` confirms genuine viewport scrolling in the large layout.
3. **Copy All**:
   - Clicked "Copy all corrected to memory".
   - Visible UI status line updated: `"Copied 145934 bytes into in-memory payload only."`
   - Visible payload length: `145934 bytes`.
   - Screenshot: `evidence/20-100k-copied.png`.
4. **F9 in 100k Mode**:
   - Triggered F9 while 100k fixture active.
   - Visible UI status line updated: `"F9 activation #6 — delivered after 17.6102ms"`.
   - Screenshot: `evidence/21-100k-f9-activated.png`.

---

## 5. Second Monitor Positioning & 150% DPI Scaling

1. **Observed Behavior**:
   - Moved window to `DISPLAY1` (`X=2600, Y=40`).
   - `GetDpiForWindow` returned `144` DPI (150% scaling).
   - Screenshot `evidence/22-second-monitor-150dpi.png` confirms window title, controls, and 100k review text rasterize crisply at 144 DPI on the secondary display.
2. **Clipping & Missing Popover Interaction**:
   - Under Windows Per-Monitor DPI v2, window dimensions scaled by 1.5x to height 1229 px (rect `Bottom=1269`), exceeding the secondary display's vertical bounds of 960 px.
   - As a result, the lower portion of the UI (Change buttons, status line, copied payload box) is clipped off-screen below the bottom edge.
   - Screenshot `evidence/23-second-monitor-popover-150dpi.png` shows review text only, with **no visible popover**. Popover click and hit-testing on `DISPLAY1` are not evidenced.
3. **Status (Initial Unconstrained Run)**:
   - **PARTIAL / INCOMPLETE**. High-DPI text and upper control rendering are evidenced, but usable control access and popover interaction on displays with <= 960px vertical height remain unproven due to window clipping and absence of popover evidence.

4. **Follow-Up 150% DPI Work Area Diagnostic**:
   - Tested standard `SW_MAXIMIZE` (`ShowWindow(hwnd, 3)`): On this heterogeneous multi-monitor setup (primary 2560x1440 @ 96 DPI, secondary 1707x960 @ 144 DPI), Win32 `SW_MAXIMIZE` applied primary monitor bounds/metrics, expanding window to `Rect=(2549, -11, 5131, 1379)` (`W=2582, H=1390`), overflowing the 960 px display height and pushing lower controls off-screen.
   - Tested safe fixture-only resize via `SetWindowPos` to fit `DISPLAY1` work area `(X=2560, Y=0, Width=1707, Height=912)`:
     - Window rect measured: `Rect=(2560, 0, 4267, 912)`, `GetDpiForWindow = 144` (150% physical scaling).
     - Overall fitted controls: All controls (header, controls row, responsive review area, Change #1 and #2 buttons, status line, activations counter, and scrollable copied payload box) fit on-screen above the taskbar at DPI 144. Screenshot: `evidence/25-second-monitor-popover-open-150dpi.png`.
     - Action popover interaction: Popover opens at `X=53..1653, Y=276..637` on `DISPLAY1`. Popover renders partially scrollable with Edit, Restore original, and Copy change buttons visible in the viewport, alongside its scrollbar; the fourth Close action is accessible below the viewport via scrollbar/scrolling. Screenshot: `evidence/24-second-monitor-workarea-150dpi.png`.
   - **Caveat & Limitations**:
     - Unconstrained window moves and standard `SW_MAXIMIZE` overflow the secondary display height (960 px), so default initial window positioning and unconstrained maximize remain a multi-monitor limitation; multi-monitor behavior cannot be treated as unconditionally passed.
     - Within the popover, not all four menu items are visible simultaneously in this viewport height without scrolling.
   - **Safety Boundary**: No Windows OS display or scaling settings were modified. No real clipboard or user document data was accessed; no V1 code was accessed.

5. **Root-Cause Analysis & App Window Dimension Fix (560 Logical Height)**:
   - **Root Cause & Hypothesis Confirmation**:
     1. *Helper Synthetic Move*: In earlier tests, calling `SetWindowPos(hwnd, 0, 2600, 40, ...)` without vertical bounds combined with `winit`'s `WM_DPICHANGED` handler (`event_loop.rs:2276-2278`) scaling physical dimensions by 1.5x (e.g. height 630 or 820 scaled to 945 or 1230 px client) caused bottom edge overflow to `Y=1041..1269`.
     2. *App Default Height*: `main.rs` previously set `window_size((900.0, 630.0))`. On 150% scaling, 630 logical px = 945 client px + 56 px non-client decorations = 1001 physical px. This exceeds the 912 px work area of a 960p monitor even at `Y=0`.
     3. *Multi-Monitor Maximize Overflow*: When maximized on `DISPLAY1`, `winit-0.30.13` intercepts `WM_GETMINMAXINFO` and returns `ProcResult::Value(0)` without populating target monitor bounds, causing Windows to fall back to the primary display's kernel-initialized `SM_CXMAXIMIZED / SM_CYMAXIMIZED` metrics (`W=2582, H=1390`), overflowing `DISPLAY1` by 430 px.
   - **Source Fix (`src/main.rs`)**:
     - Adjusted default `window_size` to `(900.0, 560.0)` in `fn main()`. At 144 DPI (150% scaling), 560 logical px = 840 physical client px + 56 border = 896 physical px, fitting cleanly inside `DISPLAY1`'s 912 px work area when moved normally.
   - **Before/After Verification on DISPLAY1 (144 DPI)**:
     - Moved window to `DISPLAY1` (`X=2600, Y=10`) without external size override (`SWP_NOSIZE`).
     - Measured window rect: `Rect=(2600, 10, 3972, 906)`, `W=1372, H=896`, `GetDpiForWindow = 144`.
     - Bottom edge is at `Y=906`, completely above the taskbar at `Y=912`. All upper controls, review area, Change buttons, status line, activations, and copied box are on-screen without requiring external script rescue. Screenshot: `evidence/28-second-monitor-fitted-default-560-150dpi.png`.
     - Clicked "Change #1": popover opened cleanly at `X=93..1358, Y=286..631` within visible screen bounds. Screenshot: `evidence/29-second-monitor-popover-fitted-150dpi.png`.
   - **Remaining Platform Caveat**: Native OS maximize (`SW_MAXIMIZE` / double-clicking title bar) remains unverified and continues to invoke `winit`'s `WM_GETMINMAXINFO` path sizing to primary monitor metrics (1390 px), overflowing secondary display height; the default 560 logical size fits when moved normally without maximize.
---

## 6. Unverified Gates (Requiring Owner Manual Input)

1. **System Tray Show / Quit**:
   - Windows 11 Build 26340 isolates notification icons inside the XAML taskbar overflow chevron (`NotifyIconOverflowWindow`).
   - Programmatic injection into Explorer taskbar omitted to prevent shell instability. Requires owner manual right-click on tray icon.
2. **Real IME Composition & Arabic/Grapheme Editing**:
   - Synthetic `SendInput` cannot simulate Windows IME candidate window composition or physical keyboard layout switching. Requires owner manual IME input.
3. **200% OS DPI Scaling**:
   - Modifying Windows OS display scaling settings is prohibited. Requires owner manual setting adjustment.
4. **Escape Key Isolation Outside App**:
   - Requires multi-application focus switching across external active apps.
