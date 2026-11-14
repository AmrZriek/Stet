# Session Handoff — 2026-11-13 (LFM3 Eval & Refinement, Default Model Switch, `llama.cpp` v1 `b12359`, Release Build)

**Workspace:** `d:\Projects\Software\Stet` (dirty working tree — do **not** commit unless explicitly requested; never permanently delete files; always run Cargo as `cargo +1.98.1-x86_64-pc-windows-msvc ...`; follow Ponytail rules and `C:/Users/Amrzr/.agents/AGENTS.md`; never touch `fixtures/eval-confirmation-2026-10-18` or `%LOCALAPPDATA%\Stet\V2`).

---

## 1. What Is Completed & Verified

### A. `llama.cpp` v1.0.0 (`b12359`) Upgrade
- Audited `b12110 -> b12359` (`v1.0.0`) changelog/diff (`--defrag-thold` removed, loopback Host/Origin checks compatible with `reqwest`, dual `json_schema` parsing).
- Fixed `Get-GitHubToken` in `tools/backend/backend-common.ps1` and ran `verify-backend-release.ps1 -Tag b12359 -UpdateCatalog -AcceptExtractionBounds` (`EXIT=0`; matrix `55 passed, 0 failed`).
- Updated `crates/stet-desktop/src/artifact_catalog.rs`, `crates/stet-desktop/src/downloads.rs`, tests, `web/dev-mock.js`, `actions.test.mjs`, `tools/release/publish-build.ps1`.
- Extracted CUDA backend ready at:
  `D:\Projects\Software\Stet\.runtime\backends\llama-b12359-bin-win-cuda-12.4-x64\llama-server.exe`
- Models on disk:
  - `E:\AI\LLM\LiquidAI\LFM3-1.7B-GGUF\LFM3-1.7B-Q8_0.gguf`
  - `E:\AI\LLM\bloomer010\Ling-3.0-tiny-GGUF\Ling-3.0-tiny-UD-Q4_K_XL.gguf`
  - `E:\AI\LLM\empero-ai\Qwen3.8-2B-Distill-GGUF\Qwen3.8-2B-Q8_0.gguf`
  - `E:\AI\LLM\empero-ai\Qwen3.8-4B-Distill-GGUF\Qwen3.8-4B-Q4_K_M.gguf`

### B. LFM3 Official GGUF / Metadata Inspection
Direct GGUF metadata inspection on `LFM3-1.7B-Q8_0.gguf`:
- `general.architecture = lfm3`
- `general.sampling.temp = 0.1` (`0.10000000149011612`)
- `general.sampling.top_k = 50`
- `general.sampling.penalty_repeat = 1.1` (`1.100000023841858`)
- `llama-server b12359` `/props` fills omitted fields with `top_p: 0.95`, `min_p: 0.05`, `repeat_last_n: 64`.
- Note: Current desktop defaults still use greedy `(0.0, 1, 1.0, 0.0)` in `artifact_catalog::sampling_preset(LFM3_MODEL_ID)` and `settings_store.rs`.

### C. LFM3 Protocol & Routing Work In Progress (`stet-core` + `stet-engine`)
Files edited so far (uncommitted):
1. `crates/stet-core/src/correction.rs`:
   - Added `CorrectionJob::instruction_body(&self) -> &str` returning the configured instruction body (`Builtin`, `Override`, `Custom`, or `Evaluation`).
2. `crates/stet-engine/src/lib.rs` (line ~1373):
   - Switched dispatch from `lfm3::task(...)` (which only handled untouched `FullCorrection | Spelling | Rewrite`) to `if lfm3::supports(&self.template_sha256) { self.correct_lfm3(job, identity, sampling, each_line, &mut display, reset).await }`.
3. `crates/stet-engine/src/context_tests.rs`:
   - Updated `structured_words` (lines ~315-343) to handle both `"words": [...]` and `"words": {...}`.
   - Updated line ~382 (`lfm3_sends_the_measured_schema_and_only_previews_decoded_text`) from `completions.len() == 2` to `1` + `report["correction_route"] == "whole"`.
4. `crates/stet-engine/src/lfm3.rs`:
   - **Important:** Iteration 3 edits were JUST applied to `lfm3.rs` at pause time and have **NOT YET BEEN COMPILED OR TESTED**!
   - Key changes in `lfm3.rs`:
     - Routes ALL tasks (`Spelling`, `FullCorrection`, `Rewrite`, `Dictation`, `Professional`, `ExistingNotes`, `NotesProse`) plus `Options::custom`, `Options::override_instructions`, `Options::evaluation_candidate`, and `additional_instruction` through `lfm3-edit-json-v1` (never falling back to raw `STET_CONTENT_0_BEGIN` delimiters).
     - Paragraph-aware chunking (`plan_chunks`) replacing unconditional `each_line` (keeps soft line breaks together inside paragraphs, reduces `EV-011` from 22 chunks / 25.7s to 4 chunks / 17.2s and `EV-012` from ~110 chunks / 183.7s to 19 chunks / 105.9s, preserves `\r\n\r\n` and `  \r\n` losslessly via `normalize_breaks`/`restore_breaks`, plus per-chunk line-by-line fallback if a multi-line review chunk hits `ProtocolFailure`/`IncompleteOutput`/`LayoutMismatch`/`MarkerMismatch`; preserves `each_line == true` when explicitly requested).
     - `WireText` also detaches pure XML edge blocks (`</row>...<cell>`, `<doc...><text>` / `</text><data>...</doc>`).
     - Dedicated `notes_format()` (`{"notes": "..."}`) + `"source_prose"` user key for `NotesProse`.
     - Iteration 3 (just written, **untested**): switched `Spelling` user map values from `""` (which caused `"Parcel": "\",\n"` in baseline `SM-01`) / array `ordered` (which caused `"monde" -> "world"` and missed `TEH`) to `null` map values `{"TEH":null,...}` with `words_system` preserving non-English & British variants (`"organised":"organised"`); restored stronger `"First list each ... in errors"` CoT + positive wording for `Dictation`/`Professional`/`ExistingNotes`/`Rewrite`/`NotesProse`.

---

## 2. Observed Baseline vs Iteration 2 Results (All Under `.runtime/scratch/lfm3-eval-20261113/`)

| Suite | Baseline (`v1`) | Iteration 2 (`v3`, before just-applied Iteration 3) | Notes |
|---|---|---|---|
| `stet-v2-core` + `stet-v2-engine --lib` | passed | `97 passed, 0 failed, 13 ignored` | Iteration 3 **not yet compiled/tested** |
| `correction-regression` default (9) | `8/9` (`content_as_data` failed) | `9/9 PASS` | Re-verify after Iteration 3 |
| `correction-regression` `lfm3-edit-cases.json` (24) | `24/24 PASS` | `19/24` (5 regressions: `full_markup`, `spelling_case`, `spelling_unicode`, `rewrite_question`, `rewrite_source_request`) | Addressed in untested Iteration 3 |
| `prompt-matrix` (49 cells) | `18 refused` | `49/49 admitted, 0 refused` | Quality bugs seen in `011/025` trailing `}`, `029/034` "silently fixed" pink elephant, `036/039/043/045` no-ops |
| `eval-corpus-v2` (48 cases) | `35 admitted, 12 engine_error, 1 selection_refused` | `47 admitted, 0 engine_error, 1 selection_refused (EV-041)` | `EV-012` mismatches frozen `overflow_refusal` expectation (documented in `docs/evidence/h3-development-2026-10-20.md`); `EV-020/022/023/025/026/028/035/042` still had `errors: []` no-ops -> addressed in untested Iteration 3 |
| `small-model-probe-2026-10-20` (`SM-01..16`) | `baseline-greedy` & `baseline-sampled-t0.1` complete (`001..032.json` in `baseline-sm-probe`) | Not yet re-run on v2/v3 | Must evaluate on Iteration 3 + sampling arms! |

---

## 3. Exact Remaining Steps

1. **Compile & Test Iteration 3 (`lfm3.rs`) First**:
   - Run `cargo +1.98.1-x86_64-pc-windows-msvc test --locked -p stet-v2-core -p stet-v2-engine --lib`.
   - Run CUDA evals against `llama-server b12359` + `LFM3-1.7B-Q8_0.gguf`:
     - `correction-regression` default (`9/9`) and `crates/stet-engine/tests/fixtures/lfm3-edit-cases.json` (`24/24`)
     - `prompt-matrix` (49 cells) — inspect every output (`001..049`) for prompt-following, zero trailing `}` (`011/025`), zero pink-elephant meta-notes (`029/034`), real edits on `typos`/`grammar`/`dictation`/`notes_existing`/`professional`/`rewrite`/`notes_prose`
     - `eval-corpus-v2` (48 cases) — verify `EV-020..028` (`Professional` & `Dictation`), `EV-033..040/048` (`ExistingNotes`), `EV-029..032` (`NotesProse`), `EV-042..047`
     - `SM-01..SM-16` (`fixtures/small-model-probe-2026-10-20`) + **custom templates (`Options::custom`), overridden tasks (`Options::override_instructions`), and `additional_instructions`**!
2. **Sampling Ablation & Locking Official LFM3 Settings**:
   - Test `LFM3-1.7B-Q8_0` across:
     - greedy `(0.0, 1, 1.0, 0.0)`
     - official LiquidAI `(0.1, 50, 1.0, 0.0)`
     - official + `llama.cpp` GGUF defaults `(0.1, 50, 0.95, 0.05)` (note GGUF embeds `repeat_penalty = 1.1`)
   - Check multi-model non-regression on `Ling-3.0-tiny-UD-Q4_K_XL.gguf`, `Qwen3.8-2B-Q8_0.gguf`, and `Qwen3.8-4B-Q4_K_M.gguf` (`correction-regression` + `prompt-matrix`).
   - Lock the winning LFM3 sampling preset in `crates/stet-desktop/src/artifact_catalog.rs` (`sampling_preset(LFM3_MODEL_ID)`), `crates/stet-desktop/src/settings_store.rs` (`default_document()`), `crates/stet-desktop/web/dev-mock.js`, and tests (`tests/artifact_catalog.rs`, `tests/host_surfaces.rs`).
3. **Make LFM3 (`lfm3-1.7b`) the Default Model (with Ling + Qwen3.8 2B & 4B Selectable)**:
   - Update `crates/stet-desktop/src/main.rs:5028` (`QWEN2B_MODEL_ID` -> `LFM3_MODEL_ID`), `artifact_catalog.rs` / `downloads.rs` / `web/views/settings.mjs` / `welcome.mjs` / `web/dev-mock.js` (check `ModelRole` or default recommendation UI so `lfm3-1.7b` is clearly the default recommended model while keeping `ling-challenger`, `qwen2b-family`, `qwen4b-family` selectable).
   - Update affected tests in `crates/stet-desktop/tests/{artifact_catalog,downloads_contract,host_surfaces}.rs` and `crates/stet-desktop/web/tests/*.test.mjs`.
4. **Full Verification Suite**:
   - `cargo +1.98.1-x86_64-pc-windows-msvc fmt --all -- --check`
   - `cargo +1.98.1-x86_64-pc-windows-msvc clippy --workspace --all-targets --locked -- -D warnings`
   - `cargo +1.98.1-x86_64-pc-windows-msvc test --workspace --locked`
   - `node --test crates/stet-desktop/web/tests/*.test.mjs`
   - `pwsh -NoProfile -File tools/backend/check-backend-release.ps1` (and any `docs/check` scripts in `tools/`)
5. **Docs, Evidence, RAG & Release Build**:
   - Update `context.md`, `docs/STATUS.md`, `crates/stet-desktop/UI-CONTRACT.md` (if touched), `docs/contracts/PROMPT-ENGINEERING-REVIEW.md`, and add dated evidence under `docs/evidence/` covering `llama.cpp` v1 (`b12359`) + LFM3 eval/refinement + multi-model verification.
   - Rebuild release workspace & publish:
     - `cargo +1.98.1-x86_64-pc-windows-msvc build --release --workspace --locked`
     - `pwsh -NoProfile -File tools/release/publish-build.ps1 -AllowDirty` (and verify Inno installer if applicable).
   - Run isolated WebView2 CDP smoke verification (`verify-stet-native-surface` skill) without touching `%LOCALAPPDATA%\Stet\V2`.
   - Rebuild `egindex` `stet` corpus & re-index `codebase-memory-mcp`, and ensure no lingering `llama-server` processes remain.
