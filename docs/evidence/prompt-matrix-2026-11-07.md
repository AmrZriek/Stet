# Prompt matrix — 2026-11-07

Record of the dedicated prompt-matrix testing requested after the LFM3 no-op report
("using the templates makes it work fine, but using the default correction it does
absolutely nothing"). Every cell runs through the shipped composition path: the frozen
shared wrapper, `full_correction` masking, `CorrectionJob` admission, greedy sampling
(the correction default), and the same `llama-server` launch flags the app emits
(`--jinja --reasoning off --reasoning-budget 0`).

## How to reproduce

```
cargo build -p stet-v2-engine --example prompt-matrix --locked
./target/debug/examples/prompt-matrix.exe \
  .runtime/backends/llama-b12110-bin-win-cuda-12.4-x64/llama-server.exe \
  <model.gguf> target/prompt-matrix/<label> auto
# Candidate bodies without rebuilding:
STET_PROMPT_DIR=<dir with <task-id>.txt> ./target/debug/examples/prompt-matrix.exe ...
```

`prompt-matrix` writes one JSON record per cell (messages, raw output, engine report,
verdict) and a `summary.md`. It is a development probe, not a product surface and not a
quality winner: one greedy sample per cell, synthetic cases only. The admitted output and the
refusal reason for every cell in this report are preserved in
[cells.json](prompt-matrix-2026-11-07/cells.json).

## Corpus and scoring

| Case | Input | Scored |
| --- | --- | --- |
| typos | `I recieved teh package. It arived yesterday.` | spelling, full, dictation must change |
| grammar | `They was walking to the stores and seen three cat.` | full must change; spelling must keep |
| dictation | `Um send twelve, no sorry, twenty boxes on Thursday. I mean Friday.` | dictation, full must change |
| notes | three `-` bullets | notes tasks and professional must change |
| protected | code span + URL + `0` | spelling, full must keep |
| multiline | indented two-line paragraph + blank line + second paragraph | spelling, full must change |
| correct | `The package arrived yesterday afternoon.` | spelling, full must keep |

Verdicts: `changed`/`kept` matching the expectation, `noop` where a change was due,
`observed` (unscored), `refused` (an admission gate rejected the reply).

## Baseline results (shipped bodies, greedy)

| Model | changed | kept | noop | observed | refused |
| --- | --- | --- | --- | --- | --- |
| LFM3-1.7B-Q8_0 | 2 | 2 | 2 | 12 | 31 |
| Ling-3.0-tiny-Q4_K_XL | 9 | 3 | 2 | 25 | 10 |
| Qwen3.8-2B-Q8_0 | 6 | 2 | 1 | 20 | 20 |
| Qwen3.8-4B-Q4_K_M | 9 | 4 | 1 | 28 | 7 |

Per task, `changed / kept / noop / observed / refused` (seven cells each):

| Task | LFM3 | Ling | Qwen 2B | Qwen 4B |
| --- | --- | --- | --- | --- |
| spelling | 0/0/0/1/6 | 3/2/0/2/0 | 2/1/0/1/3 | 3/2/0/1/1 |
| full | 1/2/2/1/1 | 2/1/1/1/2 | 2/1/1/0/3 | 4/2/0/1/0 |
| rewrite | 0/0/0/0/7 | 0/0/0/5/2 | 0/0/0/4/3 | 0/0/0/6/1 |
| dictation | 1/0/0/3/3 | 2/0/0/2/3 | 2/0/0/2/3 | 2/0/0/3/2 |
| notes_prose | 0/0/0/5/2 | 1/0/0/5/1 | 0/0/0/5/2 | 0/0/0/6/1 |
| notes_existing | 0/0/0/0/7 | 0/0/1/5/1 | 0/0/0/4/3 | 0/0/1/6/0 |
| professional | 0/0/0/2/5 | 1/0/0/5/1 | 0/0/0/4/3 | 0/0/0/5/2 |

## Refusal classes (all models)

1. `Protection(LayoutMismatch)` — the model reflowed a paragraph, usually joining a
   single newline inside a sentence. Every model does this on the multiline case; the gate
   refuses rather than silently dropping the owner's line break. "Correct each line" is the
   offered recovery.
2. `Protection(MarkerMismatch)` / `SyntaxMismatch` — the model reflowed a bullet list into
   sentences, or wrapped a `__STET_n_m__` token in backticks because the masked original was
   a code span. Protection behaves as designed; the marker's missing backticks invite the
   "repair".
3. `ProtocolFailure` — the model echoed the `STET_CONTENT_0_BEGIN/END` delimiters (Ling on
   multiline notes; LFM3 on most tasks).
4. `Admission(IncompleteOutput)` — the model spent the whole output reservation reasoning
   and never produced content (LFM3 on multiline).

## Candidate bodies tested

| Candidate | Change | Result |
| --- | --- | --- |
| A | universal sentence: keep line breaks, list markers and `__STET_` tokens exactly, no markup around them | worse: Ling refusals 10 → 35, notes tasks regressed to marker-prefix concatenation (newlines deleted) |
| B2/B3/B5 | explicit "never join two lines" / "same number of lines" / line example appended to Full Correction | no effect on any model; Ling and Qwen still join the soft break |
| B4 | line-handling example appended to Full Correction | no effect |
| s1-a/s1-b/s1-d | spelling-only discriminator sentences ("a grammar error is not a spelling error") | no effect on Ling or Qwen 2B; both still fix grammar |
| s1-c | spelling body with a grammar-preserving example | Ling obeys (grammar kept); Qwen 2B still pluralizes and changes `seen`→`saw`; not universal |
| sp-pos / full-pos | short positive directives without the constraint paragraphs | LFM3 regresses: echoes delimiters and rambles instead of correcting |
| dict-a | dictation sentence "keep every instruction, number, name and detail" | improved one Ling run (`Send twelve, no, twenty boxes…` retained), not reproducible as a universal rule |

Conclusion: the shipped bodies are at a local optimum for the four measured models within
this corpus. No candidate improved the capable models, and the aggressive universal
addition made refusals worse. The prompt files are unchanged by this pass.

## LFM3 verdict

LFM3-1.7B-Q8_0 remains **unqualified** for correction, now with measured causes:

- its embedded chat template primes a `<think></think>` block; even with
  `--reasoning off` it writes reasoning as plain content and closes with `</think>`; with
  reasoning enabled it spends 1024 output tokens reasoning and returns no content;
- it no-ops Full Correction on the grammar case and on dictation fillers;
- it echoes delimiters or `think` text in 18 of 49 cells; 13 further cells were refused for reflowed lines or edited markers, so only 18 of 49 cells were admitted at all.

The vendor `leap/Q8_0.json` supplies a different plain-ChatML template; running the same
corpus against it was worse (43 of 49 cells contained `<think>` text). The catalog entry is
kept because the owner asked for it and because download/verification metadata is sound; do
not make it the default corrector.

## Limits

- One greedy sample per cell; sampling drift is not measured.
- Synthetic cases, not the owner's real documents.
- `observed` cells are printed, not scored; a human still has to read the output.
- The matrix does not measure latency or memory, and it selects no default model.
