# Codex: Stet Package 2 GUI testing

Owner-requested handoff, 2026-10-01. Workspace: `D:\Projects\Software\Stet v2`.

## Assignment and model

Use **`gpt-6-luna`**, low reasoning for this straightforward testing task; do not substitute a more expensive model. The owner wants Codex to operate the actual app through screenshots, mouse and keyboard instead of asking the owner to find/highlight text. This is a GUI testing assignment, not permission to rewrite Stet or its dependency graph.

First identify your available desktop computer-use tools. If you cannot take a screenshot and click/type in real Windows applications, report that prerequisite explicitly. Do not relabel DOM selection, direct UIA requests, unit tests or posted hotkey messages as human-style testing. Do not install tools, enable experimental features, change permissions/configuration or bypass sandbox approvals to obtain computer use.

Read `README.md`, `docs/README.md`, `docs/STATUS.md` and the **current** section of `docs/P2-CORRECTNESS-CHECKPOINT.md`. They remain authoritative; archived handoffs are historical.

## Current state

- Package 2 is unaccepted. Current checks: 210 native tests, 26 UI tests, formatting, all-target Clippy/builds, five non-clipboard runtime checks and 16/16 elevated private clipboard regressions passed.
- Current A1 passed `Hello world` -> `HELLO WORLD`, with exact complete-document readback.
- Activated Electron/Edge textarea and contenteditable capture/readback preserved full documents and Arabic selections. These were scripted read-only captures, not current GUI/paste acceptance.
- Fresh Electron and Edge initially answered `unsupported / E_NO_TEXT_PATTERN` with `S_OK`; after provider inspection the selections captured correctly. Provider startup is a hypothesis. Determine whether this affects the real F9 workflow; do not assume an internal cold-query symptom is a user-facing failure.
- A9 is unverified: Windows allowed the single normal focus restore. Do not force a refusal or relabel it passed.
- All previous scratch services were closed. Start your own fixtures; do not search for the old windows or ask the owner to highlight text in a nonexistent fixture.

## Safety and evidence

Operate only owned scratch windows, local fixture pages and dedicated test profiles inside this workspace. Never use owner documents, logged-in browser profiles, terminals, password fields or arbitrary foreground windows as paste targets. Verify the visible window title and selected scratch control immediately before triggering F9.

Live F9 testing is authorized only on these disposable targets. It uses the normal app path, which can publish clipboard text and send one paste chord. Respect strict snapshot refusals and newer-copy precedence. Do not clear/seed the interactive clipboard to make a test pass, assume recovery from metadata, read clipboard history, or invoke `clip-seed`, `clip-publish`, `scenarios run-all`, or desktop A15–A20. The previous agent mistakenly ran A17–A20 and left synthetic fixture data on the interactive clipboard; the owner was informed. Their safe equivalents already have private regression evidence.

Do not pre-warm a fresh target by dumping UIA/accessibility trees or assigning selections through DOM/CDP before its first GUI trial. The app's own normal focus polling is allowed: record it rather than silently replacing it with an artificial cold-query test. No forced accessibility flags, speculative sleeps/retries, synthetic `WM_HOTKEY`, timeout changes, fake fallbacks or weakened guards.

No source/lock/config changes during this initial testing assignment. No file deletion, installation, elevation or system modifications. If a tool requests additional authority, report the exact prerequisite. Close only the windows/processes you launched. Save screenshots, listener output and native evidence under a fresh workspace evidence directory, without unrelated desktop content.

## Launch and interaction

Commands below are PowerShell, run from the workspace. Existing binaries/dependencies are present; do not reinstall them. Use the Codex process runner to keep the listener alive while using GUI tools; do not focus its terminal during an activation.

### Edge scratch target

Launch a dedicated profile and local page:

```powershell
& 'C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe' --no-first-run --no-default-browser-check '--user-data-dir=D:\Projects\Software\Stet v2\spikes\p0-native\evidence\codex-gui-edge-profile' 'file:///D:/Projects/Software/Stet%20v2/spikes/p0-native/fixtures/browser-scratch.html'
```

Visible title: **Stet P2 Browser scratch fixture (scratch only)**, possibly followed by `- Microsoft Edge`.
Visible heading: **Stet P2 browser scratch target**. The upper large box is labeled **textarea**; the lower outlined region is labeled **contenteditable**.

The upper box begins `Scratch textarea selection target for native probe.` The lower region begins `Scratch contenteditable region for native selection probe.` Both contain `مرحبا بالعالم`, but begin with the easy-to-find ASCII word **Scratch**. Use screenshots to locate the actual boxes, not assumed coordinates.

### Electron scratch target

```powershell
& '.\spikes\p0-native\fixtures\electron\node_modules\electron\dist\electron.exe' '.\spikes\p0-native\fixtures\electron' '--user-data-dir=D:\Projects\Software\Stet v2\spikes\p0-native\evidence\codex-gui-electron-profile'
```

Visible title: **Stet P2 Electron fixture (scratch only)**. The upper box is labeled **textarea**, begins `Scratch textarea — selection target for the native probe.` and ends with three trailing spaces. The lower **contenteditable** region begins `Scratch contenteditable region for the native selection probe.`

### Listener: one bounded activation

```powershell
& '.\spikes\p0-native\target\debug\stet-p0-native.exe' listen --live --max-activations 1 --seconds 60 --evidence-dir '.\spikes\p0-native\evidence\codex-gui-current'
```

Wait for registration output; F9 is capture, Shift+F9 repeat, F10 cancel. Use Ctrl+Alt+F8 only if the listener explicitly reports that documented F9 fallback. A registration conflict is a result, not permission to kill unrelated programs. Launch a new bounded listener for each trial.

## Required GUI trials

1. Fresh Edge, upper textarea: click the box, use Ctrl+Home to place the caret at the start, then Shift+Right seven times to select exactly `Scratch`. Release all modifiers. Screenshot the visible selection. Press F9 through the computer-use keyboard tool. Expected: `SCRATCH` replaces only that word; the remaining multiline document is unchanged; native activation records `verified / pass`. Screenshot after and inspect the corresponding `summary.json` and `document.jsonl`.
2. Edge, lower contenteditable: perform the same `Scratch` selection/replacement in that region. Check all three paragraphs remain, including Arabic and numbers. Record whether this is a fresh or already initialized target.
3. Fresh Electron, upper textarea: same trial, preserving all lines and the original three trailing spaces. Screenshot alone cannot prove invisible spaces; require native complete-document readback too.
4. Electron, lower contenteditable: same trial, preserving the full mixed-script document. Record exact native verdict and recovery result independently.
5. Empty-selection refusal: click an owned scratch textarea to leave only a caret, release modifiers, press F9 with a new bounded listener. Expected `refused(known_empty)` and no text mutation.

Use a freshly launched scratch app for each cold trial. Observe the real initial selection and outcome before any repeat. If first F9 refuses, preserve its evidence and take a screenshot; only then compare a second activation, clearly labeled warm/repeated. Do not overwrite the original fixture file to reset a trial; reopening the local fixture resets its content.

## Report back

Write the result under `spikes/p0-native/evidence/codex-gui-current/` and link it from the current checkpoint only if the corresponding observation exists. For each trial: model, actual GUI tool, fresh/warm state, window title, visible selection, screenshot paths, native activation directory, exact verdict, complete-document match, clipboard recovery status and whether any unselected content changed.

Distinguish `pass`, `fail`, `unverified` and unavailable computer-use tools. A GUI-tool keystroke is scripted desktop interaction, not proof that a human physical key or IME/elevation/race gate was exercised. B1 historical Notepad proof and B2 historical Edge proof do not accept this binary. B4–B8 and A9 remain separate gates. Do not declare Package 2 accepted from these trials alone.

## Dispatch receipt

The parent invoked the installed Codex CLI with `--no-daemon`, model `gpt-6-luna`, low reasoning and normal on-request/workspace-write restrictions. Thread: `01a0f965-5b19-7331-9e4c-7e93bb433ed1`. Luna read this handoff and reported no callable Windows desktop screenshot, mouse or keyboard tools; it stopped before launching fixtures or running GUI trials. [Receipt](../spikes/p0-native/evidence/codex-gui-dispatch.json). No source changes, installation, config changes or model substitution were requested. A desktop/computer-use-enabled session can take over this same assignment; opening a CLI alone does not supply those tools.

The owner returned results from a later computer-use-enabled session on 2026-10-02. This five-trial assignment is complete at its stated scope: [report and native artifacts](../spikes/p0-native/evidence/codex-gui-current/REPORT.md). Four replacements passed; empty selection refused with an intentionally unverified live verdict. The later session's model setting was not exposed, so GPT-6 Luna/low could not be verified. Do not rerun this completed assignment by default; STATUS/TODO own remaining qualification, and physical/IME/elevation/ordinary-clipboard acceptance is still open.
