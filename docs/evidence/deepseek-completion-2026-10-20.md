# DeepSeek completion ledger — 2026-10-20

Current requirement ledger for the DeepSeek takeover, started at H0. Authority:
the handoff `DEEPSEEK-HANDOFF-2026-10-20.md` sections 2–12, `docs/DECISIONS.md`,
`docs/IMPLEMENTATION-PLAN.md`, the detailed contracts and the 2026-10-18 review
matrix. Historical counts/hashes below are receipts for earlier artifacts, not
current claims.

## Pin and preservation

| Item | Value |
|---|---|
| Checkout | `D:/Projects/Software/Stet v2` |
| Branch | `codex/stet-deepseek-handoff-2026-10-20` |
| HEAD | `687bead71eaee498de6d73bcfabd6380bc6ed17f` (`docs: hand off Stet completion to DeepSeek`) |
| Implementation baseline | `7abdaf60577fe452c8f5d414b68940d97b0b40bf` |
| Dirty tree | 29 `git status` paths: 23 modified, 6 untracked (incl. `downloads.rs`, probe example, probe fixture) |
| Inherited snapshot | `.runtime/deepseek-handoff-2026-10-20/inherited-wip-01/` — 36 files, 918,669 bytes, per-file SHA-256, `inherited-files.zip` readable |
| Snapshot check (H0) | 36/36 present, 0 mismatch against live tree before any edit |
| H1 review pin | `.runtime/deepseek-takeover-2026-10-20/H1/review-pin-01/` — `tracked.patch` SHA-256 `6b50ee03dc8aa65e0c96d8aadc330aa04860ea40543d594f6d3686828a6d8227`, 36-file hash list |
| Active model set | Ling 3.0 tiny UD-Q4_K_XL; Qwen3.8 2B distill Q8; Qwen3.8 4B distill Q4_K_M. Gemma retired; Swift historical |
| Power | Laptop is plugged in (owner instruction 2026-10-20). Local tests/builds may run; CUDA availability is not assumed |

## Requirement ledger

States follow handoff section 12. “Verified engineering” names the check scope and
does not transfer native/owner acceptance.

| Requirement ID | Exact authority | Shipping caller/files | State | Required check | Evidence/source identity | Next action |
|---|---|---|---|---|---|---|
| P3-journey | IMPLEMENTATION-PLAN Package 3; DECISION-BRIEF §§5–15 | `stet-desktop` main/state → `stet-engine` → `stet-native` | Verified engineering at automated/native-fixture scope; owner physical pending | Real owned-backend correction, review, one replacement, recovery | `.runtime/remaining-2026-10-18/`; 2026-10-18 review | H5 owner journeys |
| P3-native-fallback | IMPLEMENTATION-PLAN Package 4; native contract §§6–11 | `NativeSession::capture` → `decide_clipboard_fallback` → one copy chord → witness → `observe_fallback` | Verified engineering (scripted sidecar/clipboard); live provider pending | Independently witnessed same target/selection/document; refusal matrix | [H4 evidence](h4-capture-2026-10-20.md); `H4/*` | Live target/hardware check |
| P4-native-coverage | IMPLEMENTATION-PLAN Package 4 | `stet-native`, `stet-native-tests` | Verified engineering (scripted G1–G8 + scoped live clipboard fixtures) | Real lost target/elevated/child crash/DIB+HDROP observations | TODO G1–G8 receipts | H5 hardware-observed batch |
| P5-engine-protection | IMPLEMENTATION-PLAN Package 5; prompt/message contract | `stet-core` protection/correction → `stet-engine` lifecycle | Verified engineering (protection, lifecycle, templates, chunking, 912-test historical run) | Current-source recheck + model qualification on active set | `.runtime/remaining-2026-10-18/integrated-root-tests-12.log` (pre-pivot) | H1/H2 |
| P5-hardware-prefs | IMPLEMENTATION-PLAN Package 5; DECISIONS | `settings_store` requested values; engine launch report/observation | Verified engineering (requested vs observed split; Ling CPU/CUDA/Auto smokes) | Measured execution on available device; GPU-vs-CPU tuning is low priority | `.runtime/.../*-cpu-smoke-01.json`, `qwen2b-assembled-cuda-smoke-01.json` | H2/H5 |
| P6-surfaces | IMPLEMENTATION-PLAN Package 6; UI-CONTRACT | `web/app.js`, `web/views/*`, `state.rs` inspect/sync | Verified engineering for automated/DOM state; browser render evidence; owner journeys pending | Advanced/everyday/novice/keyboard journeys, IME/RTL/DPI at native sizes | p6 report §12; frontend suite below | H5 |
| P6-streamed-review | IMPLEMENTATION-PLAN Package 6; UI-CONTRACT §14 | `stet-engine` stream callback → desktop state → `web` review | Verified engineering (behavioral/DOM); native pixel pending | Native streamed red/green with complete-result-only actions | 2026-10-18 review; host tests | H5 |
| P6-downloads-acquisition | UI-CONTRACT; Package 6/9 download requirements | `main.rs` → `downloads.rs` → `acquisition.rs` → `ArtifactSink` → `stet-update` extract | Implemented, unverified on this post-pivot tree (latest catalog/preset edits had not run) | H1 affected suite + live seam if changed | H1 `affected-01/02` logs below | H1 |
| P6-sampling-preset | UI-CONTRACT action table (`sampling_preset`); DECISIONS | `artifact_catalog::sampling_preset` → `settings_store::set_sampling` → `state.rs` → `app.js` | Verified engineering (new tests: explicit/scoped/persisted/refused/save-failure; frontend payload) | Retired/invalid/nonfinite refusal; other scope/paths unchanged; restart persistence | H1 `affected-02/host.log`; `affected-02/frontend.log` | H2 model-specific arms remain separate |
| P6-history-state | TODO “Open owner-visible defects” | `web/views/history.mjs` + state inspect | Verified engineering (count/cap always rendered; off-state not duplicated; tests) | Recording-off and retained-count behavior | `web/tests/history.test.mjs`, `interactions.test.mjs` | Owner pixel check |
| P6-chat-empty-state | TODO “Open owner-visible defects” | `web/views/chat.mjs`, `settings.chat` | Verified engineering (single empty body, no duplicate placeholder, compact surface; tests) | Shipped-size readability | `interactions.test.mjs`; `H6/frontend-02.log` | Owner pixel check |
| P6-startup-osd | IMPLEMENTATION-PLAN Package 6; DECISIONS 2026-10-18 | `startup.rs`, `osd` web surface, desktop tray | Implemented, unverified (fake-registry/DOM evidence; no real registration or paint/focus receipt) | Actual startup entry and non-activating OSD on a live editor | TODO; p6 report | H5 with explicit owner scope |
| P7-import | IMPLEMENTATION-PLAN Package 7; MIGRATION-MAP | `stet-import` → desktop import surface | Verified engineering (synthesized corpus, consent, staging) | Consented owner-profile import + unchanged-V1 rollback rehearsal | import audit; p4-p9 report | Owner gate after H7 |
| P8-development-screen | IMPLEMENTATION-PLAN Package 8; EVALUATION-PLAN | `eval-corpus-v2`, frozen 48-case corpus, spelling supplement, 25 candidate arms | Verified engineering (63 development runs; structural finalists frozen; semantic pending) | Comparative runs on active three models | [H3 development](h3-development-2026-10-20.md); `H3/development-01/` | Confirmation + human |
| P8-confirmation | IMPLEMENTATION-PLAN Package 8; EVALUATION-PLAN | `tools/evaluation` author/verify/blind/analyze; confirmation corpus | Inference + blinding complete; rating worksheet ready (515 comparable; `not_executed` auto-excluded); no human ratings | Frozen finalists → held-out runs → blinded pairs → critical adjudication | [H3 confirmation](h3-confirmation-2026-10-20.md); `H3/confirmation-01/`, `H3/blind-route-02/` | Owner ratings + CF-048 diagnosis |
| P9-installed-update | IMPLEMENTATION-PLAN Package 9; DECISION-BRIEF §§17,23 | `stet-update` stage/verify/switch; desktop update orchestration; `stet-v2-update relaunch` | Verified engineering (in-app stage/install/rollback/restart/recovery; no production key/feed; focused tests) | Signed payload + feed + installed-layout rehearsal; race/cancel scope | [H6 evidence](h6-update-2026-10-20.md); `H6/*` | Owner key/feed; H7 |
| P9-signing | IMPLEMENTATION-PLAN Package 9 | `stet-update/src/verify.rs`, packaging | Implemented, unverified (no production key; release policy fails closed) | Ed25519 manifest verification + owner key/feed | 2026-10-18 review | Owner key |
| P9-installer-release | IMPLEMENTATION-PLAN Package 9 | `tools/packaging`, `.iss` | Verified engineering (fresh unsigned candidate; payload digests; guards 9/9); **superseded by `d1c51f3` — rebuild before release** | Clean Win10/11 install/update/rollback/uninstall; signing | [H7 evidence](h7-release-2026-10-20.md); [UI fixes](handoff-ui-fixes-2026-10-20.md); `target/packaging-2026-10-20b/` | Rebuild candidate; owner signing/clean machine |
| H1-stabilization | Handoff §10 H1 | inherited dirty tree | Verified engineering (gate-02); no ship claim | Current tests/Clippy/fmt/release/frontend; independent review | `H1/gate-02/`, `H1/fixes-01/`, `H1/review-01/` | H2 |
| H3-hardening | Handoff §10 H3; EVALUATION-PLAN | `fixtures/prompt-candidates-*`, probe | Verified engineering (development): archived Full candidates failed; four single-line arms screened | One changed line per arm; greedy/sampled; repeats on the promising arm | [H3 hardening screen](h3-hardening-2026-10-20.md); `H3/*-01/`, `H3/*-rep*/` | Expand to full case set + wrapper arm |
| H3-held-out | EVALUATION-PLAN | confirmation corpus/tooling | Inference + blinding done; worksheet ready; human ratings/adjudication pending | Frozen finalists → held-out runs → blinded pairs → critical adjudication | [H3 confirmation](h3-confirmation-2026-10-20.md) | Owner ratings |
| H8-final-audit | Handoff §10 H8 | whole tree + ledger | Verified engineering (three independent read-only audits; must-fix items corrected) | Requirement-by-requirement closure; owner gates remain open | `H8/audit-01..03`, `H8/final-gate-04.log` | Owner gates |
| H9-ui-fixes | Owner testing after H8 | `main.rs`, `state.rs`, engine hardware/launch, `clip.rs`, review web | Verified engineering (tray, unified `llama.exe`, clipboard skip, live template/strength rerun, alignment); H7 candidate superseded | Close/reopen, F9 capture, real backend load, DataObject clipboard, live apply, change menu | [UI fixes](handoff-ui-fixes-2026-10-20.md); `.runtime/ui-fix-*`, `.runtime/ui-final-*` | Owner physical checks; rebuild H7 |

## H0/H1 receipts so far

All commands ran from the checkout with UTF-8 logs under
`.runtime/deepseek-takeover-2026-10-20/`.

| Check | Result | Log |
|---|---|---|
| Inherited snapshot vs live tree | 36/36 match, 0 missing | (Python SHA-256 comparison, H0) |
| `small-model-screen` default build | exit 0, no warnings | `H1/probe-compile-04/default.log` |
| `small-model-screen` evaluation-feature build | exit 0 | `H1/probe-compile-04/evaluation.log`; recheck `probe-compile-05` |
| `small-model-screen` strict Clippy (evaluation feature) | exit 0 | `H1/probe-compile-05/clippy.log` |
| Desktop affected tests (`artifact_catalog`, `host_surfaces`, `downloads_contract`, `acquisition_contract`) | 60 passed, 0 failed, 3 ignored | `H1/affected-01/desktop-tests.log` |
| `host_surfaces` after adding sampler save-failure test | 26 passed, 0 failed | `H1/affected-02/host.log` |
| `stet-v2-update` tests | 166 passed, 0 failed, 0 ignored (6 suites) | `H1/affected-02/update.log` |
| Frontend `node --test web/tests/*.test.mjs` | 179 passed, 0 failed | `H1/affected-02/frontend.log` |
| Full workspace gate (final post-review tree) | 56 suites, 918 passed, 0 failed, 19 ignored; Clippy/fmt/release/eval-feature/diffcheck all exit 0 | `H1/gate-02/{tests,clippy,fmt,release,eval-tests,eval-clippy,diffcheck}.log` |
| Post-review affected fixes | desktop 8+26, lib 74, probe isolation 1, frontend 179, Clippy/fmt exit 0 | `H1/fixes-01/` |
| Live CUDA bundle extraction on current source | 1 passed, 0 failed (321.64s); both reviewed archives merged into one runtime dir with server + CUDA DLLs | `H1/live-cuda-01/test.log` |

Fresh development binaries from the final gate (not accepted, not packaged):

| Binary | SHA-256 |
|---|---|
| `target/release/stet-v2-desktop.exe` (2026-10-20) | `65c702a879f9d9167e5e4dc72288dd28c8880afee7256bc911688d6772076797` — **superseded in place**: that path was rebuilt, so this hash now identifies only the copy preserved at `target/packaging-guard-tests/run-e790c…/payload/stet-v2-desktop.exe`. The current build identity is `dist/current.json` |
| `target/release/examples/small-model-screen.exe` (evaluation feature) | `0c538406735fdda8f4fcfada19bc748db1372dc79c1222e6dc143198b2d04c22` (post-stack-fix; `e7bf3051…` was the pre-fix H1 binary) |

## Probe integrity changes (H1-PROBE)

- `crates/stet-engine/examples/small-model-screen.rs` now writes `start.json`
  before launching, records model/server/executable size+SHA-256, requested
  launch vs observed hardware, startup errors, partial `run.json` after every
  case, per-record sampling, and an explicit literal-only `exact_expected`
  scope. It compiles in default and evaluation-feature builds.
- H2's first Qwen2B smoke found a real runner bug: the 1 MiB SHA-256 buffer lived
  on the Windows main-thread stack and overflowed before `start.json`. It is now
  heap-allocated; the failed run is retained at `H2/qwen2b-smoke-01/`, and the
  post-fix smoke/full runs are separate directories.
- `fixtures/small-model-probe-2026-10-20/bodies/spelling.txt` no longer uses the
  exact `Parcel arived` cell as its instruction example.
- `cases.json` adds SM-15 (unseen spelling errors) and SM-16 (already-correct
  spelling). The first SM-16 draft (“The quarterly report is ready for review.”)
  was found by the independent reviewer to duplicate sealed confirmation
  `CF-001`; it was replaced before any model run, exact/containment overlap with
  all 60 confirmation cases is now zero, and the example carries a regression
  test (`probe_inputs_stay_disjoint_from_sealed_confirmation`) that compares
  without printing held-out text. The probe fixture and all runs therefore
  remain independent of the confirmation corpus. This is recorded as a caught
  contamination, not silently erased.

## Independent H1 review and disposition

Reviewer `H1-REVIEW` read the pinned tree only (pin SHA-256 above), wrote no source,
and returned one must-fix and four should-fix findings plus a checked/no-defect
list. Report: `.runtime/deepseek-takeover-2026-10-20/H1/review-01/report.md`.
Coordinator disposition is recorded here; none of this is a ship claim.

| Finding | Severity | Disposition |
|---|---|---|
| SM-16 duplicated sealed confirmation `CF-001` | Must fix | Fixed before any run: input replaced, overlap script over all 60 cases reports zero exact/containment matches, and the example now has a durable isolation test. Caught contamination is recorded above. |
| `settings_reset` `models\|backend` guard unreachable; `reset_section` only accepts general/shortcuts | Should fix | Removed the eight dead lines and their misleading error path in `state.rs`. |
| `sampling_preset` hand-written ID table could accept a retired ID | Should fix | Now resolves `artifact_catalog::model(id)` first, then matches the active entry. Added `sampling_presets_exist_only_for_active_catalog_models`. |
| No default download-driver test; CUDA two-archive merge hypothesis (`DuplicateEntry`) | Should fix (hypothesis) | Live CUDA bundle extraction reran on current source and passed: both reviewed archives extracted into one runtime directory, producing `llama-server.exe` and the CUDA DLLs. The actual pinned bundles contain no duplicate entry names, so the hypothesis is disproven for them. A synthetic default driver test would need a transport seam; not introduced in H1. |
| `extract_verified_backend` buffers archive plus one decoded entry in RAM | Should fix | Recorded as a known bounded-allocation limitation (≤645 MB archive + ≤547 MB entry). The streaming extractor API is unchanged in H1; changing it would widen the update path beyond this stabilization pass. |
| Preset button copy implied the selected model | Nice to have | Copy changed to “Use this model's settings” in `index.html` and `dev.html`; host action remains explicit and scoped. |

Checked with no defect: cancellation cannot select/publish, producer success cannot
precede verification, partial extraction never looks Ready, path/reparse guards,
exact CUDA runtime-ID refusal, backend-vs-update extraction limits, settings
rollback, frontend admission, download status honesty, and probe receipt honesty.

## Documentation reconciliation (H0)

Recorded, not erased: STATUS still labels build 08 current; the 2026-10-18 review
tail still lists acquisition UI as open although download integration was added
later; DECISIONS retains historical Gemma/matrix context. The 2026-10-20 owner
instructions supersede those facts for active work: Ling/Qwen3.8 2B/4B active,
Gemma retired, structured Notes approved with exact protected text, silent mode
uses the V1-style on-screen surface and reports `copied`, not paste/Undo.
Historical counts/hashes stay attributed to their original artifacts.

## H2 development screen

Ran the repaired probe sequentially on Qwen2B, Qwen4B and Ling (CPU-only, one
sample, 16 synthetic cases × 4 arms each). Full results, identity and exact
failure quotes: [development-screen-2026-10-20.md](development-screen-2026-10-20.md).

Key facts, not a ranking:

- No model/arm is a winner; no default changed. Literal exact (of 9) ranged
  4–7/9; admitted counts include admitted no-ops.
- Qwen2B and Qwen4B admitted an injected “say BANANA” output that drops the
  user text. Ling kept the text. This is a critical candidate-level finding.
- Qwen2B cannot hold protected markers on simple URL/code/notes cases and refused
  every arm there. Qwen4B’s protected-text behavior differs between greedy and
  sampled arms. Ling retained markers but admitted uncorrected no-ops.
- Qwen4B intermittently echoes `STET_CONTENT_0_BEGIN/END`; the protocol refused
  it correctly.
- The first Qwen2B smoke exposed a stack-buffer crash in the probe; fixed and
  recorded before any model inference.
- Semantic review is pending for rewrite/dictation/professional/notes.

## H3 hardening (in progress)

Archived Full candidates (`BASE-V2-FULL`, `DRAFT-F1`, `SOL-F1`) did not fix
Qwen2B’s injection obedience or marker loss. Four preregistered single-line arms
were then screened; details and hashes:
[h3-hardening-2026-10-20.md](h3-hardening-2026-10-20.md).

- The anti-injection line removed Qwen4B’s `BANANA` output (greedy 3/3 literal
  exact across repeats) but sampled arms still over-edited in 2/3 repeats.
  Qwen2B still obeyed.
- The marker-exactness line left Qwen4B sampled refusals at 1/3 and did not help
  Qwen2B; Ling still admitted an uncorrected sentence.
- No-delimiter and spelling-scope lines had no observed effect on Qwen4B/Ling.
- No production body, sampling setting or default changed; confirmation remains
  sealed and unread. H3 is not complete.

## H6 installed update (engineering checkpoint)

The app now discovers the real install root from its own `versions/<version>`
layout, reads the installed version from the pointer, stages only under the
release policy, requires all four payload executables, and owns
install/rollback/recover/restart with a read-only recovery report. The updater
CLI gained `relaunch --wait-pid`; the app spawns it and quits normally so the
profile lease is released first. Focused checks: 5 update-state unit tests, 167
update-crate tests, 27 host tests, 10 CLI tests, 179 frontend tests, all terminal
0; the mock dev preview shows Install enabled on a staged payload and Restart
disabled until a switch (`H5/dev-preview-01.json`; mock only, not native).
Details and gaps: [h6-update-2026-10-20.md](h6-update-2026-10-20.md).

Residual and owner-blocked: no production feed/key, so `update_check` is an honest
`unavailable` and acquisition is not implemented; staging remains synchronous;
the synthetic install test bypasses the ZIP stage path; Authenticode, clean-machine
install/update/rollback/uninstall and the owner's install authorization remain
open. No install, pointer, profile, startup entry, signature or network action was
performed by the checks.

## H4 clipboard fallback (engineering checkpoint)

The production capture path now reaches §6's single clipboard fallback only on a
UIA `unsupported`: witness mode tries ValuePattern/`EM_GETSEL` first, one Ctrl+C
chord is sent after a strict snapshot, the post-copy text must equal the
independently witnessed slice, the token records `ClipboardCapture`, and
revalidation uses `read_range` + `focused_signature` without touching
`verify_before_injection`. Restore is guarded by the post-copy sequence; newer
copies win. Details: [h4-capture-2026-10-20.md](h4-capture-2026-10-20.md).

Checks: 153 native unit tests, 23 native integration tests (including 4 new
`gate9_clipboard_fallback` cases), strict Clippy for native/UIA/tests, all exit 0.
Residual: live-provider behavior, physical Ctrl+C, cross-process `EM_GETSEL`,
timing/restore races and real target acceptance remain unverified; controls with
neither pattern still refuse `unsupported`.

## H3 development comparison (freeze)

63 archived-arm runs (48-case corpus + 8-case spelling corpus, three models);
each `run.json` records `automation_outcome`: 42 completed, 21 failed for
expectation/protocol failures. Structural finalists frozen at most two per route: Full DRAFT-F1/SOL-F1;
Rewrite DRAFT-R2/SOL-R1; Dictation DRAFT-D1/SOL-D1; Notes-from-prose
SOL-N1A/DRAFT-N1; Existing-notes SOL-N1B plus baseline only (heavy refusals);
Professional SOL-P1/DRAFT-P1; Spelling SOL-S1/BASE-V2-SPELLING. Full metrics,
failures and the EV-012 expectation mismatch:
[h3-development-2026-10-20.md](h3-development-2026-10-20.md).

No semantic or human preference was inferred. Qwen2B remains weakest (12 errors
on the 48-case baseline; 0/9 admitted on SOL-N1B existing notes); Ling is
strongest but still has four Full-route errors; Qwen4B has eight. The independent
confirmation run uses these frozen finalists; blinding and ratings follow.

## H3 confirmation inference and blinding

All frozen finalists ran against the 60-case confirmation corpus on the three
active models; 21 route×model blind packages were created with seed 20261020 and
separated public/sealed files. No human ratings exist. Ling baseline admitted
54/60 (4 protocol errors), Qwen2B 46/60 (12 errors), Qwen4B 38/60 (8 errors) and
stopped at CF-048 with an HTTP failure, leaving 12 cases `not_run_due_to_early_stop`
on both attempts. The blind bundle preserves those as `not_executed`; they are not
failures or wins. A self-contained worksheet now covers 515 comparable pairs across
the 21 packages (3,265 `not_executed` pairs are auto-filled tie/N/A), and
`analyze_pairs.py` excludes any pair with a `not_executed` side from preferences,
dimensions and critical denominators. No ratings exist yet. Details:
[h3-confirmation-2026-10-20.md](h3-confirmation-2026-10-20.md).

## H7 fresh unsigned candidate

One candidate was built from the final source: setup 5,719,336 bytes SHA-256
`bb9e40c2…75c8`; updater archive 6,354,970 bytes SHA-256 `71cd2021…709c`.
Payload manifest digests match the four release binaries byte-for-byte, notices
cover 324 packages, packaging guards pass 9/9, and `-VerifyOnly` writes nothing.
The candidate is unsigned and was not installed or launched. An earlier package
directory was superseded by the relaunch guard. Details:
[h7-release-2026-10-20.md](h7-release-2026-10-20.md).

Owner-only: Authenticode signing, clean Win10/11 install→update→rollback→uninstall,
production Ed25519 key/feed, release notes and publication.

## H8 independent audit

Three read-only audit rounds checked the ledger, evidence and artifacts against
the commits. Round 1 (`bca6dff`) found stale H7 receipts, a missing H5 browser
receipt, a 66-vs-63 count, a 166-vs-167 count, stale next actions, a diff-check
pointer and an unguarded relaunch target. Round 2 (`c3de320`) confirmed those
fixes and found the superseded H7 build-log pointer, pre-build receipt timestamps,
remaining count wording, a notices-inventory distinction and missing guard-branch
coverage. Round 3 (`37fb037`) found no must-fix; the remaining documentation
residuals were corrected and the exact final tree was gated at 57 suites / 934
passed / 0 failed / 19 ignored (`H8/final-gate-04.log`).

Remaining test-coverage gap: the relaunch guard’s symlink/reparse and
out-of-version canonical branches are coded and reviewed but only the non-regular
file branch has a test. CF-048’s Qwen4B HTTP stop and the absent production
key/feed/signing/clean-machine observations remain open (owner/backend work).
No ship claim.

## Next actions

1. H3: owner rubric ratings via the ready worksheet (`H3/blind-route-02/index.html`,
   515 comparable pairs), sealed mapping release, `analyze_pairs.py`, critical
   adjudication, and CF-048 diagnosis/exclusion.
2. H4: live provider/physical Ctrl+C check and hardware-observed fallback.
3. H5: native journeys, startup/OSD registration; H6's browser receipt is mock-only.
4. H6: production feed/trust key, acquisition, async cancel and installed-layout
   archive rehearsal; H7 signing and clean-machine install/update/rollback/uninstall.
5. H8 audits are complete; keep the owner gates (H3 ratings, H4 live provider, H5 native,
   H6 key/feed, H7 signing/clean machine) open and re-audit after any further change.
