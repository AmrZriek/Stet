# dist/ — the runnable build

This directory holds locally staged builds. `current.json` selects the build for
the next local launch.

## Run it

Read `current.json`, then launch the desktop executable from the build directory it names,
from inside that directory:

```bat
dist\current.json                          :: tells you the current build id
dist\build-<sha>-<stamp>\stet-v2-desktop.exe
```

The desktop requires three helper executables beside it and does not search for them
elsewhere, so launch it from inside its own build directory.

If Stet is already open on the same profile, a new launch can activate the
running instance. Read the process path before attributing a result to the
newly staged build. Save any draft you need before quitting the old instance
and launching the selected build.

| File | Role |
|---|---|
| `stet-v2-desktop.exe` | the application |
| `stet-v2-uia.exe` | UI Automation capture broker — required beside the desktop exe |
| `stet-v2-clipboard.exe` | owned-clipboard materialisation helper — required beside the desktop exe |
| `stet-v2-update.exe` | updater relaunch helper — required beside the desktop exe |
| `MANIFEST.json` | commit, build time, per-file SHA-256, profile paths, verification state |
| `current.json` | which build id is current |

The model backend (`llama`) is **not** shipped here. The application resolves it from its
artifact catalog into the profile runtime directory at first load, and a development
instance may point at a separately installed llama build.

## What to hand out

`dist/build-*/` is for running the current build on this machine. The distributable is the
installer assembled by `tools/packaging/build-installer.ps1`:

| File | Role |
|---|---|
| `target\packaging\stage-<version>\stet-v2-<version>-x64-unsigned.exe` | per-user installer - the file to publish (when Inno Setup/ISCC is present) |
| `target\packaging\stage-<version>\stet-v2-<version>.zip` | updater payload for `stet-v2-update.exe install` |
| `target\packaging\stage-<version>\payload\` | the staged payload tree the zip and installer are built from |

`build-installer.ps1` prints the SHA-256 of the archive and installer to the console; it does
not write a `SHA256SUMS.txt` or `RELEASE-NOTES.md` — record the digests (and author the
release notes) as part of the release act. `target\packaging\` is git-ignored; the tracked
identity is the digest recorded in `docs/evidence/`. An unsigned setup is not a release:
sign it, re-run `build-installer.ps1 -VerifyOnly`, and publish the signed file with its new
digest.

## Shortcuts

A `.lnk` holds one literal path, but every publish creates a new build directory, so the
shortcuts have to be moved onto the new one. `point-shortcuts.ps1` does that from the
pointer; it validates the build first, writes the two shortcut files, and keeps an existing
owned `StetV2` Windows startup command aligned with that build:

```bat
pwsh -NoProfile -File tools/release/point-shortcuts.ps1 -DryRun
pwsh -NoProfile -File tools/release/point-shortcuts.ps1
```

It writes `Desktop\Stet.lnk` and `Start Menu\Programs\Stet.lnk` for the current user, both
targeting the build `current.json` names, with that build directory as the working
directory. Run it again after each publish; nothing re-points them automatically. The
installer's own Start-menu shortcut is separate and follows the installed version.
The startup ownership and manifest checks are implemented in
[startup-target.ps1](../tools/release/startup-target.ps1). Missing registrations and foreign
startup commands are preserved; running this script does not enable startup or launch Stet.

## Data and profiles

| Use | Location | How it is selected |
|---|---|---|
| Production | `%LOCALAPPDATA%/Stet/V2` | default |
| Verification | a scratch directory you own | `STET_VERIFY=1` **and** `STET_DATA_ROOT=<dir>` |
| Development | `.runtime/p3-desktop` | debug executable inside the workspace |

Do not point a verification run at the production profile, and never run a verification
root without `STET_VERIFY=1`. `STET_DATA_ROOT` only takes effect together with that flag.
The [desktop profile resolver](../crates/stet-desktop/src/settings_store.rs) owns
runtime path selection.

## The rule: a build directory is never rebuilt in place

1. Build the workspace into a scratch target directory.
2. Publish it:

```bat
pwsh -NoProfile -File tools/release/publish-build.ps1 ^
  -BuiltDir .runtime\scratch\build-release ^
  -Commit <sha> -BuiltAt <iso-8601-with-offset> -ApprovedBy <name>
```

3. The script copies byte-identically, re-hashes every file, writes `MANIFEST.json`, and
   flips `current.json` atomically onto a **new** directory. It refuses to overwrite an
   existing build directory.

This is deliberate. Rebuilding `target/release` in place had already invalidated two
committed SHA-256 claims, because an artifact identity cannot live at a path that gets
rewritten.

The build directories are **generated and git-ignored** (executables, `MANIFEST.json`, staging
leftovers); `dist/README.md` is the only tracked file here. The identity of the build this
repository's evidence verified is the digest recorded in the committed report, and the artifact
travels with its own `MANIFEST.json`. Publishing therefore never leaves uncommitted source
behind, and `current.json` stays the one pointer to read.

## Retention

The [staging script](../tools/release/publish-build.ps1) advances `current.json`
and leaves earlier `build-*` directories in place. Keep any directory still
used by a running process or referenced by evidence you need. Installer
artifacts live under `target\packaging\stage-<version>\`.

## Verification state

`MANIFEST.json` records the verification text supplied at staging and the hashes
of the exact executable and helpers. Match the artifact and exercise the target
workflow before making a new acceptance claim. For a dirty build, check
`source.dirty_paths` to distinguish tracked inputs from untracked workspace
files. [Dated verification records](../docs/DOCUMENT-MAP.md#4-active-evidence--docsevidence).
