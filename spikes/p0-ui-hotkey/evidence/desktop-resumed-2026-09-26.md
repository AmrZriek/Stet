# Resumed desktop test — 2026-09-26

The owner explicitly resumed desktop testing after the earlier Escape stop.
This report supersedes the earlier statement that the final build had not
been run. No source code changed during this test pass. Both test instances
exited normally (shell exit code 0); the last was closed with its Quit button.

## Environment and method

Windows desktop, final executable built in the preceding continuation, Rust
1.98.1 and locked dependencies from the spike. Computer Use through @oai/sky
controlled only the fixture app. The tool's launch_app timed out without a
running proof process; direct execution from the spike directory succeeded
without stderr. No extra instance was launched while another was running.

Read-only System.Windows.Forms display enumeration reported DISPLAY6 primary
at {0,0,2560,1440} and DISPLAY1 at {2560,0,1707,960} in that query's coordinate
space. GetDpiForWindow for the first proof HWND returned 96 (100%). These are
API observations, not an assertion of the secondary monitor's physical mode
or DPI. No system settings were changed.

## Observed results

| Check | Result and limits |
|---|---|
| Mixed English/Arabic and accented text | Rendered visibly in the fixture. Full bidi navigation and IME qualification remain open. |
| Unicode right-click targeting | Right-click café opened Change #2 with its original value; screenshot 01. This verifies the byte-offset fix in the running build. |
| Edit focus and Enter save | Opening Edit focused the field. Ctrl+A selected café. Direct `e` replaced it; Enter saved Change #2 as e and returned to the proof; screenshot 02. |
| Unicode automation text entry | `type_text("éclair 🧑🏽‍💻")` produced no visible edit. Direct keystrokes worked. Cause not established; this is not proof that Unicode input/IME works or fails. No input-method settings were changed. |
| Copy all, small fixture | Visible payload was `I received a note. مرحبا e!`, 32 bytes, after the edit; screenshot 03. |
| Restore | Restore on Change #2 changed e back to the original decomposed café display; status confirmed restoration. Exact decomposed bytes are covered by fixture-state tests, not discernible from a screenshot. |
| Selectable correction and Ctrl+C | Double-click selected received. Ctrl+C displayed exactly received, 8 selected bytes; screenshot 04. |
| Shift+F10 | Selected received opened Change #1 actions with original recieved. |
| Enter in proof | Opened the selected correction's actions. |
| Enter with actions open | A second Enter produced no action. The same OpenMenu binding runs again; keyboard action selection is incomplete. |
| Escape with actions open | Dismissed actions and retained the fixture. |
| Escape with unsaved edit | Direct x changed the edit buffer to xreceived; Escape dismissed it and proof remained received; screenshot 07. No other application was used to establish cross-app Escape behavior. |
| Stale target | After targeting/editing Change #1, right-click in plain note displayed Select a corrected word first; screenshot 08. |
| 100k fixture | Loaded, rendered mixed Arabic/English/accent/emoji text, and scrolled. The immediate screenshot after switching still showed old content; a subsequent capture showed the completed load. No precise load duration measured. |
| Large Copy all | Completed with a visible scrollable payload and 145,934 bytes; screenshot 06. Scalar count of 100,000 is from passing fixture tests, not a screenshot count. |
| F9 with large text | Activation #1 displayed 25.793 ms pump-to-UI delay while large text was loaded; screenshot 05. After scrolling, activation #2 displayed 40.5112 ms. These are two samples, not physical key latency, a worst-case bound, or proof of responsiveness during synchronous fixture construction. |
| Tray | Unverified. list_windows exposed no taskbar/notification/Explorer window for supported automation. No tray interactions occurred. |
| 100% DPI | Layout and controls usable at the observed 96 DPI. |
| Multi-monitor transition | Incomplete. A drag outside the window was rejected. Shorter title-bar drags moved the window toward the second monitor, but captures clipped at the primary edge; then a drag returned unknown screenshotId. Refreshed the window binding, attempted return, and closed via Alt+F4. A fresh instance opened normally on the primary monitor. Do not classify the clipped automation capture as an application-rendering defect or successful multi-monitor proof. |
| 150/200% DPI | Unrun; no OS scaling settings changed. |
| Inline diff and popover | Current UI shows colored corrected text, originals in the lower actions row, and a lower editing panel. It does not yet establish the required selectable before/after inline diff and editable popover. P0 remains unaccepted. |

## Artifacts

Eight PNGs saved directly from fixture-window tool captures in this directory:
01-unicode-right-click.png, 02-enter-saved-edit.png, 03-visible-copy.png,
04-selected-copy.png, 05-large-hotkey.png, 06-large-copy.png,
07-escape-cancel.png, 08-no-stale-target.png.

Copy conclusions concern the app's visible in-memory payload plus the prior
source/binding tests. No OS clipboard readback was performed. The automation
text-entry mechanism was not audited, so this report does not assert anything
about the helper's own clipboard implementation.

## Next gate

Resolve keyboard menu action behavior and the inline-diff/popover criterion
within P0; verify focus after dismissing Edit. Re-test those changes. Complete
Unicode/IME, tray, hotkey during active editing/loading, and actual supported
DPI/monitor observations before accepting UI P0. Native probe stays blocked.
