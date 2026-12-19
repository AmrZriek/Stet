# Stet 2.0.0 release record

Date: 2026-12-19, Asia/Dubai. Source: commit
`95044fc51e4d3abaf2db8518cb19394b0ffb9601` on `main` (the merge commit that
reconciled the V2 tree with the legacy `origin/main` history). The source tree was
clean when the release binaries were built and staged.

Tag: `v2.0.0`. Distribution artifacts are **unsigned**. Authenticode signing,
a clean-machine install/update/rollback run, and a private native smoke against the
new build remain owner steps.

## What changed in this pass

- Full workspace review and verification; all Rust, web, evaluation, and packaging
  gates below passed.
- OSD redesigned to match the app chrome: the real `stet-lockup.svg` wordmark,
  regular-weight Segoe UI, a flat 7 px square status lamp, no left-edge accent
  stripe, no glassy gradient, no halo/glow, and a content-hugging card instead of a
  fixed-width panel. The card measured 263.14 px inside a 298.7 px logical window
  for "Corrected text copied."; headless screenshots are
  `.runtime/osd-review-2026-12-19-success.png` and
  `.runtime/osd-review-2026-12-19-loading.png`.
- README media refreshed with the current "Stet" branding: the illustrative
  before/after artwork no longer says "Stet 2", the page links the 37-second dark
  product film and its cream editorial cut, and every screenshot used is free of
  the blue automation cursor. Native captures from the current build are still
  missing; the existing clean captures predate some shortcut/template labels.
- Windows test fixtures now normalize `CARGO_TARGET_TMPDIR` separators before
  calling `cmd /c mklink` or writing a mount-point reparse buffer. This is test-only
  portability; product code is unchanged.

## Verification

| Gate | Result |
|---|---|
| `cargo fmt --all -- --check` | clean |
| `cargo clippy --workspace --all-targets --locked --target-dir .runtime/candidate-target -- -D warnings` | clean |
| `cargo test --workspace --locked --target-dir .runtime/candidate-target --no-fail-fast` | 1,238 passed, 0 failed, 20 ignored across 57 suites |
| `node crates/stet-desktop/web/tests/run.mjs` | 290 passed, 0 failed |
| `py -3 -B -m unittest discover -s tools/evaluation/tests` | 52 passed |
| `pwsh tools/packaging/test-packaging-guards.ps1` | 9 passed, 0 failed |
| `pwsh tools/packaging/build-installer.ps1 -Version 2.0.0` | payload, update archive, and unsigned setup built |

The private native desktop smoke was not run: the owner's live instance still holds
the GPU (PID 28156 desktop, PID 27472 UIA, PID 13912 llama; 5,545 / 6,144 MiB used
at staging time), and the live app was deliberately left untouched.

## Release artifacts

Installer (unsigned):

| Item | Value |
|---|---|
| File | `stet-v2-2.0.0-x64-unsigned.exe` |
| Bytes | 6,005,783 |
| SHA-256 | `794b8f20803fa0838d25efc45415a00aecf56bbf361850b488828ae438146f84` |

Updater archive:

| Item | Value |
|---|---|
| File | `stet-v2-2.0.0.zip` |
| Bytes | 6,937,618 |
| SHA-256 | `d27d2c2a1f049c2cb1d5eddbaf3cabac987e770c76dcde015f7dad2548b2c7e7` |

Staged local build:

| Item | Value |
|---|---|
| Build | `build-95044fc-20261219T101455` |
| Desktop | 17,627,648 bytes, SHA-256 `86bbd518ac206b08afb1b8ad927a9c27e30604a637d9b9ccb2f45cb5b726edb9` |
| UIA helper | 357,888 bytes, SHA-256 `576723a72bd3268e0b11c244abd00a35777390d08b15535259802ecfef0495db` |
| Clipboard helper | 309,248 bytes, SHA-256 `877c02bea3e63652ad5ebe6ba7af09950ae4eec254f04a13166a31db4a582771` |
| Update helper | 621,056 bytes, SHA-256 `ba53745b4e097a6abf8da6492a8cd49c4f001c55169050e1a86a53c1a387f210` |

Packaging notices: 319 packages, 11 supplemental bindings, no blockers. The payload
contains the GPL-3.0 text and third-party notices; the update manifest and archive
were verified by the packaging script.

## Still open

- Authenticode signing for public downloads; SmartScreen will warn on this setup.
- A clean Windows 10/11 x64 install, update, rollback, and uninstall rehearsal.
- A private native smoke and real-editor pass against this exact build once the
  owner's live instance is stopped.
- Fresh native screenshots and promo footage from the current build, without the
  blue automation cursor, for the README and marketing pages.
