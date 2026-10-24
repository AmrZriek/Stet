# Implementation plan

Revised 2026-10-02. This is the current execution plan for every package. [DECISIONS](DECISIONS.md) records amendments; [REUSE-STRATEGY](REUSE-STRATEGY.md) governs component adoption. Detailed product/native requirements, migration values and evaluation recipes remain in [contracts](contracts/README.md). The older execution plan is archived as provenance.

## Outcome and current state

Deliver a maintainable Windows-first Stet with an owned local correction backend, selectable inline review or the approved silent mode, and one safely authorized replacement or explicit recovery. Rust owns native integration and application policy. UI language/framework is an engineering choice. Preserve V1 and user data; Mac release remains a later hardware gate.

Phases 0–2 are closed at demonstrated probe scope; Phase 3 implementation is under qualification. [STATUS](STATUS.md) owns acceptance, limitations and evidence.

The [P2 checkpoint](P2-CORRECTNESS-CHECKPOINT.md) preserves detailed historical repair evidence. Its current closure section supersedes the older compaction pause and remaining-manual-matrix gate. Resume from STATUS and the next applicable product task.

The first useful internal milestone is Package 3's Full Correction journey. Complete safety for that supported journey now; expand feature breadth in later packages. No approved final feature, migration value or release gate is removed by staging the internal milestone.

## Completed: phases 0–2 with reuse

Owner amendment, 2026-10-02: implement useful library substitutions in the current probes, fix actual breakage and close the working scope without another exhaustive edge-case campaign. This supersedes the earlier remaining-manual-matrix prerequisite for probe closure.

1. Retain the repaired Handy-derived native transaction and its data-preserving guards.
2. Replace the native JSON and digest implementations with the selected libraries; pin the manifest/lockfile and run affected checks.
3. One scratch-target paste on the rebuilt binaries confirmed corrected full-document output and matching restored clipboard contents. The coordinator accepted Package 2 at that demonstrated probe scope; the native missing-receipt verdict remains unverified.
4. Carry unsupported clipboard representations and UI compatibility debt into the applicable product phases. Do not call those cases passed or present the probe as a shipping product.

## Package 3 shell decision and first real journey

The mixed-DPI drag/jump defect must be resolved on the selected V2 shell before Package 3 review-UI acceptance. The 2026-10-10 owner report confirmed working cross-monitor movement on Tauri at 100%/150%; [STATUS](STATUS.md) records that bounded evidence and the separate compact-window qualification. Package 1 stays historically closed; do not silently reopen all of its work.

Iced is the existing candidate. Preserve its fixture and findings. Assess its remaining requirements; if a failed criterion persists or a narrower alternative demonstrably reduces implementation/maintenance cost, run a focused Tauri/web or Slint proof. This supersedes the old Iced/Slint-only rule. The owner has no language preference; choose on evidence without asking them to pick a programming language.

Use the located [Proof Workbench](design/ui-draft-proof-workbench.html) as the visual direction. Keep the approved interaction contracts where the draft differs; no redesign is part of this revision. Framework proof must exercise selectable colored inline changes, change actions, keyboard focus, real IME/RTL/graphemes, representative large text and the previously failed mixed-DPI behavior. Carry forward unexercised P0 checks explicitly; do not claim an HTML mockup proves desktop behavior. No required broad ecosystem bake-off, guessed performance threshold or endless DPI patching.

Assemble one Full Correction path:
model ready → fresh target/selection capture → exact span protection → task messages → owned backend → complete output/reconstruction → review → final target validation → one replacement attempt → observed delivery and separate clipboard settlement.

Missing/loading/incompatible model, cancellation, stale jobs, structural/protocol failure, target mismatch, clipboard refusal and uncertain delivery need usable outcomes in this slice. Stream display only; disable mutation/acceptance until a complete eligible correction exists. UI and chat never acquire native replacement authority from displayed text.

## Delivery packages

| Package | Deliverable | Exit evidence |
|---|---|---|
| 1 — historically accepted | Isolated UI/hotkey proof | Preserve acceptance and residuals; debt lands at the relevant product surface |
| 2 — accepted at probe scope | Native correctness and library reuse | Rebuilt-binary text/clipboard postconditions, affected regressions and explicit product limitations |
| 3 | Safe Full Correction journey | Qualified shell; capture/protection/backend/review/one replacement; readiness, cancellation, failure/recovery; early engine smoke |
| 4 | Expand native coverage | Adversarial focus, process lifetime, formats/races, permissions and provider behavior without weakening Package 3 |
| 5 | Expand engine/protection/context coverage | Lifecycle, tasks, exact reconstruction, template/tokenizer, overflow and stream completeness |
| 6 | Product UI and storage | All approved strengths/templates/settings/chat/tray/history, streamed red/green review and effective/capability states |
| 7 | Read-only V1 import and rollback | Exhaustive value mapping, custom content, history choice, interruption/idempotence and unchanged V1 |
| 8 | Frozen prompt/model qualification | Prescribed development and held-out evidence; no invented winner or model self-judge release |
| 9 | Packaging and release proposal | Install/update/rollback, provenance, Windows support and complete release gates; separate publishing/cutover authorization |

Package order remains. Packages 4/5 broaden a safe slice; they are not permission to postpone its safety. Detailed feature/migration/release contracts still apply through the task-specific references below. No estimate of percent complete follows from package number.

Run the prescribed eight-case engine integration smoke as soon as the actual product message path exists, before building every product surface or tuning prompts. Test real backend/template/output/protection behavior; retain archived prompt bodies as baselines. Broader comparative evaluation remains Package 8. Structural integrity is runtime policy; semantic fidelity/voice/repair require evaluation and honest silent-mode expectations.

## Packages 3–9: concise execution contracts

Numbers are delivery packages, not the older rewrite tree's P0–P7 phases. Use the table above for order. Each package promotes only tested production behavior; later expansion never excuses a missing safety requirement in the first slice.

### 3 — A usable Full Correction journey

**Inputs:** accepted Package 2 capability results, selected-shell proof, [brief §§5–15,19–21](contracts/DECISION-BRIEF.md), [prompt/message contract](contracts/PROMPT-ENGINEERING-REVIEW.md), and selected reuse candidates. Start production in this workspace with only the needed core/server/native/host boundaries. Promote qualified pieces rather than copying the entire probe.

**Deliver:** the journey described above, minimal local-model selection/setup/loading/error/cancel controls, minimal isolated V2 settings storage, inline review/edit/copy/recovery and a correctly scoped final Replace. Use the qualified V1 Full Correction body under the V2 message/protection path; provisional candidates are not quality winners. Choose the frontend before substantial UI implementation. First slice need not expose every advanced setting or import a real owner profile.

**Exit:** real owned-backend correction through the shipping engine; eight-case [integration smoke](contracts/EVALUATION-PLAN.md); ordinary native/browser/Electron workflows in the accepted capability set; rerun/edited-proof identity, stale task/model/result refusal, complete-output admission and single replacement/recovery. Close mixed-DPI and relevant keyboard/IME/selection debt on this shell. A fixture stand-in or headless UI state test alone cannot accept the journey.

### 4 — Native coverage and lifecycle expansion

**Inputs:** accepted slice plus its recorded limitations. Retain [native contract §§6–11](contracts/DECISION-BRIEF.md) and correctness-cutover invariants in production after the execution-only P2 documents are archived.

**Deliver:** broaden clipboard representations/races, focus/input/permissions/provider cases, helper containment and conditional undo. Keep hotkey pump, serialized input, OLE STA and windowless UIA MTA ownership explicit. Any promoted desktop helper uses private bounded inherited transport, request/target validation, kill/restart deadlines and process-lifetime circuit breaking.

**Exit:** lost/recreated target, same-process different control/tab, repeated text/range, elevated/password/terminal/multiple-selection refusal, known-empty versus unsupported, same-text copy attribution, empty/rich/private/delayed clipboard, newer copy wins, hung broker/provider and parent/child crashes. Verify zero/partial/full input accounting, late consumption uncertainty, no replay and live verified-only undo. Use disposable fixtures and current binary identities. Ordinary-clipboard support must meet the required workflows; a refusal list alone does not establish product usability.

### 5 — Engine, protection, model and context expansion

**Inputs:** accepted product message path; [brief §§12–16 and clarifications](contracts/DECISION-BRIEF.md); prompt/message contract. Package 3 already enforces readiness, exact restoration and complete output.

**Deliver:** all transformation tasks through one protection/message/reconstruction path; separate chat answering without native edit authority. Notes from prose and editing existing notes are distinct routes. Protect exact original matched bytes, whole links/embeds, frontmatter/code/identifiers/tasks and XML syntax; no parse-reserialize or fuzzy marker repair. Use tested mechanical cleanup that cannot strip literal source content.

**Exit:** Missing/Unloaded/Loading/Ready/Error/Stopping, model switch/restart/cancel and stale results; owned process/health/model/template/tokenizer identity; rendered role/system behavior; partial/malformed SSE and every finish reason. Count actual templated tokens, derive per-slot capacity, reserve output/margin, sequentially chunk only on context overflow and retain separators. Indivisible/ambiguous/too-large/incomplete input yields honest refusal with no partial document commit. Qualify custom binaries/templates explicitly; no generic fallback or reasoning-as-correction. Test large text without conflating scalar, UTF-8 and UTF-16 limits.

### 6 — Product surfaces and storage

**Inputs:** stable task/transaction contracts, [brief §§3,17–22](contracts/DECISION-BRIEF.md), [migration/settings map](contracts/MIGRATION-MAP.md) before schema/UI design, and the chosen visual direction. Design importable storage now; Package 7 qualifies the importer.

**Deliver:** three strengths; Dictation Cleanup, Notes and Professional Tone templates; preserved custom content/My Style; General, Shortcuts, Writing, Models, Chat, About & Diagnostics. Retain editable per-binding action/task and rollback on conflicts, effective/inactive capability states, onboarding/download failures, model controls, all tray actions, history and diagnostics. Implement token-by-token red/green review with complete-result-only actions; stable change IDs and task reruns from captured original. Chat owns composer Enter and never auto-pastes; silent obeys the same gates and explains its limits.

**Exit:** advanced/everyday/novice/keyboard journeys, right-click/Shift+F10/edit/save/cancel/copy, scroll affordance/pointer routing, real IME/RTL/graphemes, large text and tray action results. Fresh profiles default history off; enabled history cap 200; delivery states truthful and history never edit authority. Disabling retains records visibly; explicit clear-history clears RAM undo too. Routine logs omit content/prompts/tokens/user paths/reversible content digests; 2 MiB rotation/three files; content diagnostics opt-in per session with local redacted preview/export. Test atomic/recoverable versioned writes, full disk/read-only/corrupt/future schema. Do not expose unsupported controls as effective.

### 7 — Read-only import and rollback

**Inputs:** stable schema and UI destinations from Package 6; [complete migration map](contracts/MIGRATION-MAP.md). Before implementing, compare relevant defaults/consumer keys against a read-only V1 source revision; historical counts are not a substitute for that check.

**Deliver:** explicit source-profile selection, preview/report, consented separate V2 import, idempotence and recoverable staging. Preserve custom prompts/strengths/templates/grammar/schema/My Style/protected terms, sampling precedence and distinct chat overrides. Identify built-ins by known exact body/version rather than display name. Preserve unknown/unsupported values privately and visibly; do not execute them. Model references are preserved, weights are not copied; history text is not copied when declined.

**Exit:** every source key mapped with per-value transforms/precedence, corrupt/interrupted/write-failure/future-schema cases, missing/custom model paths, repeated import and V1→V2→V1→V2 rehearsal. V1 source profiles remain hash-identical. V2 edits win later re-import unless explicitly replaced; imported history has legacy/unknown delivery and no undo authority. Store startup preference without transferring registration; visible hotkey conflicts, no killing V1. Test crafted profiles first; owner data requires the prescribed consent.

### 8 — Prompt/model qualification

**Inputs:** integration smoke passes on the same public Rust engine as the product; [evaluation plan](contracts/EVALUATION-PLAN.md) and versioned prompt candidates. Evaluator never gains native input authority. Isolated development Python tooling is allowed; acceptance still exercises the Rust engine.

**Deliver:** preregister/freeze the 48-case development screen, at most two finalists per task plus baseline, then minimum 60 new independent confirmation cases. Preserve exact bodies/wrappers/corpus/model/template/backend/settings hashes; separate prompt-only comparisons from full-stack comparisons. Cover task routes, already-good and repair-needed input, voice/facts/negation/instructions-as-data, Notes/XML/RTL and short/near-budget/overflow input. The candidate model matrix includes smallest supported, recommendation, distinct family and stronger feasible control, with explicit unsupported exclusions.

**Exit:** blind human pairs/ties and critical-case adjudication; report repair, unnecessary edits, fidelity, voice, protection, protocol, latency/resources with denominators and the prescribed uncertainty analysis. Automated judges may flag cases, never choose release. Repeats are stability checks, not independent samples. Inconclusive retains baseline; critical failure blocks the affected task/model/default. Prepare the blinded result set before requesting owner judgment. No prompt/model winner inferred from throughput, filenames or weight size. No semantic runtime guard is reintroduced.

### 9 — Installer, updater and release proposal

**Inputs:** all required Windows product/native/engine/migration/evaluation gates closed, with remaining unsupported capabilities explicit. [Brief §§17,23](contracts/DECISION-BRIEF.md) supplies deployment/update policy. Implement update architecture alongside the product surface as needed; qualify the final packaged behavior here.

**Deliver:** per-user Windows host/helpers without Python payload, versioned staging, clean install/update/rollback and a concrete cutover proposal. Preserve profiles/models. Acquire backend/model artifacts separately with explicit source/hash/license/provenance; existing paths are not trust evidence. Record dependency/license inventory and signing status honestly.

**Exit:** Windows 10/11 x64 desktop and clean-machine proof; installer/update interruption, permissions/disk space, downgrade/redirect/hash/HTTPS failures and malicious archive traversal/absolute paths/symlinks/bombs; bounded extraction and rollback. Verify the staged update before switching version directories. No pretend signing or qualification on an untested OS. Publishing/cutover/startup ownership changes are separately authorized after review; no automatic V1 removal.

Mac stays a later macOS 13+ Apple Silicon hardware release: preserve adapter boundaries now, then qualify AppKit/AX/event-tap permissions, login item, backend, signed/notarized DMG and native journeys on real hardware. Missing Mac evidence blocks Mac only. Intel Mac remains deferred.

## Shared runtime and release checks

Jobs freeze task/config/model revision. One active correction/proof and serialized commit/undo owner; repeated hotkeys show Busy. Discarding an unconsumed or failed proof is explicit. Following the owner's 2026-10-10 workflow feedback, verified Replace hides the window and a subsequent fresh F9 capture may supersede the verified proof; retain its recovery text until fresh capture succeeds. Replacement authority remains single-use, and refused/unverified delivery never gains automatic retry. Shared-model chat cancellation/scheduling must not silently terminate the user's chat. Shutdown unregisters hotkeys and closes/cancels/joins bounded workers/children.

The first release owns its loopback backend; no arbitrary external-server attachment, LAN binding or tool/agent execution. Authenticate supported endpoints with an ephemeral secret kept out of logs; handle auto-port conflict versus explicitly fixed port honestly. Keep valid custom executable paths subject to compatibility proof. Model ready precedes selection capture; loading never queues a stale target.

At most one classified transient inference retry may occur before any streamed output. A healthy-server request timeout is not automatically permission to kill it. The existing larger-output-budget completeness retry remains separately bounded by capacity; no partial native commit and no paste retry.

Development data is this root's .runtime unless explicitly selected. Production Windows data/install paths and Mac paths follow MIGRATION-MAP. No personal profile discovery/import as a side effect of tests. Headless tests never inject live input or modify an interactive clipboard.

Once production integration warrants it, required Rust gates are cargo fmt --all -- --check, cargo check --workspace --all-targets --locked, cargo test --workspace --locked, cargo clippy --workspace --all-targets --locked -- -D warnings, and cargo build --release --workspace --locked. Select actual platform packages/features deliberately; never use --all-features to enable desktop tests. If a web frontend is selected, add its actual locked dependency/type/build and behavioral checks at shell choice; do not invent commands for an unselected stack.

The final report links invariant/public-path tests; native/browser/Electron disposable workflows with exact document/clipboard outcomes; complete advanced/everyday/novice/keyboard journeys; model/template/evaluation; migration/unchanged V1 rollback; clean-machine/adversarial update evidence; artifact hashes/licenses/signing/unsupported capabilities. A limitation label cannot excuse a required ordinary automatic workflow. Package number is not percent complete.

## Reuse and production composition

Apply REUSE-STRATEGY and the [V1 reuse map](contracts/REUSE-MAP.md). Prefer suitable libraries for infrastructure; reuse reviewed implementation fragments when needed; own Stet-specific policy. Do not translate V1 managers line for line, transplant the whole probe, or rewrite a verified primitive for originality.

Begin only the needed production boundaries: pure core policy/protection/context/diff, owned backend service, native adapter/helper and host/UI composition. Existing named baseline crates are available boundaries, not a requirement to create empty crates. Pure core imports no UI/OS/network/process implementation. The host coordinates jobs and persistence; adapters own OS handles/threads; backend owns process/HTTP/SSE lifecycle. Server parameter values do not depend on the entire config schema. Tauri frontend transport, if chosen, replaces no native verification policy.

Promote proven probe pieces with caller-level tests and notice/provenance; keep fixture seeds, regression command branches and content-heavy evidence off shipping paths. Preserve probe history. Select exact compatible dependency versions/minimal features when adopting; no upgrade of V1 or baseline source snapshots. Initial substitutions should remove concrete owned code, with typed JSON/digest infrastructure evaluated before speculative stacks.

Separate model/task/config revisions are frozen per job. Late results cannot display or commit into a new job. One correction and one serialized commit/undo owner; no stale queue. Native COM ownership, helper containment and deadlines remain explicit regardless of the runtime/library used.

## Acceptance and execution discipline

Before each task state one observable outcome, exact files, relevant source/version, required tests/desktop proof and stop condition. Use one integrator; delegate only when current authorization permits independent work. Do not change shared manifests/locks while another writer is active. A cheaper worker may execute the bounded task; the lead owns contracts and risky native acceptance.

After three failed hypotheses, stop code changes and reassess evidence; continue read-only diagnosis and ask for context only if missing information blocks a useful next step. A known framework/provider example is a hypothesis input, not proof of the local cause. Do not patch thresholds/timeouts as guesses.

Run focused checks during implementation, then the required workspace checks at the integrated milestone. Tests should exercise public behavior and failure/interleaving boundaries; do not carry tautologies, source assertions, private-widget indexes or production test doubles. Repeat checks only for changed inputs, failures or unresolved concerns.

STATUS contains latest known observations and the next action; TODO tracks completion/debt; README is the startup procedure. Put detailed attempts in one dated report. Update only affected state, record supersession for changed decisions and retain historical source/binary identity. Tests passed on an earlier binary remain earlier evidence.

## Scope and owner control

[continuation rules](README.md#continue-implementation-across-gates) governs implementation continuation across passed gates. This planning revision is documentation/research work and does not start application packages or certify in-progress fixes. Implementation resumes the existing Package 2 work before expansion.

No final feature deletion, weaker native/structural outcome, unsupported-app success, speculative dependency stack, V1 mutation or new model winner is authorized. Preserve user-created data independently of staged UI breadth. Keep the native/browser/Electron ordinary workflow, keyboard/accessibility limits, migration, evaluation and release contracts honest. Publishing, cutover, system changes and deletion retain their separate authorization requirements.
