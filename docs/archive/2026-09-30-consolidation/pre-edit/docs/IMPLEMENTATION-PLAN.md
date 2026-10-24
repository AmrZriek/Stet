# Implementation plan

Revised 2026-09-30 under the owner's request to repair the rewrite documents and favor established components. [DECISIONS](DECISIONS.md) records the amendments; [REUSE-STRATEGY](REUSE-STRATEGY.md) supplies the component shortlist and adoption process. The [baseline plan](reference/std-v2/IMPLEMENTATION-PLAN.md) remains the detailed contract except where these dated amendments explicitly supersede it.

## Outcome and current state

Deliver a maintainable Windows-first Stet with an owned local correction backend, selectable inline review or the approved silent mode, and one safely authorized replacement or explicit recovery. Rust owns native integration and application policy. UI language/framework is an engineering choice. Preserve V1 and user data; Mac release remains a later hardware gate.

Package 1 was closed by owner acceptance on 2026-09-29, with unexercised checks and a reopened mixed-DPI defect. Package 2 is active and unaccepted. Its 2026-09-30 correctness repairs are in progress according to the owner; inspect the active files and newest evidence before asserting their state. Historical B1/B2 and matrix results do not accept a newer binary. Packages 3–9 have not started. [STATUS](STATUS.md) owns evidence; this plan does not repeat live test counts.

**Owner compaction pause:** [P2-CORRECTNESS-CHECKPOINT](P2-CORRECTNESS-CHECKPOINT.md) records the implemented repair and latest failed gate. On resumption reconcile this revised plan, REUSE-STRATEGY, DECISIONS and latest owner instructions before choosing the next applicable failure. Preserve the current patch; this checkpoint is not acceptance or permission to start later packages.

The first useful internal milestone is Package 3's Full Correction journey. Complete safety for that supported journey now; expand feature breadth in later packages. No approved final feature, migration value or release gate is removed by staging the internal milestone.

## Immediate work: Package 2 correctness cutover

1. Resume [P2-CORRECTNESS-PLAN](P2-CORRECTNESS-PLAN.md) within [P2-SCOPE](P2-SCOPE.md). Reconcile the five dated review findings against actual source and caller-level evidence. Do not restart a repair already implemented, or call code presence verification.
2. Finish delayed-provider isolation, prepared allocation/recovery, unique clipboard ownership, actual range/document evidence and final validation/admission. Preserve at-most-once input, uncertainty, newer-copy-wins restoration and no replay.
3. Run the required locked checks and checked-in isolated regressions against identified source/binaries. Physical/owner-app tests remain explicit and separate. Do not use an interactive clipboard in a headless fallback or touch owner documents.
4. Inspect current process, focus and clipboard state before manual tests. Historical prepared fixtures/listeners are not current facts. Bundle owner checks that share setup; stop an automation route when its visible control fails.
5. Resolve remaining B3–B8/A9 evidence and recheck affected earlier successful workflows on the repaired binary. Record pass/fail/unverified per row. Retain historical owner acceptance and explain remaining verification debt.
6. Record the native/browser/Electron capability and ordinary-clipboard limitations described in REUSE-STRATEGY. Full-document proof, clipboard fallback and private-format refusal must form a coherent supported path. A prepared plain-text clipboard success is not ordinary-format compatibility. If the normal required workflows cannot pass, produce a concrete contract/capability proposal; do not relax safety or promote unsupported behavior.
7. Only identified regression and desktop evidence plus an explicit lead acceptance closes Package 2. A document revision, growing suite or successful component example does not close it.

The active repair retains its pinned dependency graph while the current writer/integrator works. The blanket prohibition on libraries does not extend to production. A useful probe substitution needs a separate bounded task after the repair is stable, explicit manifest/lock scope and affected regression requalification. Routine justified dependency adoption is authorized engineering, not another owner-permission loop.

## Package 3 shell decision and first real journey

The mixed-DPI drag/jump defect remains open and must be resolved on the selected V2 shell before Package 3 review-UI acceptance. Package 1 stays historically closed; do not silently reopen all of its work.

Iced is the existing candidate. Preserve its fixture and findings. Assess its remaining requirements; if a failed criterion persists or a narrower alternative demonstrably reduces implementation/maintenance cost, run a focused Tauri/web or Slint proof. This supersedes the old Iced/Slint-only rule. The owner has no language preference; choose on evidence without asking them to pick a programming language.

Use the located [Proof Workbench](reference/rewrite/design/ui-draft-proof-workbench.html) as the visual direction. Keep the approved interaction contracts where the draft differs; no redesign is part of this revision. Framework proof must exercise selectable colored inline changes, change actions, keyboard focus, real IME/RTL/graphemes, representative large text and the previously failed mixed-DPI behavior. Carry forward unexercised P0 checks explicitly; do not claim an HTML mockup proves desktop behavior. No required broad ecosystem bake-off, guessed performance threshold or endless DPI patching.

Assemble one Full Correction path:
model ready → fresh target/selection capture → exact span protection → task messages → owned backend → complete output/reconstruction → review → final target validation → one replacement attempt → observed delivery and separate clipboard settlement.

Missing/loading/incompatible model, cancellation, stale jobs, structural/protocol failure, target mismatch, clipboard refusal and uncertain delivery need usable outcomes in this slice. Stream display only; disable mutation/acceptance until a complete eligible correction exists. UI and chat never acquire native replacement authority from displayed text.

## Delivery packages

| Package | Deliverable | Exit evidence |
|---|---|---|
| 1 — historically accepted | Isolated UI/hotkey proof | Preserve acceptance and residuals; debt lands at the relevant product surface |
| 2 — active | Native correctness and compatibility probe | Current repaired binary, isolated regressions, required desktop rows and honest limitations |
| 3 | Safe Full Correction journey | Qualified shell; capture/protection/backend/review/one replacement; readiness, cancellation, failure/recovery; early engine smoke |
| 4 | Expand native coverage | Adversarial focus, process lifetime, formats/races, permissions and provider behavior without weakening Package 3 |
| 5 | Expand engine/protection/context coverage | Lifecycle, tasks, exact reconstruction, template/tokenizer, overflow and stream completeness |
| 6 | Product UI and storage | All approved strengths/templates/settings/chat/tray/history, streamed red/green review and effective/capability states |
| 7 | Read-only V1 import and rollback | Exhaustive value mapping, custom content, history choice, interruption/idempotence and unchanged V1 |
| 8 | Frozen prompt/model qualification | Prescribed development and held-out evidence; no invented winner or model self-judge release |
| 9 | Packaging and release proposal | Install/update/rollback, provenance, Windows support and complete release gates; separate publishing/cutover authorization |

Package order remains. Packages 4/5 broaden a safe slice; they are not permission to postpone its safety. The original per-package feature/migration/release contracts still apply. No estimate of percent complete follows from package number.

Run the prescribed eight-case engine integration smoke as soon as the actual product message path exists, before building every product surface or tuning prompts. Test real backend/template/output/protection behavior; retain archived prompt bodies as baselines. Broader comparative evaluation remains Package 8. Structural integrity is runtime policy; semantic fidelity/voice/repair require evaluation and honest silent-mode expectations.

## Reuse and production composition

Apply REUSE-STRATEGY and the [V1 reuse map](reference/std-v2/REUSE-MAP.md). Prefer suitable libraries for infrastructure; reuse reviewed implementation fragments when needed; own Stet-specific policy. Do not translate V1 managers line for line, transplant the whole probe, or rewrite a verified primitive for originality.

Begin only the needed production boundaries: pure core policy/protection/context/diff, owned backend service, native adapter/helper and host/UI composition. Existing named baseline crates are available boundaries, not a requirement to create empty crates. Pure core imports no UI/OS/network/process implementation. The host coordinates jobs and persistence; adapters own OS handles/threads; backend owns process/HTTP/SSE lifecycle. Server parameter values do not depend on the entire config schema. Tauri frontend transport, if chosen, replaces no native verification policy.

Promote proven probe pieces with caller-level tests and notice/provenance; keep fixture seeds, regression command branches and content-heavy evidence off shipping paths. Preserve probe history. Select exact compatible dependency versions/minimal features when adopting; no upgrade of V1 or baseline source snapshots. Initial substitutions should remove concrete owned code, with typed JSON/digest infrastructure evaluated before speculative stacks.

Separate model/task/config revisions are frozen per job. Late results cannot display or commit into a new job. One correction and one serialized commit/undo owner; no stale queue. Native COM ownership, helper containment and deadlines remain explicit regardless of the runtime/library used.

## Acceptance and execution discipline

Before each task state one observable outcome, exact files, relevant source/version, required tests/desktop proof and stop condition. Use one integrator; delegate only when current authorization permits independent work. Do not change shared manifests/locks while another writer is active. A cheaper worker may execute the bounded task; the lead owns contracts and risky native acceptance.

After three failed hypotheses, stop code changes and reassess evidence; continue read-only diagnosis and ask for context only if missing information blocks a useful next step. A known framework/provider example is a hypothesis input, not proof of the local cause. Do not patch thresholds/timeouts as guesses.

Run focused checks during implementation, then the required workspace checks at the integrated milestone. Tests should exercise public behavior and failure/interleaving boundaries; do not carry tautologies, source assertions, private-widget indexes or production test doubles. Repeat checks only for changed inputs, failures or unresolved concerns.

STATUS contains current observations; TODO tracks actual completion/debt; HANDOFF points to one next action. Put detailed attempts in one dated report. Update only affected state, record supersession for changed decisions and retain historical source/binary identity. Tests passed on an earlier binary remain earlier evidence.

## Scope and owner control

[GOAL](GOAL.md) governs implementation continuation across passed gates. This planning revision is documentation/research work and does not start application packages or certify in-progress fixes. Implementation resumes the existing Package 2 work before expansion.

No final feature deletion, weaker native/structural outcome, unsupported-app success, speculative dependency stack, V1 mutation or new model winner is authorized. Preserve user-created data independently of staged UI breadth. Keep the native/browser/Electron ordinary workflow, keyboard/accessibility limits, migration, evaluation and release contracts honest. Publishing, cutover, system changes and deletion retain their separate authorization requirements.

