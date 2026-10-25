# Backend pin `b11669` and acquisition control check

Date: 2026-10-25, Asia/Dubai. Baseline source: `546607a`; the pin and pipeline were
committed as `b6a4f1c`, and the download routing repair follows it. This record states
what was exercised and what was not; it does not certify unrelated product surfaces.

## Pin

- Release `v0.7.0` designates build `b11669`, commit
  `620d2225cc436ab0b001e3200e590e3b286ef9ab`, published 2026-10-15.
- Build label reported by the binary: `0.7.0-dev (build 11669, commit 620d2225c)`.
- Nightly `b11880` existed at the time and was not chosen. Release stays the product
  default; `check-backend-release.ps1 -Channel nightly` walks the other channel.

## Reviewed artifacts

| Role | File | Bytes | SHA-256 |
|---|---|---|---|
| CPU | `llama-b11669-bin-win-cpu-x64.zip` | 19,537,886 | `37b3efcf962847ca869745fd4ccf7f5e7e8dacfeff9fa3523b4ca8cdc66d632b` |
| CUDA 12.4 backend | `llama-b11669-bin-win-cuda-12.4-x64.zip` | 266,582,698 | `c2da1f73ed176ae093ac5aceb978a7b167a16113f6d74c6789eeaee2135cb8dc` |
| CUDA 12.4 runtime | `cudart-llama-bin-win-cuda-12.4-x64.zip` | 391,443,627 | `8c79a9b226de4b3cacfd1f83d24f962d0773be79f1e7b75c6af4ded7e32ae1d6` |

All three byte counts and hashes match GitHub's published asset digest. The runtime
archive is unchanged from the previous pin.

## What the bump required

- **No flag or API change.** All 13 flags `launch_args` emits and all 7
  `REQUIRED_FLAGS` capability flags are present. Against `b10944`, three options were
  added and none removed: `--moe-cache-mib`, `--spec-draft-n-ubatch`,
  `--spec-draft-sampling`. `/health`, `/props`, `/v1/models` and
  `/v1/chat/completions` keep their shapes.
- **Extraction bounds.** The new archives carry larger entries and totals, so the ZIP
  inventory limits in `downloads.rs` and their contract test were raised to the measured
  values. This is the only code change the bump needed.

## Verification

- Full run `.runtime/backend-verify/20261025-211652/verify.md`: verdict `CURRENT`,
  32/32 release checks, matrix 16 scenarios and 55/55 checks, including production,
  device, context, GPU-layer, Flash Attention, unified-serve and three negative cases.
  CUDA ran on a GeForce RTX 3060 with 6/6 layers offloaded.
- The flag diff is computed against the pin committed in `HEAD`, never the working-tree
  catalog. An earlier run compared `b11669` with itself and reported no change; that
  self-referential baseline is fixed and the report now names `b10944`.
- `cargo test -p stet-v2-desktop -p stet-v2-engine --locked`: 379 passed, 0 failed,
  16 ignored across 14 binaries. Frontend: 225 passed.

## Acquisition control defect found and repaired

`download_start` was absent from both `Host::is_surface_action` and the worker-queue
allowlist in `action`, so every Settings download button returned `Unknown action`
without touching the network. `UI-CONTRACT.md` already documented the action, so this
was implementation drift, not a missing feature. It predates this pass: the previously
published build rejects the same request.

The allowlist is now one predicate, `is_queued_action`, and a routing test parses every
literal `send("...")` in `web/app.js` and fails if any name has no native route. That is
50 actions today; `download_start` was the only unrouted one.

End-to-end proof on a scratch profile, using the real Settings button and the exact
build shipped afterwards:

1. Catalog offered `llama-b11669-cpu-x64` (19.5 MB) and only that CPU id.
2. Clicking **Download and use** moved through `downloading` → `extracting` →
   `complete`, receiving all 19,537,886 bytes.
3. The profile then pointed at
   `.../downloads/<attempt>/runtime/llama-server.exe`, with the CPU DLL set beside it.
4. That executable reports `0.7.0-dev (build 11669, commit 620d2225c)`.

The earlier build's identical `Unknown action` response for an invalid id shows the
failure was routing, not catalog or network behavior.

## Pipeline

`tools/backend/` holds the repeatable check. `check-backend-release.ps1` needs no large
downloads and returns `CURRENT`, `UPDATE_AVAILABLE`, `CODE_CHANGE_REQUIRED` or `BLOCKED`
(exit 0-3); `verify-backend-release.ps1` downloads, re-hashes, extracts and runs the whole
control matrix, with `-UpdateCatalog` and `-AcceptExtractionBounds` gated on passing
evidence. Reports go to `.runtime/backend-verify/<timestamp>/`; existing reports and
downloads are never overwritten or deleted.

The fast check cannot see inside a ZIP or run the binary, so it cannot detect a renamed
flag on its own. A flag or API change is reported only by the full run.

## Limits

- The end-to-end download used the CPU artifact. The CUDA artifacts were verified by the
  full matrix, not by the UI download button.
- The owner profile still launches its previously acquired `b10944` backend. The new pin
  applies to the next acquisition; no profile was edited by this pass.
- The routing test covers literal `send("...")` call sites. Dynamic call sites and
  non-`send` commands such as `clipboard_copy` are outside it.
