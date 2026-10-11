# MODEL SHORTLIST — the models we test against

> Status: `ACTIVE` — user directive 2026-09-13. Supersedes the earlier ad-hoc model spread.
> Purpose: fix **which models** every future benchmark, eval, and quality comparison uses,
> so results are comparable across time and across sessions.

---

## 1. The shortlist

| Model | Path | Role in testing | Notes |
|---|---|---|---|
| **Ling-3.0-tiny** | `E:/AI/LLM/bloomer010/Ling-3.0-tiny-GGUF/Ling-3.0-tiny-Q4_K_S.gguf` — **path moved mid-session, re-locate** | **Primary candidate** | User's pick: best quality *and* fastest. 4.24 GiB, **7.9B total / 1.3B active MoE** — see §3 |
| **Qwen3.8-2B** | `E:/AI/LLM/empero-ai/Qwen3.8-2B-Distill-GGUF/Qwen3.8-2B-Q8_0.gguf` | Small dense baseline | Already the benchmark workhorse |
| **Qwen3.8-4B** | `E:/AI/LLM/empero-ai/Qwen3.8-4B-Distill-GGUF/Qwen3.8-4B-Q4_K_M.gguf` | Larger dense comparison | — |
| **gemma-4-E2B** | `E:/AI/LLM/gemma-4-E2B-it-qat-GGUF/gemma-4-E2B-it-qat-UD-Q4_K_XL.gguf` | Dense comparison | Has an MTP draft head (`mtp-gemma-4-E2B-it.gguf`) |
| **MiniCPM 2B** | downloading → `E:/AI/LLM/openbmb/MiniCPM5-2B-GGUF/` | Small dense | User is re-downloading (was absent) |
| **MiniCPM 1B distill** | downloading → `E:/AI/LLM/GnLOLot/MiniCPM5-1B-Claude-Opus-Fable5-V2-Thinking-GGUF/` | Small dense | User is downloading a new 1B distill |
| **K2-Horizon 0.9B** | `E:/AI/LLM/PollardWeights/K2-Horizon-0.9B-Pollard/K2-Horizon-0.9B-Pollard-Q6_K.gguf` | **UNUSABLE — see §4** | Architecture `k2-horizon` is not in upstream llama.cpp. Cannot load on any build |
| **K2-Horizon 3.7B** | `E:/AI/LLM/PollardWeights/K2-Horizon-3.7B-Pollard/K2-Horizon-3.7B-Pollard-IQ4_XS.gguf` | **UNUSABLE — see §4** | Same as above |

> **Library is in flux (2026-09-13).** A user-run app (`E:\AI\Bionic\Bionic.exe`) is
> actively reorganising `E:/AI/LLM/` — it created `openbmb/` and `GnLOLot/` and their
> `.part` downloads during this session. Several folders present earlier (`bloomer010`,
> `LiquidAI`, `ibm-granite`) are no longer listed. **Verify a model path exists before
> using it**, and do not treat a missing path as a model-quality signal.

**Explicitly NOT in the shortlist:** `granite-4.2-3b` — user assessment: "wasn't that good".
`LFM2.5-8B-A1B` — too large for the target hardware class. `K2-Horizon 0.9B` / `3.7B` —
unusable on mainline llama.cpp (§4).

---

## 2. Backend version (updated 2026-09-13)

The bundled llama.cpp was updated from **b10909 → b10944** (commit `b6b003d2c`, published
2026-09-13), flavour `win-cuda-12.4-x64`.

| Item | Value |
|---|---|
| New directory | `llama-b10944-bin-win-cuda-12.4-x64/` |
| `llama-server.exe` SHA-256 | `e12147c768d9a87710fde0ceb8e2fa0c5b0f5096018f93cb5ab034fe437f877b` |
| Zip SHA-256 | `e8a2065e8a9349a98caa4068155162b3d2d160e8c9d5f6f2cd92726e6e4b1e95` (matches GitHub's asset digest) |
| Driver | 616.64 (CUDA UMD 13.4) — **no driver upgrade needed**; `cuda-12.4` was chosen deliberately for layout parity |
| Rollback | old `llama-b10909-.../` **retained in place**; point `config.json` → `llama_server_path` back at it |
| Flag drift | **none** — every flag the app passes is still present in b10944 (`--reasoning`, `--reasoning-budget`, `--flash-attn`, `--cache-type-k/v`, `--spec-type`, `--model-draft`, `--n-gpu-layers-draft`, `--spec-draft-p-min`, `--n-cpu-moe`) |
| Load-verified | Qwen3.8-2B ✅ · gemma-4-E2B ✅ |

**Discovery note for future updates:** GitHub's `/releases/latest` returns the non-`bNNNNN`
tag `v0.4.0`, so it is useless for finding the newest build. Filter the releases list for
`^b\d+$` instead.

---

## 3. Why Ling-3.0-tiny is fast AND good: it is a Mixture-of-Experts

This is the key architectural fact, verified from the model's own `config.json`
(`architectures: ["BailingMoeV3ForCausalLM"]`):

| Property | Value |
|---|---|
| Hidden size | 1,536 |
| Layers | 24 |
| **Total experts** | **128** |
| **Experts active per token** | **8** |
| Shared experts | 1 |
| MoE intermediate size | 512 |
| Query/key head dim | 192 (128 nope + 64 rope) |
| `llama-bench` report | **7.89 B total params / 1.3 B active** |

**What "MoE" means in plain terms.** A normal ("dense") model runs *all* of its
parameters for every single token. A Mixture-of-Experts model has many separate
"sub-networks" (experts) and a router that picks a few of them per token. Here, **8 of 128
experts fire per token** — so each token costs the compute of a ~1.3B model, while the
model carries the *knowledge* of a ~7.9B one.

That is exactly why it can be both faster and better than a dense model of similar file
size. **It is the reason this model deserves special attention**, and the user's instinct
to consider fine-tuning a version of it for V2 is architecturally well-founded: the expert
weights are the bulk of the file, so a fine-tune touching attention/shared layers is cheap
to distribute.

### Measured GPU performance (2026-09-13, `-p 512 -n 128 -r 2`)

| Config | pp512 tok/s | tg128 tok/s |
|---|---:|---:|
| CPU only | 638 | 24.8 |
| `ngl 12` | **1131** | 37.9 |
| `ngl 20` | 267 | 43.0 |
| `ngl 24` (full offload) | 327 | **70.9** |
| **`ngl 99` + `--n-cpu-moe 12`** | **1008** | **57.3** |

**Full offload is 2.86× faster than CPU-only** for generation in this run (70.9 ÷ 24.8 tok/s), and the backend bump to b10944 added ~7.6%
generation over b10909 for free (65.9 → 70.9 tok/s).

### The usable middle setting — and why it is the important number

Full offload is fastest, but the model is 4.24 GiB against 6.14 GiB total VRAM, so it leaves
almost no room for the **KV cache** — meaning long inputs can't be handled at full offload.

**`--n-cpu-moe 12`** moves 12 layers' worth of expert weights to the CPU and frees that VRAM
for context, at a cost of ~19% generation speed:

| | Generation | Prompt | Context headroom |
|---|---:|---:|---|
| Full offload | 70.9 tok/s | 327 | minimal |
| **`--n-cpu-moe 12`** | 57.3 tok/s | **1008** | **yes** |

Since correction work is prompt-heavy and can involve multi-paragraph selections, **this is
the setting that makes Ling practical on a 6 GB card**, not full offload. It is a quantified
knob for the V2 auto-tune. Full sweep: `bench/models/ling-3.0-tiny.md`.

### Why expert offload even works here

Because only 8 of 128 experts are needed per token, the **expert weights are the bulk of the
file** and the cheapest thing to spill to CPU. llama.cpp supports this directly — verified
against the deployed binary:

```
-cmoe,  --cpu-moe        keep all MoE weights in the CPU
-ncmoe, --n-cpu-moe N    keep the MoE weights of the first N layers in the CPU
```

---

## 4. K2-Horizon models are permanently unusable on mainline llama.cpp

Both `K2-Horizon-0.9B-Pollard-Q6_K` and `K2-Horizon-3.7B-Pollard-IQ4_XS` **cannot load**.
The exact error, reproduced by Main on the updated build:

```
llama_model_load: error loading model: unknown model architecture: 'k2-horizon'
```

**This is not a version problem and not a driver problem.** The GGUF declares
`general.architecture = "k2-horizon"`, which **does not exist in upstream llama.cpp**.
Verified by testing the same file on both builds:

| Build | Result |
|---|---|
| `b10909` (old) | same `unknown model architecture` error |
| `b10944` (new) | same `unknown model architecture` error |

Updating the backend **could never have fixed this**, and did not. This supersedes the
earlier "new architecture needs a newer build" note, which was a reasonable guess that
turned out to be wrong.

**What it would actually take to run them:** a llama.cpp **fork** that implements the
`k2-horizon` architecture, or conversion of the weights to an architecture upstream
supports. No upstream release will load them, at any version.

**Consequence:** these two models must be **removed from the test shortlist** until one of
those two things exists. They cannot be evaluated, and they should not appear as rows in
any results table. This is a property of the model files, not a verdict on their quality —
but from this project's perspective they are unusable, so the testing time is better spent
elsewhere.

---

## 5. How this shortlist is used

Every benchmark, eval, and A/B comparison in this rewrite uses **only** these models, so
that:

- results are comparable across sessions and across agents;
- the chunking, context-budget, and guard-free-pipeline decisions all rest on the same
  evidence base;
- the model comparison in `eval/` answers "which of *my* candidate models is best for
  *this* product", not a generic leaderboard question.

**If a model in this list consistently stands out on both quality and speed**, the plan is
to focus development on it and potentially fine-tune a Stet-specific variant for the V2
release — see `PLAN-V2.md`. That makes the model comparison a first-class deliverable, not
a side experiment.

---

## 6. Status of the measurement

`llama-bench` sweeps (CPU-only vs GPU-offload levels) for Ling-3.0-tiny are recorded in
`bench/models/`. Full correction-quality comparison across the shortlist belongs in the
new `eval/` harness (`specs/08-eval-harness.md`), because that is what measures output
quality rather than raw throughput.
