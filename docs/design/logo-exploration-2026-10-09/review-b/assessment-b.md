# Assessment B: detector and independent browser evidence

Target: crates/stet-desktop/web/index.html with style.css and app.js. Current source read October 9, 2026. No product files changed. Independent of Assessment A.

## Detector
Command: C:/Users/Amrzr/.agents/skills/impeccable/scripts/impeccable.cmd detect --json D:/Projects/Software/Stet v2/crates/stet-desktop/web/index.html
Exit code: 0. Two advisory findings; no blocking findings. Both rule gpt-thin-border-wide-shadow. Detector file location index.html, line 0. Snippets: 1px border + 18px shadow blur; 1px border + 24px shadow blur.
Actual source: style.css line 3, .menu and dialog. Neither appears in the default shell. Technically valid style matches, but weak evidence of generic design: floating menu/dialog elevation is an ordinary contextual affordance. Do not attribute these shadows to the main workbench, which has no shadow.

## Browser evidence
Fresh native Codex in-app browser tab, hidden. Local static server at http://127.0.0.1:8794/. Actual browser screenshots visually inspected in tool outputs; no backend stub or invented data.
- 1100 x 740: body scroll size 1100 x 740; review bounds x=23, y=295.65625, width=1054, height=240.375. All default controls visible, no overflow.
- 600 x 520 (below configured native minimum; exploratory only): body scroll size 600 x 520; review bounds x=13, y=277.65625, width=574, height=30. No elements extended beyond viewport width. The 30px review box equals its combined 15px top and bottom padding: effectively zero content height, while setup, instructions, button bars, details, status and footer consume the viewport. This is an exploratory compact-height shell failure below native minimum, not a native product defect or native app acceptance finding. Source style.css line 3 body height:100vh; main min-height:0/flex column; workbench min-height:105px; review flex:1/min-height:0; footer instructions wrap at <=650px.
- 390 x 640 (below configured native minimum; exploratory only): body scroll size 390 x 640; review bounds x=13, y=295.40625, width=364, height=79.6875. No horizontal overflow. Multi-line button labels (Copy corrected, Replace selection, Rerun from original) materially increase clutter, but remain visible.

The unloaded model badge disappears at <=650px (style.css line 3 media query .scope display:none). This removes a useful readiness cue at compact widths; other status text may compensate in real runtime, unverified here.

## Source-supported focus/accessibility observations
- Good: explicitly associated model/server labels (index.html lines 7-8), review region label/focus (line 14), status role (line 19), visible focus outlines (style.css lines 3-4), contextual change aria-labels and focusable spans (app.js lines 41-42), menu Escape/up/down support (lines 91-95), modal native showModal (line 98).
- Risk: edit modal has an h2 but no aria-label or aria-labelledby on dialog; index.html line 23. Its heading does not programmatically name the dialog by itself. Add aria-labelledby referring to a heading ID.
- Risk: every corrected revision replaces all review children (app.js lines 36-47). Keep original closes menu without returning focus (line 97), and then editing can remove the focused menu/changed span; modal Save also lacks explicit focus restoration (lines 99-101). Keyboard focus continuity needs runtime regression evidence. Do not claim this was observed in real Tauri runtime.
- Discoverability risk: Enter from focused body/review triggers replacement (app.js lines 104-109), but visible instructions mention only F9 and change-menu Shift+F10 (index.html lines 11 and 15). This is an undocumented consequential shortcut. Source confirms behavior, runtime unverified.

## Limits and cleanup
Static browser console: TypeError Cannot read properties of undefined (reading core), app.js line 2, expected outside Tauri. HTML/CSS shell retained Starting... and empty review. Loaded-model, corrected-document, busy, delivery/error, menu and dialog visual states were not rendered, and clipboard/native/model behavior was not tested.
Native browser API documents Playwright evaluate as read-only; no mutable script-injection API exposed. Therefore live detector overlay not injected, no overlay claimed, detector live-server not started. Fallback: CLI JSON plus native screenshots and DOM geometry. Local static server stop method: Ctrl+C through exec session 25809. Browser viewport reset and temporary tab closed before final return. Screenshots were inspected inline through native browser tool; no screenshot PNG export API was exposed. This report archives numerical and source evidence; screenshot images remain in tool results.

## Supported minimum viewport follow-up
Current tauri.conf.json line 8 configures minWidth=620 and minHeight=540 (initial size 960x740).
At native-browser viewport 620x540, body scroll size 620x540 and no elements beyond viewport width. Workbench bounds x=12,y=228.5,width=596,height=161.28125. Review bounds x=13,y=277.65625,width=594,height=38.875. Its 30px vertical padding leaves 8.875px content height, less than one 32.3px text line. This confirms the correction reading area shrinks too far at the configured minimum numerical dimensions. Exact OS window chrome/client-area conversion remains untested. This is the primary responsive issue; the smaller 600/390 tests above are exploratory only.
