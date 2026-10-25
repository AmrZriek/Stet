# Backend consolidation and the 0.1.0 installer

Date: 2026-10-25, Asia/Dubai. Covers the backend rollout the owner asked for
("update to the latest llama version globally, erase the obsolete dependencies") and the
first installer built for distribution.

## Decision

llama.cpp has two channels: the newest **release** is v0.7.0 (`b11669`, commit
`620d2225c`, published 2026-10-15) and the newest **nightly** was `b11887` (pre-release,
published hours before this pass). The owner chose the stable release. `b11669` was
already the artifact-catalog pin, so this pass changed no product code: it moved the
machine's runtime onto the pinned build and removed the older copies.

## Backend on this machine

| Item | Value |
|---|---|
| Path | `.runtime/backends/llama-b11669-bin-win-cuda-12.4-x64` |
| Files | 55, 1,143.9 MB, flat layout with the CUDA 12.4 runtime DLLs beside the binaries |
| Source | the hash-verified archives kept in `.runtime/scratch/backend-verify/b11669/assets` |
| `llama.exe --version` | `0.7.0-dev (build 11669, commit 620d2225c)`, Clang 20.1.8 |
| Profile config | `%LOCALAPPDATA%/Stet/V2/config.v2.json`, `backend.executable.path` |
| Backup | `config.v2.json.pre-backend-b11669` beside it |

The config was edited with a single byte-identical string substitution (`b10944` ->
`b11669`, same length) rather than a JSON re-serialization, so nothing else in the
document moved. `device` stays `auto`.

Evidence that the new backend actually works:

- The app reached `model_ready` and its worker process ran
  `.../llama-b11669.../llama.exe serve --gpu-layers auto --ctx-size 8192 ...` — the
  command line names the new path.
- `cargo run --release --example full-smoke -- <llama-server.exe> <Ling GGUF> <dir>`
  completed all four real Full Correction cases with exit 0. The typo case returned
  `I received the package.` from `I recieved teh package.` in 4.2 s. Evidence stays in
  `.runtime/scratch/backend-b11669-smoke/`.

The earlier pin verification (55/55 control matrix, CUDA on an RTX 3060, 13 launch flags
and 7 capability flags) is recorded in the 2026-10-25 `b10944` -> `b11669` STATUS entry
and was not repeated here.

## Retired copies

Each path was sent to the Recycle Bin one bounded call at a time and checked absent
afterwards. Nothing was permanently deleted.

| Path | Size |
|---|---|
| `.runtime/backends/llama-b10944-bin-win-cuda-12.4-x64` | 1,113.9 MB |
| `E:/AI/LLM/llama-b10909-bin-win-cuda-12.4-x64` | 1,113.9 MB |
| `E:/AI/LLM/llama-b11554-bin-win-cpu-x64` | 47.5 MB |
| `E:/AI/LLM/llama-b11554-bin-win-cuda-12.4-x64` | 1,140.8 MB |
| `.runtime/scratch/backend-verify/b10944/llama-b10944-bin-win-cpu-x64.zip` | 17.6 MB |
| `.runtime/scratch/backend-verify/b11878/llama-b11878-bin-win-cpu-x64.zip` | 23.1 MB |
| `.runtime/scratch/backend-e2e/.../llama-b11669-bin-win-cpu-x64.zip` | 18.6 MB |

Roughly 3.5 GB of installed trees plus 59 MB of archives. Kept on purpose:

- `.runtime/scratch/backend-verify/b11669/assets` — the verified archives the installed
  tree came from, and the evidence behind the pin.
- `D:/Projects/Software/Installed Copies/Stet/llama-b10639-...` — belonged to V1, which was
  the shortcut target when this pass ran. *Update 2026-10-26: the owner retired that copy
  and repointed the shortcuts; see
  [the cleanup record](owner-machine-cleanup-2026-10-26.md).*

The dated verification profiles under `%LOCALAPPDATA%/Stet/Verification/*` keep their own
`config.v2.json` pointing at the removed `b10944` tree, so reopening one of those would
report the backend unavailable. They are historical snapshots, not live installs.

## Installer

```
pwsh -NoProfile -File tools/packaging/build-installer.ps1 -Version 0.1.0
```

Source commit `e1b506a` (docs-only over the `6b00959` fix). Every guard passed: no
version-directory collision, no stage reuse, install-contract lint, dependency notices
(323 packages, 11 supplemental, no blockers), GPL-3.0 text, profile fingerprint unchanged
during the build, and no build-machine path inside the payload. Inno Setup 6.7.3 compiled
the setup.

| Artifact | Bytes | SHA-256 |
|---|---|---|
| `stet-v2-0.1.0-x64-unsigned.exe` | 5,710,828 | `424d983d20a7f7480a14e09c132421f9240921799a0a0facefea5fc0fe8ae14f` |
| `stet-v2-0.1.0.zip` (updater payload) | 6,341,680 | `58016ca6e92efcbd5797f84878463b377e0c2d1a7364bdd1975383c1196a6681` |

Both are copied to `dist/release-0.1.0/` with `SHA256SUMS.txt` and `RELEASE-NOTES.md`
(the folder is git-ignored; the notes and digests here are the tracked record). The setup
installs per-user into `%LOCALAPPDATA%/Programs/StetV2/versions/0.1.0` and never writes
`%LOCALAPPDATA%/Stet/V2`. No model and no backend binary are bundled beyond the four
executables and the license tree.

The payload `stet-v2-desktop.exe` hashes to `AB6623511492050AE352A7D811844D2A61E8EAF9D1925ACDB71E7E060A947F1F`,
which differs from the published dist build's `B7F6F3FE...C99499`. Both come from the same
source; they were compiled into different target directories, and the emitted bytes are
not reproducible across them. Installer identity is therefore the table above, not the
dist digest.

## What is still missing before this is published

- **No signature.** Windows SmartScreen will warn. `signtool` with the owner's certificate,
  then `-VerifyOnly` again and a fresh digest, is an owner step.
- **No clean-machine run.** Install, update, rollback and uninstall on a Windows 10/11 x64
  machine without a toolchain are still open; the checklist is
  `tools/packaging/README.md`.
- **Version number.** `0.1.0` is the workspace version. Posting it as the first public
  release is the owner's call; nothing here renumbers it.

## Limits

- The backend swap was verified on this machine only. Another machine gets whatever the
  catalog downloads at first use, which is already `b11669`.
- The real correction evidence is four engine-level cases, not the full eight-task
  qualification and not a native replace into another application.
- Deletion evidence is the before/after existence checks recorded in this session; the
  Recycle Bin contents themselves were not inspected.
