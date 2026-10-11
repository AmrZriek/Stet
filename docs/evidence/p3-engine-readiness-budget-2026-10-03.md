# Phase 3 engine readiness and budget follow-up — 2026-10-03

This checkpoint records implementation scope. It is not acceptance of Phase 3 or a prompt/model winner. GPT-6 Luna owns validation; the implementation writer ran no checks, tests or models. Desktop interaction is stopped at the owner's instruction.

## Source changes

The engine reads GGUF header and metadata with pinned `gguf-rs-lib 0.3.0` (`default-features = false`, `std`). It uses the library's serialized and decoded metadata budgets. This adapter reads no tensor descriptors or weight payloads. `sha2 0.10.9`, already present in the workspace lock, hashes the exact embedded `tokenizer.chat_template` UTF-8 bytes. Missing, non-string or empty template metadata refuses readiness; effective `/props.chat_template` must match the embedded string exactly. There is no generic fallback or inferred model-specific override.

The selected Windows model is held open with read sharing only until backend stop/drop, blocking ordinary mutation/rename/delete through that open object. The server gets explicit `--jinja`, `--reasoning off` and `--reasoning-budget 0`. Before Ready allows capture, its actual Full Correction system/user message path passes `/apply-template` role/content inspection and `/tokenize` validation. This does not qualify unrelated custom executables or every model family.

The old hardcoded output/margin fields were removed from `BackendConfig` and engine examples. Every correction now tokenizes the original selected content with the owned tokenizer (`add_special=false`, `parse_special=false`) and reserves `max(256, 2 * selected-content tokens)` output plus 64 safety tokens. Actual rendered system/user/template tokens remain counted separately against the actual per-slot capacity. Overflow fails closed; this change neither truncates input nor implements sequential chunking. The reservation is scheduling policy, not a semantic length rejection or task-quality heuristic. Reports record selected-content tokens, effective reservation and template hash.

New focused regressions use the GGUF library's builder to exercise exact embedded template bytes/hash and missing/type-invalid/empty/broken metadata. A separate regression checks reservation floor, growth and integer overflow. Luna subsequently passed these regressions in the 189-test workspace suite.

## Contrary real-model evidence preserved

The earlier actual Ling eight-case run is preserved under `evidence/p3-journey-2026-10-03/actual-owned-eight-case-2026-10-03-1/`. Case 07's raw stop-finished output omitted protected markers 0, 1 and 4; exact reconstruction refused admission and the corrected result is null. This is an observed critical task/model failure, not a successful Notes correction. Case 05 retained explicitly abandoned twelve/Thursday wording instead of resolving twenty/Friday; complete protocol admission does not prove Dictation task repair.

Neither observation justifies prompt tuning before the framing gate closes, a semantic runtime classifier, substitution of the original as success, or a model winner claim. Earlier smoke evidence used the earlier fixed reservation and readiness implementation; it is not relabelled as a pass on the changed source.

## Remaining evidence and limitations

Luna subsequently passed formatting, all-target compilation, all 189 regressions, strict lint and the release build. Qualified Ling and Qwen runs confirm exact offline/effective template hashes and the selected-token-derived 256 output floor plus 64 safety tokens. Both retain task/structural failures; the available Gemma artifact fails exact template comparison before Ready. The current [headless report](../../evidence/p3-journey-2026-10-03/HEADLESS-REPORT.md) records binary/source hashes and case-level evidence. Physical desktop, mixed-DPI, IME and native capture/replacement acceptance remain governed by the project status and owner instruction.

Metadata parsing runs on `spawn_blocking`; logical cancellation drops its awaited result before any child can start. A kernel-stalled file read cannot be forcibly interrupted by this thread adapter, and runtime shutdown can wait for such work. This is an explicit lifecycle limitation, not a claim of forcibly cancellable filesystem I/O. The adapter checks template metadata; it does not establish GGUF provenance/license, a full artifact checksum or tensor payload integrity. Release qualification remains open.

Primary library API: [GGUF reader configuration](https://docs.rs/gguf-rs-lib/0.3.0/gguf_rs_lib/reader/file_reader/struct.GGUFReaderConfig.html), [metadata](https://docs.rs/gguf-rs-lib/0.3.0/gguf_rs_lib/metadata/struct.Metadata.html). The version-pinned cached source was inspected after Luna resolved the dependency. The binding budget/template requirements are in [Decision brief items 14–15](../contracts/DECISION-BRIEF.md).
