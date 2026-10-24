# Post-handoff UI fixes — 2026-10-20

Owner testing after the H8 handoff found five user-visible defects. All are
addressed in this pass. This is not a release claim; the packaged H7 candidate
predates these commits and must be rebuilt before any publication.

## 1. Closing the window destroyed it; the tray could not reopen it

**Cause.** No `CloseRequested` handler existed. Closing the window destroyed the
only `main` webview while the tray kept the process alive. `tray::OPEN` calls
`show(app)`, which looked up a webview that no longer existed and silently did
nothing.

**Fix.** `main.rs` now intercepts `WindowEvent::CloseRequested`, prevents the
close and hides the window. Tray Quit still calls `app.exit(0)`.

**Evidence.** With the rebuilt binary, `WM_CLOSE` left `IsWindow(window) == true`
and `IsWindowVisible == false`; a subsequent F9 showed the window and produced a
review. This is the same `show` path used by the tray; a physical tray click is
still an owner check.

## 2. F9 / F10 / Shift+F9 appeared not to work

**Cause.** The hotkeys were registered, but closing the window destroyed the
review surface, so any result was invisible. The model-load failure (below) also
prevented a usable review.

**Fix.** The close-to-tray fix (1) keeps the surface alive. No hotkey binding
code changed.

**Evidence.** F9 captured the selected Notepad text, loaded the model and
produced `I received the package yesterday and it was fine.` with `Model ready`.
The earlier global registration probe showed all three bindings owned by Stet,
not by another application.

## 3. Yellow review text started at the window edge

**Cause.** `.action-reason` inherited no horizontal padding, unlike the adjacent
helper and action rows.

**Fix.** `padding: 0 11px` (and `0 9px` in the compact layout).

**Evidence.** The review screenshot after the fix shows the warning aligned with
the document and action rows.

## 4. Model load rejected the selected `llama.exe`

**Cause.** The selected file is the unified llama.cpp CLI. Its top-level
`--help` lists commands, not server flags; Stet only probed `--help` and
therefore reported `unsupported_hardware`. It also passed server flags directly.

**Fix.** `probe_launch_surface` now falls back to `serve --help`, records
`BackendLauncher::UnifiedServe`, probes devices with `serve --list-devices`, and
`launch_args` prefixes `serve`. Direct `llama-server.exe` remains unchanged.

**Evidence.** `full-smoke` with the selected `llama.exe` and
`Ling-3.0-tiny-UD-Q4_K_XL.gguf` loaded the backend and completed the correction;
the pinned-probe ignored test reported `CUDA0` with `supports_launch_flags=true`.

## 5. Copy corrected / Replace failed on a common DataObject clipboard

**Cause.** The clipboard snapshot refused any registered format it could not
duplicate. Format `49161` (`DataObject`) is common from other apps. With that
format present, `live_snapshot` returned `unsupported_clipboard_format`, so both
Copy corrected and Replace were refused and the proof became ineligible.

**Fix.** Private, registered, and un-attributable bitmap formats are now recorded
in `Snapshot.synthesised` and skipped instead of blocking publication. Supported
formats are still duplicated for rollback; the publication itself replaces the
clipboard. The `stet-v2-clipboard.exe` helper was rebuilt — rebuilding only the
desktop binary leaves the old strict helper in place.

**Evidence.** Native tests cover private ranges, unknown registered formats and a
`CF_BITMAP` with no DIB. With a seeded `DataObject` format, the rebuilt app
completed a review with Replace enabled and no delivery refusal. The
`Copy corrected` click itself is still an owner UI check; the shared publication
path is the same one exercised by the native tests.

## 6. Changed text did not reveal its menu

**Cause.** The left-click handler is present, but `openMenu` refuses when
`eligible !== true`. The clipboard refusal above made the whole proof ineligible,
so every click returned without opening the menu.

**Fix.** The clipboard fix restores eligibility. The existing left-click,
right-click and keyboard paths then open the change menu. No new menu behavior
was invented.

**Owner check.** After the rebuilt app, click a changed span: Keep original, Edit
replacement, Copy this change and Protect term should appear. The owner should
also confirm the same menu via right-click / `Shift+F10`.

## 7. Template chips and correction mode changed defaults instead of the proof

**Cause.** The review chips and the `Correction` dropdown sent `template_select`
and `strength_select`, which persist the default for the next capture.

**Fix.** Review now sends `rerun` with a transient `templateId` or `strengthId`.
`Host::run_selection_with` resolves that one invocation without writing settings.
Settings · Writing still owns persisted defaults; shortcut `taskId` still owns
capture defaults. If no proof exists, the control says to capture text first
rather than silently changing the next run.

**Evidence.** Frontend test `review template and correction controls rerun the
current proof without changing defaults` asserts two `rerun` calls and no
`template_select` / `strength_select`. The worker passes the overrides through
`run_selection_with`.

## 8. “Only four model settings”

This is not a missing-data bug. The review surface exposes the four launch
controls Stet emits: device request, GPU layers, context size and Flash
Attention. Advanced values are preserved read-only and appear only when the
profile actually stores them; Settings · Writing owns strengths/templates and
Shortcuts owns per-binding task defaults. Adding more editable launch flags would
be a product change, not a regression fix.

## Verification

| Check | Result |
|---|---|
| `cargo fmt --all -- --check` | clean |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | clean |
| `cargo test --workspace --all-targets --locked` | 57 suites, **935 passed**, 0 failed, 19 ignored |
| `node crates/stet-desktop/web/tests/run.mjs` | **180 passed**, 0 failed |
| `python -m unittest discover -s tools/evaluation/tests` | 52 passed |
| Unified backend smoke | `llama.exe serve` loaded Ling, correction completed |
| Close-to-tray smoke | window survives `WM_CLOSE`; F9 re-shows it |
| Clipboard seeded with `DataObject` | review becomes eligible again after helper rebuild |

Receipts: `.runtime/ui-fix-*.log`, `.runtime/ui-final-*.log`,
`.runtime/ui-review4.png`, `.runtime/ui-fix-full-smoke.log`.

## Residual work

- Rebuild and re-hash the H7 candidate; the existing unsigned candidate predates
  these fixes.
- Owner physical tray click and a real `Copy corrected` click.
- Owner confirmation of the change menu on an actual diff span.
- H3 ratings, H4 live provider, H5 native journeys, H6 key/feed, H7 signing and
  clean-machine acceptance remain open as before.
