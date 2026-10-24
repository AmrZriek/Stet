# REA Notion clipboard trace and comparison with Stet V2

**Checked:** 2026-10-07 (Asia/Dubai)  
**Workspace:** `D:\Projects\Software\Stet v2`  
**Git snapshot:** `2ae2a48d1b57`; 139 status entries were present before this report was created. Findings describe the inspected working tree, including its uncommitted state, rather than claiming that every inspected file matches HEAD.

## Finding

REA is relevant as a **target-specific investigation method** for Stet’s Electron compatibility work. It is not a replacement for Stet’s generic capture-and-replace implementation, and the Notion case does not explain Stet’s recorded `materialization_timeout`.

The case study traces Notion Desktop’s page-facing clipboard API through Electron IPC to the main-process clipboard writer. It also explains how Notion associates copied HTML with structured block data kept in a local Notion-side cache. Stet instead captures a selected text range through Windows UI Automation, corrects text, then uses a guarded Windows clipboard transaction and one paste chord. Those designs meet different needs.

The clearest potential use is investigative: if Notion is an intended Stet target, use this method to establish what Notion’s clipboard and paste paths actually do on a specified app build before proposing app-specific support. The published case is not a live Windows compatibility test, does not enumerate every Windows clipboard format emitted by Notion, and does not prove that Stet works in Notion.

## Scope and evidence method

I followed the active-document authority order in [DOCUMENT-MAP](../DOCUMENT-MAP.md): product contracts and decisions, then the implementation plan and reuse strategy, then STATUS/TODO and their evidence. I reviewed the Phase 2 scope/checkpoint and the current Phase 3 journey record, plus the production desktop/native code that captures, copies, and replaces text. I also read the supplied REA case study, current REA repository documentation, and Electron’s clipboard API documentation.

The REA case study identifies **Notion Desktop 7.6.1** and says the application package is `app.asar`. It identifies its analysis as **REA 4.1.0** and says the virtual clipboard/Markdown module assets were cached on **2026-07-13**. The current public REA `package.json` also reports version 4.1.0 at the time checked. These are versioned observations; they do not establish current Notion behavior for another app build.

This is a full trace of the path the published case documents, cross-checked against the Stet source and progress records. It is not a fresh REA run against a local Notion installation: this shell has no `rea` command, no REA MCP tool is connected, and I did not install or configure anything. I did not inspect a local Notion package, attach to a running Notion process, operate a Notion document, build Stet, or run tests. Where the public case stops short of runtime proof, I mark that boundary below.

## 1. What the REA/Notion case traces

### Notion copy call path

```mermaid
flowchart LR
  A[Notion editor page] -->|clipboard.write(data)| B[Exposed window.__electronApi]
  B --> C[Preload invokerInMain wrapper]
  C -->|ipcRenderer.invoke| D[notion:clipboard:write]
  D --> E[Main-process ipcMain.handle wrapper]
  E -->|isNotionWebContents sender check| F[Electron clipboard.write(data)]
  F --> G[System clipboard: text and HTML shown by case]
```

The published trace supplies these steps:

1. The page sees a `clipboard.write(data)` method exposed through `window.__electronApi.clipboard`.
2. In the tab preload, the method is created through `invokerInMain` with the channel `notion:clipboard:write`.
3. `invokerInMain` delegates to `invokeInMainAndReturnResult`, which calls `ipcRenderer.invoke(channel, ...args)`.
4. In the main bundle, a wrapper registers an `ipcMain.handle` receiver for the same channel.
5. The receiver checks the sender with `isNotionWebContents(event.sender)`. For an accepted sender, it calls Electron’s `clipboard.write(data)`.
6. The page describes the system clipboard payload as text and HTML. The supplied example represents the HTML as a paragraph plus a Notion copy identifier comment.

REA’s static analysis locates the exposed API and an `invoke` call with source offsets in the minified preload. The case then follows the wrappers, resolves the literal channel, and finds the matching main-process handler. The published excerpts are simplified and omit unrelated code; they are not a complete dump of either bundle.

### How the copied block keeps Notion structure

```mermaid
flowchart LR
  A[Copy Notion block] --> B[Write text and HTML]
  B --> C[HTML contains a copy ID]
  C --> D[Notion keeps structured block data locally under that ID]
  D --> E[Paste reads the ID from HTML]
  E --> F{Matching local entry?}
  F -->|Yes| G[Restore structured Notion block data]
  F -->|No / stale| H[Use text and HTML only]
```

The case’s diagram puts `text/_notion-blocks-v3-production` under **data saved locally by Notion**, keyed by the copy ID. It does not show that this name is a registered format on the Windows system clipboard. The case says that a matching ID restores the block data; a stale entry falls back to text and HTML. The example ID and payload are illustrative.

The page also contains separate saved-module examples for Markdown tables and a SQLite IPC handoff. Those are distinct paths. They do not add steps to the clipboard-write route above. In particular, the SQLite example is not evidence about clipboard delivery or Stet’s replacement transaction.

### What REA contributes to this trace

REA is the analysis tool; Notion is the application being traced. The case demonstrates a useful sequence: analyze the supplied ASAR, inspect the returned graph and source locations, follow wrappers until a stable literal IPC channel connects renderer and main process, then inspect the actual destination call. It combines static bundle findings with separately executed extracted-module probes for the clipboard cache and Markdown parser.

The case explicitly limits those findings: the module probes ran in small harnesses, not in a captured desktop session. Its clipboard cache evidence is tied to cached web assets, separately versioned from the Notion Desktop package. The official REA guidance likewise says static preload/contextBridge/IPC relationships are syntax observations; it cautions against inferring runtime reachability or policy enforcement from static analysis. A unique literal IPC channel can support a pairing, while dynamic or ambiguous channel expressions remain unresolved.

REA’s current public docs describe static JavaScript/Electron application mapping and evidence records. Its passive Electron Inspector observation is a different capability: the current docs say it records script locations and execution-context lifecycle, not IPC activity or which modules executed. Do not conflate static source tracing, passive runtime attachment, and a real user-driven copy/paste observation.

The current REA README lists macOS/Linux host requirements and describes Windows x64 separately as experimental Ghidra P0 support. It does not clearly promise the static ASAR workflow on Windows. If using REA operationally from this Windows Stet workspace, verify the supported host for that workflow first.

## 2. Stet V2 implementation trace

### User action through capture and correction

```mermaid
flowchart LR
  A[User selects text in another app] --> B[F9 / capture action]
  B --> C[NativeSession checks foreground target and process]
  C --> D[UIA sidecar captures selected text and complete document]
  D --> E[Stet binds range, control, process, focus and input identity]
  E --> F[Full Correction engine processes captured selection]
  F --> G[Completed proof is reviewed and may be edited]
  G --> H[User chooses Copy or Replace]
```

In the desktop worker, capture is accepted only after the model is Ready. `NativeSession::capture` records the foreground window/process, waits for the trigger key to be released, and asks the UIA sidecar for the selected range and document. It refuses a missing, password, empty, multiple-range, incomplete, or inconsistent selection. The captured token binds process identity/start, window/control identity, selection range, original text/document, and focus/input epochs. The source explicitly sets `CaptureMethod::Uia`; the production path inspected here does not take Notion’s page API or read its clipboard to capture text.

The worker passes the captured selection text into the Full Correction path, admits only complete/reconstructed output for review, and preserves the captured original as the recovery source. The user-visible Copy command and native Replace are separate actions. The UI cannot turn streamed partial output into replacement authority.

### Explicit Copy is not Replace

Stet’s explicit Copy command publishes the selected corrected or original text as Unicode text, publishes its clipboard privacy markers before text, and reads back the Unicode text to check the result. It requires the application’s owned window handle. This is a user-requested persistent copy operation; it does not attempt to restore the prior clipboard. The code path does not publish Notion’s HTML or a Notion block identifier.

### Native Replace transaction

```mermaid
sequenceDiagram
  participant UI as Stet review UI
  participant N as NativeSession
  participant U as UIA sidecar
  participant C as Clipboard helper / owner
  participant T as Target editor
  UI->>N: replace completed proof once
  N->>N: consume job; check identity, limits and expected document
  N->>U: re-observe target, selection and document
  N->>C: snapshot current clipboard before mutation
  C-->>N: detached supported formats or typed refusal
  N->>C: publish delayed CF_UNICODETEXT plus privacy/identity markers
  N->>U: final target validation
  N->>T: one Ctrl+V chord
  T-->>C: request delayed Unicode render (receipt means read)
  N->>C: settle and conditionally restore prior clipboard
  N->>U: read back complete document
  U-->>N: exact expected document or uncertain/refused outcome
  N-->>UI: delivery and clipboard settlement reported separately
```

The inspected source does the following:

1. The UI worker consumes a complete proof’s replacement text once and marks the operation attempted. A second Replace is refused.
2. `NativeSession::replace` consumes the captured target authority and checks the job, cancellation, empty/oversize output, expected full-document reconstruction, target focus, and a fresh UIA observation of the same selected range/control/document before starting the clipboard transaction.
3. `PasteSession::begin` starts an owned clipboard session. Before writing, the helper snapshots the prior system clipboard. The supported detached representations include Unicode text and locale, ANSI/OEM text, HTML Format, RTF, DIB/DIBV5 and file drop, plus Stet’s privacy/identity markers. An unrecognized/private representation is refused rather than guessed at. The aggregate cap is 32 MiB; the helper’s materialization budget is 1,000 ms. A delayed clipboard provider that does not render within the budget yields a typed refusal before Stet mutates the clipboard.
4. The snapshot is retained for guarded restoration. Stet then publishes only delayed-render `CF_UNICODETEXT` for the corrected replacement, together with privacy and transaction-identity markers. It deliberately does not publish an HTML representation or Notion’s local block ID. The delayed render is used so Stet can observe whether a paste consumer requests the text; this read receipt does not prove that the edit succeeded.
5. Stet re-observes the target, then admits one Ctrl+V chord only while the captured target/range remains valid and the transaction is still eligible. It does not blindly replay a paste after uncertain input.
6. Settlement restores the old clipboard only if the live clipboard still belongs to this Stet publication and the sequence/identity checks authorize it. A newer user copy wins. Failure, deferred settlement and uncertainty remain distinct outcomes.
7. The native sidecar reads back the complete target document. Exact expected replacement is reported as verified only when the required receipt is also present; otherwise the code keeps an uncertain/no-receipt result. Clipboard settlement and target delivery are reported separately.

Stet’s current implementation is therefore **target-agnostic at the Windows UIA/clipboard boundary**. It has a known list of safely duplicable formats and strict refusal behavior. It does not call Notion’s Electron IPC channel, read Notion’s internal cache, or synthesize Notion-specific HTML.

## 3. Direct comparison

| Concern | Notion + REA case | Stet V2 | Consequence |
|---|---|---|---|
| Main purpose | Notion’s own copy/paste preserves its application-specific block structure; REA explains how its packaged app routes the copy call. | Correct selected text in other applications and make one guarded replacement or explicit recovery. | REA informs investigation; it is not a Stet runtime dependency. |
| Capture boundary | Notion editor/page code chooses the clipboard data. | Stet asks UI Automation for a real selected range and complete document. | A clipboard API trace does not establish UIA selection support. |
| Inter-process path | Renderer → preload/contextBridge wrapper → Electron IPC → sender-checked main handler → Electron clipboard API. | Stet host → isolated UIA sidecar; separately, a native clipboard helper/owned OLE STA handles snapshot and publication. | The IPC route is specific to Notion’s packaged implementation; Stet’s route is a Windows OS integration contract. |
| Published data | The case illustrates text and HTML, with a Notion copy ID embedded in HTML. Notion’s structured block data is described as locally cached. | Replace publishes delayed Unicode text plus privacy/identity markers. Explicit Copy publishes Unicode text. | Stet can restore a prior supported HTML clipboard, but it does not send corrected HTML or recreate Notion block metadata. |
| Structure recovery | Notion can look up the copy ID in its own local data and restore a matching block; stale IDs fall back to text/HTML. | Stet reconstructs corrected text at the original selection range and validates the resulting full document. No rich document model is captured in this path. | The Notion cache is not a reusable generic formatting solution for Stet or other editors. |
| Failure/safety model | The case shows a sender check and a matching-ID condition. It is not a full test of Windows clipboard races, Stet’s restoration contract, or a real desktop user journey. | Explicit process/control/range identity, one-attempt admission, bounded helper, clipboard sequence/nonce checks, guarded restoration, typed refusal, and readback. | The case does not replace Stet’s target validation or transaction protections. |
| Evidence type | Static analysis of a versioned ASAR plus saved extracted-module probes/harnesses; no captured desktop copy/paste session is claimed. | Source and dated probe/product reports; some phases have actual fixture or desktop evidence, with acceptance and limitations separately recorded. | Neither evidence type should be relabeled as broader product acceptance. |

## 4. Relevance to Stet’s Packages 1–3

### Package 1: UI and hotkey proof

The active plan labels Package 1 historically accepted and carries residual UI debt forward. Mixed-DPI behavior, physical input, IME/RTL/graphemes, and review-shell acceptance are UI/input concerns. The REA Notion copy trace does not address them. There is a wording mismatch worth retaining: the standalone P0 UI/hotkey README still says that P0 is unaccepted and Package 2 is blocked, while the current implementation plan and STATUS close phases 0–2 at demonstrated probe scope and label Package 1 historically accepted. The document map makes the implementation plan the execution authority; this report follows that package-level status while preserving the P0 component-level discrepancy instead of treating the old README sentence as the latest overall gate.

### Package 2: native selection and clipboard correctness

This is the closest technical overlap. Stet’s probe/product snapshot path supports HTML Format and RTF alongside standard text and image/file representations. It refuses unknown/private formats and delayed materialization rather than silently dropping data. The Package 2 closure evidence records one successful replacement in a disposable Electron target with exact complete-document readback and matching restored clipboard representation sizes/digests. The receipt remained `uncertain(no_receipt)` / unverified, and rich/private compatibility remained follow-up.

The Notion case helps formulate a specific compatibility question: when Notion copies a selection or block on Windows, what actual OS formats appear, and what does its paste path do with Stet’s Unicode-only replacement? It does **not** answer those questions. In particular, the case’s locally stored `text/_notion-blocks-v3-production` name is not proof that Stet would encounter an unknown Windows clipboard format. The page’s system-clipboard example is text/HTML, both of which Stet knows how to snapshot, but the page does not claim a complete Windows format enumeration for a live Notion copy.

A separate earlier P2 cold-capture symptom was `unsupported / E_NO_TEXT_PATTERN` on fresh Chromium/Electron targets; the cause remained unconfirmed and later normal F9 trials did not reproduce it. REA’s static tracing could explain Notion’s JavaScript surface, but it cannot prove Windows UIA TextPattern behavior or its provider startup timing. Do not use this case as a basis for retries, forced accessibility, or clipboard fallback.

### Package 3: Full Correction journey

The current journey record says browser/Electron product capture-to-replacement is still unverified. The integrated native Replace attempt that refused `materialization_timeout` was performed against selected text in Notepad. After shutdown, a separate direct helper snapshot and a diagnostic through the parent snapshot path both passed at the unchanged 1,000 ms budget against the then-current clipboard. The earlier integrated refusal was not reproduced; its cause remains unknown. Notion’s Electron clipboard internals cannot explain that observed Notepad refusal from the evidence available.

Package 3 also has model/task failures, including Dictation self-correction and structural protection cases, plus open physical DPI/input/IME acceptance. The Notion case does not address those. It can only be relevant to the target-app portion of ordinary Electron coverage or a future rich-content compatibility question.

## 5. Recommendation

**Use REA as a bounded diagnostic workflow if Notion is a required or reported-broken target. Do not integrate Notion’s IPC or internal block cache into Stet on the strength of this page.**

A useful follow-up, if authorized as a separate target-specific investigation, would be:

1. Pin the exact Notion Desktop version and app package being investigated; preserve its identity/hash so results are not generalized across releases.
2. Use REA’s static JavaScript application analysis to map the packaged preload, clipboard API, IPC channel, main-process receiver, sender check, and the actual paste/import handlers. The published page follows the write route much more fully than the paste route.
3. Separate OS clipboard formats from Notion-local cached data. On a disposable Notion page, record the actual Windows formats and bytes/metadata relevant to text and HTML; establish whether the local copy ID still resolves after Stet’s transaction and restoration.
4. Exercise Stet’s ordinary capture/Replace path on disposable Notion text and compare exact selection, resulting document, receipt, and clipboard settlement. Treat every result as specific to the tested Notion/Stet build and scenario.
5. If the product requirement is rich-text preservation across apps, define a target-neutral rich-text/selection contract before proposing code. Notion’s private local ID mechanism cannot serve as that contract.

This follow-up would test whether Notion is compatible with Stet’s existing generic contract. It would not fix the current Notepad timeout, and it should not change the one-second materialization budget, supported-format table, or refusal policy without a reproduced failure and a contract-level reason.

## 6. Established facts and remaining unknowns

**Established from the published case and current Stet source/docs:**

- Notion Desktop 7.6.1’s case traces a page-facing clipboard call through preload IPC to a sender-checked main-process Electron clipboard write.
- The case describes text/HTML in the system clipboard and a separate local ID-to-structured-block cache that Notion consults on paste.
- REA 4.1.0 static findings identify useful source locations; wrapper reading connects the channel to the main receiver. The module tests are not a live desktop session.
- Stet’s current production capture path is UIA-based and binds a selection to target/control/document identity.
- Stet’s native Replace snapshots before mutation, publishes only delayed Unicode correction text plus transaction/privacy markers, admits one paste chord, settles/restores conditionally, and verifies by complete-document readback.
- Stet already snapshots HTML Format/RTF when present, but its replacement payload is not rich HTML.
- The recorded Package 3 `materialization_timeout` was on Notepad and was not reproduced by the subsequent read-only parent-path snapshot diagnostic.

**Not established:**

- The full Windows clipboard format set produced by the exact Notion version on this machine or any live Notion session.
- Whether Notion’s local block cache survives or resolves after a Stet copy/replace/restore cycle.
- Whether Stet’s plain Unicode replacement preserves formatting for a selected span inside a Notion block.
- Whether Notion is supported by Stet’s current end-to-end Replace path.
- The root cause of the prior Notepad `materialization_timeout`.
- Whether the current REA package supports the needed static ASAR workflow on Windows; its README’s platform wording should be confirmed before relying on that host.

## Sources

### Published and upstream sources

- [REA case study: Following Notion’s clipboard through Electron](https://morluto.github.io/rea/showcase/notion/) — Notion 7.6.1 case, flow excerpts, local-cache explanation, and evidence limitations.
- [REA repository README](https://github.com/morluto/rea/blob/main/README.md) and [package.json](https://github.com/morluto/rea/blob/main/package.json) — current capabilities/host wording and package version.
- [REA JavaScript/Electron analysis guide](https://github.com/morluto/rea/blob/main/skills/reverse-engineer-anything/references/javascript-applications.md) — static analysis and inference boundaries.
- [REA investigation skill](https://github.com/morluto/rea/blob/main/skills/reverse-engineer-anything/SKILL.md) — when to use REA and how to distinguish observations, inferences, and unknowns.
- [Electron clipboard API](https://github.com/electron/electron/blob/main/docs/api/clipboard.md) — system clipboard, MIME/custom format support, and API semantics. This documents Electron generally, not Notion’s exact runtime payload.

### Stet workspace sources

- [Document authority map](../DOCUMENT-MAP.md), [implementation plan](../IMPLEMENTATION-PLAN.md), [STATUS](../STATUS.md), and [TODO](../TODO.md).
- [Package 2 scope](../P2-SCOPE.md), [Package 2 correctness checkpoint](../P2-CORRECTNESS-CHECKPOINT.md), and [Package 2 qualification report](p2-qualification-2026-10-02.md).
- [Current Package 3 journey/evidence](p3-journey-2026-10-03.md); [historical foundation report](p3-foundation-2026-10-03.md).
- [Desktop host](../../crates/stet-desktop/README.md), [worker/copy/replace commands](../../crates/stet-desktop/src/main.rs), [native capture and replacement](../../crates/stet-native/src/transaction.rs), [clipboard format/snapshot/publication](../../crates/stet-native/src/clip.rs), and [materialization helper](../../crates/stet-native/src/clip_materialize.rs).
- [Package 1 UI/hotkey proof](../../spikes/p0-ui-hotkey/README.md) and [Package 2 Electron/native probe](../../spikes/p0-native/README.md).

No source, configuration, test, or progress file was edited during the investigation. This report is the only file created for this request.
