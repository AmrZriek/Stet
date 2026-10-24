# Decisions and amendments

Updated 2026-09-30. The [approved 2026-09-26 brief](reference/std-v2/DECISION-BRIEF.md) contains the baseline requirements. Dated amendments below identify what they supersede. Observations belong in STATUS; proposed changes are not approved choices.

## Binding choices carried forward

| Topic | Decision / source |
|---|---|
| Product | Independent Rust application, Windows first, later Mac adapter/hardware release; selectively reuse Rust; preserve V1. Brief §§1–2 |
| Order | UI P0 → native P0 → safe Full Correction → native expansion → engine expansion → product surfaces → migration → evaluation → packaging. Baseline plan |
| P0 | Fixed fixture text; no real selection, OS clipboard, model, config or user data. Physical selectable inline diff/Unicode/IME/100k/DPI/tray/hotkey proof required. Baseline handoff |
| Framework | Iced is the existing candidate; final UI language/framework is neutral. Focused Tauri/web or Slint alternatives are allowed on interaction/integration evidence. The 2026-09-30 amendment below supersedes brief §21's restricted fallback |
| Review | Selectable inline changes, floating actions and keyboard access; no duplicate ledger or clean-view toggle. Brief §§19–20 |
| Native safety | Target/range binding, bounded clipboard preservation, one commit attempt, honest verified/uncertain outcomes and no replay. Brief §§6–11 |
| Quality/safety | Semantic guard removal retained; exact structural/protocol failures cannot commit. Quality judged through evaluation. Brief §§5,24 |
| Data/release | Read-only V1 migration, history consent, preserved custom data, separate release/cutover authorization. Brief §§17–18,23 |

## Owner decisions recorded 2026-09-27

- **Implementation root:** owner chose “Keep Stet v2” after the conflict with the original `Stet/std v2/` path was presented. All implementation/checkpoint paths map to this workspace. This is a path amendment, not a gate or safety waiver.
- **Multi-monitor:** keep Maximize acceptance blocked. No waiver, disabled Maximize or unsafe window-procedure workaround was authorized.
- **Wheel:** review text scrolls under the preview pointer; popup actions scroll under the open popup pointer.
- **Delegation:** no further computer-use subagents. Historical provider/model preferences do not establish current access.

Evidence: [prior decision ledger](archive/2026-09-28/docs/DECISIONS.md) and [session history](SESSION-HISTORY.md).

## Documentation/execution revision, 2026-09-28

**Authorization:** owner's current request to assess the rewrite and rewrite needed plans/documents for transfer to another agent.

Lead changes under that request:

1. One current checkpoint (STATUS), one current continuation entry (HANDOFF); original eight documents preserved in a dated archive.
2. Include byte-identical approved planning and historical Markdown/design snapshots under `docs/reference/`, with original paths and hashes. Use these local copies for continuation; external originals remain untouched. Future approved amendments are recorded here; do not silently sync competing copies.
3. Current plan resumes the repair already present. It no longer tells agents to remove the bottom row or relocate a popup again.
4. Evidence must identify source/binary and distinguish headless checks, physical observations and hypotheses. Retain the three-failed-hypothesis stop rule and stop an injected-input route when its visible control fails.
5. Clarify existing sequencing: package 3 already includes mandatory native/structural/protocol safety. Packages 4/5 extend it. Run integration smoke as soon as the real engine path exists; frozen model/prompt promotion remains package 8.
6. Treat named worker routes and session balances as history. No provider setup or spending is implied by portable instructions.

These are documentation and execution clarifications. No framework change, reduced feature set, altered native contract, criterion waiver, source repair or release was approved by this review.

## Owner clarification: full-goal execution, 2026-09-28

The owner wants to assign a goal and have the agent pursue it to completion, pausing when owner verification is necessary or substantially more token-efficient. [GOAL](GOAL.md) operationalizes that instruction: continue automatically across accepted tasks/packages, prepare concrete checks before asking, continue independent permitted work while waiting, and resume the original goal after the answer. Routine coding/testing is not transferred to the owner for token savings. Existing gate, permission and three-failed-hypothesis rules remain in force. No app work or new acceptance result is claimed by this documentation change.

## Owner decision: P0 acceptance and package 2 start, 2026-09-29

- The owner physically exercised the repaired fixture and directed continuation (“tested and it's fine”), closing P0 by acceptance rather than the full worksheet matrix. Recorded residuals: mixed-DPI cross-monitor hitch and rare snap-pin (debug 47–109 ms per crossing; release ~16–31 ms extra); min-size defect found by the owner and fixed (`min_size` 560×440 logical).
- Formal P0-02..08 rows were **not** run; unexercised checks are verification debt — carried into later phases where the relevant surface lands and never claimed as passed ([worksheet session record](P0-ACCEPTANCE.md), [findings](../spikes/p0-ui-hotkey/evidence/p0-owner-findings-2026-09-29.md)).
- Owner authorized local-only version control (“keep local only commits… I will merge it later”): local repository with four commits; no remote, no publishing/cutover authorization.
- **Package 2** (disposable native capture/clipboard/target probe) is unblocked and becomes the active package; issue it after loading baseline plan row 2 + native-probe detail, brief §§6–11 and the relevant audit rows.
- Follow-up the same day: the owner confirmed the **release** build also shows the cross-monitor lag → the drag criterion is **formally re-opened as an open defect** with recorded closure criteria and a resolution point (V2 window-shell/framework gate before the package-3 review UI); Package 2 is unaffected ([findings](../spikes/p0-ui-hotkey/evidence/p0-owner-findings-2026-09-29.md)). Wheel-scroll confirmed; missing scrollbar and tray click outcomes are product-phase checks.


## Delegation routing after provider failures, 2026-09-29

- Cline-backed subagent routes failed mid-package: the paid route returns `402 insufficient_credits` immediately and the free `deepseek-v4.1-flash` route hit its daily limit (`429`, retry in ~23h 39m) after the first two tasks landed. The remainder was re-dispatched to non-Cline routes (`general-gemini-3.8-flash`, `general-muse-spark-1.3`). A subagent that dies within ~2s with 402/429 is a provider failure to re-dispatch, not a task failure; no task is re-scoped because of it.
- The lead took back deterministic small work instead of waiting on a dead route: the `fake-target` framing test cap (`8` → `20`) the killed task had left red, then re-ran the full workspace suite to 117 green.

## Package 2 engineering decisions, 2026-09-29

Interpretation of the issued Package 2 contract, each forced by a measured failure during the
first live run. None of these change the contract's outcome labels.

1. **A capture reply is parsed as a full capture only when it is `selected`.** P2-SCOPE §9.1 gives
   the full payload (`capture_method`, the selection fields, the text) to `selected`; a refusal
   carries the evidence the child actually had. The host was rejecting every refusal whose data
   omitted success-only fields, so no refusal row could ever run. Refusal data is diagnostic and is
   kept verbatim for evidence.
2. **The pre-injection focused-control identity is read live from the sidecar, not seeded or
   watched.** The token's identity comes from UIA (control type, class, automation id) while the
   focus watcher can only see a window class, so the §5 "same control" check was unsatisfiable by
   construction — on the live path as well as the scenario path. A new `focused_signature` op makes
   both sides come from one authority, which keeps scenario A8 (a different control in the same
   window) detectable.
3. **Selection offsets are resolved from the document text when the provider's own endpoint
   arithmetic does not resolve.** This build's RichEdit returns negative `CompareEndpoints`
   distances for a range plainly inside its text. The selected text must occur *exactly once* in the
   document text; zero or several occurrences are refused, and the raw provider values are kept in
   the evidence as `endpoints_raw` so nothing is hidden.
4. **A success HRESULT with no pattern object is `unsupported`, not a transport failure.** A
   provider that does not support a pattern may answer the query successfully and return nothing;
   every other failure HRESULT keeps its own outcome, so a broken provider still reads as broken.
5. **The published clipboard sequence number is read after the owner releases the clipboard.**
   Reading it inside the publish call returns a value the publishing process's own teardown has
   already invalidated, which made every restore refuse as `restore_skipped(newer_copy)`. A null
   `SetClipboardData` return is likewise the documented *success* value for delayed rendering, so
   the last error code is set to a sentinel first to tell a real failure from a delayed
   registration.
6. **Evidence is written by the code that produces it.** The transaction now writes its own §10
   rows (capture, checks, injection accounting, verification, and before/intended/after document
   digests), and a run's `artifacts` list reports the files actually written rather than a fixed
   template. A passing row with no evidence is an unprovable claim.
7. **A15 seeds the format set its own spec row names.** The row had been passing by snapshotting
   whatever the live clipboard happened to hold, which proves nothing about the documented
   round-trip. The seed now publishes the documented set (CF_UNICODETEXT, CF_TEXT, CF_OEMTEXT,
   CF_LOCALE, "HTML Format", "Rich Text Format", CF_DIB, CF_DIBV5, CF_HDROP, the three privacy
   markers and the probe marker) with deterministic payloads, so a passing row is evidence.
8. **A synthesized clipboard format is recorded, not silently dropped or refused.** Publishing a
   DIB makes Windows materialize a `CF_BITMAP` beside it, and a GDI object is not a duplicable
   representation. The snapshot records the synthesis and skips it *when a DIB is present to
   attribute it to* (carried as `synthesised_skipped`); with no DIB present it still refuses, so an
   unduplicable format is never mistaken for a clean round-trip.
9. **A fixture that sets a selection reads it back before trusting it.** `EM_SETSEL` is not
   self-verifying, so the fixture applies and reads back its own selection with the documented
   RichEdit API (`EM_EXSETSEL`/`EM_EXGETSEL` with a `CHARRANGE` pair), retrying after draining
   queued messages, and reports what it actually holds.
10. **A selection that UIA reads as a bare caret is re-established, not assumed.** A control that is
    not the active window keeps its `EM_GETSEL` selection while UIA reports only a caret, so rows
    that declare a selection re-establish it (focus + re-select) from the capture side when the
    capture comes back empty. This is what removed the batch-only `known_empty` failures.
11. **A transient foreground lock is retried, and a persistent one is reported as such.** The
    fixture retries its foreground request six times, 150 ms apart, and reports the attempt count
    and whether the input queue could be attached; when the desktop still refuses it says so
    honestly rather than proceeding as if it had focus.
12. **A10 runs in a labelled test mode, and A9 reports the honest word.** The held Shift in A10 is
    synthesized, so `scenarios run-all` enables it, prints that A10 is in test mode, and stamps the
    evidence; a single-row `scenarios run A10` without `--test-keys-held` reports
    `unverified(keys_held-needs-physical-shift)` rather than claiming a pass. A9 reports
    `unverified(focus_lost-restore-succeeded)` because the §5 one-shot `SetForegroundWindow` restore
    succeeds on this desktop — neither arm manufactures a refusal it did not observe, and neither
    is cited as a pass.

## Owner clarification: streamed review and disposable computer interaction, 2026-09-29

- The future **review UI** displays model output incrementally, token by token, with red/green diff cues distinguishing changed and retained text. This is a frontend presentation requirement; the Windows native transaction still applies one **complete, validated** correction to the target app through a single guarded paste. No partial model output may be auto-committed. The probe's uppercase stand-in and one-chord paste do not define how the frontend streams.
- The owner now permits bounded AI-driven desktop interaction for **disposable Package 2 fixtures**, superseding the 2026-09-27 "no further computer-use subagents" preference for this scope. The lead owns diagnosis and acceptance; Gemini may execute narrowly specified labor and Codex CLI may run as `gpt-6-luna` at medium effort when available. Synthetic input must be labeled as such and is not automatically a human physical acceptance result. Existing restrictions on real documents, config/system changes and destructive actions still apply.

## Still open

- Mixed-DPI drag residual (crossing hitch; rare snap-pin) — carried as a rewrite regression requirement. The Maximize clip question is resolved: the historical claim was falsified and the current stack is correct on automated routes.
- Inline menu/wheel/100k specifics unexercised — verification debt; owner-informal click/selection pass recorded.
- Tray, IME, 100%/200% OS scale and Escape isolation unexercised — verification debt.
- Final production shell/framework: apply the 2026-09-30 amendment; close the mixed-DPI defect and remaining interaction requirements on the selected stack.
- Version control: local-only repository created 2026-09-29 (owner-authorized; four commits; no remote).

## Owner amendment: reuse and framework-neutral UI, 2026-09-30

**Authorization:** the owner requested repairs to the rewrite documents/pipeline, more use of existing libraries/implementations, and clarification that frontend language does not matter because AI performs most implementation. The owner likes the HTML design. These are planning changes, not acceptance of in-progress repairs or permission to execute later packages in this documentation assignment.

1. **Framework-neutral UI:** Rust owns native/application policy; Iced is the existing UI candidate, not a mandatory final stack. Tauri/web and Slint are eligible focused alternatives on real interaction, DPI and maintenance evidence. Choose at the Package 3 shell gate without asking the owner to pick a programming language. Supersedes brief §§1,21 where they imply Rust-only UI or Slint-only fallback; all functional gates remain.
2. **Preserve design:** the located [Proof Workbench HTML](reference/rewrite/design/ui-draft-proof-workbench.html) and its JavaScript supply the visual direction. Draft-only/rejected controls remain subordinate to the behavior contract. This pass located/read the design; it is not a rendered visual audit or redesign.
3. **Reuse first:** suitable libraries, then narrow reviewed upstream adaptation, then custom code for unmet Stet contracts. [REUSE-STRATEGY](REUSE-STRATEGY.md) provides candidates, exact-source/notice records and caller-level verification. Routine justified dependency adoption is authorized. Supersedes treating the offline P2 no-other-crate restriction as permanent production policy.
4. **Protect the active repair:** retain its graph while its writer/integrator works. A probe dependency migration needs a separate scoped task after a stable repair checkpoint, explicit manifest/lock ownership and requalification. No simultaneous library rewrite inside the current native fix; no weaker safety outcomes.
5. **Promote proven pieces:** disposable probes need not be thrown away. Promote reviewed adapters/policy narrowly with provenance and caller-level tests; exclude fixture/evidence/test-only code from shipping paths. Preserve meaningful V1 helpers, behavior fixtures and user-authored data; no whole-manager or weak live-algorithm transplant.
6. **Explicit compatibility:** before native acceptance, record full-document/range/final-validation support, clipboard-fallback feasibility and ordinary-format refusal. Prepared plain-text Chromium proof qualifies that setup only. Retain strict format refusal and uncertainty; a different contract requires an explicit evidence-backed decision, not a library default.
7. **Stage breadth:** Package 3 demonstrates one safe Full Correction journey and early engine smoke; all final settings/chat/tasks/migration/evaluation/release obligations remain. Preserving a migration value does not require every advanced widget in the first internal slice. Supersedes stale Package 1-first continuation, not final scope or gates.
8. **Current truth:** HANDOFF owns the next action, STATUS owns dated evidence and TODO distinguishes completion/debt. Reference snapshots stay unchanged. The owner reports repairs are being implemented; this revision supplies no new source-test or live acceptance.

The revised [plan](IMPLEMENTATION-PLAN.md) and reuse strategy implement these choices. Historical framework/algorithm entries remain provenance where superseded. Application source, manifests, locks, profiles, V1 and design assets are untouched by this planning pass.
- Toolchain `clippy` addition's earlier ownership was not established. Preserve it; no silent rollback or implication that its provenance is resolved.

The bottom change buttons were an implementation deviation, never an approved product choice. Their removal is present in source; physical interaction still needs evidence.
