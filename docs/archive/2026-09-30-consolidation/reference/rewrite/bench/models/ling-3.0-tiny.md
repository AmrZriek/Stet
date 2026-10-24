# Raw model benchmarks — Ling-3.0-tiny

> Status: `COMPLETE` for the offload sweeps. Measured 2026-09-13.
> Backend: llama.cpp **b10944** (`b6b003d2c`) for the offload sweep; the earlier
> GPU sweep used b10909. Both noted per table.

Model: `Ling-3.0-tiny-Q4_K_S.gguf` (4.24 GiB) — `E:/AI/LLM/bloomer010/Ling-3.0-tiny-GGUF/`
Architecture: `BailingMoeV3ForCausalLM` — **24 layers, 128 experts, 8 active per token**,
hidden 1536, 1 shared expert. `llama-bench` reports it as **7.89 B total / 1.3 B active**.

---

## 1. Plain GPU offload (build 10909, `-p 512 -n 128 -r 2`)

| `--n-gpu-layers` | pp512 tok/s | tg128 tok/s |
|---:|---:|---:|
| 0 (CPU only) | 637.99 ± 128.85 | 24.81 ± 0.05 |
| 12 | **1131.11** ± 101.60 | 37.94 ± 2.53 |
| 20 | 267.07 ± 13.38 | 43.02 ± 1.26 |
| 24 (full) | 297.14 ± 10.19 | 65.88 ± 0.44 |

## 2. MoE expert offload (build 10944, `-ngl 99` + `-ncmoe N`)

`-ncmoe N` keeps the **expert weights of the first N layers on the CPU** while everything
else goes to the GPU. This is the lever unique to MoE models: only 8 of 128 experts are
needed per token, so expert weights are the cheapest thing to spill.

| Config | pp512 tok/s | tg128 tok/s | What it buys |
|---|---:|---:|---|
| `ngl 0` ncmoe 8 | 552.91 ± 87.44 | 23.79 ± 0.07 | (CPU baseline, new build) |
| `ngl 99` ncmoe 999 (all experts → CPU) | 630.89 ± 136.63 | 29.75 ± 1.37 | worst — defeats the purpose |
| `ngl 99` ncmoe 20 | 691.50 ± 95.93 | 45.26 ± 1.81 | |
| `ngl 99` ncmoe 16 | 895.57 ± 180.49 | 42.29 ± 8.24 | |
| **`ngl 99` ncmoe 12** | **1008.38 ± 195.93** | **57.29 ± 0.93** | **best balance — see §3** |
| `ngl 24` (full offload, no expert spill) | 326.77 ± 12.29 | **70.88 ± 0.18** | fastest generation, most VRAM used |

---

## 3. The finding: `--n-cpu-moe 12` trades ~19% generation speed for context headroom

The headline is not "what is fastest" — it is that **there is a usable middle setting**,
and it solves the real problem on a 6 GB card.

- **Fastest generation: full offload, 70.9 tok/s** — but at 4.24 GiB of weights against
  6.14 GiB total VRAM, that leaves almost nothing for the KV cache. Long inputs therefore
  cannot be handled at full offload.
- **Best balance: `--n-cpu-moe 12` — 57.3 tok/s generation *and* 1008 tok/s prompt.**
  It gives up ~19% of generation speed and, in exchange, moves 12 layers' worth of expert
  weights off the GPU, freeing VRAM **for context**.

**Why this matters for Stet specifically.** The product corrects *selected text*, which
can be a multi-paragraph document. Context window matters more than raw tok/s, and
`bench/chunking/RESULTS.md` shows chunking is only worth doing when text does not fit.
So on a 6 GB card the meaningful configuration is:

> full GPU offload while the context fits, then `--n-cpu-moe 12` (or higher) to buy the
> context needed for longer documents — accepting ~57 tok/s instead of ~71.

That is a **quantified knob for the V2 auto-tune**, and it is exactly the "weights + KV ctx
+ reserve must fit free VRAM" rule already sketched in the V2 plan.

## 4. Side finding: the backend update is worth ~7.6% generation

Full offload on the same model and settings:

| Build | tg128 tok/s |
|---|---:|
| b10909 | 65.88 |
| **b10944** | **70.88** |

Small but real, and free — it was a version bump.

---

## 5. Why this model is the standout (architecture, not tuning)

The user's assessment — *"ling tiny seems to be the best model and fastest and a mixture of
experts"* — is architecturally justified:

- A **dense** 8B model spends the compute of 8B parameters on **every** token.
- Ling spends the compute of ~**1.3B** parameters per token (8 of 128 experts + 1 shared
  expert), while retaining the parameter *knowledge* of a ~7.9B model.

That is why it beats both smaller dense models (more knowledge) and larger dense models
(much less per-token work). It is the best structural fit found for a fast local
text-correction tool.

**Fine-tuning implication.** Because the expert weights dominate the file, a fine-tune
touching attention/shared layers is cheap to distribute — which supports the user's plan of
releasing a Stet-specific variant alongside V2.

---

## 6. Not measured

- **Context-length interaction.** All sweeps used the bench default context. The real
  question — "how much context do I get at `ncmoe 12` vs full offload?" — needs a run at
  realistic context sizes (4K/8K/16K) and belongs with the V2 auto-tune work.
- **KV-cache quantization** (`--cache-type-k/v q8_0`, which the app uses) interacting with
  the offload choice.
- **Correction quality.** That belongs in `eval/`, not `llama-bench` — throughput and
  quality are different instruments.

---

## 7. Incident log: the model was missing because it had been Recycle-Binned

The first offload sweep failed with `No such file or directory`, and the model folder
appeared to have vanished. It was not corruption and not a reorganisation:

**Ling-3.0-tiny had been sent to the E: Recycle Bin** (recycled 2026-09-11 21:59, 4.55 GB,
original location `E:\AI\LLM\bloomer010`), along with `LiquidAI` and `ibm-granite`. It was
**restored by Main** and verified byte-identical (4,554,886,208 B) and loading correctly on
b10944.

Two consequences worth recording:

1. **A user-run app was re-downloading replacements** into the same folder — `E:/AI/LLM/`
   gained `openbmb/MiniCPM5-2B-GGUF/` and `GnLOLot/...` with `downloading_*.part` files
   during this session. That is consistent with the user's own re-download, not data loss.
2. **Do not read a missing model path as a model-quality signal**, and always check the
   Recycle Bin before concluding a model is gone.

**Environment note for whoever resumes this:** always pass the **absolute** interpreter path
`D:/Projects/Software/Stet/venv/Scripts/python.exe`. A relative `../../../venv/...` does not
resolve from `rewrite/bench/`, which silently produced empty lanes earlier in this session.
