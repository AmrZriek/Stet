# Verification harness (launch + window screenshots)

Repeatable, non-interactive evidence capture for the Package 6 product surfaces.
It builds or reuses the release desktop app, launches it with a chosen data root
and initial view, captures the app window to PNG, and stops only the process it
started. It never injects keyboard/mouse input, never activates or captures
another application's window, and never leaves the app running.

Screenshots are **evidence, not acceptance**. The harness proves what pixels the
built app renders; it cannot prove keyboard, focus, IME, mixed-DPI or
interaction behaviour — those stay in the owner checklist.

## Files

| File | Purpose |
|---|---|
| `window.ps1` | Shared Win32 helpers (window wait/info, `PrintWindow` capture, safe stop). Dot-sourced. |
| `launch.ps1` | Build (unless `-SkipBuild`), launch with the section-15 environment, wait for the window, write a JSON launch record (pid, hwnd, title, size, exe sha256, data root, data-root proof, host stderr line). |
| `screenshot.ps1` | Capture the main window of a given pid to PNG + JSON metadata. |
| `capture-views.ps1` | One launch per view, screenshot each, stop it, merge `manifest.json`. |
| `seed-data.ps1` | Writes a **synthetic** data root (config + history journal). |
| `check-hook.ps1` | Proves the verification overrides: positive (`STET_VERIFY=1` + `STET_DATA_ROOT` honoured) and negative (data root refused without `STET_VERIFY`). |
| `capture-sized.ps1` | Below-fold and minimum-size captures at a labelled verification-only window size. |
| `capture-detail.ps1` | Interaction state (for example a history detail) via UI Automation `Invoke` inside the launched window. |
| `uia-scrollable.ps1` | Read-only probe for a scrollable pane; `capture-all.ps1` uses it to capture a scrolled Settings state only when the accessibility tree really exposes one (recorded in `scroll-probe.json`). |
| `uia-invoke.ps1` | The UIA activation helper used by `capture-detail.ps1` (runs under Windows PowerShell 5.1). |
| `annotate-manifest.ps1` | Adds the inspected `view_observed` to every entry and refuses a mixed-binary set. |
| `scroll.ps1`, `capture-scrolled.ps1` | Retained probe only: the WebView2 accessibility tree exposes no `ScrollPattern` here, so scrolling does not work. Use `capture-sized.ps1` instead; do not fake a scroll. |

## Prerequisites

- Windows, signed-in interactive desktop session (refused otherwise).
- `cargo`/`rustc` on PATH for the default build step; WebView2 runtime.
- PowerShell 7 (`pwsh`) for the harness; Windows PowerShell 5.1 is available for the UIA helpers.
- Run from the workspace root.

## Quick start (final evidence pass)

One command runs the whole pass on exactly one binary:

```powershell
# builds unless -SkipBuild, seeds the synthetic roots, proves the section-15
# overrides, captures frozen views + fresh-profile states + history detail +
# labelled tall/minimum-size images, and fails if the binary changes mid-run
pwsh -NoProfile -File tools/verify/capture-all.ps1

# then inspect every PNG, record what it shows, and annotate:
pwsh -NoProfile -File tools/verify/annotate-manifest.ps1 -ObservedFile .runtime/verify/observed.json
```

Tall heights used by the driver (outer pixels, verification-only): Writing
776x2200, Models 776x2600, Settings·About and About 776x2200; minimum size is
636x519 outer for a 620x480 client. observed.json maps an image base name to
{"view_observed": "<what the image shows>", "note": "<optional>"}; annotate
refuses a mixed-binary set or an entry without an observation.

## One-binary rule

Every capture records the launching exe's sha256 per view
(`exe_sha256`). The manifest's `capture_set` reports a single hash or
`MIXED`, and `annotate-manifest.ps1` refuses a mixed set. If the tree is
rebuilt mid-run, discard and recapture; never mix binaries in one inventory.

## Per-view record

Each manifest entry carries: `view_requested`, `view_observed` (added from
direct image inspection), `status`, `png`, `bytes`, `sha256`,
`width`/`height`, `capture_size` (`frozen` or `tall-window
(verification-only)`), `frozen_size_capture`, `data_root`,
`data_root_proven`, `exe_sha256`, and `automation` when an interaction
fallback was used. A `tall-window` or `-min` image is never the
shipped-layout claim.

## View selection (UI-CONTRACT.md section 15)

`launch.ps1` sets these for the child process only:

| Variable | Effect |
|---|---|
| `STET_VERIFY=1` | Enables both verification overrides; the app logs one stderr line naming them. |
| `STET_DATA_ROOT=<dir>` | Uses that directory as the data root (only with `STET_VERIFY=1`). |
| `STET_VERIFY_VIEW=<view>` | Initial view: `review`, `history`, `chat`, `about`, `welcome`, `settings`, `settings.general`, `settings.shortcuts`, `settings.writing`, `settings.models`, `settings.chat`, `settings.about`. Invalid falls back to review. |

The harness does not assume the switch happened: `check-hook.ps1` proves the
mechanism, and `view_observed` records what the image actually shows.

## Data roots

- `.runtime/verify/data/seeded/` — three synthetic history records, history consent ON.
- `.runtime/verify/data/seeded-welcome/` — `show_welcome=true`, history consent ON.
- `.runtime/verify/data/seeded-welcome-fresh/` — `show_welcome=true`, history consent OFF (fresh-profile Welcome/History evidence).
- `seed-data.ps1` refuses any root outside `<workspace>/.runtime/verify/data/`.
  Consent lives in the history journal's provenance header, which is what the host
  reports: `-HistoryOff` writes a disabled provenance header and no records.
  The only non-synthetic values are the backend/model PATHS copied from the dev
  `settings.json` (configuration, not user text); each path's availability is measured.
- The dev default `.runtime/p3-desktop` is not modified by seeded runs.

## Verification-override proof (and one disclosed side effect)

`check-hook.ps1` launches with a fresh root twice: with `STET_VERIFY=1` the
settings document is created under the requested root; without `STET_VERIFY` it is
not. A release build without `STET_VERIFY` falls back to the production profile
(`%LOCALAPPDATA%\Stet\V2`), so the negative check can create the app's own default
V2 profile there. That side effect is disclosed in the handover and the file is
left untouched (it is not owner data, and it is exactly where the product runs).

## Capture method and limits

- `PrintWindow(hwnd, hdc, PW_RENDERFULLCONTENT)` into a 32-bit bitmap, saved as
  PNG. This is required for WebView2 content and captures the window even when it
  is not in front, so the harness never steals focus.
- `GetWindowRect` includes the DWM frame, so frozen-size images are typically
  776x599 for the 760x560 client.
- A failed `PrintWindow` or empty rectangle is an error: no blank/placeholder
  image is ever recorded as evidence.
- The tray menu is a separate popup window and is not captured; tray behaviour is
  owner-observed.
- Transient states may or may not be caught; the harness waits a fixed settle time.
- Only the pid the harness started is stopped, and only after its process name is
  verified as `stet-v2-desktop`. Every script stops it in a `finally` path.
- No network, no `SendInput`, no clipboard writes.

## Interaction fallback (approved)

`capture-detail.ps1` uses UIA `Invoke`/`SelectionItem` on one element inside the
launched window (for example a history record) and labels the entry
`automation` with the activated element name. This is not `SendInput` and it
cannot touch another application's window. A populated Chat cannot be evidenced
this way: chat needs a loaded model and the host has no synthetic-message seed,
so populated Chat stays unevidenced and is listed for the owner.