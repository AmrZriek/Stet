# LFM3, multiline correction and diagnostic privacy — 2026-10-30

## Reproduced failures

At initial reproduction, the owner-profile desktop shortcut, Start Menu shortcut, `dist/current.json`, manifest,
executable SHA-256 and latest `build_identity` agree on the c7fea05 0.1.1 build:
`5102270d1d67d1bc118dcc411580d8cb8e911877c4bf0ec807a1e6c1129cbe79`.
The selected runtime was llama.cpp b11554 CUDA and the model was
`LiquidAI/LFM3-1.7B-GGUF/LFM3-1.7B-Q8_0.gguf`, SHA-256
`8f6b24182258205e9e01e21f1f24a1f208c1e8115578825d202ce39976af20b6`.
That digest matches the current official Hugging Face artifact.

The actual model exits with `unknown model architecture: 'lfm3'` on b11554;
cached b11669 CUDA and b11878 CPU reproduce it. Routine events previously recorded
only `server_exited`: the narrow server-log filter discarded the actionable cause.
It now preserves the fixed category `unsupported_model_architecture`, with an
actionable newer-server explanation. No arbitrary server text, model name or path
is retained by this classifier. An owned quick-exit process regression covers
draining the final fatal line before the process is reaped.

[LiquidAI's official model card](https://huggingface.co/LiquidAI/LFM3-1.7B-GGUF)
requires llama.cpp b11960/v0.8.0 or newer. The official 24,407,745-byte
[b11960 CPU archive](https://github.com/ggml-org/llama.cpp/releases/tag/b11960)
was downloaded into ignored task scratch, verified against GitHub's SHA-256
`73f962f82850d244db47eaacb9d913637027b82399124324298576d58c5f4287`,
and extracted into `.runtime/backends/llama-b11960-bin-win-cpu-x64`.
No installed app, owner settings, selected model or shared provider was changed.

The newer backend loads LFM3 but exposed a second compatibility issue: `/props`
reports the Jinja lexer's source, which removes exactly one terminal LF and
normalizes CRLF/CR to LF. The GGUF template was 12,129 characters; the reported
template was 12,128. This is exactly the transformation in upstream b11960
`common/jinja/lexer.cpp`. Identity now accepts the exact GGUF bytes or that exact
lexer representation. It rejects changed template bodies, arbitrary trimming,
extra missing newlines and trailing spaces. The raw GGUF template hash remains
the provenance identifier. The focused regression failed before this fix and
passed afterward.

## Actual correction evidence

Evidence is under `.runtime/scratch/stet-investigation-2026-10-30/`.

| Actual route | Result |
|---|---|
| LFM3, b11960, existing correction wrapper | 0/8 admitted; seven SyntaxMismatch, protected case ProtocolFailure |
| Ling, b11960, existing whole-document route | 6/8 admitted; single LF and CRLF were flattened and refused LayoutMismatch |
| Ling, b11960, explicit each-line route | 8/8 admitted and simple spelling checks passed; LF/CRLF and blank separators retained |

LFM3's forced zero reasoning budget leaks a literal leading `</think>` into
`content`. Removing the budget, varying reasoning mode/format/template kwargs,
and the native `/completion` control instead produce delimiter echoes and
explanations. Its current official template and GGUF match the selected artifact.
The b11960..b11988 change list contained no identified LFM/reasoning repair.
**LFM3 correction qualification remains failed.** No tag stripping, model substitution,
prompt replacement or sampler change was used to force a pass. Loading compatibility
alone does not establish model usability.

Ling's failing source was `I recieved teh package.` followed by one LF or CRLF
and `It arived yesterday.` The model returned one joined line. With a blank line,
it retained the structure. This is an actual inference failure that loopback
fixtures alone cannot discover.

## Refined cause (second pass, same day)

The earlier explanation ("reasoning tags leak") is too coarse. In the seven cases whose
corrected text is otherwise right, the leading tag is produced by the backend's
reasoning budget, not by the model's answer. The protected case fails separately: the
model echoed the content end marker and produced garbled non-ASCII text.

1. `--reasoning off` renders a closed thinking block. The server's own
   `/apply-template` output (the same `chat_params` used by chat completions) ends with
   `<|im_start|>assistant\n</think>`, i.e. `enable_thinking=false` was applied and the
   prompt already contains the end-of-thinking delimiter.
2. `--reasoning-budget 0` is documented in b11960 as "0 for immediate end". With that
   flag every response starts with one more `</think>` token, and b11960 delivers it in
   `message.content`; `reasoning_content` is absent. All eight LFM3 cases and all four
   request overrides of the earlier probe show the same first token.
3. The delimiter is not merely unparsed because of the default format. Restarting the
   exact production flag set plus `--reasoning-format deepseek` still returns
   `content = "</think>I received the package."` with `reasoning_content = null` for the
   typo, multiline-LF and protected cases.
4. Dropping only `--reasoning-budget 0` removes the leading delimiter, but the model then
   writes its own reasoning and edit notes into `content` (`...Let's produce.</think>...`),
   again with no `reasoning_content`.

The two remaining alternative integrations are both already refused by design: a parsed
`reasoning_content` envelope is a job-level protocol failure because the request asked
for reasoning off (`crates/stet-engine/src/stream.rs`), and removing the delimiter in
the app would be interpreting model-specific tags. Changing the prompt, sampler,
template or selected model/backend is outside the agreed scope. **No safe in-repo fix
was found**; the remaining defect belongs to the b11960 reasoning-budget/parser
interaction for this template and needs an owner decision or an upstream/model fix.
LFM3 correction qualification therefore stays failed at 0/8.

Probe receipts (task scratch, not app state):
`.runtime/scratch/stet-investigation-2026-10-30/deepseek-probe-deepseek-format.json`
and its stdout/stderr logs.

## Explicit line recovery

`correct_each_line` is available only after a current-job `admission_layout_mismatch`
with a multiline original and a ready model. It is never an automatic retry.
Each nonblank protected source line is sent independently; source separators and
blank lines are reassembled from their exact bytes before wire normalization.
Protected marker order is checked per line and complete-document reconstruction,
syntax, layout, cancellation and one-attempt native delivery gates still apply.
No partial result becomes a proof. The tradeoff is explicit: grammar across lines
is not checked. An overlong indivisible line still refuses on measured capacity.

The real eight-case helper now retains every per-case failure instead of aborting
at the first refusal, checks obvious fixture spelling errors, and requires a fresh
evidence directory so previous outputs cannot masquerade as the current run.
Its optional `--each-line` flag requests this recovery explicitly. This is a
synthetic developer qualification surface, not native editor/customer acceptance.

## Diagnostic text control

`diagnostics.redact_text` is a persisted Boolean, default **true**. Recording remains
an explicit session-only switch and starts off after restart. With recording enabled,
redaction applies before writing the captured original, prompt, provisional stream
and model output. Unchecking redaction allows these text fields in local bounded
logs and exports. Credential-labelled fields remain removed, and routine events
remain content-free in both modes. Re-enabling redaction protects new records and
exports; it does not erase older unredacted files. The UI explains the disclosure.
Synthetic host tests exercise record-time redaction, explicit text logging, export,
credential removal, persistence and session-only recording consent.

`open_project_link` accepts only fixed `support` and `releases` targets. It opens
the existing Ko-fi or GitHub releases page only on a user click. No arbitrary URL
or startup network action is accepted. About and navigation UI details are owned
by `crates/stet-desktop/UI-CONTRACT.md`.

## Remaining acceptance

Focused checks already passed on these edits: the template identity regression,
owned quick-exit architecture classification, two host diagnostic privacy/persistence
tests, and two engine line-recovery integration regressions. Strict all-target Clippy
passed for engine, desktop and store; formatting and the task-scoped diff check passed.
The normal desktop test relink encountered Windows LNK1104/LNK1201 output locks.
A non-destructive fresh-suffix harness was built with
`cargo rustc --locked -p stet-v2-desktop --bin stet-v2-desktop --profile test -- -C extra-filename=-stet20261030`.
Executing that real test harness passed the current-job line-recovery gate, fixed
support/releases URL allowlist, and actionable architecture-recovery tests (3/3).
The original locked output files were not deleted or replaced manually.

Integration verification also passed the complete frontend suite (239/239), the
three current desktop regressions independently, and
`cargo build --release --workspace --locked` (optimized build, 2m 18s). These checks
do not establish native editor delivery or a running owner's acceptance.

Second pass re-ran the focused gates against the same tree: the fresh-suffix desktop
harness passed its three operation regressions (each-line admission, fixed project
links, architecture recovery), the two engine line-recovery regressions passed,
`server_identity_accepts` and `quick_startup_exit` passed, the two desktop diagnostic
host tests passed, and `cargo fmt --all -- --check` passed.

The artifact-to-process identity chain is now verified for this tree. Both shortcuts
(Desktop and Start Menu) launch
`dist/build-f7ebee1-20261030T081711/stet-v2-desktop.exe`, SHA-256
`03eb9fd6741fcb5dbcd97764521be2645e00c1f7d16e05df648279eaed7cb70a`. A real launch
(PID 3280) recorded `build_identity` `03eb9fd6...` and then a real owner-profile model
load failure classified as `unsupported_model_architecture`, not a generic exit. That
verification instance was closed; no document existed in it. The `c7fea05` build is no
longer the running artifact.

- LFM3 still requires a safe upstream/model integration solution for its correction
  wrapper outputs; the selected owner profile remains unchanged. The refined cause is
  recorded above.
- Native editor capture, Replace, clipboard restoration and Undo remain physically
  unverified. The blocker is not only tooling: the selected owner model cannot load on
  the selected backend, so a live correction has no corrector, and the app offers no
  scriptable native surface for foreground-selection capture, global-hotkey delivery
  and clipboard read-back without taking over the user's desktop. Synthetic inference
  and fixture tests do not close those gates.
