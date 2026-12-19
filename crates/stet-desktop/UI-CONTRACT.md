# Desktop UI contract — Package 6 product surfaces

Status: execution contract, 2026-10-17. **Owner of this file:** the Lead (integrator).
Readers: the frontend lane (`web/**`) and the host lane (`src/**`). Neither lane may change
this file; a disagreement is resolved by messaging the Lead.

Authority: `docs/contracts/DECISION-BRIEF.md` decisions 12–23, `docs/contracts/MIGRATION-MAP.md`
(storage paths, per-surface ownership, settings destinations) and `docs/IMPLEMENTATION-PLAN.md`
§6. Where this file and those disagree, they win and this file is the bug.

The purpose of this contract is that two lanes can build the app at the same time without
inventing different names for the same thing. Every name below is frozen.

### Owner amendment — 2026-10-25

The owner's current requests supersede older read-only instruction and retained-review
restrictions in this document:

- Built-in strengths and templates support profile-owned name/instruction overrides.
  Their surfaces publish `defaultName` and `defaultInstructions` separately. Reset fills
  those defaults into the editor; Save persists the reset, Cancel leaves the profile alone.
  Built-in base tasks and their protection/layout policies remain fixed.
- Shortcut Edit records pressed keys in a short-lived focused-main-window session.
  Native registered shortcuts are intercepted during that session, including queued
  presses; Save/Cancel/blur never turn a recorded press into a later correction.
- A fresh idle capture supersedes the prior review and releases its native/undo
  authority before capture. Busy presses retain cancellation behavior. Explicit Retry
  still requires a new capture whose original exactly matches the saved original.
- Complete reviews remain editable after a refused delivery. An edit cannot renew
  spent replacement authority. Verified delivery records remain immutable. Whole-text
  editing uses `edit` with `{whole:true,text,revision}`; word edits retain their ids.
- `inspect.reviewBinding` supplies recovery wording. `modelRequests.{writing,chat}`
  exposes complete outbound JSON and server-rendered prompts in RAM, separately per
  run. Discard/Clear releases the corresponding view; no content logging is enabled.
  Hardware launch reports include exact non-secret arguments, actual server help,
  properties and startup probe requests. Chat exposes shared context/Flash Attention
  settings too, with the requested, resolved-launch, server-reported and `/slots`-measured
  values kept distinct; MTP and other preserved-only options are explicitly labelled
  unapplied. Sampling's legacy `effective` field represents the last request JSON, labelled
  **Last sent**, not backend-measured sampler behavior.
- `delivery.checks` contains content-free target comparison booleans to diagnose a
  replacement refusal. It grants no authority and never weakens target validation.
- Model request inspection is available from Help → About & Diagnostics, rather than
  in the Review or Chat workflow. It can contain selected text and chat messages.
- Frameless client bounds use no native shadow inset, and the main window may toggle
  maximize through Tauri's window permission. Native verification remains separately recorded.

### Owner amendment — 2026-11-01

- One failure is stated once. The Models page's alert line carries the failure sentence; the
  availability badge keeps the state word and carries a reason only when that alert does not
  already contain it; the app bar states the model fact and exposes the whole reason on hover.
  The model file line names the file and whether it exists, never the model's state. Welcome
  follows the same rule with its single status line.
- A message is centred in the review paper; a document is not. Only the states that carry no
  document (`empty`, `incomplete`, `rejected`, `cancelled`) centre their text. Provisional
  streamed output is the correction arriving, so it stays left-aligned and does not jump when
  the diff replaces it.
- The on-screen status keeps one apparent size on every display. Its size is declared in
  logical units, so a mixed-DPI desktop cannot enlarge it when the pointer moves between
  displays; only its position follows the work area.

---

## 1. Application shape

One window labelled `main` (current size is frozen: 760×560, minimum 620×480, work-area
clamped/centered as today). All product surfaces are **in-page views of that window**; the
window keeps the existing review behaviour. Views are switched by the frontend; the host
never renders.

```
review · history · settings · chat · about; welcome is the first-run view only
settings sub-views: General · Shortcuts · Writing · Models · Chat · About & Diagnostics
```

The window carries one 40 px app-owned title row (`#app-bar`, `decorations:false`) instead of the
OS title bar and any in-page masthead: Stet lockup, current view name, model status, then Help,
Minimize and Close on the right, drawn by the app. Close hides the window to the tray exactly as
the OS close button does; background completion must preserve that dismissal. A new accepted
operation or explicit tray navigation may reopen the window. Without a tray either close path
exits. Help opens About & Diagnostics. The row is the only drag region.

There is **no persistent tab strip** (the prototype strip is prototype screen navigation, §12).
A surface is reached from the tray (§7), from `stet://navigate`, or from a contextual control
in another surface: Review → Settings · Models ("Model settings"), Review → Chat ("Ask about
this text"), Settings · General → History ("Open History"), Chat → Review ("Back to proof").
Every secondary view (history, settings, chat, about) shows a back control in the title row that
returns to Review without discarding a proof; the control is hidden on Review and Welcome. The
same view ids are used by the tray protocol (§7) and by `inspect` state.

## 2. Where data lives

| Thing | Development | Production |
|---|---|---|
| Settings document | `<workspace>/.runtime/p3-desktop/config.v2.json` | `%LOCALAPPDATA%\Stet\V2\config.v2.json` |
| History | `<workspace>/.runtime/p3-desktop/history.v2.jsonl` | `%LOCALAPPDATA%\Stet\V2\history.v2.jsonl` |
| Diagnostics logs | `.runtime/p3-desktop/logs/` | `%LOCALAPPDATA%\Stet\V2\logs/` |
| WebView data | `.runtime/p3-desktop/webview` (unchanged) | deployment implementation is a later owner step |

Production selection is by build configuration, not by user setting. **Do not invent a
portable-profile UI in this pass.** On first run in development, if `config.v2.json` does not
exist and the old `settings.json` does, the host copies the old paths once (server + model)
and writes `config.v2.json`; it never deletes `settings.json`.

The settings document is the persisted `config.v2.json` shape: top-level `general`, `shortcuts`,
`writing`, `models`, `chat`, `backend`, `history`, `migration`. Schema version lives in the
document under `"schema"` = 1 and is written through `stet-store` (`Store::save`/`load`,
`DocumentSpec`). **The host does not invent new top-level sections**; unknown/unsupported
values are preserved where they were stored and are never executed. `migration` records
provenance from the retired V1 import and has no surface or action; it stays because existing
documents contain it. A later schema change must arrive as a `stet-store` `MigrationStep` from 1.

## 3. `inspect` payload (the state document)

`invoke("inspect")` returns one JSON object. **Everything that already exists keeps its meaning
and type.** Additive keys below are frozen for this pass; a lane that needs another key adds it
to this file's list in its handover and messages the Lead.

Existing (unchanged): `busy`, `job`, `revision`, `segments` (array of
`{id,text,original,restored,edited}`), `original`, `corrected`, `eligible`, `delivery`
(`{outcome,clipboard,proofConsumed,...}`|null), `undoAvailable`, `retryArmed`, `status`, `modelState`,
`server`, `model`, `pathsRevision`, `nativeReady`, `nativeError`, `diagnostics`,
`diagnosticError`, `hotkey`.

`delivery.proofConsumed` reports whether the replacement attempt spent the one-shot proof
authority. Pre-paste refusals where the host made no edit (`proofConsumed: false`) keep
the proof `eligible` for `Replace` and keep `Retry` hidden; refusals after target
mutation (`proofConsumed: true`, including `refused(stale_job)`) consume the proof and
offer `Retry`.

`edited` is display metadata only and is omitted for unchanged segments: it is true when the
owner replaced that change's own text through the edit action (`change(id, Some(text))`), false
for text the model corrected, and it never affects `text()`, `keep_all_original`, ids or
reconstruction. It exists so the diff legend's third swatch ("Edited") describes something real.

New keys:

```jsonc
{
  "availability": "Missing" | "Unloaded" | "Loading" | "Ready" | "Stopping" | "Error",
  "availabilityReason": "no server path" | "no model file" | "<engine error>" | null,
  "modelStatus": "<model fact only: loading/ready/error sentence, never an operation instruction>",
  "operationName": "<admitted worker action>",
  "operationPhase": "Loading model" | "Capturing selection" | "Correcting" | "Replacing selection" | "Closing review" | ... | null,
  "operationStartedAt": <epoch ms when the current operation began> | null,
  "lastFailure": {"operation": "<operation code>", "reason": "<owner-facing sentence>"} | null,
  "workerStopped": false,
  "rejected": {"job": 1, "code": "admission_layout_mismatch", "reason": "<owner-facing sentence>", "text": "<provisional model output>"} | null,
  // code is the typed admission subtype: _marker_ (a protected atom changed), _layout_
  // (line breaks changed), _syntax_ (formatted markup changed), and the remaining
  // protection/engine subtypes. The prose never contains the code.
  "routineLogError": "<bounded routine logging failure>" | null,
  "view": "review",                       // host's last-requested view (tray/startup)
  "settings": { /* the config.v2.json document, minus "migration" */ },
  "surfaces": {
    "tasks":     [{"id":"spelling","name":"Spelling Only","builtin":true,"available":true},
                  {"id":"full","name":"Full Correction","builtin":true,"available":true},
                  {"id":"rewrite","name":"Rewrite & Polish","builtin":true,"available":true},
                  {"id":"dictation","name":"Dictation Cleanup","builtin":true,"available":true},
                  {"id":"notes_prose","name":"Notes from prose","builtin":true,"available":true},
                  {"id":"notes_existing","name":"Edit existing notes","builtin":true,"available":true},
                  {"id":"professional","name":"Professional Tone","builtin":true,"available":true}],
    "strengths": [{"id":"spelling","name":"Spelling Only","builtin":true,"taskId":"spelling",
                   "instructions":"<the exact body text, so editing starts from the real text>"},
                  {"id":"full","name":"Full Correction","builtin":true,"taskId":"full","instructions":"..."},
                  {"id":"rewrite","name":"Rewrite & Polish","builtin":true,"taskId":"rewrite","instructions":"..."}],
    "templates": [{"id":"dictation","name":"Dictation Cleanup","builtin":true,"taskId":"dictation","instructions":"..."},
                  {"id":"notes","name":"Notes from prose","builtin":true,"instructions":"..."},
                  {"id":"notes_existing","name":"Edit existing notes","builtin":true,"instructions":"..."},
                  {"id":"professional","name":"Professional Tone","builtin":true,"instructions":"..."}]
  },
  "shortcuts": [{"id":"review","binding":"F9","mode":"panel","taskId":"full","conflict":null},
                {"id":"silent","binding":"F10","mode":"silent","taskId":"spelling","conflict":null},
                {"id":"rewrite","binding":"Shift+F9","mode":"panel","taskId":"rewrite","conflict":null}],
  "history": {"enabled":false,"count":0,"cap":200,"entries":[
    {"id":"<stable>","ts":0,"taskId":"full","strengthId":"full","delivery":"verified",
     "preview":"first ~120 chars of corrected","undone":false,"undoAuthority":false}],
    "detail": null},               // filled only while a detail view is open, null otherwise
  "settingsPaths": ["general.show_welcome"],        // every leaf settings_set accepts
  "settingsReadonlyPaths": ["models.shared_hardware.parallel"], // rendered, never settable
  "chat": {"available":true,"disabledReason":null,"conversationMode":true,
           "modelPath":null,       // null = inherit the correction model
           "messages":[{"role":"user"|"assistant","text":"..."}],"busy":false,
           "modelState":"Ready"},   // the chat backend's own state; inherited follows the correction process
  "update": {"currentVersion":"0.1.0","availableVersion":null,"stagedVersion":null,
             "signatureStatus":"unsigned","error":null,"busy":false},
  "tray":   {"available":true},
  "hardware": {
    "requested": {"device":"auto","gpu_layers":null,"flash_attention":"auto"},
    "launched":  {"status":"launched","device":"CUDA0","gpu_layers":null,"flash_attention":"on"},
    "observed":  {"status":"observed","layers_on_gpu":24,"total_layers":24,"placement":"gpu","fell_back_to_cpu":false,"live_gpu_active":true},
    "cpu_degraded": false
  },
  "chunks": {"count":1,"reason":null}     // last run's chunking, diagnostics only
}
```

Nulls are explicit; arrays are never null. The frontend must render from this document only —
it never reads files, never calls native APIs directly, and never computes a delivery verdict.

Frozen field details:
- `history.entries[].ts` is **milliseconds since the Unix epoch** (`stet-store` stores seconds;
  the host converts; the UI formats).
- `surfaces.tasks[]` publishes `{id,name,builtin,available,reason?,instructions?}`;
  `surfaces.strengths[]` publishes `{id,name,builtin,taskId,available,reason?,instructions,selected}`;
  `surfaces.templates[]` publishes
  `{id,name,builtin,taskId,available,reason?,instructions,selected}`. `selected` is true for at most
  one strength and one template and mirrors the persisted selection.
- `history.entries[].strengthId` is `null` when the stored record carries no strength (the history
  store records a task, not a strength). The UI renders `-` / "task only", never a fabricated
  strength; this is a documented limitation, not an error.
- `inspect.sampling` is `{writing:{requested:{key:number},effective:{key:number}|null,note?},
  chat:{...}}`: `effective` holds the values the engine actually applied on the last completed run
  for that scope (`null` = not measured yet; a `note` states an honest limitation such as a field
  the build does not vary). Settings render requested vs effective and say "not yet measured" rather
  than implying the requested number took effect. (This replaces the earlier `samplingEffective`
  idea; one key, one shape.)
- `inspect.hostWarning` is a string or null: a visible, non-blocking degradation notice from the host
  (e.g. a surface that could not refresh). The UI shows it in About & Diagnostics and nowhere else.
- `inspect.update`: `stagedVersion` is set **only** by a verified `update_stage` in this session;
  unverified/interrupted staging folders are reported separately as `pendingStaging: [version]` and
  `interruptedStaging`, never as a staged update. `phase` is one of `unavailable|idle|staged|
  restart-required|restarting|failed`; `installedVersion` is the pointer version (not the running
  binary); `restartRequired` is true only after a verified switch or rollback. `trustAvailable` is
  false when this build pins no release key. `availableVersion` stays null while no feed is
  configured, so the UI must not imply an update is available.
- `history.entries[].undoAuthority` is **always false**. History is read-only: the only undo is the
  Review proof's single-use token. The field exists so imported/legacy rows can be labelled, never
  to offer an undo from History. History may offer Copy (explicit user action) only.
- `history.detail` when open is exactly:
  `{"id","ts","taskId","strengthId","delivery","imported","undone","undoAuthority":false,
     "original","corrected"}` — the same names as the entry, plus the two texts.
- `surfaces.strengths[]` and `surfaces.templates[]` publish `instructions` (the exact stored text)
  so an edit action starts from the real body and can never blank a user's instructions.
- `chat.modelPath` replaces the old `usesSeparateModel` idea: `null` means inherit the correction
  model, a string means that path.
- Path shapes follow the persisted document exactly: `backend.executable` is an object
  `{"path":string|null,"unavailable":bool,"remapped_from_bundled_old_path"?:bool}`;
  `models.correction.path`, `models.chat.path` and `chat.modelPath` are plain strings or null with a
  sibling `unavailable` boolean; `models.recents[]` entries are `{"path","unavailable"}`. `paths_set`
  and `chat_model_set` write those shapes and recompute `unavailable`; the UI reads `.path` and
  `.unavailable`, never a bare string where an object is published. Path writers update only the
  path leaves, so the lifecycle leaves stored in the same scope survive a file change.
- `models.correction.{autoload,keep_loaded,idle_seconds}` and
  `models.chat.{keep_loaded,idle_seconds}` are settable through `settings_set`. `autoload` is
  correction-only: a Chat turn always loads its model, so there is no Chat counterpart.
  `idle_seconds` accepts whole seconds from 30 to 86400; a write outside that range is refused,
  while an imported stored value is clamped at runtime and published as the period that will run.
- The frontend shows a neutral loading state until the first `inspect` arrives; it never decides
  Welcome/Review from a missing `settings` object. If `inspect` keeps failing, it must leave that
  state and show a visible error with a retry instead of an open window that looks frozen.
  History search/filter is allowed as a purely client-side filter over `entries` (no action, no state).
- `operationPhase` and `operationStartedAt` are the only permitted source for "what is running and
  for how long"; elapsed time is measured, and no percentage is shown because none is measured.
- `lastFailure` is published for every failed operation and is what Models and Welcome render; the
  review surface additionally renders a refusal for the current job.
- `rejected` holds the provisional text of a refused correction for explanation only. It must be
  labelled as not accepted, must never be merged into the diff, and must never enable Copy corrected
  or Replace. The host clears it when a new correction starts or one is admitted.

## 4. Action vocabulary (the `action` command)

Existing actions keep their names and arguments: `choose_server`, `choose_model`, `load`,
`cancel`, `rerun`, `retry`, `undo`, `discard`, `replace`, `keep`, `edit`, `copy`,
`copy_original`, `copy_change`, `open_help` (whatever exists today). The `action` envelope is
`{name, job, args}`; `args` is free-form per action.

New actions (names frozen; host returns `Result<(), String>`):

| name | args | behaviour |
|---|---|---|
| `settings_set` | `{path:"general.show_welcome", value:any}` | dotted path into the settings document; rejects unknown paths and type changes; persists atomically |
| `settings_reset` | `{section:"general"\|"shortcuts"}` | only these two sections may be reset; never a `settingsReadonlyPaths` leaf, never user-created items, paths, `migration` or `history`; reported in `status` |
| `shortcut_set` | `{id, binding, mode, taskId}` | validate binding syntax and conflict; a conflict is **reported in `conflict` and not applied**; the three built-in ids are frozen, `custom-N` ids are the owner's |
| `shortcut_add` | `{binding, mode, taskId}` | create an owner-added binding; the **host** assigns `custom-N` so no surface can invent an id; refuses above 8 live bindings |
| `shortcut_reset` | `{id}` | restore the built-in tuple |
| `shortcut_remove` | `{id}` | remove an owner-added binding; the three built-in ids are re-bound, never removed |
| `strength_select` | `{id}` | writes `writing.default_strength` = that strength's id and clears `writing.default_template`; next capture uses it |
| `strength_upsert` | `{id?, name, taskId, instructions}` | built-in profile overrides and custom strengths; built-in task id stays fixed |
| `template_select` | `{id}` | writes `writing.default_template`; effective task = the template's task when set, else the strength's task |
| `template_upsert` | `{id?, name, instructions}` | built-in profile overrides and custom templates; no delete |
| `chat_model_set` | `{path: string\|null}` | writes `models.chat.path` (null = inherit the correction model); validates existence |
| `protected_term_add` / `protected_term_remove` | `{term}` / `{term}` | one protected-term list; trims, refuses empty; case-insensitive whole-term matches retain their original bytes, including overlapping matches |
| `additional_instructions_set` | `{text}` | `writing.additional_instructions` |
| `sampling_set` | `{scope:"writing"\|"chat", key:"temperature"\|"top_k"\|"top_p"\|"min_p", value:number}` | `writing.sampling` or `chat.sampling` |
| `sampling_preset` | `{scope:"writing"\|"chat", id}` | Explicit active-catalog sampling starting point, saved as one transaction. UI offers writing only. Does not select/download/load a model or establish quality. Invalid/retired IDs refused; existing settings change only on this action. |
| `paths_set` | `{server, model}` | validates existence; writes `backend.executable`/`models.correction.path`; marks unavailable paths |
| `recents_use` | `{path, kind:"correction"\|"chat"}` | picks a recent model path |
| `hardware_set` | `{key:"gpu_layers"\|"context_size"\|"flash_attn", value}` | requested value only; effective state reported separately |
| `model_unload` / `model_restart` | `{}` | stop / restart the owned backend |
| `download_start` | `{kind:"backend"\|"model", id}` | exact reviewed catalog ID only; empty proof, idle correction/chat and unloaded backend required. Receives, verifies and extracts owned files, then saves the selection without loading. Uses ordinary `cancel` with current job/operation. |
| `chat_send` | `{text}` | one chat turn on the chat model (or the correction model when no separate model is set); **never** injects input |
| `chat_cancel` | `{}` | cancel the running chat job |
| `chat_mode_set` | `{conversation:boolean}` | conversation vs single-response |
| `chat_clear` | `{}` | clear the in-memory conversation (not history) |
| `history_enable` | `{enabled:boolean}` | consent-gated; disabling stops recording and retains records |
| `history_clear` | `{}` | explicit clear: removes records and RAM undo, keeps files |
| `history_open` / `history_close` | `{id}` / `{}` | fills/clears `history.detail` with that record's original+corrected text (read-only view; the text exists in the webview only while open) |
| `update_check` | `{}` | reports the pointer/running version and an explicit unavailable state; no network and no feed |
| `update_stage` | `{archive}` | stage + verify a local update archive under the release policy; incomplete payloads, unsigned payloads without a pinned key, and non-newer versions are refused |
| `update_install` | `{}` | publish a verified staged update only when no correction, proof, chat or download is active; pointer moves only after `switch` verifies again |
| `update_rollback` | `{}` | publish the previous installed version under the release policy; no automatic rollback |
| `update_restart` | `{}` | spawn `stet-v2-update relaunch <root> --wait-pid <pid>`, then quit normally so the profile lease is released |
| `update_recover` | `{}` | refresh the read-only recovery report (interrupted staging, retained `current.new`); deletes nothing |
| `update_cancel` | `{}` | refuses honestly while no cancellable update operation exists |
| `welcome_dismiss` | `{}` | sets `general.show_welcome=false` |
| `open_view` | `{view}` | host records the requested view and emits §6 event |

Anything that would write user text, delete data, or inject input keeps its existing native
authority model. Chat has **no** native authority: it may copy to the clipboard only through
the existing explicit Copy actions.

History enabling saves the requested setting before granting recording consent. If the
history write fails, the host attempts to restore the previous requested setting and
reports any rollback failure. Disabling stops recording before saving the preference;
if that settings write fails, the error explicitly says recording is off. Existing
records remain intact in either case.

Recording is **off by default**. The journal's consent header determines whether
recording resumes. A settings preference alone cannot grant consent, including the
true default written by older builds. Enabled journals keep their state and entries.
Retention drops the oldest records as needed, within the configured entry limit
(200 by default) and an 8 MiB encoded journal limit.

Routine diagnostic events are always recorded, content-free. The content log is on by
default with text redaction on, and its four files form a fixed rolling window: when the
active file is full the oldest rotated file is deleted, the rest shift down and recording
continues, so the directory never exceeds 3 x 2 MiB. Nothing stops for size.

Download additions to `inspect`: `downloadCatalog` contains host-owned model/backend
IDs, display sizes and licence references; it never accepts frontend transport metadata.
The model entries include `recommended` and `candidate` booleans and an explicit
`samplingPreset`. Ling 3.0 tiny is the sole first-run recommendation and first catalog
entry; LFM3 1.7B (for lower VRAM) and Qwen3.8 2B/4B remain selectable. The recommendation never replaces
a saved model path or silently applies a sampler. A preset is a separate writing-only action.
`downloadBlockedReason` explains a settings write block before acquisition.
`download` reports `status`, `name`, `part`, `parts`, `totalBytes`, `receivedBytes`
and `error`. Status is idle/starting/downloading/extracting/verified/complete/cancelled/error.
Byte progress is transport progress; only complete verification and a successfully
saved selection yield `complete`. This never yields model `Ready`; Load still proves
template/tokenizer compatibility. Cancellation is checked during archive decoding
and bounded writes, and shares the selection lock. Retained files are never
silently cleaned up or reused as a complete installation.

## 5. Commands (outside `action`)

Unchanged: `inspect`, `action`, `clipboard_copy`, `set_diagnostics`, and the existing file
pickers. Additive commands, only if an action cannot carry the data:

| command | purpose |
|---|---|
| `save_edit` | submits `{job,args}` with the open editor's revision through the existing edit guards and waits for that worker operation to settle. The dialog keeps its draft open and displays any refusal. |
| `choose_update_archive` | native file picker for an update archive |
| `export_diagnostics` | opens its own native save dialog (rfd); exported text follows persisted `diagnostics.redact_text` (default true); no path is accepted from the webview |
| `open_logs` | opens the logs directory in Explorer (no deletion) |
| `open_project_link` | accepts only `support` or `releases`; opens the fixed project URL in the default browser on an explicit click; arbitrary URLs are refused |
| `window_command` | `{command:"minimize"\|"close"}`. The title-bar controls never depend on the optional webview window API. `close` hides to the tray and retains session dismissal through background completion, including after a status panel was shown without taking focus; it **quits** when no tray exists. Errors are displayed. |

`clipboard_copy` accepts `source:"chat"` for the last complete answer. It needs no job or
revision match and is not blocked by a running operation, because a finished answer is not
provisional evidence. Provisional streamed text is never copyable.

An incomplete review retains its original when loading or restarting a model. After a
successful load, Rerun uses that original. An admitted correction still guards model
changes. Load is disabled once a backend is Ready unless it degraded to CPU execution
(`hardware.cpu_degraded`), so CPU fallback can be retried after fixing GPU availability.
Repeating Load for the same running healthy configuration keeps that process, and Restart
explicitly starts a fresh one. The Models page identifies the configured choice as selected
and reserves “in use” for a Ready model.

Windows resume and device changes prompt a bounded check for CUDA devices the backend
used at launch. A confirmed missing device retires that process and publishes an actionable
model error. An inconclusive probe preserves the process. A process exit during a correction
is recorded as a server exit when the owned child's exit is available.

## 6. Events

`correct_each_line` is an explicit recovery action with empty arguments and the current job
snapshot. It is offered only for that job's `admission_layout_mismatch` on multiline text,
with a ready model and no active operation. The host independently checks the same gate.
It reruns the captured original line by line, preserving its exact LF/CRLF/blank separators,
task, protected terms and native target identity. Per-line and whole-document admission
remain mandatory. The UI explains that grammar across lines is not checked. It bypasses no
protection refusal.

Multi-line prose now routes whole-paragraph first so the model keeps cross-line
coherence, and automatically falls back to line-by-line (`"one per line"` in
`chunks.reason`) when a layout mismatch occurs; single-line selections keep the whole
route, and explicit `correct_each_line` recovery stays offered after a layout refusal.

`invoke`-based polling (`inspect` every ~300–500 ms) stays the state transport; do not add a
new event bus. Two events are allowed because they must cross the native boundary:

| event | payload | emitter |
|---|---|---|
| `stet://navigate` | `{"view":"history"}` | host (tray, startup, hotkey) → frontend switches view |
| `stet://notice` | `{"text":"..."}` | host → frontend shows a transient notice (conflict, save failure) |

## 7. Tray model

Tray mirrors the approved actions; it never invents independent settings. The menu follows the
approved design (`docs/design/ui-draft-proof-workbench.html`, Tray menu) and the V1 inventory:

```
Stet · <model status>              (header, disabled; e.g. "Stet · model not loaded")
Correct Text ▸ Spelling Only / Full Correction / Rewrite & Polish
                ─────
                Dictation Cleanup / Notes from Prose / Edit Existing Notes / Professional Tone
Copy last correction               (disabled until a correction exists)
Undo last replacement              (enabled only while `undoAvailable`)
─────
Open Stet                          → show + focus main, navigate review
Correction History                 → navigate history
Model ▸ Load model / Unload model / Browse GGUF… / Recent models ▸ (<file>; unavailable disabled)
Settings                           → navigate settings
Help & Diagnostics ▸ Check for updates / Open log folder / Copy debug info /
                      Stage update archive… / About & Diagnostics
─────
Run at Startup                     (check item; explicit verified V2 registration)
Quit
```

Rules: the header, enabled states and the startup check come from the same `inspect` state as
the UI; the tray never shows a capability a surface does not have. A Correct Text strength or
template item selects it through the same action the Review controls use (`strength_select` /
`template_select`), then captures without a task override, so custom entries behave exactly as
they do from Review. The strength/template list and Recent models are rebuilt when they change.
`Copy debug info` unconditionally copies the redacted diagnostics report (`redact = true`),
with no file dialog and never placing unredacted captured text or model output onto the
clipboard. `Run at Startup` uses the same verified explicit toggle as General settings;
inspection never transfers registration. Any submenu not listed
is not part of this pass.

## 8. Surface inventory (what each view must expose)

The controls below are the minimum. Labels are free; the data they read/write is frozen by §4.

- **Review** — existing behaviour, plus: strength + template selector for the next capture
  (dictation, notes, notes_existing and professional are the four template facets; "Notes" may present
  the "from prose / edit existing" pair as one grouped control),
  task-rerun notice ("template/task changed; rerun from original"), chunk/diagnostic line for
  the last run, and the existing inline diff actions, Copy corrected/original, Replace, Undo,
  Retry, Discard. Actions disabled during generation and on ineligible proofs.
  Enter accepts exactly what the Replace control would send whenever the Review owns the key —
  that is, every place except a text field, an open editor or confirmation, a focused
  button/link/menu item, and a changed word, which keep their own Enter. A press made while a
  correction is still arriving replaces once, when that same capture is ready, and never
  earlier or twice; a press that cannot be honoured yet says why in the status line instead of
  doing nothing.
- **History** — enable switch (off for fresh profiles, explicit consent text naming that
  original+corrected text is stored locally), count/cap, entries with task/strength/delivery,
  read-only detail view, explicit Clear history (also clears RAM undo), and the statement that
  disabling stops recording but keeps records.
- **Settings · General** — show welcome on startup, startup at login (preference only, with the
  side-by-side explanation), history summary + link, language/format-neutral copy.
- **Settings · Shortcuts** — every binding (review/silent/rewrite at minimum) with key, mode,
  task; conflict text from `conflict`; reset to default; explanation that silent mode is not
  semantic screening.
- **Settings · Writing** — strengths list (three built-ins + custom), template list (Dictation
  Cleanup, Notes, Professional Tone + custom), protected terms list with add/remove, additional
  instructions, sampling (temperature/top_k/top_p/min_p) with requested-vs-effective state.
- **Settings · Models** — server executable, GGUF path, recents, backend preference with
  requested/effective/capability state, advanced hardware (gpu_layers, context size, flash
  attention), load/unload/restart, `availability` with its reason stated once (owner amendment,
  2026-11-01), honest unsupported/inactive states.
  Startup choice (load the model / wait for the first shortcut) and the idle lifecycle (keep the
  correction model loaded, or release it after N seconds).
- **Settings · Chat** — conversation vs single-response, separate model paths (or inherit),
  distinct sampling, explanation that chat never pastes, disabled reason when unavailable. The
  idle lifecycle appears only for a separate chat model; an inherited chat shares the correction
  model's process and clock and shows no duplicate controls.
- **Settings · About & Diagnostics** — version, latest release page, local update staging with
  unsigned status, session diagnostic recording (off every launch), persisted text redaction
  (on by default), logs folder, diagnostics export, Ko-fi support button and limitations.
  The standalone `?` panel contains the same controls plus a direct Open Settings button.
- **Chat** — reading surface + single-line composer; Enter sends only while the composer owns
  focus; messages list; cancel; mode; "return to proof" affordance; never auto-pastes.

Styling: keep the approved Proof Workbench look (existing palette in `style.css`). No new
fonts, no external assets, CSP unchanged.

## 9. Constraints that must not be weakened

- Review is the only native edit authority. Chat and History never inject input; History is
  read-only and imported/legacy entries carry no undo authority.
- One correction transaction, one active proof, serialized commit/undo (existing behaviour).
- Streaming text can never be copied or replaced; actions require a complete correction.
- Switching task/template/strength invalidates previous commit intent and reruns from the
  captured original.
- Diagnostic recording is on by default and persists (owner amendment, 2026-11-01); it is a
  fixed rolling window (3 × 2 MiB) that deletes the oldest file instead of stopping. Captured
  text and model output still require an explicitly unchecked `diagnostics.redact_text`
  setting during `export_diagnostics`; tray `Copy debug info` always forces redaction on.
  Changing redaction does not rewrite existing files.
- No new dependency without messaging the Lead. External project pages open only after an
  explicit Support or Check for updates click; this does not stage or install an update.

## 10. Ownership matrix (this pass)

| Lane | Writes | Never writes |
|---|---|---|
| frontend | `crates/stet-desktop/web/**` | `src/**`, `Cargo.toml`, docs |
| host | `crates/stet-desktop/src/**`, `tauri.conf.json`, `build.rs`, `crates/stet-desktop/Cargo.toml` | `web/**`, root manifests, docs |
| core-tasks | `crates/stet-core/**` | desktop, manifests, docs |
| verify | `tools/verify/**`, `.runtime/verify/**` | application source, docs |
| release | `tools/packaging/**` | application source, docs |
| Lead | root manifests, `docs/**`, commits, gates | lane files |

## 11. Definition of done for the pass

1. `cargo build --release --workspace --locked` passes; `cargo test --workspace --locked`
   keeps the existing suite green (484+ tests) and adds the new tests each lane ships.
2. `cargo fmt --all -- --check` and strict workspace clippy pass.
3. The app launches and every view in §8 renders real state (verify lane screenshot evidence,
   inspected by the Lead).
4. A manual verification document lists every remaining owner check with exact steps and the
   observed/expected result — the only thing left for the owner to do.
5. No owner-physical gate in `docs/TODO.md` is claimed.
## 12. Visual reference and draft-only controls

Approved visual direction: `docs/design/ui-draft-proof-workbench.html`, its script
`docs/design/ui-draft-proof-workbench.js`, and the screenshots beside them
(`proof-workbench-desktop.png`, `proof-workbench-settings.png`, `proof-workbench-help.png`,
`proof-workbench-chat.png`). Port its appearance (spacing, palette, card/row shapes, red/green
diff rendering). **Behaviour comes from this contract and the brief, not from the draft.**

Controls present in the draft that are **not** product controls and must not ship:
`toggle-clean` (clean-view toggle — explicitly excluded by brief 19), the prototype tab strip that
switches prototype screens, and every sample-only affordance that pretends to load a model or write
a file. The prototype's sample history rows are illustrative; real history is empty until recording
is enabled and entries exist. There is no persistent tab bar anywhere in the product: the
prototype strip is screen navigation for the draft only, and product navigation is §1 (§7 tray
plus contextual controls).

The draft's Welcome screen becomes the real first-run view, shown only while
`general.show_welcome` is true: illustrative sample clearly labelled as such, a model-setup entry
point, the opt-in local-history offer, and Dismiss. It
must not block Review.

Development iteration: `web/dev.html` + `web/dev-mock.js` may exist for browser-only iteration
with a mocked `__TAURI__`; they are not referenced from `index.html` and never ship in the app root.

## 13. Manual test documentation (binding)

Every lane returns a **manual-checklist fragment** with its handover: surface, exact steps, the
observed result that means pass, and what an agent could not verify. The Lead compiles them into
`docs/OWNER-VERIFICATION.md`; a lane that leaves behaviour untested without listing it as a manual
check has not finished.
## 14. Seam rulings, 2026-10-17 (binding; resolved by the Lead from the coverage audit)

These resolve every question that could have made the host and frontend lanes build different
things. They are part of the contract.

1. **G1 — model state has one truth.** `availability` + `availabilityReason` is canonical for the
   header badge and the Models page. `modelState` is kept only as a derived compatibility field for
   the existing Review view and must be computed from the same source; a host test asserts they
   cannot disagree. New surfaces read `availability`.
2. **G2 — history detail is served by the state document.** `inspect.history.detail` is `null`
   normally and is filled by `history_open {id}` with that record's original and corrected text,
   task/strength/delivery, timestamp, `undone`, `undoAuthority` and `imported`; `history_close`
   clears it. The text is in the webview only while the detail is open. There is no separate
   command.
3. **G3 — `settings_set` accepts only shipped schema leaves.** The host publishes the accepted list
   as `inspect.settingsPaths` and the rendered-but-not-settable list as
   `inspect.settingsReadonlyPaths`. Strengths, templates and protected terms are never set through
   `settings_set`; they have their own actions. The list **excludes every dedicated-action leaf**:
   `history.requested_enabled` (consent must go through `history_enable`),
   `diagnostics.content_recording` (owned by `set_diagnostics`), `chat.session_mode`
   (must go through `chat_mode_set`), `writing.default_strength`/`writing.default_template`, all model
   path leaves, `models.recents`, and every `settingsReadonlyPaths` entry. A `settings_set` on one of
   those is refused with a typed error rather than silently bypassing its owner action.
4. **G4 — one persisted strength, template overrides.** The persisted V2 selections are
   `writing.default_strength` (a strength id string) and `writing.default_template` (a template id
   string or null); `strength_select`/`template_select` write them and the *next* capture uses them.
   `writing.default_task` is the historical provenance leaf (V1 `streaming_strength`, stored as a
   `{v1_value,resolved}` object): it is **read-only**, never written by a selection action, and the
   host may derive the initial `default_strength` from it once when the document has no V2 selection.
   The next capture's task is the template's task when `default_template` is non-null, else the
   strength's task. An in-flight proof keeps its captured task; changing the selection after a
   capture invalidates commit intent and requires a rerun from the captured original. A hotkey
   binding's `taskId` overrides both for that invocation only.
5. **G5 — advanced keys render read-only.** Displayed with a short reason, never settable this
   pass, listed in `settingsReadonlyPaths` using the exact persisted leaf names:
   `models.shared_hardware.{threads,batch_size,ubatch_size,threads_batch,parallel,kv_cache_type_k,
   kv_cache_type_v,mtp_enabled,mtp_max_draft,mtp_min_draft,mtp_p_min,rope_freq_base,rope_freq_scale}`,
   `models.chat.hardware_overrides.*`, `history.limit`, `writing.large_selection_warning_words`,
   `inference.*`. They stay in the document (never silently dropped); an "unavailable" state is
   shown rather than hiding them.
6. **G6 — partial state must not throw.** Every view renders with any contract key null/missing
   (placeholder + disabled control, no exception). The host still guarantees all keys by the end of
   the pass; both are tested.
7. **G7 — templates are upsert-only this pass.** `template_upsert` adds/edits custom templates;
   built-ins are read-only; removal is a documented limitation (no destructive path this pass).
8. **G8 — chat has its own model and sampling paths.** `chat_model_set` writes
   `models.chat.path` (null = inherit the correction model) and `inspect.chat.modelPath` mirrors it
   — there is no `usesSeparateModel` field; `sampling_set` takes `scope: writing|chat` and writes
   `writing.sampling` or `chat.sampling`. `models.chat.hardware_overrides` stays read-only.
9. **G9 — diagnostics stay a global command.** `set_diagnostics` remains the switch and now also
   persists `diagnostics.content_recording` (default true), so the next launch resumes. Rotation
   is a rolling 3 × 2 MiB window that deletes the oldest file. The independent persisted
   `diagnostics.redact_text` leaf defaults to true and uses `settings_set`.
10. **G10 — Help keeps navigation and explicit project links.** `open_help` opens About &
    Diagnostics with a direct route to Settings. Support and Check for updates invoke
    `open_project_link` with the fixed `support` or `releases` target. The native host owns
    both HTTPS URLs and rejects arbitrary targets; rendering Help makes no network request.
    Check for updates opens the latest release page for a manual check. `update_check`
    refreshes local update state; archive staging/install remains a separate explicit action.
11. **G11 — the silent binding's task is the one silent mode uses.** It is shown on the Shortcuts
    page and used by the silent invocation; tray "Correct" uses the persisted default strength.
12. **G12 — spelling has its own body; Notes-from-prose uses structured generation
    (2026-10-18 owner decision).**
    (a) `spelling` uses the review's own Spelling Only wording **SOL-S1** (extracted by script from
    `PROMPT-ENGINEERING-REVIEW.md` §SOL-S1, never hand-typed). The pre-existing V1 dictation body
    keeps its own task id `dictation` for the Dictation Cleanup template. The three strengths are
    therefore `spelling`/`full`/`rewrite` and the four templates map to
    `dictation`/`notes_prose`/`notes_existing`/`professional`.
    (b) The owner selected structured Notes from prose while protected source text stays exact
    (`docs/DECISIONS.md`, 2026-10-18). `notes_prose` is available for the built-in route only and uses
    the separately identified `WRAP-V2-NOTES-1` wrapper and admission mode: headings/bullets may be
    inserted while protected atoms remain exact, once and in order, and XML syntax is retained.
    Ordinary correction, existing-notes editing and custom/custom-template routes keep the in-place
    layout contract; a custom instruction cannot authorize structure. The earlier 2026-10-17
    “unavailable” ruling is superseded and retained only as history. Availability is not model,
    task or human quality acceptance.
13. **G13 — path leaves have one shape** (see §3 field details): persisted document objects/strings;
    the host recomputes `unavailable` on every set and never persists a bare string in place of an
    object. A settings document that disagrees is refused as invalid rather than silently coerced.
14. **G14 — reset is deliberately narrow.** `settings_reset` supports only `general` and
    `shortcuts`. It never resets `migration`, `history`, `backend` or `models`, never touches model
    paths, protected terms, custom strengths/templates, recents, or any `settingsReadonlyPaths` leaf.
    Reset buttons exist only on those two pages; everywhere else the UI shows no reset affordance.
15. **G15 — invalidation is structural, not a soft flag.** The captured proof carries the task id
    (and template/strength) it was produced with. Replace/rerun gate on that captured identity versus
    the current selection, so no later worker settle can re-enable Replace for a proof captured under
    a different task. Changing task/template/strength, protected terms or additional instructions
    invalidates commit intent and the notice names what changed; changing a display-only or sampling
    leaf does **not** invalidate an existing verified proof (it applies to the next run).
16. **G16 — update state means verified.** `stagedVersion` only after a verified stage; unverified
    staging folders are `pendingStaging` with a note; `availableVersion` is null this pass.
17. **G17 — tray Models includes Recents** (Load model / Unload model / Browse GGUF… / Recent
    models), per §7.
18. **G18 — the prototype tab strip and the legacy tray menu are corrected.** The shipped build
    carried the prototype tab strip, which §12 excludes, and a tray menu that did not match the
    approved design. Product navigation is §1: the tray, `stet://navigate`, contextual controls,
    and the title row's back control on every secondary view; there is no persistent tab bar. The tray is the
    §7 menu with its header, enabled states, startup check, strength/template list and recents
    derived from the same `inspect` state as the UI, rebuilt when those lists change. This is a
    correction of the shipped build, not a new feature.
19. **G19 — model lifecycle is stored policy, not a countdown.** The idle clock belongs to a
    loaded process: it starts when the backend becomes `Ready`, restarts on use, and restarts when
    its policy changes. An open proof defers release but does not pause the clock. A Chat that
    inherits the correction model shares that process and clock; a separate Chat backend has its
    own. Chat availability means "a turn can start", not "the backend is loaded", and
    `inspect.chat.modelState` reports the chat backend's real state. Manual Unload and Restart stop
    both backends. A cold capture snapshots selection before loading or presenting a window. If
    selection capture/protection fails, it still loads the configured correction model and then
    reports the separate capture failure; cancellation prevents or stops loading. Startup autoload
    uses the ordinary `load` request, and `STET_VERIFY=1` suppresses
    it. The UI shows the stored choice and the period; it never invents a countdown or a release
    time it cannot observe.
## 15. Verification hook (host-only, 2026-10-17)

To let the verification lane screenshot every surface honestly without injecting input, the host
supports a verification-only mode. It is inert unless `STET_VERIFY=1` is set:

| variable | effect |
|---|---|
| `STET_VERIFY=1` | enables the two overrides below and logs one stderr line that verification mode is active |
| `STET_DATA_ROOT=<dir>` | uses that directory as the data root instead of the §2 development/production path |
| `STET_VERIFY_VIEW=<view>` | sets the initial `inspect.view`; accepted: `review`, `history`, `chat`, `about`, `welcome`, `settings`, `settings.general`, `settings.shortcuts`, `settings.writing`, `settings.models`, `settings.chat`, `settings.about` |

Rules: no other behaviour changes, no network, nothing is written outside the overridden data root,
and the app must behave exactly as today when `STET_VERIFY` is unset. `STET_VERIFY=1` also
suppresses the startup model load, so a verification run never launches a model on its own. The
frontend opens the view
named by `inspect.view` on boot (including a settings sub-view) and accepts the same ids from
`stet://navigate`. This hook is documented as verification tooling, not a portable-profile feature.

## 16. Review repairs — 2026-10-18

These corrections retain the approved product and native policy:

- `inspect.clipboardRecovery` reports an unresolved prior clipboard snapshot.
  `clipboard_restore` requests guarded explicit restoration; `clipboard_keep`
  explicitly releases the prior snapshot and retains the current clipboard.
  Both run through the serialized worker and normal busy/job gates. A newer
  copy wins; deferred ownership is not reported as restored/released.
- `chat.error` and `chat.stream` expose failure and display-only partial output.
  The host freezes selected source for a conversation, routes its own cancellation
  token through loading/inference and clears old turns when source changes.
  Chat never gains document/clipboard authority.
- Shortcut changes register before saving and roll back OS registration when
  persistence fails. Stored historical shortcuts also reach the pump. `conflict` reflects
  the actual registered binding, not merely the stored ID. Pending/unregistered
  keys must never be presented as active.
- Stored default selection is resolved before default merging, with exact row
  IDs/bodies preserved. Disabled or unsupported grammar/schema rows retain their
  data and publish an unavailable reason; preparation/selection enforces it.
- Config fallback after unreadable/unknown shapes is read-only. Failed settings
  writes restore live values. GPU-layer/flash-attention settings are preserved but
  inactive until the launcher implements them. Invalid context/sampling values
  are refused rather than rounded or clamped.

The [review report](../../docs/evidence/rewrite-review-2026-10-18.md) distinguishes
remaining approved behavior from qualification gaps. These fixes do not accept
the remaining release gates.

### Follow-up review

- `keep_all {revision}` restores the exact captured original through the serialized
  edit gates. It requires a current complete, unattempted, uncancelled proof and
  matching job/revision. It accepts no arbitrary text and preserves change IDs.
  Ordinary edits retain their existing protection and ambiguity checks.
- Contextual Never change term appears only for a single identifiable original
  term within the existing length limit; phrases/punctuation-only changes are
  ineligible. The full protected-term settings editor remains separate.
- `clipboard_copy` accepts `source: "history-original" | "history-corrected"`
  with `historyId`, alongside current job/revision. Only that exact open record
  supplies text; caller selection cannot substitute it, and no live review text
  is required. Closing/changing the detail revokes the record's copy admission.
- Edit/menu requests retain the job/revision that opened them. Failed saves keep
  drafts and cannot claim success. Cancelled confirmations cannot reuse an old
  acceptance result. Chat dispatch waits for host acceptance before clearing its
  submitted draft and blocks duplicate pending submissions.

## 17. Capture press navigation and review focus — 2026-11-22

- A panel press that captures text (`capture`, `retry_capture`, `load_on_capture`, including the
  tray's Correct Text items) selects Review when the worker accepts the press, not when the work
  settles. The press's answer — a correction, a refusal, a retry, or the result of a model load it
  started — is on Review whenever the window comes forward, never on the settings page the owner
  left open. Silent mode does not navigate (it may still apply its correction in place in the
  target document — see the silent-correction paragraph below), and a navigation the owner
  makes after the press is not overridden.
- A refused capture that produced no correction states its reason in the Review refusal banner
  ("Nothing was applied") as well as the status line, because that surface is where the press
  arrives.
- The review pane never paints the accent focus ring. Neutral focus after a capture is bookkeeping
  for Enter/Copy, and a document-sized outline around the pane reads as a yellow border around the
  window: `.review-document:focus-visible` is explicitly unstyled, and programmatic neutral focus
  requests no visible ring.

### Remaining implementation — 2026-10-18

- While a correction is running, `streamSegments` contains plain generated text.
  A `pending` source suffix appears only for an exact unchanged source prefix;
  changed text does not claim an inferred alignment. Polling does no full diff.
  It has no change IDs or edit authority.
  The complete result still passes normal admission before any action is enabled.
  A completeness retry resets presentation to the exact completed-chunk prefix.
- Built-in Notes from Prose uses the owner-approved `WRAP-V2-NOTES-1` wrapper.
  Headings/bullets may be generated while protected atoms remain exact, once and
  in order, and XML syntax is retained. Other/custom routes retain their layout
  contract. This supersedes earlier Notes-unavailable records without changing
  frozen evaluation case text or historical results.
- Shortcut task IDs may name built-ins or exact stored custom strength/template
  rows. Inspection adds `taskName`, `taskKind`, `taskAvailable` and `taskReason`.
  Missing, ambiguous, disabled, empty and unsupported rows refuse before capture.
- Silent corrections report through the Proof Workbench non-activating on-screen status
  window (the same `stet-lockup.svg` wordmark, rule divider, flat 7 px square status lamp and
  regular-weight Segoe UI message as the app chrome, inside a content-hugging framed card;
  no colored edge stripe, gradient or halo). A changed, admitted result is applied in place through the
  same guarded native replacement as Review's Replace, and the card reports success only
  after read-back verification. A replacement refused before any paste falls back to one
  clipboard copy and says so; an unverified paste asks the owner to check the editor. An
  unchanged result reports “No changes found.” and releases the proof without touching the
  document or clipboard. Silent mode never mints undo authority. Failure to create or
  render the status window falls back to the visible main status path.
  DOM acknowledgment is not physical display/focus acceptance. The card keeps its logical
  size and is positioned at the bottom center of the physical work area under the pointer.
- GPU layers accepts `null` for Auto or an unsigned 32-bit number; flash attention
  accepts `"auto"`, `true` (On), or `false` (Off). Dedicated hardware actions require
  an unloaded backend and no active proof or chat operation. Stored V1 sentinel
  values retain their provenance and resolve through the documented V2 launch
  policy. Engine diagnostics identify requested flags, not measured GPU usage.
- `startup` adds `requested`, nullable `effective`, `status` and `reason` to
  inspection. Effective means a matching registration with a usable launcher;
  Windows policy and actual login behavior remain physical acceptance. Read,
  launch and General reset never register startup. General reset retains
  the existing startup preference. Explicit `settings_set` of
  `general.startup_requested` reconciles only the V2 Run value, verifies readback,
  then saves settings. Failures attempt guarded rollback and report uncertainty;
  foreign values are preserved. These checks are not an atomic registry CAS.
- Installed startup commands follow `current` through the updater, forwarding
  only `--start-in-tray`. The main window begins hidden for that flag; tray
  creation failure shows it. Settings and tray project registration rather than
  treating a stored request as registration. Normal launches stay visible.
# Review edit provenance

Saving a whole-document edit preserves the existing model/manual label when a
change retains the same original range and replacement text. New or altered
changes are marked manually edited; merged or split diff ranges are conservatively
marked edited. The label is presentation metadata and does not grant edit authority.
Removed text is red and struck through; the replacement is green for a model
suggestion or blue when manually edited.
