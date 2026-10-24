# Reuse strategy and researched component shortlist

Owner-requested architecture amendment, 2026-09-30. This document governs component selection with [DECISIONS](DECISIONS.md) and [IMPLEMENTATION-PLAN](IMPLEMENTATION-PLAN.md). Research identifies candidates, not installed dependencies or qualified versions. It does not accept Package 2, change its outcome labels, or certify the repairs currently being implemented.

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

The existing [V1 reuse map](reference/std-v2/REUSE-MAP.md) remains the per-module starting point. COPY and ADAPT mean candidates with caller-level evidence, not mandatory literal transplantation. Preserve user-created data and useful fixtures regardless of implementation language.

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

The located design is [Proof Workbench HTML](reference/rewrite/design/ui-draft-proof-workbench.html), with [JavaScript](reference/rewrite/design/ui-draft-proof-workbench.js). The original also remains at `D:/Projects/Software/Stet/rewrite/design/ui-draft-proof-workbench.html`. The owner likes the design; preserve its visual direction. This pass located/read the files but did not render or visually certify them. Existing rejected functional elements, such as the clean-view toggle, do not become approved because they appear in the HTML.

Keep Iced as the existing candidate, not an obligatory final choice. Assess its remaining selection/IME/RTL/DPI requirements first. An unresolved failed requirement or demonstrated lower maintenance/integration cost permits a focused Tauri/web or Slint proof. No mandatory broad framework comparison and no endless repair loop. Choose once at the Package 3 shell gate with a short rationale and observed evidence; no preference question is needed solely about language.

If using a webview, keep native transaction authority, secrets, backend lifecycle and filesystem policy in Rust. The frontend receives job-tagged display state and sends explicit commands. Render submitted/model text as text rather than trusting it as executable HTML. In any stack, streaming presentation cannot authorize partial replacement; old jobs cannot paint or commit over new ones.

## Efficient task handoff

A cheaper implementation model can perform a bounded task after the lead fixes its contract. Give it the responsibility, chosen source/version, exact files, required outcomes/tests, prohibited changes and stop condition. It should not replan the product, invent native safety guarantees, select a winner from snippets, or rewrite the full document set. Review risky native changes at a stable patch. Source-understanding and evidence, not model branding, determine acceptance.
