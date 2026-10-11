# Package 2 correctness cutover — compaction checkpoint

Saved 2026-09-30 at the owner's explicit request to pause, compact the chat and revise parts of the original plan.

## Authority and immediate next action

**Implementation is paused for compaction, not finished.** Plan revisions are already being written into `IMPLEMENTATION-PLAN.md`, `REUSE-STRATEGY.md`, `HANDOFF.md` and `CONTINUE.md`; preserve them. On resumption, read their latest contents and the owner's latest instructions before choosing work. Do not infer additional changes, discard current code, start B3, or claim Package 2 accepted.

Current root: `D:\Projects\Software\Stet v2`. This checkpoint owns the technical state and immediate pause; the revised implementation/reuse documents own the new architecture direction. `P2-CORRECTNESS-PLAN.md` records the earlier repair plan and `P2-SCOPE.md` the issued native contract. Reconcile dated owner amendments rather than blindly executing older instructions.

**Latest real isolated gate: 8 passed, 8 failed; exit 1.** Unit-test/build success is not native clipboard acceptance. The latest failures are recorded verbatim below. No fix was made after that gate: the owner requested this checkpoint instead.

### Owner plan revisions already visible in the repository

The concurrent documentation revision was detected and re-read instead of overwritten:

- Prefer suitable libraries, then narrowly adapted upstream code, then new Stet-specific code. The blanket production dependency prohibition is superseded; justified adoption needs provenance, notices, compatibility, minimal features and caller-level proof.
- Keep the active Package 2 graph stable while finishing its repair. Do not slip codec/digest/UI/library migration into another writer's patch.
- No Rust-versus-TypeScript UI preference. Iced is a candidate, not mandatory; a focused Tauri/web or Slint proof may qualify the Package 3 shell. Rust retains native/application authority. No broad framework bake-off or endless DPI repair loop.
- Preserve the Proof Workbench visual direction and approved behavior. A draft/mockup is not desktop interaction acceptance.
- Package order and final safety/migration/release requirements remain. Build the actual Full Correction journey and early engine smoke before expanding product surfaces.
- Explicitly document ordinary-clipboard compatibility, complete-document/fallback capability and separate delivery/restoration outcomes; prepared plain-text success does not prove ordinary compatibility.

Sources: [IMPLEMENTATION-PLAN](IMPLEMENTATION-PLAN.md), [REUSE-STRATEGY](REUSE-STRATEGY.md), current [HANDOFF](HANDOFF.md) and [CONTINUE](../CONTINUE.md). Revision was in flight while checkpointing: reload [DECISIONS](DECISIONS.md) at resumption as well; older framework/dependency statements may be superseded by the dated amendment. No additional unspecified changes are inferred.


## What changed in the working files

These are implemented source changes, not a claim that all native behavior is correct:

| Files | Current implementation |
|---|---|
| `spikes/p0-native/host/src/clip.rs` | Whole snapshot/materialization delegated to a killable helper; fixed registered marker with fresh 128-bit nonce data; locked sequence/owner/nonce authorization; preallocated publication, rollback/final-restore and delayed Unicode blocks; admission serialized against session settlement; `Arc<Snapshot>` recovery retained on failure, blocking new publication while unresolved. |
| `host/src/clip_materialize.rs` | Bounded JSON metadata plus raw binary snapshot payload, streamed directly into final format buffers; strict size/digest/id checks; bounded request/process/IO cleanup or retained cleanup handles; explicit validated private context attachment before test-helper clipboard access. |
| `host/src/listen.rs`, `token.rs`, `hotkey.rs` | Post-publication fresh UIA capture, runtime-id/range/full-document fingerprint verification; actual trigger VK and physical modifiers; final cheap native checks inside admission after clipboard ownership proof; atomic cancellation/admission; restore failure cannot be masked as success/refusal; zero/partial input never replayed. |
| `host/src/verify.rs`, `sidecar.rs`, `uia-sidecar/src/uia.rs` | Endpoint-derived UTF-16 coordinates rather than ordering magnitudes/substring guesses; strict malformed UTF-16 rejection; complete-document evidence, exact UTF-16 totals and 65,536-unit bound; exact surrounding prefix/suffix with allowed newline conversion only in replacement. Missing runtime id/completeness cannot authorize input. |
| `host/src/regression.rs` | Replaced the model-produced false-positive runner with real broker/helper/clipboard/provider subprocess checks, byte comparisons, scoped fault/event gates, finite process/pipe cleanup and kill-on-close Windows jobs. Worker GO handshake prevents fixture creation before job assignment. Private stations are uniquely named and created with `CWF_CREATE_ONLY`; private `Default` desktop and station/desktop checks prevent WinSta0 fallback. |
| `host/src/cli.rs`, `scenario.rs`, `main.rs` | Migrated new publication/Arc restore/count APIs and regression entry; removed a premature CLI helper guard that rejected children before attachment; A15 now reads and compares restored bytes rather than merely asserting they were identical. |
| `host/Cargo.toml` | Added Windows API features for IO, stations/desktops and jobs. Dependency versions/locked graph were not upgraded. |
| `tools/p2-regression.ps1`, `spikes/p0-native/tools/p2-regression.ps1` | Root wrapper plus PS 5.1 preset: locked/offline tests, formatting, all-target Clippy, builds, real non-mutating broker checks and required isolated native checks. Missing workspaces/failing cases fail nonzero; partial modes do not claim a complete pass. Fixed virtual-workspace formatter invocation. |

Unqualified `host/...` and `uia-sidecar/...` paths in this table are under `spikes/p0-native/`.

### Current public contracts worth preserving

- `clip::live_publish_text(&str) -> Result<Publication, ClipError>`; use `publication.sequence()`.
- `clip::live_restore(&Arc<Snapshot>, &Publication)` and `live_restore_capture(&Arc<Snapshot>)`; no whole-snapshot cloning just to move data into an STA.
- `PasteSession::commit_injection(admit, send) -> Result<Option<usize>, ClipError>`; native insertion accounting is `usize`, not `u32`.
- `SidecarClient::read_range(..., expected_sha256: Option<&str>)`; full-document proof uses range `0..0` with no selected-range SHA expectation.
- Regression hooks require an independently validated private station/desktop. Scoped faults support exact id/name and `@once`/`@always`; event gates are owned HANDLEs, not env/file polling.
- Test environment: `STET_EXPECTED_WINDOW_STATION`, `STET_EXPECTED_DESKTOP`. `attach_private_context()` verifies a noninteractive opened station before selection, then validates both objects before clipboard access. No environment means normal production startup without context changes.

Model-switch review found ignored fault results, unchecked restoration outcomes, fake broker framing checks, invalid APIs/fixtures, count mismatches, and context-bootstrap mistakes. They were repaired where recorded above. Old subagent `resolved` reports are not proof; older reports also describe obsolete marker names/file gates. Use current files and runtime evidence. No delegated agent work remains active at this pause.

## Verification: exact scope and freshness

1. Last complete normal-token preset run:
   `powershell.exe -NoProfile -NonInteractive -File tools/p2-regression.ps1`
   from the repository root.
   - Native tests: **210 passed** = host 145 + fake target 15 + UIA 50.
   - UI tests: **26 passed** = application 18 + proof-state 8.
   - Native/UI formatting, all-target Clippy with `-D warnings`, and locked/offline builds passed.
   - Four real non-mutating checks passed: three broker restarts, restart exhaustion, actual framing/EOF/shutdown, and helper protocol without clipboard access.
   - The preset then correctly exited **1**: a medium-integrity token cannot create a fresh uniquely named window station. It did not skip that requirement or touch the interactive clipboard.
2. Subsequent private-context/helper-CLI repairs were formatted and the native workspace rebuilt successfully. All-target native Clippy passed before the final removal of the duplicate CLI guard and richer pump error output. **The entire unit/preset/Clippy set was not rerun after those last changes.** Do not present the earlier full run as a fresh all-green qualification of the final checkpoint source.
3. Owner explicitly approved **only launching the built isolated native runner through UAC** to finish verification. No registry, service, scheduled-task, policy or owner-clipboard changes were authorized. The elevated run used the same workspace-built executable, with stdout/stderr saved under native `evidence/`.
4. Latest elevated native command: `stet-p0-native.exe regress --isolated-clipboard` — **exit 1**, 8/16 checks passed. This is the current native result, not the earlier all-EOF failures.

Latest persistent log:
[`p2-correctness-isolated-1790786117588270000.log`](../spikes/p0-native/evidence/p2-correctness-isolated-1790786117588270000.log).

| Native case | Observed result |
|---|---|
| `child_context` | PASS: helper reaches the validated private context and answers the actual protocol. |
| `empty_rich_roundtrip` | FAIL: expected `Restore`, got `SkipNewerCopy`. |
| `unsupported_private_oversize` | PASS. |
| `prealloc_failure` | PASS. |
| `recoverable_rollback` | PASS. |
| `persistent_restoration_failure` | FAIL: expected persistent restore error/retained original, got `Ok(SkipNewerCopy)`. |
| `competing_publication` | FAIL: retained restore error says snapshot differs from the preallocated publication original. |
| `copy_after_snapshot` | PASS. |
| `copy_before_restore` | FAIL: native rendezvous did not enter. |
| `materialization_receipt_honesty` | FAIL: clipboard changed after snapshot. |
| `settlement_caps` | FAIL: clipboard changed after snapshot. |
| `runner_timeout_cleanup` | PASS: forced worker timeout kills the owned descendant. |
| `expired_session` | FAIL: clipboard format IDs/names/bytes changed. |
| `delayed_provider` | PASS: actual responsive delayed provider bytes captured. |
| `hung_provider` | PASS: actual hung provider yields timeout, does not change the sequence, and helper exit is checked. |
| `pump_queued_busy_cancel` | FAIL: every registration reports Win32 **1459**, requiring an interactive window station. Private noninteractive station is not a legal location for this real hotkey registration test. Do not waive it or report it passed. |

Earlier retained logs document the progression only:
- `p2-correctness-isolated-1790784737733463300.log`: fresh stations created, helpers/providers failed context checks.
- `p2-correctness-isolated-1790785377646705500.log`: inheritable handles/private Default desktop alone did not fix std subprocess attachment.
- `p2-correctness-isolated-1790785947573875300.log`: timeout cleanup passed; the duplicate CLI pre-validation still blocked helpers.

No `SendInput` or owner-app paste was executed by these regressions. Clipboard mutations used only verified fresh private stations. No new B1/B2/B3–B8/A9 owner acceptance was obtained. Current UIA coordinate/full-document changes have unit coverage, not new real browser/IME acceptance.

## Where diagnosis should resume — after plan reconciliation

Do not rerun the reported failures just to confirm them. They are current evidence.

1. Read the latest revised implementation/reuse/decision documents and owner instructions, then determine which native requirements remain applicable. Preserve the active repair graph; do not migrate infrastructure inside this unfinished patch.
2. Investigate owned-publication sequence/owner authorization and snapshot equivalence in `clip.rs`: `live_publish_text`, `owner_claim`, `decide_locked_guard`, `restore_guarded`, `live_restore`, `transaction_body`, `publish_paste_text`. Fresh isolated stations still falsely skip a requested restore or refuse a session. Root cause is **not yet established**; do not loosen guards or change budgets to make tests green.
3. Audit regression inputs against the new preallocated-original restore contract. In particular, `competing_publication` performs a final restore with the snapshot taken after its second publication; that may be a **fixture/contract mismatch**, not a production defect. This is a hypothesis, not a fix or a passed case.
4. Resolve the missing pre-restore rendezvous and expired-session byte mismatch using event/fault seams and exact representation comparisons.
5. Give the real hotkey-pump test an appropriate runtime surface. A separately bounded, non-clipboard interactive pump check is a candidate; no SendInput and no simulated registration success. Reconcile the latest plan before choosing that change.
6. Rerun current-source tests/format/all-target Clippy/builds, then safe broker and isolated native gates. Full gate must stay nonzero until every applicable mandatory case actually passes. Native correctness does not replace manual browser/Electron/IME/elevation/focus/DPI acceptance.

Current budgets were not relaxed to hide failures. Windows still provides neither atomic multi-format publication nor atomic UIA validation plus SendInput. A render is materialization evidence, not reader identity or guaranteed last consumption. Keep partial input uncertain and never replay it.

## Source/binary snapshot identity

The saved [SHA-256 manifest](evidence/p2-correctness-checkpoint-2026-09-30.sha256) covers 15 changed source/config/script files and three built executables. **All 18 identities were verified using independent Python binary SHA-256 reads while checkpointing.** Paths are relative to the repository root. This is an identity manifest, not a full repository backup or Git commit.

Latest host binary: `spikes/p0-native/target/debug/stet-p0-native.exe`

```text
1e267d8f4d39ac4f6abf71d4fe0653fd54451f688d62fbebe90fc205198a5d56
```

Verification caveat: this Windows `sha256sum -c` invocation reported three executable mismatches even though direct binary-mode hashes and independent raw-byte verification matched the manifest. The tool discrepancy was reported; it is not evidence of changed binaries or a native gate pass.

No source edits were made while writing this checkpoint. No config/system changes, permanent deletions, Git reset/clean or new live listener launch were part of checkpointing. Preserve unrelated owner changes.

## Remaining work state

- Completed before pause: correctness plan/edge matrix; independent model-switch source review and reachable repairs.
- Paused, **not complete**: clipboard ownership/recovery integration; final validation/receipt outcomes; UIA integration acceptance; deterministic regression/preset qualification; final documentation/runtime gate closure.
- Completed by this checkpoint request: technical state captured and linked from continuation/status/task/goal files; concurrent owner plan revisions preserved and linked. Additional unspecified changes are not invented.

Historical P0 owner closure and B1/B2 evidence are preserved. Package 2 remains in flight; Packages 3–9 have not started. This pause is an owner-directed checkpoint, not another request to keep executing the old plan.
