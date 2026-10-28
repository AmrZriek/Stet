# Stet V2 — public-release handoff (2026-10-26)

Paused 2026-10-28. Resume in **D:/Projects/Software/Stet**, PowerShell on Windows.

The release build is `c7fea05 chore: prepare 0.1.1 preview build`, on top of
`37cc052 docs: add adapted Stet 2 cover and promo` and `514f9b3 feat: control model startup
and idle release`; later docs-only commits may sit above it, and the commit carrying this
file is authoritative (`git log -1`). The desktop and Start-menu shortcuts point at the
0.1.1 dist build. The 0.1.1 installer exists but is **unsigned** and has **never been
installed here**, and **nothing has been pushed or published**. This file is the current
checklist. `docs/STATUS.md` is the history behind it; `docs/TODO.md` still carries older
unchecked boxes, some of which are done — do not read an unchecked box as a fresh defect,
and do not read this file as full acceptance.

## Read first / preserve

- Read `AGENTS.md`, `docs/README.md`, `docs/STATUS.md`, `docs/TODO.md`,
  `crates/stet-desktop/UI-CONTRACT.md` and `docs/DESIGN.md` before editing.
- **Unpushed work:** `main` is **113 commits ahead of `origin/main`**
  (`https://github.com/AmrZriek/Stet`). Pushing publishes source; it is not a release and
  has not been authorized. Do not push as a side effect of another task.
- **Inherited dirty file:** `crates/stet-core/prompts/base-v1-full.txt`, SHA-256
  `345dff30fdf1f22f31b1045e1eb7111e8a9f03bf44ffd2a7e6d9de46468d90a9`. It is not this
  work, must stay unmodified and out of every commit.
- **Owner session:** at the last check no `stet-v2-desktop` process was running, so the
  owner profile and model were idle. A `llama-server` (PID 19792,
  `E:\AI\LLM\llama-b11554-bin-win-cpu-x64`) was still alive; it is **not** the configured
  `b11669` backend under `.runtime/backends` and was left untouched. If Stet is needed,
  launch it from the desktop shortcut and re-read the events; do not close or restart the
  owner's processes without asking.
- No permanent deletion: Recycle Bin only, one bounded path per call, verify before and
  after. Do not weaken marker/target/layout admission or the acquisition
  hash/redirect/CUDA-no-fallback guards to make a test or a demo pass.
- Docs are part of every change: update `STATUS.md`, the relevant evidence record, and any
  contract the change touches, then make one task-scoped commit as Amr with no AI trailers.

## State of the machine

| Thing | Value |
|---|---|
| HEAD | The commit that carries this file, with no commit after it (`git log -1` is authoritative); it sits on `37cc052` |
| Current build | `dist/current.json` names the immutable 0.1.1 build published 2026-10-28 (commit `c7fea05`, dirty prompt working copy) |
| Desktop digest | `5102270D1D67D1BC118DCC411580D8CB8E911877C4BF0EC807A1E6C1129CBE79` |
| Manifest `verified` (published build) | `workspace suite passed at 0.1.0; 0.1.1 core 10/10 + desktop 105/105; frontend 235/235; verification-profile smoke test; no physical UI acceptance` |
| Profile | `%LOCALAPPDATA%\Stet\V2`, history **8**, config SHA-256 `3bf29ddbefe1c1e943f56e53a0552dc086ba290c6c72a5b94429eb61705a945e` |
| Profile backup | `config.v2.json.pre-backend-b11669` beside it |
| Backend | `.runtime/backends/llama-b11669-bin-win-cuda-12.4-x64`, `0.7.0-dev (build 11669, commit 620d2225c)` |
| Shortcuts | `Desktop\Stet.lnk` and `Start Menu\Programs\Stet.lnk` repointed 2026-10-28 to the 0.1.1 dist build above |
| Install root | `%LOCALAPPDATA%\Programs\StetV2` **does not exist** — the setup has never run here |
| V1 | retired to the Recycle Bin; data backup in `.runtime/archive/v1-install-backup-20261026/` |

Installer artifacts in `dist/release-0.1.1/` (git-ignored; the tracked record is
`docs/evidence/release-0.1.1-2026-10-28.md`):

| Artifact | Bytes | SHA-256 |
|---|---|---|
| `stet-v2-0.1.1-x64-unsigned.exe` | 5,747,149 | `8541ca294bc8450987f91878b4d513d17750fd1b72d659359b3f0787064715aa` |
| `stet-v2-0.1.1.zip` (updater payload) | 6,391,688 | `0f0995212d4d02f9414e978afc99697576c4cb0b41fd66107d86ed831540ef1a` |

Packaged from the 0.1.1 version bump on `37cc052`. The release build embeds the inherited
CRLF working copy of `base-v1-full.txt`, so `MANIFEST.json` records a dirty tree. The
payload `stet-v2-desktop.exe` hashes to `5102270D…CBE79`, and the dist build publishes the
same `target/release` payload, so the digests agree. See
[the 0.1.1 release record](evidence/release-0.1.1-2026-10-28.md).

## Verified and closed

- Correction refusals report the failing contract (`admission_marker_mismatch`,
  `admission_layout_mismatch`, `admission_syntax_mismatch`) and the layout case stops
  recommending Rerun first; checks unchanged. `docs/evidence/diagnostics-and-about-2026-10-25.md`.
- Settings → About & Diagnostics shows the full panel again; Help keeps its own copy of the
  same builder; a navigation test blocks the redirect from returning. Same record.
- Gate at `6b00959`: **952 Rust / 0 failed / 19 ignored across 54 binaries**, **226
  frontend**, clippy `-D warnings`, `cargo fmt --check`. Re-verified 2026-10-26 on the
  current tree after the worker, picker, shortcut, Chat-disclosure and documentation
  changes: **958 Rust / 0 failed / 19 ignored across 54 binaries**
  (`cargo test --workspace --locked`), **233 frontend**
  (`node crates/stet-desktop/web/tests/run.mjs` → 233/233, exit 0), strict Clippy clean and
  `cargo fmt --all -- --check` clean. The added Rust tests cover the shortcut
  conflict-preservation case, the configured-binding recovery text, the dead-worker
  replacement channel, and measured-context publish/invalidation.
- Operation worker recovery is now on demand. The next queued action replaces a worker that
  ended, resets the worker-owned model/proof surfaces, keeps the captured original visible,
  and routes the hotkey pump and chat send through the same live channel. A request built
  against the dead worker is rebased onto the replacement, so a post-stop Load or Discard is
  not refused as stale. Regression-tested at the controller boundary; the owner's live
  worker was not killed to demonstrate it.
- The model/server picker no longer offers a Cancel the worker cannot service while the
  modal dialog is open. The frontend keys off the published `choose_model`/`choose_server`
  operation name and the "Choosing a file" phase. The dialog was already parented and is
  brought forward; the status now names closing or cancelling the picker.
- Chat separates the launch facts it previously blended into raw JSON. The last `/slots`
  capacity is recorded per scope and invalidated when the launch changes, the worker stops
  or the backend unloads. The summary shows requested, launched, server-reported and
  measured values with their source for context, Flash Attention, GPU layers and device; a
  chat override is labelled only for a separate chat model, the context request is stated
  as shared, MTP is stated as not sent with preserved values counted, and a missing
  observation is labelled rather than filled from the request. Regression-tested in
  `chat.test.mjs` and `state.rs`; not yet observed on a live model launch.
- An unresolved shortcut registration conflict survives an unrelated settings edit.
  `refresh_shortcut_status` keeps the verdict for an unchanged binding and starts a fresh one
  only for the binding that changed.
- The discard status was the last user-facing hard-coded F9 path; it now uses the configured
  Review binding like capture and delivery recovery.
- Native minimum measured directly: `WM_GETMINMAXINFO` = **620 x 480** and the WebView at
  that size is 620 x 480. The 604 x 471 figure was the emulated harness viewport.
  `docs/evidence/min-window-measurement-2026-10-26.md`.
- `/Brepro` makes a same-target relink of unchanged source byte-identical: two release
  relinks both hashed `684E3078DAFCF24651B47CA542D3CC4583A3192E8C0CCD041A157CB79B0707A1`.
  `docs/evidence/reproducible-build-2026-10-26.md`.
- Published build runs on the real owner profile; `build_identity` event matches `B7F6…`;
  history stayed 8; model reached `model_ready`.
- Backend `b11669` is the only llama.cpp tree on the machine; old `b10944`, `b10909`,
  `b11554` CPU/CUDA and three stale ZIPs are in the Recycle Bin. A real Full Correction
  through the engine returned `I received the package.` from `I recieved teh package.`
  (4.2 s). Verified archives kept at `.runtime/scratch/backend-verify/b11669/assets`.
- Installer built with every guard passing and Inno Setup 6.7.3; see the release record.
- V1 copy retired, dead `StetV2` Run value removed (with a `.reg` backup), shortcuts
  repointed by `tools/release/point-shortcuts.ps1`, and the desktop shortcut alone was
  proven to launch the published build. `docs/evidence/owner-machine-cleanup-2026-10-26.md`.

## Remaining — owner hands or owner decisions

These cannot be closed by an agent in this session.

1. **Publish or keep holding.** Nothing is published. Public naming is still undecided;
   the recommendation on the table is repo `stet`, tag `v0.1.1` marked pre-release,
   release title "Stet 0.1.1 (preview)", with "replaces the original app" in the body.
   Do not rename the repository or tag without the owner's confirmation.
2. **Authenticode signing.** There is no certificate in the repo. Sign with
   `signtool sign /fd SHA256 /tr <timestamp-url> /td SHA256 /a <setup>`, then re-run
   `pwsh -NoProfile -File tools/packaging/build-installer.ps1 -VerifyOnly`, record the new
   digest in the release notes and evidence, and publish the signed file. An unsigned setup
   is not a release; SmartScreen will warn.
3. **Clean-machine qualification.** Install, first run, update, interrupted update,
   rollback and uninstall on a Windows 10/11 x64 machine with no toolchain. Checklist:
   `tools/packaging/README.md` ("Clean-machine" matrix). The install root here is empty, so
   this machine can host a first install — but see the version-directory trap below.
4. **Codex Enter/Retry.** Manual, in the owner's Codex. The earlier refusal was
   `target_mismatch` with zero paste events and an untouched clipboard; do not automate
   Codex/ChatGPT UI and do not relax fresh-target validation or the one-attempt rule. If it
   refuses again, read the refusal code and content-free comparison booleans in
   `%LOCALAPPDATA%\Stet\V2\logs\events.jsonl` / `corrections.jsonl` before changing code.
5. **Multiline rerun.** Needs a fresh native capture whose original contains blank lines,
   then Rerun, then confirm the result still passes layout/marker admission. It was not
   faked, and admission must not be weakened to manufacture a fixture.
6. **Explicit strength override of a saved template.** Host tests cover `rerunSelection`;
   the native route (change strength over a captured template, verify `Using: …` and the
   wire body) has not been re-proven.
7. **Four stale verification profiles.** `%LOCALAPPDATA%\Stet\Verification\ui-review-2026-10-25{,-final,-fixed}`
   and `ui-state-review-2026-10-25` still point at the removed `b10944` backend and would
   report it unavailable. They are historical snapshots. Decide whether to leave them as
   history or repoint them to `b11669` (byte-identical string substitution worked for the
   live profile). Do not silently rewrite them.
8. **Push the 113 commits?** Source publication is a separate decision from releasing.

## Remaining — engineering acceptance matrix

From `docs/evidence/ui-review-2026-10-25.md` ("Remaining verification and review"); the
last exercised journey works, but none of these are accepted:

| Area | Still required |
|---|---|
| Core UI journey | Physical tray routes; populated History; full settings persistence/editing matrix; long/RTL/Unicode and minimum-size reachability with large content |
| Window and input | 150%/mixed DPI; IME/dead keys/other layouts; focus and modifier stress; minimum-size reachability with large content |
| Native safety | Ordinary browser/editor matrix; clipboard fallback; real DIB/HDROP from external apps; newer-copy races; lost/elevated/password targets; fault scenarios |
| Reliability | Reproduce the original hang; the intermittent cancellation stall; sustained-load/soak |
| Model quality | Previously recorded XML/Dictation/Notes failures are not requalified; held-out comparisons and blind human adjudication |
| Qualification depth | The real-correction evidence is four engine-level cases, not the prescribed eight-task qualification; no native replace into another application for this build |

Older detail lives in `docs/TODO.md` ("Owner testing — needs your hands", "Carried debt")
and `docs/OWNER-VERIFICATION.md`; reconcile wording before executing those checklists.

## Traps

- **Version directory is single-use.** `build-installer.ps1` refuses a version whose
  directory already exists in the install root, and refuses to reuse a stage. Once 0.1.1 is
  installed here (clean-machine test or otherwise), rebuilding 0.1.1 requires uninstalling
  it first or bumping the version. The installer script also writes nothing in `-VerifyOnly`.
- **Nightly `b11887` is not pinned and must not be pinned silently.** Stable `b11669` is the
  deliberate choice; re-pinning needs a fresh hash/control-matrix pass and the owner's
  agreement.
- **Shortcuts are static.** After any publish, run
  `pwsh -NoProfile -File tools/release/point-shortcuts.ps1`; nothing follows
  `current.json` automatically.
- **Do not recycle** `.runtime/scratch/backend-verify/b11669/assets` (pin evidence) or
  `.runtime/archive/v1-install-backup-20261026` (V1 recovery).
- **Build identity vs build command.** `publish-build.ps1` needs `-AllowDirty` while the
  inherited prompt file is modified, and it records the dirty paths in `MANIFEST.json`.
- **`verified` in `MANIFEST.json` is a claim from the publisher**, not an inferred state.

## Exact commands

```powershell
# Read dist\current.json, then run the desktop exe from the build directory it names
# (helpers must sit beside the exe).

# Shortcuts
pwsh -NoProfile -File tools/release/point-shortcuts.ps1 -DryRun
pwsh -NoProfile -File tools/release/point-shortcuts.ps1

# Gates
cargo test --workspace --locked
node crates/stet-desktop/web/tests/run.mjs
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo fmt --all -- --check

# Release build to a scratch target, then publish
cargo build --release --workspace --locked --target-dir .runtime/scratch/build-layout
pwsh -NoProfile -File tools/release/publish-build.ps1 `
  -BuiltDir .runtime/scratch/build-layout/release `
  -Commit <sha> -BuiltAt <iso-8601-with-offset> -AllowDirty

# Installer (dry validation, then build)
pwsh -NoProfile -File tools/packaging/build-installer.ps1 -VerifyOnly
pwsh -NoProfile -File tools/packaging/build-installer.ps1 -Version 0.1.1
```

## Resume order

1. Re-read this file and `docs/STATUS.md`; check `git status`, HEAD, `dist/current.json`,
   running Stet/llama processes and the owner profile before touching anything.
2. Ask the owner which lane to take: publish path (sign + clean machine), engineering
   acceptance matrix, or the three manual product checks. They are independent.
3. For any code change: build to a **new** path, run the gates, publish, re-run
   `point-shortcuts.ps1`, update the evidence + `STATUS.md`, then one task-scoped commit.
4. Publish only with explicit authorization, and only after signing and a clean-machine
   run. Until then the correct description is: **a built, unsigned setup, not a release.**
