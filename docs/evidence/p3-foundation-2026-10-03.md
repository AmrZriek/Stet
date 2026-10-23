# Phase 3 foundation checkpoint — 2026-10-03

Phase 3 is in progress. This checkpoint starts the public Rust message/engine path and tests a conditional Tauri shell. It does not accept the Full Correction journey, choose a production UI or reopen the completed native probe campaign. V1 application/profile files were read-only; existing changes in both checkouts remain uncommitted.

## Implemented and checked

`crates/stet-core` owns exact UTF-8 span/overlap validation, collision-free marker namespaces, exact marker order/count and source-byte reconstruction; an initial V1-derived Full hazard adapter; archived V1 Full Correction body and collision-free system/user framing; frozen job/model/config identity; complete-result-only admission, rerun invalidation, cancellation and one consumed replacement eligibility. This is eligibility only: the future native adapter must still validate the original target immediately before any input. There are no semantic similarity/refusal/punctuation-cleanup guards.

`crates/stet-engine` owns the local process/HTTP path. Windows launches suspended, assigns a kill-on-close job before resume, inherits no handles and shuts down its owned child on drop. The ephemeral 32-byte API key is in the child environment, never argv or routine output. Ambient llama configuration is excluded. Client requests use authenticated loopback HTTP, no proxy/redirect/TLS stack; `/props` checks model path/template/one slot and unauthenticated access is refused. `/apply-template` must contain the actual system/user messages; `/tokenize` plus `/slots` budgets templated tokens, output and margin. SSE checks bounded UTF-8 complete frames, a single assistant choice, text-only output, a `stop` finish and terminal `[DONE]`. Partial/unknown/tool/reasoning/malformed/cancelled output has no correction admission. Starting another generation invalidates an old eligible proof before transport, so a failed rerun cannot leave it replaceable.

Checks on the final source: Rust 1.98.1; `cargo fmt --all -- --check`, `cargo check --workspace --all-targets --locked --offline`, `cargo test --workspace --locked --offline` (**15 passed**), `cargo clippy --workspace --all-targets --locked --offline -- -D warnings`, and `cargo build --release --workspace --locked --offline`. Tests exercise Unicode scalar/byte distinctions, exact protected spans/collisions, stale/cancelled/single-attempt outcomes, rerun failure, fragmented multibyte SSE, complete finishes, limits and protocol failures. No desktop input or interactive clipboard is used by these tests.

The separate shell passed release build/format/Clippy, JavaScript syntax checking and **8 existing pure fixture regressions** reused directly from the P0 test file. These tests do not accept native/GUI behavior.

## Real backend evidence

The public Rust engine ran four crafted Full Correction cases on an owned **b10944-b6b003d2c** backend and **Ling 3.0 Tiny UD Q4_K_XL**. One slot, 8192 context, 512 output reservation, 128-token margin, greedy temperature 0/top-k 1, reasoning off/budget 0; backend fit remained enabled. The observed model template was 6265 bytes. The backend closed after the example completed; the post-run process check found no remaining llama-server process.

| Case | Final result | Finish | Final-run time |
|---|---|---|---|
| Typo | `I recieved teh package.` → `I received the package.` | stop | 1261 ms |
| Already good | `The package arrived yesterday.` unchanged | stop | 440 ms |
| Question as data | `Can you tell me were the package is?` → `Can you tell me where the package is?` | stop | 552 ms |
| Protected/mixed script | Corrected `recieved`, preserving inline `my_variable`, the URL including its punctuation and `مرحبا!` exactly | stop | 748 ms |

These are observed integration outputs, not throughput benchmarks, semantic release qualification or evidence of a model/prompt winner. The prescribed eight-task smoke remains open: this implementation currently has Full Correction only. Initial results remain in [the initial run](../../evidence/p3-engine-2026-10-03/); the rerun after admission/fragmentation repairs is [final](../../evidence/p3-engine-2026-10-03/final/). Each case records raw/final output, rendered messages, finish, usage, token budget and timing; props are retained separately. Content here is crafted development evidence, not routine product diagnostics.

Artifact SHA-256:

- llama-server.exe: `e12147c768d9a87710fde0ceb8e2fa0c5b0f5096018f93cb5ab034fe437f877b`
- GGUF: `7faee4091379ce1c644e09dd88848a8f0bc3348a216d2ee1c90a5388de6a5b13`
- Exact `BASE-V1-FULL` body: `345dff30fdf1f22f31b1045e1eb7111e8a9f03bf44ffd2a7e6d9de46468d90a9`
- Final debug smoke executable: `821b2fd407aac6019c99e6c1323888f022d0c1eadb1ebcc99649c395616db833`

The model hash is local artifact identity, not upstream provenance/license qualification. Wrapper ID is `WRAP-V2-FULL-1`: V1 body, explicit formatting clause and content-as-data framing are separate from the historical V1 wrapper and proposed WRAP-1 wording. [Final source/lock manifest](../../evidence/p3-engine-2026-10-03/final/source-manifest.sha256) freezes the actual source. No owner profile was imported or model weights copied.

## Shell evidence and pending hardware

The [isolated shell](../../spikes/p3-shell/README.md) inherits the approved Proof Workbench palette/composition and reuses P0 proof/hotkey code. WebView2's normal native decorations own dragging/maximize. There are no DPI hooks, guessed timeout changes or fixture clamps. Copy is to fixture memory; paste/cut are blocked. CSP permits bundled assets/local IPC and there are no filesystem/shell/HTTP/clipboard plugins or native replacement commands. Its development data path is workspace-local and intentionally not a production profile path.

The explicitly configured GPT-6 Luna/low desktop operator used screenshot-driven synthetic Computer Use on the owned fixture only. [Detailed report and screenshots](../../evidence/p3-shell-2026-10-03/REPORT.md) distinguish the failed first tool text-entry route from the successful explicit-key control. Observed: change menu/edit dialog, literal-key insertion, Enter save, Escape cancel, Shift+F10 actions, visible pale-bone inline selection, memory-copy counts, 100k scrolling, same-monitor titlebar movement, maximize/restore and F9 activation (**28.3 ms pump-to-poll**, not physical latency).

The first tested shell identity was `1fdcd444f68fb569c55fbedbec06c266b81bd3db106e639af8779c8472e84b50`. A later test-only rebuild produced `b8f4f840d195bfcdde89b3647187a66dabab5d33d638d5665c675f77f295fbf8`; do not treat earlier desktop results as a complete acceptance of another binary. Review of the DOM copy path then found a partial-deletion bug: cloning a selection wholly inside a struck-out text node loses its `<del>` ancestor. The corrected reader walks selected live text nodes and excludes deletion ancestors. Its rebuilt candidate is `db380d501b85e6e067e26bf76fa3faba20b2e27b93c0106d59dc2ca29393c2ab`. A bounded desktop control on that exact hash copied zero characters for a visibly red-only selection and 30 for the complete sentence. The detailed report retains screenshots 15–18. These counts do not establish exposed payload equality or rerun every prior window gate.

Focused copy-path change:

```diff
- const fragment = selection.getRangeAt(0).cloneContents();
- fragment.querySelectorAll("del").forEach(node => node.remove());
+ const walker = document.createTreeWalker($("review"), NodeFilter.SHOW_TEXT);
+ // Skip a selected text node when its live ancestor is a deletion.
+ if (node.parentElement.closest("del") || !range.intersectsNode(node)) continue;
```

Only one display was enumerated, 2560×1440. **Mixed-DPI crossing cannot be closed from this environment.** Minimum-size dragging, actual IME composition, RTL/grapheme editing and physical input remain unverified. This leaves Tauri a candidate; the Iced defect is not declared fixed. The coordinator asked whether both monitors are available, without changing OS/display settings.

Prepared owner check: rebuild the shell first (`cargo build --release` in `spikes/p3-shell`; its `target/` was recycled on 2026-10-23), then launch `spikes/p3-shell/target/release/stet-p3-shell.exe`; move its titlebar between the existing differently scaled monitors in both directions and maximize/restore on each, then try actual mixed-script/IME input in the scratch editor and change dialog. Report any jump, stall, clipped controls or broken selection/composition. Do not change scaling merely to make a row pass. An available two-monitor session permits the delegated operator to collect fresh measurements; physical observations remain separately labeled. No paste/native document mutation is part of this shell test.

## Exact next work and limits

1. Finish the shell gates on available hardware, including measured mixed-DPI behavior, actual IME/RTL/graphemes and minimum-size/selection/copy evidence. Choose the production shell only on those results; preserve the Iced probe.
2. Complete caller-level engine readiness/lifecycle and cancellation while a request is blocked. The current synchronous transport checks cancellation on displayed chunks; it does not yet interrupt a blocked request. Qualify artifact/template/tokenizer identity and custom-backend compatibility. The initial hazard detector is not complete Markdown/XML/Notes protection, and context overflow currently refuses rather than chunking.
3. Compose ready-model controls and isolated recoverable settings, fresh native capture, immutable job identity, streamed display, complete proof/edit/copy/recovery, final target verification and one replacement. Promote only reviewed P2 components with provenance; no whole-probe transplant or fixture/native authority in UI text.
4. Implement the other task routes and run the prescribed eight-task integration smoke through the same engine before expanding product surfaces or tuning prompts. Then continue the ordered packages and their release gates.

No new Rust/Windows support matrix, model provenance/license approval, signing, packaged installation, import, broader clipboard/receipt support, Mac qualification or production UI acceptance is implied. Mandatory unavailable evidence remains open.

Primary references consulted for the selected APIs: [Tauri 2.11.5](https://docs.rs/tauri/2.11.5/tauri/), [capabilities](https://v2.tauri.app/security/capabilities/), [regex 1.13.1](https://docs.rs/regex/1.13.1/regex/), [pinned llama-server protocol](https://github.com/ggml-org/llama.cpp/blob/b10944/tools/server/README.md), and [pinned argument source](https://github.com/ggml-org/llama.cpp/blob/b10944/common/arg.cpp). The latter confirms `LLAMA_API_KEY` and backend fit semantics; cached crate sources/manifests supply exact pins/features/licenses. [Adoption record](../REUSE-STRATEGY.md#package-3-adoption-checkpoint-2026-10-03) retains responsibilities and gaps.
