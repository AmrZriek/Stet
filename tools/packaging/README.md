# Stet packaging and release steps

This folder builds the per-user Windows installer and its staged-update archive.
The default path produces unsigned development artifacts. Pass `-Release` to
build with a pinned Ed25519 public key, sign the payload and installer, and
verify the signatures.

| File | Purpose |
|---|---|
| `stet-v2.iss` | Inno Setup 6 script: per-user install into `%LOCALAPPDATA%\Programs\StetV2\versions\<version>\`, writes the `current` pointer, never touches profile data, and reconciles only an exact owned startup entry on uninstall |
| `build-installer.ps1` | Guards, release build, staged payload, update manifest + archive, ISCC invocation when available |
| `new-update-archive.ps1` | Writes the payload manifest with `stet-v2-update manifest`, verifies it, and archives the payload |
| `write-dependency-notices.py` | Offline developer tool: deterministic dependency inventory and third-party notices, with reviewed upstream supplements |
| `license-supplements/` | Reviewed notice texts and the exact package/source/checksum bindings they supplement |
| `test-packaging-guards.ps1` | Black-box tests for the guards: version-directory overwrite refusal, profile-write refusal, verify-only writes nothing, notice fail-closed behavior, and a `-SkipBuild` packaging exercise |

## Standalone dependency inventory

Run `python tools/packaging/write-dependency-notices.py --workspace-root . --output <new-directory>`
to write `dependency-inventory.json` and `THIRD-PARTY-NOTICES.txt`. The output directory
must be new. Cargo runs offline with the lockfile and Windows target filter; no dependency
is installed or updated. Recorded metadata can be supplied with `--metadata-json`, and
`--check` computes the same report in memory with no output directory.

Exit 0 means the selected graph's text inventory completed, 1 means invalid input or a
command/write failure, and 2 means diagnostic output was written with explicit missing
license-text blockers. The inventory conservatively includes resolved normal/build
dependencies; it does not claim exact linked binary contents or legal approval.
Source display removes URL authentication and non-revision query data. A missing declared
workspace license remains unknown rather than being invented.

The current workspace scan reports 324 packages (10 workspace, 314 third-party), 11
reviewed supplemental bindings and zero missing-text blockers. `plist`'s package-local
`LICENCE` is preserved; selectors uses the explicitly typed author-referenced canonical
MPL exception. Neither diagnostic output nor passing tool tests clears distribution
legally.

## Install layout the installer produces

```text
%LOCALAPPDATA%\Programs\StetV2\
  current                                     "stet-update-pointer 1" + version line
  versions\<version>\stet-v2-desktop.exe       host (Tauri 2 shell)
  versions\<version>\stet-v2-uia.exe           UIA helper - required beside the host
  versions\<version>\stet-v2-clipboard.exe     clipboard helper
  versions\<version>\stet-v2-update.exe        updater CLI used by the owner checklist
  versions\<version>\stet-update-manifest.txt  payload manifest written at packaging time
  staging\                                    updater staging area
```

Profile and model data live at `%LOCALAPPDATA%\Stet\V2` and are **never** written,
moved or removed by the installer, by the build script or by the uninstaller. The
uninstaller removes only the files it installed, plus `current` when it names the
version being uninstalled. A previous version directory is never overwritten or deleted;
that is what makes rollback keep working.

### Startup entry on uninstall (exact behavior)

Install and upgrade never read or write startup. After pointer cleanup, the uninstaller
queries only `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\StetV2`; it never
enumerates other Run values and never touches V1's `Stet` value.

The value counts as owned only when the full string is exactly, using the product's
quoting (quotes plus doubled trailing backslashes):

```text
"<install-root>\versions\<uninstalled-version>\stet-v2-update.exe" launch "<install-root>" --start-in-tray
```

Any other value - a different version, another quote form, a non-string, or an absent
value - is left unchanged. For the exact owned value:

- If `current` (after cleanup) names a different version that is still installed with
  both `stet-v2-desktop.exe` and `stet-v2-update.exe` present, the value is rewritten to
  that version's updater with the same `launch "<root>" --start-in-tray` form. The
  enabled choice stays enabled.
- Otherwise the exact owned value is deleted. No other version's launcher is removed.

Immediately before the write/delete the value is re-read and must still equal the exact
owned string; a concurrent change seen at that read is preserved. These are not atomic
compare-and-swap registry operations: a writer between the final read and the
write/delete can still be overwritten or lost. Write/delete failures go through Inno's
`Log` (visible when uninstall logging is enabled) and are never described as success. A
retarget is read back and compared; a delete read-back can only show that the value is
no longer readable as a string, not that an absent value was proven. Silent uninstalls
show no dialog and, without logging, no failure text.

## Status in this environment (measured, not assumed)

- **Unsigned.** No Authenticode signature exists and `build-installer.ps1` performs no
  signing and no signature verification. Every hash it prints is integrity evidence.
  Do not label SHA-256 sums "signed".
- **Compiler installed with owner approval on 2026-10-19.** Inno Setup 6.7.3 is under
  `%LOCALAPPDATA%\Programs\Inno Setup 6`. The downloaded compiler installer had a valid
  Authenticode signature for Pyrsys B.V.; its SHA-256 was
  `9c73c3bae7ed48d44112a0f48e66742c00090bdb5bef71d9d3c056c66e97b732`.
- **Installer compilation passed on 2026-10-19.** `build-installer.ps1 -SkipBuild`
  compiled the current script, including startup reconciliation, without a compiler
  diagnostic. The latest unsigned setup packages integration build 03: 5,417,550 bytes,
  SHA-256 `9d7d5f5b26dcde7a04430729aa08f7e40799ffaa908e01cad3c1afbf397d44ac`.
  The earlier build-02 compile is retained in the review evidence. Later source changes
  require another build.
- **Installer compiled again on 2026-10-25.** `build-installer.ps1 -Version 0.1.0`
  packaged source `e1b506a` (backend pin `b11669`) into a 5,710,828-byte setup, SHA-256
  `424d983d20a7f7480a14e09c132421f9240921799a0a0facefea5fc0fe8ae14f`, and a
  6,341,680-byte update archive, SHA-256
  `58016ca6e92efcbd5797f84878463b377e0c2d1a7364bdd1975383c1196a6681`. It is unsigned and
  has had no product install or clean-machine run. See
  [the release record](../../docs/evidence/release-0.1.0-2026-10-25.md).
- **Uninstall startup reconciliation is not physically accepted here.** The product
  setup has not been executed, and no Stet startup registry value was written. The exact-value match, retarget,
  delete, foreign-value preservation and failure logging require a disposable install
  and uninstall with `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\StetV2`
  inspected before and after. Inno's `Log` is the only report surface, so a silent
  uninstall without logging reports no failure text.
- **Installer qualification remains open.** Compilation produced a setup file, but
  no product install, clean-machine or signing run has happened. The packaging build reports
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
  and rollback change the launched host. Install and upgrade never create or enable
  startup. These Inno changes still need a disposable
  install/interruption rehearsal; script lint does not prove them.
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

```powershell
# 1. Check everything this machine can check. Writes nothing, builds nothing.
pwsh -File tools/packaging/build-installer.ps1 -VerifyOnly

# 2. Run the guard tests (version-directory overwrite, profile writes, verify-only is read-only).
pwsh -File tools/packaging/test-packaging-guards.ps1

# 3. Build the release artifacts, the staged payload and the update archive.
#    (-Version defaults to the version in tauri.conf.json / Cargo.toml — currently 2.0.0;
#    pass it explicitly only to name the artefact set.)
pwsh -File tools/packaging/build-installer.ps1 -Version 2.0.0

# 4. Same, but reuse the existing target\release binaries.
pwsh -File tools/packaging/build-installer.ps1 -Version 2.0.0 -SkipBuild
```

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

## Dependency notices in the payload

`build-installer.ps1` runs `write-dependency-notices.py` twice in build mode:

1. `--check` before the release build/archive/setup. It resolves the actual
   workspace graph offline (`cargo metadata --offline --locked --filter-platform
   x86_64-pc-windows-msvc`), loads the reviewed supplement catalog, and computes
   the inventory in memory. The check writes nothing. Exit `2` (any blocker) or
   `1` (malformed input, missing tool, cargo failure) refuses the build before an
   archive or installer exists.
2. `--output <payload>\licenses` after the four binaries are staged but before
   `new-update-archive.ps1` hashes the payload. It creates:

   ```text
   payload\licenses\dependency-inventory.json
   payload\licenses\THIRD-PARTY-NOTICES.txt
   payload\licenses\GPL-3.0.txt
   ```

The build then reads the inventory back and refuses on schema mismatch, any
blocker, a Cargo.lock digest mismatch, a check/output hash mismatch, an empty
notices file, or a missing first-party GPL text. It verifies the updater manifest
lists all three license files with matching hashes/sizes and that the archive
contains them. The Inno Setup `[Files]` entry already uses `recursesubdirs`, so
the installer includes the same `licenses\` tree.

The root `LICENSE` carries the official GNU GPL-3.0 text (35,149 bytes, SHA-256
`3972dc9744f6499f0f9b2dbf76696f2ae7ad8af9b23dde66d6af86c9dfb36986`, fetched
from `https://www.gnu.org/licenses/gpl-3.0.txt` and verified before adding).
`build-installer.ps1` only reads and bundles it; it never fetches at build time.

Python is a developer build tool only, not a product runtime dependency. The
build uses `python` from `PATH` or an explicit `-PythonPath`; a missing
interpreter, script, or root license is a fail-closed packaging error. There is
no skip-notices switch and no network SBOM step. The inventory records resolved
normal/build coverage, reviewed supplement provenance and package-local text
origin; it is not a legal compatibility or distribution-approval claim.

`-VerifyOnly` runs the same read-only notice check and reports the result, but
writes no inventory, license, stage, archive or installer. A `-SkipBuild` build
reuses existing `target\release` binaries: it proves the packaging flow with
those binaries, not that they match current source.

## Update and rollback (the mechanics the installer layout relies on)

The layout is the same one `crates/stet-update` implements and tests. On a machine with a
version installed:

```powershell
$root = Join-Path $env:LOCALAPPDATA "Programs\StetV2"

# A staged update: verifies the archive (hashes, sizes, no traversal/symlink/bomb entries)
# and moves the current pointer only after verification. A previous version stays on disk.
& "$root\versions\1.5.0\stet-v2-update.exe" install $root .\stet-v2-2.0.0.zip 2.0.0 --development-unsigned

# What is installed now, and the honest signing status.
& "$root\versions\2.0.0\stet-v2-update.exe" status $root

# Development rehearsal only: return to the newest older unsigned version.
# Normal rollback omits this flag and requires release signature verification.
& "$root\versions\2.0.0\stet-v2-update.exe" rollback $root --development-unsigned

# Launch whichever version current now selects (the Start-menu shortcut does this).
& "$root\versions\1.5.0\stet-v2-update.exe" launch $root

# After an interrupted update: report leftovers. Nothing is deleted.
& "$root\versions\1.5.0\stet-v2-update.exe" recover $root
```

When `recover` prints `retained pointer partial: ...\current.new`, a pointer
publication was interrupted and left its exclusive staging entry behind. `current`
was not changed, every version folder is still on disk, and nothing was deleted.
Check that no updater is running, inspect that entry, then move it aside (keep it
for diagnosis) before retrying the update. `recover` only reports it; it never
opens, moves or deletes the entry, and it never selects a version from it.

`--development-unsigned` is required today because the archive is unsigned and the
release policy refuses unsigned payloads by default. A real release installer must ship a
signed payload; the flag is not a release path.

The source now verifies Ed25519 signatures over the domain-separated canonical payload
manifest using `ed25519-dalek` 2.2.0. Normal install and rollback use the trusted public key
pinned at compilation through `STET_UPDATE_PUBLIC_KEY_HEX`; a missing or malformed pin
refuses release verification. Nothing reads a trusted key from the payload. The exact
signing input and sidecar format are documented in `crates/stet-update/src/signature.rs`.
No production key is configured here. The latest build-03 setup includes this source.
Manifest signature verification binds the declared file hashes; Authenticode
signing of executables and setup remains a separate release requirement.

## Build and sign a release

Set `STET_UPDATE_PUBLIC_KEY_HEX` to the 64 lower-case hex digits of the trusted
Ed25519 public key before building. Keep the corresponding private PEM outside
the repository and payload. Prepare a PowerShell Authenticode signing script
that takes one executable path and returns a nonzero exit code on failure. The
script can use your certificate provider and timestamping policy.

```powershell
./tools/packaging/build-installer.ps1 -Release -VerifyOnly `
  -ManifestSigningKey <private-pem-path> -AuthenticodeSigner <signer-script-path>
./tools/packaging/build-installer.ps1 -Release `
  -ManifestSigningKey <private-pem-path> -AuthenticodeSigner <signer-script-path>
```

Use `-OpenSslPath` if OpenSSL is unavailable on PATH. Release mode builds the
desktop and updater against the supplied public key. It verifies Authenticode
on staged executables before hashing them, signs and verifies the canonical
payload manifest, and verifies Authenticode on the compiled installer. Sign
executables before manifest generation so the update hashes match the shipped
bytes. Use the same update public key for the initial installer and compatible
updates so rollback can verify both versions. Keep the resulting SHA-256 digests
with the artifacts and run the clean-machine checks below.

## Owner step 2 - clean-machine verification (Windows 10/11 x64)

Do this on a clean Windows 10/11 x64 machine or VM with **no** Stet, no Rust toolchain and
no V1 installed. Paste the observations into the release record.

| # | Surface | Exact steps | Expected observation that means pass |
|---|---|---|---|
| 1 | Clean install | Run the signed `stet-v2-<version>-x64-unsigned.exe` as a normal user, accept the default location | Completes without an elevation prompt; `%LOCALAPPDATA%\Programs\StetV2\current` exists and its second line is `version <version>`; `versions\<version>\` holds the host and both helpers; Start-menu entry `Stet` exists |
| 2 | First launch | Start Stet from the Start menu | The window opens titled with the product name; no crash; the app reads and writes data under `%LOCALAPPDATA%\Stet\V2`, not a path on the build machine |
| 3 | Profile untouched by install | Before install, note whether `%LOCALAPPDATA%\Stet\V2` exists; after install, compare | The installer neither creates nor changes `%LOCALAPPDATA%\Stet\V2` |
| 4 | Update keeps the old version | With version A installed, run `stet-v2-update.exe install <root> stet-v2-B.zip B --development-unsigned` from the installed A folder | `current` names B; `versions\A` is still present with its files; `status` lists both |
| 5 | Rollback | `stet-v2-update.exe rollback <root>` with a correctly pinned signed A; use `--development-unsigned` only for the explicitly unsigned development rehearsal | `current` names A again after verification; `versions\B` is still on disk; the app starts from A; forged/missing signatures refuse without moving `current` |
| 6 | Interrupted update | Start an install, then kill the process between staging and switch (or point the archive at a truncated file) | `current` still names the old version; `recover <root>` reports the leftover staging folder; nothing is deleted |
| 7 | Uninstall leaves user data | Uninstall Stet from Settings > Apps | The installed binaries are removed, `%LOCALAPPDATA%\Stet\V2` (profiles, settings, models) is untouched, and no `current` pointer is left pointing at a removed version. If (and only if) the `StetV2` Run value was the exact launch command for the removed version, it now targets a still-installed `current` version or is absent; any other value is unchanged |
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
2. Install V2 per-user (owner step 2) and start it on a fresh profile; this build has no
   import or migration path. V2 data stays under `%LOCALAPPDATA%\Stet\V2`.
3. Run both apps side by side long enough to finish the checklist, including one update
   and one rollback on the machine that will keep V2.
4. Only after the checklist passes, switch the Windows startup registration to V2.
   Install and upgrade do not create or enable startup; uninstall only reconciles the
   exact owned V2 command described above. No Startup shortcut or scheduled task is used.
5. V1 removal is a separate, explicitly authorized, Recycle-Bin-only operation. Nothing
   in this folder removes V1 or its profile.

## What stays out of this folder on purpose

- No signing key, certificate, password or timestamp credential.
- No network access, no download step, no `winget` execution.
- No startup enabling during install/upgrade, no service, no scheduled task, no machine-wide install.
- No V1 removal and no cutover: publishing, cutover and startup ownership changes are
  separately authorized after review.
- No deletion of a previous version directory, of a staging folder or of profile data.

Guard fixtures derive the application version from `tauri.conf.json`, so a version bump still exercises version-collision, stage-reuse, notice-failure and actual bundle checks instead of failing at an unrelated version mismatch.
