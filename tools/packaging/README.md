# Stet V2 packaging and release steps

This folder holds the release path for the **per-user Windows install**. It produces a
versioned install tree, an update archive, and - when Inno Setup is present - an
installer. It signs nothing, runs nothing, downloads nothing and deletes nothing.

| File | Purpose |
|---|---|
| `stet-v2.iss` | Inno Setup 6 script: per-user install into `%LOCALAPPDATA%\Programs\StetV2\versions\<version>\`, writes the `current` pointer, never touches profile data |
| `build-installer.ps1` | Guards, release build, staged payload, update manifest + archive, ISCC invocation when available |
| `new-update-archive.ps1` | Writes the payload manifest with `stet-v2-update manifest`, verifies it, and archives the payload |
| `test-packaging-guards.ps1` | Black-box tests for the guards: version-directory overwrite refusal, profile-write refusal, verify-only writes nothing |

## Install layout the installer produces

text
%LOCALAPPDATA%\Programs\StetV2\
  current                                     "stet-update-pointer 1" + version line
  versions\<version>\stet-v2-desktop.exe       host (Tauri 2 shell)
  versions\<version>\stet-v2-uia.exe           UIA helper - required beside the host
  versions\<version>\stet-v2-clipboard.exe     clipboard helper
  versions\<version>\stet-v2-update.exe        updater CLI used by the owner checklist
  versions\<version>\stet-update-manifest.txt  payload manifest written at packaging time
  staging\                                    updater staging area


Profile and model data live at `%LOCALAPPDATA%\Stet\V2` and are **never** written,
moved or removed by the installer, by the build script or by the uninstaller. The
uninstaller removes only the files it installed, plus `current` when it names the
version being uninstalled. A previous version directory is never overwritten or deleted;
that is what makes rollback keep working.

## Status in this environment (measured, not assumed)

- **Unsigned.** No Authenticode signature exists and `build-installer.ps1` performs no
  signing and no signature verification. Every hash it prints is integrity evidence.
  Do not label SHA-256 sums "signed".
- **Inno Setup is not installed here.** `ISCC.exe` is absent, so no installer can be
  built on this machine. `build-installer.ps1` says so explicitly and exits with code 2
  after validating everything else. It never produces a placeholder setup file.
- **The Inno script has not been compiled here.** `ISCC.exe` was never available, so
  `stet-v2.iss` is lint-checked (install contract, versioned directory, pointer format,
  no profile writes) but not compiler-checked. The first ISCC run is the compile gate:
  fix any compiler diagnostic it prints before signing or publishing anything.
- **Installer qualification remains open.** `ISCC.exe` is
  absent (bullet above), so no setup file exists yet, and no clean-machine or signing run
  has happened. Everything else passes: `build-installer.ps1 -VerifyOnly` reports
  `[ok] payload binaries embed no build-machine or development data path`, because the
  desktop chooses its data root at runtime (release builds use `%LOCALAPPDATA%\Stet\V2`;
  debug builds find the workspace `.runtime` from the running executable) and
  `tauri.conf.json` no longer pins an absolute WebView folder. `-AllowDevelopmentBuild`
  remains as an explicit escape hatch for a payload that would embed a developer path; a
  passing build does not need it, and such a setup must never be published.
- **The installer now checks the destination at install time.** It refuses a reused
  version directory, an unreadable pointer and an equal/older candidate, then publishes
  `current` through a sibling and atomic Windows replacement. Start-menu and postinstall
  launch call `stet-v2-update launch <install-root>`, which resolves `current` so update
  and rollback change the launched host. These Inno changes still need compilation and
  a disposable install/interruption rehearsal; script lint does not prove them.
- **No clean-machine evidence exists.** Nothing in this folder has been run on a clean
  Windows 10/11 x64 machine; that is the owner's step below.

## Prerequisites

- Windows 10/11 x64.
- Rust toolchain from the repository root (`cargo --version` works).
- Optional: Inno Setup 6.3 or newer, only when an installer is wanted (the script uses
  the `ArchitecturesAllowed=x64compatible` identifiers, added in 6.3). It is a normal per-user tool;
  installing it is an owner action because it downloads from the network:
  `winget install --id JRSoftware.InnoSetup --source winget`.
- No administrator rights are needed for anything in this folder.

## Commands

Run from the repository root.

powershell
# 1. Check everything this machine can check. Writes nothing, builds nothing.
pwsh -File tools/packaging/build-installer.ps1 -VerifyOnly

# 2. Run the guard tests (version-directory overwrite, profile writes, verify-only is read-only).
pwsh -File tools/packaging/test-packaging-guards.ps1

# 3. Build the release artifacts, the staged payload and the update archive.
pwsh -File tools/packaging/build-installer.ps1 -Version 0.1.0

# 4. Same, but reuse the existing target\release binaries.
pwsh -File tools/packaging/build-installer.ps1 -Version 0.1.0 -SkipBuild


Outputs default to `target\packaging\` (gitignored): `stage-<version>\payload\`,
`stage-<version>\stet-v2-<version>.zip` and, when ISCC exists,
`stage-<version>\stet-v2-<version>-x64-unsigned.exe`.

Exit codes: `0` every check passed (a setup file exists only in build mode with ISCC
present); `2` checks ran but an open finding or missing tool stopped the build, and
nothing was faked; `1` invalid input, failed guard or failed build step.

The script refuses to:
- package a version whose directory already exists in the install root
  (`%LOCALAPPDATA%\Programs\StetV2\versions\<version>`) or reuse an existing stage folder;
- run when `tauri.conf.json` and the workspace `Cargo.toml` disagree about the version;
- accept an `stet-v2.iss` that writes under `%LOCALAPPDATA%\Stet`, uses roaming or
  machine-wide data paths, or has an `[UninstallDelete]` section;
- finish when the profile folder fingerprint changed during the build.

Guard tests pass a synthetic `-ProfileRoot` under their scratch directory and never
inspect a personal profile. The build script accepts that same optional parameter for
other disposable packaging checks.

## Update and rollback (the mechanics the installer layout relies on)

The layout is the same one `crates/stet-update` implements and tests. On a machine with a
version installed:

powershell
$root = Join-Path $env:LOCALAPPDATA "Programs\StetV2"

# A staged update: verifies the archive (hashes, sizes, no traversal/symlink/bomb entries)
# and moves the current pointer only after verification. A previous version stays on disk.
& "$root\versions\0.1.0\stet-v2-update.exe" install $root .\stet-v2-0.2.0.zip 0.2.0 --development-unsigned

# What is installed now, and the honest signing status.
& "$root\versions\0.2.0\stet-v2-update.exe" status $root

# Return to the newest older installed version; both directories stay on disk.
& "$root\versions\0.2.0\stet-v2-update.exe" rollback $root

# Launch whichever version current now selects (the Start-menu shortcut does this).
& "$root\versions\0.1.0\stet-v2-update.exe" launch $root

# After an interrupted update: report leftovers. Nothing is deleted.
& "$root\versions\0.1.0\stet-v2-update.exe" recover $root


`--development-unsigned` is required today because the archive is unsigned and the
release policy refuses unsigned payloads by default. A real release installer must ship a
signed payload; the flag is not a release path.

## Owner step 1 - build and sign the release

1. `pwsh -File tools/packaging/build-installer.ps1 -VerifyOnly` - every check must print
   `[ok]`, and the only `[blocked]` line may be the missing `ISCC.exe`. Any other finding
   (for example a build-machine path inside a binary) must be fixed before packaging; do
   not pass `-AllowDevelopmentBuild` for a release build.
2. Install Inno Setup 6 (`winget install --id JRSoftware.InnoSetup --source winget`).
3. `pwsh -File tools/packaging/build-installer.ps1 -Version <version>`
   Expect: `[ok]` lines for every guard, staged payload lines for the four binaries, the
   update archive hash, then `installer: ...` with size and SHA-256.
4. Sign the artifacts **outside** this build (no signature material exists in the repo):
   `signtool sign /fd SHA256 /tr <timestamp-url> /td SHA256 /a <setup file>` and the same
   for each installed executable that ships. Record the signing identity, timestamp
   authority and the resulting SHA-256 values. Never call an unsigned build "signed".
5. Keep the produced SHA-256 values with the release; re-run `-VerifyOnly` and confirm the
   payload digest of the staged version still matches.

## Owner step 2 - clean-machine verification (Windows 10/11 x64)

Do this on a clean Windows 10/11 x64 machine or VM with **no** Stet, no Rust toolchain and
no V1 installed. Paste the observations into the release record.

| # | Surface | Exact steps | Expected observation that means pass |
|---|---|---|---|
| 1 | Clean install | Run the signed `stet-v2-<version>-x64-unsigned.exe` as a normal user, accept the default location | Completes without an elevation prompt; `%LOCALAPPDATA%\Programs\StetV2\current` exists and its second line is `version <version>`; `versions\<version>\` holds the host and both helpers; Start-menu entry `Stet V2` exists |
| 2 | First launch | Start Stet V2 from the Start menu | The window opens titled with the product name; no crash; the app reads and writes data under `%LOCALAPPDATA%\Stet\V2`, not a path on the build machine |
| 3 | Profile untouched by install | Before install, note whether `%LOCALAPPDATA%\Stet\V2` exists; after install, compare | The installer neither creates nor changes `%LOCALAPPDATA%\Stet\V2` |
| 4 | Update keeps the old version | With version A installed, run `stet-v2-update.exe install <root> stet-v2-B.zip B --development-unsigned` from the installed A folder | `current` names B; `versions\A` is still present with its files; `status` lists both |
| 5 | Rollback | `stet-v2-update.exe rollback <root>` | `current` names A again; `versions\B` is still on disk; the app starts from A |
| 6 | Interrupted update | Start an install, then kill the process between staging and switch (or point the archive at a truncated file) | `current` still names the old version; `recover <root>` reports the leftover staging folder; nothing is deleted |
| 7 | Uninstall leaves user data | Uninstall Stet V2 from Settings > Apps | The installed binaries are removed, `%LOCALAPPDATA%\Stet\V2` (profiles, settings, models) is untouched, and no `current` pointer is left pointing at a removed version |
| 8 | Downgrade refusal | Try installing an older archive over a newer current version | Refused with a "not newer than the installed version" message; `current` unchanged |
| 9 | Signature | Right-click the setup, Properties, Digital Signatures, after signing | The publisher signature is present and valid. **An agent cannot verify this**; it needs the owner's certificate and a clean machine |
| 10 | Windows 10 and 11 | Repeat 1-8 on both Windows 10 and Windows 11 x64 | Same observations on both; record the OS builds. **An agent cannot run this** |

An agent can produce the artifacts, run the scoped tests and report the digests. Only the
owner can sign with the publisher certificate, run the clean-machine install/update/rollback
rehearsal, and confirm the above observations on real Windows 10 and 11 hardware.

## Owner step 3 - cutover (NOT authorized by this card)

Cutover, startup registration and any V1 removal are separate authorizations after
review. When they are authorized, the safe order is:

1. Keep V1 installed and its profile beside its own runtime root. Do not rename, move or
   edit anything under the V1 install or support folder.
2. Install V2 per-user (owner step 2) and import a profile only through the in-app
   read-only import, after previewing it. V2 data stays under `%LOCALAPPDATA%\Stet\V2`.
3. Run both apps side by side long enough to finish the checklist, including one update
   and one rollback on the machine that will keep V2.
4. Only after the checklist passes, switch the Windows startup registration to V2. The
   installer deliberately does not touch startup registration: no Run key, no Startup
   shortcut, no scheduled task.
5. V1 removal is a separate, explicitly authorized, Recycle-Bin-only operation. Nothing
   in this folder removes V1 or its profile.

## What stays out of this folder on purpose

- No signing key, certificate, password or timestamp credential.
- No network access, no download step, no `winget` execution.
- No startup registration, no service, no scheduled task, no machine-wide install.
- No V1 removal and no cutover: publishing, cutover and startup ownership changes are
  separately authorized after review.
- No deletion of a previous version directory, of a staging folder or of profile data.
