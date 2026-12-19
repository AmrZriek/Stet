# Current decisions and amendments

Updated 2026-12-19. The [approved baseline](contracts/DECISION-BRIEF.md) retains the detailed product/native/engine/data contracts. Amendments below supersede conflicting clauses. The [current plan](IMPLEMENTATION-PLAN.md) owns execution. Earlier engineering attempts/provider stories are preserved in the [pre-edit ledger](archive/2026-09-30-consolidation/pre-edit/docs/DECISIONS.md); they are not current implementation instructions.

## OSD uses the app chrome, not decorative AI styling, 2026-12-19

- The on-screen status card is part of the product chrome, not a separate marketing
  surface: it uses `stet-lockup.svg`, regular-weight Segoe UI, the same `#181b20` panel
  and `#383e46` rule as the app bar, and a flat 7 px square status lamp.
- No colored edge stripe, glassy gradient, halo/glow, monospace `STET` label or
  fixed-width empty panel. The card hugs its content; the frameless window only supplies
  the transparent shadow gutter and the 720 px ellipsis cap.
- `crates/stet-desktop/web/osd.css`, `osd.html`, `src/osd.rs`, the OSD tests and
  `UI-CONTRACT.md` are the single source for this surface. Keep them aligned.

## Keyboard accept is one command with the Replace control, 2026-11-02

- The owner reported Enter not pasting while the Replace control worked. The live log settled
  it: three captures produced zero replace requests, so nothing was sent, and the panel is on
  screen about 1.3 s before the correction is replaceable.
- Enter and the Replace control now share one `acceptReplacement()`; the keyboard is accepted
  anywhere on the Review except inside a control that owns Enter (text field, open
  editor/confirmation, focused button/link/menu item, changed word). Focus is no longer
  required to be exactly the document body or the review surface.
- A press made while the correction is still arriving is remembered for that same capture and
  sent once when it is ready. It is never applied early, never replayed, and dropped when the
  capture, the view or an open dialog changes. A press that cannot be honoured states the
  reason instead of doing nothing.
- This does not relax delivery policy: revision, eligibility, fresh-target validation, one
  attempt and no replay are unchanged. Evidence:
  [Enter accept](evidence/enter-accept-2026-11-02.md).

## DeepSeek takeover amendments, 2026-10-20

- Active local set: Ling 3.0 tiny UD-Q4_K_XL, Qwen3.8 2B distill Q8_0, Qwen3.8 4B distill Q4_K_M. Gemma is retired; Swift remains historical. Development comparisons are evidence, never a default winner without owner confirmation.
- Sampling presets are explicit opt-in starting points, not quality qualifications: Qwen cards 0.6/20/0.95/min_p 0; Ling 1.0/20/0.95/min_p 0; engine greedy arms stay frozen. A 0.6 Ling arm must never be described as the vendor setting.
- Development probes use synthetic cases only and stay disjoint from the sealed confirmation corpus. A caught overlap is logged; the affected confirmation case remains sealed.
- The laptop was plugged in on 2026-10-20. Local builds/tests and CPU-only inference are authorized; GPU-vs-CPU tuning is low priority.
- These amendments supersede conflicting historical Gemma/Swift/model-matrix statements below; historical receipts keep their original scope.

## V1 import removed, 2026-10-24

- The V1 import feature was removed end-to-end: `crates/stet-import`, the `fixtures/v1-profiles`
  corpus and generator, the desktop `import_ui` module, the `import_pick`/`import_preview`/
  `import_run` actions, `choose_import_source`, the state key, the UI and the manual checks.
  No import, preview, consent or migration path ships; a fresh V2 profile is the only start.
- `docs/contracts/MIGRATION-MAP.md` stays as historical key-mapping evidence with a superseded
  banner. The store's `imported` history flag and the hidden settings `migration` bucket stay
  because they describe values already persisted by earlier builds, not a live feature.
- This supersedes DECISION-BRIEF decision 17's import, archive and rehearsal requirements. Its
  V2 data-path, atomic-write, unknown-value-preservation and startup/hotkey rules still apply.

## Binding scope

Independent V2 workspace, Windows first, later Mac hardware release. Rust owns native/application policy; frontend language is neutral. Preserve V1 source/profiles and all user-authored prompts, custom strengths/templates and saved My Style data. Retain three strengths and three task templates, automatic capture/replacement, silent mode, selectable inline review and explicit recovery.

Exact structural/protocol failures cannot commit; semantic guards remain removed and quality is evaluated offline. Delivery and clipboard settlement are separate. One attempt, no replay, verified-only live undo. There is no V1 import or migration path; V2 starts from its own profile. Opt-in history, local privacy and separately authorized publishing/cutover remain binding.

## Owner decisions recorded 2026-09-27

Implementation root is Stet v2. Historical std v2 paths map here. Wheel routing follows the pointer over proof versus popup. Original delegation/provider preferences are historical, not requirements to launch subagents. The later Maximize allegation was resolved in recorded routes; the separate mixed-DPI drag/jump defect remains open. Do not disable Maximize or claim that defect passed.

## Owner clarification: full-goal execution, 2026-09-28

When assigned implementation, continue across lead-accepted tasks/packages to the full Windows release proposal, pausing only for a prepared owner dependency. [Startup and continuation](README.md) incorporates the retired GOAL/HANDOFF instructions. Documentation-only work does not execute the whole application objective.

## Owner decision: P0 acceptance and package 2 start, 2026-09-29

Package 1 closed by owner acceptance, with unexercised physical rows carried as debt. The owner later reopened release-build mixed-DPI crossing lag/nearly-screen-size jump; close it on the selected shell before Package 3 UI acceptance. Missing scrollbar and tray click checks land at their product surfaces. [Findings](../spikes/p0-ui-hotkey/evidence/p0-owner-findings-2026-09-29.md) and TODO retain evidence/debt.

Local-only Git was authorized; no remote/publish/cutover was authorized. Package 2 was authorized and remains unaccepted. Its current [scope](P2-SCOPE.md), [repair plan](P2-CORRECTNESS-PLAN.md) and [checkpoint](P2-CORRECTNESS-CHECKPOINT.md) supersede older implementation assumptions; do not reproduce obsolete substring-offset or receipt-as-consumption interpretations from historical reports.

## Owner clarification: streamed review and disposable computer interaction, 2026-09-29

Review displays output incrementally, token by token, with red/green cues. Streaming is presentation; target replacement uses one complete validated correction. No partial acceptance or native paste. Editing actions stay disabled while generation is incomplete.

Bounded AI-driven interaction with disposable Package 2 fixtures was authorized. Synthetic input is labeled and does not establish physical owner acceptance. Lead owns diagnosis/acceptance. Historical provider/model choices do not mandate spending, configuration or delegation in a new session; current delegation authorization and safety rules govern.

## Owner amendment: reuse and framework-neutral UI, 2026-09-30

1. Iced is the existing candidate, with Tauri/web or Slint eligible on focused interaction/integration evidence. No mandatory Rust UI, Slint-only fallback or broad framework bake-off. Choose at Package 3 without asking the owner to pick a language; all functional gates stay.
2. Preserve the owner-liked [Proof Workbench](design/ui-draft-proof-workbench.html). Draft-only/rejected controls are subordinate to approved behavior. Locating its source did not certify rendered design.
3. Prefer suitable libraries, then reviewed upstream adaptation, then custom unmet policy. [REUSE-STRATEGY](REUSE-STRATEGY.md) governs exact provenance/notices/features and caller-level proof. Routine justified adoption is authorized; the probe's no-other-crate rule is not permanent production policy.
4. Preserve the active native repair graph. A substitution needs a separate scoped task after a stable checkpoint, manifest/lock ownership and affected requalification. No weakened native outcomes.
5. Promote proven probe pieces selectively with meaningful tests; exclude fixture/evidence/test-only branches. No whole-manager transplant or originality rewrite.
6. Record full-document/range/final-validation support, clipboard-fallback feasibility and ordinary-format refusals before acceptance. Prepared plain-text browser proof is setup-specific. A contract change requires an explicit evidence-backed decision.
7. Package 3 delivers one safe Full Correction journey and early engine smoke. Later packages expand breadth, preserving all final functionality, migration, evaluation and release gates.

These supersede baseline Rust-only UI/restricted fallback interpretations and permanent dependency bans. They accept no source or desktop gate.

## Documentation consolidation, 2026-09-30

Owner authorized simplifying the plan and archiving duplicate/superseded documents across the two workspaces. README is the single startup procedure; IMPLEMENTATION-PLAN covers all packages; STATUS/TODO hold evidence/gates. Five detailed contracts stay byte-identical and are read by task. Older plans, handoffs, reviews, provider routes and alternative designs are historical.

This supersedes the older instruction to keep every copied planning document active under reference/, and the use of GOAL/HANDOFF/CONTINUE as separate current entry points. Original content/hashes and move locations are preserved in the archive. Archiving old planning Markdown does not authorize changes to V1 application source or personal data.

## Owner amendment: practical probe closure and reuse, 2026-10-02

Implement useful reuse in phases 0–2 before closing them; retain working paste behavior and fix real breakage. Use the existing regressions plus one normal paste confirmation, not an exhaustive new edge-case campaign. The coordinator closed the native probe on that demonstrated scope after library substitution checks, corrected full-document readback and a matching post-restoration clipboard snapshot. The native missing-render-receipt trial remains unverified; acceptance does not rewrite that outcome. Earlier manual-matrix prerequisites and the blocked qualification audit no longer control probe closure.

Untested cases remain untested. Rich/private clipboard support and the previously accepted UI scaling/IME debt carry into the relevant production phases. Keep recovery, newer-copy-wins, final target validation and no-replay behavior. Keep active STATUS/TODO short and use detailed historical evidence only for a specific issue.

## Owner amendment: selective V1 behavior port through Phase 3, 2026-10-09

The owner requested an audit of the working Python correction and delivery workflow, identifying what was done correctly and what should be left behind, followed by useful ports and continued work through the end of Phase 3. They explicitly identified silent failures, phrase conditions and unexplained workarounds as reasons for the rewrite. This authorizes selective behavior ports and independent GPT-6.1 audits; it does not direct a wholesale transplant of V1's fallback/guard architecture or amend the exact reconstruction, no-semantic-guard, single-attempt or physical acceptance requirements. V1 source remains read-only. Record adopted behavior and rejected candidates in REUSE-STRATEGY and the current journey evidence; do not revive the archived implementation plan as authority.

## Still open

Production Full Correction journey; selected-shell mixed-DPI/IME behavior; broader clipboard/native compatibility; model/template runtime and evaluation; storage **product surfaces** (the automated boundaries now exist — see the 2026-10-17 rulings); installer/update/rollback and release evidence.

## Owner workflow amendment, 2026-10-10

Owner found the mandatory Discard after successful replacement and persistent window tedious. Verified Replace now hides the window; a subsequent fresh F9 capture may supersede the verified review, retaining recovery text until capture succeeds. This changes completed-review lifecycle only: one native attempt per proof, no replay, and explicit Discard for failed/unverified or unconsumed reviews remain. Protected-format reconstruction and model/task qualification are unchanged.

## Non-blocking backlog rulings, 2026-10-17

Authorized by the owner's standing instruction to complete every non-blocking task and by the
handoff's execution discipline. These rulings govern Packages 4–9; the detailed per-card record is
the [dated report](evidence/p4-p9-backlog-2026-10-17.md), and the V1 facts behind the first two are
the [import audit](evidence/v1-import-audit-2026-10-17/REPORT-v1-import-audit-2026-10-17.md). Nothing
here reopens or claims an owner-physical gate in TODO.

1. **MIGRATION-MAP is superseded where the audit measured it wrong.** Coverage is confirmed for V1
   `c220ed6d` (94/94 defaults, no wrong line citations), but six rules misdescribe V1:
   `backend_mode` has no CUDA value and is macOS-only; `flash_attn` has two states, not three; the
   `chat_correction_*` row is a chat-manager correction override and never falls back from base
   sampling; `gpu_layers` 999/99 has no V1 sentinel; `patch_chunk_size` has no consumer; and V1
   silently truncated protected terms to 200 terms / 60 characters. Corrections are appended to
   `MIGRATION-MAP.md` as a dated, add-only section; no approved row was rewritten, and the audited V1
   source governs where they conflict.
2. **`gpu_layers` 999/99 → Auto is V2 policy, not an import transform.** The raw V1 value is retained
   beside the effective value and the policy reason, and the import report states it.
3. **The row-0 `hallucination_threshold` drift is not reset on import.** The stored body is preserved
   verbatim and a drifted body is identified against the known-body registry and labelled, because a
   reset the user never chose would overwrite user text.
4. **Built-ins are identified by the SHA-256 of the stored body** against a known-version registry
   (current, pre-1.3/1.4, stripped variants and prefixes), never by display name.
5. **The Package 8 development screen is frozen, not run.** `EVALUATION-PLAN` gained an additive
   preregistration section, and the runner recomputes the manifest's balance/route/length maps and
   refuses disagreement. No model was run, no winner or default is declared, the 60-case confirmation
   set stays unwritten, and blind pairs plus critical-case adjudication remain owner-blocked. Nine
   cases stay frozen but not executable until Package 5/6 adds those task routes.
6. **Packaging keeps release policy as the default.** An unsigned payload is refused by
   `VerificationPolicy::release`; a development acceptance needs an explicit, report-visible flag and
   never claims a signature. No version folder is deleted by update, rollback or recovery.
7. **Import consent is a type with two scopes.** *Retired 2026-10-24: no import path ships; this
   ruling and its consent type are historical.* It read: History is a separate scope; carrying it
   enables writes under owner consent, records the entries as imported/legacy_unknown with no undo
   authority, then restores the prior disabled state — carrying history is not opting into
   recording. A destination must be proven fresh (only V2 artefacts, one source per destination),
   and the configuration document is the commit point with a resumable pending marker.
8. **History clarity.** Clear-history removes records and any in-RAM undo grants but does not withdraw
   consent; disabling is the separate action that stops recording and retains records. Provenance is
   the consent record: a journal without it is not enabled and its records are imported/legacy_unknown.
9. **Native verdict honesty.** A parent/child crash before injection refuses rather than reporting
   uncertain, because no edit can have occurred and "uncertain" would claim a possible one; post-
   injection loss stays `uncertain(verify_unavailable)`. A task card's wording never overrides an
   honest verdict.
## Product-surface rulings, 2026-10-17

The authoritative wording, state keys and action names live in
[crates/stet-desktop/UI-CONTRACT.md](../crates/stet-desktop/UI-CONTRACT.md) (§3, §4, §14 G1–G17,
§15). This section records only the **choices** and their reasons; it deliberately does not restate
that contract.

| Decision | Why it was chosen |
|---|---|
| Settings document = the importer's `config.v2.json` shape, at a runtime-chosen root | One schema for import and app; a fresh install must never write into a build checkout |
| Persisted selection is `writing.default_strength` (+ `default_template`); `default_task` is import provenance | Keeps imported V1 streaming strength visible without letting the UI write a `{v1_value,resolved}` object |
| Path leaves keep importer shapes; unknown shapes refused | Prevents a bare string replacing an object and silently blanking the Models page |
| Reset only General/Shortcuts | Reset must never delete protected terms, custom entries, paths or history |
| Invalidation is structural (proof carries its task) | A later settle must not re-enable Replace for a proof captured under another task |
| Spelling Only uses SOL-S1; dictation keeps its own id; four template facets | Correct body per strength, no borrowed prompt |
| Notes-from-prose unavailable this build | Structural output needs inserted line breaks, which exact reconstruction refuses; no second admission mode was invented |
| Custom instructions + sampling runnable; sampling refused not clamped | Controls must not be decorative; silently adjusting a user value would hide a stored error |
| History read-only, `strengthId` null where unrecorded | Never fabricate a verdict or an undo authority |
| Chat has no native authority | Chat answers text; it may never edit the owner's document |
| Import targets the live profile with per-choice consent | *Retired 2026-10-24; no import path ships.* The imported config was what the app read; an already-configured profile was refused honestly |
| Update staging is verification-only | Switching/signing are owner steps, not an app-side side effect |
| Support is local (no URLs, no network) | The build makes no network request this pass |
| Verification overrides gated by `STET_VERIFY=1` | Evidence tooling must not become a portable-profile bypass |
| Custom strengths/templates cannot authorize structure | A custom instruction is text, not permission |

Rows describing the settings document and its path leaves still describe the live `config.v2.json`
shape that persisted V1-era data retains; the importer that produced them is gone (see the top of
this document), and nothing in the app reads or writes a V1 profile.

Open product decision recorded rather than assumed: **Notes-from-prose** (accept correction-only, or
approve a generation admission mode) and **silent-mode UX** are in `docs/TODO.md`.

## Owner decisions: Notes generation and on-screen feedback, 2026-10-18

The owner explicitly selected structured Notes from Prose: headings and bullets may
be generated while protected source text remains exact. This supersedes the earlier
Notes-from-prose layout refusal and the pending-choice wording above. It does not
relax ordinary correction, existing-notes editing, custom instruction admission,
complete-output, marker order/uniqueness, stale-result, cancellation or native gates.
The Notes route uses a separately identified wrapper and admission mode; semantic
fidelity still requires independent evaluation and human judgment.

The owner requested the same directly-on-screen status surface as V1, rather than a
Windows notification. Use the V1 bottom-center, non-activating floating status pattern
with loading and completion/error states. Feedback must describe V2's actual result:
silent mode applies a changed, admitted correction in place through the same guarded
native replacement as Review's Replace (clipboard fallback only when a replacement is
refused before any paste), must not claim a verified paste it did not observe, and
must not mint an Undo action. The V1 source remains read-only.
