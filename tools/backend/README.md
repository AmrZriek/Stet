# Backend release pipeline

Two scripts keep Stet's pinned llama.cpp Windows backend honest:

| Script | Time | Downloads | Answers |
|---|---|---|---|
| `check-backend-release.ps1` | seconds | none | Is the reviewed pin still the latest designated build, and does every catalog control still hold? |
| `verify-backend-release.ps1` | ~2 min cached | ~680 MB first run | Do these exact bytes work against every launch flag and endpoint Stet uses? |

Both are read-only unless `verify-backend-release.ps1` is given `-UpdateCatalog`.
Nothing is staged or committed. No file is ever deleted.

## Quick start

```powershell
# Fast signal. Exit 0 = CURRENT, 1 = UPDATE_AVAILABLE, 2 = CODE_CHANGE_REQUIRED, 3 = BLOCKED.
pwsh -NoProfile -File tools/backend/check-backend-release.ps1

# Full verification with JSON + Markdown evidence. Reuses the per-tag download cache.
pwsh -NoProfile -File tools/backend/verify-backend-release.ps1

# Move the reviewed pin after a passing run (see "Updating the pin").
pwsh -NoProfile -File tools/backend/verify-backend-release.ps1 -UpdateCatalog -AcceptExtractionBounds

# The nightly channel is walkable too; release stays authoritative by default.
pwsh -NoProfile -File tools/backend/check-backend-release.ps1 -Channel nightly
```

Exit codes are the same for both scripts:

| Verdict | Exit | Meaning |
|---|---|---|
| `CURRENT` | 0 | Catalog matches the latest designated build and every control holds. |
| `UPDATE_AVAILABLE` | 1 | A newer designated build exists; the current catalog is still internally valid. |
| `CODE_CHANGE_REQUIRED` | 2 | A reviewed control broke. The failed check names the exact flag, API, asset or file. |
| `BLOCKED` | 3 | The harness could not run or the downloaded bytes did not match GitHub. |

## What the fast check does

1. Resolves `releases/latest`. A versioned release such as `v0.7.0` is followed
   through its `nightly-tag.txt` to the build it designates (for example `b11669`).
2. Parses `crates/stet-desktop/src/artifact_catalog.rs` and enforces:
   - exactly three backend artifacts sharing one pin;
   - exact reviewed IDs, file names and release URLs for that pin;
   - hash shape, byte count, commit prefix and `<version>-dev<build>` label;
   - CUDA 12 backend still requires the separate CUDA 12 runtime ID;
   - MIT license and release references still point at the pinned tag;
   - the `GITHUB_HOSTS` redirect allowlist is unchanged.
3. Compares GitHub's published `sha256:` digest with the reviewed hash. No
   download is needed because GitHub now reports the digest in the release API.
4. HEAD-checks every catalog URL: assets, license, release notes and asset index.
5. Reads the extraction policy in `downloads.rs` so a missing or inverted limit
   fails here instead of at install time.

The fast check cannot see the inside of a ZIP, so it does not compare inventory
limits. That is what the full run is for.

## What the full run does

1. Resolves one release (`-Tag b11669` pins it explicitly).
2. Downloads the CPU, CUDA 12 and CUDA 12 runtime archives into
   `.runtime/scratch/backend-verify/<tag>/assets/`. Existing files are reused,
   never overwritten; a partial download keeps its suffixed `.part-*` path.
3. Re-hashes every archive and compares the result with:
   - the GitHub asset digest (tamper/corruption);
   - the reviewed catalog (only when the catalog is pinned to that tag).
4. Opens each ZIP and compares entry count, largest entry and total uncompressed
   bytes with the reviewed policy in `downloads.rs`. Exact values are recorded in
   the report even when they pass.
5. Extracts into a fresh `extract-<timestamp>` directory per run.
6. Downloads and hash-checks the tiny `stories260K.gguf` matrix model if it is
   not cached for that tag. Override with `-ModelPath`.
7. Runs `matrix.py` against the extracted `llama-server.exe` (and `llama.exe`),
   using the same arguments `crates/stet-engine/src/lib.rs` emits. It covers:
   - all required flags plus `serve`, and a flag diff against the old pin's
     `help.txt` when one is cached;
   - `/health`, `/props`, `/v1/models`, `/v1/chat/completions`, streaming,
     cancellation and a follow-up request;
   - context sizes, GPU-layer modes, Flash Attention on/off/auto on CPU and CUDA;
   - negative controls: missing model, occupied port, CUDA device on CPU build;
   - the CUDA build when a CUDA device is present (`--cuda-expected`).
8. Writes `verify.json` and `verify.md` under `.runtime/backend-verify/<timestamp>/`.
   `matrix.json` and its logs sit beside them.

Matrix servers listen on ephemeral loopback ports and are owned by the harness.
The scripts never attach to a running Stet, never use its profile and never
write to `dist/`.

Useful flags: `-SkipDownload` (reuse the cache), `-SkipMatrix` (inventory and
catalog checks only; catalog updates are refused), `-Channel nightly`, `-Quiet`.

## Updating the pin

`-UpdateCatalog` applies a reviewed edit to `artifact_catalog.rs` **only when all
of these are true**:

- the full matrix passed for the target tag;
- all three archives were downloaded and re-hashed in this run;
- every archive matches GitHub's published size and digest;
- a build label can be derived from `llama-server --version` (or `-BuildLabel`);
- a 9-character commit prefix is available from the release.

The candidate file is written beside the report first, re-parsed, and compared
field-by-field; the real file is written only after that validation passes. The
model section and lookup functions must be byte-identical afterwards. Then the
download-free checker runs again in a child process, and `CURRENT` is reported
only if that post-update check passes.

The flag diff is always computed against the pin committed in `HEAD`, not against the
working-tree catalog. Otherwise a run that follows `-UpdateCatalog` would compare the
candidate with itself and report that nothing changed. The report names the baseline pin
so the comparison can be audited.

`-AcceptExtractionBounds` is the separate, explicit acknowledgement that the new
archives exceed the reviewed `downloads.rs` limits. It rewrites both the match
arms and their contract test to the exact measured values. Without it, the run
refuses the update and prints the exact archive, role and numbers.

After an update, review these by hand; the pipeline deliberately does not rewrite
test fixtures:

- `crates/stet-desktop/tests/artifact_catalog.rs` (CPU bytes/hash fixture)
- `crates/stet-desktop/tests/downloads_contract.rs` (live download byte count)
- `crates/stet-desktop/web/dev-mock.js` (catalog view)
- `crates/stet-desktop/web/tests/actions.test.mjs` (backend ID fixture)
- `tools/release/publish-build.ps1` (`-BackendCatalogId` default)

Then run the desktop/engine tests with a scratch target:

```powershell
$env:CARGO_TARGET_DIR = ".runtime/scratch/backend-verify/target"
cargo test -p stet-v2-desktop -p stet-v2-engine
```

## Layout and retention

```
.runtime/scratch/backend-verify/<tag>/
  assets/                 downloaded ZIPs, reused by -SkipDownload
  models/                 stories260K.gguf
  extract-<timestamp>/    fresh extraction per run
.runtime/backend-verify/<timestamp>/
  check.json | verify.json, verify.md, matrix.json, matrix.log
  *.candidate.rs          kept when a candidate failed validation
```

Everything is under gitignored `.runtime/`. Runs never share a report directory,
never overwrite an archive and never delete an old extraction. If a cached
archive is corrupt, rerun with a different `-Workspace` (or move the bad file
out of the cache); the scripts will not destroy it for you.

## Requirements

- PowerShell 7, Python 3.10+ (stdlib only), `curl.exe`.
- Windows x64. CUDA scenarios are skipped when no CUDA device is present;
  `--cuda-expected` fails if a device exists but the CUDA build was not tested.
- The matrix model is `ggml-org/models` `tinyllamas/stories260K.gguf`, pinned by
  SHA-256 `270cba1bd5109f42d03350f60406024560464db173c0e387d91f0426d3bd256d`.

## Reading a failure

- `CODE_CHANGE_REQUIRED` checks name the broken control and the file that owns
  it, for example `--reasoning` in `crates/stet-engine/src/lib.rs`, a missing
  asset pattern in `artifact_catalog.rs`, or an inventory limit in `downloads.rs`.
- `BLOCKED` means the evidence itself is unusable: a URL is down, a download is
  truncated, a hash differs from GitHub, or PowerShell/OAuth/network setup failed.
- `UPDATE_AVAILABLE` is not a failure. It means the pin is internally consistent
  but no longer the newest designated build.
