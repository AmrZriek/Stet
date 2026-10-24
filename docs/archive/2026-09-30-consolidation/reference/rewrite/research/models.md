# Local models worth testing for fast text correction — research pass, 2026-09-13

> Scope: models **released after 2026-06-13** (hard 3-month cutoff) for the Stet use case:
> select text → hotkey → local model corrects/rewrites → diff → accept.
> Target hardware: RTX 3060 Laptop **6 GB VRAM**, Ryzen 7 6800HS (8C/16T), **16 GB RAM**.
> Incumbent to beat: **Ling-3.0-tiny** Q4_K_S 4.24 GiB, 7.89B total / 1.3B active MoE,
> 65.9 tok/s gen / 1131 tok/s prompt at full GPU offload.
>
> Every claim below is labelled `[SELF-PUBLISHED]`, `[INDEPENDENT]`, `[FORUM-CONSENSUS]`, or
> `[UNVERIFIED]`. Every source is dated. Nothing pre-cutoff is recommended.

---

## 1. Bottom line

**Nothing new clearly beats Ling-3.0-tiny.** One genuinely new model is worth a cheap test —
**Superwhisper S1-mini** (0.6B, 462 MB GGUF, 2026-08-20), the first purpose-built open-weights
*text-rewriting* model released in this window — but it is trained on ASR transcripts and may be
out-of-distribution for arbitrary prose, so treat it as a high-upside/low-cost experiment, not a
likely winner. Separately, the research solved the open K2-Horizon problem (§3.1): those models
need a **non-upstream llama.cpp fork** for the new MoVA architecture and cannot load on b10944.

---

## 2. Candidates

Ordered by how promising they are for *this* product.

### 2.1 Superwhisper S1-mini — `TEST` (cheap, high-upside, real caveats)

| | |
|---|---|
| **Repo** | <https://huggingface.co/superwhisper/s1-mini> · GGUF: <https://huggingface.co/superwhisper/s1-mini-GGUF> |
| **Release date** | **2026-08-20** ✅ post-cutoff |
| **Parameters** | **596M unique** (0.44B non-embedding; Hub reports 0.8B because the tied embedding is stored twice — the card explains this) |
| **Architecture** | Dense, 28 layers, GQA (16 Q / 8 KV), fine-tune of `Qwen/Qwen3-0.6B` |
| **GGUF** | **Yes — official, first-party.** `s1-mini-q4_k_m.gguf` (462 MB, the build the published accuracy was measured on) and `s1-mini-f16.gguf` (1.4 GB). Quantized by **Superwhisper itself**, not a third party. Also picked up by LocalAI (`s1-mini-q4`). |
| **VRAM** | ~0.5 GB at Q4_K_M. Runs on CPU. VRAM is a non-issue — this is the smallest candidate by two orders of magnitude. |
| **License** | Apache 2.0 **+ a naming clause** (`s1-mini-license`). Not plain Apache. Check `LICENSE` before shipping. |

**What it actually is.** Not a chat model and not a general editor. It takes a raw ASR transcript
and rewrites it as clean written text: fillers removed, self-corrections resolved to what the
speaker landed on, punctuation/capitalization applied, spoken numbers/dates/currency/emails
rendered in written form. It is steered by one control line with three axes — `Styling`
(casual / semi-casual / semi-formal / formal), `Structure` (prose / lists), `Context`
(general / email). It emits **plain text and nothing else, with no preamble** — which is exactly
the no-meta-commentary property this pipeline needs.

**Quality evidence.**
- 94.8% token accuracy and **11.6% text-edit error rate** on 7,519 held-out English cases across
  104 transcripts; greeting-line detection 99.3%, sign-off 97.9%, list-vs-paragraph structure
  97.6%, exact email addresses 92%, correct empty output 98.6%. **`[SELF-PUBLISHED]`** — vendor
  numbers on an internal held-out set, not third-party. Independently *reported* but not
  independently *reproduced* by [MarkTechPost, 2026-08-20](https://www.marktechpost.com/2026/08/20/meet-s1-mini-superwhispers-462-mb-open-weights-text-normalizer-that-turns-raw-asr-transcripts-into-clean-written-text/)
  and [Better Stack](https://betterstack.com/community/guides/ai/s1-mini/), both of which restate
  the vendor figures.
- Community: a r/unsloth thread (`2026-08-20`) framed it as "a good example of where small models
  actually make sense" — one job, done locally. **`[FORUM-CONSENSUS]`** on *the shape of the
  approach*, but I could not load the comment thread to verify depth of agreement (see §6).

**Why this is only a `TEST` and not a win.** Three specific risks:
1. **Domain mismatch.** It was trained on lowercase, unpunctuated ASR output. Stet feeds it
   *already-written prose* the user selected. That input shape is out of distribution, and the
   card warns that off-format input causes hallucination or garbled output.
2. **Rigid interface.** The card states the system prompt is part of the trained format; changing
   its wording or sending untrained control values degrades output. There is no
   "fix the grammar in this paragraph" general instruction path.
3. **Scope.** It will not rewrite for clarity, tone, or concision beyond its four styling
   registers. It explicitly does not add content, correct facts, or rewrite dialect.

**Two integration gotchas** (both documented on the card, both silent-failure modes):
- `enable_thinking=False` is **mandatory** — the template is Qwen3's and Qwen3 defaults thinking
  on; omit it and you usually get an empty result. In llama.cpp:
  `--jinja --chat-template-kwargs '{"enable_thinking":false}'`. Do **not** use
  `--reasoning-budget 0` instead — fillers survive.
- **Temperature 0 explicitly on every request** — the GGUF carries Qwen3's inherited
  `temp 0.6 / top_p 0.95 / top_k 20` metadata, which is wrong for this model.

**Verdict: `TEST`.** 462 MB, CPU-capable, zero VRAM pressure, and it is the only post-cutoff
model built for exactly one editing job. Test it on real user-selected prose before trusting the
94.8% number, because that number was measured on its home domain.

---

### 2.2 NVIDIA Nemotron 3.5 Lightning 30B-A3B — `WATCH` (borderline; does not fit)

| | |
|---|---|
| **Repo** | <https://huggingface.co/nvidia/NVIDIA-Nemotron-3.5-Lightning-30B-A3B-BF16> |
| **Release date** | **2026-08-13** ✅ post-cutoff |
| **Parameters** | **30B total / 3B active** (MoE) |
| **Architecture** | MoE distilled from Nemotron 3 Ultra; hybrid **Mamba-2 / Transformer**; built-in multi-token-prediction head; up to 1M context |
| **GGUF** | **Yes, multiple independent quantizers.** `ggml-org/NVIDIA-Nemotron-3.5-Lightning-30B-A3B-GGUF` (official ggml-org auto-conversion — Q4_0 **18.9 GB**, Q8_0 33.6 GB, BF16 63.2 GB, plus separate MTP draft files), `bartowski` imatrix quants, and `unsloth` GGUF. Adoption signal is strong (279K downloads on the ggml-org repo alone). |
| **VRAM** | ~19 GB at Q4_0 (verified from the repo file listing). **This does not fit 6 GB.** It would need aggressive `--n-cpu-moe` expert offload into 16 GB of system RAM — the model file alone is larger than system RAM minus the OS. |
| **License** | `other` (NVIDIA open-model license). |

**Quality evidence — genuinely mixed, and the split matters.**
- **`[INDEPENDENT]`** [Thoughtworks, 2026-08-11](https://www.thoughtworks.com/insights/blog/generative-ai/putting-nvidia-nemotron-3-5-lightning-test):
   they post-trained it, measured **IFEval 0.387**, τ-bench 0.640, MMLU-Pro 0.703. Their
   qualitative finding is directly relevant: the model "writes noticeably less like a machine,"
   and they removed 66.4% of its overused patterns with writing quality statistically unchanged.
   For a rewriting product, a model that does not sound like an LLM is a real asset.
- **`[FORUM-CONSENSUS]` against it on the axis that matters most.** A r/LocalLLaMA thread —
  ["Experience with Nemotron 3.5 lightning?"](https://www.reddit.com/r/LocalLLaMA/comments/1vq7ga0/experience_with_nemotron_35_lightning/)
   (`2026-08`) — reports: *"from testing so far, it's not good at following instructions, it
   prematurely declares itself done, and struggles with tool calling."* IFEval 0.387 from
   Thoughtworks corroborates weak instruction adherence independently.

**Why it is not a `TEST`.** It fails the hardware filter before quality is even considered — 19 GB
at the smallest practical quant against 6 GB of VRAM and 16 GB of RAM. And the one axis Stet
cannot compromise on is instruction following plus not leaking meta-commentary; the best available
independent eval score for instruction following is 0.387, and the community read is worse.

**Verdict: `WATCH`.** Not for this machine. Revisit only if the target hardware grows to ~24 GB
VRAM, and re-read the instruction-following evidence first.

---

### 2.3 Poolside Laguna XS 2.1 — `SKIP` (size)

| | |
|---|---|
| **Repo** | <https://huggingface.co/poolside/Laguna-XS-2.1> · GGUF: <https://huggingface.co/poolside/Laguna-XS-2.1-GGUF> |
| **Release date** | **2026-07-02** ✅ post-cutoff |
| **Parameters** | **33B total / 3B active** (MoE, 256 experts + 1 shared) |
| **Architecture** | MoE, 40 layers, mixed sliding-window/global attention 3:1, FP8 KV cache, interleaved thinking |
| **GGUF** | **Yes — official.** BF16 and **Q4_K_M**, published by Poolside. Requires **llama.cpp PR [#25165](https://github.com/ggml-org/llama.cpp/pull/25165)** — i.e. *not upstream*; you must build the PR branch. |
| **VRAM** | ~19–20 GB at Q4_K_M. Model card says it is "compact enough to run on a Mac with **36 GB of RAM**." **Does not fit 6 GB VRAM + 16 GB RAM.** |
| **License** | OpenMDW-1.1 — fully permissive, commercial use allowed, no permission required. Genuinely the most permissive licence of any candidate here. |

**Evidence.** SWE-bench Verified 70.9%, SWE-bench Multilingual 63.1% — **`[SELF-PUBLISHED]`**, with
a documented methodology section (Harbor framework, 4 attempts/task, reward-hack judge pass) which
is above-average disclosure but still vendor-run. It is trained for **agentic coding**, not text
editing. 33K downloads / 244 likes — real but modest uptake.

**Verdict: `SKIP`.** Wrong size for the hardware and tuned for the wrong task. The permissive
licence and the clean architecture are worth remembering if the hardware constraint ever changes.

---

### 2.4 Ornith-1.5 (9B dense / 35B-A3B MoE) — `WATCH` (mixed community results, coding-tuned)

| | |
|---|---|
| **Repo** | <https://huggingface.co/ornith-ai/Ornith-1.5-9B> · GGUF: <https://huggingface.co/ornith-ai/Ornith-1.5-9B-GGUF> |
| **Release date** | **2026-08-18 / 19** ✅ post-cutoff |
| **Parameters** | three sizes — **9B dense**, 35B MoE (~3B active), 397B MoE |
| **Architecture** | Qwen3.5-based lineage (per third-party coverage); the family is self-improving / agentic-tuned |
| **GGUF** | **Yes for 9B and 35B.** `ornith-ai/Ornith-1.5-9B-GGUF` (first-party) and an official 35B-A3B GGUF with llama.cpp + Ollama examples. A community repo notes Unsloth had not published its own quants at time of writing. |
| **VRAM** | 9B dense at Q4_K_M ≈ **5.5 GB** — the only candidate that *plausibly* fits 6 GB, but with almost no headroom for KV cache at realistic context. 35B-A3B at Q4 ≈ 20 GB — does not fit. |
| **License** | Not verified in this pass. |

**Evidence — this is the cautionary one.**
- `[INDEPENDENT]`-adjacent but negative: a [mindstudio local test](https://www.mindstudio.ai/blog/ornith-1-5-9b-local-test)
  is titled "Local Test Results Expose a Benchmark Gap," and a YouTube local test is titled
  ["Great on Paper, Struggled in My Tests Locally"](https://www.youtube.com/watch?v=JeIOIIjhSdY).
   The headline 86.1 Terminal-Bench 2.1 figure is the **397B flagship's** self-reported number,
  not the 9B's.
- `[FORUM-CONSENSUS]` mixed: one r/LocalLLaMA user runs 9B on 8 GB VRAM and reports success on
  "some small numbers of coding tasks"; others report trouble.
- The entire family is positioned for **agentic coding and tool-calling**, not editing.

**Verdict: `WATCH`.** It is the only post-cutoff model that fits 6 GB at a stretch, but there is no
evidence it is good at editing, the community results are mixed, and it is tuned for a different
task. Not worth prioritising over re-testing the incumbent.

---

### 2.5 LFM2.5-2.6B — `SKIP` (always-thinks architecture conflicts with the pipeline)

| | |
|---|---|
| **Repo** | <https://huggingface.co/LiquidAI/LFM2.5-2.6B> · GGUF: <https://huggingface.co/LiquidAI/LFM2.5-2.6B-GGUF> |
| **Release date** | **2026-08-04** ✅ post-cutoff |
| **Parameters** | **2.69B dense** (not MoE) |
| **Architecture** | Hybrid: 30 layers, 22 double-gated short-convolution blocks + 8 GQA. 128K context. |
| **GGUF** | **Yes — first-party** (`LiquidAI/LFM2.5-2.6B-GGUF`) plus Unsloth and community quants, day-one llama.cpp support. Strong adoption (102K downloads / 756 likes). |
| **VRAM** | ~1.7–2.5 GB. Fits 6 GB easily. |
| **License** | `lfm1.0` (`other`). |

**Why it is nonetheless a `SKIP` for Stet.** The model card states plainly: *"LFM2.5-2.6B is a
pure reasoning model that always thinks before it answers. It adds a `<think>` tag directly in the
chat template."* Stet suppresses thinking server-side; a model that **always** emits a think block
as a template-level behaviour is a poor structural fit, and the card confirms this is not an
optional toggle in the way S1-mini's is. It is also post-trained for **agentic workloads, tool
use, RAG**, and the card explicitly scopes it *away* from knowledge-heavy work. No editing
tuning, no editing evidence found.

**Verdict: `SKIP`.** Good model, wrong job, and the always-on thinking channel fights the app's
server-side suppression design.

---

## 3. The K2-Horizon question — answered

### 3.1 Why K2-Horizon-0.9B and 3.7B fail to load on b10909 (and on b10944)

**Root cause found and it is not a bug in your build.** K2 Horizon is a series of LLMs by
**MBZUAI IFM** spanning dense 0.9B / 3.7B / 7B / 32B and a sparse **MoVA** 36B, plus a 375B model.
It introduces a genuinely new architecture — **MoVA (Mixture of Values)**. Per the upstream
tracking discussion:

> "K2 Horizon introduces a new Mixture of Values architecture. Main architectural difference is in
> the attention layer… given a hidden state x, instead of the x going into the value matrix, it
> goes to a **value router** instead. This value router would then select expert value matrices
> and pass x through them and aggregate, giving the final value tensors."

**Source:** [ggml-org/llama.cpp discussion #28308, "K2 Horizon: Pre-release llama.cpp support"](https://github.com/ggml-org/llama.cpp/discussions/28308),
opened by `rayendito` on **2026-09-03** ✅ post-cutoff. Status: **pre-release, 0 comments, 28
upvotes — not merged.**

The model's own GGUF card confirms it independently: *"These models require a version of
llama.cpp containing K2 Horizon architecture support. PR to llama.cpp is in progress."* The
working implementation lives in a vendor fork: `github.com/MBZUAI-IFM/llama.cpp`, branch
`model/K2Horizon`.

**What this means for you:**
1. **Updating b10909 → b10944 cannot fix this.** MoVA is not in upstream llama.cpp at all, so no
   release build will load these GGUFs. Your build-version upgrade was the right move for other
   reasons but is orthogonal to this problem.
2. **A second, separate defect is documented:** the discussion notes *"3.7B and 7B are using a
   diff. transformers version, which doesn't match llama.cpp's pinned version."* So the 3.7B has
   a known conversion/config mismatch on top of the missing-architecture problem.
3. **The only route to testing them today** is building the MBZUAI-IFM fork. Whether that fork
   tracks your `win-cuda-12.4-x64` runtime and the flags the app passes is unverified — see §6.
4. If you do build the fork, `K2-Horizon-MoVA-36B-A4B` (36B total / **4B active**, Apache 2.0,
   GGUF published by IFM) is architecturally the most interesting thing in that family for this
   product — a 4B-active MoE with 512K context. It is the closest sibling to Ling's winning shape.
   But ~20 GB at Q4 means it still does not fit 6 GB.

---

## 4. Explicitly rejected

Each of these was considered and dropped, with the reason. This section exists so the search does
not have to be repeated.

### Rejected on date (pre-2026-06-13)

| Model | Released | Why rejected |
|---|---|---|
| **JetBrains Mellum2 12B-A2.5B** | **2026-06-04** — nine days pre-cutoff | Architecturally the closest analogue to the incumbent (12B total / **2.5B active** MoE, Apache 2.0, official first-party GGUF incl. Q4_K_M and MXFP4_MOE, plus community quants, ~7–8 GB at Q4). It misses the cutoff by nine days so it is **not a new recommendation** — but it is the model I would look at first if the cutoff were relaxed, and it is worth knowing it exists. Note it is **coding-tuned** (JetBrains built it for IDE workflows), so the editing fit is unproven regardless. |
| **DiffusionGemma 26B-A4B** | **2026-06-10** — three days pre-cutoff | Google DeepMind's first open-weight **text-diffusion** model, Apache 2.0, GGUF available (unsloth `diffusiongemma-26B-A4B-it-GGUF`), runs via a separate `llama-diffusion-cli` binary. Architecturally the most novel thing in the window and *potentially* interesting for a latency-bound correction task. Rejected on **date** (3 days) **and size** (~15 GB at Q4 — does not fit 6 GB). |
| **GRMR-V3 / GRMR-2B-Instruct** | 2025 (≈15 months pre-cutoff) | **The only purpose-built grammar-correction model line I found anywhere in this search** — a set of 1B–4B Qwen/Gemma fine-tunes whose entire job is "repeat this text back with the grammar fixed," plus a desktop app ([grammar-llm](https://github.com/whiteh4cker-tr/grammar-llm)) using GRMR-V3-G4B at Q4_K_M. Exactly the right *shape* for Stet. Rejected purely on **date** — nothing in this line has been refreshed inside the window. Worth knowing it exists as prior art; do **not** adopt a 2025 model for a new integration. |

### Rejected on size

| Model | Released | Params | Why rejected |
|---|---|---|---|
| **DeepSeek V4.1 Flash** | 2026-09-10 | 552B / 8B active | Total size is ~280 GB at Q4. Even expert-offloading 552B is absurd on 16 GB of RAM. |
| **GLM-5.3-Flash** | 2026-08-27 | 320B / 18B active | Far too large. |
| **Motif 3** | 2026-08-13 | 314B / 13.2B active | Far too large. |
| **Qwen3.8-27B** | 2026-08-20 | 27B dense | Dense 27B ≈ 16 GB at Q4. Does not fit, and it is a strong but general model with no editing-specific evidence. |
| **LongCat-Flash-Lite-Sparse** | 2026-08-03 | 69B / 3B active | ~40 GB at Q4, **and** its GGUF requires a custom llama.cpp fork with no upstream support. Two independent disqualifiers. |
| **K2-Horizon-MoVA-36B-A4B** | 2026-08 | 36B / 4B active | ~20 GB at Q4; needs the K2-Horizon fork (§3.1). |
| **Qwen3.8-Flash-Next** | 2026-08-26 | 125B / 6B active | Too large. |
| **Ling-3.0-flash / flash-VL** | 2026-08-20 / 2026-09-10 | 124B / 5.1–5.5B active | Same family as the incumbent, but ~60 GB at Q4. Mentioned only as lineage — **not** a recommendation. |
| **Meta Muse Glimmer 30B** | 2026-08-13 | 30B dense | ~18 GB at Q4. Marketed as running on a single 24 GB consumer GPU — i.e. 4x your VRAM. |

### Rejected on GGUF / format

| Model | Released | Why rejected |
|---|---|---|
| **Desert Ant Labs** (18 on-device models: Voz, Redact, Clips, Clear…) | 2026-09-10 | **No GGUF.** Ships as Core ML / LiteRT-TFLite / WebAssembly / ONNX. Additionally the licence is **source-available**, free only up to 100k monthly active devices per SDK, with commercial licensing required at scale. Also mostly audio/vision, not text editing. |
| **Tencent AUK** | 2026-09-10 | 1.5B speech model (TTS / voice cloning / audio cleanup). Wrong modality entirely. |
| **NVIDIA Nemotron 3.5 ASR** | 2026-06-04 | Pre-cutoff **and** ASR — it is upstream of the text, not the correction step. |

### Rejected on task fit / architecture

| Model | Why rejected |
|---|---|
| **Nemotron 3.5 Lightning** | See §2.2 — `WATCH`, not adopted: 19 GB at Q4 vs 6 GB VRAM, and independently measured IFEval 0.387 plus forum reports of poor instruction following and premature completion. Wrong axis for this product. |
| **LFM2.5-2.6B** | See §2.5 — always-thinks at template level; agentic/tool-use tuned. |
| **Nemotron 3.5 Lightning-Omni** | Multimodal variant; same size problem, and the added modality is irrelevant to text correction. |

---

## 5. Where the community actually points

This is the practically useful answer: **the community points back at the model you already have.**

- **Ling-3.0-tiny is the current small-model favourite.** In the r/LocalLLaMA thread
  **["AA Update! Here's how the small models score."](https://www.reddit.com/r/LocalLLaMA/comments/1w7y3sa/aa_update_heres_how_the_small_models_score/)**
  (`2026-09`), the reported read is *"Ling 3.0 Tiny still seems to be leading the pack despite
  only having 1.3B active."* **`[FORUM-CONSENSUS]`** — and note this **independently corroborates**
  your own finding that nothing in the new crop has displaced it.
- **Two dedicated r/LocalLLaMA threads sing its praises on low-end hardware:**
  ["Ling 3.0 Tiny is the strongest, fastest and greatest model on my low end pc"](https://www.reddit.com/r/LocalLLaMA/comments/1vqx6nd/ling_30_tiny_is_the_strongest_fastest_and/)
  (`2026-08`, 4 GB VRAM) and
  ["Is Ling 3 tiny underrated for its size?"](https://www.reddit.com/r/LocalLLaMA/comments/1vrq3na/is_ling_3_tiny_underrated_for_its_size/).
  The second thread contains an honest counterpoint worth having: *"not a one-shotter in my
  experience, but you can nudge it quite easily and it's FAST"* — i.e. the community view is
  fast-and-good-with-a-nudge, not fast-and-perfect-first-try.
- **For grammar/editing specifically**, the useful hit in the r/LocalLLaMA
  **["Best Local LLMs — August 2026"](https://www.reddit.com/r/LocalLLaMA/comments/1vkmhyl/best_local_llms_august_2026/)**
  megathread (`2026-08-10`) is a user saying they *"use E4B for most chat tasks, like translations
  or **grammar checks**."* That points at **Gemma 4 E4B** — which you already have in the test set
  as `gemma-4-E2B`; E4B is the larger sibling. **`[FORUM-CONSENSUS]`**, single user, weak signal
  but directly on-topic.
- **The broad 2026 small-model consensus** across the August megathread and adjacent threads is:
  **Qwen** as the default family, **Gemma 4** for the smallest/edge tier, **Phi-4-mini** for tiny
  reasoning. None of that is editing-specific, and all of it is models you already cover.
- **Older editing-specific threads are still what search surfaces** for this exact question
  (["Best Model for grammar correction"](https://www.reddit.com/r/LocalLLaMA/comments/1irldqs/best_model_for_grammar_correction/),
  ["Local model for short text rewriting"](https://www.reddit.com/r/LocalLLaMA/comments/1monzib/local_model_for_short_text_rewriting/)),
  and their answers are **Gemma 3 27B Q4_K_M** ("very good rewriting/editing skills"), **Mistral-Small**,
  and **Qwen2.5 14B** — all too large or pre-cutoff. **That absence is itself the finding:** there
  is no active 2026 community thread recommending a *new* small model for text correction. The
  question does not currently have a fresh community answer.

**Practical implication:** the highest-value next action is not a new model at all — it is
sharpening the prompt/format around Ling-3.0-tiny, given the "not a one-shotter, but you can nudge
it" consensus.

---

## 6. Confidence and gaps

**What I could not verify:**
1. **r/LocalLLaMA comment threads could not be read directly.** Reddit blocked direct page and
   `.json` fetches for this session (login-wall redirect). Post titles, upvote counts, and search-
   indexed comment snippets were visible; full comment trees were not. **Therefore every
   `[FORUM-CONSENSUS]` claim in this document rests on post titles plus indexed snippets, not on
   reading complete threads.** This is the single largest gap. The Ling-3.0-tiny "leading the
   pack" claim in particular should be treated as directionally reliable but not fully audited.
2. **No independent reproduction of S1-mini's 94.8% figure exists.** MarkTechPost, Better Stack and
   the LocalAI gallery all restate the vendor numbers. The figure is `[SELF-PUBLISHED]` and should
   be treated as such.
3. **Conflicting numbers for Ling-3.0-tiny's Artificial Analysis Intelligence Index** (23, 24.5,
   and 25 all appear across search summaries). I could not resolve which is current. `[UNVERIFIED]`
   — do not rely on the absolute value; the *relative* claim (leading the small-model pack) is what
   the community asserts.
4. **Laguna XS 2.1's exact release date** (2026-07-02) comes from a search summary, not from a
   primary page I read. It clears the cutoff either way, so the verdict is unaffected, but the
   exact day is `[UNVERIFIED]`.
5. **Whether the MBZUAI-IFM `model/K2Horizon` fork builds and runs on this Windows/CUDA-12.4
   setup with the flags the app passes.** Not tested — out of scope for this read-only pass, and
   building a vendor fork would touch the runtime, not the research. This is the highest-value
   thing to verify next if K2-Horizon matters.
6. **Ornith-1.5's licence** was not confirmed.

**What would settle the open questions:**
- A direct read of the r/LocalLLaMA **"AA Update! Here's how the small models score."** and
  **"Best Local LLMs — August 2026"** comment trees (needs a Reddit-session-capable fetch or a
  logged-in browser) — this would upgrade or kill the §5 forum-consensus claims.
- A hands-on S1-mini run **on ordinary user-selected prose**, not transcripts, with the control
  line at `semi-formal / prose / general`. That single test either validates the §2.1 `TEST` or
  retires it, and it is cheap (462 MB, CPU).
- Building the K2-Horizon fork to confirm whether 0.9B/3.7B load at all — this closes the open
  problem definitively rather than by inference from the upstream PR status.
- A Reddit/HF search specifically for **community fine-tunes of S1-mini for non-ASR editing** —
  if the derivative ecosystem has already generalised it past transcripts, the domain-mismatch
  objection in §2.1 weakens substantially.

**Confidence in the bottom line: high.** The key negative finding — that no post-cutoff model
clearly beats Ling-3.0-tiny for this task on this hardware — is supported by the architecture-and-
size arithmetic (every strong new MoE in the window is 19–40 GB at Q4 against 6 GB of VRAM) and by
the community independently naming Ling-3.0-tiny as the small-model leader. Both routes agree.

---

## 7. Sources

Every source below was fetched during this task. Dates are publication/update dates; all are
post-2026-06-13 unless marked.

### Primary / official (model cards, repos, release notes)

| Source | Date | Authority |
|---|---|---|
| [superwhisper/s1-mini — model card](https://huggingface.co/superwhisper/s1-mini) | 2026-08-20 | primary_official |
| [superwhisper/s1-mini-GGUF](https://huggingface.co/superwhisper/s1-mini-GGUF) | 2026-08-20 | primary_official |
| [NVIDIA Nemotron 3.5 Lightning 30B-A3B GGUF (ggml-org)](https://huggingface.co/ggml-org/NVIDIA-Nemotron-3.5-Lightning-30B-A3B-GGUF) | 2026-08-13 | primary_official |
| [poolside/Laguna-XS-2.1 — model card](https://huggingface.co/poolside/Laguna-XS-2.1) | 2026-07-02 | primary_official |
| [LiquidAI/LFM2.5-2.6B — model card](https://huggingface.co/LiquidAI/LFM2.5-2.6B) | 2026-08-04 | primary_official |
| [IFM/K2-Horizon-MoVA-36B-A4B-GGUF — model card](https://huggingface.co/IFM/K2-Horizon-MoVA-36B-A4B-GGUF) | 2026-08 | primary_official |
| [ggml-org/llama.cpp discussion #28308 — "K2 Horizon: Pre-release llama.cpp support"](https://github.com/ggml-org/llama.cpp/discussions/28308) | 2026-09-03 | primary_official |
| [ornith-ai/Ornith-1.5-9B-GGUF](https://huggingface.co/ornith-ai/Ornith-1.5-9B-GGUF) | 2026-08-19 | primary_official |
| [Hugging Face — State of Open Models: Summer 2026 Observations](https://huggingface.co/blog/state-of-open-models-summer-2026) | 2026-08-14 | primary_official |
| [ThursdAI — Everything AI Released in August 2026](https://thursdai.news/releases/2026-08) | 2026-08 | primary_official (release tracker, primary links) |
| [ThursdAI — Everything AI Released in September 2026](https://thursdai.news/releases/2026-09) | 2026-09 | primary_official (release tracker, primary links) |
| [ThursdAI — Everything AI Released in June 2026](https://thursdai.news/releases/2026-06) | 2026-06 | primary_official (release tracker; used for date-cutoff checks incl. Mellum2 2026-06-04, DiffusionGemma 2026-06-10) |

### Independent evaluation

| Source | Date | Authority |
|---|---|---|
| [Thoughtworks — "Putting NVIDIA Nemotron 3.5 Lightning to the test"](https://www.thoughtworks.com/insights/blog/generative-ai/putting-nvidia-nemotron-3-5-lightning-test) | 2026-08-11 | independent-eval (IFEval 0.387, τ-bench 0.640, antislop tuning results; disclose: early-access partner) |
| [MarkTechPost — "Meet S1-mini"](https://www.marktechpost.com/2026/08/20/meet-s1-mini-superwhispers-462-mb-open-weights-text-normalizer-that-turns-raw-asr-transcripts-into-clean-written-text/) | 2026-08-20 | independent write-up, but **restates vendor numbers** — labelled `[SELF-PUBLISHED]` where used |
| [Better Stack — "S1-mini: A 600M Parameter Model for Cleaning ASR Transcripts Locally"](https://betterstack.com/community/guides/ai/s1-mini/) | 2026-08 | independent write-up, restates vendor numbers |
| [mindstudio — "Ornith 1.5 9B: Local Test Results Expose a Benchmark Gap"](https://www.mindstudio.ai/blog/ornith-1-5-9b-local-test) | 2026-08 | independent-eval (negative) |

### Community / forum

| Source | Date | Authority |
|---|---|---|
| [r/LocalLLaMA — "AA Update! Here's how the small models score."](https://www.reddit.com/r/LocalLLaMA/comments/1w7y3sa/aa_update_heres_how_the_small_models_score/) | 2026-09 | community_forum (**titles/snippets only — see §6**) |
| [r/LocalLLaMA — "Experience with Nemotron 3.5 lightning?"](https://www.reddit.com/r/LocalLLaMA/comments/1vq7ga0/experience_with_nemotron_35_lightning/) | 2026-08 | community_forum |
| [r/LocalLLaMA — "Best Local LLMs — August 2026"](https://www.reddit.com/r/LocalLLaMA/comments/1vkmhyl/best_local_llms_august_2026/) | 2026-08-10 | community_forum |
| [r/LocalLLaMA — "Ling 3.0 Tiny is the strongest, fastest and greatest model on my low end pc"](https://www.reddit.com/r/LocalLLaMA/comments/1vqx6nd/ling_30_tiny_is_the_strongest_fastest_and/) | 2026-08 | community_forum |
| [r/LocalLLaMA — "Is Ling 3 tiny underrated for its size?"](https://www.reddit.com/r/LocalLLaMA/comments/1vrq3na/is_ling_3_tiny_underrated_for_its_size/) | 2026-08 | community_forum |
| [r/LocalLLaMA — "Best Model for grammar correction"](https://www.reddit.com/r/LocalLLaMA/comments/1irldqs/best_model_for_grammar_correction/) | pre-cutoff | community_forum (cited only to show no fresh 2026 thread exists) |
| [r/LocalLLaMA — "Local model for short text rewriting"](https://www.reddit.com/r/LocalLLaMA/comments/1monzib/local_model_for_short_text_rewriting/) | pre-cutoff | community_forum (same purpose) |
| [r/LocalLLaMA — "GRMR-V3: A set of models for reliable grammar correction."](https://www.reddit.com/r/LocalLLaMA/comments/1l3c8is/grmrv3_a_set_of_models_for_reliable_grammar/) | 2025 | community_forum (rejected on date) |
| [r/unsloth — "S1-mini is a good example of where small models actually make sense"](https://www.reddit.com/r/unsloth/comments/1w80abg/s1mini_is_a_good_example_of_where_small_models/) | 2026-08-20 | community_forum |

### Considered and discarded (bad signal)

- SEO "best local LLM 2026" listicles (bigguyonstuff, whatllm, stationx, daily.dev,
  promptquorum, sitepoint, localaimaster, zeroclaws, kdnuggets) — consulted for lead generation
  only; **not cited for any claim**, because they are undated or repeatedly recommend pre-cutoff
  models, and several still list Llama 3.1 8B / Qwen2.5 as current.
- Sites publishing a "top N models" table with no methodology and no dates.

---

*Research pass completed 2026-09-13. Method: multi-provider web search plus direct extraction of
primary model cards, GGUF repo file listings, and the upstream llama.cpp architecture discussion.
Read-only — no code, model file, or other document was modified by this pass.*
