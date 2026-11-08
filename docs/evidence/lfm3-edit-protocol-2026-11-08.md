# LFM3 correction protocol and default refusal logging

This follows the [close/load and delivery investigation](desktop-regressions-2026-11-08.md).
The owner asked to retain LFM3 and make its correction modes work, and asked why failed
replacement requests were not recorded. No selected model was changed. All model inputs
used for this investigation are synthetic; testing never injected desktop input or accessed
the owner's clipboard.

## Cause and implemented behavior

The original nine-case real-engine gate scored LFM3 2/9: Dictation Cleanup corrected the
typo fixture, while Full Correction could return bad grammar unchanged and other basic
routes echoed delimiters, changed layout, or damaged protected markers. This reproduced
an instruction-following/protocol problem with a loaded model. It does not establish an
internal cause inside LFM3. Shorter instructions, sampling changes, few-shot examples,
and changing role placement did not reliably solve it.

The engine now uses `lfm3-edit-json-v1` for untouched built-in Full Correction, Spelling
Only and Rewrite & Polish when the loaded GGUF template SHA-256 is
`f45005c50cd2a97329722bf3a2dee9f16c04cdf825a589b280fb7e99e6827818`.
The GGUF's own template still serializes every request. Other templates, custom bodies,
owner overrides, Dictation, Notes and Professional keep their existing routes. Additional
owner instructions are retained. The implementation lives in
[`lfm3.rs`](../../crates/stet-engine/src/lfm3.rs); frozen shared prompt files are unchanged.

- Full Correction and Rewrite request a strict JSON object containing an error list and
  corrected text. Explicit review before writing fixes the measured grammar no-op. Rewrite
  uses a focused copyediting instruction that preserves source requests/questions as writing.
- Known Markdown emphasis delimiters at a line's edges stay outside generation. Interior
  protected atoms use collision-free opaque wire tokens. The engine accepts only one exact,
  ordered token sequence before restoring the original markers. It does not infer a damaged
  token or use a missing-token fallback.
- Spelling Only uses an independent word spelling request and a second request with sentence
  context. A word changes only when both views identify a change. Context chooses the spelling;
  capitalization, separators and protected spans stay under engine control. The independent
  view prevents context-only grammar edits; it does not prove general linguistic accuracy.
  Regional variants are explicitly valid. Candidates must remain one word in the source
  script, so cross-script translations and narrative output cannot become spelling edits. Scripts outside
  the explicitly checked script set are preserved conservatively. This route cannot repair
  spacing mistakes that require splitting a word, or real-word errors such as `their`/`there`.
- Each nonblank source line is processed independently. Exact CRLF/blank-line/trailing
  separators are restored, and provisional display contains decoded text only, never JSON
  or the model's error list. This costs extra inference calls, especially for Spelling Only,
  and limits cross-line editing context.
- Actual rendered prompts and JSON output scaffolds are measured with the owned tokenizer.
  Slot capacity, cancellation, the existing bounded length retry, protected-content checks,
  layout/syntax checks and final whole-document admission remain required. An oversized
  individual line is refused; no partial replacement proof is issued.

The pinned server requires the schema under `response_format.json_schema.schema`. A direct
`schema` field does not enforce the intended schema in this build. This was checked against
the [b12110 API implementation](https://github.com/ggml-org/llama.cpp/blob/b12110/tools/server/server-common.cpp)
and a forced-enum live probe. The [LiquidAI model card](https://huggingface.co/LiquidAI/LFM3-1.7B)
informed sampling trials; vendor sampling alone did not fix the measured grammar failure.

## Replacement diagnostics

The previous repair added `replacement_finished` with the native outcome and ten safe
boolean target checks. This follow-up closes two earlier paths: queue admission can refuse
a Replace request before the worker receives it, and a worker can fail before native
delivery. `request_refused` and `operation_failed` now persist a closed reason code, action
counter, job, revision and operation identifiers. The queue-refusal regression reopens the
profile and reads the event with content recording disabled.

These events are written automatically to `%LOCALAPPDATA%/Stet/V2/logs/events.jsonl` and
its bounded rotations. They contain no document text, prompts, target paths or window ids.
Unknown errors retain a generic code rather than persisting raw strings. JSON response
schemas are also redacted from content diagnostics because spelling schemas contain source
words as property names. The vanished historical native refusal cannot be reconstructed:
the old record omitted its reason. The owner's current build has since recorded a verified
replacement with all ten native checks true; that does not explain the intermittent failure.

## Evidence and reproduction

The original nine exact cases pass 9/9, compared with 2/9 before this repair. The additional
24-case set passes 24/24. The first additional run failed 3/24 (emphasis no-op, British spelling,
damaged Rewrite marker); a later run exposed the multilingual spelling scope problem. Those
failures led to the token serialization, regional-spelling instruction and spelling candidate
checks above. The expected outputs were not relaxed. See the
[compact synthetic results](lfm3-edit-regressions-2026-11-08.json) and
[additional cases](../../crates/stet-engine/tests/fixtures/lfm3-edit-cases.json).

This is bounded synthetic regression evidence for the local LFM3-1.7B Q8_0 and b12110 pair,
not general correction-quality, multilingual or public-release qualification. No blind human
preference study or physical editor delivery acceptance was performed.

```powershell
cargo build -p stet-v2-engine --example correction-regression --locked
# Finish building before running; Windows locks a running executable.
target/debug/examples/correction-regression.exe SERVER MODEL NEW_EVIDENCE_DIRECTORY
target/debug/examples/correction-regression.exe SERVER MODEL ANOTHER_NEW_DIRECTORY crates/stet-engine/tests/fixtures/lfm3-edit-cases.json
```

Each invocation owns its hidden server and uses a fresh evidence directory. It does not use
the owner profile or change the selected model. Full build/test and installed artifact
provenance are recorded by `dist/current.json` and the selected `MANIFEST.json`.

## Final verification

- `cargo test --workspace --locked`: 1,021 passed, zero failed, 20 ignored. The ignored
  physical checks were not run. Logs: `.runtime/lfm3-followup-20261108/workspace-verified.log`.
- `cargo clippy --workspace --all-targets --locked -- -D warnings` and
  `cargo fmt --all --check`: clean. Frontend runner: 252 passed.
- Real model gates: `original-verified/results.json` and `holdout-final-3/results.json`
  under the same local evidence directory. Across 47 structured inference calls, measured
  prompt-token counts exactly matched the backend's reported prompt usage.
- `cargo build --release --workspace --locked`: passed. Desktop executable SHA-256:
  `8530979272fc223ef9cdf3e6a842c5a752f277c5804f0ce1595a1226195d7068`.
- The release executable passed `tools/verify/private-desktop-smoke.ps1`: X stayed hidden
  after actual model loading completed. Fresh isolated evidence root:
  `%LOCALAPPDATA%/Temp/stet-native-smoke-f01175d858cb43ea9f7025bbbef170f5`.
  The owner's resident app was neither stopped nor restarted.
