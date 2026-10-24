# Evidence and remaining validation

Planning/source review completed 2026-09-26. No app implementation, clipboard mutation, live model generation, installation or test-suite run occurred. Read-only executable `--version`/`--help`, source analysis and GGUF metadata inspection were performed. Decisions in DECISION-BRIEF.md are adopted plans; runtime gates remain unpassed.

## Repository state

- HEAD: `25c02a7763b51317366855a9f57c85f34bef9341`. Existing user changes at entry: `build.py`, `stet/constants.py`, `stet/llm/utils.py`; untracked `.backend_staging_b10944/`, `history.jsonl`, `rewrite/`, `std v2/`. Do not reset these.
- Read CONTEXT first. `.graphify/GRAPH_REPORT.md` is dated August 9 and stale. The newer `graphify-out/GRAPH_REPORT.md` is September 12, built from `13ada670`, also older than HEAD. Navigation only.
- Reviewed the old plan and audit, decisions/findings, targeted Rust/UI/test/template/eval spec sections, all three migration/test/disposition manifests, both prompt drafts and previous handoff. Older numerical test counts and LOC totals were not rerun or treated as acceptance evidence.

## Verified source findings and corrections

| Claim | Current evidence | Disposition |
|---|---|---|
| Win32 clipboard writer opens with no owner | `crates/stet-win32/src/clipboard.rs:79-113` | API-contract defect; actual local failure rate unmeasured |
| Paste target check allows any eligible external app | `crates/stet-core/src/capture_agent.rs:158-164,385-387` | Verified code defect; exact reported IDE incident remains unproven |
| Paste success inferred from clipboard equality; input result ignored | Same file `:398-417,509-545,650-652` | Verified defect; require observable delivery outcome |
| Restore checks before delay, then writes without new ownership check | Same file `:398-427` | Verified race; runtime reproduction not run |
| UIA child isolation is not wired | Same file `:666-672`; broker `src/main.rs:1-17` | Direct in-process call verified; caller deadline/helper process needed |
| Modifier timeout becomes empty selection | Same file `:220-237` | Verified outcome conflation; not proof it explains every reported miss |
| User protection differs between paths | `model_manager.py:1470-1474` masks user terms; `main_window.py:1806-1811` streaming masks hazards only | Defect confirmed; old 'three of four paths' count is not used as a current exhaustive census |
| F5 says all short/growing corrections are rejected | `text_utils.py:1739-1763` requires refusal phrase plus length <60, or emptiness | That explanation is incorrect; no universal short-text defect established |
| F5 says `_rewrite_sentence_chunk` omits strength in ratio call | `model_manager.py:2128-2433`; actual ratio calls `:1687,1738,2103` pass strength | Not confirmed in current source; do not advertise as a verified current defect |
| Python can paste again after daemon error | `stet/core/app.py:2577-2592` | Duplicate-delivery risk verified; runtime frequency unknown |
| History/undo created before paste is verified | `stet/core/app.py:2527-2560` | Verified ordering; new history states/undo policy required |
| Panel template uses chat route | `stet/ui/main_window.py:1299-1327` | Verified; evaluate full V1 route separately from prompt-only arms |
| Correction sampling keys are dead | `model_manager.py:2194-2208` reads them | False; preserve effective values into explicit correction sampling |
| Rust recovery accepts missing finish reason | `crates/stet-core/src/recovery.rs:32-36` accepts anything except length | Adapt before reuse: missing/incomplete/error finish cannot succeed |
| Saved My Style is ordinary template data | `settings_pages.py:1007-1057` | Preserve row; dropping generator does not authorize dropping content |
| V1 downgrade works after renaming config | `constants.py:73-79,93-107`; `history.py:52` | False; leave V1 paths and data intact |
| 94 default config keys and 2 live-only keys | AST enumeration of `DEFAULT_CONFIG`, comparison with local config | Confirmed; MIGRATION-MAP.md has one row per key, no private values |

The old F7 lists disagree with themselves on module counts and on `pipe_policy` reachability. Do not use '11 modules' as a release metric. REUSE-MAP.md names individual files; each reused module needs a public path integration test.

## Backend and actual configured GGUF

Local `llama-b10944-bin-win-cuda-12.4-x64/llama-server.exe --version` returned `0.4.0-dev (build 10944, commit b6b003d2c)`, Clang 20.1.8, Windows x86_64. Executable SHA256: `e12147c768d9a87710fde0ceb8e2fa0c5b0f5096018f93cb5ab034fe437f877b`. `--help` confirmed Jinja enabled by default, metadata template defaults, reasoning off/budget controls and API-key options. No server/model session was started.

Live profile model: `E:/AI/LLM/bloomer010/Ling-3.0-tiny-GGUF/Ling-3.0-tiny-UD-Q4_K_XL.gguf`. Offline GGUF metadata: `general.architecture=bailingmoe3`, `general.name=Ling 3.0 Tiny`, `bailingmoe3.context_length=131072`, `tokenizer.ggml.model=gpt2`, file type 15, quantization version 2. `tokenizer.chat_template` is 6,265 UTF-8 bytes; SHA256 `ef75b06f1e94e0cabb4608d53bd07ac5c68345f8a816c80d2a246f64a65b9c92`. It contains a system role and defaults thinking on unless controlled. Header identity is not verified upstream provenance or a full GGUF hash; release qualification must obtain those.

The download recommendation is a different model: `stet/constants.py:145-147` names `unsloth/gemma-4-E2B-it-GGUF`, file `gemma-4-E2B-it-UD-Q4_K_XL.gguf`, expected hash `b52f438017efaec5debf1c0d8be690571e212a07c312f1102bbce927258cfc32`. This was read from source, not downloaded or licensed/quality-qualified in this session. Imported compatible models remain selected.

Tagged backend source provides system-role folding at `common/chat.cpp:948-963`, invoked at `:1178-1179` when the template reports no system role. This corrects the earlier missing-symbol claim. Metadata template rendering and `/apply-template` are documented for the pin. Loaded-model rendering, reasoning suppression and token accounting still need runtime probes. [b10944 chat source](https://github.com/ggml-org/llama.cpp/blob/b10944/common/chat.cpp), [b10944 server documentation](https://github.com/ggml-org/llama.cpp/blob/b10944/tools/server/README.md), accessed 2026-09-26.

The old context formula is not adopted blindly: current help mentions unified/per-slot KV behavior. Capture effective capacity and validate rendered prompt token counts against actual request usage. A metadata training context is not a runtime allocation.

## OS contracts and limits

Microsoft specifies an owner window for clipboard writes after clearing, distinguishes native clipboard representations, describes UIA client MTA threading, and limits SendInput guarantees to inserted input events. These support the new contract; none proves universal automatic replacement. [SetClipboardData](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setclipboarddata), [clipboard formats](https://learn.microsoft.com/en-us/windows/win32/dataxchg/clipboard-formats), [UIA threading](https://learn.microsoft.com/en-us/windows/win32/winauto/uiauto-threading), [SendInput](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-sendinput), accessed 2026-09-26.

Apple AX trust and pasteboard documentation pages were opened but their bodies were not extractable in this tool. Mac contracts are based on existing repository adapter behavior and remain subject to native SDK documentation/hardware verification; no new live Mac capability is claimed.

## Measured history retained, bounded claims

`../rewrite/bench/chunking/RESULTS.md` supports its recorded whole-document nonstreaming results on the tested corpus; section 6 explicitly says the single arm used nonstreaming patch framing. It does not prove SSE completeness. Keep D-V2-03/10's signed overflow-only sequential policy; run implementation completeness regressions, not another chunk-size comparison.

`../rewrite/bench/models/ling-3.0-tiny.md` measures throughput/offload, not correction quality. 70.9 / 24.8 is approximately 2.86; weight fit alone excludes KV/runtime/display pressure. Neither that run nor model parameter counts select a prompt/model winner.

## Required later evidence

P0 UI proof and native disposable-document probes; clipboard race/format and uncertain paste tests; real Mac permissions/input proof; owned backend `/props`/`apply-template`/`tokenize`/generation probes; frozen prompt/model evaluation; importer/profile round trips and fault injection; packaged cold startup/update/rollback. Record actual results with platform/build/hash and label blocked/not-run cells. Planning completion does not close those gates.
