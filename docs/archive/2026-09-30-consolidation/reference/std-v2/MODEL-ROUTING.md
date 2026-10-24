# Stet V2 model and subagent routing

Updated 2026-09-26. Restores the cost-aware delegation table previously embedded in `HANDOFF.md`, with explicit implementation assignments and fallbacks. These are project routing decisions, not benchmark results or promises of account access. Product authority remains [DECISION-BRIEF.md](DECISION-BRIEF.md).

## Default team

**GPT-6 Sol is the preferred implementation lead.** It owns architecture, task boundaries, integration, native safety contracts and the final engineering assessment. Begin with the lead working directly. Delegate only when a bounded task can be completed independently and its handback saves work.

Prefer one worker at a time; allow at most two concurrent workers with disjoint ownership, subject to the harness's lower limit. This is a project concurrency policy, not a claim about service limits. Keep one active work package. No nested delegation without a specific lead assignment. Run milestone review against a stable patch after its writer has finished.

If the new session already runs on Astra or another suitable model, it can act as lead; do not stall to change the parent model or pretend it switched. Report the actual model. A missing preferred model means use the fallback and retain the acceptance gate.

## Assignment table: when and why

| Preferred model / harness | Assign it | Why this project uses it | Boundary and fallback |
|---|---|---|---|
| **Codex GPT-6 Sol** (`gpt-6-sol`) | Lead; multi-file Rust implementation; state machines; integration; native transaction and backend ownership | Keeps consequential implementation decisions and their verification with one accountable lead | Default route. If unavailable, the current capable lead performs the work and records the substitution |
| **Codex GPT-6 Luna** (`gpt-6-luna`) | Targeted inventory/source tracing, fixture construction from a frozen specification, mechanical migrations within V2, small pure helpers, documentation updates, simulated persona walkthroughs | These tasks have clear inputs and cheaply reviewable outputs | No independent architecture, native input/clipboard design, model winner selection or release sign-off. Sol reviews all patches; Sol can do the task directly |
| **Codex GPT-6 Astra** (`gpt-6-astra`) | A precise unresolved architecture/native safety question; independent review of a completed consequential milestone; prompt-finalist reasoning after evaluation evidence exists | Reserve an additional reasoning pass for decisions whose failure would invalidate substantial work or affect user data | Supply a narrow question, stable patch and evidence. No recurring full-repository audit or automatic review of every trivial patch. Sol performs a separate review pass if unavailable; record that independent-model review is outstanding |
| **Antigravity, Gemini 3.8 Flash** (earlier owner-named route; availability unverified) | A fully specified UI component or small implementation task with fixed interfaces | Preserves the earlier optional UI delegation route when that harness is already available | No long-horizon architecture or native safety ownership. Verify the actual available model identifier first; otherwise use Sol, or Luna for a mechanical task |
| **Cline, DeepSeek V4.1 or GLM 5.3 Flash** (earlier owner-named routes; availability unverified) | Bounded independent implementation or review with explicit files and acceptance checks | Allows work to use an existing optional harness without making it a dependency of the rewrite | Access/quota continuity is unverified. Require incremental handback; Sol reviews changes. Fall back to Sol/Luna by task complexity |
| **OpenCode, Mimo v2.6** (earlier owner-named route; availability unverified) | A noncritical independent task where delayed handback will not block the lead | Preserves the earlier optional asynchronous route | Verify model/tool access and observed latency. Do not put it on the critical path without evidence. Fall back to Sol/Luna |

External names are historical project preferences, not a statement that these are current provider catalogs, free subscriptions, or connected tools. Do not install a harness, edit personal configuration, purchase access, or send messages to other people to realize this table. When no callable integration exists, keep the task local; prepare a portable task brief only if a later handoff is useful.

## Reasoning settings and actual tool mechanics

For supported explicit settings, start Sol at `medium`, Luna at `high`, and Astra at `low`; raise Sol/Astra to `high` for a defined difficult contract or review question. These starting points follow the official [Codex subagent guidance](https://learn.chatgpt.com/docs/agent-configuration/subagents), checked 2026-09-26. The phase assignments and concurrency cap in this document are project policy.

Specify model and effort together when the current tool permits them. Otherwise record inherited settings. Model inheritance, custom agent configuration and spawn options can interact; use the actual session tool schema and report the settings used. Do not change global configuration to force routing. Pass bounded task context when an explicit model override requires it. Never claim a different model reviewed a patch unless that model actually ran the review.

## Routing by implementation phase

| Phase | Writer / owner | Useful bounded delegation | Review / promotion gate |
|---|---|---|---|
| P0 UI/hotkey | Sol lead | Luna fixture/state cases, or optional Gemini UI component after interfaces are fixed | Lead observes the full P0 matrix; Astra only for a consequential unresolved framework decision |
| P0 native and safe vertical slice | Sol lead | Luna read-only source/API inventory and pure fixtures | Targeted Astra review of target binding, clipboard preservation, thread/process ownership, at-most-once delivery and uncertainty; actual disposable desktop evidence still required |
| Engine/backend/protection | Sol lead | Luna exact structural fixtures and straightforward serialization helpers | Lead integration checks; Astra review when template/protection/process contracts change materially |
| Product UI/settings | Sol lead integrates | Optional Gemini component; Luna mechanical controls after schema and behavior are frozen | Lead functional walkthrough, keyboard/accessibility basics and effective-state checks |
| Migration/rollback | Sol lead | Luna exhaustive fixture/map coverage from approved schema | Lead proves V1 unchanged and custom data retained; targeted independent review before migration acceptance |
| Prompt/model evaluation | Sol owns harness and frozen experiment | Luna corpus bookkeeping, result collation and blind case preparation | Human judgments and prescribed evidence determine winners; Astra may review finalist reasoning, never replace the evaluation |
| Packaging/release proposal | Sol lead | Luna manifest/license inventory or a bounded independent artifact review | Targeted Astra review of updater/archive/process risks plus actual install/rollback evidence; owner separately authorizes release/cutover |

Do not parallelize dependent work merely to occupy workers. For example, freeze a state interface before assigning its fixture worker. Two writers must never own the same file concurrently. In a shared workspace, account for every worker edit before running integration commands or reporting results. Read-only review should identify the exact stable revision or file snapshot reviewed.

Independent review is especially valuable at native safety, migration and release milestones. If the preferred reviewer is unavailable, continue implementation with an explicit lead review and mark the missing independent review in the checkpoint. Arrange an available different-model review before the release proposal; do not describe a same-model pass as independent-model evidence.

## Required task brief

Use this template for every worker. Keep it small enough that the worker can finish without rediscovering the project.

```text
Task and purpose:
Model/harness and effort actually requested:
Read first: specific decision sections, source paths and interfaces.
Inputs and assumptions already decided:
Exact files the worker may edit (or read-only):
Required output / acceptance criteria:
Checks to run, including whether desktop interaction is allowed:
Dependencies / files owned by other agents:
Expected duration and next check-in:
Stop conditions: missing input, scope conflict, failed hypothesis limit,
                unavailable tools, or evidence contradicting a contract.
Handback: changed files, concise findings with source lines, exact checks
          and results, remaining risks and next action. No raw transcript.
No nested delegation, unrelated edits, permanent deletion, or silent
acceptance-gate changes. Ask the lead to resolve contract conflicts.
```

Choose a small task, typically with a 15-30 minute expected handback; this is a coordination estimate, not a correctness deadline. If progress stalls, obtain a checkpoint and reduce/reassign the scope. Stop a worker before transferring its write ownership. Preserve its partial work for inspection. Do not repeatedly restart the same failed hypothesis or relax a safety criterion to fit a time estimate.

## Lead acceptance checklist

1. Inspect the patch and confirm file ownership, scope and decision compliance.
2. Examine exact commands/results; distinguish automated tests, desktop observations and unrun checks.
3. Run the necessary integration/regression checks. Worker confidence and simulated persona walks do not establish real desktop behavior.
4. Resolve concrete findings before marking a gate passed; record limitations honestly.
5. Update `IMPLEMENTATION-STATUS.md` with task, model, evidence and next action. Keep the authority documents aligned with any recorded decision amendment.
