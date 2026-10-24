# Workspace Consolidation — Stet V2 Unified Root (2026-10-24)

Updated 2026-10-24. Consolidation and cleanup verification record.

This record documents the consolidation of the active Stet V2 implementation
from `D:/Projects/Software/Stet v2` into the canonical repository at
`D:/Projects/Software/Stet`, the preservation of V1 source and historical
records in a private local archive, and the authorized recycling of obsolete
dependencies and build artifacts.

---

## 1. Owner Mandate & Authorization

The workspace owner explicitly directed:
1. Make the canonical `Stet` repository root contain the active V2 implementation.
2. Maintain a single top-level `archive/` directory, placing V1 source, legacy
   configurations, and historical development files under `archive/stet-v1/`.
3. Consolidate `D:/Projects/Software/Stet v2-acl-recovery` into the archive.
4. Clean obsolete runtime, build, and test clutter. The owner explicitly authorized
   deleting **all V1 dependencies and obsolete builds/artifacts from both versions**
   to reclaim disk space, while strictly retaining source code, current docs, and
   personal data.
5. Authorized removal must use the Windows Recycle Bin (`DeleteDirectory` /
   `DeleteFile` via `Microsoft.VisualBasic.FileIO.FileSystem`), resolving exact
   paths and verifying existence before and absence afterward. Permanent unlinking
   (`rm`, `rmdir`, `cargo clean`, `git clean`) is prohibited.
6. Commit the consolidation as a merge authored by Amr, with no external push,
   publication, or production profile modification.

---

## 2. Git Consolidation Architecture

The consolidation unifies the histories of V1 and V2 in `D:/Projects/Software/Stet/.git`:
- **First parent (HEAD)**: `c220ed6d86051ba0a1908dea7120a7e895f9696a` (original V1 main).
- **Second parent (MERGE_HEAD)**: `584f68bc7451043dc027cd59817e518bbecd00c4` (completed Gemini-review repair, latest V2).
- **Merge preparation**: Remote objects fetched locally, merged via
  `git merge --allow-unrelated-histories --no-ff --no-commit -s ours archive/stet-v2/codex/stet-deepseek-handoff-2026-10-20`.
- **Index staging**: `git read-tree 584f68b` established the complete V2 tree as
  the staged index baseline. Consolidation documentation and navigation edits
  are staged on top of this baseline.
- **Safety branches**:
  - `archive/stet-v1-before-2026-10-24` preserves the pre-migration V1 HEAD.
  - `archive/stet-v2/codex/stet-deepseek-handoff-2026-10-20` and `archive/stet-v2/master` preserve V2 branch refs.
- **Standalone backup**: Complete repository bundle `v2.bundle` (7.7 MB) and V2 `.git`
  store preserved under `archive/workspace-2026-10-24/repositories/v2.git`.

---

## 3. Preservation Baseline & Verification

Prior to any filesystem modification, complete inventories and repository bundles were generated:
- **Baseline dataset**: `migration/before.jsonl.gz` recorded 272,240 paths across V1 (13,786 files, 3.757 GiB) and V2 (258,454 files, 77.978 GiB).
- **Pre-cleanup bundles**: `v1.bundle` (28 MB) and `v2.bundle` (7.7 MB) generated with `--all` and verified with `git bundle verify`.
- **Automated verification scan** (`verify.py`):
  - 271,194 entries verified against the baseline manifest.
  - 1,494 SHA-256 content hashes verified for critical source and profile files.
  - 1,616 reparse points verified without following links.
  - Exactly 0 non-target errors found. (All 2,649 reported mtime/size differences were strictly inside the discarded `target/` build cache updated during cargo test execution).
- **Recycle safety probe**: A bounded junction recycling probe was executed at
  `migration/recycle-proof/`. The junction parent was recycled to the Windows
  Recycle Bin; the external target sentinel (`retained-target/sentinel.txt`) remained
  completely untouched, proving that Windows Shell recycling does not delete junction targets.

---

## 4. Prompt Byte-Pinning Investigation

The working tree displayed a diff in `crates/stet-core/prompts/base-v1-full.txt`
relative to commit `584f68b`:
- **Blob in Git index / 584f68b**: `16b165ab449b590852c8416ef533cc5d03abc70b` (470 bytes, LF line endings, SHA-256 `c97d7927...`).
- **File on disk**: 476 bytes (CRLF line endings, SHA-256 `345dff30fdf1f22f31b1045e1eb7111e8a9f03bf44ffd2a7e6d9de46468d90a9`).
- **Cause**: On Windows checkouts with `core.autocrlf=true`, the file was originally
  checked out with CRLF before `.gitattributes` declared `prompts/*.txt -text`.
- **Fixture lock**: `fixtures/prompt-candidates-2026-10-19/manifest.json` line 998
  and `sources/v2-base-v1-full.bin` specifically lock and freeze the disk bytes
  (476 bytes, CRLF, SHA-256 `345dff30...`).
- **Resolution**: Adhering to the handoff directive ("Do not silently rewrite
  byte-pinned prompts or stage an unrelated change"), the file on disk remains
  untouched, passing all evaluation tests (`test_prompt_candidates.py`), while
  the Git index retains the byte-pinned blob `16b165a` from `584f68b`.

---

## 5. Active Runtime & Profile Configuration

- **Development profile**: `.runtime/p3-desktop/` retains active development `settings.json`,
  `settings.previous.json`, `corrections.jsonl`, and `system-prompt.txt`.
- **Backend re-basing**: The selected llama.cpp b10944 backend (~1.1 GiB) was relocated
  from V1 to `.runtime/backends/llama-b10944-bin-win-cuda-12.4-x64/`. The server path
  in `settings.json` and `settings.previous.json` was updated by exact byte substitution;
  all other configuration values remain identical. Original profile files are backed up
  in `migration/profile-before/`.
- **Model weights**: Models residing on drive `E:` were untouched.
- **Toolchains**: Inno Setup toolchain (~10 MiB) retained at `.runtime/toolchains/`.
- **Runnable build**: Current runnable build identity at `dist/` was preserved
  (`build-b9ed6c3-20261024T033739`), hash-verified across all seven files.

---

## 6. Archive Layout & Content

The local archive at `D:/Projects/Software/Stet/archive/` (gitignored except `archive/README.md`)
preserves:
- `stet-v1/`: Full V1 source tree, legacy test suite, configuration files, and rewrite notes.
- `workspace-2026-10-24/migration/`: Baseline inventories, bundles, patches, move plans,
  test logs, and verification scripts.
- `workspace-2026-10-24/repositories/`:
  - `v2.git/`: Preserved original V2 Git store.
  - `v2-acl-recovery/`: Relocated ACL backup manifests and scripts from 2026-10-17.
- `workspace-2026-10-24/v2-history/`: 28 untracked Gemini review files, retired root
  DeepSeek handoffs (`DEEPSEEK-HANDOFF-2026-10-20.md`, `DEEPSEEK-REVIEW-HANDOFF-2026-10-20.md`),
  and `.todo_base.md`.

---

## 7. Obsolete Artifact Recycling

In accordance with owner authorization, obsolete dependencies and build artifacts
were staged into `archive/workspace-2026-10-24/retired-artifacts/` (276,550 files, 81.25 GiB):
- V1 Python `venv/`, `.pytest_cache/`, `Crashpad` dumps, `logs/`, and old `dist/`.
- V2 build cache (`target/`, ~70 GiB).
- V2 historical `.runtime` test scratch and run dumps.
- Spike raw evidence images and CSV traces.

Removal was executed via PowerShell `Microsoft.VisualBasic.FileIO.FileSystem::DeleteDirectory`
with `SendToRecycleBin`. Space is physically reclaimed when the owner empties the bin.

---

## 8. Windows Directory Locks Diagnosed

Investigation into the earlier Windows `Access is denied` / `File in use` errors
on `D:/Projects/Software/Stet v2` resolved the inconclusive findings:
1. **Directory handle lock (`WinError 32`)**: Open file handles on
   `D:/Projects/Software/Stet v2/.semantic-index/stet-v2.sqlite` were held by
   background `egindex.py mcp` processes (PIDs 39568, 13128, etc.). These servers
   are external MCP background integrations that point to the old semantic index.
2. **Deletion denial (`WinError 5`)**: `D:/Projects/Software/Stet v2/.git` carried
   an explicit Deny Access Control Entry (`DeleteSubdirectoriesAndFiles, Write, Delete`)
   for SID `S-1-5-21-1866087194-2591246930-3456109950-2477610114` from an earlier
   Codex sandbox permissions lockdown.
- **Disposition**: V2 docs, dist, and tools were copied and hash-verified at the new root;
  `.git` metadata was preserved in `repositories/v2.git` and `v2.bundle`. The external
  `egindex` processes were flagged rather than killed, avoiding disruptions to other harnesses.

---

## 9. Verification & Test Evidence

Following consolidation and target re-basing, test suites were executed from the new root:
- **Rust core test suites** (`cargo test`):
  - `stet-v2-core`: 55 passed (0 failed).
  - `stet-v2-wire`: 2 passed (0 failed).
  - `stet-v2-store`: 108 passed (0 failed).
  - `stet-v2-import`: 27 passed (0 failed).
  - `stet-v2-update`: 167 passed (0 failed).
  - `stet-v2-native`: 158 passed (0 failed, 1 ignored).
  - `stet-v2-uia`: 54 passed (0 failed).
  - `stet-v2-engine`: 95 passed (0 failed, 12 ignored).
  - **Total Rust tests passed**: 566 passed, 0 failed.
- **Frontend tests**: 210 passed (`migration/frontend-tests.log`).
- **Evaluation Python tests**: 52 passed (`test_evaluation_tools.py`, `test_prompt_candidates.py`).
- **Packaging Python tests**: 29 passed (`test_dependency_notices.py`).
- **Prompt evaluation authoring**: Roundtrip authoring and verification passed across 25 arms.
- **Git working tree hygiene**: No private archives, bundles, logs, or unconsented data staged.
