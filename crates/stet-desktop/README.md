# Stet desktop application host

The single 40 px app bar uses `web/stet-lockup.svg`: the framed-caret mark and constructed STET caps at 22 px tall, both in the main text colour `#f0f1f3`, separated by the ordinary border rule `#383e46`. `web/stet-mark.svg` is the same mark alone. The reference mark is [logo.svg](../../logo.svg), which carries the current light-blue (`#dce5ee`) framed caret from the icon raster; `web/stet-mark.svg` and `web/stet-lockup.svg` render the same geometry in the main text colour. The warm palette follows the approved [Proof Workbench draft](../../docs/design/ui-draft-proof-workbench.html). The Windows executable uses `icons/stet.ico` at 16, 24, 32, 48, 64, 128 and 256 px. Build a fresh candidate before evaluating the rendered app.

Stet runs on Tauri/WebView2 and uses the approved Proof Workbench appearance.
The [UI contract](UI-CONTRACT.md) owns interactions and the native bridge.

Build the **complete root workspace** with `cargo build --release --workspace --locked`, publish it with `tools/release/publish-build.ps1`, then launch the build `dist/current.json` names. Keep `stet-v2-uia.exe`, `stet-v2-clipboard.exe` and `stet-v2-update.exe` beside the desktop executable. Selecting a local server executable and GGUF is explicit; no V1 profile is discovered or imported. Debug profile data resolves from the running executable's workspace to `.runtime/p3-desktop`; release profile data uses `%LOCALAPPDATA%/Stet/V2`. Settings use a schema check, staged replacement and previous readable settings recovery. Verification overrides require `STET_VERIFY=1`.

Load the model, select text in another editor, and press F9 (or the visible conflict fallback). Capture completes before the review window receives focus. Streaming text cannot be copied or replaced. A completed correction exposes inline Keep original/Edit/Copy, Copy corrected, Copy original, Rerun and Replace selection. Copy writes to the real Windows clipboard with all three required privacy formats. Replace checks the private captured token again and reports native delivery separately from clipboard settlement: UIA-witnessed captures verify post-paste readback (`verified`), while clipboard-only captures use bounded `WindowOnly` fallback and settle honestly as unverified (`uncertain(verify_unavailable)`) without Undo. Temporary clipboard snapshot preservation is best-effort (skipping non-allowlisted/unrendered formats with partial-restore reporting instead of blocking Replace on clipboard formats). Failed replacements offer Retry replacement: reselect the saved original and press F9 to verify a fresh capture against it before enabling Replace.

With saved server/model paths and an unloaded model, F9 captures the selection off the readiness polling loop while loading, then corrects that retained selection on the same press. If capture fails, the model still loads and the capture refusal banner and status survive load settlement on Review; Cancel stops the load. The loading status never takes focus. Enter from the completed proof surface requests Replace at the current revision; menus, editors, ordinary focused controls, composition, generation and ineligible proofs retain their separate behavior. These paths still require physical desktop qualification.

## Lifecycle, Telemetry & Single Instance

- **Single-Instance Window Activation**: When a second Stet instance hits `LeaseError::Busy`, it signals the running instance's profile-scoped Win32 auto-reset activation event (`Local\StetV2.Activate.<volume-serial>.<file-id>`) with `AllowSetForegroundWindow(ASFW_ANY)` + `SetEvent` and exits with code 0 instead of showing a modal error dialog. The active instance's `ActivationListener` clears `view["windowDismissed"]`, records `single_instance_activated`, and calls `show()` (calling `unminimize()` only when `is_minimized()` is true so non-minimized windows keep their maximized/restored state).
- **Clean Shutdown Handling**: Close hides to the tray and keeps the window hidden when background work finishes. When Windows initiates a system shutdown or restart (`GetSystemMetrics(SM_SHUTTINGDOWN) != 0`), `WindowEvent::CloseRequested` bypasses `prevent_close()`, ensuring clean window destruction and preventing Tao event loop panics (`cannot move state from Destroyed`).
- **Deep Content-Free Telemetry & Panic Logs**: `RuntimeEvents` writes sanitized, content-free operational events to `logs/events.jsonl`: panic locations (`process_panic`, preserving crate/file suffix and line number via `sanitize_panic_location` after stripping `Users\<account>` and user profile prefixes), hotkey lifecycle (`hotkey_startup`, `hotkey_reconfigure`, `hotkey_status_changed` with configured/active/conflict counts), capture lifecycle (`capture_completed` by method, `capture_refused`, `capture_protection_refused`, `capture_retry_mismatch`), startup warnings (`startup_warning`), and `single_instance_activated`. On panic, `eprintln!` and `logs/panic.log` also write the sanitized panic location and a static redacted-payload notice (`panic recorded (payload redacted)`)—never raw file paths or panic payload text—before delegating to the previous panic hook.
- **Windows Startup Registration & Approval**: `MAX_COMMAND_UNITS` in `startup.rs` is 1024 UTF-16 code units for deep paths, and startup inspection checks both `HKCU\...\Run\StetV2` and `HKCU\...\Explorer\StartupApproved\Run\StetV2` (reporting odd byte 0 as `effective: false`, `status: "windows_disabled"`). Explicitly enabling Start with Windows resets `StartupApproved\Run\StetV2` to `[0x02, 0..]` with snapshot/readback/rollback parity, and `tools/release/point-shortcuts.ps1` warns if `StartupApproved\Run\StetV2` is disabled.
- **Global Shortcut Collision Backoff**: Win32 error 1409 hotkey collisions (`hotkeys.rs`) use a bounded 5-attempt retry timer with exponential backoff (`[2000, 4000, 8000, 16000, 30000]` ms) before terminating the timer, avoiding indefinite polling loops while allowing external apps to release contested keys. Opening or closing the Shortcut Recorder leaves `retry_attempts` and the active backoff timer intact.
- **Transient Status Cards**: A panel shortcut pressed while an operation runs raises the window and reports the busy state in a self-dismissing `Info` card, never a sticky `Loading` card: the operation can settle between the pump's snapshot and the card, leaving a sticky one with no replacement. Every settle also clears a loading card the worker owns (`osd::hide_transient`), so no progress card outlives its operation.

Cancel works from the UI and F10 where registration succeeds. Cancelling
inference stops only the owned model process. Model loss recovery, repeated
Load and edit settlement are defined in the [UI contract](UI-CONTRACT.md#5-commands-outside-action).
A changed review revision cannot authorize an old context-menu edit or Replace.
A delayed Cancel must match both the job and operation generation.

Component reuse: Tauri 2.11.5 and tauri-build 2.6.3; `similar` 3.2.0 Unicode diff, `rfd` 0.17.2 native file selection, Microsoft `windows-sys` 0.61.2 bindings, and the accepted P0 hotkey pump adapted to official bindings and F10. Guarded clipboard publication and readback are owned by `stet-native`. Rust core/engine/native/wire modules own job/protection/completion/target/settlement policy. Model text is inserted using DOM `textContent`, never executable HTML. The V1 `reference.ico` is retained for provenance; the executable no longer selects it.

Adversarial lifecycle, lease concurrency, startup path, and hotkey backoff regressions are permanently maintained in `crates/stet-desktop/tests/adversarial_challenge.rs`.

Use the [private desktop smoke](../../tools/verify/README.md#private-desktop-regression)
to check model recovery and native window behavior on an identified build.
[Current status](../../docs/STATUS.md) links the dated evidence and open
hardware, editor and input checks.

## Current model setup and verification

Ling 3.0 tiny is the first-run catalog recommendation. Other catalog models
(including LFM3 1.7B for lower VRAM) remain selectable; imported paths and saved
sampling values are preserved. Recommendation and preset application are separate
actions. The catalog's backend pin is b12359.
See the [prompt contract](../../docs/contracts/PROMPT-ENGINEERING-REVIEW.md)
and [November 13 LFM3 verification](../../docs/evidence/verification-2026-11-13.md)
for the expanded LFM3 route and evaluation scope.
