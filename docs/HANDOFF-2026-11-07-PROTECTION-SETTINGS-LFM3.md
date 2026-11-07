# Handoff 2026-11-07 — Protection Loosening, Review Refusal UI Overhaul, Models Settings Redesign, and LFM3 Matrix Tuning

Written for the next session/harness. Continues immediately from the investigation and root-cause analysis completed on 2026-11-07.

---

## 1. Executive Summary & Repository State

### 1.1 Context & Current State
- **Workspace**: `d:\Projects\Software\Stet` (Windows, PowerShell).
- **Rust Toolchain**: `+1.98.1-x86_64-pc-windows-msvc` (must always specify `cargo +1.98.1-x86_64-pc-windows-msvc ...`).
- **Live Published Build in Use**: `dist/build-6ac4809-20261107T163325` (PID `25652`).
- **Active User Profile**: `C:\Users\Amrzr\AppData\Local\Stet\V2\config.v2.json`.
- **Live Logs**: `C:\Users\Amrzr\AppData\Local\Stet\V2\logs\corrections.jsonl`, `events.jsonl`, and `C:\Users\Amrzr\AppData\Local\Stet\V2\history.v2.jsonl`.
- **Installed Runtime Assets**:
  - Backend: `D:\Projects\Software\Stet\.runtime\backends\llama-b12110-bin-win-cuda-12.4-x64\llama.exe` (and `llama-server.exe`)
  - LFM3 (1.85 GB): `E:\AI\LLM\LiquidAI\LFM3-1.7B-GGUF\LFM3-1.7B-Q8_0.gguf` (SHA-256: `8f6b24182258205e9e01e21f1f24a1f208c1e8115578825d202ce39976af20b6`)
  - Ling 3.0 Tiny (5.34 GB): `E:\AI\LLM\bloomer010\Ling-3.0-tiny-GGUF\Ling-3.0-tiny-UD-Q4_K_XL.gguf`
  - Qwen 2B (2.08 GB): `E:\AI\LLM\empero-ai\Qwen3.8-2B-Distill-GGUF\Qwen3.8-2B-Q8_0.gguf`
  - Qwen 4B (2.78 GB): `E:\AI\LLM\empero-ai\Qwen3.8-4B-Distill-GGUF\Qwen3.8-4B-Q4_K_M.gguf`

### 1.2 Uncommitted Working Tree
The working tree currently has verified changes from the earlier 2026-11-07 session:
- `crates/stet-desktop/src/main.rs`: Cold-start `load_on_capture` ordering (capturing selection before raising window/starting load), `HotkeyAction::ShowBusy` focus fix, error-state shortcut recovery.
- `crates/stet-native/src/transaction.rs`: Windowless UIA `hwnd == 0` fallback handling.
- `crates/stet-desktop/web/views/welcome.mjs`, `review.mjs`, `app.js`, `index.html`, `dev.html`: Welcome startup screen toggles & model autoload pause controls.
- `crates/stet-native-tests/`: Sidecar integration tests.
- `docs/STATUS.md`, `docs/TODO.md`: Status notes.

---

## 2. Issues to Implement & Detailed Technical Diagnosis

### Issue 1A: Syntax Error Refusal (`Protection(SyntaxMismatch)`) & Protection Loosening

#### Problem
User screenshot (`media_1794062647340_76ed9d9a.png`) showed capture failing with:
`"The model's output was rejected: it changed the document's formatted syntax or markup. Nothing was replaced and your original is retained."` (`Protection(SyntaxMismatch)`).

#### Root Cause (in `crates/stet-core/src/protection.rs`)
In `corrections.jsonl` lines 52 and 53:
- The user captured a 2-line plain text passage of 554 characters. Line 1 had 2 leading spaces (`"  "`) + 343 chars of text + `\n` + 208 chars on line 2.
- Delimited user prompt length was 594 chars (`554 + 40` chars of `__STET_CONTENT_0_BEGIN/END__`). There were **zero** `__STET_` protected markers in `document.masked()`.
- `markdown_spans(source)` (`crates/stet-core/src/protection.rs:346-392`) treats any byte range not emitted as `Event::Text | Event::Html | Event::InlineHtml` as a non-prose span. `pulldown_cmark` omits leading spaces at the start of a paragraph (`"  "`) and softbreaks (`\n`) from `Event::Text`.
- In `full_correction()` (`crates/stet-core/src/protection.rs:655`), whitespace spans are stripped before creating `__STET_` markers (`spans.retain(|span| !original.get(span.clone()).is_some_and(whitespace_only))`).
- **However**, `syntax_signature(source)` (`crates/stet-core/src/protection.rs:450-459`) calls `markdown_spans(source)` and passes each span through `signature_token(&source[span])` **without** filtering out whitespace-only spans or empty tokens.
- For a whitespace-only span (`"  "` or `"\n"`), `signature_token` returns `""` (empty string). `syntax_signature(original)` returned `vec!["", ""]` (one empty token for `"  "`, one for `"\n"`).
- When the model corrected typos, it naturally trimmed the 2 leading spaces on line 1. `syntax_signature(&result)` returned `vec![""]`.
- `reconstruct_inner` checked `&syntax_signature(&result)? == expected`. `vec![""] != vec!["", ""]` triggered a false `ProtectionError::SyntaxMismatch` on plain text with zero markup!

#### Required Fix
1. In `crates/stet-core/src/protection.rs`:
   - Update `syntax_signature` and `xml_signature` to filter out whitespace-only spans and empty tokens:
     ```rust
     fn syntax_signature(source: &str) -> Result<Vec<String>, ProtectionError> {
         let mut spans = xml_spans(source)?;
         spans.extend(markdown_spans(source)?);
         spans.extend(ENTITIES.find_iter(source).map(|m| m.range()));
         spans.sort_by_key(|span| (span.start, span.end));
         Ok(spans
             .into_iter()
             .filter(|span| !source.get(span.clone()).is_some_and(whitespace_only))
             .map(|span| signature_token(&source[span]))
             .filter(|token| !token.is_empty())
             .collect())
     }
     ```
   - In `reconstruct_inner` / `validate_edit_inner`: when `expected.is_empty()` or the document has no protected syntax atoms, ordinary whitespace trimming or punctuation normalization must never trigger `SyntaxMismatch`.
2. Loosen layout checks where appropriate:
   - In `reconstruct_inner`, ensure trailing/leading whitespace differences don't fail `LayoutMismatch`.
   - Add unit tests in `crates/stet-core/tests/protection.rs` for:
     - Plain text with leading indentation (`"  hello\nworld"`).
     - Text with soft line breaks and multiple whitespace runs.
     - Model trimming leading spaces while fixing typos.

---

### Issue 1B: Failed Review Menu UI Overhaul

#### Problem
User statement: *"and also, that failed menu is hedious and its hard to read anything off of it"*.

#### Defects Identified
1. **Vertical Crushing of Refused Output**:
   - In `crates/stet-desktop/web/styles.css` / `style.css`:
     `.review-document.is-placeholder` applies `display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 10px; text-align: center; padding: 24px`.
     Inside it, `.rejected-preview` is constrained by `max-height: 132px` (and in media queries down to `76px`).
     When the window is 760x560, the large red `.refusal` card below `.review-document` squishes `.review-document.is-placeholder` so `.rejected-preview` becomes a tiny slit showing half a line with an awkward inner scrollbar.
   - **Fix**: In `rejected` and `cancelled` states, do not center-align with 24px padding. Allow `.review-document` to display the rejected output cleanly, left-aligned, filling the available vertical space with comfortable font size and line height, using a single document-level scrollbar.
2. **Three-fold Repetition & Action Button Duplication**:
   - The refusal error paragraph (e.g. 204 characters) currently appears:
     1. Inside `#review-refusal-reason`.
     2. In `#review-diff` as `.pane-note`.
     3. Verbatim in the bottom `#status-line`.
   - Action buttons in `.refusal .btn-row` (`Rerun from original`, `Copy original`, `Discard review`) duplicate the footer buttons (`Copy original`, `Rerun`, `Discard`).
   - **Fix**: Follow `modern-web-guidance` accessible error alert guidelines. Present the error callout as a compact, clean banner. Display the reason in the banner, keep the status line concise ("Correction refused" or phase name), and remove redundant button duplicates.
3. **Tailwind CSS Utility Class Pollution in Capture Provenance**:
   - In `crates/stet-desktop/web/views/review.mjs` (`captureNoteOf`):
     `var control = [controlType, textOr(info.className)].filter(Boolean).join(" · ");`
     When capturing from web/Electron apps, `className` is a huge Tailwind class string:
     `ComboBox · max-h-[300px] rounded-md cursor-text overflow-y-auto leading-6 p-2 outline-none transition-all duration-100 text-sm pointer-coarse:text-base`
   - **Fix**: Sanitize `className` in `crates/stet-desktop/web/views/review.mjs` (and `crates/stet-native/src/transaction.rs`). If `className` contains spaces, brackets (`[`), colons (`:`), or exceeds 32 characters, omit it or keep only standard Win32/framework control class names.

---

### Issue 2: Settings -> Models Redesign, Backend Auto-Detection / Fallback, & LFM3 in Catalog

#### Problem
User statement:
- *"the settings panel for choosing the model is odd; there’s a download model and backend menu right under it which can be mistaken for a menu to choose the models—that needs to be at the bottom under a submenu for download other models"*
- *"backend should always be auto detect or have both as a fallback in case GPU isn’t available. This isn’t user-facing things."*
- *"As for the models, it’s missing LFM 3 from there. Please investigate further and fix these issues."*

#### Actions Required
1. **Settings -> Models UI Layout**:
   - In `crates/stet-desktop/web/index.html` and `crates/stet-desktop/web/dev.html`:
     - Move `#model-downloads` and all download controls to the very bottom of `#settings-models`, enclosed in a `<details class="model-downloads-section"><summary>Download other models & backends</summary> ... </details>`.
     - At the top of `#settings-models`, create a clear, primary active model selector (e.g. `<select id="model-active-select">`) that populates known local models (Ling, LFM3, Qwen 2B, Qwen 4B, and recents) so the user can easily switch active models with a single click.
     - Maintain strict structural parity between `index.html` and `dev.html` (verified by `node crates/stet-desktop/web/tests/run.mjs` / `structural.test.mjs`).
2. **Backend Auto-Detection & Automatic Fallback**:
   - Backend device defaults to `"auto"`.
   - Remove/hide the user-facing device selection dropdown (`Auto`, `CPU`, `CUDA`) from the primary model setup UI (keep it internal/automatic; preserve in debug/advanced if needed).
   - In backend launching (`crates/stet-desktop/src/main.rs` / `hardware.rs`):
     - If CUDA is requested or auto-selected, and the backend fails to initialize CUDA or reports 0 VRAM / crash, automatically fallback to CPU mode (retry launch with CPU device flags) rather than leaving the user in an unrecoverable error state.
3. **Add LFM3 to Artifact Catalog (`crates/stet-desktop/src/artifact_catalog.rs`)**:
   - Add `lfm3-1.7b` to `artifact_catalog::MODELS`:
     ```rust
     ModelArtifact {
         id: "lfm3-1.7b",
         role: ModelRole::Challenger,
         repository: "LiquidAI/LFM3-1.7B-GGUF",
         base_model: "LiquidAI/LFM3-1.7B",
         revision: "f45005c56c20188ef77926c45ea55ddda6f96cfb",
         file_name: "LFM3-1.7B-Q8_0.gguf",
         source_url: "https://huggingface.co/LiquidAI/LFM3-1.7B-GGUF/resolve/f45005c56c20188ef77926c45ea55ddda6f96cfb/LFM3-1.7B-Q8_0.gguf",
         expected_bytes: 1_846_238_496,
         expected_sha256: "8f6b24182258205e9e01e21f1f24a1f208c1e8115578825d202ce39976af20b6",
         redirect_hosts: HF_HOSTS,
         license_label: "LFM Open License (model-card label)",
         license_reference: "https://huggingface.co/LiquidAI/LFM3-1.7B-GGUF/blob/f45005c56c20188ef77926c45ea55ddda6f96cfb/README.md",
         provenance_references: &[
             "https://huggingface.co/LiquidAI/LFM3-1.7B-GGUF/tree/f45005c56c20188ef77926c45ea55ddda6f96cfb",
             "https://huggingface.co/LiquidAI/LFM3-1.7B",
         ],
     }
     ```
   - Add `lfm3-1.7b` sampling preset in `sampling_preset()`: `(0.0, 1, 1.0, 0.0)` or `(0.1, 50, 0.9, 0.0)`.
   - Update `dev-mock.js`, `crates/stet-desktop/tests/artifact_catalog.rs`, and `downloads_contract.rs` to include the new catalog entry.

---

### Issue 3: Dedicated Prompt Matrix Testing & Universal Prompt Tuning

#### Problem
User statement:
*"As for LFM, using the templates makes it work fine, but using the default correction it does absolutely nothing. This is concerning, and I think you have to run a dedicated matrix testing lfm on the set of paragraphs to correct and then keep fine tuning each prompt for all modes and for all the templates little by little until you get something that achieves the desired results, try keeping that iunviersal so test again with ling and qwen 2b and 4b as reference once you think you're at a good spot."*

#### Root Cause Analysis
- In `corrections.jsonl`:
  - `Dictation Cleanup` (`BASE-V1-DICTATION`) worked reliably on LFM3.
  - `Full Correction` (`BASE-V1-FULL`) and `Spelling Only` (`SOL-S1`) resulted in exact no-ops (input returned 100% unchanged).
- Why?
  - `BASE-V1-FULL` (`crates/stet-core/prompts/base-v1-full.txt`):
    `"Make the smallest edits needed. Preserve the author's meaning... Do not add new ideas, remove ideas, summarize, or make optional style changes. If the text is already correct, return it unchanged."`
  - `SOL-S1` (`crates/stet-core/prompts/sol-s1.txt`):
    `"If a word could be intentional, leave it. Return the text unchanged when nothing needs fixing."`
  - Small 1.7B parameter models (like LFM3) over-index on negative constraints and "return it unchanged", defaulting to copying the input text verbatim.
  - In contrast, `BASE-V1-DICTATION` uses active, positive directives:
    `"Fix speech disfluencies: remove filler words... Correct all spelling, grammar, punctuation, and capitalization errors."`

#### Testing Matrix Execution Plan
1. **Target Models**:
   - `LFM3-1.7B-Q8_0.gguf` (`E:\AI\LLM\LiquidAI\LFM3-1.7B-GGUF\LFM3-1.7B-Q8_0.gguf`)
   - `Ling-3.0-tiny-UD-Q4_K_XL.gguf` (`E:\AI\LLM\bloomer010\Ling-3.0-tiny-GGUF\Ling-3.0-tiny-UD-Q4_K_XL.gguf`)
   - `Qwen3.8-2B-Q8_0.gguf` (`E:\AI\LLM\empero-ai\Qwen3.8-2B-Distill-GGUF\Qwen3.8-2B-Q8_0.gguf`)
   - `Qwen3.8-4B-Q4_K_M.gguf` (`E:\AI\LLM\empero-ai\Qwen3.8-4B-Distill-GGUF\Qwen3.8-4B-Q4_K_M.gguf`)
2. **Target Tasks**:
   - `spelling` (`sol-s1.txt`)
   - `full` (`base-v1-full.txt`)
   - `rewrite` (`base-v1-rewrite.txt`)
   - `dictation` (`base-v1-dictation.txt`)
   - `notes_prose` (`sol-n1a.txt`)
   - `notes_existing` (`sol-n1b.txt`)
   - `professional` (`sol-p1.txt`)
3. **Test Paragraph Corpus**:
   - Standard typos/spelling: `"I recieved teh package. It arived yesterday."`
   - Grammar & agreement: `"They was walking to the stores and seen three cat."`
   - Spoken transcript: `"Um send twelve, no sorry, twenty boxes on Thursday. I mean Friday."`
   - Rough notes: `"- budget due friday\n- amr calls vendor\n- priya review"`
   - Protected tokens: `"Check \`my_variable\` at https://example.test/status with exit code 0."`
   - Multiline prose: 2 paragraphs with indentation and blank lines.
   - Already-correct text: `"The package arrived yesterday afternoon."` (must remain unchanged without hallucination).
4. **Harness Tool**:
   - Run via a dedicated scratch script or Rust test binary (expanding `crates/stet-engine/examples/full-smoke.rs` or `integration-smoke.rs`).
   - Tune prompts in `crates/stet-core/prompts/*.txt`:
     - Balance positive correction commands with constraint instructions.
     - Avoid over-inhibiting phrases like *"If a word could be intentional, leave it"* that trigger small model no-ops.
   - When prompts are finalized, update frozen SHA-256 hashes in `crates/stet-core/tests/tasks.rs` and verify all tests pass.

---

## 3. Step-by-Step Implementation Sequence for Resuming Agent

1. **Step 1: Fix Protection & Syntax Rejection (`crates/stet-core/src/protection.rs`)**
   - In `syntax_signature` and `xml_signature`, filter out whitespace spans and empty tokens.
   - Ensure plain text trimming/casing edits never produce false `SyntaxMismatch` errors.
   - Add regression tests in `crates/stet-core/tests/protection.rs`.
   - Run `cargo +1.98.1-x86_64-pc-windows-msvc test -p stet-v2-core --test protection`.

2. **Step 2: Redesign Review Refusal View & Sanitize Capture Note**
   - In `crates/stet-desktop/web/views/review.mjs`:
     - Sanitize `info.className` in `captureNoteOf`.
     - Simplify refusal rendering model to avoid duplicating the 204-char message.
   - In `crates/stet-desktop/web/styles.css`:
     - Fix `.review-document.is-placeholder` and `.rejected-preview` so refused output is full-height, readable, and non-crushed.
     - Style the refusal banner cleanly.
   - Run `node crates/stet-desktop/web/tests/run.mjs`.

3. **Step 3: Redesign Settings -> Models UI, Add LFM3, and Implement Backend Auto-Fallback**
   - In `crates/stet-desktop/src/artifact_catalog.rs`:
     - Add `lfm3-1.7b` entry and sampling preset.
   - In `crates/stet-desktop/web/index.html` and `dev.html`:
     - Move download files into a `<details class="model-downloads-section"><summary>Download other models & backends</summary>...</details>` at the bottom.
     - Add active model switcher at top.
   - In `crates/stet-desktop/src/main.rs` / `hardware.rs`:
     - Ensure backend defaults to `auto`, auto-falling back to CPU on CUDA launch failure.
   - Run `node crates/stet-desktop/web/tests/run.mjs` and `cargo +1.98.1-x86_64-pc-windows-msvc test -p stet-v2-desktop`.

4. **Step 4: Prompt Matrix Testing & Universal Prompt Tuning**
   - Create test matrix harness against `llama-server.exe` (`b12110`).
   - Run LFM3 across all 7 tasks on the test paragraph set.
   - Iteratively tune `base-v1-full.txt`, `sol-s1.txt`, and other prompts as needed until LFM3 actively corrects errors instead of no-opping.
   - Validate tuned prompts against Ling-3.0-tiny, Qwen 2B, and Qwen 4B for universal compatibility.
   - Update frozen prompt hashes in `crates/stet-core/tests/tasks.rs`.
   - Run `cargo +1.98.1-x86_64-pc-windows-msvc test --workspace --locked`.

5. **Step 5: Full Verification, Rebuild, Publish & Status Updates**
   - Check formatting: `cargo +1.98.1-x86_64-pc-windows-msvc fmt --all -- --check`.
   - Check clippy: `cargo +1.98.1-x86_64-pc-windows-msvc clippy --workspace --all-targets --locked -- -D warnings`.
   - Build release: `cargo +1.98.1-x86_64-pc-windows-msvc build --release --workspace --locked`.
   - Publish build: `tools/release/publish-build.ps1` and point shortcuts: `tools/release/point-shortcuts.ps1`.
   - Rebuild semantic index: `E:/AI/eg2-index/.venv/Scripts/python.exe -B E:/AI/Harness/tools/build_corpora.py stet`.
   - Update `docs/STATUS.md` and `docs/TODO.md`.

---

## 4. Key Constraints & Policies
- **File Deletion**: Never delete files permanently (`Remove-Item`, `del`, `rm`, `unlink` forbidden).
- **Rust Toolchain**: Use `+1.98.1-x86_64-pc-windows-msvc`.
- **Structural HTML Parity**: `dev.html` must match `index.html` structure (enforced by `web/tests/structural.test.mjs`).
- **Modern Web Guidance**: Apply content-first noise reduction and accessible alerts; include `### Modern Web Guidance` disclosure in final responses involving web changes.

---

## 5. Outcome (this session)

1. **Protection** — `syntax_signature`/`xml_signature` now drop whitespace-only span tokens, and the
   document BOM/leading-blank-line boundary is restored (including an echoed BOM without its blank
   lines) instead of refused. `break_runs` still refuses merged/added breaks. Regression tests cover
   the owner case, reindentation, a four-space code-block change, CRLF and the boundary.
2. **Refusal review** — banner above the document, `role=alert`, one compact reason, document-sized
   refused text with one scrollbar, the footer owns Rerun/Copy/Discard, the status line is one short
   phrase (and keeps the real cause when a correction is still on screen), `captureInfo.className` is
   filtered, and `dev.html?scenario=refused` renders the state. Checked at 760x560 and 620x480.
3. **Models settings** — the page opens on Model in use (one `#model-active-select` showing the model
   in use, recents with missing files disabled, one click adopts), and downloads/presets moved into a
   collapsed `<details id="model-downloads">` at the bottom. The device select is gone; the automatic
   fallback is described on `#backend-device-state`. `lfm3-1.7b` is in the catalog with the verified
   revision `cd0c74c575b5c416f3011b5b4c298077f26ca8c2` (the handoff's `f45005c5...` is the template
   digest, not a commit) and the LFM Open License v1.0 label; the pinned bytes/sha match the local file.
   `start_cancelable_request` retries on CPU when a stored `cuda` request meets a server with no
   usable device, and records `fell_back_to_cpu`.
4. **Prompt matrix** — `crates/stet-engine/examples/prompt-matrix.rs` plus
   `docs/evidence/prompt-matrix-2026-11-07.md` (per-cell `cells.json`). Four models x seven tasks x
   seven cases: shipped bodies are a local optimum; 14 candidates either did nothing on the capable
   models or worsened refusals, so no prompt file changed. LFM3 stays unqualified with measured causes:
   18 of 49 cells echo delimiters/`think` text, 13 refuse reflowed lines or edited markers, and it
   no-ops grammar; with reasoning enabled it spends the whole budget without content.
5. **Verification** — `cargo fmt`, `cargo clippy --workspace --all-targets`, `cargo test --workspace`
   (1005 passed, 0 failed, 20 ignored), `node crates/stet-desktop/web/tests/run.mjs` (250 passed), and an
   independent review subagent (all must-fix and should-fix findings applied). `rust-toolchain.toml` pins
   1.98.1 because the default toolchain on this machine cannot build. The release build was produced from
   this commit and published with `tools/release/publish-build.ps1` (the immutable build id is named by
   `dist/current.json`); `point-shortcuts.ps1` repointed the owner shortcuts, and the shared `stet`
   semantic corpus was rebuilt after the docs changed. Evidence:
   `docs/evidence/prompt-matrix-2026-11-07.md`, `docs/evidence/hardware-fallback-2026-11-07.json`.
