# Stet audit remediation plan

Prepared November 22, 2026 for source `42bafc8`. Implementation begins only after Amr chooses to proceed. The finding-by-finding review gives the evidence and exact scope of each item. [Independent review](audit-2026-11-22-independent-review.md)

## 1. Make consent, redaction and temporary clipboard operations safe

- **D-1, H-6, S-1.** Make fresh history opt-in and ensure a durable disabled state survives launch and a partial settings-write failure. Establish which persisted evidence represents an explicit opt-in before migrating existing profiles. Preserve existing entries and confirmed user choices. Restrict diagnostics recording to its dedicated action and scrub labelled credentials from preview and every export mode.
- **A-1, N-1, N-4.** Separate clipboard writes that replace the clipboard at the owner's request from temporary operations that promise restoration. Require restorable state before temporary mutation. Identify terminal or protected focused surfaces before allowing synthetic copy. Investigate delayed rendering in an isolated Windows fixture and preserve sequence, owner, and newer-copy checks while correcting attribution.
- **D-5, D-6.** Make the Clear confirmation describe which history copies remain. Decide whether Clear should also remove prior/quarantined history before implementing deletion. If an attempt marker is needed for recovery, record minimal state without widening content retention or restart authority.

**Acceptance.** Fresh and upgraded profiles, two launches without consent, explicit enable/disable, a simulated write failure, and reopened settings/history agree. Synthetic nested credentials disappear from all reports. Recorded protected inputs and clipboard formats stay intact where promised. Unrestorable formats and ambiguous targets produce a refusal before mutation. Run physical clipboard and terminal fixtures only with disposable clipboard data and harmless target processes.

## 2. Make each capture press produce a truthful result

- **§3, H-4, A-3, H-2, N-5 through N-7.** Give direct and queued panel captures one settlement contract across Ready, cold load and manual load. Select Review once per press. Publish capture refusal independently from model progress, promptly and persistently. Preserve later navigation and dismissal. Separate cancellation before input from uncertainty after input, and pass structured capture/undo errors through to the owner.
- **N-2, N-3, H-3, H-5.** Add bounded readiness recovery for an idle or unavailable helper. Keep timeout, retry and single-use proof constraints on individual transactions. Reset active operation timing during worker recovery. Recheck the backend before work starts so idle unload cannot invalidate an already admitted capture. Declare native crate features directly.
- **N-8.** Use existing typed state machinery where it removes duplicated outcome decisions. Test terminal transitions through production entry points before deciding whether to retire or integrate the synthetic state machine.

**Acceptance.** Cover Settings → Load → panel press with successful selection, refusal, cancellation, missing helper and another press during settlement. Cover tray-hidden and visible states, slow initial ping, worker exit, idle-unload boundary and target replacement readback. Test that a new helper readiness attempt never replays a capture or replacement. Run standalone native checks and the workspace suite twice, including serial and normal runs, with fixture failures isolated from lock poisoning.

## 3. Deliver model switching and keep review drafts

- **§5 and H-1.** Implement one operation shared by tray and Settings. Publish configured path, actual loaded model and backend state independently. Treat the same running model/launch configuration as a no-op. Resolve and validate the candidate before retiring the old backend, verify exit and keep an explicit route back to the last usable configuration. Agree on review handling before implementation. The proposed default is to preserve accepted work and request explicit discard when switching requires revoking it. Keep a genuinely separate Chat process alive where resources allow; derive Chat availability and admission from the same inputs.
- **§4, W-1 through W-11, A-4.** Keep edit drafts open until the matching worker operation returns success. Surface a rejected save in the editor and restore focus to a visible trigger on close. Fix checkbox reconciliation, contextual Tab traversal, licence focus, RTL content, and layout at both required sizes. Use a keyboard-visible cue on the review pane without bringing back the amber perimeter. Measure real screen-reader behavior before tuning live regions.

**Acceptance.** Switch via tray recent, Browse and Settings. Exercise same model, stopped child, invalid candidate, resource pressure, failed launch and explicit recovery. Cover inherited and separate Chat, with configured but unloaded models and missing paths. Execute Chromium geometry and focus tests, then verify the changed flows in real WebView2 using one known build and an isolated profile.

## 4. Improve correction fidelity and responsiveness

- **C-1 through C-7.** Add exact fixtures for URLs in attributes, protected-span link parsing, blank-line runs, Markdown hard breaks, directional controls, comparisons and destructive short replies. Preserve legitimate changes and conservative decisions for malformed or ambiguous syntax. Decide semantic emphasis retention separately from C-13's documented structural contract.
- **C-8 through C-12.** Make preview output a stable prefix of admitted text under each byte/frame boundary and line ending. Split safely at useful multilingual boundaries when token capacity requires it. Match the backend probe to actual launch flags. Measure Notes reservations with real tokenizer and representative outputs before resizing.
- **§6.8 and D-2/D-4.** Profile p50/p95 editing and streaming above typical file sizes. Reduce full-document rescans, repeated view snapshots and hidden polling. Retention must bound serialized bytes and preserve the last valid journal on failure. Avoid repeated copies of the same quarantined bytes. Evaluate OSD resource lifetime and build profile changes after content and capture regressions pass. Use identical source and flags for performance comparisons.

**Acceptance.** Run core/correction suites, scripted SSE, multilingual fixture corpus, and real-model evaluation on supported LFM3 and Ling variants. Compare exact atom and layout reconstruction, preview prefixes, edit latency and context decisions against baseline. Verify retention and recovery at the actual store ceiling.

## 5. Qualify update state and release evidence

- **H-7, A-2, S-2 through S-6.** Preserve staged and restart states independently from feed status. Restrict archive inputs to a verified local file chosen in the native flow. Scope webview permissions and navigation, keep sensitive data out of every diagnostic sink, and match the export contract to what the owner chose.
- **D-3 and R-1 through R-8.** Resolve actual build identity and tie it to artifact hashes; require traceable production inputs. Make signing retries transactional. Separate guard and staging pass/skip results. Repair launcher availability reporting and current packaging docs while keeping dated evidence intact. Report the actual current build, dependency notice scan, and exact gate outcomes with their configuration.
- **Release acceptance.** Require explicit production signing inputs and a clean Windows account or VM. Verify install, relaunch, update, rollback, profile preservation, and removal behavior. Record package identity and test provenance, separately from older local builds or synthetic signatures. Publication remains an explicit separate action.
