# Chunking Benchmark — Harness

Status: DRAFT
Purpose: reproduce the live measurement that decides the V2 chunking policy (arm choice + chunk size + slot count) for long inputs.

## Sources (V1, cited so they can be re-found after `stet/` is deleted)

| What the harness reuses verbatim | Citation | Distinguishing text |
|---|---|---|
| Inline hazard masking regex (URL / email / path / code masking → `__STET_PROTECTED_N__`) | `stet/core/text_utils.py:19-33` | `_INLINE_HAZARD_RE = re.compile(` … `(?:https?://\|ftp://\|ssh://\|file:///)\S+` |
| Sentence+newline chunker used by the patch pipeline | `stet/core/text_utils.py:1150-1248` | `def _chunk_text_by_sentences(text: str, max_words: int)` |
| Sentence boundary split pattern | `stet/core/text_utils.py:1146` | `_SENTENCE_BOUNDARY_SPLIT_RE = re.compile(r"((?<=[.!?])\s+\|\n+)")` |
| Prompt wrapper (structural rules) | `stet/core/text_utils.py:1619-1650` | `def _wrap_correction_prompt(` … `_REWRITE_STRUCTURAL_RULES if mode_index >= 2 else _STRUCTURAL_RULES` |
| Chat message construction (`CONTENT_BEGIN`/`CONTENT_END`) | `stet/llm/messages.py:82-104` | `wrapped = f"{CONTENT_BEGIN}\n{content}\n{CONTENT_END}"` |
| System prompt text for full correction | `stet/constants.py:371-381` | `"Correct the text completely without stylistically rewriting it."` |
| Server argv shape | `stet/llm/model_manager.py:771-820` | `"--reasoning", "off", "--reasoning-budget", "0"` |
| Per-chunk request payload + output budget formula | `stet/llm/model_manager.py:2180-2223` | `max_tokens = min(max(int(est_input_tokens * 3.0) + 128, 512), 2048)` |
| Token estimator | `stet/llm/model_manager.py:273-286` | `_estimate_tokens` → `int(words * 1.5)` |
| Sentinel alias + recovery | `stet/core/text_utils.py:697-755` | `def recover_sentinels(corrected: str, expected: list[str])` |
| Failure detector under test | `stet/core/text_utils.py:1739-1770` | `def _is_refusal_or_empty(corrected: str, original: str)` |
| Meta-commentary detector under test | `stet/core/text_utils.py:351-401` | `def contains_meta_commentary(text: str)` |
| Prior (unscored) chunk sweep | `scripts/benchmark_chunk_size.py:100-140` | `chunk_sizes = [30, 45, 60, 80, 100, 120, 150]` |
| Prior measured claim this benchmark tests | `docs/archive-2026-09-13/V2_RUST_REWRITE_PLAN.md:115-131` | "Single-pass streaming truncates long docs … the model emits EOS after ~600 output tokens (`finish=stop`, no error — silent data loss)" |

## Files

| File | Role |
|---|---|
| `run_bench.py` | Driver. Starts `llama-server.exe`, runs arms, scores, emits `results.jsonl` + `_tables.md`. |
| `corpus.py` | Three long inputs + planted-error / clean-span / hazard / tail-marker scoring data. |
| `results.jsonl` | Raw per-repetition records (append-only; re-runs resume from it). |
| `_tables.md` | Generated tables (intermediate; the hand-written conclusions live in `RESULTS.md`). |
| `RESULTS.md` | Deliverable: measured tables + policy recommendation. |
| `log_<model>.txt` | Per-process stdout for the parallel-lane runs. |

## Re-run

```powershell
# one lane per port; STET_PORT must be free, STET_THREADS controls CPU lane threads
$env:STET_PORT=8510; $env:STET_THREADS=5
python rewrite/bench/chunking/run_bench.py --only Qwen3.8-2B-Q8_0-first
python rewrite/bench/chunking/run_bench.py --render      # regenerate _tables.md
```

`--only <name>` selects one entry of `MODELS`; `--lite` shrinks the plan to four arms;
`STET_NGL` (default `0`) sets GPU layers. Results append to `results.jsonl`, so an
interrupted lane resumes without redoing completed arms (key:
`model, doc, strategy, chunk_words, parallel, rep`).

## Environment

| Item | Value |
|---|---|
| Server binary | `llama-b10909-bin-win-cuda-12.4-x64/llama-server.exe` |
| Build | `version: 0.4.0-dev (build 10909, commit a2878d30d)` |
| Ports | `8500` (isolation smoke test), `8510`, `8511`, `8512` (parallel lanes) — all verified free |
| Python | 3.13.15; imports `stet.core.text_utils`, `stet.llm.messages`, `stet.constants` |
| GPU | RTX 3060 Laptop 6 GB. At run time another process held ~5.6 GB, so **every lane ran with `--n-gpu-layers 0` (CPU-only)**; throughput numbers are CPU-bound and NOT comparable to the V1 GPU baseline |
| CPU | Ryzen 7 6800HS, 8C/16T; three lanes × 5 threads + server overhead |

Run argv (identical shape for every lane; `<$M>` = model path, `<$C>` = ctx, `<$P>` = parallel):

```
llama-server.exe --model <$M> --ctx-size <$C> --n-gpu-layers 0 --threads 5
  --threads-batch 5 --batch-size 1024 --ubatch-size 512 --flash-attn auto
  --host 127.0.0.1 --port <$PORT> --parallel <$P>
  --reasoning off --reasoning-budget 0 --temp 0.0 --top-k 1 --top-p 0.95
  --min-p 0.0 --repeat-penalty 1.0 --frequency-penalty 0.0 --presence-penalty 0.0
```

Per-request payload (streaming, `"stream": true`; everything else matches
`ModelManager._rewrite_sentence_chunk`):

```json
{"messages": [system, user], "max_tokens": "<see formula>", "temperature": 0.0,
 "top_k": 1, "top_p": 0.95, "min_p": 0.0, "seed": -1, "typical_p": 1.0,
 "repeat_penalty": 1.0, "frequency_penalty": 0.0, "presence_penalty": 0.0,
 "stream": true, "cache_prompt": true, "stop": []}
```

`max_tokens = min(max(int(est*3.0)+128, 512), 2048)`, and if `est + max_tokens > ctx/parallel`
then `max_tokens = max(128, ctx/parallel - est - 64)` — the same clamp the app applies.

## Arms

| Arm | Strategy | Chunk words | Slots | Purpose |
|---|---|---|---|---|
| A | `single` | whole doc | 1 | Baseline: does one un-chunked pass survive? |
| B | `seq` | 40 / 60 / 120 / 250 | 1 | Sequential chunks, sentence+newline bounded |
| C | `par` | 120 | 4 | Parallel chunks, `parallel` setting honoured |
| D | `seq` | 60 / 120 | 1 vs 4 | Separates slotting from strategy (ctx ×4 so per-slot window is unchanged) |

`seq` arms run units strictly in order on one HTTP session in series; `par` arms use a
`ThreadPoolExecutor(max_workers=parallel)`, mirroring `model_manager.py:1569-1576`.

## Metrics (all computed from the reassembled, unmasked document)

- **Completeness** — `finish_reason` per unit; sentence coverage (fraction of original
  sentences matched in order to an output sentence at `difflib` ratio ≥ 0.80); last-quarter
  coverage; output/input word ratio.
- **Truncation** — a repetition is `truncated` when any unit ended with a non-`stop`
  finish reason **or** a tail marker did not survive. Reported per input.
- **Correction quality** — seeded-error recall (planted wrong→right pairs), false-edit words
  inside passages that contained no planted error, and first-vs-last-quarter error recall.
- **Protection** — count and order of byte-identical hazard atoms (URLs, paths, code spans).
- **Latency** — wall seconds, first-token latency, tokens/s over the whole arm.
- **Failure modes** — `empty`, `refusal`, `meta` (meta-commentary leakage), `repetition`
  (an 8-gram repeated ≥ 4 times).

## Caveats

- CPU-only lanes: latency and tok/s are not GPU-representative; completeness, truncation,
  guard-failure and protection findings are.
- Three lanes ran concurrently, so absolute wall times include CPU contention.
- `--ctx-size` is set per model (4096; 8192 for the 4B and for the parallel-4 D arm).
  Chunk-size sensitivity to *per-slot window* is therefore measured with the same absolute
  slot size in the B and C arms, but the A arm's window differs per model.
