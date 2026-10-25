# Owner machine cleanup: V1 copy, shortcuts, dead startup entry

Date: 2026-10-26, Asia/Dubai. The owner asked for three things: delete the old copy,
repoint the shortcuts at `dist/`, and add a desktop shortcut; separately, remove the dead
`StetV2` startup entry. Nothing here changed product code, the profile, or the installer.

## The old copy

`D:\Projects\Software\Installed Copies\Stet` was the V1 application: `Stet.exe`,
`StetUninstall.exe`, `StetUpdater.exe`, `stet-core.exe`, `_internal`, the
`llama-b10639-bin-win-cuda-12.4-x64` backend, and V1's own data (`config.json`,
`history.jsonl`, logs) beside the binaries, because V1 stores data next to the app.

| Fact | Value |
|---|---|
| Files | 419 |
| Size | 1,249.3 MB |
| Processes running from it | none |
| Disposition | Recycle Bin, verified absent afterwards |

Before recycling, V1's user-owned files were copied to
`.runtime/archive/v1-install-backup-20261026/` so a later V1 recovery does not depend on
restoring from the Recycle Bin:

| File | Bytes | SHA-256 |
|---|---|---|
| `config.json` | 8,077 | `4f6c3e6e28daa7be65e42cccb56c357fa8bdd7f1bd806f532dfafefd277eb4ba` |
| `history.jsonl` | 1,842 | `5f321e3196facc77116e316e4dd40f4edf605fde4e2a4eeee7faf2b150354b4e` |
| `startup.vbs` | 1,569 | `41dd4342fbd4a71f4f6c043e3c24ffb293e1d8e48dff449985b1d2e503f8af8e` |
| `VERSION` | 5 | `74b860b3270666137a4d543c3e3d1e4e473d54636f7593d1c17bf693e6540bbe` |

That folder is inside `.runtime/` and therefore git-ignored; it is a local recovery copy,
not part of the repository or the distributable. This also retires the last V1 backend
(`b10639`) on this machine; the only llama.cpp tree left is the V2 `b11669` one.

## The dead startup entry

`HKCU\Software\Microsoft\Windows\CurrentVersion\Run` held:

```
StetV2 = "D:\Projects\Software\Stet v2\target\release\stet-v2-desktop.exe" --start-in-tray
```

The target does not exist, so this ran nothing and failed at every login. Its exact value
was exported to `.runtime/archive/v1-install-backup-20261026/HKCU-Run-StetV2.reg`
(420 bytes, SHA-256 `beffe1ddc87842fbef1e3b2cd5ea173e9b3ec536b65d7eaf7f15d9f514e4cc2d`,
read back byte-for-byte) before the value was removed with `Remove-ItemProperty`. Only the
`StetV2` value was touched; every other Run value was left alone. No Stet launcher existed
in the Startup folder.

Restore, if ever wanted: double-click the `.reg` backup, or set the value again by hand.

## Shortcuts

Before: the Start-menu `Stet.lnk` launched V1 at the now-retired path; there was no desktop
shortcut.

A shortcut cannot read `dist/current.json` itself, and every publish names a new build
directory, so a literal path in a `.lnk` goes stale at the next publish. The new
`tools/release/point-shortcuts.ps1` closes that gap: it reads the pointer, refuses an
inconsistent or escaping pointer, refuses a build missing the desktop executable or one of
its three helpers, and only then writes

| Shortcut | Target | Working directory |
|---|---|---|
| `%USERPROFILE%\Desktop\Stet.lnk` | `dist\build-<sha>-<stamp>\stet-v2-desktop.exe` | the same build directory |
| `%APPDATA%\Microsoft\Windows\Start Menu\Programs\Stet.lnk` | same | same |

It writes those two files and nothing else: no launch, no profile access, no deletion.

Checks run:

- `-DryRun` exit 0, naming both paths and the resolved build.
- Pointed at a directory with no pointer: exit 1, "no build pointer".
- Real run: exit 0, both shortcuts written.
- Read back through `WScript.Shell`: target, working directory and icon all name
  `dist\build-6b00959-20261025T223022\stet-v2-desktop.exe`; arguments empty.

## Proof the shortcut launches the published build

The running owner instance (PID 34720) was closed, leaving zero `stet-v2-*` and zero
`llama.exe` processes. The app was then started from `Desktop\Stet.lnk` alone:

| Check | Result |
|---|---|
| Process | PID 17972, `D:\Projects\Software\Stet\dist\build-6b00959-20261025T223022\stet-v2-desktop.exe` |
| `build_identity` event | `b7f6f3fe335a96fce2f5b9deb4c706b3f8a6b6f170b42fa30afd24c717c99499` |
| History | 8 rows, unchanged |
| Backend | `.../llama-b11669.../llama.exe`, PID 37704 |
| Model | reached `model_ready` |
| UI | Review view, `Model ready`; screenshot `.runtime/scratch/owner-shortcuts-20261026/launched-from-desktop-shortcut.png` |

## Limits

- The shortcuts are static after the script runs. Publishing a new build and running the
  script are separate steps; until the script runs, the shortcut keeps launching the old
  build. `dist/README.md` says so.
- Shortcuts created by the installer are a different set, pointing at
  `%LOCALAPPDATA%\Programs\StetV2`. They are unchanged.
- V1 is gone from this machine. The Recycle Bin and the `.runtime` backup are the only
  ways back, and neither is part of the released product.
