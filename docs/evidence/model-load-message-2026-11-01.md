# Model load message and the Models page — 2026-11-01

## What the owner reported

Stet showed `Model load failed: The selected server does not support this model's architecture
(exit code 1). Choose a newer llama.cpp server that supports the selected model; loading the
same server again will not fix it.` on Settings → Models, while the same
`LiquidAI/LFM3-1.7B-GGUF/LFM3-1.7B-Q8_0.gguf` loaded in Bionic. The same sentence also appeared
in the app bar and twice under the badge on that one screen.

## The selected server is older than the model

The stored server path `E:\AI\LLM\llama-b11554-bin-win-cuda-12.4-x64\llama-server.exe`
reports `version: 0.6.0-dev (build 11554, commit 966baae76)`. It predates `lfm3` support;
the [2026-10-30 record](lfm3-multiline-diagnostics-2026-10-30.md) already established that this
model needs b11960/v0.8.0 or newer.

Reproduced outside the app with the production argument list from
`crates/stet-engine/src/lib.rs` (`--model --host --port --ctx-size 6144 --parallel 1 --fit on
--gpu-layers auto --flash-attn auto --jinja --reasoning off --reasoning-budget 0 --no-webui
--log-verbosity 4 --no-log-prefix --no-log-timestamps --log-colors off`):

| Server | Result |
|---|---|
| `llama-b11554` CUDA (the stored path) | exit 1, `llama_model_load: error loading model: unknown model architecture: 'lfm3'` |
| `llama-b11669` CUDA (cached; **newest build in the app's own verified catalog**) | exit 1, same line |
| `llama-b11960` CPU (cached) | `srv server_run_i: model loaded`, `srv server_on_li: listening on http://127.0.0.1:<port>` |

So the message is accurate, and re-pressing **Load model** cannot change the outcome. The engine
classifier in `crates/stet-engine/src/telemetry.rs` matched the intended reviewed line; nothing
in the exit-code or log-drain path is wrong.

Bionic is not evidence about Stet's server: it bundles its own engine
(`E:\AI\Bionic\resources\app\.webpack-bionic\bin\extensions\backends\llama.cpp-win-x86_64-nvidia-cuda-avx2-2.66.0`,
manifest `"engine": "llama.cpp"`) and does not use `E:\AI\LLM`. Its success shows the GGUF is
intact, not that the stored server can load it.

## Catalog gap (open, owner decision)

`crates/stet-desktop/src/artifact_catalog.rs` `BACKENDS` offers exactly three `b11669` artifacts
(CPU, CUDA 12 backend, CUDA 12 runtime). That is older than the b11960 this model requires, so
"download verified files" — the recovery the page itself links to — cannot satisfy the page's own
advice for LFM3. Bumping the catalog to a build that loads `lfm3` is a reviewed-artifact change
and was not made here.

## One failure was stated four times

Before this change the same sentence rendered as: the app bar
(``Model error · The selected server does not sup…``, truncated), the availability badge's
reason, the operation status line (`inspect.modelStatus`), and the alert line
(`inspect.lastFailure.reason`). The model file line also interleaved state and existence:
``Selected LFM3-1.7B-Q8_0 · error · the file exists``.

`crates/stet-desktop/web/views/settings.mjs` now exposes `modelNotices`: the alert owns the
failure sentence, the badge keeps the state word and carries a reason only when the alert does not
already contain it, and the status line is dropped when it repeats the state word or is contained
in the failure (guidance longer than the failure still shows). `app.js` renders Models and Welcome
from it, the app bar states the model fact with the whole reason on hover, and the model file line
names the file and whether it exists.

## Verification

- `node crates/stet-desktop/web/tests/run.mjs`: 241/241 pass (239 before, two added).
- Red proof: with `web/app.js` and `web/views/settings.mjs` restored from `HEAD`, the two new tests
  fail (`one failure is stated once…`, `a load failure reaches the eye once…`); with this change
  they pass. Working copies were restored by hash afterwards.
- Visual state captured from the browser harness (`web/tests/serve.mjs` + `web/dev.html`) at the
  stored paths and the real failure sentence: before, the sentence appeared four times; after,
  once, with `Selected LFM3-1.7B-Q8_0 · the file exists` beneath the model field.

## Remaining

- The installed desktop app still runs its bundled frontend; this change reaches the owner only
  after a desktop rebuild.
- No Rust source changed, so no Clippy/test/build run was needed for this task.
- Screenshots come from the browser harness, not a native window; native visual acceptance is
  still the owner's.
