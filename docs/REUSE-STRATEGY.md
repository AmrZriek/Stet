# Reuse strategy and researched component shortlist

Owner-requested architecture amendment, 2026-09-30, applied to the native probe on 2026-10-02. This document governs component selection with [DECISIONS](DECISIONS.md) and [IMPLEMENTATION-PLAN](IMPLEMENTATION-PLAN.md). The adoption record below identifies installed components; the remaining shortlist is research.

## Owner execution instruction, 2026-10-03

Continue through the entire Package 3 and verify its exit requirements, rather than stopping at a fixture checkpoint. The lead acts as orchestrator; GPT-6 Luna runs Computer Use and the other verification work, recording exact artifacts and distinguishing pass, fail and unverified. Keep README, STATUS, TODO and this adoption record current as implementation and evidence change.

The owner's 2026-10-09 clarification narrows Luna to straightforward, explicitly specified execution/checks. The coordinator owns log interpretation, root-cause analysis and delicate native changes; any delegated delicate review uses GPT-6.1. A worker's diagnosis is not accepted without independent source/evidence review. Current capture-failure repairs reuse the existing nonactivating window path and UIA refusal metadata; they add no dependency or alternate paste route.

Prioritize available libraries and already-qualified project components before generating raw infrastructure code. For each new boundary, first look for a suitable installed dependency or reviewed implementation, record its version/features/provenance and retain only Stet-specific policy. A library does not remove target, identity, completion or clipboard-settlement checks.

Explicit Copy must put corrected text on the Windows clipboard. The earlier shell's memory-only copy was a test isolation mechanism, not the intended user behavior. `clipboard-win` 5.4.1 is installed and now supplies guarded Unicode write/readback for the shell's explicit Copy action; empty deletion-only selections leave the clipboard unchanged. Native Replace remains a separate transaction with its own capture, final validation and clipboard settlement. A rebuilt isolated-shell Copy pasted the exact multilingual text into an owned scratch editor. Integrated Copy and subsequent privacy-format changes still require their own qualification; the earlier memory-count tests do not verify them.

The 2026-10-04 contract follow-up reuses the existing model-loader path for cold F9 and the installed `windows-sys` bindings for nonactivating status (`ShowWindow` with `SW_SHOWNOACTIVATE`, scheduled on the UI thread). Proof Enter uses the existing current-job/revision Replace command. No dependency or alternate transaction path was added. [Verification and physical-input limits](evidence/p3-journey-2026-10-03.md) remain separate; the owner reauthorized GPT-6 Luna desktop interaction on 2026-10-04; current integrated qualification is pending.

The integrated trial subsequently demonstrated exact product Copy into a separate scratch editor; native Replace refused with `materialization_timeout`. Direct helper and actual parent snapshot diagnostics passed afterward, without establishing its cause. A separate source audit found ownerless Copy (`Clipboard::new`); the command now reuses `clipboard-win` 5.4.1's existing `Clipboard::new_for` with Stet's owned main-window HWND, refusing missing/null ownership before mutation. Privacy formats, guarded Unicode write/readback and the separate native transaction remain unchanged. No dependency or custom clipboard owner was added. Current build checks and owner manual requalification are recorded in the journey evidence; prior Copy success is not acceptance of this changed source.

## Selective V1 behavior port, 2026-10-09

The owner requested a fresh audit of the working Python workflow and completion through Phase 3, explicitly warning against its silent failures, phrase conditions and unexplained workarounds. Two GPT-6.1 reviews inspected correction/reconstruction and the capture/review/delivery lifecycle. Their source findings and current verification are recorded in the [journey evidence](evidence/p3-journey-2026-10-03.md#selective-v1-behavior-port-and-real-control-run-2026-10-09). V1 remains read-only; this is selective behavior reuse, not a Python runtime or wholesale translation.

| Decision | Source behavior and V2 disposition |
|---|---|
| Keep | V1's Full Correction body is already embedded unchanged. Shared system/user message construction is already present with collision-free content boundaries. |
| Port | V1 separates rejected correction content from backend health. V2 now preserves the typed rejection reason and retains a healthy Ready backend after admission/context refusal; transport/process/protocol faults and cancellation retain their separate handling. |
| Port | V1's failure surface retains the original and offers visible recovery without Accept. V2 now replaces settled rejected raw output with an explicit no-complete-correction message; original recovery stays available, and no diff/Copy corrected/Replace is admitted. |
| Retain as future candidate | V1 lossless unit/separator assembly can inform an overflow-only, sequential splitter. Its unconditional 60-word splitting, parallel generation and partial-success assembly do not meet the current complete-document contract. No splitter was added in this repair. |
| Evaluate before adopting | Compact marker aliases may be a representation experiment. Current evidence proves omissions, not that marker length causes them; no marker or prompt change was made. |
| Reject | Fuzzy sentinel repair, phrase/ratio/hunk classifiers, dictionary/original substitution, partial success, literal preamble/code stripping, blanket newline normalization and terminal punctuation rewriting. These can conceal rejected output or change original structure. |
| Keep V2 native policy | V1's deferred Accept and focus-restoration intent are useful references, but fixed sleeps, daemon-to-Python paste fallback and clipboard-equality-as-consumption are weaker than V2's exact final target/selection/document checks and one attempt. Native activation completion remains an independent hypothesis awaiting the current delivery branch. |

The repair adds no dependency, changes no model/prompt/protection policy and leaves the owner's saved model selection untouched. The actual engine still refuses missing markers. The larger installed Swift control completed all eight synthetic cases under the unchanged wrapper; that bounded screen is not a default-model choice or broad semantic/latency acceptance.

## Adopted in phases 0–2, 2026-10-02

| Component | Actual use and provenance |
|---|---|
| `serde` 1.0.229 + `serde_json` 1.0.151 | Replaced all three handwritten native JSON parsers and serializers. UIA and the disposable target share [one adapter](../spikes/p0-native/integer_json.rs). [Small decoding policy](../spikes/p0-native/json_codec.rs) retains duplicate-key rejection and the existing depth limits; framing, request validation and outcome codes remain in their callers. Default `std` plus JSON `preserve_order`; no derive/runtime stack. Sources: versioned crates, [Serde API](https://serde.rs/deserialize-map.html), Context7 `/serde-rs/json`. |
| `sha2` 0.10.9 | Replaced both handwritten SHA-256 implementations, retaining existing UTF-8 byte comparisons, incremental calls and wire digests. Default `std`; no assembly feature. Source: [versioned RustCrypto API](https://docs.rs/sha2/0.10.9/sha2/). |

Exact pins and checksums are in the native Cargo manifests/lockfile. All three direct crates use MIT OR Apache-2.0; their `LICENSE-MIT`/`LICENSE-APACHE` notices remain in the registry sources. The added transitive license declarations were inspected (MIT, Apache-2.0 or MIT/Unlicense choices). No upstream application code was newly copied. Rust 1.98.1 Windows builds, existing native tests, formatting and all-target Clippy pass offline. The shared decoder also fixes the sidecar/fixture's silent replacement of malformed surrogate escapes: malformed JSON now refuses instead of changing request text. Practical rebuilt-binary evidence is recorded in [STATUS](STATUS.md).

The reviewed Handy-derived paste path, Microsoft Windows bindings and existing UI Unicode library are retained. HTTP, async runtime, alternate UI and other shortlist entries belong to the product phases that need them; they are not additions to this probe.

## Package 3 adoption checkpoint, 2026-10-03

The continuing journey adopts installed Tokio 1.53.1 (`rt-multi-thread`, `time`, `sync`, `macros`) and tokio-util 0.7.19 (`rt`) for cancellation rather than generating a custom async cancellation mechanism. Reqwest now uses async JSON with defaults disabled; the old blocking feature is removed. `pulldown-cmark` 0.13.4 supplies source-offset CommonMark events without reserialization. `quick-xml` 0.41.0 (defaults disabled) supplies lexical source-offset events without reserializing XML. The application uses `similar` 3.2.0 (`unicode`) for diffs, installed `rfd` 0.16.0 for native file selection and installed `clipboard-win` 5.4.1 for explicit Copy. `stet-v2-wire` promotes the qualified P2 serde adapter once for host and UIA. Metadata-only `gguf-rs-lib` 0.3.0 (defaults disabled, `std`) and existing `sha2` 0.10.9 supply bounded GGUF template extraction/hash; Stet owns exact effective-template comparison and fail-closed readiness. Root Cargo.lock records resolution. Luna's current application gates pass compilation, 189 tests, strict lint and release build; model smoke retains explicit failures and GUI acceptance remains open. [Journey record](evidence/p3-journey-2026-10-03.md).

The initial foundation checkpoint added two actual Rust boundaries: `stet-v2-core` and `stet-v2-engine`. `regex` 1.13.1 (`std`, `perf`, `unicode`, defaults disabled) supplies byte-range matching; the initial hazard adapter adapts V1 `stet/core/text_utils.py::_INLINE_HAZARD_RE`, retains exact matching bytes and explicitly does not claim complete Notes/XML syntax coverage. The exact V1 Full Correction body is archived from `stet/constants.py` without importing the app; no V1 source/profile was modified. Core owns marker admission and frozen job/model/config identity, with no semantic guard resurrection.

`reqwest` 0.13.4 initially supplied blocking JSON HTTP (defaults disabled); the continuing adoption above removes the blocking feature; no TLS or system-proxy features are needed for the authenticated owned loopback path. `serde_json` 1.0.151 handles SSE envelopes and development evidence. `getrandom` 0.3.4 supplies a fresh 32-byte secret. `windows-sys` 0.61.2 provides suspended process creation, job containment and handles, following V1's reviewed launcher pattern; Stet still owns startup/identity, budgets, single-slot scheduling, complete-result admission and native transaction boundaries. Direct licenses are MIT OR Apache-2.0, with original registry notices retained. Reqwest's declared Rust minimum is 1.85, getrandom's 1.63; current Rust 1.98.1 checks pass. Root Cargo.lock freezes the actual transitives. Production distribution notices and broader OS/provenance qualification remain release work.

The separate `spikes/p3-shell` adopts Tauri 2.11.5/custom-protocol with tauri-build 2.6.3, serde_json 1.0.151 and windows-sys 0.61.2. It reuses the existing pure proof state/hotkey source and the approved HTML palette/composition. No filesystem/shell/HTTP/clipboard plugin is enabled. This is a conditional WebView2 candidate, not a production shell selection. Mixed-DPI, real IME/RTL/graphemes and remaining interaction proof stay open. The existing Iced probe is preserved.

[Checks, exact artifacts, sources and remaining gaps](evidence/p3-foundation-2026-10-03.md). The four real Full Correction cases are useful integration evidence, not the prescribed eight-task smoke, a model winner or product acceptance.

## Update manifest verification adoption — 2026-10-19

`stet-v2-update` adds exact `ed25519-dalek` 2.2.0 with defaults disabled and only
`std`. It uses the upstream `VerifyingKey::verify_strict` implementation; Stet owns
the domain-separated canonical manifest input, bounded sidecar format and trusted-key
policy. `Cargo.lock` pins its resolved graph. No private signing key, payload-discovered
trust key or custom signature algorithm is introduced. Source: [versioned API](https://docs.rs/ed25519-dalek/2.2.0/ed25519_dalek/struct.VerifyingKey.html#method.verify_strict).
The upstream crate declares BSD-3-Clause; its original license files remain in the
Cargo registry. A complete distribution notice bundle is still release work.

`stet-v2-store` reuses the existing `sha2` 0.10.9 dependency for streaming artifact
integrity. Root rejected the worker's custom digest implementation. The artifact sink's
Windows path/handle race protection is under independent review; neither it nor the
signature library alone completes HTTPS acquisition, installed updating or release
qualification. Root reviewed release-policy rollback and compile-time-key coverage;
764 workspace tests and strict Clippy pass. Verification/publication races and complete
distribution notices remain engineering work.

## Objective

Reduce the code Stet must own and understand. Prefer a suitable library, then a narrow adaptation of a reviewed upstream implementation, then new code where Stet's requirements require it. Do not optimize for one language, zero dependencies, or original code. Optimize for observable behavior, understandable boundaries, maintainability and release cost.

The owner is indifferent between Rust UI and TypeScript UI and uses AI for implementation. Choose the UI on the real interaction requirements and integration burden, not assumed manual coding familiarity. AI-generated code still needs understandable ownership, failure behavior and regression evidence.

## What can be reused and what Stet must own

| Responsibility | Reuse approach | Stet-owned contract |
|---|---|---|
| JSON encoding and decoding | Prefer `serde` / `serde_json` over a new parser | Message schema, byte/depth bounds, IDs, validation, refusal semantics and bounded transport |
| SHA-256 | Prefer `sha2` over maintaining a digest implementation | Which bytes are compared, where digests may exist, and privacy policy |
| HTTP/TLS and byte streaming | Start with `reqwest`; investigate a stream parser only if it removes a demonstrated need | Owned loopback backend, identity/readiness, response limits, complete SSE frames and finish reasons, cancellation and no stale results |
| Async process/network composition | Use the chosen stack's runtime; Tokio is a candidate | Serialized native transaction, child containment, kill/reap deadlines and thread ownership |
| Diagnostics | `tracing` is a candidate if structured events simplify the host | Allowed fields, no routine text/prompts/reversible content hashes, rotation and explicit diagnostic opt-in |
| Unicode boundaries | Reuse `unicode-segmentation`, already in the UI probe | Distinguish UTF-8 bytes, UTF-16 units and grapheme indices; preserve exact source spans |
| Text diff algorithm | Evaluate `similar` before writing another diff engine | Stable change IDs, keep/edit actions, selected-text semantics and mapping back to the captured original |
| Windows/COM bindings | Continue using Microsoft's `windows` bindings; isolate any `windows-sys` conversions | Correct apartment, lifetimes, handle ownership, return conventions and native transaction policy |
| UIA convenience wrappers | Evaluate `uiautomation` only for a concrete reduction in reviewed COM code | Killable sidecar, exact focused-element/range evidence, protected/elevated refusal and bounded complete-document policy |
| Clipboard access primitives | Investigate `clipboard-win` and `arboard` for the operations they actually support | Detached rich formats, delayed providers, unique ownership, newer-copy-wins restoration and honest partial failure |
| Paste/input patterns | Retain reviewed Handy-derived ideas and useful low-level primitives | One authorized attempt, physical modifiers, target validation and actual delivery evidence |
| UI/window shell | Existing Iced candidate; Tauri with a web UI or Slint may be evaluated | Approved visual direction, selectable inline diff, IME/RTL, keyboard actions, DPI behavior and responsive hotkeys |
| Persistence and updater | Reuse JSON and established filesystem/archive primitives when needed | Separate V2 paths, atomic recovery, read-only import, preserved user values, download integrity and rollback |

A library handling an API does not automatically implement these policies. Reuse the primitive without importing weaker success, restoration, retry or focus rules. A dependency may replace hundreds of infrastructure lines while the transaction policy remains custom.

## Research record

Primary pages inspected on 2026-09-30. No latest-version pin, dependency-tree audit, Windows 10 qualification, build, benchmark or license-compatibility verdict is implied. Select an exact version and feature set during adoption against the repository toolchain and target support.

| Component / primary source | Evidence inspected | Current disposition |
|---|---|---|
| [Serde JSON](https://github.com/serde-rs/json) | Typed serialization/deserialization with derive-based structs; also successfully queried through Context7 | First candidate for replacing the probe's handwritten codec at a stable checkpoint |
| [RustCrypto SHA-2](https://docs.rs/sha2/latest/sha2/) | SHA-256 implementation and digest API | First candidate for replacing owned digest infrastructure where present |
| [Reqwest](https://github.com/seanmonstar/reqwest) | Rust HTTP client; async example integrates with Tokio | Candidate for Package 3 backend HTTP; do not copy broad example feature sets blindly |
| [Tokio](https://tokio.rs/tokio/tutorial) | Async runtime tutorial and network/task composition | Use only where the selected stack needs it; does not make synchronous COM interruptible |
| [Tracing](https://github.com/tokio-rs/tracing) | Structured event instrumentation; usable without Tokio | Optional host infrastructure, never automatic permission to log text |
| [Unicode segmentation](https://github.com/unicode-rs/unicode-segmentation) | Grapheme, word and sentence boundaries under UAX #29 | Existing dependency; retain meaningful Unicode behavior checks |
| [Similar](https://github.com/mitsuhiko/similar) | General text diff library | Evaluate on Stet fixtures; not a selectable rich-text UI or stable-ID system by itself |
| [Rust for Windows](https://github.com/microsoft/windows-rs) | Microsoft's Windows bindings and wrapper guidance | Continue current native binding approach; no version upgrade in this document pass |
| [UI Automation wrapper](https://github.com/leexgone/uiautomation-rs) | Control/pattern/event support and opt-in features | Investigation candidate; inspect apartment initialization and binding-version compatibility first |
| [Clipboard-win](https://github.com/DoumanAsh/clipboard-win) | Clipboard lock and format read/write examples | Primitive candidate; full Stet snapshot/restore policy is not established by these examples |
| [Arboard](https://github.com/1Password/arboard) | Cross-platform clipboard API and simple text example | Convenience candidate; no evidence here that it satisfies Stet's full-format transaction contract |
| [Handy](https://github.com/cjpais/Handy), [clipboard source](https://github.com/cjpais/Handy/blob/main/src-tauri/src/clipboard.rs), [Windows paste source](https://github.com/cjpais/Handy/blob/main/src-tauri/src/paste_tx/windows.rs) | Relevant upstream paths exist; the local reuse decision is recorded in P2-SCOPE §6a and the dated live-run report | Keep existing reviewed adaptation; current upstream `main` is not provenance for the earlier copied checkout |
| [Tauri architecture](https://tauri.app/concept/architecture/), [process model](https://tauri.app/concept/process-model/) | Rust core and HTML/JS webviews; command/event boundary; confirmed by Context7 query | UI candidate, not selected or installed by this amendment |

The existing [V1 reuse map](contracts/REUSE-MAP.md) remains the per-module starting point. COPY and ADAPT mean candidates with caller-level evidence, not mandatory literal transplantation. Preserve user-created data and useful fixtures regardless of implementation language.

## Context7 and repository search

[Context7](https://github.com/upstash/context7) supplies library documentation and examples. This session successfully resolved and queried `/serde-rs/json` and `/tauri-apps/tauri-docs`. Use it for a selected API and version; do not treat its ranking, snippet count or example as proof of Stet compatibility.

For a new responsibility:

1. State the behavior and failure cases. Check the codebase first for a suitable existing component.
2. Discover candidates through crates.io, upstream repositories and official docs. Search repository code/issues/merged fixes when looking for a whole implementation such as paste orchestration.
3. Use Context7 for focused documentation/examples. Confirm version-sensitive behavior against docs.rs for the selected crate version and the corresponding upstream source/tag.
4. Compare a small number of plausible candidates against the required contract. Stop when a candidate passes; do not turn each task into a general ecosystem survey.
5. Implement a narrow adapter and verify the public production path.

Firecrawl keyless developer searches were rejected as unavailable in this session; ordinary web research and Context7 succeeded. This is a tool-access limitation, not a Rust-ecosystem gap. Do not require provider/account setup before continuing with available research tools.

## Adoption record and dependency policy

Keep a short record in the task report or this document for each adopted component:

| Field | Required content |
|---|---|
| Responsibility | Concrete behavior it provides and owned code it replaces |
| Source | Crate version or immutable repository commit; exact source paths for copied code |
| Notices | Actual license/copyright files and retained notices; unresolved distribution compatibility blocks adoption |
| Fit | Rust/toolchain and Windows support, binding/runtime compatibility, needed features, notable transitive cost |
| Adapter | Where it lives and which policy remains in Stet |
| Evidence | Relevant caller-level regressions and native/packaged checks, with binary identity when required |
| Gaps | Unsupported cases, upstream differences and a fallback or removal path |

Prefer an external dependency over a local fork when its API meets the requirement. Copy a focused module only when needed; do not import another application's architecture or upgrade surface. Keep upstream notices and document local changes. Unattributed snippets and AI-recalled APIs are leads, not approved implementations.

Dependency additions that meet this process are routine authorized engineering. They do not require another owner confirmation solely because they are dependencies. Do not add speculative stacks or change product scope. Select minimal features, retain the lockfile, and review binding/runtime duplication. A dependency can fail or hang too: isolation and policy tests remain required.

## Sequence for this project

1. **Finish the active repair.** Preserve the current Package 2 dependency graph while its writer/integrator is fixing clipboard, range and final-validation defects. Do not insert a codec/UI/library migration into that patch.
2. **Close a stable correctness checkpoint.** Record identified source/binary, regression results and remaining manual acceptance. Code present is not a passed gate. Check target compatibility described below before claiming a broadly usable path.
3. **Scope the first substitutions.** Evaluate typed JSON and digest libraries first. If adopting in the probe before Package 2 closure materially helps, the lead must issue one isolated task after the active repair is stable, update its manifest/lock scope explicitly, and rerun affected protocol/native evidence. Never silently invalidate another writer's pinned workspace.
4. **Promote useful components.** Move reviewed policy/adapters into the production composition as Package 3 needs them. Preserve original probe evidence and notice/provenance. Exclude fixture seeds, test commands, plaintext evidence and test doubles from shipping paths. Do not blindly copy the whole probe or reimplement everything solely because it was called disposable.
5. **Assemble the real journey.** Qualified model readiness → fresh capture → exact protection → owned inference → complete reconstruction → review → final target check → one attempted replacement → observed delivery plus separate clipboard settlement. Run the prescribed eight engine smoke cases at the first applicable checkpoint.
6. **Expand deliberately.** Advanced UI/settings/chat/migration/evaluation/packaging remain their planned packages. Retaining a user's value does not require displaying every advanced control in the first internal slice; complete scope is still required before release acceptance.

## Compatibility questions that must be answered

Record capabilities and disposition for representative native/browser/Electron controls: selection capture, focused-element/range identity, complete original-document evidence, final validation, resulting-document evidence, clipboard formats, and refusal/recovery. Repeated text, Unicode, small selection inside a large document and changed surrounding text need explicit cases.

- Preserve strict refusal for unsupported/private formats during the active repair. Chromium copying produced `DataObject`/private-format refusals historically; owner-authorized plain-text clipboard preparation proves only that prepared condition. Measure ordinary clipboard behavior separately and record user-facing limitations. Never clear a user's clipboard as routine onboarding or hidden test preparation.
- The current correctness contract requires complete bounded document evidence. This can refuse a small selection in a large document or a weak provider. Do not weaken that requirement silently or claim universal support. Keep the probe's 65,536-byte selection limit distinct from the baseline product's 100,000-scalar policy; settle the production adapter limits explicitly.
- Clipboard capture fallback is useful only where the remaining identity/final-validation/document-proof requirements can be met. Copying text is not proof that replacement can be authorized. If the supported matrix cannot satisfy the normal native/browser/Electron workflow, report the conflict and a concrete capability/contract proposal rather than declaring the package usable.
- Delivery and clipboard restoration are separate outcomes. A materialization event is not reader identity or last consumption. Keep the current conservative uncertainty rules until an explicitly scoped, evidence-backed change supersedes them; do not let a new library redefine success.

## UI and design boundary

The located design is [Proof Workbench HTML](design/ui-draft-proof-workbench.html), with [JavaScript](design/ui-draft-proof-workbench.js). The original V1 visual artifact is retained at `archive/stet-v1/rewrite/design/ui-draft-proof-workbench.html` after the 2026-10-24 workspace consolidation; its former absolute root was `D:/Projects/Software/Stet/`. The owner likes the design; preserve its visual direction. This pass located/read the files but did not render or visually certify them. Existing rejected functional elements, such as the clean-view toggle, do not become approved because they appear in the HTML.

Keep Iced as the existing candidate, not an obligatory final choice. Assess its remaining selection/IME/RTL/DPI requirements first. An unresolved failed requirement or demonstrated lower maintenance/integration cost permits a focused Tauri/web or Slint proof. No mandatory broad framework comparison and no endless repair loop. Choose once at the Package 3 shell gate with a short rationale and observed evidence; no preference question is needed solely about language.

If using a webview, keep native transaction authority, secrets, backend lifecycle and filesystem policy in Rust. The frontend receives job-tagged display state and sends explicit commands. Render submitted/model text as text rather than trusting it as executable HTML. In any stack, streaming presentation cannot authorize partial replacement; old jobs cannot paint or commit over new ones.

## Efficient task handoff

A cheaper implementation model can perform a bounded task after the lead fixes its contract. Give it the responsibility, chosen source/version, exact files, required outcomes/tests, prohibited changes and stop condition. It should not replan the product, invent native safety guarantees, select a winner from snippets, or rewrite the full document set. Review risky native changes at a stable patch. Source-understanding and evidence, not model branding, determine acceptance.
