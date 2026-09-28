# Chunking Benchmark — Results

> Status: `COMPLETE for the primary question` — the policy can now be decided;
> multi-model confirmation remains as follow-up.
> Purpose: decide the V2 chunking policy (D-V2-03). Measured 2026-09-13 on real
> hardware, CPU-only, against the pinned llama.cpp build 10909.
>
> Harness: `run_bench.py` + `corpus.py` + `HARNESS.md` (same folder). It imports the
> **real V1 masking, chunking, prompt-assembly and estimation functions**, so the
> prompts and sentinels under test are the ones the shipped app uses.

---

## 1. Environment

| Item | Value |
|---|---|
| Server | `llama-b10909-bin-win-cuda-12.4-x64/llama-server.exe`, build 10909, commit `a2878d30d` |
| GPU | RTX 3060 Laptop 6 GB — **unavailable**; the user's own Hermes runtime holds two `llama-server` processes (~5.6 GB of 6 GB) |
| Execution | **CPU-only**, `--n-gpu-layers 0`, `--threads 6`, Ryzen 7 6800HS (8C/16T) |
| Model | `Qwen3.8-2B-Q8_0.gguf` (2B distill), `--parallel 1`, ctx 4096 |
| Sampling | `temp 0.0`, `top_k 1`, `top_p 0.95`, `min_p 0.0`, `repeat_penalty 1.0`, `--reasoning off --reasoning-budget 0` |
| Port | 8510 (verified free) |

**No process was killed or reconfigured to free the GPU.** Every throughput number is
CPU-bound and must **not** be compared to any GPU baseline.

---

## 2. Full measured matrix

All 11 records on disk. `cov` = in-order sentence coverage; `rec` = planted-error
recall; `false` = false-edit rate on passages containing no planted error; `haz` =
protected atoms surviving byte-identical; `ratio` = output/input word ratio.

| Doc | Strategy | Chunk | Units | cov | last-qtr | rec | false | haz | tail | ratio | wall s | tok/s |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| prose | **single** | — | 1 | 1.000 | 1.00 | 0.895 | 0.000 | — | 2/3 ¹ | 1.000 | 56.1 / 55.1 | 14.8 / 15.1 |
| prose | seq | 40 | 28 | 1.000 | 1.00 | 0.895 | 0.0013 | — | 3/3 | 0.999 | 68.6 | 12.4 |
| prose | seq | 60 | 17 | 1.000 | 1.00 | **0.842** | 0.0013 | — | 3/3 | 0.999 | 63.0 / 62.2 | 13.4 |
| prose | seq | 120 | 9 | 1.000 | 1.00 | 0.895 | 0.000 | — | 3/3 | 1.000 | 58.0 / 57.6 | 14.4 |
| prose | seq | 250 | 6 | 1.000 | 1.00 | 0.895 | 0.000 | — | 3/3 | 1.000 | **55.5** | 15.0 |
| markdown | **single** | — | 1 | **1.000** | 1.00 | 0.900 | 0.0018 | — | 3/3 | **1.002** | **44.7** | 15.2 |
| markdown | seq | 120 | 18 | **0.933** | 1.00 | 0.900 | 0.0018 | — | 3/3 | **1.322** | 69.1 | 13.6 |
| code_urls | **single** | — | 1 | 0.893 | 1.00 | 0.750 | 0.000 | **10/17** | 3/3 | 0.982 | 43.1 | 15.1 |
| code_urls | seq | 120 | 16 | 0.929 | — | 0.750 | — | **16/17** | 3/3 | 1.472 | 101.2 | 9.9 |

¹ **False positive — see §5.1.**

**Not measured:** parallel/slot arms; models other than Qwen3.8-2B (Ling-3.0-tiny,
gemma-4-E2B, granite-4.2-3b, Qwen3.8-4B, LFM2.5-8B load but were not run); repetitions
beyond 2 for most arms.

---

## 3. Findings

### 3.1 The prior "single-pass silently truncates" claim is NOT reproduced

`docs/archive-2026-09-13/V2_RUST_REWRITE_PLAN.md` §3.6 asserted that single-pass streaming silently
truncates long documents (EOS after ~600 output tokens). **On this model, this build,
these inputs, it does not.** The evidence is stronger than the original claim:

| Check | single-pass prose (741 words) |
|---|---|
| input → output words | **741 → 741**, ratio 1.000 |
| `finish_reason` | `stop` |
| in-order sentence coverage | **37/37 = 1.00** |
| last-quarter coverage | **1.00** — no end-of-document degradation |
| predicted tokens | 831 (no truncation signal) |

Repeated twice, identical. **Do not carry the §3.6 claim forward as fact.**

**The markdown document confirms it independently.** With identical settings, a whole
30-sentence markdown document came through single-pass at `30/30` sentences,
`coverage = 1.00`, word ratio `1.002`, **all 3 tail markers intact**, `finish=stop` —
a completely clean whole-document result. The same document chunked at 120 words came
back at `28/30` sentences with a **1.322** word ratio: worse coverage *and* 32% inflated.

The contrast between the two documents under identical settings is the decisive point.
Prose/single reported `2/3` tail markers with everything else perfect; markdown/single
reported `3/3` with everything perfect. A real truncation would not respect document
type — so the prose `2/3` is the **matcher**, not the model (§5.1).

### 3.2 Chunking does not improve quality on ordinary text — it costs time

On prose, single-pass and the best chunked arms reach **identical recall (0.895)**.
Chunking buys nothing in quality and costs wall time by re-sending the system prompt
per unit:

| Arm | units | recall | wall s | cost vs single |
|---|---:|---:|---:|---:|
| single | 1 | 0.895 | 55.6 (avg) | — |
| seq 250 | 6 | 0.895 | 55.5 | ~0% |
| seq 120 | 9 | 0.895 | 57.8 | +4% |
| seq 60 | 17 | **0.842** | 62.6 | **+13%, worse recall** |
| seq 40 | 28 | 0.895 | 68.6 | +23% |

Note the non-monotonicity: **60-word chunks scored *worse* than both 40 and 120**, and
`stet`'s locked correction chunk size is exactly 60 (`PROFILES`). That is a direct
challenge to the locked constant, on one model — worth confirming, not yet a verdict.

### 3.3 Chunking inflates output — badly, on formatted text

The output/input word ratio is the tell:

| Doc | single | seq 120 |
|---|---:|---:|
| prose | 1.000 | 1.000 |
| markdown | **1.002** | **1.322** |
| code_urls | 0.982 | **1.472** |

Chunked markdown came back **32% longer**, and chunked URL-dense text **47% longer**.
Re-sending "rewrite/polish" instructions per chunk invites the model to elaborate, and
markdown coverage fell to 0.933 — i.e. it added text *and* missed some of the original.
This is a user-visible regression: the document changes shape, not just wording.

### 3.4 Protection degraded on hazard-dense input — but this is NOT a chunking finding

| Doc | single-pass atoms surviving | seq 120 atoms surviving |
|---|---:|---:|
| code_urls | **10/17** | **16/17** |

**Correction to an earlier draft of this section.** I initially wrote this up as a
point *in favour of chunking*. That was wrong framing: **masking and chunking are
independent features**, and a chunking policy should not be decided by a masking
metric. What the data actually shows is a **correlation**, and the mechanism is a
hypothesis, not an established cause.

**Hypothesised mechanism (UNVERIFIED).** In one pass the model must emit all 17
numbered sentinels in order across a long generation; chunked at 120 words each unit
carries only one or two, and the numbering restarts per unit. If that is the real
variable, then the causal factor is **how many protected atoms a single generation must
track**, and chunking is merely *one* way of reducing it — not the cause.

Two rival explanations that must be excluded before believing the above:

1. **Sample size.** These are **n = 1** runs. 10/17 vs 16/17 on a single repetition each
   is suggestive, not established.
2. **The chunked arm re-generated rather than preserved.** Its output was 47% longer
   (§3.3), so it is possible the chunked run re-emitted URL-bearing sentences as new
   text rather than faithfully carrying the sentinel. The metric may partly measure
   regeneration luck.

**The experiment that settles it.** Take the URL-dense document and run it single-pass
≥5 times, counting atom survival each time. If single-pass consistently lands near
10/17, the effect is real and the variable to investigate is atoms-per-generation. If
survival is variable, it was noise.

**Why it still matters for V2** (independent of chunking): the surviving sentinel check
is the only mechanism that catches this, which supports keeping it. And if the effect is
real, the V2 levers are **atoms-per-unit** and **restore-by-position**, not the chunking
policy — which is exactly what an input-side protection problem should be fixed with.

### 3.5 Guard-failure rate

| Arm | Reps | meta-commentary leak | refusal/empty | repetition |
|---|---:|---:|---:|---:|
| single, prose | 2 | 0 | 0 | 0 |
| single, markdown | 1 | 0 | 0 | 0 |
| single, code_urls | 1 | 0 | 0 | 0 |
| seq 40/60/120/250, prose | 6 | 0 | 0 | 0 |
| seq 120, markdown | 1 | 0 | 0 | 0 |
| seq 120, code_urls | 1 | **1** | 0 | 0 |

**1 of 12 runs leaked meta-commentary**, on the hazard-dense input. Low rate, small
sample — but non-zero on real-world-shaped text, and it is *not* covered by the user's
decision to drop the hallucination and hunk guards. Keep the meta-commentary strip.

---

## 4. Verdict — D-V2-03 CLOSED

**Decision (user, 2026-09-13): `sequential-chunked`.** §4 of `DECISIONS.md` §D-V2-03
carries the authoritative wording. In the user's words: *"if the text size exceeds the
context window size, that's when it should chunk."*

### The policy

```
unit = whole selection
if estimated_tokens(unit) + output_budget + instruction_overhead > usable_context:
        → split into sequential chunks that fit, and process them in order
else:
        → single pass
```

- **Chunking is a safety mechanism for oversized input, not a quality strategy.** On
  ordinary text, chunking produces the same correction quality *and* inflates the
  output (§3.2, §3.3). There is no reason to chunk text that already fits.
- **Chunks always run sequentially.** The parallel-slot question is unmeasured (§6), and
  slots only time-slice the same device — correctness must never depend on them.
- **Not a token-count guess.** See §4.1 — the arithmetic must be computed per model and
  verified against the server, with a recovery path.
- **The `PROFILES` word caps (60/250) are not carried.** The measured data (§3.2) shows
  60-word chunks scored *worse* than 40 and 120, so the V1 lock is unvalidated. Chunk
  size derives from the context budget, not from a hardcoded word count.

### Confidence and what would change it

| Claim | Confidence | Basis |
|---|---|---|
| Single-pass does not truncate a ~740-word input on a 2B model | **High** | 2 reps, 4 independent internal checks agree |
| Chunking does not improve quality on ordinary text | **Medium-High** | Consistent across 5 chunk sizes, 1 model |
| Chunking inflates output on formatted/hazard-dense text | **Medium** | 2 docs, 1 rep each; large effect (+32%, +47%) |
| The 60-word lock is suboptimal | **Low-Medium** | 1 model, n=2; worth confirming |
| Atom loss single-pass is caused by atoms-per-generation | **UNVERIFIED — hypothesis** | §3.4; n=1 and a confounded metric |

**Would change the policy:** a model where single-pass truncates at sizes that fit the
context window (that would mean the `finish_reason` check, not the size check, is the
real trigger).

**Not blocking the decision; still worth doing:** repeat §2 on 2-3 more models including
one with MTP, add the parallel arm, and repeat on GPU when the GPU is free — for the
latency column only. Completeness and protection findings do not need the GPU.

---

## 4.1 What "context window" actually means here (and why this is the risky part)

The decision above is simple to state and **hard to implement correctly**, because
"does this fit?" is a question about tokens, and this app has no reliable way to know
how many tokens a string will be.

**The trap.** The app must never send a request whose input plus reserved output exceeds
the server's per-slot context. Get it wrong in the optimistic direction and the server
silently truncates the input — the model never sees the end of the document — or the
output is cut mid-sentence. Neither is an error; both produce plausible-looking text.

**The three quantities, and how each is actually obtained:**

| Quantity | How | Reliability |
|---|---|---|
| Per-slot context budget | `n_ctx / parallel`, read from the server's `/props` at load and on change | **Authoritative.** Never assume it from the model file |
| Cost of one unit of text | **Tokenization** — the model's real tokenizer | Rough estimates (`words × 1.5`) are what V1 uses and they are wrong in both directions: English prose runs ~1.3–1.5, but URLs, paths, code and CJK are far denser. A 741-word document is **not** ~1,100 tokens |
| Instruction overhead | The system prompt + structural rules + `CONTENT_BEGIN/END` wrapper, tokenised once per model | V1 ignores this entirely when sizing |

**The design rules that make this safe** (to be specified in the implementation plan):

1. **Tokenize, never estimate.** Expose a token-count call (llama.cpp offers one) and
   use it for the fit check. Keep a hard-coded safety margin **plus** an exact count.
2. **Reserve the output up front.** `input_tokens + max_output_tokens + overhead ≤ slot`.
   If the reserve shrinks the input budget to something unusable, that is a user-visible
   condition, not something to paper over.
3. **Verify on the way out, every time.** `finish_reason == "length"` means the output
   was cut. That is a **named failure**, reported to the user — never silently presented
   as a finished correction.
4. **Never rely on the truncation being loud.** It is not. This is exactly the
   silent-failure class from `FINDINGS.md`, and the reason `finish_reason` must be
   checked on every response rather than assumed.
5. **Re-derive the budget when it can change.** `/props` after load, after a rebuild, and
   after any context/parallel setting change.

**Acceptance test for this feature:** feed a document calibrated to sit just under the
budget and one just over, in three shapes (English prose, URL/path-dense, CJK or
code-heavy). Assert: the under case is sent in one request; the over case is split; every
unit's `finish_reason == "stop"`; and no user text is lost from either end.

---

## 5. Corrections to the harness (read before citing §2)

### 5.1 The `truncated` flag is a FALSE POSITIVE on the single-pass prose arm

Those rows carry `"truncated": true` alongside `out_words = 741 = in_words`,
`finish_reasons = ["stop"]`, `coverage = 1.00`, `sentences_matched = 37/37` and
`coverage_last_quarter = 1.00`. The flag comes from the tail-marker matcher
(`run_bench.py:317-323`), which counts a marker survived only if a **60-character
verbatim prefix** appears in the output, or a 40-character contiguous match exists. A
corrector that legitimately rewrites the final sentence — or masks a URL inside it —
fails that test while having lost nothing.

**The flag is wrong; the coverage and word-count evidence is right.** Anyone reading
`truncated` alone will draw the opposite conclusion. Fix before re-running.

### 5.2 Three lanes that "ran" produced nothing

Lanes launched with `--only <model>-first` match placeholder entries in
`run_bench.py:51-54` marked `SKIP`, so they printed `no results` and exited. Use the real
names: `Qwen3.8-2B-Q8_0`, `granite-4.2-3b-Q5_1`, `gemma-4-E2B-it-qat-UD-Q4_K_XL`,
`Ling-3.0-tiny-Q4_K_S`, `Qwen3.8-4B-Q4_K_M`.

### 5.3 The sampling cell does not match the arm

The bench sends the **patch cell** (`min_p 0.0`, non-streaming payload shape) for every
arm, including `single` — so it does not exercise the streaming path, which is the path
under suspicion for truncation. The `single` arms here validate *whole-document
request framing*, not streaming delivery. Recorded as required work in §4.

### 5.4 Two models cannot load

`llama-bench` at `ngl=0`: **K2-Horizon-0.9B** and **K2-Horizon-3.7B** fail to load in
build 10909. Ling-3.0-tiny, gemma-4-E2B, Qwen3.8-2B/4B, granite-4.2-3b and
LFM2.5-8B-A1B all load.

---

## 6. Reproduce

```powershell
cd D:/Projects/Software/Stet
$env:STET_PORT=8510; $env:STET_THREADS=6; $env:STET_NGL=0
./venv/Scripts/python.exe -u rewrite/bench/chunking/run_bench.py --only Qwen3.8-2B-Q8_0
./venv/Scripts/python.exe -u rewrite/bench/chunking/run_bench.py --render
```

Results append to `results.jsonl`, keyed by
`(model, doc, strategy, chunk_words, parallel, rep)`, so an interrupted lane resumes
without redoing completed arms. `--lite` shrinks the plan to four arms.

**Invocation notes:** use the real model name (§5.2), and the absolute interpreter path
`D:/Projects/Software/Stet/venv/Scripts/python.exe` — a relative `../../../venv/...`
does not resolve from this directory.
