# Verification harness (launch + window screenshots + native tray menu)

Repeatable evidence capture for the Package 6 product surfaces and the native
system-tray menu. It launches the release desktop app with a chosen data root and
initial view, captures the app window to PNG, and stops only the process it
started. Everything it writes lives under .runtime/verify (local, never committed).

Two capture families exist:

- Product views: main-window captures driven by the section-15 verification hook.
  This path never injects keyboard or mouse input and never touches another
  application's window.
- Native tray menu: `tray-capture.ps1` is the ONE explicitly declared
  input-using path. A native popup menu cannot be captured without opening it, so
  that command moves the cursor and sends one physical right-click on the Stet
  notification icon (plus a left-click on the taskbar's overflow chevron when
  Windows has hidden the icon there). It restores the cursor, never sends global
  keystrokes, and records exactly how the image was obtained. See
  "Native tray-menu evidence" below.

Screenshots are **evidence, not acceptance**. The harness proves what pixels the
built app renders; it cannot prove keyboard, focus, IME, mixed-DPI or
interaction behaviour - those stay in the owner checklist
(docs/OWNER-VERIFICATION.md).

## Files

| File | Purpose |
|---|---|
| `window.ps1` | Shared Win32 helpers (window wait/info, `PrintWindow` capture, safe stop). Dot-sourced. The main window is found by enumerating the launched process's own top-level windows (prefers a visible `Tauri Window` with a title and a real size), not by `Process.MainWindowHandle`, which can briefly report tao's 16x16 helper window. |
| `launch.ps1` | Build (unless `-SkipBuild`), launch with the section-15 environment, wait for the window, write a JSON launch record (pid, hwnd, title, size, exe sha256, data root, data-root proof, host stderr line). |
| `screenshot.ps1` | Capture the main window of a given pid to PNG + JSON metadata. |
| `capture-views.ps1` | One launch per view, screenshot each, stop it, merge `manifest.json`. |
| `seed-data.ps1` | Writes a **synthetic** data root (config + history journal). |
| `check-hook.ps1` | Proves the verification overrides: positive (`STET_VERIFY=1` + `STET_DATA_ROOT` honoured) and negative (data root refused without `STET_VERIFY`). |
| `test-evidence-guards.ps1` | Six offline synthetic metadata/containment regressions. No window/clipboard/profile access and no rendered UI evidence. |
| `capture-sized.ps1` | Below-fold and minimum-size captures at a labelled verification-only window size. |
| `capture-detail.ps1` | Interaction state (for example a history detail) via UI Automation `Invoke` inside the launched window. |
| `uia-scrollable.ps1` | Read-only probe for a scrollable pane; `capture-all.ps1` uses it to capture a scrolled Settings state only when the accessibility tree really exposes one (recorded in `scroll-probe.json`). |
| `uia-invoke.ps1` | The UIA activation helper used by `capture-detail.ps1` (runs under Windows PowerShell 5.1). |
| `annotate-manifest.ps1` | Adds the inspected `view_observed` to every entry and refuses a mixed-binary set. |
| `tray-capture.ps1` | One command: launch with the section-15 environment, capture the native tray menu plus first-level submenus, read the live menu items through MSAA, quit the app cleanly, write `tray-menu.json` and `tray-menu.md` next to the images. Does not build by default. |
| `tray-menu-capture.ps1` | Windows PowerShell 5.1 helper used by the command above: locate the notification icon (taskbar, else the Windows 11 overflow flyout via UI Automation), physical right-click, screen-capture the popup rectangle, read items through MSAA, close with a posted Escape, restore the cursor. |
| `tray-inventory.ps1` | No-UI check: scans the release exe for the tray label/id string literals that the current `crates/stet-desktop/src/tray.rs` declares; records the host test names. |
| `check-capture-readiness.ps1` | Preflight (captures nothing): contract-vs-driver view coverage, script parse, build/app idle, binary freshness, tray tooling, exact final command lines. |
| `audit-evidence-set.ps1` | Post-run gate: one binary hash across product views and tray, provenance + observations, image hashes, labelled tall/min sizes, tray set. |
| `scroll.ps1`, `capture-scrolled.ps1` | Retained probe only: the WebView2 accessibility tree exposes no `ScrollPattern` here, so scrolling does not work. Use `capture-sized.ps1` instead; do not fake a scroll. |

## Private desktop regression

`private-desktop-smoke.ps1` tests the shipped close handler and real WebView2/native bridge
while an actual local model loads. It creates an inactive Windows desktop and a fresh profile
under `%LOCALAPPDATA%/Temp` with dedicated shortcuts. It never switches desktops, captures the user's
selection, sends physical input, or accesses the clipboard. Isolation failure stops the test;
there is no fallback to the user's desktop. Only the test-owned Stet process is stopped.

After building the complete workspace, run:

```powershell
./tools/verify/private-desktop-smoke.ps1 `
  -Executable ./target/debug/stet-v2-desktop.exe `
  -Server <existing-llama.exe> -Model <existing-model.gguf> `
  -PlaywrightModule <absolute-path-to-playwright-core/index.mjs>
```

The test uses Node 22+ and an existing Playwright installation, starts CDP on fixed port 9403,
checks the native load reaches Ready, then reads the real window visibility from its private
desktop. An occupied port is an error. The fresh synthetic profile is retained as evidence.
The smoke also tests the X after a native, nonactivating reveal, as used for a capture
failure. Use `-StatusOnly -Executable <path>` to run that regression through Windows UI
Automation without a model or CDP. These checks cover window lifecycle.

Use `-ModelRecovery` with `-Executable`, `-Server`, and `-Model` to test model controls
through Windows UI Automation on the same private desktop. This mode verifies that
Load is disabled while Ready, the app records an owned server exit, and Load brings
up a fresh process after the failure. It terminates only the backend it verifies as
a child of the private test instance. The mode needs no browser debugger or clipboard.

Real model correction checks are separate:

```powershell
cargo run -p stet-v2-engine --example correction-regression --locked -- `
  <existing-llama.exe> <existing-model.gguf> .runtime/regression/<new-run-directory>
```

This exits nonzero for any wrong or refused answer in nine exact synthetic cases. It checks
actual spelling/grammar output, unchanged correct text, the spelling-only boundary, source
instructions treated as data, and protected code/URL bytes. A response that merely changes
the input does not pass. These are narrow regression fixtures, not general quality clearance.
The gate loads its own model and changes no selected model or user profile.

## Prerequisites

- Windows, signed-in interactive desktop session (refused otherwise).
- `cargo`/`rustc` on PATH for the default build step; WebView2 runtime.
- PowerShell 7 (`pwsh`) for the harness; Windows PowerShell 5.1 is available for
  the UIA/MSAA helpers.
- Run from the workspace root.

## Quick start (final evidence pass)

The Lead owns the final release build. The harness captures that binary; it does
not rebuild it in the final pass.

```powershell
# 0. Lead builds the release binary once (not done by this harness)
cargo build --release -p stet-v2-desktop --locked

# 1. preflight, captures nothing: coverage, scripts, idle build, exact commands
pwsh -NoProfile -File tools/verify/check-capture-readiness.ps1

# 2. product-view set on that binary (no rebuild)
pwsh -NoProfile -File tools/verify/capture-all.ps1 -SkipBuild

# 3. native tray-menu set on the SAME binary (opens the real popup menu)
pwsh -NoProfile -File tools/verify/tray-capture.ps1

# 4. inspect every PNG, record what it shows, then annotate
pwsh -NoProfile -File tools/verify/annotate-manifest.ps1 -ObservedFile .runtime/verify/observed.json

# 5. gate: one hash, provenance, image hashes, labelled sizes, tray set
pwsh -NoProfile -File tools/verify/audit-evidence-set.ps1 -RequireTray
```

`capture-all.ps1` without `-SkipBuild` builds first (use it only if this lane
owns the build). Tall heights used by the driver (outer pixels,
verification-only): Writing 776x2200, Models 776x2600, Settings-About and About
776x2200; minimum size is 636x519 outer for a 620x480 client. `observed.json`
maps an image base name to {"view_observed": "<what the image shows>", "note":
"<optional>"}; annotate refuses a mixed-binary set or an entry without an
observation.

## One-binary rule

Every capture records the launching exe's sha256 per view (`exe_sha256`). The
manifest's `capture_set` reports a single hash or `MIXED`, and
`annotate-manifest.ps1` refuses a mixed set. The tray set records the same hash;
`audit-evidence-set.ps1` fails when the product-view set and the tray set were
captured from different binaries. If the tree is rebuilt mid-run, discard and
recapture; never mix binaries in one inventory.

## Per-view record

Each manifest entry carries: `view_requested`, `view_observed` (added from
direct image inspection), `status`, `png`, `bytes`, `sha256`,
`width`/`height`, `capture_size` (`frozen` or `tall-window
(verification-only)` or `minimum-size (verification-only)`),
`frozen_size_capture`, `data_root`, `data_root_proven`, `exe_sha256`, and
`automation` when an interaction fallback was used. A `tall-window` or
`-min` image is never the shipped-layout claim.

Each tray record (`.runtime/verify/tray/tray-menu.json`) carries:
`status`, `reason`, `capture_set` (exe, sha256, single_binary,
data_root, data_root_proven, view_requested), `icon` (route, element name/rect,
in_overflow, chevron rect), `menu` (hwnd, class `#32768`, owner pid,
rectangle, `opened_by`), `menu_items` (label, enabled, checked, submenu,
separator, rect - read from the live native menu), `submenus` (label, status,
image, items), `images` (kind, path, bytes, sha256, width/height,
distinct_colors), `attempts` (every step that was tried), `cursor`
(before/restored), `flyout` (opened_by_script/closed), `inventory`
(binary/source literal scan), and `host_tests` (names read from tray.rs, not
executed). `tray-menu.md` is the human note next to the images.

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

- `.runtime/verify/data/seeded/` - three synthetic history records, history consent ON.
- `.runtime/verify/data/seeded-welcome/` - `show_welcome=true`, history consent ON.
- `.runtime/verify/data/seeded-welcome-fresh/` - `show_welcome=true`, history consent OFF (fresh-profile Welcome/History evidence).
- `.runtime/verify/data/tray/` - dedicated root for the tray capture (never the owner profile).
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

## Native tray-menu evidence (separate command, uses desktop input)

Command:

```powershell
pwsh -NoProfile -File tools/verify/tray-capture.ps1
pwsh -NoProfile -File tools/verify/tray-capture.ps1 -Label owner-observed
pwsh -NoProfile -File tools/verify/tray-capture.ps1 -NoSubmenus
```

What it does, in order:

1. Refuses to run while a stet-v2-desktop instance or a cargo/rustc build is
   active (it will not launch an app under a binary that may be rebuilt).
2. Moves any previous tray files into `.runtime/verify/archive/09-pre-tray-<stamp>/`
   (never deletes), pins the binary sha256, and runs `tray-inventory.ps1`.
3. Launches the app through `launch.ps1` with `STET_VERIFY=1`, a dedicated
   `STET_DATA_ROOT` under `.runtime/verify/data/tray` and
   `STET_VERIFY_VIEW=review`.
4. `tray-menu-capture.ps1` locates the notification icon: a direct taskbar UIA
   button first, otherwise the Windows 11 overflow flyout (left-click
   "Show Hidden Icons", then read the flyout's UIA tree for the "Stet V2" button).
   It then right-clicks the icon with one synthesized mouse right-click, waits for
   the app-owned native popup (class `#32768`, same pid), screen-captures the
   popup rectangle with `CopyFromScreen`, reads the item labels/states through
   MSAA (`IAccessible`), hovers first-level submenu rows to capture the
   parent+submenu union, dismisses every menu with a posted
   `WM_KEYDOWN/WM_KEYUP VK_ESCAPE` to the menu window, closes the overflow flyout
   if it opened it, and restores the saved cursor position. If the physical click
   does not open the menu, it falls back to posting the shell's own tray callback
   message (`WM_USER_TRAYICON`/`WM_RBUTTONUP`) to the app's hidden tray window and
   records that fallback.
5. Quits the app with `WM_CLOSE` to its main window and verifies the process
   exited (a kill of the launched pid is recorded as a fallback, never silent).
6. Re-pins the exe hash and writes `tray-menu.json` + `tray-menu.md` next to the
   PNGs. If the hash changed during the capture the set is marked stale and the
   command exits 1.

Input disclosure: this is the only harness path that moves the cursor or clicks.
It sends one right-click on the Stet notification icon and, only when the icon is
hidden, one left-click on the taskbar overflow chevron. It sends no global
keystrokes (Escape is posted to the menu window). It captures only the menu,
submenu union and overflow-flyout rectangles - never the whole screen. The
`tray-overflow-flyout.png` supporting image shows Windows system tray UI (other
hidden icons included); it is not application content.

Outputs (default `.runtime/verify/tray/`): `tray-menu.png`,
`tray-submenu-<label>.png` (one per first-level submenu), optional
`tray-overflow-flyout.png`, `tray-menu.json`, `tray-menu.md`,
`binary-inventory.json`, `.launch.json`, `tray-menu-helper.json` and the
helper's raw result. Rerunning archives the previous set; it never deletes it.

Failure mode (honest, no fake image): when the icon cannot be located, the menu
does not open, the bitmap is uniform/blank, or a menu cannot be closed, no image
is recorded. `tray-menu.json` gets `status: not_captured`, the reason, and the
full attempt log; `tray-menu.md` states "not captured - reason" and lists the
exact owner step (find Stet V2 in the overflow, drag it onto the taskbar, re-run).
The command exits 1.

Structural evidence: MSAA exposes the live labels, enabled/checked state and
submenu presence, but not the native menu command ids or the action each id runs.
Those live in host unit tests - `cargo test -p stet-desktop tray::` - and the
current test names are recorded in the tray note (they are read from
`crates/stet-desktop/src/tray.rs`, not executed by this script). The no-UI
`tray-inventory.ps1` check additionally proves which label/id string literals
the release binary actually contains and compares them with the current source
declarations: useful evidence that the binary really was rebuilt after the tray
menu changed. A label the source declares but the binary lacks means a stale binary.

Limits: only first-level submenus are opened (a nested submenu such as recent
model files is not expanded); the popup is native Windows UI, so native rendering
and focus behaviour remain owner-observed (OWNER-VERIFICATION.md section 14,
OV-TRAY-01..11); the visible state depends on the verification data root used.

Tooling self-test: `.runtime/verify/tray-selftest/` holds captures made while
this command was being built and tested on a pre-final binary (labelled
"tooling self-test - pre-final binary (NOT tray evidence)"). They prove the
pipeline, not the shipped tray menu. The final set belongs in
`.runtime/verify/tray/` and is the only one to cite.

## Capture method and limits

- Product views: `PrintWindow(hwnd, hdc, PW_RENDERFULLCONTENT)` into a 32-bit
  bitmap, saved as PNG. This is required for WebView2 content and captures the
  window even when it is not in front, so the harness never steals focus.
- The tray menu is a separate native popup window, not part of the main window:
  `tray-capture.ps1` captures it by screen rectangle (`CopyFromScreen`), which
  is why that command needs the interactive desktop and the input disclosure above.
- `GetWindowRect` includes the DWM frame, so frozen-size images are typically
  776x599 for the 760x560 client.
- The main window is located by enumerating the process's own top-level windows
  and preferring a visible `Tauri Window` with a title and a size above 100x100.
  `Process.MainWindowHandle` is a race here (a visible 16x16 tao helper window can
  appear first); a wrong window would make a 16x16 "capture" look like evidence,
  so it is never trusted for the app.
- A failed `PrintWindow` or empty rectangle is an error: no blank/placeholder
  image is ever recorded as evidence. Tray captures additionally refuse a bitmap
  with fewer than 8 sampled colours.
- Transient states may or may not be caught; the harness waits a fixed settle time.
- Only the pid the harness started is stopped, and only after its process name is
  verified as `stet-v2-desktop`. Every script stops it in a `finally` path.
- No network, no clipboard writes. `SendInput` exists only in
  `tray-menu-capture.ps1` for the tray right-click/chevron click described above.

## Readiness and audit gates

`check-capture-readiness.ps1` (preflight, captures nothing) checks: interactive
desktop; release binary present with its hash, size and last-write, and whether it
predates the newest `crates/stet-desktop` source file; no app or build already
running; every `tools/verify/*.ps1` parses; the accepted section-15 view ids
(parsed from `crates/stet-desktop/UI-CONTRACT.md`) are all requested by
`capture-all.ps1`; the required capture families exist (frozen views, welcome,
fresh profile, history detail, tall, minimum-size Review, about/settings-about
tall); tray tooling present and current; seeded roots; archive directory. It
prints the exact final command lines and writes
`.runtime/verify/readiness-<stamp>.json`. Exit 1 on a blocker; warnings exit 0.

`audit-evidence-set.ps1` (post-run gate, records nothing) checks: the manifest
exists and is one binary hash; every captured entry carries
`view_observed` + `data_root` + `data_root_proven` + `exe_sha256` equal to
the set hash; every PNG still matches its recorded sha256 and size; every
contracted view is present; frozen Review exists; minimum-size Review and at least
three tall-window captures exist and remain labelled verification-only; the tray
set is captured from the same hash, its images match, its note and method exist,
and its live menu structure is present. `-RequireTray` is for the final handoff.
Exit 1 on any FAIL; report in `.runtime/verify/audit-<stamp>.json`.

## Interaction fallback (approved for product views)

`capture-detail.ps1` uses UIA `Invoke`/`SelectionItem` on one element inside the
launched window (for example a history record) and labels the entry
`automation` with the activated element name. This is not `SendInput` and it
cannot touch another application's window. A populated Chat cannot be evidenced
this way: chat needs a loaded model and the host has no synthetic-message seed,
so populated Chat stays unevidenced and is listed for the owner.

Review correction, 2026-10-18: `audit-evidence-set.ps1` requires literal boolean
`data_root_proven: true` and valid recorded image SHA-256/size. A false proof or
missing integrity fields now fail. Run `pwsh -NoProfile -File
tools/verify/test-evidence-guards.ps1` for offline regressions. They inspect only
synthetic metadata and do not count as screenshots or product acceptance.
`check-hook.ps1` also overrides `LOCALAPPDATA` for its negative child, proving
fallback inside a fresh synthetic profile without opening the owner's profile.

The small-model development screen accepts an optional sampler and device:

```powershell
cargo +1.98.1-x86_64-pc-windows-msvc run --release --locked -p stet-v2-engine --example small-model-screen --features stet-v2-core/evaluation -- <server> <model> fixtures/small-model-probe-2026-10-20 <new-evidence-dir> 0.1,50,0.95,0.05 cuda
```

Without a device argument it retains CPU behavior. A development fixture may add
`custom_body`, `override_body` or `additional` to a case to exercise the corresponding
public instruction route. Existing evidence is never reused. These screens are
synthetic observations and do not complete the owner's semantic or native acceptance.
