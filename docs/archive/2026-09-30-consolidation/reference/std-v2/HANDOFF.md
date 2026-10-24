# Stet V2 implementation handoff

**Starting a new coding session:** execute [IMPLEMENTATION-SESSION-PROMPT.md](IMPLEMENTATION-SESSION-PROMPT.md). Use [MODEL-ROUTING.md](MODEL-ROUTING.md) for model assignments, delegation boundaries and fallbacks. The planning session's no-coding restriction describes that completed session; the new-session prompt explicitly starts implementation.

**Authority:** `DECISION-BRIEF.md` is the approved product and architecture authority (2026-09-26). `IMPLEMENTATION-PLAN.md`, `EVALUATION-PLAN.md`, `PROMPT-ENGINEERING-REVIEW.md`, and the lead's `AUDIT-RESOLUTION.md`, `MIGRATION-MAP.md`, `REUSE-MAP.md`, and `EVIDENCE.md` operationalize it. If sources contradict a decision, stop that work package and report the exact evidence to the lead; do not silently revise a decision.

## Mission and operating rules

Build a separate Rust application in `std v2/`. Windows ships first; shared application policy has a Mac adapter boundary, with real macOS 13+ Apple Silicon integration later when hardware exists. V1 and `../crates/` remain intact. No V1 edits, deletion, or cutover until separately authorized after evidence. No Python runtime dependency; llama.cpp remains an owned C++ subprocess. Work one task at a time, commit no unrelated refactors, and keep each task inside its declared file allowlist. Do not permanently delete anything.

Before coding, follow the workspace AGENTS instructions, read `../CONTEXT.md` and `../graphify-out/GRAPH_REPORT.md` as historical orientation, then the authority and maps above and only the relevant live source. The old rewrite master plan is superseded. A coding harness must report its actual model/tool availability; Antigravity/Gemini is a possible destination, not a presumed connected tool. Lead owns native safety, integration, and release decisions. For every task report changed files, commands and results, evidence paths, unresolved issues, and the next gate. This handoff describes future coding work; the session that prepared it authorized documentation only.

## First coding task: isolated UI/hotkey fixture proof

Create the isolated spike at `std v2/spikes/p0-ui-hotkey/`. This task proves framework/UI feasibility and responsive hotkey handling with fixture text only. It must not read or mutate the system clipboard, inspect/capture a real selection, invoke a model, read/write config or user data, or implement production capture/commit.

**Exact first-task source allowlist (create on first run; inspect and resume existing files on continuation):**

- `std v2/spikes/p0-ui-hotkey/Cargo.toml`
- `std v2/spikes/p0-ui-hotkey/Cargo.lock`
- `std v2/spikes/p0-ui-hotkey/rust-toolchain.toml`
- `std v2/spikes/p0-ui-hotkey/src/main.rs`
- `std v2/spikes/p0-ui-hotkey/src/proof.rs`
- `std v2/spikes/p0-ui-hotkey/src/hotkeys.rs`
- `std v2/spikes/p0-ui-hotkey/tests/proof_state.rs`
- `std v2/spikes/p0-ui-hotkey/README.md`
- `std v2/spikes/p0-ui-hotkey/fixtures/sample.txt`
- `std v2/spikes/p0-ui-hotkey/evidence/` (screenshots and text observations only)

Cargo-generated `target/` output is also allowed. No other source path is authorized by this task. If an additional source file is essential, the implementation lead can amend this task's allowlist with a recorded reason; routine file organization does not need an owner decision. Keep the spike excluded from shipping with its own standalone `[workspace]`. Do not remove it automatically. Use versions verified against current official docs; pin compatible dependencies and a toolchain in the manifest/toolchain file, resolve and retain the lockfile. Candidate order is iced first; Slint only after a documented iced criterion failure.

From the workspace root, the expected Windows PowerShell commands (future commands; do not run during planning) are:

```powershell
Set-Location 'D:\Projects\Software\Stet\std v2\spikes\p0-ui-hotkey'
cargo generate-lockfile
cargo fmt --all -- --check
cargo check --locked
cargo test --locked --test proof_state
cargo build --locked
cargo run --locked
```

Acceptance evidence: selectable inline word diff (not merely painted text), click/right-click/Shift+F10 actions, editable popover, Unicode/grapheme and mixed Arabic/English behavior, 100,000-scalar fixture text, 100/150/200% DPI and multi-monitor behavior, tray proof, and a hotkey path that remains responsive during UI work. Use fixed original/corrected fixture pairs. Copy actions produce a visible in-memory payload for this spike; actual system-clipboard publication belongs to P0 native. Fixture-state tests assert edit/restore ordering, stable change identity and exact copy payload. Exercise focus-sensitive Enter in proof, editor and menu; Escape dismisses without affecting another app. Hotkey registration may report a V1 conflict honestly and use a temporary documented test binding; never terminate V1 or overwrite its settings. Record event latency and text interaction results, not a fabricated timing guarantee. Screenshots/observations go in evidence and the README records environment, versions, outcomes and failures. No clipboard/model/config code is allowed in this task.

## Ordered implementation routing

Follow `IMPLEMENTATION-PLAN.md` work packages in order. The next independent task after spike review is the P0 native probe on disposable documents. It deliberately tests real capture, clipboard, target identity, permissions, and failure classification before production integration. Its allowlist and acceptance report must be issued by the lead from the plan and audit maps; do not expand the spike allowlist to accommodate it.

After both P0 proofs pass, build a safe Full Correction vertical slice end to end. Runtime transaction contracts are early gates: typed capture outcomes, target binding and revalidation, bounded clipboard preservation, one commit attempt, verified/uncertain delivery, no replay after uncertainty, and recovery paths must exist before expanding modes or calling the product ready. Automatic capture/replacement is the normal workflow. On failure, reselecting the original and choosing **Retry replacement** starts a fresh automatic capture that must match the saved original. **Copy corrected text** is an explicit recovery action. Never silently report original-text substitution as correction success.

Then add shared correction/protection and owned model readiness; complete UI/settings/templates/chat/history; implement read-only V1 migration and rollback rehearsal; run prompt/model evaluation; package and perform desktop/platform gates. Keep integration and failure-path tests alongside each package rather than deferring them to final hardening. macOS adapter foundations are in initial architecture; real Mac platform work is a later release gate, not a Windows blocker.

## Notes and structure contract

Notes preserves existing structure. Its explicit task option **Notes from prose** may turn unstructured prose into notes; it does not cause automatic restructuring of an existing note. In existing Markdown/XML, protect complete wikilinks and embeds including display labels, YAML frontmatter, identifiers, task markers, URLs, code, and XML syntax, attributes, entities, comments, and CDATA. Ordinary Markdown prose and unambiguously plain XML text nodes may be edited. Reconstruct output from exact original spans; do not parse and reserialize the document. Ambiguous fragments preserve syntax; if safe text spans cannot be identified, return unsupported selection without guessing. See prompt and evaluation plans for cases and acceptance.

## Migration, release, and cutover

Migration is a read-only copy into separate V2 storage; preserve unknown keys in a report/archive, never execute them. Require explicit history choice because V1 consent default differs; imported history is not undo authority. Rehearse V1→V2→V1→V2 and corrupt/interrupted import. Installer/update staging keeps prior versions and profile/model data. Do not switch deployment, remove V1, or clean up old files as part of implementation. Cutover is a later explicit release action after Windows desktop, packaging, migration/rollback, evaluation, and evidence gates pass. Mac release requires real hardware integration, permissions, signing/notarization, and packaging evidence.

## Handoff completion report

For each task, state its allowlist compliance, exact checks run, observed platform and limitations, artifacts/evidence, failed or reopened gates, and whether the next task is unblocked. No universal editor, model, prompt, or clipboard-format claim may be inferred from static analysis or one successful machine.
