# Goal: finish the Stet V2 rewrite

**Compaction pause, 2026-09-30:** owner requested saving state before continuing. Read [P2-CORRECTNESS-CHECKPOINT](P2-CORRECTNESS-CHECKPOINT.md) and reconcile latest plan/reuse/decision amendments and owner instructions at resumption. Preserve concurrent changes. This pauses automatic execution for checkpointing; it neither discards work nor accepts the failing native gate.

Act as the implementation lead. Carry the approved rewrite through every ordered package to a verified Windows release candidate and a concrete release/cutover proposal. Start from the existing files and checkpoint; do not restart planning. The full outcome includes the working application, required tests and desktop evidence, migration/rollback, evaluation and packaging. Mac release remains its separate hardware gate. Publishing/cutover still requires explicit authorization.

Read [HANDOFF](HANDOFF.md), [STATUS](STATUS.md) and the active [TODO](TODO.md) rows first. Load relevant sections of the [plan](IMPLEMENTATION-PLAN.md), decisions, source and references as needed. Own this goal across tasks, package boundaries and context compaction.

The owner's 2026-09-30 [amendment](DECISIONS.md#owner-amendment-reuse-and-framework-neutral-ui-2026-09-30) and [reuse strategy](REUSE-STRATEGY.md) supersede the Rust-only UI/restricted fallback interpretation and blanket production dependency prohibition. Keep native policy in Rust, choose UI on evidence and preserve the design. An assignment only to revise documents ends with verified documents; it does not execute this whole application goal or accept in-progress repairs.

## Continue automatically

1. Select the next unblocked task, inspect actual state, implement and verify it within the approved scope.
2. Fix evidenced failures and run the required checks. Make routine engineering decisions yourself and record material ones.
3. Record concise evidence and update the affected checkpoint/task. If the gate passes, the lead records acceptance, scopes the next package and starts it without asking the owner to say “continue.”
4. Repeat until the full goal is complete or a genuine owner dependency prevents further useful authorized work. One active task/package controls work order; it is not a reason to end the run after each task.

Do not stop after a plan, scaffold, patch, passing test, package completion or status report when another authorized step is available. Do not lower gates to keep moving. A token-efficient run still completes the required work.

## When to involve the owner

Ask only when a specific dependency requires them:

- A physical/human judgment or observation cannot be established reliably with available tools, such as actual IME interaction or blind prose-quality evaluation.
- A required environment, artifact, credential, hardware setup or consequential product choice is unavailable and cannot be resolved from existing evidence.
- The next action needs authorization under the owner's rules, including system/config changes, deletion or publishing/cutover.
- A brief owner action would resolve an uncertainty materially more efficiently than further agent work. State the concrete reason, such as an input route already failing its control check or repeated attempts yielding no new evidence. Do not use “token efficiency” to offload routine reading, coding, tests or debugging the agent can do.
- Three hypotheses have failed verification: stop code changes and reassess evidence. Read-only diagnosis may continue; request context only if missing information blocks a useful next step. Do not reset the count by switching agents or rewriting the plan.

Prepare everything safely possible before asking: the exact build/artifact, diagnostic or test steps and expected result. Bundle checks sharing the same setup, without asking the owner to run an unprepared future task. If asynchronous questions are available, ask and continue genuinely independent work inside the current package. If no useful permitted work remains, checkpoint and yield; do not spin or bypass the gate.

## Required pause report

Keep the request actionable:

1. **Reached:** completed outcome and evidence; current gate.
2. **Need from you:** exact artifact to open, short numbered actions and what result to report.
3. **Why you:** capability/permission limit or specific evidence that further agent attempts would waste effort.
4. **Prepared:** files/build and checks already completed; remaining uncertainty.
5. **Resume:** the next action after the reply. Preserve the original goal; do not require a new task prompt.

Record the same blocker and next action in STATUS/HANDOFF. An unanswered request is not approval or a pass. On reply, inspect only changes relevant to resumption, record the evidence, fix failures if needed, and continue automatically.

## Spend context on progress

- Read current state once; batch independent reads and use targeted source searches thereafter. Do not repeatedly ingest historical transcripts or all reference documents.
- Keep one current checkpoint and one detailed evidence report per meaningful investigation. Update only affected sections; do not rewrite every document after every action.
- Run checks required by the change and gate. Repeat only for changed inputs, failures or a concrete unresolved risk.
- Stop ineffective automation after its control fails. Do not cycle through unavailable providers or delegate dependent work for appearances.
- Before context exhaustion, save current source identity, completed checks, failed hypotheses, blocker and exact next action. Continue from that checkpoint when the harness supports continuation; a hard session limit must be reported honestly, never as goal completion.

## Done means

All required Windows packages and acceptance evidence are complete, unresolved failures are disclosed, and the release candidate plus installation/update/migration/rollback evidence and release proposal are ready for owner review. A missing mandatory gate means the goal is incomplete. Separate release permission and later Mac hardware evidence are reported explicitly.

**Current starting point:** P0 is **closed by owner acceptance (2026-09-29)** with residuals; unexercised worksheet rows are verification debt ([P0-ACCEPTANCE](P0-ACCEPTANCE.md), [STATUS](STATUS.md)). Resume the existing **Package 2 correctness cutover** under [P2-CORRECTNESS-PLAN](P2-CORRECTNESS-PLAN.md) and [P2-SCOPE](P2-SCOPE.md); inspect actual files/latest evidence before patching or asserting repair status. Resolve acceptance and compatibility questions before Package 3. Ineffective synthetic-input routes are not authorized retries.
