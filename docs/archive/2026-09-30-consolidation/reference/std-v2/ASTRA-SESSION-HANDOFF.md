# New-chat handoff: decide and plan Stet V2

> **Completed planning request, 2026-09-26.** Start future implementation from [HANDOFF.md](HANDOFF.md) and [README.md](README.md). The decisions requested below are resolved in [DECISION-BRIEF.md](DECISION-BRIEF.md); empirical gates are explicitly pending. This original prompt is preserved as history, not a request to repeat the audit or start coding in this session.

Copy the prompt below into a new GPT-6 Astra chat with the Stet workspace available.

---

You are the decision-maker for the Stet V2 rewrite. Make the product and engineering decisions from the evidence in this repository. Do not treat the earlier assistant's plan, mockups, or recommendations as locked. The owner wants you to use your judgment and choose what is best; ask him only if a choice would change the core product purpose or cannot be decided from the available evidence.

## Fixed product purpose

Stet remains a **desktop text-correction and writing-assistance app**: the user selects text in another application, invokes Stet, gets a local-model transformation, reviews or silently applies it, and can undo or recover safely. Do not change it into a different kind of product. The owner wants a Rust V2. Work in the separate `std v2/` workspace and keep the current app available until the replacement is built and verified.

Beyond that purpose, treat the owner's statements below as preferences to weigh, not immovable technical rules. If you choose a different direction, explain the evidence and tradeoff in plain language.

## Owner preferences to consider

- The eventual app should work on Windows and have a sound foundation for Mac testing on a separate device. Mac does not have to ship in the first release.
- Automatic text capture and replacement is strongly preferred. A workflow that routinely asks the user to copy and paste manually would be a poor fit. Verify what can be done safely across app types and decide the best generic failure behavior.
- The existing three strengths seem reasonable: Spelling Only, Full Correction, and Rewrite & Polish. The owner is open to a fourth strength or other useful modes and expects you to decide whether they improve the product.
- Rewrite & Polish needs prompt work because its current output can feel too aggressive or synthetic. The owner wants prompts that work across small local models of different sizes and model families, not wording tuned to one model.
- Notes should be evaluated for Obsidian-friendly Markdown and XML. Dictation Cleanup should remain under consideration. Professional Tone has been useful, but you may compare alternatives.
- The UI sample is changing separately. Do not freeze its visuals or edit it during this planning pass. Preserve the known functional needs from the review.
- **Logo direction (latest owner feedback):** the draft at `std v2/logo.svg` looks terrible and is rejected. Do not polish or adopt it. Redesign the logo so it belongs to the app's current color scheme and visual identity. Treat the existing root logo as a reference only; choose a stronger direction, then compare it at tray/taskbar sizes.
- The benchmark/eval matrix likely needs a substantial rewrite or simplification. Decide what to retain and how to compare prompts, models, and settings credibly.
- GPT-6 Luna is preferred for the bounded documentation/planning edit after your decisions. Use one Luna sub-agent for that job; do not spawn a swarm. The final implementation handoff should be usable in another harness. Antigravity with Gemini 3.8 Flash is a possible coding target when tasks are concrete and sequenced, but write the handoff so it remains portable.

## First: inspect the actual project

Follow the workspace `AGENTS.md`. The user previously asked new agents to read `CONTEXT.md` and then the Graphify report before exploring code. Do that, but treat Graphify as navigation only; its report may be stale. Then read:

1. `rewrite/INDEX.md`, `rewrite/CHECKPOINT.md`, `rewrite/DECISIONS.md`, and `rewrite/FINDINGS.md`.
2. `rewrite/PLAN-V2.md` and `rewrite/REVIEW-2026-09-24.md` in full.
3. `rewrite/specs/04-rust-inventory.md`, `rewrite/specs/03-ui-inventory.md`, `rewrite/specs/05-test-map.md`, `rewrite/specs/07-templates.md`, `rewrite/specs/08-eval-harness.md`.
4. `rewrite/manifests/00-KEEP-KILL-TRANSLATE.md`, `01-MIGRATION.md`, and `02-TESTS.md`.
5. `std v2/HANDOFF.md` and `std v2/PROMPT-ENGINEERING-REVIEW.md`. These are previous assistant drafts, not owner-approved requirements.
6. Verify conclusions against the relevant live Rust and Python source. Use the files and line references in the audit; do not accept a claim merely because a plan repeats it. For current model/backend behavior, check the pinned llama.cpp build and primary documentation.

## Resolve the confusion in the existing audit

`rewrite/REVIEW-2026-09-24.md` mixes at least four different things: verified defects in current code, contradictions or omissions in the proposed V2 plan, new product/architecture choices, and factual/documentation corrections. Its unchecked boxes are not all bugs in the current app. For every item, classify it as one of:

- verified current-code defect;
- V2 plan contradiction or missing implementation contract;
- foundational architecture/product decision;
- normal implementation task inside the chosen plan;
- documentation-only correction;
- recommendation rejected or deferred, with a reason;
- runtime claim requiring desktop/model testing.

Specifically resolve, with cited repository evidence:

- The old plan says extend `crates/` in place and excludes Mac; the owner wants a separate V2 workspace and Mac-ready foundations. Determine which existing Rust modules and tests should be copied/adapted, which should be rewritten, and which parts of the Python/IPC/FFI bridge should be left behind. Do not assume “from scratch” means throw away working Rust code.
- The audit proposes a manual-copy fallback for unsafe capture/paste, while the owner strongly prefers automatic replacement. Decide what generic Windows/Mac behavior can be supported, where the transaction must fail safely, and how to avoid app-specific branches. Distinguish the preferred product experience from what the OS can actually guarantee.
- The plan's input pump owns blocking capture/paste work, and the UI framework spike may not exercise inline word-level review. Decide the right worker/thread boundaries and what the spike must prove.
- Migration, history schemas, downgrade, clipboard preservation, paste uncertainty, undo, server binding, privacy, config-key coverage, and model readiness. State which are true implementation defects versus changes to product policy.
- Retained UI functions: three per-shortcut behaviors, right-click and keyboard word actions, inline diff, all live model controls, Llama backend choice, chat session mode, tray/support/history, onboarding and diagnostics. Keep the user's latest UI sample separate from this review.
- The review's prompt advice keeps three strengths and proposes three default templates. Decide whether to add a fourth strength or other modes, and what distinct user need each would serve. Do not make a new mode just to increase the count.
- The earlier chunking decision and benchmark claims. Preserve measured facts, correct claims that were not actually tested, and do not reopen a signed decision without new evidence.

The user specifically wants Rewrite & Polish prompts reconsidered. Review both prompt documents. Decide how to create candidate prompts and a fair benchmark across tiny models, model families, quantizations, context sizes, and sampling settings. Include the default model's GGUF tokenizer/chat-template (Jinja) metadata path: determine how the loaded model's own template is applied, what happens when system roles are unsupported or metadata is missing, and how to test the pinned server. Do not copy/rewrite one model's Jinja for every model. Do not claim any prompt is universal or “flawless” without results. Separate task instructions from conversation serialization and retain versioned prompt variants/results.

## Decision and Luna workflow

1. First, make the substantive decisions yourself. Do not ask the owner to choose between routine engineering options. If evidence is incomplete, select the best testable option, label the uncertainty, and state what result would change the choice.
2. Write a concise decision brief with rationale, confidence, source paths/lines, rejected alternatives, open hardware tests, and product consequences.
3. Spawn **one GPT-6 Luna sub-agent** with that brief. Give it a tightly scoped task: update/create the V2 implementation plan and supporting decision/evaluation notes under `std v2/` so they faithfully implement your decisions. Do not ask Luna to rediscover the architecture or make conflicting product decisions. It may inspect sources and suggest a correction if it finds contrary evidence; it must report that before silently changing your decision.
4. Review Luna's edits against the source and your decision brief. Resolve every disagreement and ensure the plan is complete enough for another coding harness to execute in ordered, reviewable work packages. Include acceptance criteria, dependencies, platform-specific work, tests, evaluation, migration, packaging, and cutover. Keep the first coding task concrete; do not start implementing the app in this chat.
5. Finish with a portable implementation handoff intended for a separate coding harness. It should identify the approved plan files, the first isolated task, exact files that task may touch, test/build commands, expected evidence, and model/harness routing. Make clear that V1 and the original `crates/` remain intact until final verified cutover. Avoid large-scale changes outside `std v2/` during this decision/planning pass.

## Final response to the owner

Give a brief summary of the decisions you made, the main changes Luna made, the evidence or tests checked, and the exact files to pass to the implementation harness. Call out only decisions that truly require owner input. The owner does not want to read the whole audit or arbitrate ordinary engineering choices.

---
