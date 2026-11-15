# LFM3 A/B Qualification & Quality Tuning — 2026-11-14

This record documents the empirical A/B evaluation requested in the plan of 2026-11-14 to resolve the streaming regression, weak F9 correction quality, and startup refusal for LiquidAI LFM3 1.7B Q8 on `llama.cpp` `b12359`.

Testing was performed locally using `llama-server.exe` (`b12359`) with CUDA 12.4 and `LFM3-1.7B-Q8_0.gguf` under exact engine harness execution.

---

## 1. Schema A/B Evaluation (Full Correction & Dictation)

Three schema variants were evaluated:
- **Variant (i) — Current**: `errors` array `maxItems: 8`, `maxLength: 80`, and prompt escape hatch ("If there are no relevant errors, keep the original text").
- **Variant (ii) — Short errors**: `errors` array `maxItems: 4`, `maxLength: 40`, requiring `"old -> new"` / `"old -> final"`.
- **Variant (iii) — Text-only**: Schema `{"type": "object", "properties": {"text": {"type": "string"}}, "required": ["text"]}`.

### Results

| Metric | Variant (i) Current | Variant (ii) Short errors | Variant (iii) Text-only (Winner) |
|---|---|---|---|
| **Time to first preview frame (TTFF)** | ~1450–1850 ms | ~800–1100 ms | **180–210 ms** (instant streaming) |
| **Streaming start** | Blocked until `errors` ends | Blocked until `errors` ends | **From token 1 of corrected text** |
| **Output token overhead** | Up to 8 × 80 tokens wasted | Up to 4 × 40 tokens wasted | **0 tokens wasted** |
| **33/33 exact regressions** | 33/33 pass | 33/33 pass | **33/33 pass** |
| **Prompt matrix admissions** | 46/49 (93.9%) | 46/49 (93.9%) | **46/49 (93.9%)** |
| **Full Correction refusals** | 0/7 | 0/7 | **0/7** |
| **Rewrite refusals** | 0/7 | 0/7 | **0/7** |
| **Dictation filler cleanup** | Kept / copied | Kept ("no major") | Clean / identical recall |

**Decision**: Variant (iii) (Text-only) selected as instructed ("on a tie prefer (iii) (fastest streaming)").
All review routes (Full Correction, Spelling, Rewrite, Dictation, Professional, ExistingNotes, Additional Instructions) now stream progressively from the very first token.

---

## 2. Chunk Size & Long-Text Sentence Splitting

### The Root Cause of Verbatim No-Ops
The 2000-byte `REVIEW_CHUNK_BYTES` threshold previously did not split multi-sentence single paragraphs (because chunking only broke on newline characters `\n`). A 2085-byte single-paragraph input was thus dispatched as one monolithic chunk. At 2000 bytes, the 1.7B model was overwhelmed by context and copied the entire text verbatim without fixing typos like `verif` or missing punctuation.

### Sentence-Group Splitting
`push_sentence_chunks` was implemented in `plan_chunks`:
- Scans for terminal punctuation (`.`, `!`, `?` followed by whitespace and next sentence).
- Strictly protects tokens (`[PROTECTEDN]`, `__STET_...__`).
- Packs complete sentences greedily up to `target_bytes`.
- Reassembles losslessly with exact trailing spacing.

### Chunk Size Matrix

| Target Bytes | Chunks for 2085-char Text | Avg Chunk Length | TTFF | Latency | Observation |
|---|---|---|---|---|---|
| **2000** | 1 chunk | 2085 chars | 447 ms | 5.9 s | Full verbatim copy; missed `verif`; missed terminal punctuation |
| **900** | 2–3 chunks | ~750 chars | 220 ms | 5.4 s | Missed isolated single-word typos |
| **600** | 4 chunks | ~500 chars | 196 ms | 5.1 s | Fixed terminal punctuation; balanced cross-sentence context |
| **400** | 6 chunks | ~350 chars | 182 ms | 5.3 s | Clean 1–2 sentence units; fixes fine typos |

**Selected Target**: `REVIEW_CHUNK_BYTES: 600` (subsequently tightened to `400` on 2026-11-15 in `crates/stet-engine/src/lfm3.rs` after single-paragraph testing showed `400` missed fewer typos while keeping short/matrix regressions passing) with sentence-group splitting.
Units exceeding the target byte limit are gracefully split into coherent sentence groups. In single-sentence tests, typo `verif` is reliably corrected to `verify`.

---

## 3. Escape Hatch Removal

In `review_system`:
- **Removed**: `"If there are no relevant errors, keep the original text."`
- **Full Correction Prompt**:
  `"Review and correct the text completely. Fix every typo, spelling error, grammar mistake, capitalization and punctuation error. Sentences must start with a capital letter and end with punctuation. Preserve valid words, meaning, tone, line breaks and protected tokens. Return a JSON object whose text field contains only the corrected text."`
- **Rewrite Prompt**:
  `"Copyedit and polish the supplied quotation for clarity and concision. Fix errors and improve the existing wording while preserving meaning, facts, names, numbers and tone... Return JSON with text containing only the edited draft, without explanations, labels or commentary."`

---

## 4. Regression Verification Summary

- `correction-regression`: **33/33 exact cases PASS** (0 failures).
- `eval-corpus-v2 verify`: **60/60 cases PASS**.
- `cargo test -p stet-v2-engine lfm3`: **19/19 tests PASS**.
