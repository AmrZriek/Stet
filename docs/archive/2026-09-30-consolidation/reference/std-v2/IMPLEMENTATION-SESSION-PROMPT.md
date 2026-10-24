# Stet V2: start implementation

Prepared 2026-09-26. This is the instruction to give a **new implementation session**. The session preparing this document only changed documentation. Planning is complete; application implementation had not started at this checkpoint. Inspect current files before assuming that is still true.

## Owner instruction for the new session

Take the engineering lead and implement the approved Stet V2 rewrite. Start work now; do not repeat the planning exercise or ask me to approve routine implementation choices. I authorize scoped V2 implementation, focused tests and builds, the documented disposable desktop probes, and bounded subagent delegation under [MODEL-ROUTING.md](MODEL-ROUTING.md). Make necessary engineering decisions on my behalf and record material decisions with their evidence.

Workspace: `D:\Projects\Software\Stet`. All rewrite work belongs under `std v2/`. Preserve existing unrelated changes. Keep V1, the original `crates/`, user profiles, and the independently evolving UI/logo assets intact. Publishing, deployment/cutover, destructive actions, and system/config changes outside the workspace retain their separate authorization requirements. Never permanently delete anything.

Start with the isolated UI/hotkey fixture proof described below. Continue to the next ordered package when its prerequisites pass. Do not stop after merely producing another plan or scaffolding. Do not skip empirical gates to create the appearance of progress. If blocked, record the exact blocker, continue genuinely independent authorized work where possible, and request only information or access that is actually missing.

## 1. Orient once, then implement

1. Read applicable `AGENTS.md` instructions. Check the working directory, current Git status and existing V2 files. Preserve others' work; do not reset, stage everything, or overwrite a partial implementation. Check `IMPLEMENTATION-STATUS.md` if it exists; it is created by the first coding session, not by planning.
2. Read [HANDOFF.md](HANDOFF.md), [DECISION-BRIEF.md](DECISION-BRIEF.md), [IMPLEMENTATION-PLAN.md](IMPLEMENTATION-PLAN.md), and [MODEL-ROUTING.md](MODEL-ROUTING.md). Read `../CONTEXT.md` and relevant portions of `../graphify-out/GRAPH_REPORT.md` as historical orientation. Use current source for factual checks.
3. Consult the relevant rows in [AUDIT-RESOLUTION.md](AUDIT-RESOLUTION.md), [REUSE-MAP.md](REUSE-MAP.md), and [MIGRATION-MAP.md](MIGRATION-MAP.md) before implementing their corresponding behavior. Read [PROMPT-ENGINEERING-REVIEW.md](PROMPT-ENGINEERING-REVIEW.md) and [EVALUATION-PLAN.md](EVALUATION-PLAN.md) before engine/prompt work. [EVIDENCE.md](EVIDENCE.md) distinguishes inspected facts from unrun gates. Do not load the entire historical rewrite archive or re-audit the whole repository.
4. Report the actual harness/model/tool availability briefly. Use callable models; no external account or model access is implied by a routing preference. Missing optional harnesses do not block coding.
5. Issue the first bounded task and implement it. Keep a single active work package. Independent worker assignments within that package may run concurrently under the routing rules.

Authority: current owner instructions and applicable safety rules come first. `DECISION-BRIEF.md` governs product and architecture; the current plan and companion maps operationalize it. This prompt governs starting/resuming implementation and delegation. `../rewrite/` and `ASTRA-SESSION-HANDOFF.md` are historical. Their planning-only instruction does not prohibit coding in this newly authorized session.

If live evidence contradicts a decision, pause the affected package, document source lines or a reproduction, and have the lead resolve it. The lead may amend technical implementation details and task file lists within the agreed product/safety scope. An empirical fallback already specified in the plan needs no new owner preference decision. Do not silently weaken an acceptance gate or change product scope.

## 2. First deliverable: P0 UI/hotkey proof

Implement `std v2/spikes/p0-ui-hotkey/` using the exact file allowlist, commands and acceptance criteria in [HANDOFF.md](HANDOFF.md). Those details are authoritative; avoid maintaining a second divergent list here. If a partial spike already exists, inspect and continue it.

- Try iced first. Pin a verified compatible toolchain and dependencies; retain the lockfile. Consider Slint only after a recorded iced criterion failure.
- Keep the spike standalone with its own `[workspace]`. Do not create the production crate skeleton yet.
- Use fixed original/corrected fixtures. Prove selectable inline word diff, change actions, editable popover, keyboard/context behavior, Unicode/graphemes and mixed Arabic/English, large text, DPI/multiple monitors, tray, and responsive hotkey handling.
- No system clipboard access, real selection capture, model invocation, or application config/user-data access. Spike Copy produces a visible in-memory payload.
- Do not terminate V1 for a hotkey conflict. Report it and use a documented temporary test binding.
- Run the prescribed formatting, compilation and fixture-state tests. Run the UI and record actual desktop observations where the environment permits. Do not call an unobserved desktop behavior passed.

The deliverable is working spike source plus its README and evidence: versions, commands/results, screenshots or observations, failed criteria and any remaining hardware limitations. Review the evidence before advancing. A successful compile alone does not pass P0.

## 3. Continue in this order

Use the full acceptance criteria and write boundaries in `IMPLEMENTATION-PLAN.md`:

| Package | Deliverable and dependency |
|---|---|
| 1 | UI/hotkey proof described above |
| 2 | Separate native probe on deliberately opened disposable documents, after UI proof review; test capture, clipboard, target identity, refusal and failure cases |
| 3 | Safe Full Correction vertical slice after both P0 proofs pass; introduce production crates only as needed |
| 4 | Complete native transaction integration with early failure-path tests; these contracts already exist in the vertical slice |
| 5 | Model lifecycle, owned backend, structural protection and context handling |
| 6 | Product UI, settings, shortcuts, templates, chat, history and storage |
| 7 | Read-only V1 import and rollback rehearsal in separate V2 storage |
| 8 | Frozen prompt/model evaluation with honest selection gates |
| 9 | Packaging, release evidence and a concrete cutover proposal; publishing/cutover is a later authorized action |

Windows ships first. Maintain the Mac adapter boundary from the outset; real macOS integration and release require later hardware evidence. Missing Mac hardware does not block the Windows work stream.

## 4. Contracts to keep visible while coding

- Independent Rust workspace with selective, reviewed reuse from the existing Rust files; no cross-workspace source/path dependencies. No shipped Python runtime. llama.cpp is an owned external C++ subprocess.
- Automatic capture/replacement is the normal workflow, bound to the verified original target/range. Ambiguous or unsupported selections fail safely. No app-name workaround branches.
- Enforce one commit attempt, honest verified/uncertain outcomes and no replay after uncertainty. Retry replacement means a fresh automatic capture of the reselected original that must match the saved original; Copy corrected text is explicit recovery.
- UI main-thread ownership, responsive hotkey pump, serialized input, STA clipboard ownership and isolated windowless MTA UIA broker follow the plan. Caller deadlines must cover blocked helpers.
- Three correction strengths and Dictation/Notes/Professional templates; preserve saved My Style/custom content. Do not invent a fourth strength.
- No semantic output guards. Structural/protocol integrity failures prevent commit. Protect exact source spans and reconstruct them without parse/reserialize; follow the complete Notes contract.
- Context chunking is overflow-only and sequential. Separate task bodies from the loaded GGUF chat template; do not invent a universal template. Qualify actual server/model behavior.
- Model readiness precedes capture. Loading asks for another invocation; do not queue a stale capture. History starts off and needs explicit consent; routine logs contain no user text.
- Resolved audit rows describe plans, not completed fixes. Candidate prompts are untested candidates, not winners. Preserve these distinctions in every progress report.

## 5. Validation, delegation and continuity

Use `MODEL-ROUTING.md` for who does each bounded task and why. The lead owns architecture, contracts, integration and acceptance. A worker's report is input to review, not proof that a gate passed. Use focused tests during development and the prescribed workspace gates when integration warrants them. Keep real desktop probes separate from ordinary headless tests.

For a failure: explain what the error means, verify a concrete hypothesis, make the smallest justified change, and rerun the relevant check. After three hypotheses fail verification, stop that investigation and request the missing evidence under the owner's rule. Do not loosen thresholds, swallow errors, or change flags speculatively.

Create and maintain `std v2/IMPLEMENTATION-STATUS.md` as the implementation checkpoint. This file and necessary evidence-based updates to the V2 planning documents are an explicit documentation addition to each task's source allowlist. Record:

- Current package/task, model assignments and exact file ownership.
- Decisions made, changed files, commands and actual results.
- Acceptance gates as passed, failed, or unrun, each with evidence paths.
- Existing unrelated changes and any interrupted worker work that must be preserved.
- Exact next action, blockers, and any owner input that is truly required.

Update the checkpoint at package boundaries and before handing off or ending a session. Keep reports concise and link evidence. If a session ends mid-package, leave a resumable task, not a claim that the rewrite is done. A new session should verify the checkpoint against current files and continue from the first incomplete gate.

**Begin now with orientation and the P0 UI/hotkey implementation.**
