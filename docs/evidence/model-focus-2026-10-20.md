# Owner-selected local model focus, 2026-10-20

The owner stopped Gemma work and selected Ling plus Qwen3.8 2B, then explicitly
included Qwen3.8 4B as a middle option and requested prompts/settings suitable for
these models. This supersedes Gemma's provisional fresh-install role and Swift's
active control role. Existing model files, evidence and frozen prompt baselines
are retained. Imported paths and sampling are not automatically changed.

## Verified artifact identity

The new 2B entry is **Empero's Qwen3.8 distillation**, not a claim of an official
Alibaba 2B release. Its card identifies a Qwen3.5-2B student architecture. Current
primary sources were opened on 2026-10-20:

- [2B quantization card](https://huggingface.co/empero-ai/Qwen3.8-2B-Distill-GGUF).
- [2B source card](https://huggingface.co/empero-ai/Qwen3.8-2B-Distill/raw/main/README.md).
- [4B source card](https://huggingface.co/empero-ai/Qwen3.8-4B-Distill/raw/main/README.md).
- [Ling source card](https://huggingface.co/inclusionAI/Ling-3.0-tiny/raw/main/README.md).

2B pinned quantization revision: `f4f73582d0b149595450c719b9a7521a03894f9c`.
Selected file: `Qwen3.8-2B-Q8_0.gguf`, **2,076,674,432 bytes**, SHA-256
`866773b0d68f09a1db9733555e92daff85b617f9a2e601773dff494c5ca2bbf2`.
The Hugging Face LFS metadata and an independent local SHA-256 agree. Q8 matches
the available local artifact, enabling like-for-like testing without another download.
Qwen4B Q4_K_M and Ling UD-Q4_K_XL retain their previously verified pins in the catalog.
Weight size and active parameter count do not establish speed or correction quality.

## Settings and prompt work

The Qwen source cards recommend temperature 0.6 / top-k 20 / top-p 0.95. Ling's
card recommends 1.0 / 20 / 0.95 and supports `enable_thinking=false`. These are
vendor generation starting points, not proven Stet correction settings. The
engine already launches the owned backend with reasoning off and budget zero;
reasoning/tool envelopes remain non-admitted. No stripping or safety relaxation
was introduced to accommodate a model.

The new explicit Models control applies the selected candidate's writing sampler
in one save, including min-p 0. It does not alter model paths or chat sampling.
Imported/current sampling stays intact unless the user selects this control.
The same typed host action supports an explicitly named chat scope. No automatic
model detection from filenames, automatic quality winner or fresh-install model
default is claimed.

Seven concise task bodies and 14 synthetic exploratory cases are prepared in
`fixtures/small-model-probe-2026-10-20`. The proposed probe crosses existing versus
compact bodies with greedy versus sampled generation. It records exact body and
source hashes, complete engine reports and admission separately from quality.
Existing shipping bodies, wrapper bytes, 25-arm archive and held-out confirmation
corpus are unchanged. These new bodies are **development candidates only**; no
comparison or production promotion has run. Their explicit marker rule does not
replace exact reconstruction or protected-text validation.

## Actual observations and deferred checks

The new acquired/extracted CUDA bundle was used for short release-engine CPU
smokes before the owner requested battery conservation. Both models loaded:

| Model | Admission | Output for `Parcel arived on Tuesday.` |
|---|---|---|
| Qwen2B Q8 | Admitted | `Parcel arived on Tuesday.` — spelling repair missed |
| Ling UD-Q4_K_XL | Admitted | `Parcel arrived on Tuesday.` |

This single synthetic observation is not a quality ranking. An explicit CUDA
attempt returned `DeviceUnavailable`; there was no fallback disguised as CUDA.
The 2B/Ling CPU outputs are retained in
`.runtime/remaining-2026-10-18/*-assembled-cpu-smoke-01.json`.

The compact-probe build failed on two missing `ProtectionError` conversions.
Those conversions were corrected in source; the build has **not been rerun**.
The model catalog/preset/UI changes and new tests also await their affected-path
checks. On the owner's battery instruction, model runs and compilation stopped;
no cargo, rustc or llama-server process remained at the check. Resume heavy
verification only after the owner confirms power is connected.

The previous download integration gates (before this model/preset pivot) passed
912 Rust tests / 19 ignored, 178 frontend tests, strict Clippy and release build
09, plus two opt-in real backend download/extraction tests. Those results do not
validate these later edits. This work remains uncommitted pending verification.

## 2026-10-20 DeepSeek takeover addendum

This supersedes the stale “not rerun / compilation stopped” paragraphs above.
The owner confirmed the laptop is plugged in; local verification resumed.

- `small-model-screen` compiles in default and evaluation-feature builds;
  strict Clippy and rustfmt are clean (`.runtime/deepseek-takeover-2026-10-20/H1/probe-compile-07`).
- Affected desktop/update/frontend suites pass. The final post-review workspace
  gate reports 56 suites, 918 passed, 0 failed, 19 ignored; Clippy, fmt, release
  build, evaluation-feature tests/Clippy and diff check all exit 0
  (`H1/gate-02`). Post-review fixes were rechecked in `H1/fixes-01`.
- The probe fixture has 16 cases. The reviewer caught that the first SM-16 draft
  duplicated sealed confirmation `CF-001`; it was replaced before any model run.
  Exact/containment overlap across all 60 confirmation cases is zero, and a
  durable test guards it.
- The runner now writes `start.json` before launch, hashes model/server/executable,
  records startup failure and partial `run.json`, records per-arm sampling, and
  labels `exact_expected` as literal-only. An optional fifth argument selects the
  sampled-arm temperature, so a Ling 1.0 arm is not relabeled from a 0.6 run.
- H2 ran the repaired probe on all three active models (CPU, one sample, 16
  synthetic cases × 4 arms). No winner or default was declared; failures are
  recorded in [the development screen](development-screen-2026-10-20.md).
