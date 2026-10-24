# Stet V2

Give the receiving agent [docs/GOAL.md](docs/GOAL.md). It assigns the complete rewrite and defines when to continue autonomously or request a prepared owner check. [docs/HANDOFF.md](docs/HANDOFF.md) supplies the current starting point.

This repository contains the isolated P0 Rust UI/hotkey fixture and the in-flight Package 2 native probe, not a production V2 application. P0 was closed by owner acceptance on 2026-09-29. Packages 3–9 have not started. The [2026-09-30 cautious code review](docs/STATUS.md#cautious-code-review-2026-09-30) records current verification and remaining native correctness blockers; it does not accept any new live-clipboard package.

- [Owner review](docs/PROJECT-REVIEW.md): assessment, risks and changes to execution.
- [Current status](docs/STATUS.md): facts and evidence.
- [Implementation plan](docs/IMPLEMENTATION-PLAN.md): milestones and gates.
- [Reuse strategy](docs/REUSE-STRATEGY.md): established components, research/adoption workflow and framework-neutral UI.
- [HTML design](docs/reference/rewrite/design/ui-draft-proof-workbench.html): located Proof Workbench visual direction.
- [Documentation map](docs/README.md): authority, references and transfer limitations.

The approved requirements and historical rewrite documents are included under `docs/reference/`. V1 source, personal profiles, model weights and backend binaries are not bundled. See the [transfer contract](docs/reference/README.md).

The owner's [2026-09-30 amendment](docs/DECISIONS.md#owner-amendment-reuse-and-framework-neutral-ui-2026-09-30) governs the revised plan. The native correctness repair remains active; this pass accepts no new gate or frontend switch.
