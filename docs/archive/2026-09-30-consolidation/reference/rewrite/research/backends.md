# Local LLM Inference Backends vs. mainline llama.cpp — Research for Stet

**As-of date: 2026-09-13.** Everything below was retrieved or verified on or before this date. Where a
number comes from a project's own benchmark it is labelled **[SELF-PUBLISHED]**. Where a number comes
from a third party it is labelled **[INDEPENDENT]**. Anything I could not verify is labelled
**[UNVERIFIED]** rather than guessed. Performance claims in this field go stale in weeks; treat any
number older than ~3 months as historical.

Scope note: this is research input to a decision. It does not recommend a rewrite of anything, and it
was not asked to.

---

## 1. Bottom line

**Keep `llama-server.exe` as the default backend. Do not switch.** For Stet's actual workload — 1–8B
GGUF models that fit entirely in 6 GB of VRAM, corrected text in and redlined text out — the whole
competitive field is aimed at a different problem. The new engines that genuinely beat llama.cpp are
MoE-offload engines: they win by 1.3–2.3× **on models whose expert pool does not fit in VRAM**. On a
model that fits in VRAM, FreeToken's own measurement reports parity, not a speedup — its expert cache
goes dormant and it measures the same 74.98 tok/s as vanilla ([RFC #24528 comment thread, 2026-06-12](https://github.com/ggml-org/llama.cpp/discussions/24528)).
Meanwhile the switching costs cut the wrong way for Stet specifically: FreeToken's documented install
path is **Linux x86_64 + NVIDIA + driver r580+/CUDA 13 only** ([install.md](https://raw.githubusercontent.com/FlashML-org/FreeToken/main/docs/install.md)),
it loads **HF safetensors, not GGUF** (with GGUF support only as an in-flight community workstream,
see §3), and it requires a CUDA-13-era driver on a laptop 3060. llama.cpp gives a single portable
binary, full GGUF with metadata Stet already reads, MTP/EAGLE3/DFlash/DSpark speculative decoding,
and an OpenAI-compatible SSE server — everything Stet actually depends on. **ADOPT nothing now.
WATCH FreeToken specifically.** The one change worth making is internal to llama.cpp: enable MoE
expert offload via `--n-cpu-moe` only for oversized MoE models, which is a config change, not a
backend migration.

---

## 2. The MoE-offload question first — and the real name behind "FreeToken"

### 2.1 "FreeToken" is real, and the user's memory is correct

**FreeToken is a real project**, not a misremembering. I initially expected to have to reconstruct a
half-remembered name; instead the search resolved it directly and primary sources confirm it.

- **Repository:** [`FlashML-org/FreeToken`](https://github.com/FlashML-org/FreeToken) — 12,686 stars,
  1,234 forks, 320 open issues, Apache-2.0, Python. Retrieved 2026-09-13.
- **Paper:** [arXiv:2608.16157](https://arxiv.org/abs/2608.16157), "FreeToken: Efficient Edge-Native
  MoE Serving with Bandwidth-Adaptive Execution", submitted **17 Aug 2026**. Authors are from UC
  Berkeley Sky Computing / UT Austin — Shuo Yang, Xiaoze Fan, Melissa Pan, Haocheng Xi, Zhe Wang,
  Shanlin Sun, Kurt Keutzer, Song Han, Matei Zaharia, Chenfeng Xu, Ion Stoica.
- **Community confirmation of the name:** Level1Techs thread
  "[FreeToken: An LLM Engine to max the bandwidth of All-The-Things](https://forum.level1techs.com/t/freetoken-an-llm-engine-to-max-the-bandwidth-of-all-the-things/254396)"
  created 2026-08-25 by @eduncan911 — a user independently running it on a laptop.

**Precise correction to the user's description.** The user said FreeToken "works with MoE models where
the model is bigger than my VRAM and it keeps layers on CPU." That is directionally right but the
mechanism is more specific and it matters: FreeToken does **not** move whole *layers* to CPU. It keeps
**non-expert weights resident on the GPU** and moves only the **routed MoE expert weights** into a
CPU-resident pool, exposing the remaining VRAM as a single elastic **LRU expert cache** shared across
all MoE layers. Per the paper §3: "the CPU-resident expert pool holds the complete routed-expert
weights and remains the source of truth, while non-expert weights stay resident on the GPU."

Its actual novelty is the **q-star policy** (§3.2): when an expert cache miss occurs, the engine does
not simply fetch it over PCIe — it splits misses between PCIe transfer and *direct CPU execution of
the expert in place*, in the ratio `q* = m * B_P / B_H` derived from two bandwidths it **measures on
your specific machine** (`ft bench bw` writes a per-GPU profile to
`~/.cache/freetoken/benchbw/<gpu-uuid>.json`). The paper's framing: "The right division of work is
hardware-specific... This optimal mixture cannot be read from specification sheets." That is a real
idea, not marketing.

### 2.2 Does it have Windows builds? — Conflicting sources, unresolved to a single truth

This is the single most important question for Stet and the sources genuinely conflict:

- The **README** links a desktop app "for Windows or Linux" at [flashml.ai](https://www.flashml.ai/).
- The **install doc** for the engine says: "**Requirements: Linux x86_64, NVIDIA GPU, driver r580+
  (CUDA 13)**", with all three install methods (PyPI, source, nightly wheels) being Linux x86_64
  paths. Nightly wheel tag notes: "the `freetoken` runtime (**CPython 3.12, Linux x86_64**)".
- **Reality on the ground:** the open-issue tracker has an active `windows` label. Issue
  [#453](https://github.com/FlashML-org/FreeToken/issues/453) — "Engine wedges under sustained
  agentic load: active=1, tps=0 until restart (**Windows**, Qwen3.6-35B-A3B-FP8)". Issue
  [#452](https://github.com/FlashML-org/FreeToken/issues/452) — "Engine worker dies mid-batch:
  msgpack ExtraData in utils/mp.py IPC receive (2 crashes / 81 requests, **Windows**, offload MoE)".
  Issue [#443](https://github.com/FlashML-org/FreeToken/issues/443) — "wsl2 perf degrade".

**Reading:** a Windows desktop build exists and real users are running it, but the supported,
documented engine path is Linux. On Windows the engine appears to be a second-class citizen with
open crash bugs. There is also a **CUDA 13 / driver r580+** floor, which is a hard constraint on a
laptop 3060.

### 2.3 Usable from Rust? — Yes, and this is FreeToken's best property for Stet

FreeToken serves **both** the OpenAI API (`/v1/chat/completions`, `/v1/responses`, `/v1/models`) and
the **Anthropic API** (`/v1/messages`, `/v1/messages/count_tokens`), defaults to port 1919, and
supports `stream: true` ([quickstart.md](https://raw.githubusercontent.com/FlashML-org/FreeToken/main/docs/quickstart.md)).
It is a server process, not a library — so Rust integration is the same shape as today's
`llama-server.exe` subprocess + HTTP/SSE client. Notably `ft launch` will configure Claude Code,
Codex, OpenCode, OpenClaw etc. against itself, which proves the Anthropic-compatible surface is
handled by real agent clients.

**So the Rust story is good. The Windows + GGUF + VRAM-fit story is not.**

### 2.4 The decisive numbers, and the decisive caveat

FreeToken's headline claims, all from the paper (**[SELF-PUBLISHED]**, §5.2 / §5.3):

| Claim | Number | Configuration |
|---|---|---|
| Decode on Qwen3.6-35B-A3B (BF16) | **77–83 tok/s** | RTX 5090, 6 CPU threads |
| Decode on DeepSeek-V4-Flash MXFP4 (284B total, 13B active) | **22–25 tok/s** | RTX 5090, 8 CPU threads |
| Speedup vs. strongest baseline | **1.8–2.3×** (Qwen3.6) / **1.5–1.9×** (DSV4) | RTX 5090 |
| Cross-hardware speedup vs. strongest baseline | **1.3× (3090, 4090), 1.9× (5090 server), 2.1× (5090 desktop), 1.8× (4060 laptop)** | W2 coding-agent workload |
| 35B model on 8 GB laptop GPU | **39.3 tok/s** | RTX 4060 laptop, NVFP4, PCIe 4.0 x8 |
| GLM-5.2 753B on one workstation GPU | **14.9 tok/s vs llama.cpp 7.3 (2.0×)** | RTX PRO 6000 96 GB |
| Worst-case TTFT | **< 44 s**, vs baselines crossing 150 s (llama.cpp 232 s, KTransformers 946 s) | all workloads |
| Expert-cache miss rate at RTX 5090 capacity | **16% / 39%** vs llama.cpp **62% / 89%** | Qwen3.6 / DSV4 |

**The caveat that decides this for Stet.** In the RFC thread, a community measurement lists
"Qwen3.5 122B (**fits in VRAM**) — cache dormant — vanilla 74.98 vs cache 74.98 — **parity**"
([llama.cpp discussion #24528, 2026-06-12](https://github.com/ggml-org/llama.cpp/discussions/24528)).
FreeToken's entire advantage is conditional on the expert pool not fitting. **Stet's models fit.**
The reference machine already gets ~100 tok/s on GPU with a fully-offloaded 2–3B model. There is no
speedup available here to buy.

### 2.5 Would a >6 GB MoE beat a fully-GPU 2–3B dense model on this hardware?

Concrete answer for **RTX 3060 Laptop 6 GB + Ryzen 7 6800HS (8C/16T) + 16 GB RAM**:

- **Yes, a >6 GB MoE can run usefully** — a Qwen3.6-35B-A3B-class MoE with ~3B active parameters
  is the intended target. The 8 GB RTX 4060 **laptop** datapoint (39.3 tok/s, PCIe 4.0 x8, NVFP4)
  is the closest published configuration to Stet's machine, and it is the right order of magnitude
  to expect.
- **But it will be slower than the dense 2–3B path, not faster.** The 4060 laptop's 39.3 tok/s is
  below Stet's existing ~100 tok/s on a fully-GPU 2–3B model. The paper's own §2.2 explains why this
  comparison is structurally unfavourable: consumer CPUs are dual-channel DDR — "roughly 50 GB/s of
  peak bandwidth for dual-channel DDR4 and 80–90 GB/s for DDR5, compared to the 1–1.8 TB/s a single
  RTX 4090 or 5090 draws from its on-package memory." Any expert touching CPU-resident weights is
  bandwidth-starved relative to VRAM.
- **A Ryzen 7 6800HS laptop is dual-channel DDR5-4800**, roughly 60–70 GB/s class in practice, and
  a 6 GB 3060 has ~360 GB/s VRAM bandwidth. So the CPU:GPU bandwidth ratio is around 1:5 to 1:6.
  That is a *worse* ratio than a 5090 desktop (~1:20) but *better* than a 4060 laptop on LPDDR5
  (47.5 GB/s measured, per paper Table 1). FreeToken's measured B_P of ~11.8 GB/s on that 4060 laptop
  means its q-star split leans heavily toward **transfer**, not CPU execution.
- **For text correction specifically, this is the wrong trade.** Stet's outputs are one or two
  corrected sentences. Prefill dominates the perceived latency, the context is short, there is no
  262k-context agent loop to amortise, and there is no long-context KV pressure to relieve. The MoE
  offload machinery buys you the ability to *serve a bigger model* — which is a capability question
  (does this model correct English better?), not a speed question. **If** the app's quality ceiling
  is being hit by a 2–3B model, a 35B-A3B MoE is a genuine capability upgrade; it is not a speed
  upgrade. Those are different decisions and the report should not blur them.

### 2.6 Other CPU-expert-offload engines (the user's actual question area)

- **[KTransformers](https://github.com/kvcache-ai/ktransformers)** (Tsinghua MADSys / Approaching.AI,
  Apache-2.0, **19,508 stars**, 510 open issues). The incumbent in this space; the project that
  FreeToken benchmarks against. Pins a "hot" subset of experts in VRAM and runs the rest on the CPU.
  Has a **Windows build path** — README notes "Aug 9, 2024: Support windows native" — but the primary
  docs are Linux/conda. Integrates into SGLang. **Critically, FreeToken's paper measures it losing
  badly**: on DSV4-Flash it "has already lost 31% of its W1 rate at W2", and it has worst-case TTFT
  of **946 s**. FreeToken's miss-rate comparison at equal cache capacity is 41%/59% for KTransformers
  vs 16%/39% for FreeToken vs 62%/89% for llama.cpp — so llama.cpp is the *worst* of the three at
  MoE placement. **[SELF-PUBLISHED, FreeToken's paper — competitor benchmark. Treat with extra
  caution.]**
- **llama.cpp's own MoE features** are worth flagging because they undercut the entire premise
  of migrating: llama.cpp already ships `--cpu-moe` / `--n-cpu-moe` / auto-fit, so the "keep expert
  layers on CPU" capability the user wants is **already in the binary Stet ships**. A community RFC
  ([#24528](https://github.com/ggml-org/llama.cpp/discussions/24528), 2026-06-12) proposes adding a
  proper VRAM expert cache with hybrid hit/miss execution — timing: #24524 was closed as too large
  to review; status is an open RFC, **not merged**. Reported gains **[contributor self-measured]**:
  +25% on GLM-5.1 754B IQ2_M, +7% on Qwen3.5 397B, **parity on a model that fits in VRAM**, +10…+57%
  across 13 models under forced `-ngl 99 -ncmoe 99`. Another community implementer reports "**around
  ~60% performance gain using expert caching with the same VRAM usage as when using the
  `--n-cpu-moe` option**" ([@Lidenburg, same thread, 2026-06-14](https://github.com/ggml-org/llama.cpp/discussions/24528)).

**Independent verification status of FreeToken: essentially none.** I searched specifically for
reproduced numbers and found no independent benchmark reproduction. A paper-indexing site
([OpenTrain AI](https://www.opentrain.ai/papers/freetoken-efficient-edge-native-moe-serving-with-bandwidth-adaptive-execution--arxiv-2608.16157/))
records "**No benchmark numbers could be verified.**" The qualitative independent datapoints that do
exist are community smoke tests, not reproductions, and they are *not* uniformly positive — see §3.2.

---

## 3. Faster-than-llama.cpp candidates

Verdict key: **ADOPT** = integrate now. **WATCH** = re-check in 6 months, do not integrate. **REJECT**
= does not fit this app's constraints.

| Project | What it is | Speedup claim vs llama.cpp (source) | GGUF? | Windows? | OpenAI-compat server? | Streaming? | Maturity / activity | Rust-callable? | Verdict |
|---|---|---|---|---|---|---|---|---|---|
| **[llama.cpp](https://github.com/ggml-org/llama.cpp)** (incumbent) | The C/C++ GGUF reference; **128k stars**, 23.1k forks; hit its **10,000th release b10000 on 2026-07-14** | — baseline — | **Yes, native** | **Yes, prebuilt CUDA 12.4 x64** (what Stet ships) | **Yes** (`/v1/chat/completions`, `/health`, `/props`) | **Yes** SSE | Very high; releases near-daily | Via HTTP/SSE subprocess | **KEEP** |
| **[FreeToken](https://github.com/FlashML-org/FreeToken)** | Edge-native MoE serving engine; CPU expert pool + elastic VRAM LRU expert cache + q-star miss-splitting; UC Berkeley / UT Austin | **1.3–2.3×** vs llama.cpp/Ollama/KTransformers **[SELF-PUBLISHED, arXiv:2608.16157 §5.2–5.3, 2026-08-17]**; GLM-5.2 753B: 14.9 vs 7.3 tok/s (2.0×) **[SELF-PUBLISHED]** | **No — loads HF safetensors.** GGUF is an open community workstream only: issue [#34](https://github.com/FlashML-org/FreeToken/issues/34) "Feature Request: Native GGUF Model Support"; a contributor reports expanding "GGUF support to Qwen MoE/dense, 1-4 bit K/I quants and sharded GGUFs" **[community, UNCORROBORATED]**; multiple open GGUF load bugs (#357, #358, #63, #188, #163, #194, #201) | **Partial / unofficial.** README links a Windows desktop app; install doc says **Linux x86_64 + CUDA 13 / driver r580+ only**. Open `windows`-labelled bugs #453 (engine wedges), #452 (worker dies), #443 (WSL2 perf degrade) | **Yes** — OpenAI `/v1/chat/completions`, `/v1/responses`, `/v1/models` + Anthropic `/v1/messages`; default port 1919 | **Yes** (`"stream": true`) | Early. 12,686 stars, 320 open issues, first tagged release **v0.1.2**; nightly wheels | Yes, via HTTP/SSE | **WATCH** |
| **[ik_llama.cpp](https://github.com/ikawrakow/ik_llama.cpp)** | llama.cpp fork by ikawrakow; "additional SOTA quants and improved performance". Many features landed here first: MLA, quant repacking, fused delta-net, tensor parallel, **MTP**, DFlash, DSpark | Community reports of "**over 60% higher**" than standard llama.cpp builds **[community, [note.com/nullby](https://note.com/nullby/n/n2ebf968774fd?hl=en) — UNCORROBORATED]** and a claim of 370 tok/s. But an independent user with 3090 + 2×5060 Ti got **17–18 tok/s on llama.cpp vs 10 tok/s on ik_llama.cpp for the same model** **[INDEPENDENT, [Level1Techs 2026-02-13](https://forum.level1techs.com/t/llama-cpp-v-ik-llama-cpp-sanity-check-step-3-5-flash/246110)]** | **Yes**, same GGUF | **Yes** (documented step-by-step Windows build guide; MSVC + LLVM cmake presets shipped) | **Yes** — `llama-server`, plus `/v1/responses` (PR 1184) | **Yes** | Active; **3,218 stars**, 461 forks, 116 open issues. README carries blunt scope warnings: only CPU (AVX2+/NEON+) and CUDA (Turing+) are "fully functional and performant" | Via HTTP/SSE subprocess (inherited server) | **REJECT** for now — see §3.1 |
| **[KTransformers](https://github.com/kvcache-ai/ktransformers)** | CPU-GPU heterogeneous MoE inference; hot experts on GPU, cold on CPU | Its own paper claims "up to **3~28× speedup**" on DeepSeek-R1/V3 **[SELF-PUBLISHED]**. But FreeToken's paper measures it *losing* to FreeToken and degrading 31% under agentic load **[SELF-PUBLISHED, competitor]** | Partial — supports unsloth GGUF quants and IQ1_S/FP8 hybrid, but the core path is native INT4/INT8/FP8 weights | Listed "Support windows native" (2024-08-09) but primary install is conda/Linux; docs recommend ≥24 GB VRAM for the showcase configs | **Yes** — integrates into **SGLang**, which is OpenAI-compatible | Yes (via SGLang) | Very active — 19,508 stars, releases through **2026-09-13**; strong research pedigree; v0.7.0 Aug 2026; 2026Q2 roadmap | Via HTTP (SGLang) | **REJECT** — targets models far larger than VRAM; ≥24 GB VRAM recommended; wrong tool for 6 GB + 1–8B |
| **[ExLlamaV3](https://github.com/turboderp-org/exllamav3)** | NVIDIA-only quantization + inference library; **EXL3** is a QTIP-derived trellis quant | "At low targets like ~2.5 bpw, ExLlamaV3 can significantly" outperform GGUF **[INDEPENDENT-ish, [kaitchup](https://kaitchup.substack.com/p/serving-exllamav3-with-tabbyapi-accuracy)]**; one community read is that EXL3 "wins over AWQ but not much else" vs GGUF-IQ **[UNCORROBORATED]** | **No.** EXL2/EXL3 format, not GGUF | Linux-centric; served via **tabbyAPI**. Windows support not established in the sources I read **[UNVERIFIED]** | Yes, via tabbyAPI (a third-party wrapper, not the project itself) | Yes (via tabbyAPI) | Active but niche | Via HTTP (tabbyAPI) | **REJECT** — abandoning GGUF forfeits Stet's model-capability detection; breaks quant interop |
| **[vLLM](https://docs.vllm.ai/en/stable/features/quantization/gguf/)** | High-throughput datacenter serving; PagedAttention | Wins on **batched** throughput, not single-stream. Red Hat (2026-06-15): "vLLM is designed for high-throughput, multi-user serving, while llama.cpp is optimized for single-stream efficiency and portability" **[INDEPENDENT, Red Hat]** | Experimental — `vllm-gguf-plugin`; community guidance: "If you need to run GGUF you should definitely avoid vLLM" **[community]** | Poor — Linux + CUDA-first; Windows is painful | Yes | Yes | Very high, but datacenter-targeted | Via HTTP | **REJECT** — Stet is single-user, single-stream, latency-sensitive. This is the exact workload vLLM is *not* optimised for |
| **[SGLang](https://github.com/sgl-project/sglang)** | Structured-generation serving framework; RadixAttention | ~7% faster than llama.cpp on Gemma 2 9B in 16-bit/8-bit **[INDEPENDENT, [dev.to/maximsaplin](https://dev.to/maximsaplin/sglang-vs-llamacpp-a-quick-speed-test-22li) — small, and the user hoped for 1.5×]** | Not native (it is the integration host for KTransformers) | Linux-first | Yes | Yes | Very active; also the integration target for KTransformers | Via HTTP | **REJECT** — ~7% is inside noise for Stet's use case, and the Windows story is poor |
| **[Ollama](https://ollama.com/blog/improved-performance-and-model-support-with-gguf)** | Wrapper/distribution layer over llama.cpp (and MLX on Apple) | 0.30 "improved performance and GGUF model compatibility through llama.cpp" — i.e. **it inherits llama.cpp's speed** **[SELF-PUBLISHED, Ollama blog]** | Yes | Yes | Yes | Yes | Very high | Via HTTP | **REJECT** — adds a process and an abstraction over the *same* engine. FreeToken's paper consistently shows Ollama as the baseline being beaten, not the winner |
| **[LM Studio](https://lmstudio.ai/blog)** | GUI front-end; ships an MLX engine (`mlx-engine`) and llama.cpp | MLX is Apple-Silicon-only; irrelevant to an RTX laptop | llama.cpp path yes; MLX path no | Yes | Yes (local server) | Yes | High | Via HTTP | **REJECT** — the MLX engine is macOS-only; on Windows it is llama.cpp underneath |
| **[MLC-LLM](https://github.com/mlc-ai/mlc-llm)** | ML compiler / deployment engine; TVM-based | Historically "slightly faster (~51 tok/s)" vs llama.cpp on some Macs **[community, [r/LocalLLaMA](https://www.reddit.com/r/LocalLLaMA/comments/1cfv0xf/mlcllm_vs_llamacpp/)]**; but prefill "significantly slower than llama.cpp on Jetson Thor" **[INDEPENDENT, NVIDIA forums]** | No — compiled model artifacts, not GGUF | Poor | Yes | Yes | **Questionable.** Dedicated "Is this project abandoned?" issue [#3382](https://github.com/mlc-ai/mlc-llm/issues/3382); maintainers respond "we are still continuously maintaining and updating" **[response, UNCORROBORATED]** | Via HTTP | **REJECT** — no GGUF, contested maintenance, no clear win |
| **[llamafile](https://blog.mozilla.ai/llamafile-returns/)** | Single-file executable bundling model + llama.cpp (Cosmopolitan libc) | Any speedup is llama.cpp's speedup — it *is* llama.cpp, statically bundled | Yes | Yes (byte-portable) | Yes (it runs llama-server) | Yes | Mozilla.ai reviving it ("llamafile Returns") | Via HTTP | **REJECT for speed** (it is the same engine), **but see §5** — interesting for *distribution*, not performance |
| **[PowerInfer](https://github.com/Tiiny-AI/PowerInfer)** | Research engine exploiting ReLU sparsity; hot/cold neuron split | Historically "**11× speedup**" on LLaMA II locally **[SELF-PUBLISHED, arXiv:2312.12456]** | Modified llama.cpp GGUF used to be the path | Not a maintained product | No | No | **Effectively dormant as a product.** Original repo moved to `Tiiny-AI/PowerInfer`; the 11× claim is from a 2023–24 paper | No | **REJECT** — research artifact; no server, no maintenance, no MTP |
| **[AirLLM](https://abrarqasim.com/blog/airllm-the-hype-vs-the-reality/)** | Layer-by-layer inference with disk offload | "**Technically** runs 70B on 4GB RAM... it does work, but..." **[INDEPENDENT review, and it is not a speed story]** | No — HF safetensors | Pure Python | No | No | Niche | Python only | **REJECT** — disk-offload layer streaming is enormously slower; designed for "can it run at all", not "is it fast" |
| **[TensorRT-LLM](https://github.com/NVIDIA/TensorRT-LLM)** | NVIDIA's max-performance datacenter stack | Fastest per-GPU engine available when it fits, but requires engine compilation per model/GPU; no GGUF | No | Poor | Yes | Yes | Very active | Via HTTP | **REJECT** — per-model offline engine builds break Stet's dynamic model download/GGUF design entirely |

### 3.1 Why ik_llama.cpp is the most tempting REJECT, and still a reject

ik_llama.cpp is the only candidate that scores well on every Stet-relevant axis: it takes GGUF, it has
a documented Windows build, it ships `llama-server` with streaming and `/v1/responses`, and it is
where **MTP support landed before mainline** — which is directly relevant, since Stet already uses
MTP draft heads. It is also actively maintained (3,218 stars; the README references PRs up to ~2,365).

I am still rejecting it, for these reasons, and I want them explicit rather than buried:

1. **The claimed speedup is not established.** The "60%+" figure is a single community writeup. The
   one independent side-by-side I found shows ik_llama.cpp at **10 tok/s vs llama.cpp's 17–18 tok/s**
   on identical hardware and model — a ~1.75× *regression*, not a gain. The forum's own verdict:
   "on your current hardware, llama.cpp will likely stay faster and more stable... otherwise stick
   with llama.cpp."
2. **The maintainer documents known breakage.** The README carries explicit `[!IMPORTANT]` warnings:
   "**Do not use quantized models from Unsloth that have `_XL` in their name. These are likely to not
   work with `ik_llama.cpp`**" — and Stet's model list includes Unsloth-quantized models — plus a
   warning that `-rtr` silently forces CPU matmul for k-quants (which include the `Q4_K`/`Q5_K`/`Q6_K`
   families Stet uses), and a warning that graph-parallel + partial offload can produce
   "**gibberish/incoherent responses**" without `-cuda graphs=0`. **For a text-correction app,
   "gibberish/incoherent responses" is a ship-blocking failure mode, not a performance footnote.**
3. **Backend scope is deliberately narrow.** "The only fully functional and performant compute
   backends are CPU (AVX2+) and CUDA (Turing+). Please do not enter issues related to ROCm, Vulkan,
   Metal..." Stet currently builds for macOS too (`build_mac.command`, `docs/macos.md` exist in the
   repo). Adopting ik_llama.cpp fragments the cross-platform story.
4. **Stale upstream sync.** README: "last synced with upstream in **August of 2024**." That is a
   two-year divergence from a project that ships releases near-daily. Model support would need to be
   re-added by hand for each new architecture Stet wants.

**Net:** ik_llama.cpp's upside is real but unquantified for this workload, and its downside includes
a documented incoherence failure mode on exactly the workload Stet does. Not worth it for a possible
gain on models that already fit in VRAM.

### 3.2 The FreeToken dissenting evidence — do not skip this

I found credible community pushback on FreeToken that any honest report must include.

In the Level1Techs thread, user **@thr3e** — who describes running logit-level precision work —
raised a methodological objection to FreeToken's "bit-exact" claim and then reported finding a real
bug: "**In this specific case, FreeToken had a bug I nailed down and patched that was throwing things
out of whack for Qwen.**" The same user's separate, unusually rigorous
[precision study](https://forum.level1techs.com/t/why-your-local-llm-feels-dumber-than-it-is/253917)
(38 posts, 69,527 views, 2026-08-16) demonstrates with captured full-vocabulary logits that different
attention backends and quantization paths produce measurably different next-token distributions —
top-1 flips appearing in clusters over long contexts — and that a quantized KV cache produced "a
completely reproducible tool calling error", with int4 failing to recover. His conclusion bears
directly on FreeToken's positioning: identical software on different hardware does **not** produce
identical quality.

I am **not** claiming FreeToken is broken. I am claiming: (a) its headline numbers are self-published
with no independent reproduction; (b) a community tester with the tooling to check found and fixed an
actual correctness bug; (c) the "bit-exact" claim is contested on first principles (CPU and GPU
accumulate floating point differently). **A text-correction app is a precision-sensitive
application** — a silently wrong token is a silently wrong correction. That raises the bar for
adopting an engine whose precision story is argued rather than demonstrated at the v0.1.x stage.

One more maturity datapoint: issue
[#436](https://github.com/FlashML-org/FreeToken/issues/436) reports **"hybrid MoE strategy 20-40×
slower than offload on an offload-heavy box (24 GB card, PCIe gen 3)"** — i.e. the flagship
bandwidth-adaptive policy can miss catastrophically on some hardware. On a PCIe-limited laptop, that
is the failure mode that would hit Stet's users.

---

## 4. The honest counter-case for staying on llama.cpp

I was asked not to manufacture consensus. Here is the real case, and it is strong:

1. **Everything Stet needs is already in the binary it ships.** GGUF with metadata Stet reads for
   capability detection; OpenAI-compatible `/v1/chat/completions`, `/health`, `/props`; SSE
   streaming; a long-running server process; **MTP** (`--spec-type draft-mtp`) plus EAGLE-3, DFlash,
   DSpark, and six ngram-based self-speculative modes — the full speculative-decoding menu
   ([docs/speculative.md](https://github.com/ggml-org/llama.cpp/blob/master/docs/speculative.md)).
   MoE expert offload is *also* already there (`--cpu-moe`, `--n-cpu-moe`, auto-fit). The migration
   would trade a known-good surface for an unknown one to gain nothing on VRAM-fit models.
2. **The performance question that matters is already answered.** Stet gets ~100 tok/s on a
   fully-offloaded 2–3B model. FreeToken's own measurements show **parity** when the model fits.
   The fastest correct answer for latency in this app is not a faster engine — it is a smaller
   model, a shorter prompt, or better speculative decoding.
3. **One binary, one code path, two platforms.** llama.cpp ships prebuilt CUDA x64 Windows binaries
   (Stet has `llama-b10909-bin-win-cuda-12.4-x64`) and a supported macOS path. FreeToken is
   Linux-x86_64-documented with a CUDA 13 / driver r580+ floor and open Windows crash bugs. Stet
   currently supports macOS. Switching would either fragment platforms or force a second backend.
4. **Ecosystem gravity is a real asset.** 128k stars, 23.1k forks, the 10,000th release, near-daily
   builds, and — importantly — *every other tool measures against it*. Every speedup claim in §3 is
   expressed as a multiple of llama.cpp. That makes it the safe denominator, and it means
   improvements upstream (like the expert-cache RFC in §2.6) will arrive without Stet doing anything.
5. **The reviewers of this field have not converged.** Red Hat still frames llama.cpp as the
   single-stream/portability choice and vLLM as the throughput choice (2026-06-15). There is no
   authoritative consensus that a *successor* exists for consumer single-stream use.

**Where this case could be wrong.** If Stet ever needs to serve a model whose expert pool exceeds
VRAM as a *product feature* rather than a curiosity, the calculus inverts and FreeToken's 1.8× on a
4060 laptop becomes the single most relevant number in this document. That is the trigger condition
in §5 — and note it is a *capability* trigger, not a speed trigger.

---

## 5. Watchlist

| Project | Re-check by | Promote to ADOPT if… | Demote to REJECT if… |
|---|---|---|---|
| **FreeToken** | **2027-03** (or on a v0.2+ tagged release, whichever first) | (a) **Native GGUF load for the exact 1–8B models Stet ships**, not just HF safetensors; (b) **documented, supported Windows engine** (the *install doc* names Windows, not just README marketing); (c) driver requirement relaxes below r580/CUDA 13, or Stet's floor machines are confirmed to meet it; (d) an **independent reproduction** of the 1.3–2.3× numbers on a ≤8 GB consumer GPU; (e) no open `windows`-labelled crash bugs in the tracker. All five, not three. | GGUF stays broken/community-only past v0.2; Windows stays unofficial; issue #436-class "20–40× slower than offload" hybrid mis-selection remains open; or Stet's models stay VRAM-resident and FreeToken stays at parity on them — in which case the promotion criteria are moot permanently. |
| **llama.cpp MoE expert cache (RFC #24528)** | **2026-12** | The RFC **merges to master**. This is the single highest-value upstream item for Stet: it would deliver a large part of FreeToken's advantage *inside the binary Stet already ships*, with GGUF, Windows, MTP, and streaming intact. If it lands, the entire "switch engines for MoE speed" question mostly disappears. | Stays an open RFC with no maintainer commitment through 2027-06 (the thread already shows #24524 closed as too large to review, and one competitor implemented it out-of-tree instead). |
| **ik_llama.cpp** | **2027-03** | An **independent, reproducible, stable** single-stream benchmark beats mainline on 1–8B GGUF on consumer hardware **and** the Unsloth-`_XL`, `-rtr`, and graph-parallel incoherence warnings are resolved in the README. | Upstream sync stays at Aug-2024 vintage; warnings persist; or the 10-vs-18 tok/s independent regression is reproduced by a second party. |
| **KTransformers** | **2027-03** | A documented path for **≤8 GB VRAM and ≤8B models** (today it recommends ≥24 GB VRAM for the showcase configs) with a first-class Windows installer and GGUF. | Stays focused on 671B/DeepSeek-class models — a different product than Stet. |
| **llamafile** | **2027-06** | Not a speed play — promote on **distribution**: if Mozilla.ai's revival produces a genuinely single-file, cross-platform way to ship model + runtime, it is worth evaluating as a *packaging* strategy for Stet's model downloads regardless of engine. | Stays a repackage of llama.cpp with no packaging advantage Stet does not already have (it already ships a fixed backend folder + downloader). |
| **ExLlamaV3 / tabbyAPI** | **2027-06** | An official Windows build **and** an EXL3 win large enough to justify abandoning GGUF and Stet's metadata-based capability detection. | Remains NVIDIA-Linux-focused; EXL3 stays a marginal win over GGUF-IQ at Stet's quant range (Q4/Q5/Q8). |

---

## 6. Sources

All URLs retrieved or verified **2026-09-13** unless the source's own date is given. "Self-published"
marks a benchmark produced by the project being measured.

### Primary / official

| Source | Date | Authority | Notes |
|---|---|---|---|
| [FreeToken: Efficient Edge-Native MoE Serving with Bandwidth-Adaptive Execution — arXiv:2608.16157](https://arxiv.org/abs/2608.16157) | 2026-08-17 (submitted) | primary_official | The paper. All FreeToken numbers are **[SELF-PUBLISHED]**. Authors incl. Ion Stoica, Matei Zaharia, Song Han, Kurt Keutzer. |
| [Full paper HTML, evaluation §5](https://arxiv.org/html/2608.16157v1) | 2026-08-17 | primary_official | Tables 1 (hardware), §5.2 main results, §5.3 cross-hardware. Source of 77–83 / 22–25 tok/s, 1.3–2.3×, 39.3 tok/s, 14.9 vs 7.3, TTFT numbers. |
| [FlashML-org/FreeToken — GitHub repo](https://github.com/FlashML-org/FreeToken) | retrieved 2026-09-13 | primary_official | 12,686 stars, 1,234 forks, 320 open issues, Apache-2.0. Claims Windows **and** Linux desktop app. |
| [FreeToken `docs/install.md`](https://raw.githubusercontent.com/FlashML-org/FreeToken/main/docs/install.md) | retrieved 2026-09-13 | primary_official | **Conflicts with README:** "Linux x86_64, NVIDIA GPU, driver r580+ (CUDA 13)". All 3 install methods are Linux. |
| [FreeToken `docs/models.md`](https://raw.githubusercontent.com/FlashML-org/FreeToken/main/docs/models.md) | retrieved 2026-09-13 | primary_official | "FreeToken loads **HF safetensors** checkpoints directly." Defines `fused`/`offload`/`cpu`/`hybrid`/`auto` MoE strategies. |
| [FreeToken `docs/cli.md`](https://raw.githubusercontent.com/FlashML-org/FreeToken/main/docs/cli.md) | retrieved 2026-09-13 | primary_official | `ft bench bw` calibration; `--moe-strategy`, `--moe-cpu-layers`; "`auto` is for Windows/WSL only, where CUDA pinned memory is capped". |
| [FreeToken `docs/quickstart.md`](https://raw.githubusercontent.com/FlashML-org/FreeToken/main/docs/quickstart.md) | retrieved 2026-09-13 | primary_official | OpenAI **and Anthropic** APIs, port 1919, `stream: true`. |
| [FreeToken issue #34 — "Native Support for GGUF Checkpoint"](https://github.com/FlashML-org/FreeToken/issues/34) | opened ~2026-08-22 | primary_official | Confirms GGUF is a **feature request**, not shipped. |
| [FreeToken GGUF issue cluster (#357, #358, #63, #188, #163, #194, #201)](https://github.com/search?q=repo%3AFlashML-org%2FFreeToken+gguf&type=issues) | 2026-08-23 → 2026-09-03 | primary_official | 41 GGUF-related issues; multiple load failures on Gemma-4 / Qwen GGUF variants. |
| [FreeToken issue #453 — engine wedges (Windows)](https://github.com/FlashML-org/FreeToken/issues/453) | 2026-09-12 | primary_official | "active=1, tps=0 until restart (Windows, Qwen3.6-35B-A3B-FP8)". |
| [FreeToken issue #452 — worker dies mid-batch (Windows)](https://github.com/FlashML-org/FreeToken/issues/452) | 2026-09-12 | primary_official | "2 crashes / 81 requests, Windows, offload MoE". |
| [FreeToken issue #436 — hybrid 20-40× slower than offload](https://github.com/FlashML-org/FreeToken/issues/436) | 2026-09-10 | primary_official | Flagship policy can miss badly on PCIe-gen-3 / 24 GB boxes. |
| [FreeToken issue #443 — WSL2 perf degrade](https://github.com/FlashML-org/FreeToken/issues/443) | 2026-09-11 | primary_official | Windows-adjacent performance problem. |
| [ggml-org/llama.cpp](https://github.com/ggml-org/llama.cpp) | retrieved 2026-09-13 | primary_official | 128k stars, 23.1k forks. 10,000th release b10000 on 2026-07-14. |
| [llama.cpp `docs/speculative.md`](https://github.com/ggml-org/llama.cpp/blob/master/docs/speculative.md) | retrieved 2026-09-13 | primary_official | `draft`, `draft-eagle3`, `draft-dflash`, `draft-dspark`, `draft-mtp`, `ngram-cache`, `ngram-simple`, `ngram-map-k`, `ngram-map-k4v`, `ngram-mod`. Confirms MTP is shipped. |
| [kvcache-ai/ktransformers](https://github.com/kvcache-ai/ktransformers) | retrieved 2026-09-13; releases to 2026-09-13 | primary_official | 19,508 stars. Claims "3~28× speedup"; integrates into SGLang; "Support windows native" 2024-08-09. |
| [ikawrakow/ik_llama.cpp](https://github.com/ikawrakow/ik_llama.cpp) | retrieved 2026-09-13 | primary_official | 3,218 stars. "last synced with upstream in August of 2024". Unsloth `_XL` / `-rtr` / graph-parallel warnings. MTP for GLM-4.x, Qwen 3.5/3.6, Gemma 4, GLM 5, Step 3.7. |
| [turboderp-org/exllamav3](https://github.com/turboderp-org/exllamav3) | retrieved 2026-09-13 | primary_official | EXL3. NVIDIA-only; ROCm a to-do. |
| [Ollama — "Improved performance and model support with GGUF"](https://ollama.com/blog/improved-performance-and-model-support-with-gguf) | retrieved 2026-09-13 | primary_official | Ollama 0.30. GGUF via **llama.cpp**; MLX augments on Apple silicon. |
| [LM Studio blog](https://lmstudio.ai/blog) | retrieved 2026-09-13 | primary_official | `mlx-engine` is Apple-Silicon. |
| [mlc-ai/mlc-llm issue #3382 "Is this project abandoned?"](https://github.com/mlc-ai/mlc-llm/issues/3382) | retrieved 2026-09-13 | primary_official | Community concern about activity. |
| [Tiiny-AI/PowerInfer](https://github.com/Tiiny-AI/PowerInfer) | retrieved 2026-09-13 | primary_official | Original 11× claim is from arXiv:2312.12456 (2023–24). |
| [llama.cpp PR #21067 — "allow prefetching tensor overrides"](https://github.com/ggml-org/llama.cpp/pull/21067) | 2026 | primary_official | Referenced by the MoE-cache RFC as complementary. |

### Community / independent

| Source | Date | Authority | Notes |
|---|---|---|---|
| [Level1Techs — "FreeToken: An LLM Engine to max the bandwidth of All-The-Things"](https://forum.level1techs.com/t/freetoken-an-llm-engine-to-max-the-bandwidth-of-all-the-things/254396) | thread 2026-08-25 → 2026-09-03 | community_forum | Independently confirms the name is real. Contains @thr3e's "FreeToken had a bug I nailed down and patched that was throwing things out of whack for Qwen". Contains @igormp disputing the PCIe-bottleneck framing ("Bottlenecks for token generation are often from memory bandwidth"). |
| [llama.cpp discussion #24528 — RFC: MoE expert cache](https://github.com/ggml-org/llama.cpp/discussions/24528) | 2026-06-12 (+ replies through 2026-06) | community_forum | Source of the "**parity** on a model that fits in VRAM" datapoint, the +25%/+7%/+10–57% table, the 16%/39% vs 41%/59% vs 62%/89% miss rates, and @Lidenburg's ~60% expert-caching gain. Also the record of #24524 being closed as too large to review. |
| [Level1Techs — "Why your local LLM feels dumber than it is"](https://forum.level1techs.com/t/why-your-local-llm-feels-dumber-than-it-is/253917) | 2026-08-16 (69,527 views) | community_forum | Logit-level precision study. Reproducible tool-calling failure under int4 KV cache; backend-induced top-1 flips. Cited as context for why "bit-exact" engine claims warrant scrutiny. Methodology is unusually careful but it is **not peer-reviewed**. |
| [Level1Techs — "Llama.cpp v ik_llama.cpp sanity check step-3.5-flash"](https://forum.level1techs.com/t/llama-cpp-v-ik-llama-cpp-sanity-check-step-3-5-flash/246110) | 2026-02-13 → 2026-02-17 | community_forum | **The independent ik_llama.cpp regression:** 17–18 tok/s llama.cpp vs 10 tok/s ik_llama.cpp, same model, 3090 + 2×5060 Ti. Two other posters concur it is not tuned for that config. |
| [note.com/nullby — "The full story of ik_llama.cpp"](https://note.com/nullby/n/n2ebf968774fd?hl=en) | retrieved 2026-09-13 | unverified | Source of the ">60%" ik_llama.cpp claim and "370 tokens per second". **UNCORROBORATED** — single blog, no methodology shown. |
| [OpenTrain AI — FreeToken paper record](https://www.opentrain.ai/papers/freetoken-efficient-edge-native-moe-serving-with-bandwidth-adaptive-execution--arxiv-2608.16157/) | retrieved 2026-09-13 | unverified | States "Validation caveat: **No benchmark numbers could be verified**." Supports the §2.6 finding that independent reproduction is absent. |
| [kaitchup — Serving ExLlamaV3 with tabbyAPI](https://kaitchup.substack.com/p/serving-exllamav3-with-tabbyapi-accuracy) | retrieved 2026-09-13 | community_forum | EXL3 mixed-precision benchmarks at ~2.5 bpw. |
| [dev.to/maximsaplin — SGLang vs llama.cpp](https://dev.to/maximsaplin/sglang-vs-llamacpp-a-quick-speed-test-22li) | retrieved 2026-09-13 | community_forum | ~7% SGLang advantage, Gemma 2 9B, 16-bit and 8-bit. |
| [r/LocalLLaMA — "Freetokens project is impressive"](https://www.reddit.com/r/LocalLLaMA/comments/1vv6v00/freetokens_project_is_impressive/) | 2026-08 | community_forum | Reddit blocked automated extraction (HTTP 403) mid-research. Search-snippet content only — **NOT verified**, and not used to support any conclusion. |
| [r/LocalLLM — "I expanded FreeToken's GGUF support to Qwen MoE/dense, 1-4 bit K/I quants and sharded GGUFs"](https://www.reddit.com/r/LocalLLM/comments/1vxcy7n/i_expanded_freetokens_gguf_support_to_qwen/) | 2026-09 | community_forum | **Body could not be retrieved (Reddit 403).** Snippet claims "47–52 tok/s on an 8GB RTX 4060". **UNCORROBORATED and NOT verified.** Directionally consistent with issue #34 plus the GGUF bug cluster (i.e. GGUF is being worked on by the community, not shipped by the project). |
| [Red Hat — "llama.cpp vs. vLLM: Choosing the right local LLM inference engine"](https://developers.redhat.com/articles/2026/06/15/llamacpp-vs-vllm-choosing-right-local-llm-inference-engine) | 2026-06-15 | reputable_news | "vLLM is designed for high-throughput, multi-user serving, while llama.cpp is optimized for single-stream efficiency and portability." |
| [NVIDIA developer forums — MLC/Jetson Thor prefill](https://forums.developer.nvidia.com/t/inference-best-results-on-spark-not-llama-cpp-not-vllm-sgland/357175) | 2026 | community_forum | Counter-datapoint on MLC prefill. |
| [Mozilla.ai — "llamafile Returns"](https://blog.mozilla.ai/llamafile-returns/) | retrieved 2026-09-13 | reputable_news | Reviving llamafile. Relevant to packaging, not to speed. |
| [AirLLM review — "The Hype vs The Reality"](https://abrarqasim.com/blog/airllm-the-hype-vs-the-reality/) | retrieved 2026-09-13 | unverified | "Technically runs 70B on 4GB RAM... It does work, but a..." — disk-offload, not a speed story. |

### Known gaps in this research (stated plainly)

- **No independent reproduction of any FreeToken number exists** that I could find. Every performance
  figure in §2.4 is the project measuring itself.
- **Reddit threads were not readable** (HTTP 403 on both `.json` and reader-mode fetches). The two
  potentially relevant community sources are snippet-only and marked UNCORROBORATED above. They were
  not used to support any conclusion.
- **FreeToken's Windows support could not be resolved to a single truth.** README says yes, install
  docs say Linux-only, the issue tracker shows real Windows users with real Windows crashes. I have
  reported all three rather than picking one.
- **No FreeToken integration story beyond HTTP.** It is a Python server; there is no documented C
  API/FFI, and none was assumed.
- **ExLlamaV3 / tabbyAPI Windows support is [UNVERIFIED]** — no definitive source either way, so it
  was not guessed.
