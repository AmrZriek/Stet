# Stet V2 0.1.1 - lifecycle controls and a local unsigned preview installer

Date: 2026-10-28, Asia/Dubai.

## Decision

The public version stays in the `0.1.x` line. V2 has not been published, so a `2.0.x`
number would claim a release that does not exist. `0.1.0` already has a recorded
installer identity, and the packaging script refuses to reuse a version directory, so
this build is `0.1.1`.

The installer toolchain accepts only dotted numeric versions
(`^\d+(\.\d+){0,3}$`) because Inno Setup's version resource is numeric. The `preview`
label therefore lives in the release title and these notes, not in the binary version.

## What changed

- Correction model lifecycle: "Load the model" at startup (default) or "Wait for my
  first shortcut"; a keep-loaded choice with an idle-release period (default 300 s).
- Chat is always lazy. A separate chat has its own clock and controls; inherited chat
  shares the correction process and clock. `chat.modelState` reports the real backend.
- `STET_VERIFY=1` suppresses startup autoload, so verification runs do not touch the
  owner profile or start a model.
- The v1 cover and 37-second promo were adapted to the V2 language and committed under
  `assets/adapted/`.

## Build identity

| Item | Value |
|---|---|
| Workspace / Tauri version | `0.1.1` (`VersionInfoVersion 0.1.1.0`) |
| Source commit | `c7fea05` (version bump) on top of `37cc052` (marketing assets) and `514f9b3` (lifecycle controls) |
| Release build | `cargo build --release --workspace --locked` into `target/release` |
| Installer compiler | Inno Setup 6.7.3 |
| Signing | **Not signed** (`Get-AuthenticodeSignature`: `NotSigned`) |

The inherited `crates/stet-core/prompts/base-v1-full.txt` remains a CRLF working copy
(SHA-256 `345dff30fdf1f22f31b1045e1eb7111e8a9f03bf44ffd2a7e6d9de46468d90a9`), uncommitted
and unchanged. HEAD stores the same text with LF. The release build embeds the working
copy, so it is a dirty-tree artifact; `MANIFEST.json` records the path. All workspace
tests pass with this prompt.

## Artifacts

| Artifact | Bytes | SHA-256 |
|---|---:|---|
| `stet-v2-0.1.1-x64-unsigned.exe` | 5,747,149 | `8541ca294bc8450987f91878b4d513d17750fd1b72d659359b3f0787064715aa` |
| `stet-v2-0.1.1.zip` (updater payload) | 6,391,688 | `0f0995212d4d02f9414e978afc99697576c4cb0b41fd66107d86ed831540ef1a` |

Payload digest: `0f7d1e5cc2e174429fd96cc1a11a0d6d2d51fafe0ce70d45924f87c33e814e34`.

Payload executables:

| File | Bytes | SHA-256 |
|---|---:|---|
| `stet-v2-desktop.exe` | 16,062,976 | `5102270d1d67d1bc118dcc411580d8cb8e911877c4bf0ec807a1e6c1129cbe79` |
| `stet-v2-uia.exe` | 344,576 | `70cb378e64565342aabde35fec0382fa0d8017836da6ecc31164ebf40a5d6007` |
| `stet-v2-clipboard.exe` | 307,200 | `3e2e4fcbd4ca3300c16e0b6fcb925733e17ef85c0b46eda3ba9468e6cee96256` |
| `stet-v2-update.exe` | 619,008 | `5005bebd76dcfdf6cf25f752698aee459ac1c3494b84e9b94e51b5a1a63c99ea` |

The setup and archive are copied to `dist/release-0.1.1/` with `SHA256SUMS.txt` and
`RELEASE-NOTES.md`; that folder is git-ignored and this record is the tracked identity.
The same `target/release` executables are published as the current immutable dist build;
`dist/current.json` names it. The dist desktop digest is the same `5102270d...` payload
digest because both come from one target directory.

The setup installs per-user into
`%LOCALAPPDATA%/Programs/StetV2/versions/0.1.1` and never writes
`%LOCALAPPDATA%/Stet/V2`. No model or backend binary is bundled beyond the four
executables and the license tree.

## Verification

- `tools/packaging/build-installer.ps1 -Version 0.1.1` exited 0. Every guard passed:
  no version-directory collision, no stage reuse, install-contract lint, dependency
  notices (323 packages, 11 supplemental, no blockers), GPL-3.0 text, unchanged profile
  fingerprint, no build-machine path in the payload, and Inno Setup 6.7.3 compiled the
  setup.
- The full `cargo test --workspace --locked` suite passed on the same code before the
  version-only bump. The 0.1.1 tree reran the frozen prompt-body tests (10/10) and the
  desktop library tests (105/105). Frontend: 235/235.
- Verification-profile smoke test: launched the 0.1.1 desktop with `STET_VERIFY=1` and a
  scratch data root; `build_identity` reported `5102270d...`, `process_started`
  completed, and the config carried the new lifecycle defaults (correction
  `autoload=true`, `keep_loaded=true`, `idle_seconds=300`; chat `keep_loaded=false`,
  `idle_seconds=60`). Only the verification PID was stopped; the owner's
  `llama-server` was untouched.

## What is still missing before this is published

- **No signature.** Windows SmartScreen will warn. `signtool` with the owner's
  certificate, then `-VerifyOnly` again and a fresh digest, is an owner step.
- **No clean-machine run.** Install, update, rollback and uninstall on a Windows 10/11
  x64 machine without a toolchain are still open; the checklist is
  `tools/packaging/README.md`.
- **No publication authorization.** Nothing was tagged, pushed or uploaded. An unsigned
  setup is not a release.

## Limits

- The installer was built and inspected on this machine only; it has never been
  installed here.
- The dirty prompt line-ending issue is a pre-existing repository defect, not part of
  this build. Fixing it requires either committing the CRLF bytes (the protected file)
  or changing the frozen-body expectation to the committed LF bytes.
- The marketing assets are visual deliverables; no external publication or licensing
  review beyond the recorded SFX attribution was performed.
