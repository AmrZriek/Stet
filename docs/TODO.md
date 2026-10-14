# Stet V2 task list

Updated 2026-10-14. Follow [STATUS](STATUS.md); historical test matrices and earlier build identities are evidence, not current tasks.

2026-10-14 The replay example is now verified end-to-end (it had never been run) and its default log path fixed to resolve from the workspace root; it reproduces the owner's recorded admitted multiline attempt offline. Running artifact is byte-current against the owner's newest record. 228 workspace tests, fmt and strict workspace/all-target Clippy pass. No Phase 3 gate moved: the open items stay the owner's physical browser Replace/Copy postcondition and minimum-size reachability.

2026-10-14 Phase 4 code-complete batch (batches N1–N3 below): the post-injection verification budget is floored so a slow clipboard settle can no longer make a successful delivery report `uncertain(verify_unavailable)` and skip the undo token, and `CF_DIB`/`CF_DIBV5`/`CF_HDROP` are validated as their own structures instead of duplicated on the assumption that a handle is bytes (a malformed payload now refuses as `malformed_representation` rather than being preserved and re-issued as the user's clipboard). Helper request-containment paths gained tests. 134 native-crate tests pass. No physical Phase 4 gate was closed, and no shipping artifact was rebuilt.

2026-10-12 Phase 3 hardening is code-complete on the working tree (see STATUS): cancel settle, clipboard-safe explicit Copy, revision-on-proof-change, end-to-end §8 undo with Copy-original fallback, broker hang gate, wait timeout, clipboard-fallback policy layer, unified clipboard verdicts, dead-code removal and CSS dedupe. 226 workspace tests, fmt, strict Clippy and workspace release pass. These fixes need physical owner verification together with the open browser gate before Phase 3 can be accepted.

2026-10-13 adds the multiline correction repair (line breaks passed through literally, whitespace-only spans never masked, trailing whitespace restored from the original's known bytes) and correction records that name their own `build` and carry the untruncated `original`, so any recorded attempt replays offline through `cargo run -p stet-v2-engine --example replay-refusal`. The current artifact is `694BC54C…3A5E58C3` per the STATUS build line; 228 workspace tests, fmt, strict workspace/all-target Clippy and workspace release pass, and a launch smoke measured the centered window.

Current workspace-release candidate is identified on the STATUS build line; the approved native icon and header were inspected in the running app. Functional qualification remains tied to `98CB079F…03B90E7` (package-only `535D54E4…88BC5B5` qualified separately), adding stable original/error text nodes and verified-Replace hide/fresh-F9 behavior to the compact `2E579713…1309B013` candidate. Eleven affected desktop tests, frontend node-retention regression, formatting, affected strict Clippy and release passed; final-artifact lifecycle, status highlight and minimum-size reachability checks passed; 202 workspace tests passed with two intentional skips. Earlier 201 workspace tests and independent review remain tied to their build. Helpers/native delivery policy are unchanged. Browser testing hit a Computer Use URL-policy stop; the owner later reported one browser replacement but omitted exact outcome/minimum-size observations. Japanese IME Enter/Escape and explicit Save/Copy passed on BFFE504D. [Current evidence](evidence/p3-journey-2026-10-03.md#resumed-desktop-qualification-2026-10-10).

- [x] Close phases 0–2 at accepted probe scope: clipboard/target repairs, JSON/SHA library reuse, native tests/builds/protocol and practical document/clipboard postconditions. Retain missing-receipt and unsupported-format limits.
- [x] Phase 3 foundation: core/backend, exact V1 Full body, complete/stale/edited/single-attempt policy, minimal isolated settings/model setup and review/recovery composition.
- [x] Audit V1 and port typed content rejection, healthy-backend recovery and retained-original failure presentation; exclude hidden fallbacks and heuristic reconstruction. Current automated gates and independent review pass.
- [x] Real-engine overflow/smaller-job recovery on the same backend/model epoch; original retained and no proof granted on overflow.
- [x] Current ordinary native and Electron capture/correction/one-Replace postconditions; edited-proof Enter, Edit/Save/Escape and exact real Copy.
- [x] Independent seeded prior-clipboard text restoration after a fresh current-build Notepad Replace. Other clipboard formats are not inferred from that exact-text paste.
- [ ] **Owner testing — see [the consolidated list](#owner-testing--needs-your-hands) below.** Phase 3 physical gates (ordinary-browser postconditions plus the hardening verification) and the Phase 4 hardware-observed gates are all collected there; the Phase 3 build reference stays `694BC54C…3A5E58C3` / 12,718,080 bytes.
- [x] Current stale-source refusal: changed source retained, `refused(stale_original)` and clipboard untouched; Discard/fresh capture/correction/one Replace recovered with rendered source confirmed by root.
- [x] Generation and loading cancellation on the earlier candidate: original retained, no accepted proof or replacement. Isolated real-backend token-limit refusal and fresh short-job recovery now pass on the same backend with the production decoder fix.
- [x] Fixed-candidate cold-F9/reselect and Ready rerun; current compact one-Replace, active cancellation/exact original retention and successful actual reload/rerun. Root inspected results; intermediate Ready-during-generation after reload was not sampled.
- [x] Owner-reported mixed-DPI movement/scaling on external 1440p at 100% and laptop 1440p at 150%. The reported excessive footprint is addressed by a compact-size refinement with verified default and minimum-size reachability.
- [x] Real Japanese IME composition: candidate Enter stays in Edit, composing Escapes remain in Edit, ordinary Escape dismisses unsaved change; explicit Save/Copy exact Unicode result with root visual inspection on BFFE504D.
- [x] Current compact default-size reachability, RTL/emoji/combining-accent Edit/Save/exact Copy, real 2,399-character review/scroll and exact pointer-selected partial copy. This is bounded-size evidence, not maximum-scale qualification.
- [x] Minimum-size (620 × 480 client; 622 × 512 with chrome) action/status/Edit reachability via native titlebar Size menu. Luna observed fresh proof Copy/Replace, Rerun/Discard/status and Edit Cancel/Save all visible without scrolling, canceled unchanged, discarded and left Ready. Proof/dialog screenshots were not persisted; root inspected final idle screenshot. Ordinary browser exact postconditions remain open.
- [x] Qualify final 98CB079F's selection-stability and verified-Replace hide/fresh-F9 lifecycle physically. All required automated gates passed; verified Replace hid the window, distinct new F9 capture completed without Discard, and a visible status highlight survived 1.1 seconds of polling with root screenshot inspection. Saved Ling drops newline markers in three real-engine cases; preserve refusal and retained original, and keep the affected model/task unqualified.
- [x] Early eight-case integration smoke through differently templated Ling and Swift on the real product engine; Swift reconstructs 8/8 crafted cases. Ling's critical task failures remain unqualified. This closes the bounded integration run, not comparative quality/default qualification.
- [ ] Phases 4–5: broaden native and engine/protection/context coverage after the safe Phase 3 slice is accepted.

## Owner testing — needs your hands

One batch, run in one sitting. Everything automated is already green
(241 workspace tests, strict workspace Clippy, fmt); what is left here is
observation on real hardware that no test can supply. Do the **rebuild note**
first, then the two lists.

### Rebuild note — read before testing

The working tree has changed since the Phase 3 build you last tested. The
shipping `stet-v2-desktop.exe` on disk is still the 12,718,080-byte artifact
`694BC54C…3A5E58C3` (mtime 2026-10-13 11:32), and **it is byte-identical to the
record your last admitted correction names**. My later work was test-only plus a
`stet-native` change that routes `GetForegroundWindow` through an env-overridable
seam whose default path calls the real Win32 API, so behaviour is unchanged but
the bytes will differ once you rebuild. Two options:

- **Test the existing artifact now** — it is still on disk and matches your last
  record, so Phase 3 observations stay comparable. Do this if you want the
  Phase 3 answers first.
- **Rebuild, then test both lists together** — `cargo build --workspace
  --release`, then stamp the new bytes/length on the STATUS build line so the
  next correction record names its own build (the reason the 2026-10-13 session
  misread a stale failure as a fresh one).

### Phase 3 — physical gates

- [ ] Ordinary browser capture, correction and one Replace. The exact
      **Delivery/Clipboard line** the UI shows and the **rendered resulting
      text** in the browser are still unspecified. One successful replacement
      was reported, but no automated browser assertion ran after the URL-policy
      stop.
- [ ] A correction run whose **model edit is visible**. Already observed on the
      hardening build: a two-paragraph browser selection that previously
      refused `MarkerMismatch` now admits (record ts `1791895197`, zero markers
      in the sent prompt, trailing whitespace restored from the original) — but
      the model returned that selection unchanged, so "it ran" is not yet "it
      corrected".
- [ ] F10 cancel message confirms nothing was written.
- [ ] Explicit Copy failure safety: the clipboard is never left empty.
- [ ] §8 Undo after a verified Replace: the button appears, restores the
      original, is single-use, and falls back to Copy-original after a
      refusal or TTL expiry.
- [ ] A failed edit does **not** report "The proof changed" afterwards.
- [ ] Cold F9 still loads and corrects in one press.
- [ ] Window opens centered and fitting on the 150%-scale display.

### Phase 4 — hardware-observed only

The automated driver (`cargo test -p stet-native-tests`) proves the production
path's *verdict* under each fault; these are the same conditions on real
hardware, which the stand-in simulates but cannot prove.

- [ ] Run the automated batch: `cargo test -p stet-native-tests`, then
      `STET_GATE_CLIPBOARD=1 cargo test -p stet-native-tests -- --ignored`.
- [ ] A **real** lost target mid-replacement (close the target window between
      capture and Replace): `refused(target_lost)` / uncertain, original
      retained, nothing committed.
- [ ] A **real** elevated or password target: refused before any injection, with
      nothing written to the document or the clipboard.
- [ ] A **real** sidecar crash or hang mid-flight: uncertain, original retained.
- [ ] A **real** `CF_DIB`/`CF_HDROP` clipboard round-trip (seed a real image or
      file-list clipboard). The structure validators are unit-proven and the P2
      trials only ever exercised plain text/locale, so this is the one gate with
      no evidence at all.

### Phase 4 code-complete batch (2026-10-14) — automated only, testable in one run

Part of Phase 4 needs no physical owner input: the delivery-verification budget and the
structured-format validation are pure policy, so they are closed by tests rather than
observation. Kept deliberately separate from the physical gates below so the two can be
verified independently.

- [x] **Batch N1 — delivery-verification budget.** `commit_injection`'s post-injection
      read-back loop had a hardcoded 1,000 ms deadline that could already be expired
      before the loop ran, because a legitimate clipboard settle may occupy up to
      `MAX_PASTE_MS` of 8,000 ms first (`crates/stet-native/src/transaction.rs`). Every
      slow-but-successful delivery therefore reported `uncertain(verify_unavailable)`
      instead of `verified` and never minted an undo token. `READBACK_MIN_BUDGET_MS`
      (clip.rs) now floors the verification budget from the injection, and
      `READBACK_POLL_MS` bounds the poll cadence. Owner action: **none**.
- [x] **Batch N2 — structured clipboard formats are validated, not assumed bytes.** §7 asks
      for "format-specific duplication and validation, not an assumption that arbitrary
      handles are bytes". `CF_DIB`/`CF_DIBV5` and `CF_HDROP` were copied by `GlobalSize`/
      `GlobalLock` and restored verbatim, so a malformed payload would have been preserved
      and re-issued as if it were the user's clipboard. `is_valid_dib` (BITMAPINFOHEADER
      size/planes/bit-count/biSizeImage consistency) and `is_valid_hdrop` (DROPFILES
      pFiles/fWide and a list that ends exactly on its terminator) now refuse via the new
      `ClipError::MalformedRepresentation` (`malformed_representation`), enforced in
      `live_snapshot`. The restore path reproduces the validated bytes unchanged. Owner
      action: **none**.
- [x] **Batch N3 — helper request containment tests.** The request-validation and reply
      paths of `clip_materialize` lacked coverage for wrong-typed/missing fields, an
      oversize frame, and the malformed-request reply (which carries no integer id, so the
      parent's `require_u64` can never mistake it for an outstanding request). Owner
      action: **none**.

Physical Phase 4 gates now have an **automated driver** (`crates/stet-native-tests`,
batches G1–G5 below) that exercises the real `stet-native` path against a scripted
stand-in sidecar and a foreground seam, so the owner runs the batch instead of manual
poking. The stand-in is test-only; the seam (`STET_TEST_FOREGROUND_HWND`, unset in
production) substitutes one `GetForegroundWindow` value. The live-clipboard tests are
`#[ignore]`d unless `STET_GATE_CLIPBOARD=1` because they mutate the real desktop
clipboard. What is proven below is the production path's *verdict* under each fault;
the seam/stand-in reproduce the fault conditions, they do not create real windows.

- [x] **Batch G1 — lost/recreated target and hwnd reuse.** A reused or destroyed
      target is refused (`refused(target_lost)`) before any commit; the original is
      retained and the clipboard untouched. `tests/gate1_target_loss.rs`.
- [x] **Batch G2 — password/elevated target.** Refused before injection, zero input
      events, clipboard untouched. `tests/gate2_protected.rs`.
- [x] **Batch G3 — sidecar crash/hang.** A crashed sidecar never reports `verified`; a
      hung sidecar refuses within its bounded budget (never blocks forever). The
      stand-in reproduces both with `crash_after_ping`/`hang` ops, replacing the
      `--slow`/`--hang` CLI flags the real sidecar rejects with `exit(2)`.
      `tests/gate3_crash.rs`.
- [x] **Batch G4 — same-text copy attribution.** `decide_restore` proves a re-copy of
      identical text bumps the sequence and wins (`newer_copy_preserved`), and a
      foreign owner is never claimed. `tests/gate4_attribution.rs`.
- [x] **Batch G5 — clipboard snapshot/restore authority.** The live text round-trip's
      restore is authorized, not deferred. `tests/gate5_clipboard.rs`. The DIB/HDROP
      *structure* validators (`is_valid_dib`/`is_valid_hdrop`) are unit-proven in
      `stet-native`; seeding a real `CF_DIB`/`CF_HDROP` to observe the live restore
      still needs an owner-assisted fixture (the P2 trials only touched text/locale).

Run the owner batch: `cargo test -p stet-native-tests` (G1–G3, no desktop mutation)
then `STET_GATE_CLIPBOARD=1 cargo test -p stet-native-tests -- --ignored` (G4–G5,
mutates the clipboard). The hardware-observed leftovers — a real lost target, a real
elevated app, a real crash, and a real `CF_DIB`/`CF_HDROP` round-trip — are listed with
the rest of the owner work under [Owner testing](#owner-testing--needs-your-hands).

- [ ] Phases 6–9: complete approved product surfaces/storage, read-only import/rollback, blind comparative evaluation/default judgment and release packaging.

[IMPLEMENTATION-PLAN](IMPLEMENTATION-PLAN.md) and detailed contracts retain all required exits. Do not transplant V1 silent fallbacks, expand icon work, weaken exact reconstruction or infer passes from missing observations. Diagnose a current product refusal before choosing a native repair.



