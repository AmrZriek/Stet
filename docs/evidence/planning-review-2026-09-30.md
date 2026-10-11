# Architecture and reuse planning revision — 2026-09-30

Owner request: repair rewrite documents/pipeline before further expansion, prefer existing libraries/implementations, and treat UI language as neutral. Application/native repair work is happening in another session. This report is documentation/research evidence, not source or desktop acceptance.

## Changes

- Revised IMPLEMENTATION-PLAN around the active Package 2 correctness cutover, supported-capability questions, selected-component promotion and one real Package 3 journey.
- Added REUSE-STRATEGY with primary-source candidates, tested Context7 workflow, provenance/notice/compatibility requirements, staged dependency adoption, UI/design boundary and bounded cheaper-worker handoff.
- Recorded a dated DECISIONS amendment naming the superseded Rust-only/restricted-fallback interpretation and permanent-production dependency prohibition. Final product/safety/release scope remains.
- Reconciled README, GOAL, HANDOFF, STATUS, TODO and root continuation pointers. Open/unexercised task rows are unchecked. Dated review findings remain evidence rather than assertions about current unfinished repairs.
- Added narrow interpretation notes to P2-SCOPE and P2-CORRECTNESS-PLAN; active repair graph and correctness outcomes remain stable.
- Located Proof Workbench HTML/JavaScript and preserved their visual direction; no rendered design audit or asset edit.
- Preserved replaced plan/handoff/root narratives in `docs/archive/2026-09-30-planning/` before replacement. Reference snapshots and original V1 files remain unchanged.

## Research

Primary-source ledger and links live in REUSE-STRATEGY, not a second duplicated library inventory. Context7 resolve/query succeeded for `/serde-rs/json` and `/tauri-apps/tauri-docs`. Firecrawl keyless developer searches were unavailable; ordinary web/primary-source reads supplied the fallback. No account setup, dependency install, source transplant or version upgrade was performed.

The existing Handy adaptation remains based on the dated local-checkout record. Newly inspected upstream `main` pages do not establish the exact historical copied revision; immutable source provenance still needs to be recorded before production promotion.

## Verification

- Checked 14 current Markdown documents: 137 local link targets exist; 11 local heading anchors resolve; no trailing whitespace.
- Targeted search found no remaining Package-1-current/start-package-1 directives, checked reopened/unexercised rows or running-Electron assumptions in the checked active entry/task documents.
- `git diff --check` passed for the tracked documentation paths. Git's LF-to-CRLF notices are line-ending configuration notices, not failed checks. New/untracked current documents were included in the content/link/whitespace scan.
- All 13 `docs/reference/std-v2/*.md` files remain hash-identical to their original planning copies in V1.
- No application tests/builds, clipboard operations, input injection, model inference, installation, system/config changes, release or cutover were run in this pass. Source acceptance and current repair results must come from their implementation session.

The next implementation action remains HANDOFF's Package 2 repair/integration/acceptance work. This report does not increment test counts or close any native/UI gate.
