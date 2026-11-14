# Stet verification — 2026-11-13–14

Scope: continuation of the local native/lifecycle review, LFM3 adapter expansion,
llama.cpp b12359 upgrade, first-run model recommendation, public documentation and
Windows build packaging. This record distinguishes deterministic checks, synthetic
model observations and native Windows evidence. It does not authorize publication.

## Changes under test

- LFM3's verified template selects structured editing for all seven built-ins,
  custom instructions, owner overrides, evaluation bodies and additional instructions.
  Other model templates retain their existing route.
- Spelling requires independent and contextual evidence of a misspelling, then uses
  the independent spelling candidate with case/script checks. It preserves grammar
  and valid regional spellings as a task goal, not a dictionary guarantee.
- Paragraph chunking restores exact CR/CRLF and trailing source separators. Protected
  Markdown atoms containing line breaks expose matching LF separators in the wire
  representation, preserving the surrounding notes as context. Restoration consumes
  these synthetic separators and restores each exact source atom. Unknown wire aliases are refused
  even in a chunk without local aliases.
- Review uses a bounded JSON schema with exact fields and decoded output validation. The original decoded JSON validation,
  protected-span validation and final independent core admission remain mandatory.
  Notes from prose and spelling use their own structured response formats.
- LFM3 is the sole catalog recommendation. Ling and Qwen3.8 2B/4B remain available;
  recommendation never overwrites an existing path or silently applies sampling.
- Earlier changes in this checkout cover paragraph/syntax signatures, guarded
  non-UIA clipboard fallback, delayed double-read verification, profile-scoped
  activation, bounded shortcut-collision retries and content-free panic telemetry.
- Packaging guard fixtures follow the app version instead of a stale hard-coded
  0.1.0. Welcome copy no longer incorrectly describes history as off by default.

## Backend constraint investigation

The b12359 server accepts the nested JSON-schema request shape. A separate synthetic
probe forced `text` to the constant `OK` successfully through both chat and ordinary
completion routes. A second probe asked for two lines while a schema pattern
excluded CR/LF. Both routes still returned an escaped newline inside the JSON value.
The schema converter compiles string patterns over encoded JSON characters; a plain
`[^\r\n]` pattern therefore does not establish the intended decoded layout rule.
An explicit grammar experiment constrained the encoded string, but encouraged
literal escape substitutions and worse text. It was rejected. The shipped path
continues to validate decoded output and independently checks source layout; it
does not rely on a schema string pattern as a layout guarantee. Raw probes are
local under `.runtime/scratch/lfm3-eval-20261113/{schema-probe,grammar-probe}.json`.

Primary sources inspected on 2026-11-13:
[LiquidAI model card](https://huggingface.co/LiquidAI/LFM3-1.7B-GGUF),
[b12359 release](https://github.com/ggml-org/llama.cpp/releases/tag/b12359),
[request parsing](https://github.com/ggml-org/llama.cpp/blob/b12359/tools/server/server-common.cpp),
[JSON-schema grammar conversion](https://github.com/ggml-org/llama.cpp/blob/b12359/common/json-schema-to-grammar.cpp).
LiquidAI recommends temperature 0.1, top-k 50 and repeat penalty 1.1. The local
ablation compares Stet's four exposed sampling leaves; it is not a full sweep of
all server sampling controls or an independent model benchmark.

## Verification receipts

| Check | Result | Local receipt |
| --- | --- | --- |
| Rust formatting and strict workspace/all-target Clippy | Passed | `completion-fmt.log`, `completion-clippy.log` |
| Complete workspace tests | 1,079 passed, 0 failed, 20 ignored helper/manual fixtures | `verified-workspace.log`; final repeat in `completion-workspace.log` |
| Focused engine tests after final telemetry cleanup | 98 passed, 0 failed, 13 ignored | `final-engine-quiet.log` |
| Web tests | 253 passed, 0 failed | `continuation-web2.log`; final repeat in `completion-web.log` |
| Backend b12359 CPU/CUDA/launcher matrix | 55 checks passed, 0 failed | `final-backend-matrix-absolute.json` |
| Upstream backend metadata check | CURRENT on 2026-11-13 | `continuation-backend.log` |
| Offline evidence guards | 6 passed | `continuation-evidence-guards.log` |
| Packaging guards | 9 passed, 0 failed | `final-packaging-guards.log` |
| Startup-target guards | Passed | `continuation-startup-guards.log` |
| Release workspace and debug workspace builds | Passed | `verified-release-build.log`, `verified-debug-build.log` |
| Installer and update-archive compilation | Passed, unsigned | `final-installer-build.log` |

Log names above are relative to `.runtime/scratch/`. A timing assertion in
`cancelling_idle_drains_handles_the_startup_read_race` failed during concurrent
release compilation (`visible-break-unit.log`, 5-second ceiling). The unchanged
check passed in the subsequent quiet engine pass and the complete workspace pass.
The ceiling was not raised or suppressed. An initial backend-matrix invocation
used relative model paths; its subprocesses changed working directory and could
not find that model. The preserved failed receipt is separate from the complete
55/55 rerun with absolute paths. Neither exploratory failure is represented as a
product-quality pass.

### Real-model observations

The final LFM3 runner snapshot is `final-20261113-runners` under
`.runtime/scratch/lfm3-eval-20261113/`; its executable hashes are retained there.
The instruction-route receipt uses `final-instruction-runner.exe`, which records
actual effective custom/override body hashes rather than the fixture's baseline
body. These are real b12359/model runs through the public protected correction
API, using synthetic development content, not mocks or native edit authority.

| LFM3 screen | Result |
| --- | --- |
| Original exact regression cases | **9/9 exact matches** |
| Extended exact regression cases | **24/24 exact matches** |
| Seven-task prompt matrix | **47/49 structurally admitted**, two refusals; one scored existing-notes no-op |
| Frozen 48-case development corpus | **46 admitted, 1 engine error, 1 expected selection refusal** |
| Custom/override/additional-instruction probes | All 24 runs admitted; semantic instruction compliance remains imperfect |

The frozen corpus exits nonzero: EV-019 was a genuine Professional Tone layout
refusal; EV-012 was admitted by current chunking despite the frozen historical
`overflow_refusal` expectation. No corpus expectation was rewritten. All
preregistration-integrity checks passed; this is not a clean semantic-quality gate.

All 49 prompt-matrix outputs were inspected. Known limits include a missed typo
or grammar edit, `hte` becoming `hete`, added or changed material in Dictation or
Professional Tone, changed speaker roles, notes about an error instead of simply
cleaned notes, and missed edits in existing notes. In the physical editor probe,
Full Correction fixed two typos but left `The report are ready` unchanged; that
agreement error was corrected manually in Review before delivery. Core admission
cannot detect every such semantic error. These findings are why the public README
labels specialised templates experimental.

Sampling used the same SM-01..16 development set with greedy `(0,1,1,0)`, the
LiquidAI temperature/top-k arm `(0.1,50,1,0)`, and the GGUF-default top-p/min-p arm
`(0.1,50,0.95,0.05)`. Each sampled comparison also retained its compact evaluation
body arms, separately labelled. Built-in admission was 15/16 greedy, 16/16 for the
first sampled arm, and 15/16 for the GGUF-default sampled arm. One exact mismatch
was valid `does not` versus `doesn't`; another shortened source instructions and
lost content. The sampled professional output could add material. There was no
clear semantic-quality winner from these single samples. The existing deterministic
greedy correction default/preset is retained; saved sampling values are untouched.
This is not a claim that greedy is universally better than the vendor setting.

The custom and overridden typo probes preserved their supplied bodies and produced
the expected corrections, including protected content. A Notes from Prose override
produced bullets. Additional instructions reached the adapter but a British-spelling
request could be ignored, and an existing-notes typo could remain. Routing coverage
and admission do not establish reliable compliance with arbitrary owner instructions.

### Alternative-model screen

| Model | Exact regression matches | Matrix admission |
| --- | --- | --- |
| Ling 3.0 tiny Q4 | 8/9 | 39/49 |
| Qwen3.8 2B Q8 | 5/9 | 29/49 |
| Qwen3.8 4B Q4 | 6/9 | 41/49 |

These runs exercise their unchanged generic engine route against the new backend.
They do not establish equivalent correction quality. All three changed grammar in
Spelling Only; some Qwen cases failed protected/layout admission or added punctuation.
One Qwen exact mismatch was a defensible `stores` → `store` change. They remain
selectable alternatives with visible licenses, not additional quality recommendations.
Raw outputs and exact expectations remain in `final-<model>-reg` and
`final-<model>-matrix` directories; none was silently relabelled as passing.

### Physical Windows verification

The published release executable was exercised with a fresh off-Dev-Drive profile
and a dedicated WinForms editor containing only synthetic text. The owner's Stet
profile and install were not used.

- A physical Ctrl+Alt+K cold shortcut captured the actual editor selection via UIA,
  loaded LFM3 and presented the complete correction.
- Manual editing changed the remaining agreement error. Enter saved that edit;
  a separate UIA read confirmed the source editor was still unchanged.
- Enter from the neutral Review surface invoked replacement. The target editor was
  independently read back as `I received the package yesterday. The report is ready for review.`
  Stet reported `Replacement verified.` and logged matching native target checks.
- A second launch using the same isolated profile exited 0 and restored the original
  process/window; its content-free `single_instance_activated` event was read back.
- Undo restored the exact original editor text. Both independent UIA readback and
  `Undo verified. The original text is back.` confirmed it. The UI reported previous
  clipboard restoration; clipboard contents were not dumped to verify every format.
- Manual Unload completed and the test-owned processes were stopped. The final
  visible screenshots and animated screenshot tour are described in
  [the capture record](../../assets/fresh/README.md).

The private-desktop CDP smoke was attempted with both release and debug builds,
but port 9403 never opened (`ECONNREFUSED`). Its close-during-load assertion was
not reached. Later native input binding was unreliable during active desktop use,
so no fresh close-during-load pass is claimed. Unexecuted screenshot/activation
extensions to that harness were withdrawn; the existing harness is unchanged.
The actual release physical flow above independently qualifies the listed actions.
It does not qualify every editor or the non-UIA fallback on a real application.

### Build artifacts

Local immutable build: `dist/build-844e6d9-20261113T215028/`.
Source is commit `844e6d9` **plus the dirty working tree**, recorded by `MANIFEST.json`;
it must not be attributed to the clean commit alone. No commit, shortcut/startup
retargeting, public release or upload was performed.

| Executable | SHA-256 |
| --- | --- |
| `stet-v2-desktop.exe` | `31f7f185f54cc39082d0c1e35a1e1f0cda0a9e6fd337a8f7c0079542a76b8520` |
| `stet-v2-uia.exe` | `67b3f0811c5fb0e972abe7ea62fa363813ceb5d4d5f6721c0bc8f667e62d384a` |
| `stet-v2-clipboard.exe` | `f2f34fff6cde0599d76c1e204f83e1f0f6af85fa0603ba31644d68caaa3dd1c1` |
| `stet-v2-update.exe` | `5ce9b473687f9f1c7fb4d6dea368b6c9d04e0f03b3ad514a21bcfb113169152d` |

Unsigned setup and update archive are in
`dist/release-20261113-20261113-215633/stage-0.1.1/`:

- `stet-v2-0.1.1-x64-unsigned.exe`: 5,845,483 bytes,
  SHA-256 `453cdf7c80c5c11c555edd93cd03ab6c342a40518a7c0881b9fad26882cbd933`.
- `stet-v2-0.1.1.zip`: SHA-256
  `47233f50374f3c90a6d281038db121d021a77bcd13ff9ffe75f892dd37a4cc50`.

Final delivery checks matched all four executable hashes across the immutable
build, installer staging payload and update ZIP. ZIP integrity and the package
hashes passed. Relative documentation/image links were checked for existence;
the local receipt is `.runtime/scratch/final-delivery-check.json`.

## Retrieval refresh

The Stet semantic corpus uses `build_corpora.py stet`; the code graph uses
`codebase-memory-mcp cli index_repository --repo-path D:/Projects/Software/Stet`.
Completion receipts are `final-rag-refresh.log` and `final-code-graph.log` under
`.runtime/scratch/`. Freshness is checked against source hashes, generic corpus
coverage and a real scoped query; counts alone are not acceptance.

The refreshed semantic index passed its source-hash check with zero mismatched
or missing files, and its scoped query returned the current wire/restoration code.
The code graph returned `OwnedBackend.correct_lfm3`; coverage metadata matched
the current adapter, engine and catalog sources with no recorded parse issues in
those files. Graph coverage remains best effort: 21 other files have partial
parses and 75 files are excluded by design. Coverage/query receipts are
`final-graph-coverage.log` and `final-graph-query.log`. The refresh-owned embedding
server was stopped after verification.

## Qualification boundary

Synthetic admission means structural/protocol checks accepted a completed output.
It does not prove factual accuracy, spelling quality, tone, speaker identity or
preservation of every unprotected idea. Alternate valid wording can fail an exact
string expectation. The frozen screen's EV-012 overflow expectation predates the
chunking implementation and must be reported as a historical expectation mismatch,
not silently rewritten. The held-out confirmation corpus is unchanged and is not
used for prompt tuning.

The physical checks qualify one synthetic Windows editor and the listed release
actions. Private-desktop close-during-load, arbitrary-editor compatibility, clipboard
history/cloud integration, Windows shutdown, real IME and mixed-DPI remain unqualified. Installer compilation is not a
clean-machine installation/update/rollback exercise. Generated installers are
unsigned. No public release or upload follows from these local checks.
