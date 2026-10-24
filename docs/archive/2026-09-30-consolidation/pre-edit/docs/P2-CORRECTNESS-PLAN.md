# Package 2 correctness cutover and regression gate

Issued 2026-09-30 for the owner's request to fix the reviewed races and install repeatable verification. This is not a new live-owner acceptance or permission to continue Packages 3–9. `P2-SCOPE.md` remains the base contract; the clarifications below address defects without lowering its safety bar.

**Planning amendment, 2026-09-30:** the owner reports these fixes are being implemented; inspect actual source/newest evidence rather than assuming the dated review list remains unimplemented. This active cutover keeps its dependency graph stable. The revised [implementation plan](IMPLEMENTATION-PLAN.md) and [reuse strategy](REUSE-STRATEGY.md) permit justified library adoption and promotion after a stable repair checkpoint; they do not insert substitutions into this patch, alter its correctness invariants, or accept a new binary. Record ordinary-clipboard and complete-document/fallback limitations alongside the required evidence.

**Compaction checkpoint, 2026-09-30:** owner paused implementation; latest native run **8 passed / 8 failed, exit 1**. [P2-CORRECTNESS-CHECKPOINT](P2-CORRECTNESS-CHECKPOINT.md) records actual source, contracts, identities, failures and restart diagnosis. Reconcile latest owner amendments at resumption; source presence is not qualification.

## Decisions and invariants

1. **No destructive work before evidence and allocation are ready.** Capture must prove target identity, selection and a complete bounded document. Clipboard snapshot must duplicate every supported representation and reject unknown/private/oversize data before publication. Publication, rollback and restore handles are prepared before the first destructive clipboard call.
2. **Risky provider reads belong in a killable process.** Whole-format enumeration/detachment happens in the materialization helper. The parent never tests for delayed rendering by first calling the blocking provider on its STA. Framing, memory, request lifetime and child cleanup are bounded; zero budget does not start a child.
3. **Ownership is a capability, not a shared marker name.** A publication has a unique session identity and sequence/owner proof. A newer ordinary copy or another probe's publication wins. Closing a clipboard or sampling a later sequence cannot adopt someone else's publication.
4. **Prepare, then validate again, then commit once.** Clipboard preparation/publication can take time. Re-read the actual focused element, selected range, original bytes, complete document, window/PID lifetime and physical keys after that work. Cancellation and injection admission compete at one atomic transition. Immediately recheck native foreground/liveness/modifiers before the one `SendInput` attempt. Never retry input or switch to another input method.
5. **Bind identity more strongly than a nonunique signature.** Within one job, a different or unavailable runtime ID cannot prove the same focused element. A recreated/virtualized element may be conservatively refused. Runtime IDs still are not persistent identities across jobs or proof against handle/provider reuse after destruction.
6. **Offsets are derived from actual endpoint positions.** Clone document prefixes ending at selected endpoints and count returned UTF-16 units. Do not use `CompareEndpoints` magnitude or a unique-substring guess as an offset. Do not interpret provider Character movement as UTF-16 movement. Reject invalid/split-surrogate spans.
7. **Verification checks the whole expected document.** Derive expected prefix + transformed replacement + suffix from a complete original document. Accept target LF/CRLF representation only inside the replacement; do not normalize away changes elsewhere. A capped prefix or matching selected substring alone cannot verify the edit. Missing/incomplete full-document proof refuses before mutation or yields uncertain after an attempt.
8. **A render is not an attributed read receipt.** Record successful post-admission Unicode materialization only. It does not identify the reader, every subsequent read or last consumption. Exact target-document proof remains required. Missing render evidence, zero/partial input and unavailable/mismatched read-back never become guessed success; partial input is never replayed.
9. **All errors preserve honest state.** An allocation failure before mutation leaves the clipboard unchanged. A recoverable publication failure rolls back with already-prepared handles. Persistent OS publication/restore failure must retain original recovery data and report the failure/possible partial state, not claim an unchanged or fully restored clipboard.

## Platform limits, not promises

Windows offers neither an atomic multi-format clipboard commit nor an atomic UIA-validation-plus-`SendInput` operation. Persistent OS refusal cannot be made successful by another wrapper. The design eliminates avoidable allocations, long validation gaps, wrong-session restores and indefinite provider waits; it explicitly reports recovery failure and retains the final last-moment OS race. It never infers reader PID from `WM_RENDERFORMAT`.

Bounded complete-document proof may conservatively refuse documents outside the supported evidence limit. That is an explicit consumer limitation, tested at the limit and limit+1, not a fabricated complete length. Manual browser/Electron/IME/elevation/DPI acceptance remains separate from native correctness regressions.

## Fix order and ownership

| Order | Change | Owner / files | Required proof |
|---|---|---|---|
| 1 | Confirm defects and define invariants/edge classes | Lead, this plan and current contract | Source-backed failure paths; focused failing behavior tests where practical |
| 2a | Killable whole snapshot, bounded protocol/lifecycle, prepared Win32 handles, unique publication guard, honest recovery | Clipboard slice: `host/src/clip.rs`, `clip_materialize.rs` | Pure boundary/ownership tests plus real isolated Win32 failures and round trips |
| 2b | Actual endpoint offsets and complete-document evidence | Range slice: `uia-sidecar/src/uia.rs`, host `sidecar.rs`, `verify.rs` | Repeated text, Unicode, invalid spans, completeness/cap/parser tests; native capture checks where runtime permits |
| 3 | Final validation, control identity, exact-document read-back, caller migration | Lead: `listen.rs`, `token.rs`, `hotkey.rs`, `scenario.rs` | Forced post-publication changes/cancel, wrong-control identity, wrong prefix/suffix, no replay |
| 4 | Checked-in preset and isolated worker/provider fixtures | Regression slice: `tools/p2-regression.ps1`, host regression/CLI modules | One nonzero-on-failure command; private clipboard isolation checked before mutation; bounded cleanup |
| 5 | Integrated checks, runtime proof, current documentation | Lead | Tests/build/format/Clippy plus actual runner execution; exact limits and evidence |

Independent slices may proceed together. Public contracts are coordinated; one lead integrates. No dependency versions or locked graph changes. No global OS/config changes or file deletion.

## Regression matrix

Tests assert observable invariants and errors, not source wording or mock forwarding. Clock-free state tests cover every decision class; barriers/fault controls force relevant interleavings. Runtime timeouts bound completion, not race generation.

| Area | Cases / forced schedules | Assertions |
|---|---|---|
| Snapshot | Empty; all supported rich formats; synthesized bitmap alongside DIB; unknown/private format; aggregate exact cap/+1/overflow | Byte-identical supported set or typed refusal; no partial snapshot/no mutation |
| Provider/helper | Immediate and delayed success; provider never answers; reply at deadline; zero budget; malformed/oversize/unterminated frame; wrong ID/checksum/size; EOF; response then child hangs | Typed failure or complete validated snapshot; bounded memory; no parent STA hang; child killed/reaped; no orphan reader |
| Allocation/transfer | Failure on first and later preallocations; failed publication transfer; recoverable rollback; persistent rollback/restore failure | Preflight failure leaves state unchanged; handles freed/transferred exactly once; recovery original retained; no false restored/unchanged claim |
| Publication guard | Copy before lock, while acquiring lock, after unlock and before sequence sample; competing probe with same format name; wrong nonce/owner; sequence wrap/collision model | Never adopt or overwrite a newer/other-session copy; repeat locked authorization before restore |
| Materialization | Before admission including same clock tick; after admission; unsupported request; allocation/SetClipboardData failure; eager third-party render; delayed request; destruction render-all | Only successful eligible Unicode renders counted; no target-attribution claim; missing evidence remains uncertain |
| Cancellation/admission | Before capture, during helper/preparation, after publication, during final UIA read, at commit CAS, after commit; queued capture/repeat | Cancel wins before commit or reports too late; exactly one commit at most; queued triggers remain Busy |
| Final target | Window gone, PID reused/unreadable, HWND replaced, foreground changed, different focused control with same signature, moved selection with identical text, edited prefix/suffix, newly held trigger/Shift/Ctrl/Alt | No input on failed proof; guarded cleanup cannot overwrite newer copy; no focus-stealing loop |
| Input/outcome | Zero, every partial count, full count; restore failure; missing render; unavailable/mismatched/partial read-back; unchanged/no-op transform | Zero fails, partial stays uncertain, full only attempted until complete proof; no replay/alternate chord; no guessed successful repeat |
| UIA coordinates | Repeated selection text, start/middle/end, empty/multiple selection, BMP, astral, combining/ZWJ, Arabic, LF/CRLF, split surrogate, reversed/out-of-range/overflow offsets | Endpoint-derived UTF-16 coordinates and strict slicing; repeated text does not select the wrong occurrence |
| Full document | Exact evidence limit/+1; huge document with small selection; unavailable/incomplete fields; negative/wrong types; matching replacement with wrong same-length prefix/suffix | No prefix length promoted to full length; only exact allowed whole-document variants verify |
| Broker | Hang/kill/restart/ping three times, exhaustion, old-child late EOF/reply, pipe/framing failure, shutdown | Old generation cannot poison new one; exhausted budget stays refused; cleanup bounded |
| Runner/isolation | Paths with spaces; scratch private station/desktop; child inheritance; station unavailable; failed case; forced timeout | No default interactive clipboard or `SendInput`; unavailable isolation fails, never falls back; nonzero on mismatch/required unverified case; all owned children cleaned up |

## Preset and acceptance model

The checked-in preset runs locked/offline native and UI unit tests, formatting, Clippy and builds, then non-mutating process checks and real clipboard regressions in a fresh private window station/desktop. The private worker verifies station identity before clipboard mutation. Snapshot helpers/providers must remain in that station. It never calls `SendInput`, touches an owner document, or falls back to the interactive clipboard.

Real unit/fault tests remain permanent. Source assertions, incidental default tests, tautologies and test-only forwarding checks are not acceptance. Live owner-app paste and physical interaction are a separately explicit manual gate, not silently counted as skipped success. A failing required native isolation case must fail the preset.

Each integration records the exact commands and source/binary identities. Historical P0/B1/B2 observations remain historical; this cutover cannot automatically accept B3–B8/A9.
