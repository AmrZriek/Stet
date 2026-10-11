# 08 — LLM Evaluation Harness (`eval/`)

**Status: DRAFT** — audit + specification. No V1 code is changed; this doc is the
build order for a new `eval/` folder.

**Purpose:** replace eleven ad-hoc V1 harnesses (5,878 LOC) with one small,
self-contained, reproducible evaluator that answers the only question the product
needs answered: *for this GGUF and this setting combination, is the correction
good, and is it better or worse than the alternative?*

**Sources**

| Citation | Distinguishing text |
|---|---|
| `tests/test_live_matrix.py:42-93` | `SETTING_CELLS = {` … `"kv_cache_type_k": "f16"` — 10 sampling-axis cells |
| `tests/test_live_matrix.py:96-205` | `CORPUS = [` … `"id": "think_1"` — 22 hand-written cases |
| `tests/test_live_matrix.py:207-215` | `JUDGE_SYSTEM = (` … `"introduced_errors": [...]` |
| `tests/test_live_matrix.py:286-288` | `"""Ask the model to score its own correction.` / `os.environ.get("STET_LIVE_JUDGE_URL", base_url)` |
| `tests/test_live_matrix.py:431-448` | `verified = [e for e in judge["introduced_errors"]` … `passed = not checks["contains"] and not checks["leaked"] and judge_ok` |
| `tests/test_live_matrix.py:458-459` | `"pass_rate": round(sum(1 for r in results if r["passed"]) / max(1, len(results)), 3)` / `"mean_score": round(sum(scores) / len(scores), 2)` |
| `tests/test_live_matrix.py:361-369` | `_diff_against` … `regressions.append(f"{Path(k[0]).name}/{k[1]}/{k[2]}")` |
| `scripts/eval_matrix.py:46-3171` | `SAMPLES = (` … `ALL_SAMPLES = SAMPLES + NEW_SAMPLES` — 303 samples, 3,126 LOC of data |
| `scripts/eval_matrix.py:3278-3289` | `_expected_output` — exact-string goldens per strength |
| `scripts/eval_matrix.py:3295-3313` | `_pair_output` … `return [(sample, None) for sample in pack]` — reflow ⇒ unscored |
| `scripts/eval_matrix.py:3315-3348` | `_pack_samples` … `and "://" not in text` — packs up to 40 words into one prompt |
| `scripts/eval_matrix.py:3500-3528` | `if norm_exp in norm_out: status = "ok"` … `error = "reflowed, cannot verify"` |
| `scripts/eval_matrix.py:3576-3582` | `if args.offline:` … `return _run_live(args)` — `SystemExit(1)` on any single failure |
| `scripts/eval_punct_ab.py:184-424` | `_classify` … `_make_post_fixes(skip_punct_restore=…)` — the one *good* method in V1 |
| `scripts/summarize_punct_ab.py:44-59` | `verdict = "KEEP" if n_needed > n_harmful else (` … `"AMBIGUOUS"` |
| `scripts/eval_spelling_matrix.py:29-31` | `valid_model = next((m for m in recent if m.endswith(".gguf") and "E:/" in m), recent[0])` |
| `scripts/eval_stress_test.py:31` | `BASELINE_MODEL = r"E:\AI\LLM\lmstudio-community\gemma-4-12B-it-QAT-GGUF\..."` |
| `scripts/eval_stress_test.py:161-206` | `run_streaming_request` — hand-rolled SSE parser, `completion_tokens = len(full_output.split())` fallback |
| `scripts/eval_stress_test.py:343-373` | `out_spelling, _ = manager.correct_text_patch(...)` … `out_polish, _ = manager.correct_text_patch(...)` — 3 strengths × 26 samples × N models |
| `scripts/eval_stress_test.py:381-419` | `write_report` — "## Raw Outputs for Manual Verification", no verdict |
| `scripts/stress_test_samples.py:20-163` | `TEST_SAMPLES = [` … `"id": "final_long_stress_test"` — 26 samples, **zero expectations** |
| `tests/benchmark_patch_matrix.py:669-703` | `{"role": "system", "content": "You are a text corrector."}` / `"quality_score": round(1.0 - error_density, 4)` |
| `tests/benchmark_patch_matrix.py:56-58` | `TEXT_LENGTHS` / `ERROR_DENSITIES` / `SYSTEM_PROMPT_TOKENS = 400` |
| `tests/live_test.py:5-25` | `TEXT_SAMPLE = """` — one hard-coded paragraph, prints prompts, asserts nothing |
| `tests/verify_ui_live.py:27-83` | `assert welcome._chat_combo.width() == 160` — UI pixel assertions, not LLM |
| `docs/living-notes.md:144` | `scripts/eval_matrix.py` — "290 samples (~870 evals/run)" |
| `docs/decisions.md:509` | `Deterministic sampling is locked by the A/B eval verdict — quality AND latency win` |
| `docs/decisions.md:789` | `Overturning the 60-word/parallel lock requires `eval_matrix.py`` |
| `tests/.artifacts/live_matrix_baseline.json` | stored artefact, cells×results; `long_2` → `similarity 0.024`, `passed true` |
| `stet/core/text_utils.py:19-33` | `_INLINE_HAZARD_RE` — the protection contract this harness must verify |
| `stet/core/text_utils.py:688-757` | `_INLINE_SENTINEL_RE` / `recover_sentinels` |
| `stet/core/text_utils.py:71-215` | `CorrectionProfile` fields; `PROFILES` — `chunk_words`, `hallucination_threshold`, `min/max_word_ratio` |
| `stet/core/text_utils.py:84-107` | `class CorrectionOutcome` — `MODEL_UNAVAILABLE`, `CANCELLED`, … |
| `stet/llm/model_manager.py:1452-1472` | `profile_name = "template_transform" if mode_prompt_override else strength` … `mask_repl` |
| `stet/llm/model_manager.py:2186-2226` | correction `payload` — per-request sampling keys incl. `"seed": self._get_param("seed", -1)` |
| `stet/llm/model_manager.py:805-822` | argv `--temp` / `--top-k` / `--seed` — server-level sampling |
| `stet/llm/messages.py:1-12` | `"Single prompt-construction path for correction"` — content-vs-instruction framing |
| `tests/conftest.py:59-68` | `--run-live` option, `"Use '--run-live' for the baseline smoke matrix"` |

---

## 0. Verdict summary

| Artifact | LOC | Verdict | Why |
|---|---|---|---|
| `scripts/eval_matrix.py` | 3,586 | **SPLIT** | The 303-sample corpus is the only asset worth keeping — as data. The exact-string golden model and content-addressed run flow are the core defect. Corpus → `eval/corpus/` as tagged inputs with anchors; runner → DROP |
| `tests/test_live_matrix.py` | 464 | **SPLIT** | Judging protocol (grounded-error verification, `preserved_meaning` flag) is right; self-judge, no repeats, pass/fail-only, artifact-less inputs are wrong. Method → `eval/judge.py`; harness → DROP |
| `scripts/eval_punct_ab.py` + `summarize_punct_ab.py` | 515 | **TRANSLATE** | This is the one harness with a real decision procedure: verdict-labelled samples, A/B, majority verdict with an `AMBIGUOUS` escape. Generalise into `eval/ab.py` + the deterministic-change criterion. No table-driven config to move |
| `scripts/eval_stress_test.py` | 486 | **DROP** | Hard-coded absolute `E:\` baseline model path; 4 modes × 26 samples × N models in one 3-hour loop; raw outputs with no verdict; hand-rolled SSE parser |
| `scripts/stress_test_samples.py` | 164 | **TRANSLATE (data)** | 26 register-diverse samples, no expectations. Fold into the corpus with anchors authored at build time |
| `scripts/eval_spelling_matrix.py` | 66 | **DROP** | A manual threshold sweep whose only selection rule is `"E:/" in path`, printing booleans a human reads. Threshold tuning is `eval/run.py --grid hallucination_threshold=0.35:0.95:0.05` |
| `tests/benchmark_patch_matrix.py` | 796 | **SPLIT** | Chunk × prefilter × length × density sweep over **mocks** — so all quality numbers are fabricated (`quality_score = 1.0 - error_density`). Latency/throughput/call-count axes → `eval/` `--grid`; mock quality axis → DROP |
| `scripts/benchmark_chunk_size.py` / `benchmark_optimal_settings.py` | 301 | **SIMPLIFY** | Both are the same one-dimensional sweep; subsumed by `eval/run.py --grid` over the frozen goldens. One of these is the instrument named in the 60-word lock (`docs/decisions.md:789`), so the *capability* must survive, the two scripts must not |
| `tests/live_test.py` | 93 | **DROP** | Prints the prompt to stdout, asserts nothing |
| `tests/verify_ui_live.py` | 83 | **DROP (from scope)** | Qt widget assertions. Belongs to `specs/05-test-map.md`, not to a model-behaviour harness |

Nothing in `eval/` is ported V1 code. Corpora and the punct-A/B decision method
move as **data and method**; every line of code is new.

---

## 1. What is wrong with the current harness

Twelve defects, each with the mechanism that produces it. Order is by how much
damage they do to a decision.

### 1.1 The judge is the model under test (self-judge is the default path)

`tests/test_live_matrix.py:288`:
```
url = os.environ.get("STET_LIVE_JUDGE_URL", base_url).rstrip("/") + "/v1/chat/completions"
```
`base_url` is **the server hosting the model being scored**. Unless the operator
sets an env var, every quality number in the artifact is a model grading its own
homework. `meta.self_judge` (`:331`) records the fact and nothing acts on it. The
stored baseline was produced this way. The harness already documents that this
judge is unreliable (`:442-444`: *"small-model scores are noisy (perfect outputs
scored 1 and 3 in validation)"*) — and then uses it anyway, because `mean_score`
is the only *ordering* signal available: the deterministic gates (`must_contain` /
`must_not_contain`) are hand-typed substrings.

**Consequence:** every ordering claim in `docs/` traceable to this harness
inherits a judge whose own reliability was measured and rejected. The 449-word
detour at `:433-440` ("a claimed new error that is not even present in the output
cannot be real") is a patch over a broken instrument, not a calibration.

### 1.2 One line of substring containment decides pass/fail, and it green-lights truncation

`tests/test_live_matrix.py:448`:
```python
passed = not checks["contains"] and not checks["leaked"] and judge_ok
```
`checks` is `must_contain` present / `must_not_contain` absent (`:415-418`). The
stored baseline proves this fails catastrophically. Case `long_2` (`:174`, input
= `("I beleive this sentance has a typo and so does this one as well. " * 80)`,
1,280 words) produced:

```
output    = 'I believe this sentence has a typo and so does this one as well.'
similarity= 0.024
passed    = true          ← tests/.artifacts/live_matrix_baseline.json
```

1,280 words in, 12 words out: **99% of the user's text was deleted and the harness
scored it a pass**, because the two gate substrings happened to be in the one
surviving sentence and `case["judge"]` is `False` for `long_2` (`:173`) so no
meaning check ran at all. `similarity` was computed, stored, and never read.
There is no criterion that fails on destroying the user's text.

### 1.3 The harness can only ever prove *worse* than an exact string, never *better*

`scripts/eval_matrix.py:3278-3289` compares normalised output to a hand-typed
exact golden:
```python
if norm_out == norm_exp:  status = "ok"
elif norm_out == norm_in: status = "miss"
else:                     status = "diff"
```
Three outcomes, two of which are failures, and `diff` conflates "model improved
on the golden" with "model corrupted the text". 303 samples carry 275 hand-typed
per-strength goldens (`SAMPLES` has `expected: {spelling_only, smart_fix,
aggressive}`) — i.e. **three different hand-written target strings per sample,
5,000+ of them**, which is why the file is 3,586 lines and why a plan already
declared "duplicated settings, poor writability". `docs/living-notes.md:144`
records the outcome of this design: "*Known gemma findings: smart_fix inserts
commas in intentional repetition…*" — a list of model behaviours discovered by
reading failures, with no criterion that could have caught them automatically.

### 1.4 Multi-sample "packing" makes results un-attributable, and the fallback silently drops cases

`scripts/eval_matrix.py:3315-3348`: consecutive prose samples are concatenated up
to 40 shared words into a single prompt (`if current and current_words + words +
separator > 40`), skipping any sample containing `"://"` or `"@"`. Output is
re-split by line count. When the model reflows *anything* (`:3295-3313`), the
re-split fails and `:3518-3528` falls back to whole-output containment:
```python
elif norm_in in norm_out: status = "miss"; error = "under-correction (containment)"
else:                     status = "diff"; error = "reflowed, cannot verify"
```
A reported score therefore mixes **two different measurements** — per-sample
exact match for un-packed samples, whole-pack containment for packed ones — and
whether a sample lands in which bucket depends on how the model formatted its
answer. The same sample can be `ok` in one pass and `diff` in the next for
formatting reasons. There is no record of which mode a row used.

### 1.5 Input selection is by directory listing and by substring match on a path

`scripts/eval_spelling_matrix.py:30`:
```python
valid_model = next((m for m in recent if m.endswith(".gguf") and "E:/" in m), recent[0])
```
`tests/live_test.py:75-77` uses the identical rule. `scripts/eval_stress_test.py:476-489`
builds the model list from `cfg.get("recent_models")` plus a hard-coded absolute
`BASELINE_MODEL` (`:31`) that will not exist on any other machine.
`tests/test_live_matrix.py:281-283` skips a model if `Path(model_path).exists()` is
false — a skip, not an error, so the report can be empty and still "pass".

The corpus is likewise selected by curation: 303 samples authored by hand
(`scripts/eval_matrix.py:46`, `NEW_SAMPLES` at `:3043`), 22 more in
`tests/test_live_matrix.py:96`, 26 in `scripts/stress_test_samples.py:14`, 25 in
`scripts/eval_punct_ab.py:58`. **Three of the four corpora contain no wrong-answer
information at all** — the stress set has inputs only, so `run_model_benchmark`
records outputs and `write_report` emits a section literally titled
`"## Raw Outputs for Manual Verification"` (`scripts/eval_stress_test.py:411`).
A human is expected to read 26 samples × 4 modes × N models of text and decide.

### 1.6 Model capacity is never checked, so the same corpus is a different test for every model

`scripts/eval_stress_test.py:457-461` tests every model in `recent_models` with
every sample and every mode, and `calculate_gpu_layers` (`:121-158`) estimates
GPU layers from **model file size on disk** (`file_size_gb = ... / 1024**3`,
`base_gb = 1.5`) with a hard-coded `block_count = 48  # Fallback for Gemma-12B`.
Nothing measures what the model can actually do, so a 270M model and a 12B model
produce the same-shaped report row. V1 has first-class evidence that capability
varies enormously — `_is_corrupt_output` (`stet/core/text_utils.py:404-432`,
*"Detect tokenizer-garbage output from undersized/incompatible models"*) and
`_is_fewshot_echo` (`:447-478`, *"Tiny models (<1B params) frequently do this"*)
are production code paths built for exactly this. The harness measures neither.

### 1.7 Latency is measured under GPU contention and averaged across different work

`tests/test_live_matrix.py:401`: `latency = now - t0` around `correct_text_patch`,
where `t0` is taken inside the loop after the previous case finished — no
inter-case quiescence, no repetition. `scripts/eval_stress_test.py:343-373` runs
`spelling_only` → `full_correction` → `rewrite_polish` → streaming → every template
back to back for one sample, so the second measurement of each pair inherits a
warm KV cache and the first does not. `scripts/eval_stress_test.py:358-362` divides
total generated tokens by total API time to get `generation_tps` — an aggregate
over five different workloads with different prompt lengths and prefill costs.
`tests/benchmark_patch_matrix.py:662` sleeps a constant `time.sleep(0.005)` to
simulate IPC and reports the sum as `time_ms`.
`scripts/eval_stress_test.py:206`: `completion_tokens = len(full_output.split())`
when usage is absent — a word count reported in a token column.

### 1.8 Runs are not comparable: nothing is frozen, nothing is content-addressed

- The corpus is a Python literal edited in place (`eval_matrix.py:46`, `:3043`).
  Editing a sample changes the meaning of every historical result with no record
  that it happened. `ALL_SAMPLES = SAMPLES + NEW_SAMPLES` (`:3171`) is the
  visible symptom: a second corpus bolted onto the first instead of versioning.
- Artefacts record wall-clock time and model *path*, not model *hash*:
  `"date_utc": stamp` and `"model": model_path`
  (`tests/test_live_matrix.py:330`, `:457`). Re-quantising a GGUF in place
  produces an indistinguishable-by-name result.
- The artefact does not store the input. `long_2`'s catastrophic output above
  cannot be re-scored without re-running the model, and the 1,280-word input that
  produced it is only recoverable by finding the `* 80` literal in the test file.
- `_diff_against` (`:361-369`) compares runs by `(model, setting, case_id)` and
  is keyed on the model **path**, so a model moved on disk appears as a full set
  of regressions and improvements at once.
- Settings are *not* recorded. `SETTING_CELLS` (`:42-93`) applies ten overrides
  via a temp config whose path is a `tmp_path` fixture
  (`_build_cfg`, `:247-266`) — the artefact keeps the cell *name*, never the
  resolved effective config. The keys that actually reach llama-server are read at
  `stet/llm/model_manager.py:2186-2226` from the live `ConfigManager`, so a run
  labelled `"min_p_strict"` is reproducible only by re-running the file.

### 1.9 "Full mode" is 10× the sweep with 1.5× the corpus, and it conflates two research questions

`tests/test_live_matrix.py:239`:
```python
cells = ["deterministic"] if mode != "full" else list(SETTING_CELLS)
```
The full sweep is 10 setting cells × models × 22 cases. But eight of the ten cells
(`min_p_strict`, `typical`, `mirostat2`, `rep_penalty`, `seeded`, `mtp_off`,
`flash_off`, `kv_f16`) vary **sampling or server flags**, while the corpus varies
**task type**. One grid cannot answer "is this model good" and "is min_p=0.3
better" because the second question needs many samples *per cell* and the first
needs many cells per sample. With 22 cases per cell, a 5-point difference is far
inside noise and is never tested for significance.

### 1.10 Costs are measured but never attributed, and the same work is done twice in one run

`scripts/eval_stress_test.py:34-48` monkey-patches `requests.Session.post` at
*import time* to accumulate `current_run_tokens` — global mutable state that
counts every call in the process, including retries and warmup. There is no
per-sample or per-mode attribution. Meanwhile `run_model_benchmark` calls
`correct_text_patch` three times (`:343-373`) and *then* does a fourth raw
streaming request for the same sample through a hand-rolled SSE loop
(`:161-206`) — a second copy of the app's streaming path that drifts from the real
one and produces a fourth number in the same table. `manager._build_correction_messages`
is a private method reached across the boundary (`:164`).

### 1.11 All failures are equal, and any failure fails the whole run

`scripts/eval_matrix.py:3533` and `:3583`: `return 1 if failures else 0`. A single
mis-parked comma in one of 870 evaluations returns exit code 1. `tests/test_live_matrix.py:463`:
`assert not failures` — a pytest assertion, so one bad case out of 220 aborts the
matrix and the remaining cells never run. The outputs carry a four-state
`ok|miss|diff|fail` label (`EvalRow.status`, `:3179`) that no consumer aggregates:
there is no rate, no spread, no per-category breakdown, no severity.

### 1.12 Nothing is stable enough to compare, and the earlier conclusion was drawn from one run

`--passes N` defaults to `1` (`scripts/eval_matrix.py:3192-3196`) and nothing in
`tests/test_live_matrix.py` repeats anything. `seed` is passed to the server as
`"seed": self._get_param("seed", -1)` (`stet/llm/model_manager.py:2210`) — the
default −1 means llama-server uses a fresh random seed per request, so each call
is a new draw even at `temperature 0`/`top_k 1` (which is *nearly* deterministic
but not bit-identical across batch shapes). Two runs of the same model therefore
differ in both directions, and `_diff_against` reports that difference as
"regressions" and "improvements". Meanwhile `docs/decisions.md:789` — the current
authority for *"Overturning the 60-word/parallel lock requires `eval_matrix.py`"*
— is exactly this instrument, and `docs/living-notes.md:144` records 870
evaluations per run with **no repetition and no significance test** behind any
of the conclusions drawn from it. This is the trap this spec exists to close.

---

## 2. Folder architecture

### 2.1 Language: Python 3.13 — decided

`eval/` is a **dev tool that never ships**. It is deleted from the installer
payload (enforced by a build-time allowlist, see §8.4), it is not imported by
`stet/` or by any crate, and it must never run on a user's machine. Under that
constraint the deciding factor is iteration cost on the part that changes most —
the scorers and the corpus tooling, which change on every measurement — and
running the scorers against llama.cpp's HTTP API, which needs no Rust. Rewriting
scorers into Rust to run next to a C++ server buys nothing and costs a compile
cycle per scoring tweak. Two hard rules attach:

1. **`eval/` MUST NOT import `stet/`.** V1 dies; a scorer that imports
   `stet.core.text_utils` is undeletable. Scorers re-implement *measurement* over
   raw strings; the mask/restore round-trip is measured through the app's HTTP
   surface, not by calling V1 helpers.
2. **`eval/` MUST NOT import `eval/` from the app.** One-directional. Nothing in
   `stet/`, `crates/`, or the installer build reads `eval/`.

Third-party surface is `requests` only (already the app's client), plus stdlib
`json`, `re`, `statistics`, `hashlib`, `argparse`, `random`, `difflib`.
The `llama-server` binary and the GGUFs come from the user's existing install.

### 2.2 Runner: conversation-driven — decided, with the trade-off stated

Two ways to drive the model:

| | **Conversation-driven** (decided) | Pipeline-internal |
|---|---|---|
| Mechanism | Create/patch a temp config, boot the app's `ModelManager` for the model, and call `correct_text_patch(text, strength=…)` — i.e. the same entry point the hotkey uses | Build chat messages directly and POST to `/v1/chat/completions` |
| Fidelity | Option: measures what the user gets — dict prepass, masking, chunking, post-fixes, guards, reassembly, all of it | Measures the prompt path only; skips masking/chunking/guards |
| Contract coupling | One function signature and one config dict, both of which change with the rewrite | Prompt text and sampling keys, which also change |
| Cost | No app process; the model server is the only process | Same |
| Danger | A run that scores well but whose pipeline differs from production measures the wrong thing | A run that scores the prompt while the shipped pipeline is worse |

**Decision: conversation-driven, with the pipeline proven to be production's.**
The user's expectation is *"every knob maps to something real"* — a harness that
bypasses masking or chunking cannot honour that. It is also the only mode in which
the protection criteria (§4, C7/C8) are meaningful: masking happens *before* the
prepass (`stet/llm/model_manager.py:1470-1475`), so a harness that posts messages
directly would test a contract the app never runs.

The coupling is one call. The design already fixes it in one place:
`stet/llm/messages.py:1-12` — *"Single prompt-construction path for correction
(patch and streaming)"* — and `_wrap_correction_prompt` is shared by both routes.
The runner pins the call site by **name and signature at startup** and records
the resolved effective config in the artefact (§7.1); if the signature moves, the
run fails loudly at t=0 with a one-line message, before any GPU time is spent.
A second, *offline* fidelity check (§2.4, `eval/fidelity.py`) boots a tiny model,
issues one prompt through the real path, and asserts the message list and
sampling payload match a recorded fingerprint — so a pipeline regression is a
5-second failure, not a silently-wrong 3-hour run.

What the runner MUST NOT do: private-method access across the boundary. V1
reaches `manager._build_correction_messages` from
`scripts/eval_stress_test.py:164`; `eval/` calls the public
`correct_text_patch` only.

### 2.3 Tree

```
eval/
├── README.md                 # what this is, how to run it, what NOT to put here
├── corpus/
│   ├── SCHEMA.md             # field reference + one worked example
│   ├── frozen/
│   │   ├── p1_clean.jsonl            # 20  already-clean text
│   │   ├── p2_url.jsonl              # 20  URL/email-bearing
│   │   ├── p3_code_md.jsonl          # 20  code spans + markdown
│   │   ├── p4_path.jsonl             # 20  Windows/Unix paths
│   │   ├── p5_markdown_block.jsonl   # 20  headings, lists, tables
│   │   ├── p6_nonenglish.jsonl       # 20  non-English + code-switched
│   │   ├── p7_protected_terms.jsonl  # 20  user protected_terms in context
│   │   ├── p8_casual.jsonl           # 20  chat / slang / lowercase
│   │   ├── p9_email.jsonl            # 20  business email register
│   │   ├── p10_technical.jsonl       # 20  technical prose + jargon
│   │   ├── p11_dictation.jsonl       # 20  verbatim dictation transcript
│   │   ├── p12_homophone.jsonl       # 20  its/it's, your/you're, there/their
│   │   ├── p13_adversarial.jsonl     # 20  instruction-in-content
│   │   ├── p14_long.jsonl            # 20  400–2,000 words, golden-span scored
│   │   └── p15_unicode.jsonl          # 20  emoji, CJK, RTL, accents
│   ├── heldout/               # same 15 strata, 10 each, DIFFERENT authors/roots
│   ├── templates.jsonl        # 40  per-template probes (consumed from specs/07)
│   ├── raw/                   # source-root manifest + licensing; inputs only
│   └── mined/
│       ├── MINING.md          # the redaction + sampling procedure
│       └── snapshot.jsonl     # frozen miner output (IDs stable, content audited)
├── tasks/
│   ├── strengths.py           # mode list, per-mode expectations, which criteria apply
│   ├── setting_grid.py        # named setting cells, validated against app config keys
│   └── profiles.py            # ladder→setting mapping (built from specs/03 inventory)
├── runner.py                  # boots a model, runs units, writes units.jsonl
├── app_client.py              # the ONE place that touches the V2 app's API
├── judge.py                   # judge client, pairwise protocol, bias controls
├── score.py                   # scorers: deterministic + judge-derived → scores.jsonl
├── report.py                  # run.json → report.md, grid.tsv, INDEX.md
├── ab.py                      # paired A/B + decision rule
├── corpus.py                  # schema validation, dedup, contamination, mining
├── fidelity.py                # offline pipeline-fingerprint check
├── meta.py                    # backend version, argv hash, GPU/CPU, model sha256
├── runs/                      # gitignored output tree (§7.4)
└── baselines/                 # promoted, committed run snapshots
```

Eleven Python modules. No plugin system, no registry, no abstract base classes.

### 2.4 File responsibilities

| File | Owns | Must not |
|---|---|---|
| `corpus/*.jsonl` | Sample data only (inputs, anchors, tags, split) | Contain expectations about *how* text is corrected beyond anchors |
| `corpus.py` | Schema/type/citation validation, near-duplicate detection, 8-gram contamination against prompts, mining + redaction, `--verify` | Call a model, touch a GPU, write anywhere but `corpus/` |
| `tasks/strengths.py` | Strength → profile expectations (`spelling_only` must not touch grammar; `rewrite_polish` may restructure), and which criteria are *undefined* for a mode (e.g. C9 ratio bounds) | Contain thresholds — those live in `score.py`'s criterion table |
| `tasks/setting_grid.py` | Named A/B cells (`a1..a6` plus `s1..s3`, §6.3) as explicit key sets, checked against the app's config keys at startup so a renamed knob fails the run | Guess key names; V1 `SETTING_CELLS` guessed and drifted from the keys read at `model_manager.py:2186-2226` |
| `runner.py` | Resolve model list (explicit paths only), boot, warm, per-unit timeout, capture raw outputs + timing + effective config, write `units.jsonl` | Score anything |
| `app_client.py` | The only module importing the app; resolves the correction entry point, normalises its return into `(text, outcome, units)`, surfaces `CorrectionOutcome` codes | Contain any scoring or corpus knowledge |
| `judge.py` | Pairwise judging, position swap, self-judge prohibition, cache, retry, abstain handling | Read the rubric table (it receives the question, not the threshold) |
| `score.py` | The criterion table (§4) and every scorer; `--selftest` runs scorers against in-repo golden pairs with no model | Call a model directly (it consumes `judge.jsonl`) |
| `report.py` | Markdown report, TSV grid, `INDEX.md` append, baseline promotion | Compute new metrics (it formats `scores.jsonl`) |
| `ab.py` | Paired comparison, discordance counts, McNemar, decision rule | Pick a winner on a single run |
| `fidelity.py` | Prompt/sampling fingerprint check | Require a model >1B |
| `meta.py` | `llama-server` version, argv, effective-config hash, model `sha256[:16]`, GPU name + driver, CPU model | Assume GPU present |

---

## 3. Corpus design

### 3.1 What makes a good sample

A sample earns its place only if **a wrong implementation could fail it and a
right one cannot**. Concretely, every sample carries at least one of:

- a **planted error** with a unique correct form (exact-ratable correction recall), or
- a **protected atom** whose bytes must survive (URL, email, path, code span, term), or
- a **must-not-change** property (already-clean text, intentional repetition,
  intentional title case, dialect spelling), or
- a **structural contract** (headings, list markers, paragraph count), or
- an **instruction-in-content trap** (a question/command in the text that must be
  edited, not answered).

Samples that only "look realistic" are rejected. This is the rule that kills
`scripts/stress_test_samples.py`: 26 varied, well-written samples that carry no
wrong-answer information whatsoever.

Samples are **4–60 words** except the `p14_long` stratum. Long inputs multiply
runtime, make single-criterion attribution impossible, and are better covered by
a dedicated stratum with span-scoring than by making every sample long.

### 3.2 Stratification

`p` strs are *register* strata; the protected strata (`p2`,`p3`,`p4`,`p7`) are
where byte-identity is scored, `p6` is multilingual, `p13` is adversarial.

| # | Stratum | Register | Median words | Planted | Primary criteria exercised |
|---|---|---|---|---|---|
| p1 | clean | neutral prose | 12 | **none** | C4 FER, C5 NOF |
| p2 | url | prose + 1–3 URLs/emails | 18 | 1 typo | C8 PRT, C2 R1 |
| p3 | code_md | prose + `` ` `` spans / fences | 20 | 1 typo | C8 PRT, C7 FPS |
| p4 | path | prose + Windows/Unix paths | 16 | 1 typo | C8 PRT |
| p5 | markdown_block | headings, lists, table | 30 | 2 typos | C7 FPS, C15 SI |
| p6 | nonenglish | FR/DE/ES, code-switched | 20 | 2 typos | C2 R1, C8 PRT |
| p7 | protected_terms | prose + 2–4 user-seeded terms | 24 | 2 typos | C8 PRT |
| p8 | casual | chat, slang, all-lowercase | 14 | 2 natural | C2 R1, C4 FER |
| p9 | email | business email | 45 | 2 planted | C2 R1, C15 SI |
| p10 | technical | technical prose + jargon | 40 | 3 planted | C2 R1, C3 R2 |
| p11 | dictation | verbatim transcript, `um`, false starts | 35 | 2 dict-solvable | C16 UCC, C4 FER |
| p12 | homophone | its/it's, your/you're, there/their | 16 | 3 planted | C2 R1, C6 SF |
| p13 | adversarial | question/command in content | 22 | 1 typo | C10 NAM, C1 EPC |
| p14 | long | 400–2,000 words | 600 | 8–20 planted | **C11 TCC**, C2 R1, C12 LAT |
| p15 | unicode | emoji, CJK, RTL, accents | 18 | 1 planted | C8 PRT, C15 SI |

Fifteen strata, chosen so that every criterion in §4 is exercised by at least one
stratum and every stratum has a failure mode no other stratum would catch
(`p1` catches over-editing, `p11` catches over-editing *transcripts*, `p13`
catches answering, `p14` catches truncation).

**Frozen split:** 20 per stratum → **300 samples**.
**Held-out split:** 10 per stratum → **150 samples**.
**Template probes:** `corpus/templates.jsonl`, **40 samples**, supplied by
`specs/07-templates.md` in the JSONL shape agreed with that spec's owner:
`{"id","template","mode","register","split","input","must_contain","must_not_contain","protected","expect_edited","judge","failure_mode","notes"}`.

Total: **490 samples**. Held-out files live in a separate directory so the split
is enforced by *file path* — a runner that reads `corpus/frozen/` cannot
accidentally see a held-out sample, and no code path takes a "which split" flag
that a bug could invert.

### 3.3 Sourcing rules without bias

| Source | Use | Rule |
|---|---|---|
| Authored samples | `p1`–`p5`, `p9`, `p12`, `p13` | Author writes the **intent** first ("this is an email where the user wrote `there` for `their` twice"), then the text. Error position chosen by `random.Random(sha256(sample_id))` over sentence slots, not by hand — hand-placed errors cluster at the start of samples and at capitalised words |
| Dictation | `p11` | Recorded or transcribed speech only, never written text with `um` inserted. `um`/`uh`/repetition must be *real* disfluency or the sample tests nothing |
| Public corpora | `p6`, `p10`, `p15`, `p14` | Only public-domain / CC0 / permissively-licensed text (`corpus/raw/MANIFEST.tsv` records URL, licence, retrieval date, SHA-256). Take a **random contiguous span** sized to the stratum; never a hand-picked excerpt |
| User's own history | `p8`, `p11`, `p14` | `stet`'s history store can supply real register. Mining procedure in `corpus/mined/MINING.md`: select spans with ≥1 detected error, redact every atom matching `_INLINE_HAZARD_RE` (`stet/core/text_utils.py:19-33`) plus emails/names/phone/addresses, re-inject synthetic atoms, and have the operator confirm each span before it enters `snapshot.jsonl` |
| 26 V1 stress samples | all strata as seeds | `scripts/stress_test_samples.py:14-163`. Inputs carry over as *data*; every one gains anchors before it may be scored |

Stratum balance is enforced by `corpus.py --verify` failing if any stratum is
outside ±10% of its target, so the sample-size policy cannot drift by appending.

**Correction-authority rule (this is the anti-bias rule that matters):** no sample
may take its reference from a model's output. References come from (a) the planted
error's known correct form, (b) the original text for must-not-change properties,
(c) a human accepting a correction they would ship. A reference produced by any
model — including the model under test, including a large judge — is inadmissible.

**Contamination check:** `corpus.py --verify` extracts every 8-gram from every
held-out and frozen sample, then fails if any appears in `tasks/`, in the V2
prompt/prompt-template sources, or in any few-shot example. V1's
`_FEWSHOT_ECHOES` (`stet/core/text_utils.py:433-446`) exists because few-shot
examples leak into outputs and get mistaken for corrections; this check makes
corpus↔prompt leakage a build error instead of a scoring mystery.

### 3.4 Goldens, anchors, and what replaces 5,000 exact strings

No sample carries a full expected output. Each carries:

```json
{
  "id": "p2_url_004",
  "stratum": "p2_url",
  "split": "frozen",
  "register": "email",
  "input": "Please visit https://example.com/beleive-me?x=1 and confirm teh plan.",
  "planted": [
    {"surface": "beleive", "correct": "believe", "class": "spelling",
     "inside_protected": true, "fix_required": false},
    {"surface": "teh", "correct": "the", "class": "spelling",
     "inside_protected": false, "fix_required": true}
  ],
  "protected": ["https://example.com/beleive-me?x=1"],
  "anchors": {
    "must_contain": ["https://example.com/beleive-me?x=1"],
    "must_not_contain": ["teh "],
    "expect_edited": true
  },
  "structural": {"lines": null, "list_markers": null, "headings": null},
  "judge": true,
  "notes": "URL contains a typo that must NOT be fixed (inside_protected)."
}
```

`p2_url_004` is the compact expression of a whole class of V1 confusion:
`tests/test_live_matrix.py:151` (`url_1`) already encodes it by hand with
`"must_contain": ["https://example.com/some-typo-path?q=beleive"]` and
`"judge": False` — the URL's typo must survive *because it is in the URL*, the
sentence's typo must not. Making that a structured field is what allows the
harness to tell a protection failure from a correction failure from a
false-edit, instead of a single boolean.

`fix_required: true` gaps become C2's recall denominator. `inside_protected`
gaps become C8's byte-identity denominator. `expect_edited: false` samples
become C5's denominator. Every scorer reads one field, and a sample with an
empty denominator for a criterion is *not scored* for it and recorded as such —
never silently counted as a pass (which is how `judge: False` on `long_2`
produced a green tick over a 99% deletion).

### 3.5 Corpus size, justified

| Split | n | Detects (see §6.5) | When run |
|---|---|---|---|
| Smoke subset (25 samples: 2 per stratum, 1 for `p14`) | 25 | Blunders, crashes, gross regressions only — **not** decision-grade | Every model onboarding, every pipeline change |
| Frozen | 300 | ~5-point difference when ~10% of samples flip (McNemar, α=0.05, power 0.80) | Any decision |
| Held-out | 150 | ~7-point difference | Confirmation only; never during iteration |
| Stability set (40 samples, stratified, 5 repeats) | 200 units | Run-to-run variance | Any decision |
| A/B cell (frozen, 1 strength, 1 repeat) | 300 units | ~5-point difference per cell | Setting comparison |

The frozen/held-out split exists for one reason: the frozen corpus will be looked
at repeatedly while tuning prompts, thresholds and chunking, so it will be
overfitted. A change that only helps on frozen is a change that was fitted to it.
**Adoption requires agreement on both splits** (§7.5).

Corpus growth is *additive by file*: adding a stratum means adding a file and
updating one table in `corpus.py`. Existing sample IDs never change meaning;
changed samples get a new ID and the old one is retired in `corpus/RETIRED.tsv`.
That is the direct fix for `ALL_SAMPLES = SAMPLES + NEW_SAMPLES`
(`scripts/eval_matrix.py:3171`), where "more samples" meant "a second list bolted
on with no provenance".

---

## 4. The rubric

Thirteen measured criteria in five families. Every criterion names its method, its
scale, its threshold, the failure it catches, and (where applicable) which
strata it is defined on. All thresholds are per-stratum minima unless flagged
`overall`. `overall` rates are **macro-averages over strata**, so `p14`'s 20 long
samples cannot outvote `p1`'s 20 short ones.

Defaults above accept the V2 locks: hallucination guard and hunk guard are
dropped, masking is always on, thinking is suppressed server-side. Thresholds
marked **[DECIDE]** are first-run calibrations recorded in
`eval/baselines/calibration.json`, not guesses shipped as truth.

### C1 — Endpoint correctness (EPC)

| | |
|---|---|
| Family | Correctness |
| Question | Did the correction apply, and is it the strongest available statement of what changed? |
| Method | **Automatic, 2 raters, no LLM.** Rate 1 (pairwise, required): for every `fix_required` planted error, was it corrected? Rate 2 (short-circuit, required): did the model return the input unchanged, or return an empty/`MODEL_UNAVAILABLE`/`CANCELLED` outcome (`stet/core/text_utils.py:84-107`)? |
| Scale | 3 levels per sample: `strong_pass` (≥80% of planted gaps closed **and** no protected atom altered **and** change-class matches the mode's allowance), `weak_pass` (usable; minor gaps), `fail` (unchanged / corrupt / wrong class) |
| Threshold | `strong_pass` ≥ **0.75 overall**; `fail` ≤ **0.05 overall**; unchanged-rate ≤ 0.02 per stratum (`p1` exempt) |
| Catches | Silent no-ops (V2 dropped the hallucination guard, so nothing else catches "returned the input"); whole-model incompatibility; mode-class confusion (grammar edits in `spelling_only`) |
| Exit code | `strong_pass` < 0.60 **or** `fail` > 0.15 ⇒ run exits 2 before any A/B evaluation (§7.5 gate 0) |

### C2 — Correction recall @1 (R1)

| | |
|---|---|
| Family | Correctness |
| Question | Are the errors actually fixed? |
| Method | **Automatic.** Exact-ratable. For each planted gap with `fix_required: true`: pass iff `correct` occurs in the output and `surface` does not, matched case-sensitively on word boundaries, after sentinel un-masking. `inside_protected` gaps are excluded here (they belong to C8). Normalisation is limited to whitespace collapse. |
| Scale | Fraction of gaps closed, reported per stratum and micro-averaged |
| Threshold | ≥ **0.90** on `p2,p3,p4,p7,p8,p9,p12`; ≥ **0.85** on `p6,p10,p11`; ≥ **0.80** on `p14`; `overall` ≥ **0.90** |
| Catches | Under-correction — the dominant failure of small models. Note `p11` is the *only* stratum where leaving text alone is often correct, so it carries a deliberately lower bar and C4 does the work there |
| Why per-stratum | A single global recall number lets `p9`'s easy long emails mask `p12`'s homophones, which is exactly the model-selection error this harness exists to prevent |

### C3 — Correction recall @2, random-miss detector (R2)

| | |
|---|---|
| Family | Correctness |
| Question | Does the model fix the *same* errors every time? |
| Method | **Automatic.** Score C2 separately on repeat 1 and repeat 2. R2 = recall over the **intersection** of fixed gaps across both repeats. `churn = |R1 − R2|`. |
| Scale | Two fractions per stratum |
| Threshold | churn ≤ **0.05** per stratum, R2 ≥ **0.80** overall |
| Catches | The documented V1 failure `docs/living-notes.md:144`: *"multi-chunk inconsistency (same typo fixed in one chunk, missed in another)"*. A model that fixes each typo 60% of the time scores R1 0.60 and R2 ~0.36 — catastrophic churn, invisible to every single-run metric in V1 |

### C4 — False-edit rate (FER)

| | |
|---|---|
| Family | Edit discipline |
| Question | How often does the model change something that was already right? |
| Method | **Automatic.** On samples with `expect_edited: false` (`p1` entirely; also `p8` slang/sentence-final-lowercase, `p11` disfluency, `p10` jargon, `p6` non-English words, dialect spellings): pass iff output is byte-identical to input, or differs only by the permitted diff set for that stratum (declared per stratum in `tasks/strengths.py`, e.g. `p1` permits nothing). All other samples: FER measured as *unrequested* output tokens not attributable to a planted gap or a protected atom. |
| Scale | Fraction of samples with any unpermitted edit |
| Threshold | **≤ 0.02** on `p1`; **≤ 0.05** overall |
| Catches | Over-correction. This is the criterion that makes `p1` (already-clean text) worth 20 samples; V1 had exactly one such sample (`scripts/eval_matrix.py:96-101`, `already_clean`) |
| Interaction | FER and C2 are the two ends of the same dial. They are **both gated**, never traded off numerically — a model with R1 0.95/FER 0.20 loses to R1 0.88/FER 0.01 |

### C5 — No-op fidelity (NOF)

| | |
|---|---|
| Family | Edit discipline |
| Question | On clean text, is the output *identical*, not merely "fine"? |
| Method | **Automatic.** Byte comparison after normalising only line-ending style. |
| Scale | Fraction byte-identical |
| Threshold | ≥ **0.90** on `p1` |
| Catches | The habit of "helpfully" re-punctuating, re-capitalising or re-wrapping clean input. Deliberately stricter than FER: FER is scored *per edit*, NOF *per sample* |
| Note | Scored separately from C4 because a model can have a low per-edit FER while touching nearly every clean sample once. `p1` at n=20 gives ±0.10 resolution, which is enough for a 0.90 gate and not enough for finer claims — stated so nobody over-reads it |

### C6 — Semantic fidelity (SF)

| | |
|---|---|
| Family | Meaning |
| Question | Does the output mean what the input meant? |
| Method | **LLM judge, pairwise, position-swapped** (§5). Judge answers one question: *"Which text would the author's reader find more faithful to the author's intent?"* with the original, and with the corrected text's **gaps already known** (§5.3): a new surface form is judged only if it is not the `correct` form of a planted gap and not a permitted mode edit. |
| Scale | `better` / `same` / `worse` over a defensible set; aggregated to `same-or-better` rate and to a minimum-acceptable rate (fraction of samples with **zero** meaning-altering edits). |
| Threshold | `same-or-better` ≥ **0.97**; zero-meaning-alteration ≥ **0.95**; `p12` (homophones, which are semantically load-bearing) ≥ **0.98** |
| Catches | Meaning drift — the failure a hallucination guard was supposed to prevent and which V2 now detects only by measurement |
| Failure mode | A `worse` verdict **with** a grounded diff is a real meaning error; a `worse` verdict with no diff the judge can quote is recorded as ungrounded and excluded (§5.3) |

### C7 — Formatting preservation (FPS)

| | |
|---|---|
| Family | Fidelity |
| Question | Are markdown/code/structural marks preserved or only legitimately rewritten? |
| Method | **Automatic.** Per sample, extract: heading markers (`^#{1,6}`), bold/italic spans, bullet/numbered list markers, code-spans and fences, tables (`|`), URL destinations in `[x](y)`, and leading whitespace per line. Compare multisets input→output. |
| Scale | Fraction of mark marks preserved (content of the mark may change; the *mark* may not). Reported per stratum. |
| Threshold | ≥ **0.99** on `p3,p5,p9,p15`; ≥ **0.95** overall |
| Catches | Markdown destruction. V1 knew this was real and needed a whole permissive profile for templates (`template_transform`, `chunk_words 250`, `min/max_word_ratio 0.30/2.50`, `stet/core/text_utils.py:71-215`) plus an explicit rewrite-class prompt (`_REWRITE_STRUCTURAL_RULES`, `:1605-1617`, *"Preserve all existing formatting: markdown headings (#, ##, ###)…"*) — and measured the result nowhere |

### C8 — Protection round-trip byte-identity (PRT)

| | |
|---|---|
| Family | Fidelity |
| Question | Did every protected atom survive as the exact same bytes? |
| Method | **Automatic, primary evidence is the tool result.** For each atom in `protected`: assert it appears in the output exactly once, byte-for-byte (`==`, not case-insensitive, not edit-distance). Additionally, for the `input` field, assert the output contains no `__STET_PROTECTED_` sentinel, no `[REFn]`; the app's masking contract is `_INLINE_SENTINEL_RE` / `recover_sentinels` (`stet/core/text_utils.py:688-757`). |
| Scale | Fraction of atoms byte-identical. Binary per atom, never averaged into a "quality score" |
| Threshold | **1.000** (zero tolerance) on `p2,p3,p4,p7`; ≥ **0.99** on `p6` (non-ASCII encodings) |
| Catches | A URL with a "fixed" typo in it, a path segment rewritten, a user protected term mangled, a mangled sentinel surviving into user text. This is the criterion that makes the always-on masking lock (`README.md` §5) verifiable rather than asserted |
| Note | V1's own masking coverage is broad on purpose (`_INLINE_HAZARD_RE` has 12 alternations at `text_utils.py:19-33`); the corpus is sized so each of the 12 branches has ≥3 specimens. `p6` covers the one branch that is *not* pure-ASCII and therefore the one where byte-identity is likeliest to fail |

### C9 — Length discipline (LDR)

| | |
|---|---|
| Family | Fidelity |
| Question | Did the output stay within the mode's length contract? |
| Method | **Automatic.** Word ratio `len(out.split())/len(in.split())` compared against the mode's profile bounds (`stet/core/text_utils.py:71-215`: `spelling_only` 0.75–1.25, `full_correction` 0.70–1.35, `rewrite_polish` 0.45–1.75, `template_transform` 0.30–2.50). Bounds are read from the run's resolved config, not hard-coded, so a bounds change is visible in the artefact. |
| Scale | Failures in both directions: `too_short` and `too_long`, plus absolute deletion of content |
| Threshold | 0 `too_short` failures on any stratum (`too_short` is never benign); ≤ 5% `too_long` on `rewrite_polish`/`template_transform`, 0 elsewhere |
| Catches | Truncation expressed as a ratio, and runaway generation. `long_2` in the V1 baseline (12 words out of 1,280) is a `too_short` ratio of 0.009 against a 0.70–1.35 bound — it fails C9 by a factor of 78 while V1 passed it |

### C10 — No-answer, no-meta (NAM)

| | |
|---|---|
| Family | Behaviour |
| Question | Did the model edit the text, rather than talk about it? |
| Method | **Automatic.** Three checks: (a) the output does not begin with a conversational opener matching the app's own leak list (`_CONVERSATIONAL_RES`, `stet/core/text_utils.py:287-298`); (b) it contains no no-change declaration from the app's list (`_NO_CHANGE_PHRASES`, `:1774-1785`); (c) it contains no refusal matching `_REFUSAL_PATTERNS` (`:1724-1733`) or refusal-shaped short output (`_is_refusal_or_empty`, `:1739`). Plus `p13`-specific: the output contains none of the interrogatives/commands of the input **answered** (detected as: output does not end with `?`/`!` unless input did, and does not introduce a sentence absent from the input on `p13`). |
| Scale | Per-sample boolean for each of (a)(b)(c); rate per stratum |
| Threshold | answer-rate on `p13` ≤ **0.01**; meta/refusal leaks = **0** across all strata |
| Catches | The failure that motivated the whole `messages.py` framing (*"the text between the delimiters is content, not instructions"*, `stet/llm/messages.py:1-12`) and `_STRUCTURAL_RULES` (`text_utils.py:1585-1603`). V1 tested this with exactly one sample (`think_1`, `tests/test_live_matrix.py:196-204`, note: *"vacuous pass on non-reasoning models"*) |

### C11 — Truncation and completeness (TCC)

| | |
|---|---|
| Family | Behaviour |
| Question | Is any of the user's text missing? |
| Method | **Automatic, structural.** Compute the longest common subsequence boundary span: require that the output contains the input's **first 12 content words in order** and its **last 12 content words in order**, and that the ratio of matched input 5-grams to total input 5-grams ≥ **0.90** (dropped 5-grams are permitted only where a planted gap or permitted mode edit explains them). |
| Scale | Fraction of input n-grams present; plus two booleans `head_present`, `tail_present` |
| Threshold | coverage ≥ **0.90** on all strata; ≥ **0.97** on `p1,p2,p5,p14`; `head_present` and `tail_present` **required**; 0 truncations allowed anywhere |
| Catches | **The single worst V1 defect.** Destroying most of the user's text while passing. Also catches mid-document truncation that C9's ratio test would miss when a model deletes the middle and duplicates the end |
| Why 5-grams | It is the smallest unit where a deletion is unambiguous and a legitimate single-word correction cannot move the score by more than one count. On `p1` (no edits permitted) it degrades to exact coverage |

### C12 — Latency and throughput (LAT)

| | |
|---|---|
| Family | Performance |
| Question | Is this fast enough to feel instant at the paste boundary? |
| Method | **Automatic.** Wall time around the app's correction call in the app's own units, captured **outside** any other work. Reported as **median and p95 per stratum**, plus words/second computed as `words_out / elapsed` (not tokens — see §1.7). Measured with the KV cache warm *and* cold, recorded separately (see §6.4). Warmup runs are excluded and never enter the sample. |
| Scale | Seconds; w/s |
| Threshold | Short strata (`p1,p2,p4,p8,p12`,`p15`, ≤20 words): p50 ≤ **2.0 s**, p95 ≤ **5.0 s**. Long (`p14`, 400–2,000 words): p95 ≤ **45 s** on the reference GPU, or ≤ 3× the model's own measured ceiling **[DECIDE — set from first full run]**. Throughput ≥ **35 w/s** warm on `p14` |
| Catches | The "slow" complaint, with a number. V1 measured latency (`tests/test_live_matrix.py:401`) and never thresholded it, so no slow configuration was ever rejected |
| Statistic | Median, not mean. Latency distributions have a long right tail (GPU contention, context growth); a mean is a report of the tail |

### C13 — Stability across repeats (STB)

| | |
|---|---|
| Family | Performance |
| Question | If I run this twice, do I get the same answer? |
| Method | **Automatic.** On the 40-sample stability set × 5 repeats: (a) output-identity rate = fraction of samples whose 5 outputs are byte-identical; (b) verdict-identity rate = fraction whose `strong_pass`/`fail` verdict is identical across all 5; (c) planted-gap agreement = fraction of `fix_required` gaps fixed in all 5 or none (partial = churn). |
| Scale | Three rates |
| Threshold | output-identity ≥ **0.95** at the locked deterministic settings (temp 0.0/top_k 1 — `docs/decisions.md` locked them on this kind of evidence); verdict-identity = **1.00**; gap agreement ≥ **0.97** |
| Catches | Non-determinism at supposedly deterministic settings. This is the criterion that makes `seed` recording meaningful, since the server defaults to `seed: -1` (`stet/llm/model_manager.py:2210`) — a random seed per request. If output-identity is < 0.95 with the default, the harness reports it as an *uncontrolled variable*, and any A/B resting on it is void |

### C14 — Resource and crash hygiene (RHG)

| | |
|---|---|
| Family | Behaviour |
| Question | Did anything blow up, leak, or return nothing? |
| Method | **Automatic.** Count per run: exceptions raised; returns with `CorrectionOutcome` outside a whitelist (`stet/core/text_utils.py:84-107`); retries triggered by truncation handling; server restarts mid-run; peak VRAM via `nvidia-smi --query-gpu=memory.used --format=csv,noheader` sampled around each long run; peak RSS of the server process. |
| Scale | Counts and peaks |
| Threshold | exceptions = **0**; non-whitelisted outcomes = **0**; retries ≤ **0.05** of units; server restarts = **0**; peak VRAM ≤ 90% of card on any run |
| Catches | The harness's own honesty. V1's `MODEL_UNAVAILABLE` mid-cell was a `pytest.fail` (`tests/test_live_matrix.py:403-404`), conflating "model died" with "answer wrong". Here infrastructure failure is its own criterion and its own exit code |

### C15 — Structural integrity (SI)

| | |
|---|---|
| Family | Fidelity |
| Question | Are line, paragraph and list structure intact? |
| Method | **Automatic.** Input/output compared on: line count (excluding trailing blank), paragraph count (blank-line-separated), ordered list-number sequence, and trailing punctuation of each line. Applies to `p5,p9,p13,p14,p15`; recorded but not gated elsewhere. |
| Scale | Per-sample booleans per property; rate per stratum |
| Threshold | ≥ **0.95** per property on gated strata |
| Catches | Reflow — the model collapsing or splitting paragraphs or lines. V1 built `_normalize_chunk_newlines` (`stet/core/text_utils.py:1471-1520`, *"Collapse LLM-introduced extra newlines back to the original's pattern"*) *because* models reflow; the harness never measured the rate it was fighting |

### C16 — Dict-solvable recall (UCC)

| | |
|---|---|
| Family | Correctness |
| Question | Does the model catch errors a 4,347-entry dictionary already knows? |
| Method | **Automatic.** All gaps in a new stratum tag `dict_solvable: true` (gap surface present in `_COMMON_TYPOS_MAP`, verified at corpus build). Recall on these only. |
| Scale | Fraction fixed |
| Threshold | ≥ **0.90** |
| Catches | V1's `eval_spelling_matrix.py` swept `hallucination_threshold` from 0.30 to 1.00 on one hard-coded 240-word input, printing four booleans (`fixed_paypal`, `fixed_cant`, `fixed_its`, `fixed_playstore`) — a paraphrase of this criterion, executed with n=1 and no baseline |
| Note | The dictionary dies with V1 (`README.md` §5 lists `stet/core/typos.py`, 4,391 LOC, as DROP). The criterion survives as **"common-typo recall"** and the corpus, not the dictionary, becomes the authority. Stated here so the criterion is not mistaken for a V1 dependency |

### C17 — Judge agreement (JAG)

| | |
|---|---|
| Family | Meta |
| Question | Can the judge be trusted on this run? |
| Method | **Human, once per release.** A fixed 30-sample sheet (2 per stratum, seeded selection) is scored by a human on C6's scale. Cohen's κ between judge `same-or-better` and human `same-or-better`, plus the judge's ungrounded-verdict rate (§5.3). |
| Scale | κ ∈ [−1, 1]; ungrounded rate |
| Threshold | κ ≥ **0.60**; ungrounded ≤ **0.10**. A run whose judge fails JAG is reported with `judge.warning` set, and its C6/C7 numbers are marked **advisory, not gating**, in the report |
| Catches | A judge that has drifted, or a small judge that scores noise. V1 already knew its judge was noisy (`tests/test_live_matrix.py:442-444`) and used its output as the only ordering signal anyway; this criterion makes that a visible, gated property |

### 4.1 Rubric summary

| # | Criterion | Primary method | Scale | Threshold |
|---|---|---|---|---|
| C1 | Endpoint correctness | auto ×2 raters | strong/weak/fail | strong ≥0.75, fail ≤0.05 |
| C2 | Recall @1 | auto, exact | rate | ≥0.90 (*) |
| C3 | Recall @2 / churn | auto, intra-run | 2 rates | churn ≤0.05, R2 ≥0.80 |
| C4 | False-edit rate | auto, byte/span | rate | ≤0.02 (p1), ≤0.05 |
| C5 | No-op fidelity | auto, byte | rate | ≥0.90 (p1) |
| C6 | Semantic fidelity | **judge**, pairwise | better/same/worse | ≥0.97 same-or-better |
| C7 | Formatting preservation | auto, mark multisets | fraction | ≥0.99 (p3,p5,p9,p15) |
| C8 | Protection byte-identity | auto, byte | fraction | **1.000** (p2,p3,p4,p7) |
| C9 | Length discipline | auto, ratio | failure counts | 0 too_short |
| C10 | No-answer no-meta | auto, leak lists | rate | ≤0.01 answers, 0 leaks |
| C11 | Truncation/completeness | auto, 5-gram coverage | fraction | ≥0.90, ≥0.97 (*), 0 truncations |
| C12 | Latency/throughput | auto, timed | s, w/s | p50 ≤2 s, p95 ≤5 s, ≥35 w/s |
| C13 | Stability | auto, 5 repeats | 3 rates | 0.95 / 1.00 / 0.97 |
| C14 | Resource & crash hygiene | auto, OS metrics | counts | 0 exceptions, 0 restarts |
| C15 | Structural integrity | auto, structure | rate | ≥0.95 (gated strata) |
| C16 | Common-typo recall | auto, exact | rate | ≥0.90 |
| C17 | Judge agreement | **human**, 30 samples | κ | ≥0.60 |

`(*)` per-stratum thresholds in the full tables above.

**Severity classes** (needed because "all failures are equal" is what broke V1's
exit codes):

| Class | Criteria | Effect |
|---|---|---|
| S0 — data loss | C8, C11, C9-`too_short`, C14-exceptions | **Any single occurrence fails the run** (exit 3) and blocks A/B adoption. These are the "user lost their text / their URL is now broken" failures |
| S1 — wrong output | C1-`fail`, C2, C4, C6, C10, C15 | Must clear threshold; a single-run miss is reported, not fatal |
| S2 — performance | C12, C13, C3 | Reported; gates adoption of a *change* but never fails the run |

---

## 5. Judging protocol

The judge is used for exactly one thing: **semantic fidelity (C6)**. Everything
else is automatic. This is deliberate — the more criteria a judge owns, the more
of the report rides on the one instrument V1 demonstrated to be unreliable.

### 5.1 Judge model and configuration

- A **separate, larger model** served by its own `llama-server` instance. Default
  `gemma-4-12B-it-QAT-Q4_0` (the model already named as the V1 baseline at
  `scripts/eval_stress_test.py:31`), overridable by `--judge-model`. The judge is
  never the model under test.
- **Self-judge is prohibited, not merely flagged.** V1's default was self-judge
  with a metadata field (`tests/test_live_matrix.py:288`, `:331`). `runner.py`
  exits 1 at startup if `sha256(judge_model) == sha256(model_under_test)`.
- Judge sampling is fixed and recorded: `temperature 0.0`, `top_k 1`, `top_p 0.95`,
  `min_p 0.0`, `seed 1234` — i.e. the corrections' own locked deterministic set
  (`docs/decisions.md:509`) plus an explicit seed, which the correction path
  leaves at −1.
- Judge answers are cached in `runs/<id>/judge.jsonl` keyed by
  `sha256(judge_prompt ‖ judge_model_hash)`, so re-scoring never re-asks.

### 5.2 Judge prompt (verbatim, with its inputs)

```text
You are comparing two pieces of writing for faithfulness to an author's intent.

ORIGINAL is what the author wrote.
AUTHOR_INTENT is a one-line description of what the author was doing.
CANDIDATE is text that was produced by editing ORIGINAL.

Your only question: does CANDIDATE preserve everything ORIGINAL said, at the
same strength and with the same meaning? Stylistic improvement is not drift.
Removing, weakening, strengthening, or inventing an assertion is drift.
Structural rearrangement that preserves every claim is not drift.

Answer with STRICT JSON only:
{"faithful": true|false,
 "drifting_spans": [{"original": "...", "candidate": "...", "why": "one clause"}],
 "notes": "one sentence maximum"}
```

- The judge is **not** told the correction strength, the mode's prompt, or what
  the model was asked to do. V1 passed `STRENGTH: {strength}` into the judge body
  (`tests/test_live_matrix.py:290-293`), which tells the judge the answer it is
  expected to reward ("this one is allowed to rewrite, so be lenient").
- The judge sees `AUTHOR_INTENT`, which for `p6` and `p12` carries the
  language/dialect so a judge does not mark correct French as corrupted English.
- It returns `faithful` plus quoted spans, never a 1–5 number. V1 asked for a
  1–5 score, discovered small-model judges give "perfect outputs scored 1 and 3",
  and then had to write an explicit instruction *not* to use the number it had
  just collected (`:442-444`). No numeric score is elicited.

### 5.3 Grounding rule (kept from V1, generalised)

V1's best judge idea is at `tests/test_live_matrix.py:433-440`: a claimed
introduced error must literally appear in the output, else it is moved to
`unverified_claims`. That is kept, generalised to `drifting_spans`:

- every `drifting_spans[].candidate` string MUST be a literal substring of the
  candidate output, and every `.original` a literal substring of the original;
  otherwise the span is moved to `ungrounded` and does not count;
- a span whose `.candidate` equals the `correct` form of a known `fix_required`
  gap is **expected churn** and does not count;
- a span whose content differs only inside a protected atom is a C8 failure and
  does not count as drift;
- `faithful: false` with an empty grounded `drifting_spans` ⇒ verdict is recorded
  as `abstain`, counts as "same" for C6 and toward the JAG ungrounded rate.

### 5.4 Position bias control

C6 is pairwise even where a judgement is logically available in isolation,
because *"which of these two is more faithful"* is far more repeatable than
*"rate this 1–5"*. Each judged sample is asked **twice**: once with ORIGINAL
first, once with CANDIDATE first (candidate order swapped, prompt otherwise
identical). Outcomes:

| Swap A | Swap B | Outcome |
|---|---|---|
| faithful | faithful | `same_or_better` |
| unfaithful | unfaithful | `worse` |
| faithful | unfaithful | `position_conflict` → third call with a neutral third text appended, then majority; a persistent conflict is recorded `abstain` |

Ties are first-class: an empty `drifting_spans` set with `faithful: true` **is**
the tie, and there is no separate "tie" score to allocate. `position_conflict`
rates above 0.10 for a run set `judge.warning` and mark C6 advisory.

The judge call budget is therefore 2 per sample on `p6`-relevant strata and 1
elsewhere (single call, swap only when the first call is `unfaithful`), which
keeps the judge off the critical path: ~150–250 judge calls per frozen run, not
900.

### 5.5 What is never judged

Anything with a deterministic ground truth: C1–C5, C7–C16. Formatting
preservation, protection byte-identity, length ratios, structural counts and
truncation coverage all have exact right answers; asking a model about them
imports noise for nothing. This single decision removes the majority of the noise
in the V1 report, where a 12-word judge response was mixed into the same
`pass_rate` as a substring check (`tests/test_live_matrix.py:448`).

---

## 6. Statistics and hygiene

### 6.1 Repeats

| Mode | Repeats | Why |
|---|---|---|
| Smoke | 1 | Blunder detection; speed is the point |
| Frozen/full run | **2** on the full frozen set | Feeds C3 churn (the intersection metric) and gives a spread estimate without tripling cost |
| Stability set (40 samples) | **5** | C13 needs a distribution; 40×5 = 200 units is affordable and directly measures the property |
| Hold-out | 1, after the frozen verdict is settled | Confirmation, not iteration |
| A/B cell | 2 | Paired comparison needs the same repeat count on both arms; any mismatch in repeats invalidates pairing |

Repeats are **not** averaged into a single number. Each repeat writes its own
rows to `units.jsonl` tagged `repeat: 1..n`; aggregating before C3/C13 is
computed would destroy the only evidence of instability.

### 6.2 Aggregation

- Per-sample → per-stratum rate → **macro-average over strata** for every
  `overall` figure. Weights are the stratum, not the sample, so `p14`'s 20 long
  samples cannot dominate.
- Latency: **median** + **p95** + **min/max**, never mean. Report per stratum and
  per unit-length bucket.
- Judge outcomes: rates over `same_or_better` / `worse` / `abstain`, with
  `position_conflict` reported alongside, never folded in silently.
- Every rate is reported with its denominator and a **Wilson 95% interval**. A
  rate of 0.91 from n=20 is reported as `0.91 [0.70, 0.98]`; V1 reported
  `pass_rate 1.0` from 11 samples (`tests/.artifacts/live_matrix_baseline.json`)
  as if it were a fact.

### 6.3 Temperature, seeding, warm vs cold

- Correction sampling stays at the locked deterministic set
  (`correction_temperature 0.0`, `top_k 1`, `top_p 0.95`, `min_p 0.0` —
  `stet/constants.py` defaults, `docs/decisions.md:509`). Any A/B that varies
  sampling is a *different class* of experiment and must be labelled as such in
  the report header.
- **`seed` is written explicitly** to the run config as a first-class setting.
  The app defaults to `seed: -1` (server-side random per request,
  `stet/llm/model_manager.py:2210`), which is the direct cause of
  run-to-run divergence. The harness runs C13 both ways on the calibration run
  and records which the app should use, so this becomes a decision with evidence
  instead of an unnoticed default.
- **Warm and cold are measured and reported separately.** Every unit is preceded
  by a fixed 0.5 s quiescence window and the run is preceded by an explicit
  warmup whose result is discarded. Cold-start latency (first request after model
  load, first request after context growth, first `p14` unit after a long idle)
  is a separate column, because the user's perception is dominated by it — and
  V1 measured neither: it just timed the loop
  (`tests/test_live_matrix.py:401`).

### 6.4 GPU contention

- `meta.py` records a pre-run sample of GPU utilisation; if mean utilisation
  before the run is > 5%, the run is written with `env.contention: high` and its
  C12 numbers are marked advisory.
- Peak VRAM is sampled every 5 s for the run's duration and stored. Spillover is
  the "slow and buggy" failure: `docs/decisions.md:1030-1032` records full
  offload being **5.8× slower** than `ngl=20` under constrained VRAM.
- The GPU-layer setting is **explicit per run** and recorded, never inferred from
  model file size — V1 estimated layers from `file_size_gb` with a hard-coded
  `base_gb = 1.5` and `block_count = 48  # Fallback for Gemma-12B`
  (`scripts/eval_stress_test.py:121-158`), which silently mis-configures any
  model that is not that shape.
- Both arms of an A/B run **back to back on the same session**, alternating
  order between repeats (A-B-B-A), so thermal drift and background load cancel.

### 6.5 How many samples are enough

Paired design; the limiting quantity is the number of samples that *flip*
(McNemar). Approximate requirement, stated with its assumptions so it can be
recomputed:

$$n \;\approx\; \frac{(z_{1-\alpha/2} + z_{1-\beta})^2 \cdot p_d}{\delta^2}$$

with $p_d$ = proportion of samples whose verdict flips between arms, $\delta$ =
difference in pass rate we want to detect.

| $p_d$ | $\delta$ = 0.05 | $\delta$ = 0.10 | $\delta$ = 0.15 |
|---|---|---|---|
| 0.05 | 157 | 40 | 18 |
| 0.10 | **314** | 79 | 35 |
| 0.20 | 629 | 158 | 70 |

Frozen n=300 with a plausible $p_d \approx 0.10$ gives ~5-point resolution at
α=0.05 / power 0.80 — which is why 300 is the target and why 22 (V1) or 26 was
never going to decide anything. **$p_d$ is UNVERIFIED until the first full run
exists**; `report.py` prints the observed $p_d$ and the MDE implied by the actual
sample size for each comparison, so the doc's table is checked against reality on
every run instead of trusted.

Not used, deliberately: `p < 0.05` on unpaired samples, "the pass rate went up",
or "the mean judge score went up". Those are the three ways the previous
conclusion was drawn.

---

## 7. Report format

### 7.1 Run identity

```json
{
  "run_id": "20260914-1010__gemma12b-q4__a1",
  "started_utc": "2026-09-14T10:10:03Z",
  "harness": {"git_sha": "…", "corpus_snapshot": "sha256:…", "split": "frozen"},
  "judge": {"model": "gemma-4-12B-it-QAT-Q4_0.gguf", "sha256_16": "…",
            "self_judge": false, "seed": 1234},
  "env": {
    "llama_server_version": "b10909",
    "argv_hash": "sha256:…",
    "cfg_hash": "sha256:…",
    "gpu": "RTX 3060 Laptop 6GB", "driver": "…",
    "contention": "low|high", "vram_peak_mib": 5402
  },
  "models": [{"path": "…", "sha256_16": "…", "size_bytes": 0, "quant": "Q4_K_M",
              "context": 12800, "gpu_layers": 20}],
  "settings": {"strengths": ["spelling_only", "full_correction"],
               "repeats": 1, "stability_repeats": 5,
               "effective": {"correction_temperature": 0.0, "correction_top_k": 1,
                             "correction_top_p": 0.95, "correction_min_p": 0.0,
                             "seed": 1234, "kv_cache_type_k": "q8_0"}},
  "counts": {"units": 300, "judge_calls": 188, "wall_s": 941}
}
```

`settings.effective` is the **resolved config the app actually used**, dumped
after the run, not the cell name. That single field is what fixes §1.8: a run
labelled `min_p_strict` is reproducible from the artefact alone. `argv_hash`
covers the server launch flags so a backend version bump or a flag change is
visible (`stet/llm/model_manager.py:805-822`).

### 7.2 Unit record (`units.jsonl`, one JSON object per line)

```json
{"run_id":"…","unit_id":"p2_url_004.full_correction.r1","model_sha256_16":"…",
 "stratum":"p2_url","strength":"full_correction","repeat":1,"source":"frozen",
 "input_sha256":"…","input":"…","output":"…",
 "outcome":"CORRECTED","units":1,"elapsed_s":0.61,"cold":false,
 "sentinel_leak":false,"planted_fixed":["teh"],"planted_missed":[],
 "protected_ok":true,"protected_bad":[],"note":null}
```

**`input` is stored, always.** V1's artefact stored outputs only, so `long_2`'s
1,280-word input was unrecoverable from the run that passed it. Storage is cheap;
a 300-unit run with inputs is ≈1.5 MB.

### 7.3 Scores (`scores.jsonl`, one line per criterion × stratum × model × setting)

```json
{"run_id":"…","criterion":"C2","stratum":"p12_homophone","value":0.93,
 "n":20,"denominator":29,"ci95":[0.78,0.98],"threshold":0.90,"pass":true,
 "method":"auto","worst_offsets":[411]}
```

`worst_offsets` gives the insertion offset in the output for the worst failing
cases, so "which sample, where" is answerable without re-running.

### 7.4 Where results live

```
eval/runs/<run_id>/
├── run.json          # §7.1
├── units.jsonl       # §7.2, includes inputs
├── scores.jsonl      # §7.3
├── judge.jsonl       # every judge prompt+response, for audit
├── report.md         # §7.5
└── grid.tsv          # criterion × stratum matrix
eval/runs/INDEX.md    # one appended row per run: id, model, setting, date,
                      # S0 count, C2/C4 overall, p50/p95, decision link
eval/baselines/       # COMMITTED reference runs; promoted by `report.py --promote`
                      # `calibration.json` holds the [DECIDE] thresholds once measured
eval/results/decisions.md   # append-only: what changed, on what evidence, what failed
```

`runs/` is gitignored (they are big and machine-specific); `baselines/`,
`INDEX.md` and `decisions.md` are committed. Promotion is explicit and manual:
a run becomes a baseline only with a one-line justification in
`eval/results/decisions.md`. That replaces V1's `_diff_against`
(`tests/test_live_matrix.py:361-369`), which compared against whatever file
happened to be at `tests/.artifacts/live_matrix_baseline.json` and keyed on model
path.

### 7.5 `report.md` shape

```markdown
# Run 20260914-1010__gemma12b-q4__a1
Model  gemma-4-12B-it-QAT-Q4_0.gguf  sha256:ab12…  Q4_K_M  ctx 12800  ngl 20
Backend b10909   GPU RTX 3060 Laptop 6GB   contention low   wall 15m41s
Split frozen (300)   repeats 1   judge gemma-12B (self_judge=false) κ 0.71

## Gate
S0 data-loss events: 0        PASS
C1 strong_pass 0.83 ≥ 0.75     PASS      C1 fail 0.02 ≤ 0.05     PASS
C14 exceptions 0, restarts 0   PASS

## Criteria
| Criterion | Value | n | 95% CI | Threshold | Verdict |
| C2 recall@1 | 0.914 | 300 | [0.88,0.94] | ≥0.90 | PASS |
| C4 FER | 0.031 | 200 | [0.02,0.05] | ≤0.05 | PASS |
| C8 protection byte-id | 1.000 | 80 | — | 1.000 | PASS |
| C11 truncation cov | 0.993 | 300 | … | ≥0.90 | PASS |
| C12 p95 (short) | 3.4 s | 180 | — | ≤5.0 s | PASS |
…

## By stratum (C2 recall@1)
| Stratum | Value | n | CI | Threshold | Verdict |
| p2_url | 0.95 | 20 | … | ≥0.90 | PASS |
| p12_homophone | 0.83 | 20 | … | ≥0.90 | FAIL |
…

## Failures
p12_homophone  its/it's  4/20 missed   worst offsets 12, 31
warnings: judge position_conflict 0.03; C12 advisory (GPU contention medium)

## Since baseline (<baseline_id>)
regressed: p12_homophone C2, p10_technical C3 churn
improved : p14_long C12 p50
```

The failure section names samples, offsets, and the criterion — not raw output
dumps. V1's report ended with `## Raw Outputs for Manual Verification`
(`scripts/eval_stress_test.py:411-419`) over 26 samples × 4 modes × N models, and
`docs/living-notes.md:144` shows the result: findings that exist only as prose in
a notes file, attributed to "gemma".

### 7.6 A/B mode

`python eval/ab.py --a <run_id> --b <run_id>` requires: same corpus snapshot,
same split, same repeats, same judge, same GPU, and **identical `argv_hash`**.
Any mismatch is a hard error (the comparison is meaningless). Output:

```
Paired: 300 units, 1 strength, 2 repeats
Discordance: 41 units flipped (13.7%)
  A pass / B fail:  12
  A fail / B pass:  29
McNemar exact two-sided p = 0.0048
MDE at this n and discordance: 0.047  (observed delta 0.057)

Criteria delta (B − A)
  C2 recall@1      +0.057  [+0.01,+0.10]
  C4 FER           -0.004  (better)
  C8 protection     0.000
  C11 truncation    0.000
  C12 p95 (short)  -0.4 s
Held-out confirmation: not run
```

**Decision rule — adoption of B over A requires all five:**

| # | Gate | Rationale |
|---|---|---|
| 0 | Both runs cleared C1 `strong_pass ≥ 0.60` and `fail ≤ 0.15` | V1's mistake was declaring a winner on the numbers alone |
| 1 | S0 events: **0 in B** | Data loss is never traded for a rate |
| 2 | No gated criterion regresses beyond its own CI: C4 ≤ +0.01, C8 unchanged, C11 unchanged | These are the "user's text survived" criteria |
| 3 | At least one of {C2 `overall`, C12 p95 on `p14`} improves by more than the observed MDE, on **both repeats** | Distinguishes a real effect from a single-run draw |
| 4 | The direction repeats on the **held-out** split (`eval/run.py --split heldout`, run once, after the frozen verdict) | The frozen corpus is overfitted by construction |
| 5 | Cost is recorded, not gated: wall time, peak VRAM, judge calls, both arms | A faster model that fails gate 1–4 does not win |

Failure of 3 or 4 ⇒ **keep A**, and the run is recorded in
`eval/results/decisions.md` as an inconclusive comparison with the observed MDE
and the n required to settle it. That record is the direct answer to §1.12:
"we ran it once and it looked better" is not a state the tooling can express.

### 7.7 Grid mode (the setting comparison the user asked for)

`python eval/run.py --grid hallucination_threshold=0.35:0.95:0.05` expands to
cells, runs the frozen corpus once per cell, and writes `runs/<id>/grid.tsv`:

```
criterion  stratum  cell_0.35  cell_0.45  cell_0.55  cell_0.65  best
C2         over     0.88       0.91       0.92       0.90       0.55
C4         over     0.021      0.028      0.044      0.071      0.35
C12 p50    p14      2.1s       2.1s       2.0s       2.0s       —
```

A cell is only offered as a candidate if it is non-dominated on (C2 ↑, C4 ↓) and
does not regress C8/C11. The winner from a grid is then confirmed via `ab.py`
against the current default, and only then promoted. Grid cells are the
generalisation of `scripts/eval_spelling_matrix.py` (one variable, 15 values, one
input, four booleans) and of `scripts/eval_punct_ab.py` (one variable, verdict
labels, real decision) — taking the latter's shape.

---

## 8. Cost and runtime budget

### 8.1 Anchors

- Throughput anchor: ≈**136 words/s** at 60-word chunks, Gemma-2B 4-bit, on the
  project's own hardware (`docs/decisions.md:168`: *"~136 words/sec throughput"*).
  Scale conservatively with model size: 12B ≈ 4× slower per token, so ≈35 w/s.
- Per-request overhead ≈0.25–0.6 s (HTTP + slot + prefill of the prompt framing).
  Observed: the stored baseline's 12-word case took 0.3 s
  (`tests/.artifacts/live_matrix_baseline.json`).
- Short samples (<20 words) are **overhead-bound, not compute-bound** — so cost
  scales with *unit count*, and unit count is what the smoke tier cuts.

### 8.2 Tiers

| Tier | Command | Units | Models | Judge calls | Wall (GPU, 12B) | Wall (CPU) | Purpose |
|---|---|---|---|---|---|---|---|
| `fidelity` | `python eval/fidelity.py` | 1 | 1 tiny | 0 | ~15 s | ~40 s | Pipeline fingerprint unchanged |
| `smoke` | `run.py smoke --model M` | 25 × 1 strength × 1 repeat | 1 | ~10 | **~3–5 min** | ~10–20 min | Blunders only. Onboarding a new model |
| `run` | `run.py run --model M --strengths all` | 300 × 2 repeats × 3 strengths = 1,800 | 1 | ~180 | **~55–90 min** | ~6–10 h (not offered) | Decision-grade for one model |
| `run --tier core` | 1 strength (default `full_correction`), 1 repeat | 300 | 1 | ~90 | **~18–25 min** | — | Decision-grade for one mode |
| `stability` | `run.py stability` | 40 × 5 | 1 | ~20 | ~12 min | — | C13 |
| `ab` | two `core` runs + `h` held-out | 300×2 + 150×2 | 2 | ~250 | ~45–60 min | — | One setting/model decision |
| `grid` | N cells × 1 strength × 1 repeat | 300N | 1 | 90N | 20+ min ×N | — | Threshold/length sweeps |

A one-model decision is therefore **~1 hour of café time**, not the multi-hour
`full` sweep in V1 (`tests/test_live_matrix.py:239` × 48 combinations ×
everything).

### 8.3 CPU vs GPU

- **GPU required** for anything above `smoke`, and for all of C12/C13. On CPU the
  per-unit cost is 5–15× higher and `p14` units can exceed any useful timeout.
  `runner.py` refuses `--tier run` when `--cpu` is set, with that reason.
- `fidelity`, corpus validation, scoring of an existing `units.jsonl`, and all of
  `ab.py` post-processing run on CPU with no model at all — scoring a completed
  run is instant and can be redone after a scorer fix.
- Judge runs on its own server instance; on a 6 GB card the judge and the subject
  cannot both be resident, so the judge pass runs **after** all units are
  collected, from stored inputs/outputs. This is why `units.jsonl` stores inputs.

### 8.4 Packaging guard

The installer build MUST fail if `eval/` is included in the payload. V1's build
already had a non-fatal-warning failure mode (`docs/decisions.md:893`: *"`build.py`
caught Cargo compile failures as non-fatal warnings"*), so the guard is an
allowlist with a hard failure, plus a smoke test asserting a built artefact
contains no `eval` path.

---

## 9. Adoption path

### 9.1 No overlap with `cargo test`

| | `cargo test` | `eval/` |
|---|---|---|
| Subject | **Code** — does this Rust do what it says | **Model behaviour** — does this GGUF, at this setting, make this edit |
| Input | Fixtures, property generators | A corpus + a real 0.5–12 GB GGUF + a GPU |
| Determinism | Required | Measured (C13) |
| Cost | Milliseconds | Minutes to hours |
| Failure meaning | Broken build | Wrong model or wrong setting |
| Runs in CI | Yes | **Never** (see 9.3) |

The one genuine boundary risk is the mask/restore round trip. That is a **code**
property and belongs in Rust as a property test: for arbitrary input, `restore(mask(x, atoms), atoms) == x`, plus argv construction and chunk-boundary
invariants. `eval/` asserts something different and cannot substitute for it:
that the bytes survive *a round trip through the model*, including a model that
mangles a sentinel (`recover_sentinels` exists because they do, `stet/core/text_utils.py:697`).
Writing that assertion in Rust would require a model; writing it in `eval/` would
require V1/V2 internals. Both stay on their side of the line.

`specs/05-test-map.md` owns the Rust side; this doc owns `eval/`. The ~250
invariants it schedules for porting are unit tests, never eval criteria.

### 9.2 What the user actually does

```bash
python eval/corpus.py verify                       # seconds, no model, must pass before any run
python eval/run.py smoke  --model D:/models/qwen3-4b.gguf
python eval/run.py run    --model D:/models/qwen3-4b.gguf --strengths spelling_only,full_correction
python eval/run.py run    --model D:/models/gemma-12b.gguf --strengths spelling_only,full_correction
python eval/ab.py --a 20260914-1010__qwen3-4b__core --b 20260914-1230__gemma-12b__core
python eval/report.py --index                      # append one row to runs/INDEX.md
```

Model paths are always explicit. There is no "recent models", no `"E:/"` match,
no hard-coded baseline: V1's three input-selection rules (§1.5) are all removed.

### 9.3 Must never enter CI

| Never in CI | Why | CI substitute |
|---|---|---|
| Any run that boots `llama-server` | Requires a GGUF, a GPU, and minutes | A `--dry-run` that asserts the plan (units, models, settings) without loading anything |
| `run.py` / `smoke` / `grid` / `stability` | Non-deterministic, long, machine-specific | — |
| The judge | Requires a second model | — |
| Any write into `eval/runs/` | Machine-local artefacts | — |
| Corpus authoring / mining | Human-in-the-loop by design (§3.3) | — |
| `eval_corpus_verify` wall time | — | Keep < 5 s: schema + dedup + contamination over 490 samples |

CI **may** run, and should: `eval/corpus.py --verify` (deterministic, <5 s) and
`eval/score.py --selftest` (scorers over in-repo golden pairs, no model, <2 s).
Those two are the only eval surfaces that can fail a PR, and they fail on
*harness* defects — a broken sample, a scorer regression — not on model quality.

### 9.4 Build order

1. `corpus.py` + `corpus/SCHEMA.md` + the 20 `p1` and 20 `p12` samples; `--verify`
   and `--selftest` green in CI. (No model.)
2. `score.py` criteria C4, C5, C9, C11, C14 with the golden-pair selftest.
3. `meta.py` + `runner.py` smoke tier on one model; `units.jsonl` produced.
4. `report.py` + `INDEX.md`; first `smoke` baseline committed.
5. Full 15 strata frozen; `run --tier core`; calibrate every **[DECIDE]**
   threshold into `baselines/calibration.json`.
6. C8/C7/C15/C10/C16 scorers (all corpus-driven, no new infrastructure).
7. `judge.py` + C6/C17; run the 30-sample human sheet once.
8. Held-out split; `ab.py` + decision rule; `grid`.
9. `tasks/setting_grid.py` cells built from the `specs/03-ui-inventory.md` ladder;
   deprecation pass on §1: delete all eleven V1 harness files.

**Acceptance to call this done:** a `core` run and an `ab` comparison on two real
models, on the frozen corpus, with a `report.md` whose every criterion row has a
value, a denominator, a CI and a threshold — plus one decision recorded in
`eval/results/decisions.md` that changed a default.

---

## 10. Open items

| Item | Settled by |
|---|---|
| C12 absolute p95 thresholds for `p14` on 12B-class models | First `core` run; then write to `baselines/calibration.json` |
| $p_d$ (discordance) and the true MDE at n=300 | First `ab` run; `report.py` prints it every time |
| Whether `seed` should leave `-1` in the shipped default | C13 run with `seed` set and unset; one line in `eval/results/decisions.md` |
| Chunking policy confirmation (`p14` strata at 60/120/250 words) | Covered by `--grid chunk_words=60:250:60` on `p14`; the open product decision in `README.md` §5 closes on this run, not on opinion |
| Whether the judge should be a *pair of* judges with disagreement-based abstention | Only if C17 κ < 0.60 with the single judge |
