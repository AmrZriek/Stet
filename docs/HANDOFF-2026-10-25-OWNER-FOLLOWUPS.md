# Stet owner follow-ups — paused handoff for DeepSeek

> **Resumed 2026-10-25.** Steps 2 and 3 below are complete: the template/rerun matrix,
> the stream-order recording and a disclosure/footer reachability defect were resolved,
> and the docs were corrected. The 45 s template-loop timeout was a harness wait bug —
> `inspect.job` is stable across reruns and `revision` is what advances — not a product
> hang. Results are in `docs/evidence/ui-review-2026-10-25.md` ("Resume checkpoint").
> Read the rest of this file as the state at pause, not as current status.

Paused at the owner's request on 2026-10-25 because Codex credit was running out.
Resume in **D:/Projects/Software/Stet**, PowerShell on Windows. This file supersedes
the older in-progress counts and candidate descriptions in STATUS and the UI report.
The task is **not complete**. The latest fixes are uncommitted and the owner's
running session has **not been restarted** onto them.

## Read first / preserve

- Read current AGENTS.md, docs/README.md, docs/STATUS.md, docs/TODO.md,
  crates/stet-desktop/UI-CONTRACT.md and root DESIGN.md. Honor the owner's latest
  requests over older UI restrictions. Review the actual diff before editing.
- Current HEAD, rechecked at pause: `c835bb7 fix: report smoke refusals and record Ling run`.
  Earlier repair commits include `41f9ad9` and `f085683`. Do not reset or repeat them.
- Preserve the unrelated dirty `crates/stet-core/prompts/base-v1-full.txt` exactly.
  SHA-256: `345dff30fdf1f22f31b1045e1eb7111e8a9f03bf44ffd2a7e6d9de46468d90a9`.
  Exclude it from this task's eventual commit. The tested binary includes those
  inherited bytes; it is not a clean-source released artifact.
- No permanent deletion, git clean or cargo clean. Preserve profiles/history,
  unrelated work and all safety gates. Stage named task files only; eventually make
  one task commit as Amr, without AI trailers. No publication has been authorized.
- The owner approved restarting Stet **when ready**, retaining settings/F9 and clearing
  the open review. That approval persists, but this explicit pause means **do not
  restart now**. Finish checks and resume only when the owner resumes the task.
- Computer Use was stopped with physical Escape. No further Computer Use calls were
  made after that stop. Do not resume UI automation implicitly during this pause.
- The two authorized Luna subagents (shortcut_recorder and logo_divider) exhausted
  account usage and stopped. Their edits are in the shared tree; the parent repaired
  and verified additional defects. Do not assume they are still working.

## Owner's requested behavior

1. Show every actual prompt/message and model setting, including context, Flash
   Attention, MTP, requested/default/forced/active values. Do not describe preserved
   configuration as active or request JSON as measured backend behavior.
2. Writing instructions must wrap across the available width, with Edit and Reset
   to default for shipped prompts as well as custom editing.
3. Shortcut Edit must record a pressed chord. The owner restored **F9** for review;
   retain it, not our earlier Ctrl+Alt+F8 test binding.
4. A new shortcut selection must supersede an idle open review without Discard.
5. Changed-word left/right click and the whole review must support revert/edit.
6. Diagnose Enter/Retry replacement inside Codex without weakening target checks.
7. Protected terms must be case-insensitive. Determine behavior at history cap 200.
8. Explain the startup-entry conflict.
9. Latest color instruction: divider matches **gray border #383e46**, superseding
   the earlier blue request. Consolidate surfaces/palette per DESIGN.md.
10. Verify template buttons use their own prompts, plain Rerun preserves the chosen
    template, line skips survive rerun, and older snapshots cannot cause flicker.

## Implemented in the current uncommitted diff

### Capture / keyboard / review

- `hotkeys.rs`, main.rs and new web/views/shortcut-recorder.mjs implement pressed-key
  recording, readiness, session generations and focus/blur cleanup. Save registers
  before persistence; Cancel preserves existing registration. F1–F24, physical
  letters/digits and modifiers supported; IME/repeat/AltGr/unsupported keys guarded.
- The scoped WH_KEYBOARD_LL hook only stamps registered shortcut events and always
  calls the next hook. Native testing found injected WM_HOTKEY can arrive without
  a hook callback. The repaired recorder combines explicit provenance, active and
  recently closed recording intervals, retaining attribution until queue drain.
  An explicitly observed external registered key remains usable immediately.
  No general typed-text/key history is recorded. Temporary diagnostic prints removed.
- Idle capture drops old proof/target/undo/retry/history pointer and visible result
  before new prerequisites/capture, including failure paths. Busy/stale gates remain.
- Complete retained corrections can be edited after refused delivery. Changed-word
  left/right menus and full-document Edit correction work independently of paste
  eligibility. Core edits never renew spent replacement authority. Attempted history
  is retained; a fresh explicit Retry has its own attempt.
- Content-free replacement comparison booleans identify window/process/control/
  selection/text/document mismatch. No target or one-attempt guard was relaxed.
- Recovery text uses the configured shortcut. Shadow inset/maximize permission
  repairs address the previously observed minimum client-size discrepancy.

### Prompts / settings / rendering

- Built-in instruction overrides persist in profile data; shipped defaults retained
  separately. Reset fills the editor, Save persists, Cancel does not. Reset omits
  the saved prompt key rather than writing invalid null. Notes policy stays task-specific.
- Writing descriptions occupy the whole second grid row, pre-wrap normally. Whole
  correction textarea now has `.field` and was visually verified full width.
- Exact reqwest body values, /apply-template rendered prompt, tokenization, completion
  and /slots capacity are exposed in RAM-only inspection per writing run/chat turn.
  Context/Flash/device, arguments, backend properties/help and preserved advanced
  configuration are visible. MTP/draft is explicitly **not sent by Stet**; this is
  visibility, not an implemented MTP launcher. Sampling says **Last sent**.
- Rerun now retains captured template/task unless explicitly changed. Explicit
  strength overrides saved template; Settings selection stores rerunSelection.
  Extra-instruction/term edits retain the captured route. UI displays `Using: ...`.
- streamSequence plus mergeReviewSnapshot prevents older same-revision polling data
  from overwriting a newer stream. Shorter higher-sequence retry resets still work.
- Model-wire user content canonicalizes CR/CRLF to LF. Original bytes stay untouched;
  logical-break and protected-marker admission still reject flattened output.
  Chunk boundary separators retain original bytes. Tests compare logical line breaks,
  not a false requirement that all result separators use one encoding.
- Neutral palette is recorded in root DESIGN.md and applied to surfaces/OSD. Divider
  uses #383e46. Semantic diff/status colors remain. Native screenshot verified it.

### Edge cases / diagnostics

- Protected-term existing Unicode case-insensitive whole-word regression passed:
  Amr matches AMR/amr, preserves each original occurrence, excludes AMRish.
- New history test writes 201 entries and reopens: oldest whole record evicted,
  newest 200 retained, recording continues, newest long Unicode text byte-exact.
- HKCU Run `StetV2` still points to the missing former
  `D:/Projects/Software/Stet v2/target/release/stet-v2-desktop.exe --start-in-tray`.
  This is a stale Stet path after consolidation. UI shows actual/current commands.
  **No registry change or automatic takeover was performed.**
- An existing ambient-handle security test used numeric handle equality, which is
  unreliable across processes. Test-only process.rs repair compares actual file
  identity (volume/index), so numeric reuse cannot falsely report inheritance.
  Runtime handle allowlisting was unchanged; the focused test and final suite passed.

## Final automated checks — green

Logs under `.runtime/scratch/ui-state-review-2026-10-25/`:

| Check | Result | Receipt |
|---|---|---|
| cargo test --workspace --locked | **950 passed, 19 ignored, 0 failed** | final-rust-tests.log |
| Frontend Node suite | **224 passed, 0 failed** | final-web-tests.log |
| strict workspace/all-target Clippy | passed | final-clippy.log |
| cargo fmt --all -- --check | passed | final-fmt.log |
| Windows release candidate | built successfully | ready-release.log |

The two expected cargo rustc `-o`/`--out-dir` adaptation warnings are not failures.
After building the ready binary only tests/dev preview/docs changed, not shipped
runtime source. dev.html was regenerated from index.html and its suite passed.
Recheck task-scoped diff whitespace before commit. Whole-tree diff check historically
fails for the inherited core prompt CRLF change; do not repair that unrelated file.

## Native / integration evidence and remaining uncertainty

Passed on an owned Notepad fixture, not Codex:

- Registered F16 recorded without starting capture; Ctrl+Alt+K recorded/saved and
  became active. Cancel preserved old binding; conflict rollback preserved settings.
- Changed-word left click and right click opened actions; Keep original and full
  edit/save worked. Enter replacement verified four input events, receipt, clipboard
  restoration and Undo availability, with all target comparisons true.
- Writing expanded prompt occupied the full 535px row. Gray palette/divider and
  final full-width correction editor were visually inspected on native windows.
- Ready build cold shortcut loaded model and captured UIA source with **bare CRCR**:
  `First line has teh typo.\r\rSecond line is seperate.` Model wire used LF blank
  line and corrected result preserved it. Eligible complete result, no refusal.
  Older candidate sent raw CR and the model flattened it; admission correctly refused.
- While that complete eligible result was still open and unattempted, changed the
  owned Notepad selection to `I recieved another package today.` and pressed the
  registered Ctrl+Alt+K. Job advanced **1 -> 2**, new original/correction eligible,
  without Replace/Discard/other action on job1. This proves idle supersession.
- Native Dictation button and native plain Rerun both retained `capturedTemplate:
  dictation`; actual completion body began with the Dictation instructions.
- Exact request inspection showed /apply-template, /tokenize, /slots and actual
  completion JSON; original CR text and normalized generation message remain visible.

Partial/unverified:

- A subsequent CDP-driven loop over Notes/Existing Notes/Professional timed out after
  45s. Its receipt file is empty; do **not** claim all three native runs passed.
  At pause, read-only inspect showed **job2 revision14, idle, model Ready, eligible,
  capturedTemplate/task notes_existing**, and actual completion system began with
  Existing Notes instructions. All four template bodies have host regression coverage.
  Diagnose the loop's revision/wait assumptions or UI timing before repeating;
  timeout alone is not proof of a product hang. Professional native route remains open.
- Stream-order regressions pass; no complete live rerun flicker recording was accepted.
- Expanded request disclosure/footer reachability in the final native build still
  needs inspection. Prompt Edit/Reset persistence has automated evidence; finish any
  remaining bounded native matrix without repeating already demonstrated journeys.
- Codex replacement refusal was target_mismatch with **zero paste events**. Exact
  cause is still open. New content-free comparison checks should identify it after
  restart. Do not automate Codex/ChatGPT UI; request a manual owner check when ready.
- Broader mixed-DPI/editor/hardware, reliability, model semantic quality and installed
  release/update qualification remain open in docs/evidence/ui-review-2026-10-25.md.
  The selected Ling model's known quality misses are not fixed by routing changes.

## Runtime identities — two apps still running at pause

**Owner's OLD session:** PID **26388**, executable
`D:/Projects/Software/Stet/target/release/stet-v2-desktop.exe`.
Active profile: `C:/Users/Amrzr/AppData/Local/Stet/Verification/ui-state-review-2026-10-25`.
Owner has adopted this formerly synthetic profile; treat its history as user data.
CDP9222 helper: `.runtime/scratch/selection-ui/cdp.mjs`.
Review binding **F9**, silent F10, rewrite Shift+F9. Last inspected old job30 idle.
It does not contain the current fixes. Do not infer failed current source from it.

**Owned updated candidate:** PID **28480**, executable
`.runtime/scratch/ui-followups-2026-10-25/ready/stet-v2-desktop.exe`.
SHA-256 **88dab38122b07614516815e74ca48e2b02ff3dff8ed2c50e7bc70eea02fccd98**.
Three sibling helpers copied from existing target/release. Profile and WebView data:
`.runtime/scratch/ui-followups-2026-10-25/{profile,webview-profile}`.
CDP9223 helper `.../cdp.mjs`; launch `.../launch.ps1 -Binary ready/stet-v2-desktop.exe`.
STET_VERIFY=1 and owned STET_DATA_ROOT, history disabled, review Ctrl+Alt+K,
silent F17, rewrite F18, CPU/context8192/FlashOff. Ling selected, model loaded at pause.
Only this fixture app/profile may be used for synthetic mutations.

Owned Notepad fixture file:
`.runtime/scratch/ui-followups-2026-10-25/Stet follow-up fixture.txt`.
Native Window id199332 was observed, but re-inventory before reuse. Other Notepad
documents exist and are out of scope. Unsaved fixture content differs from disk.
Sky accessibility text was sometimes stale while screenshots were correct; do not
use stale document_text as replacement failure evidence.

## Cleanup actually completed before pause

Removed/restored **only exact matching values from our earlier own test fixture**
through the old app's native action bridge, after backing up config:

- Additional instruction `Synthetic state check: keep é and 👩🏽‍💻 exact.` -> empty.
- Removed protected term `State 🧪 مرحبا`; owner's protected `Stet` retained.
- Writing temperature 0.23 -> prior baseline 0.
- Chat single -> prior baseline conversation.
- F9 and all other owner configuration preserved; read back through inspect.

Backup: `.runtime/scratch/ui-state-review-2026-10-25/before-owner-fixture-cleanup.config.json`.
History SHA before and after identical:
`dba391f183ea0826cc8fa41d5e239e67812c3478094361f8695fdb3f096dccc6`.
No history record deleted or edited. Cleanup can mark old retained taskChanged;
the approved restart is intended to clear the old open review.

## Resume order

1. Re-read this handoff/current diff and revalidate processes/profile/HEAD. Do not
   duplicate healthy work or overwrite an immutable previously hashed candidate.
2. Finish bounded missing template/disclosure/stream checks, diagnose rather than
   assume the CDP loop timeout. Do not weaken marker/layout/replacement safety.
3. Update TODO/UI evidence accurately, separating automated, native, handler-driven,
   partial and owner-manual results. Main sections currently contain older counts
   and unchecked boxes; this handoff is the latest checkpoint, not full acceptance.
4. Stage explicit task paths, excluding inherited base prompt; task-scoped diff check,
   one task commit as Amr. If runtime source changes, rebuild to a **new** output path
   and repeat relevant checks; test-only/docs changes do not change ready binary bytes.
5. The owner already approved restart when ready. On resume, stop only path-verified
   Stet PIDs; use tested immutable executable plus three sibling helpers, keeping
   the owner's **same active profile** and F9. Set STET_VERIFY=1 with that data root;
   default launch uses another profile and is wrong here. Do not overwrite a live exe.
   Use dist/README.md/local publisher for final runnable artifact identity; no external
   release/publication is authorized. Re-read live config/shortcut/model state after launch.
6. Ask owner to manually test F9 supersession and Enter/Retry in Codex. Inspect the
   new replacement-check booleans if refused. Broader acceptance remains explicit.

No new task commit, dist publication, registry change, or owner-session restart was
performed in this paused handoff. The Codex goal is explicitly **paused**, not complete.
