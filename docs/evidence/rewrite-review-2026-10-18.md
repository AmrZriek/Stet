# Rewrite review — 2026-10-18

## Scope and conclusion

Reviewed the 17-commit Package 4–9 batch `ab6d197..789c98f` (October 17–18,
Asia/Dubai), its callers, tests, and surviving requirements in the current
implementation plan and contracts. The initial V2 working tree was clean. V1's
four older uncommitted tracked files were read and left unchanged; its archived
planning and Crashpad runtime artifacts are not new V2 implementation.

The product has substantial implementation, but the earlier **“only owner
verification remains” claim was incorrect**. Automated breadth and completed
board cards do not close product/native/engine/import/evaluation/release exits.
The matrix below identifies unfinished engineering separately from owner-only
judgment and environment qualification. Original archived plans remain
provenance; current owner amendments and contracts remain authoritative.

An unrelated writer reset the review edits twice. The owner then confirmed that
no other agent was working. The recovered changes were restored and completed.
Recovery files under `.runtime/final-auditor-reverted/` are an intermediate
checkpoint, not the final patch or final test evidence.

## Repairs

### Native and engine safety

- Paste materialization/quiet time no longer triggers restoration of the prior
  clipboard before exact target-document verification. Possibly inserted input
  keeps corrected text available for a late consumer. Uncertain results retain
  the prior snapshot for explicit guarded Restore prior / Keep current actions;
  newer clipboard copies win. Document delivery and clipboard settlement remain
  independent outcomes. No automatic replay is introduced.
- A crashed helper no longer permanently poisons fresh captures. A new request
  can restart failed transport within the existing lifetime restart budget;
  the failed request is never replayed.
- Cancellation observed in the final streaming callback wins over buffered
  completion and revokes correction eligibility. Chat cancellation keeps a
  healthy backend available.
- Overflow chunk assembly refuses added logical breaks instead of trimming
  them away before structural admission.
- Runtime token measurements reject malformed token-ID arrays before generation.

### Desktop and persisted state

- Chat receives the captured source it claims to read, uses its actual cancel
  token during loading/inference, renders partial output and errors, and caches
  a separate backend by server/model/context identity. Overlapping sends and
  busy conversation mutations are refused without changing existing turns.
- Shortcut edits register on the hotkey owner thread before persistence. OS
  conflicts restore prior registrations; save failures roll back both settings
  and OS bindings. Inspection reports actual registrations, including rollback
  failures. Queued old hotkey messages cannot invoke a newly assigned slot.
  Imported bindings also reach the pump rather than claiming active from storage.
- Corrupt, malformed and future-schema config fallback stays read-only.
  Failed writes restore the last saved in-memory values. Loaded backend paths
  cannot silently change while an old model process remains active.
- Fractional top-k and invalid context sizes are refused, not rounded/clamped.
  GPU-layer/flash-attention values are visibly preserved but unsupported by this
  launcher; they are no longer presented as applied settings.
- First-run Welcome and persisted chat mode are applied at startup. Import also
  synchronizes live chat mode. Failed chat-mode writes preserve the conversation.
- History count/cap remains visible with recording disabled, including retained
  records in General settings.
- Import requires preview and explicit consent, distinguishes preservation from
  actual replacement, offers an explicit V2-settings replacement choice, and
  reloads imported history/settings instead of leaving the live UI stale.
- Imported default strengths now resolve before defaults merge and preserve exact
  row IDs/bodies, including older/custom instructions. Custom selected-state is
  accurate. Disabled/grammar/schema rows are refused visibly, and editing their
  instructions preserves constraints and unknown fields. Creating a custom row
  cannot silently overwrite a built-in or an existing custom ID.
- Failed update staging exposes its error, clears stale staged-state claims,
  rejects non-upgrades and bounds archive/manifest reads before extraction.

### Storage, migration and updates

- First import preserves existing V2 configuration unless replacement is explicit.
- Re-import does not resurrect cleared history. Source-profile/config/history
  identity distinguishes snapshots and profiles while preserving earlier archives
  and V2 edits. A missing destination config is no longer mistaken for a converged
  completed import.
- Carrying imported history is one atomic retained-record write that preserves
  recording consent. A failed import cannot leave history silently enabled.
  Source reads enforce the existing 8 MiB bound before allocation and during reads.
- Malformed history provenance cannot establish verified delivery/undo authority.
  Future history/config schemas are refused without overwriting bytes, including
  schema integers outside u32.
- Failed update verification revokes earlier verification. Switching rechecks
  payload/manifest identity, upgrade eligibility and owning install root.
  Rollback revalidates the previous payload before changing the pointer.
  Staging/version reparse-directory escapes are refused.
- Installer shortcuts/postinstall launch follow the current-version pointer.
  Installer source checks reused version directories/non-upgrades/corrupt pointers
  at installation time and publishes the pointer through sibling atomic replacement.
  Inno compilation/runtime remains unverified; source edits are not installer proof.
- Packaging tests use a synthetic profile. Evidence auditing requires literal true
  data-root proof and recorded image hashes/sizes. Seed containment rejects prefix
  siblings. The negative hook test isolates the production fallback profile too.

## Evaluation integrity

Preserved the original corpus and v1 runner. Added the explicitly versioned
`crates/stet-engine/examples/eval-corpus-v2.rs` development evaluator:

- recorded protocol/expectation failures return nonzero after saving `run.json`;
- unchanged already-good text is not falsely flagged as missed repair;
- incomplete/unexecuted results cannot acquire successful protocol evidence;
- executable/source/lock/prompt identities, actual Git HEAD, component revisions
  and dirty state distinguish current compiled code from the historical freeze;
- mismatched compiled/current source blocks inference.

The first freeze (`81632b7`) used runner `73f91dcd…` and manifest `abdd6d33…`.
Commit `3b2f3dd` changed them while retaining corpus version 1. At review start,
the preserved v1 runner is
`7bcd1fd28ac50af70ce6596137575bdeb939a76434de84ccff2153909fd940d5`, and manifest is
`f11c8b42d0b4ebf418c15a4ce5b2032295e9745c67e3a9524941f8a5c38bfe0b`.
The evaluation-plan frozen table disagrees with these identities. Earlier labels
do not certify later runs. New comparative/confirmation work needs explicit
corpus/evaluator versions; this review does not silently repin v1.

No model comparison, human judgment, winner or default is claimed by structural
verification. No model service was started for this review.

## Surviving requirements: delivered versus unfinished

| Package | Implemented breadth | Unfinished engineering | Acceptance requiring environment or owner |
|---|---|---|---|
| 4 | Adversarial scripted G1–G8, formats/accounting/provider checks, crash recovery | Safe automatic clipboard-capture fallback still has no production caller | Current ordinary-browser/native/Electron postconditions, late-consumer behavior and real verified Undo |
| 5 | Lifecycle/protection/stream/context/overflow paths | Separately bounded larger-output completeness retry; applying and measuring unsupported hardware preferences; explicit template/binary compatibility coverage | Real-server readiness/template/chunking and supported model qualification |
| 6 | Review, settings, history, chat, tray, welcome, transactional shortcuts; follow-up adds Keep all and eligible contextual term protection | Stable streamed red/green review remains incomplete; custom binding task choices need completion; acquisition/download/setup and actual startup registration remain limited | Keyboard/IME/RTL/large-text journeys and current native shell behavior |
| 7 | Read-only typed importer and synthesized corruption/reimport cases | Remaining unsupported custom structured-generation controls must stay visibly preserved/refused, not silently ignored | Consented owner-profile and unchanged-V1 rollback rehearsal |
| 8 | Frozen structural screen and corrected versioned evaluator | Comparative candidate arms/runs, blinded result preparation, independent >=60-case confirmation corpus and paired analysis; existing development corpus lacks Spelling cases | Blind human pairs/ties and critical-case adjudication after result preparation |
| 9 | Bounded stage/verify/switch/rollback mechanics, installer source | Actual signature verification; installed updater/UI integration, acquisition/HTTPS/redirect checks, provenance/license inventory | Compiled installer, clean Windows 10/11, real signing and separately authorized publication/cutover |

`stet-update/src/verify.rs` currently refuses every signature-required policy;
obtaining a certificate alone cannot complete that implementation. The desktop
update surface stages local archives beneath the profile's `update` directory
and does not implement the installed-version update journey.

Two recorded product choices remain unresolved: Notes-from-prose generation
versus correction-only admission, and silent-mode delivery/notification behavior.
Disabled Notes is not completion of the original conversion requirement. These
choices were not silently made during review.

## Verification

Final integrated checks passed on the repaired tree:

| Check | Result |
|---|---|
| `cargo fmt --all -- --check` | pass |
| `cargo check --workspace --all-targets --locked` | pass |
| `cargo test --workspace --locked` | **622 passed, 0 failed, 7 intentionally ignored** |
| `cargo test -p stet-v2-engine --example eval-corpus-v2 --locked` | **8 passed** |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | pass |
| `cargo build --release --workspace --locked` | pass |
| `node crates/stet-desktop/web/tests/run.mjs` | **129 passed** |
| PowerShell parsing of verify/packaging scripts | pass |
| `tools/packaging/test-packaging-guards.ps1` | **6 passed**, synthetic profile |
| `tools/verify/test-evidence-guards.ps1` | **6 passed**, offline synthetic metadata |
| `git diff --check` | pass |

Command receipts are local under `.runtime/review-2026-10-18/`. A generated debug
test PDB that failed with LNK1201 was preserved under `.runtime/build-pdb-recovery/`;
relinking then passed without changing source or debug/safety policy.

Release artifact identities from this build:

| File under `target/release/` | Bytes | SHA-256 |
|---|---:|---|
| `stet-v2-desktop.exe` | 14,825,984 | `BD34DA48E89065A04AC8CCD6BD620D07FD9D27260BB3E2B9AC8A40388E93ED97` |
| `stet-v2-uia.exe` | 344,064 | `3A952421EFC348FC0EFDC624E53E19FAFA6B7A9A9472F15A0D823389DAF1C39F` |
| `stet-v2-clipboard.exe` | 305,152 | `9C8E5BEC3C3AD313DD01A82B08A6179358C5AB8258304839DF5B60E2A4C812BA` |

The preceding binaries were copied to
`.runtime/review-2026-10-18/pre-review-build/` before rebuilding. Earlier screenshots
and grades remain evidence for their named earlier artifact, not this build.

The isolated native probe compiled, but `CreateWindowStationW` returned Access
denied (`0x80070005`) before any clipboard access. No elevation or interactive
clipboard fallback was attempted. Its owner-HWND teardown/full-and-partial-count/
newer-copy assertions remain **unexecuted**. The separate browser harness mounted
Chat and About/import correctly with synthetic data; import consent/replacement
were initially off and Run import disabled. Browser fixtures do not prove native
delivery or an actual import.

Physical clipboard ownership/teardown, real target behavior, keyboard/IME/DPI,
personal-profile import and clean-machine installer qualification are distinct
from headless Rust/JS/source-script checks. No personal profile was imported,
installer executed, version switched in the owner's installation, or release
published by this review.

## Follow-up review after `fee5f0f`

The owner requested another independent pass and explicitly authorized a cheaper
ClinePass reviewer. This pass found additional reachable defects. The earlier
review was substantial, but it did not establish a defect-free or feature-complete
product.

### Additional repairs

- Frontend confirmation dialogs reset their acceptance result before each use;
  Escape cannot reuse a prior Confirm. Empty Enter cannot bypass editor validation.
  Editor/menu actions retain their opening job/revision, including same-revision
  new jobs. Rejected settings/custom instruction/shortcut/term/chat writes retain
  drafts and cannot report success before acknowledgement. Duplicate pending Chat
  submissions are blocked.
- Import reads consent/history/replacement controls from the clicked panel and
  clears them when the chosen source changes. The importer binds execution to the
  exact source snapshot previewed, before any destination writes; failed previews
  and selections revoke the old preview. Late failures reload actual persisted
  settings/history and reconcile hotkeys; reports acknowledge possible partial
  writes. Strength selection and template clearing are now one atomic save.
- Invalid Chat drafts are validated before changing source, so they cannot erase
  an earlier conversation. History read/write failures surface as host warnings.
- History Copy reads only the exact open record and works without a live review.
  Admitted edits and Keep all update that record's text, including edits after
  explicit Retry. Cleared/evicted/imported/verified records are not repurposed, and
  failed recording cannot reuse an older job's history identity.
- The planned Keep all original action now restores captured bytes through a
  narrow core method requiring an existing complete, current, uncancelled,
  unattempted proof. It accepts no caller text and preserves change IDs. Ordinary
  ambiguous edits remain refused; rejected edits do not publish mutated segments.
  Contextual Never change term is limited to one identifiable original term.
- Overflow splitting recognizes standalone CR as well as LF/CRLF without changing
  separators. Windows sidecar arguments containing quotes round-trip through
  `CommandLineToArgvW`, including quotes without whitespace.
- A failed clipboard restoration invalidates its stale publication guard while
  retaining the saved original. Another Restore cannot discard that original by
  misclassifying our partial restoration as a newer user copy.
- Import accepts legitimate desktop update/legacy-settings/quarantine artifacts.
  V1 timestamps require the real fixed-width calendar shape, preventing hostile
  year overflow. Update staging rechecks managed ancestor directories after
  handle creation, refusing substituted junctions. Manifest and CLI archive reads
  enforce existing size limits before and during allocation; declared total-size
  overflow is refused.

New frontend interaction tests execute the shipped handlers against a small
DOM/bridge stand-in. The original failures were reproduced before fixing them.
These tests verify event/dispatch/error behavior; they do not establish browser
layout, WebView2 behavior, or native/physical acceptance.

Keep all and contextual term eligibility close those two engineering omissions.
The other unfinished requirements in the matrix remain open: capture fallback,
bounded completeness retry, streamed diff, custom hotkey tasks, actual hardware
preferences/setup, evaluation preparation and runs, installed updating/signature
verification and release qualification. No Notes/silent product decision was made
by this review. No personal profile, interactive clipboard or installation was used.

### Follow-up verification

| Check | Result |
|---|---|
| Workspace Rust tests | **646 passed, 0 failed, 7 intentionally ignored** |
| Versioned evaluator tests | **8 passed** |
| Frontend pure/structural/handler tests | **147 passed** |
| Workspace/all-target check and strict Clippy | pass |
| Formatting and diff checks | pass |
| Workspace release build | pass |
| Packaging / offline evidence guards | **6 / 6 passed** |

Local receipts: `.runtime/review-2026-10-18/followup-*.log`. One intermediate
desktop build/test attempt failed on a compile typo and a transient locked test
executable; both were resolved before the final integrated pass. The evidence
guard wrapper initially inherited an expected negative child exit code; the
standalone terminating-error-aware wrapper exited zero after all six assertions.
No failure was suppressed or test/safety policy weakened.

The additional OMP reviewer used `cline-pass/deepseek-v4.1-flash` with
`--thinking max`; runtime messages confirm that provider/model. Its first
ephemeral run reached the ten-minute cap without a final report. Its 146 completed
messages/tool results were restored as a native session with the same ID
`01a14ed8-a7b6-72bf-8805-823b32adefc4`, then resumed with a twenty-minute limit.
The resumed read-only review finished and identified one additional low-severity
UI mismatch: History Copy appeared enabled while clipboard work was busy.
The coordinator verified and fixed the enabled state and reason. The proposed
alternative of dropping busy/current-state clipboard gates was not adopted;
those gates protect active transactions and stale clicks. No other new verified
defect was reported in that bounded flow review. This is independent source
review, not executed native/clipboard evidence. A duplicate narrower run was
stopped when the original session was recovered.

| Final file under `target/release/` | Bytes | SHA-256 |
|---|---:|---|
| `stet-v2-desktop.exe` | 14,852,608 | `077B683EFC10645103C78A4483662DDB354F74441106F18F975DE784C9BA2144` |
| `stet-v2-uia.exe` | 344,064 | `3A952421EFC348FC0EFDC624E53E19FAFA6B7A9A9472F15A0D823389DAF1C39F` |
| `stet-v2-clipboard.exe` | 305,152 | `C433B479DA698CAD1E6696ABC38A2C8F49EE69B9FAC5A895465EC15516E8BF3E` |

The preceding review binaries were preserved under
`.runtime/review-2026-10-18/followup-pre-build/`. The new candidate has **no pixel,
live clipboard, browser/editor, owner-profile, installer or release acceptance**.
Earlier fixture/screenshot results remain bound to their earlier artifacts.

## Remaining implementation pass — 2026-10-18 (in progress)

The owner requested finishing all surviving work and authorized bounded OMP workers
using `cline-pass/deepseek-v4.1-flash` at max effort. This pass is active, not a
release acceptance or a claim that every remaining task is done. The preceding
follow-up binary identity above still names that earlier artifact.

Implemented in the current working tree:

- One larger-output completeness regeneration per correction job, only after a
  well-formed `length` finish followed by DONE, with fresh measured slot capacity.
  It never retries filtering, malformed output, post-output transport failures,
  cancellation or native delivery. A regenerated chunk resets presentation to the
  completed prefix; partial output cannot become replacement authority. Rejected
  attempts are retained in RAM diagnostics. Six socket/decoder/transaction
  regressions cover success, exhausted budget, no room, cancellation, missing DONE,
  transport failure after empty output, and chunk-prefix presentation.
- Read-only streamed red/green diff; ungenerated source remains visible, known
  protected markers are restored for display and split markers are withheld.
  These segments have no change IDs, and all completion actions remain gated.
- Custom strength/template shortcut choices, exact stored-row resolution and
  frozen bodies before capture; missing, ambiguous, disabled, empty and unsupported
  rows refuse visibly. Coordinator reviewed source and tests, including conflict
  rollback and shared protection admission.
- Owner-approved structured Notes mode with a separate `WRAP-V2-NOTES-1` wrapper.
  New Markdown structure is permitted only on that route; exact ordered protected
  atoms, XML syntax, complete finish, stale/cancel/single-attempt gates remain.
  Ordinary correction, existing-notes editing and custom instruction layout policy
  remain covered by their earlier regressions. The decision is recorded in DECISIONS.
- UI debts for History off/count, Chat empty state and repeated sampling help,
  unavailable-reason placement, model-path tooltips and GPU Auto placeholder.
  Behavioral tests pass; the worker's Chrome checks are dev-harness observations,
  not native WebView2/pixel/IME/minimum-window acceptance.
- 60 new authored confirmation cases and integrity/near-duplicate checks, plus
  blinding and paired-analysis tooling. Coordinator review found and returned
  missing source text and publicly reversible assignment data, and strengthened
  corpus binding, output-directory separation and analysis integrity checks.
  Root verification: 26 Python tests pass; the frozen 60-case authoring check and
  corpus verifier pass. Confirmation inference, finalist selection and human
  judgment have not run. Old frozen `route_execution` metadata records the
  pre-decision Notes limitation; current DECISIONS and the updated evaluator
  supersede that limitation without rewriting the frozen cases.

Real product-engine evidence under `.runtime/remaining-2026-10-18/`:

- `chunked-ling-01` failed with a typed Http outcome and no proof. A subsequent
  `chunked-ling-02` completed three sequential chunks. All 64 expected parcel
  repairs match under the existing delivery contract's logical line-ending
  comparison; raw bytes differ because the model emits LF inside CRLF chunks.
  Readiness/template/tokenizer proof passed. The initial transient failure is
  retained and this is not a universal stability or model-quality claim.
- `integration-ling-01`: 8/9 admissions pass, partial XML refuses
  `Protection(MarkerMismatch)`; Notes output is unchanged prose. Ling is therefore
  still unqualified for the affected tasks.
- `integration-swift-01`: all nine admissions pass, including the prescribed eight
  framing cases and the added Notes case. Notes actually produces headings and
  bullets while preserving the URL, code, named owners, Friday and the explicit
  absence of approval. Semantic qualification and human preference are still open.

Root engine tests pass after repairing an older fixture that claimed a second
completion failure but actually failed the second template-rendering request.
The frontend suite currently passes 162 tests. Final integrated workspace, strict
Clippy/fmt/check/release checks and a new host artifact receipt remain pending as
OSD/startup/hardware integration proceeds. Intermediate failures are preserved in
ignored logs, not relabelled as passes.

Active bounded workers at this checkpoint: V1-style on-screen status module,
engine GPU/flash launch settings, and explicit startup-registration module.
No live startup registration, personal import, native input/clipboard transaction,
installer execution, signing or publication has occurred in this pass. Remaining
capture fallback, acquisition/update/signature journeys, full comparative evaluation
and physical/clean-machine/human gates retain their original scope.

#### Subsequent integration checkpoint

All earlier OMP workers finished. A new startup-integration worker was stopped
before any edits while the owner requested verification of the DeepSeek 1017
revision. ClinePass exposes an undated ID and its response gives no revision;
the explicit subscription ID with `-1017` returns 404. No paid-provider switch
was made. Coordinator integration continued directly.

OSD, GPU/flash request handling and startup are now integrated in source. The
GPU Auto frontend/host contract mismatch was caught and fixed; 167 frontend
tests pass. Startup tests cover guarded write/readback/save/rollback, foreign and
concurrent values, persisted preferences, command quoting and the Windows Run
command-length limit. Installed launch follows the version pointer with a
strict optional tray flag; the host starts hidden and shows itself on tray
failure. Import and General reset do not register startup. A bounded pointer
reader prevents an oversized current record from stalling startup inspection.
The updater is a Windows GUI-subsystem process for hidden login launches and
attaches its parent's console for ordinary commands; CLI pipe-output checks
exercise its existing error and manifest results.

This checkpoint does not establish a real login, native OSD/focus behavior,
measured GPU offload, release qualification or completion of the remaining
original-plan requirements. No live startup registration was changed. Final
workspace gates and the new artifact identity are still being collected.

#### Model screens and independent startup review

The 48-case Ling development screen completed with 43 admissions, four engine
errors and one selection refusal. Its process correctly exited nonzero for
protocol-expectation failures EV-012, EV-036, EV-037 and EV-039. The first three
refused marker mismatch; EV-039 refused protocol failure. Swift admitted ten
cases, then EV-011 failed with Http and stopped the run. Its remaining cases were
not executed in that run. Neither result qualifies a default or universal task
support. Frozen budgets, cases and guards were preserved. Ling used the debug
evaluator and initially spent several minutes hashing its GGUF; Swift used the
optimized evaluator. Overall elapsed times are therefore not a model-speed
comparison. Outputs identify their own compiled sources, evaluator and artifacts.

An independent eight-case spelling development supplement now fills the route
omission in the original screen. Root read the case text, recomputed every byte
hash/scalar count and corpus digest, and ran the Rust structural verifier: eight
admissions, no integrity/unmet cases. It is synthetic development material, not
held-out confirmation or a replacement for the frozen 48 cases. Spelling runs
are separate evidence. `.gitattributes` now prevents automatic CRLF conversion
of byte-pinned corpora, prompt bodies and the frozen evaluator. All original
development case blobs still match their frozen hashes.

Independent startup review found a real tray-dispatch bypass of the explicit
transaction plus unknown-checkbox/conflict-help/enabled-state issues. Both UI
entry points now use one injected dispatcher; meaningful fake tests exercise
its branch and reject malformed values. Unknown registration renders unchecked,
and unavailable tray toggles are disabled. The review's console-handle hypothesis
was rejected against Microsoft's [GetStdHandle attach/detach contract](https://learn.microsoft.com/en-us/windows/console/getstdhandle):
attaching populates console handles except explicitly inherited standard handles.
The real unobserved-Explorer-launch error gap gets a MessageBox fallback only
when stderr is absent. Interactive/native display remains unaccepted. Uninstall
cleanup for an owned startup registration is being implemented separately.

The fallback scout verified that current unsupported UIA outcomes lack a positive
selection witness. A Ctrl+C result can equal copy-current-line output, and neither
sequence change nor searching the copied text in the document proves selection.
The existing full-document/range/final-validation guards therefore remain intact.
The detailed local scout identifies orphaned policy and clipboard primitives plus
the missing generic selection capability. A transient UIA recapture would not
close automatic replacement on genuinely unsupported surfaces; that larger
requirement remains open rather than being replaced with copy-only behavior.

### Compiler and independent review checkpoint — 2026-10-19

The owner approved installing the compiler for this task. Root rechecked the downloaded
Inno Setup 6.7.3 installer against SHA-256
`9c73c3bae7ed48d44112a0f48e66742c00090bdb5bef71d9d3c056c66e97b732`
and a valid Pyrsys B.V. Authenticode signature immediately before executing it. The
current-user compiler installation exited 0, with no restart required. Local receipt/log:
`.runtime/toolchains/inno-6.7.3/`. This authorized tool installation did not execute a
Stet product setup or change a Stet startup value.

`build-installer.ps1 -SkipBuild` with the explicit installed ISCC path exited 0. The
current `stet-v2.iss`, including uninstall startup reconciliation, compiled without
diagnostics. Root verified the resulting setup: 5,374,166 bytes, SHA-256
`f1123696af18fcf8ef95413cdc3f8f367c6b58c2e71184892918933252af35e3`,
Authenticode status `NotSigned`. The update archive hash was
`561a92ed7f0ea9e1c0b6c5e03710a6a87dd14393a8a887c3091121992c9ad749`.
Artifacts/log are under `.runtime/remaining-2026-10-18/installer-compile-01/`.
This packages integration build 02, whose desktop hash is
`D32FF1A93A0361439CB1FFEC33F888BE46861B8309E29B7336EDE8EBACB78359`;
it predates the artifact-sink/signature changes now under review. No product
install/uninstall, startup cleanup execution, interruption or clean-machine behavior
is inferred from compiler success.

The completed additional model runs preserve every failure:

| Run | Deterministic result | Limits |
|---|---|---|
| Ling spelling supplement, 8 cases | 8 admitted; no protocol expectation failures | Root read every corrected output: SP-003 retains `mispelled`; SP-006 retains `withut` and `recieved`. Admission is not spelling quality. |
| Swift spelling supplement, 8 cases | 8 admitted; no protocol expectation failures | Root read every corrected output, including repairs on SP-003/SP-006 and unchanged protected text. No blind human preference or default selection. |
| Qwen3.8-4B Q4_K_M development, 48 cases | 39 admitted, 8 engine errors, 1 selection refusal; exit 1 | Protocol failures EV-012/034/035/036/037/038/048; marker mismatch EV-039. All cases accounted for; 47 require inference, one refuses selection. No winner. |
| Qwen3.8-4B spelling supplement, 8 cases | 7 admitted, SP-004 protocol failure; exit 1 | Root read every result. SP-003 retains `mispelled`; SP-006 repairs both misspellings. This arm remains unqualified for spelling. |

Run directories are `spelling-ling-01`, `spelling-swift-01` and `dev-qwen4b-01` under
the same local remaining-work root. These are development runs, not the held-out
confirmation tranche. Swift ran with substantial host/GPU memory pressure; compilation
overlapped some model runs. Recorded timings therefore do not establish a controlled
speed/resource ranking. The original development freeze remains unchanged.

Two sequential real-engine hardware probes with Ling also completed: explicit GPU
layers `0`/flash attention `off`, then GPU `auto`/flash attention `on`. Both reached
Ready through the real tokenizer/template checks and reconstructed all three chunks.
All 64 parcel repairs matched the expected text after LF/CRLF normalization; exact-byte
comparison was false because the model returned LF. The native input path was never
authorized by these probes. Local evidence: `hardware-cpu-off-01` and
`hardware-auto-on-01`. CPU probe load/correction were 5,137/36,024 ms; Auto/On were
12,389/9,499 ms. Workers were active, so these are observations, not a controlled
comparison. CPU environment capture includes the actual backend command line with
`--gpu-layers 0 --flash-attn off`; the Auto/On environment sample arrived after its
backend exited, and therefore records no process sample. Engine reports truthfully
label launch settings requested. Actual offloaded layer counts are not measured.

Root rejected the artifact worker's first custom SHA-256 implementation and supplied
the existing workspace `sha2` dependency. Review of its replacement then found an
unpinned ancestor and a partial-file pathname publication race. A second bounded
follow-up requires handle-based no-overwrite publication and ancestor/partial protection;
the component is not accepted yet and does not close HTTPS acquisition or onboarding.

The signature worker implemented strict Ed25519 manifest verification under a pinned
public key with synthetic-key tests, but root review found normal rollback still used
the development policy, sidecar open could follow a substituted reparse point, and new
tests assumed no compile-time key. Those engineering fixes are in progress. No production
trust key or signing credential has been supplied; no release signing is claimed.

Root independently reviewed the signature follow-up: normal rollback now uses the
release trust policy, explicit unsigned rollback requires the development flag, the
sidecar opens without following a Windows reparse point, and tests cover both configured
and unconfigured compile-time public keys. The worker's final invocation hit its harness
deadline after writing its receipt and executing the checks; that terminal exit is not
treated as success. Root's own workspace test run completed with 763 passing tests,
zero failures and seven intentionally ignored; strict workspace/all-target Clippy also
exited 0. One later artifact alias check passed separately; final-source checks and a
fresh release build follow. No production trust key is configured.

Root added real `FSCTL_SET_REPARSE_POINT` coverage to the artifact tests using existing
Windows bindings enabled for tests only. A positive control successfully turns an empty
scratch directory into a junction; the same operation during ingestion fails while the
partial exists, and final bytes stay exact with no file written into the redirect target.
All 22 artifact tests pass on this host, with no reparse case skipped. Root also fixed
superscript COM/LPT device aliases and dot-component spelling that `Path::components`
normalizes away. The worker found zero-access guards ineffective; actual guards request
directory-list access. The leaf guard yields to the open partial before handle-based
publication because retaining it blocks Windows' own rename. Broader filesystem and
transport qualification remain distinct from these measured cases.

An additional root finding fixed pre-existing `current.new` truncation: pointer writing
now requires a new file and refuses an occupied name, retaining interruption evidence.
Both focused tests passed, including a real file symlink whose unrelated target stayed
unchanged and the prior `current` pointer stayed selected. This does not close the
remaining verification/publication race: pointer and profile-store staged writes still
need a complete handle-based filesystem review before adversarial release acceptance.

The read-only requirement reconciliation also found stale active Notes/OSD/compiler
acceptance instructions, absent Auto/CPU/CUDA backend selection, unmeasured effective
hardware settings and missing distribution notices. Documentation correction is in
progress. Acquisition, prompt finalists/confirmation/blind materials, safe capture
fallback, installed updating and release qualification remain active engineering work;
official artifact sources/licenses can be researched without making them owner-only.

### Integrated source/build checkpoint 03 — 2026-10-19

Root's final source check completed **764 workspace tests passed, 0 failed, 7 intentionally
ignored** across 48 nonempty suites; no reparse fixture was skipped. Strict workspace
Clippy (all targets), formatting and diff whitespace checks pass. Release workspace build
exited 0. These checks do not transfer prior native/pixel acceptance to the new binary.

| Artifact | Bytes | SHA-256 |
|---|---:|---|
| `stet-v2-desktop.exe` | 15,157,248 | `23C67B9BF2F16505A1A4D6B51D4C308552FD58D3D17717CD1DAC46ECC18FDD0B` |
| `stet-v2-uia.exe` | 344,064 | `3A952421EFC348FC0EFDC624E53E19FAFA6B7A9A9472F15A0D823389DAF1C39F` |
| `stet-v2-clipboard.exe` | 305,152 | `C433B479DA698CAD1E6696ABC38A2C8F49EE69B9FAC5A895465EC15516E8BF3E` |
| `stet-v2-update.exe` | 519,680 | `414EA02AD183148B9DD819DCBA7392CB9C8DCD10E344A39C55BC65E1CD2F2E70` |

Receipt: `.runtime/remaining-2026-10-18/integrated-build-03.json`, with exact command,
checkout head and dirty status. Logs: `integrated-tests-05.log`, `integrated-clippy-04.log`,
`integrated-release-03.log`, `artifact-root-tests-02.log`, `pointer-partial-root-tests.log`.
The earlier 167 frontend, 26 evaluation-tool, six packaging and six offline evidence
guards remain their recorded checks; later source work did not modify those paths.

A second `build-installer.ps1 -SkipBuild` compiled that exact release payload and exited
0. Latest setup: 5,417,550 bytes, SHA-256
`9d7d5f5b26dcde7a04430729aa08f7e40799ffaa908e01cad3c1afbf397d44ac`;
update archive SHA-256 `cc621dbcdfe84d9d3550e1ce3dbf3274e82540fa1e16bf133e66f4be5a4702b7`.
Local artifacts/log: `installer-compile-02/` and `installer-compile-02.log`. The product
setup was not executed; it remains unsigned. First compiler/build-02 evidence above is
retained as historical provenance.

Root reviewed the documentation worker's changes to G12, Notes checks/tray, silent
overlay checks, compiler facts and bounded engine items. They now reflect the recorded
owner decisions and measured evidence, preserving failed Ling observations and historical
disabled Notes provenance. No new owner check was marked passed. The two-hour PC sleep
caused simultaneous worker deadlines; workers were resumed afterward. A read-only
filesystem repair scout and bounded dependency-notice tooling worker are active next.

### Dependency inventory and filesystem investigation — 2026-10-19

Root reviewed the development-only notice tool, then removed raw Cargo failure output
that could disclose credential-bearing registry URLs, sanitized public source URLs, and
removed a fabricated GPL fallback for a workspace package with no declared license.
All 13 offline tests pass, including a full-output credential omission and unknown-license
regression. Root's own real offline scan exited 2: 319 packages (10 workspace,
309 third-party) with 12 explicit missing-license-text blockers. The output is diagnostic,
not distribution approval. Evidence: `dependency-notices-root-tests-01.log` and
`dependency-notices-root-01/`; the upstream research worker is tracing exact crate
revisions and fetching candidate original notices for independent review. The tool is
not in the installer pipeline, and no notice bundle is in the current setup.

The filesystem scout identified additional concrete pointer, profile backup/quarantine
and bounded-read races. Root checked an external capability-library option rather than
assuming a new dependency would fix them: registry-checksummed `cap-primitives` 4.0.2
source shows Windows relative open support, while rename opens parents then uses
pathname `std::fs::rename`. It does not itself bind publication to the already-verified
source handle. No dependency was adopted or production code copied. Source receipt is
under `cap-primitives-source-01/`; the full repair must retain source identity, bounded
no-follow reads, recovery behavior and pointer/version/profile preservation. These are
engineering tasks, with adversarial tests required before claiming the races closed.

Root's subsequent review found a concrete inventory omission: `plist`'s crate package
does contain `LICENCE`, contrary to the worker's claim that every missing-text result
was a real package omission. The scanner now accepts that spelling. All **14** tool
tests pass; root's fresh scan (`dependency-notices-root-02/`) reports **11** blockers.
Earlier 12-blocker outputs remain historical evidence, not the current result. Upstream
candidate notices were obtained, including exact crate-VCS revisions; those candidates
still need independent review and supplement/packaging integration.

### Profile filesystem repairs and reviewed notices — 2026-10-19

Integration build 04 completed before the later changes below: **767 workspace
tests passed / 7 intentionally ignored**, strict workspace Clippy and release build
exit 0. Desktop: 15,160,832 bytes, SHA-256
`F5904EF6B4D774004BC6AECB0062ACAEC30121B5A9263CC5B75EEAE598703017`.
Receipt/logs: `integrated-build-04.json`, `integrated-tests-06.log`,
`integrated-clippy-05.log`, `integrated-release-04.log`. It contains the bounded
profile read repair; subsequent source work needs a new full gate/build identity.

Root independently verified all 13 candidate license texts against fresh official
upstream bytes and matched the exact crate checksums, VCS revisions and upstream
manifest declarations. The selectors source at its pinned commit matches the
registry source byte for byte and expressly refers to the canonical MPL 2.0 URL.
The reviewed catalog now binds 11 missing package-local notice cases, preserving
the original header and full steward text for that explicit case. Root found and
had the worker fix a second issue: matching any same-name/version lock entry could
apply a supplement from a different registry. Matching now requires the original
resolved source and that exact source's lock checksum. All **28** notice tests
pass independently. Root's new scan (`notices-root-scan-03/`) covers **324** packages
with **zero blockers** after the desktop native-TLS dependency addition. This is
source/provenance and text inventory evidence, not legal compatibility or notice
sufficiency approval. Packaging integration is still in progress.

Root's later profile-store repairs retain the same file identity through staged
write/flush/rename, reject a staging reparse point or pre-existing hard link before
truncation, and pin path ancestors. Directory creation walks checked, held parents.
Ordinary retained staging files remain reusable after interruption. Backup copies
use a checked source and staged entry replacement; quarantine creates its target
exclusively. Windows aliases, device names and alternate streams are refused before
mutation. Oversized input is refused before touching current/backup/quarantine.
Diagnostic append/clear uses the same guards, and rotation renames the held source
without replacing an occupied slot. Real link/alias/ancestor/busy-writer and recovery
tests exercise these paths, including unchanged outside targets. No power-loss or
multi-process transaction acceptance is inferred.

Updater pointer/manifest/payload reads now inspect and read the same no-follow
ordinary handle with write/delete sharing denied. The oversized-manifest test had
kept its fixture writer open; root closed that writer before checking the quota,
preserving the new independent active-writer refusal test. Affected store/updater
suites: **243 passed, 0 failed, 0 ignored**, strict all-target Clippy exit 0
(`store-update-fs-tests-01.log`, `store-update-fs-clippy-01.log`). Pointer/payload
publication, transaction authority and physical installed journeys remain open.

Both default ClinePass DeepSeek Flash max sessions were continued with fresh
60-minute allowances after the owner's hibernation notice. The HTTPS foundation
is under root review; request cancellation and dropped-future behavior require
correction before integration. The notice worker owns packaging integration. No
new physical acceptance, signing, product installation or publication is claimed.

### Independent 1017 review and integration limits — 2026-10-19

The owner requested the explicit `cline-pass/deepseek-v4.1-flash-1017` model at
max effort. Completed workers reported that exact model identity. Their summaries
remain leads: root independently checked the code and reran decisive tests.

The filesystem audit found a real pre-existing data-preservation defect: an
oversized document was classified as corrupt without knowing its schema. A save
could replace a future-schema document (while retaining quarantine bytes). The
store now propagates the quota refusal, leaving current/backup bytes and entries
unchanged. Regression cases place the future schema before and after large
padding; no prefix parser is used to guess the schema. Root also fixed retained
copy failures to distinguish reading the source from writing the destination.
Affected store/updater tests pass (`fs-audit-root-fixes-tests-01.log`).

Diagnostic reads still followed links and used unbounded pathname reads after a
metadata check. They now share the store's bounded no-follow same-handle reader,
retaining the existing skip policy for oversized files. All three slots are
inspected so dangling links are refused. All **13 diagnostic contract tests pass**,
including active/rotated links, exports, active-writer refusal, oversized retention
and a fresh missing profile (`diagnostic-read-root-tests-01.log`).

The latest full workspace run (`integrated-tests-08.log`) **failed** two desktop
failure-injection cases: ancestor READ-sharing guards interfered with unrelated
Temp sibling renames. Earlier green full-gate receipts do not certify this tree.
An isolated root-only guard probe passed an independent rerun: **73 observations,
0 unexpected**, including ancestor rename/FSCTL refusal, intermediate-junction
resolution and successful unrelated sibling renames. Evidence:
`fs-root-admission-root-rerun-01.log` and its retained JSONL fixture. The production
guard repair and retained `current.new` recovery reporting are still being reviewed.
Payload verification-to-publication and concurrent transaction authority remain open.

Notice packaging is now wired and independently exercised: **29 Python tests**
and **9 PowerShell packaging guards** pass (`notices-root-tests-04.log`,
`packaging-root-guards-03.log`). The latter compiled the unsigned setup from the
existing build-04 binaries and verified notice contents in payload/manifest/ZIP.
The scanner has **324 resolved packages, zero blockers**. Exact-hash license
assets are marked `-text` to preserve bytes on fresh Windows checkouts. This does
not establish legal compatibility, distribution approval or a source-fresh release.

The 1017 workers produced useful independently confirmed findings, including the
schema defect. Some receipts still misattributed earlier fixes or overstated what
an observation established. No controlled model comparison or numeric quality
score is claimed. Capture scouting also confirmed that ValuePattern/EM_GETSEL
already exists while the production clipboard fallback remains absent; IA2 needs
actual offset/full-document/provider proof before it can grant native authority.
No product install, real startup/import, signing, publication or new physical
acceptance was performed in this checkpoint.

### Integrated build 05 — 2026-10-19

Root independently reviewed and reran the integrated repairs: **816 workspace
Rust tests passed, 0 failed, 8 intentionally ignored**; strict workspace/all-target
Clippy, formatting, release workspace build and **167 frontend tests** pass.
The two sharing-error failures from run 08 now pass with the original desktop
fixtures restored. Logs: `integrated-tests-09.log`, `integrated-clippy-08.log`,
`integrated-fmt-06.log`, `integrated-frontend-03.log`, `integrated-release-05.log`;
artifact receipt: `integrated-build-05.json`.

Desktop: **15,435,264 bytes**, SHA-256
`AB5DB80A99696F48B2F3C93604CF5A5BA6191502880454201856D802F6CDD9C7`.
Updater: **579,072 bytes**, SHA-256
`5AD956A963748BA2A581539668454C54DF5024CF8303A5E79401D3EAB0E990F4`.
UIA/clipboard helpers retain their build-04 identities.

This includes the root-only guard repair, schema/quota preservation, diagnostic
bounded no-follow reads, same-handle staged pointer publication and retained
pointer recovery reporting. Recovery reports even a dangling `current.new` link,
preserves entries, and gives inspect/retain/move-aside guidance without performing
that operation. Create-conflict errors preserve their real OS source. Root tightened
the final-path buffer bound and retained ordinary separator spelling compatibility.

Acquisition review reproduced an exposed-seam lifecycle hang: a source could retain
a sender after error/panic/timeout, leaving the blocking sink join waiting forever.
A separate terminal signal and cancellation-aware receive now wake the reader;
source success is still the only route to completion, and published exact bytes
remain successful. The production HTTP source did not retain senders; no actual HTTP
hang was claimed. The integrated contract suite covers all six retained-sender exits.
Root separately ran the real native-TLS pinned HTTPS smoke: **1 passed**, exact
1,483-byte alloc license/hash (`acquisition-root-live-01.log`). TLS-negative and live
redirect qualification remain unverified; UI/catalog acquisition is still absent.

Root independently reran the payload publication probe
(`payload-publication-root-rerun-01.log`). It confirms the remaining close-then-move
verification window and that pathname rename can replace an empty destination
directory, whereas held-source no-replace rename refuses an occupied target.
Held descendants prevent directory movement, so simply retaining all verification
handles before the move is not a working fix. The next repair must bind directory
publication and final retained verification to the pointer switch. This engineering
item stays open. No physical native, installed-product, signing or release/cutover
acceptance is inferred from this build.

Build-05 installer/readback also passed: setup **5,574,391 bytes**, SHA-256
`64769B5EEB5B5BAFF5FDFB166D1038680E6CD15C6B1878CDFC4A12FB79BC8F48`,
Authenticode `NotSigned`. Update ZIP SHA-256
`6E0CB5EDD0CFA572E62FF0B5903C42DB425696BCEEB1600F0D5C136A6221EC1E`.
Root independently waited for the actual updater subprocess (GUI-subsystem direct
PowerShell invocation returns before completion), verified its exit 0 for all
seven declared payload files, and matched all eight ZIP entries including the
manifest to staged bytes. All three notice files are present. Receipts:
`installer-compile-05.log`, `installer-payload-root-05.log`,
`installer-readback-05.json`. No setup was executed or trust key configured.

Final staging found CRLF metadata in the new supplement catalog under the broad
byte-preserving attribute. The catalog is project-owned JSON, so it now uses
`text eol=lf`; only upstream license texts retain `-text`. No upstream bytes or
body hashes changed. Staged whitespace checking passes. All **29 notice tests**
pass again (`notices-root-tests-05.log`). Packaging run **06** regenerated the
build-05 installer with that final catalog: **5,572,952 bytes**, SHA-256
`4F7898A63CA4659083F8F3F9AA37C771218E815ABC44D2A2D407DE86F7F2A72D`,
`NotSigned`; update ZIP SHA-256
`292A8B5B2976F5B888FB62087B9BC4A96B361BC45FB20F6625796F372F86AC2C`.
Root readback again verifies all seven declared files and all eight ZIP entries
(`installer-compile-06.log`, `installer-readback-06.json`). The earlier run-05
artifacts remain retained historical evidence. Desktop build identity is unchanged.

### Exact candidate archive and root follow-up — 2026-10-19

The 25 candidate task bodies are now archived with seven exact source snapshots,
distinct SOL/DRAFT/baseline IDs, route mappings and three explicit excluded slots.
No prompt wording, frozen corpus or evaluator was changed. Current V1 source
versus historically pinned baseline provenance is recorded separately, including
Full's CRLF/LF distinction. Body-tree digest:
`90c1c6e0f165c58d503e87334eb08d74bbb015803926e28fda23326ec657507f`.

Root rejected the first archive implementation: verification required the live
V1 checkout, tests used automatic temporary-folder deletion, and the tool was
needlessly large. The worker made verification self-contained, retained new
scratch fixtures and reduced the tool. Its earlier temporary fixture copies had
already been deleted by test cleanup; that instruction failure is recorded rather
than hidden. Root also removed automatic cleanup from the older evaluation tests;
all of these evaluation fixtures now remain in task-owned runtime directories.

Root then reproduced two additional verifier defects: a missing candidate could
pass if summary/coverage were adjusted, and a required baseline pin could be
relabelled as unpinned. Both reproductions failed as expected before the repair
(`prompt-archive-root-repros-01.log`). Verification now enforces the declared
candidate/source inventory, each arm's route/role/source selector, and mandatory
baseline pins from the tool rather than accepting the manifest's own pin claim.
All **51 evaluation tests pass** independently, and the archive verifier reports
25 arms (`evaluation-root-tests-03.log`). Byte-preserving Git attributes cover
bodies/source snapshots; normal whitespace checks remain for project code.

This prepares body-only development comparisons. The existing Rust evaluator
still uses built-ins, so candidate-body execution preserving the Notes wrapper,
independent screen/finalists, confirmation inference and blind human judgments
remain open. Hardware scouting and the guarded updater publication implementation
are ongoing; their new source does not inherit build-05 verification.

### Held payload publication and pointer decisions — 2026-10-19

The updater now admits the staging directory and destination parent through
no-follow, final-path-checked handles. It publishes with a relative,
no-replace `NtSetInformationFile(FileRenameInformation)` operation anchored to
the held destination. Final verification retains the manifest, optional
signature, nested parent guards and every declared file through pointer commit,
using the exact policy that granted early verification. Metadata from the same
held file must match the declared length before hashing; digest and post-read
length checks remain. Failure after the directory move retains an unreferenced
candidate and `current.new`, with the current pointer unchanged.

An exclusive prepared `current.new` transaction now covers the authoritative
version decision and pointer publication. A dropped transaction retains its
entry for recovery. Known unavailable rollback is refused before creating that
entry; the version decision is checked again after acquisition. This prevents
two cooperating updater decisions from publishing stale versions, without
claiming to serialize unrelated profile read/modify/write operations.

Root review found and reproduced three regressions before acceptance: prepared
writes reported zero bytes and bypassed the simulated write budget (two failed
repros in `prepared-write-root-repros-01.log`); preliminary verification still
hashed a mismatched-size file before its size gate; and an unavailable rollback
left a transaction that blocked the next update (failed regression in
`rollback-noop-root-repro-01.log`). The shared held-file verifier now checks size
before any seek/read, prepared commits apply policy to the actual supplied bytes,
and rollback checks for a target before entering a transaction. Early known
write quota refusal leaves no staging entry; prepared quota failure retains an
empty entry and preserves the current document.

Independent focused verification: **271 passed, 0 failed, 0 ignored** across
store/update (`publication-root-tests-03.log`), including actual native relative
publication, occupied empty/nonempty destinations, post-admission reparse
conversion refusal, retained payload/pointer failure and the root regressions.
Strict affected-crate Clippy passes (`publication-root-clippy-02.log`). The
worker's earlier final receipt claimed Clippy passed, but its own
`updater-publication-1017-final-clippy.log` records a redundant-guard failure;
root corrected the pattern and reran the check. Worker receipts are not accepted
as proof without readback.

This source is newer than build 05. No new full integration/release/installer
identity or physical acceptance is claimed here. Native publication was exercised
on this Windows/NTFS host, not clean Windows 10/11. The final enumeration does
not exclude creation of extra children afterward, and held verification does not
promise protection from post-install same-user modification. Hardware and
candidate-runner implementations remain under follow-up review; neither is
accepted by these store/update checks.

### Core candidate-body capability — 2026-10-19

The nondefault `stet-v2-core/evaluation` feature adds exact, untrimmed candidate
bodies while retaining the selected task's wrapper and reconstruction policy.
Structured Notes keeps exact protected text and marker order; ordinary routes
retain their existing layout policy. The default build returns a typed
feature-disabled error for this constructor. Existing custom-body behavior and
frozen built-in bodies remain unchanged.

Root independently reran **53 default-build tests** and **56 evaluation-build
tests**, all passing; strict core all-target Clippy passes in both configurations.
Logs: `candidate-core-root-default-tests-01.log`,
`candidate-core-root-feature-tests-01.log`,
`candidate-core-root-default-clippy-01.log`,
`candidate-core-root-feature-clippy-01.log`. These checks cover message-byte
identity for all seven tasks, CRLF/edge whitespace, structured Notes with exact
protected atoms, invalid marker/order refusal and ordinary-layout refusal.

The evaluator's first implementation duplicated the run pipeline; root requested
and reviewed a shared execution path and preserved startup/restart failure
records. Additional backend attribution is still being reviewed because the
pinned executable is a small launcher whose companion DLLs contain the runtime.
No candidate inference, finalist selection, confirmation run or human judgment
is established by these core checks. Build 05 remains the earlier artifact.

### Profile ownership, evaluator integration and real hardware — 2026-10-20

The desktop now acquires a profile writer lease before `Host::open`. The Windows
mutex uses the held directory's physical identity; the lease stays on the main
thread through Tauri's process-exiting `run` call. A second participating desktop
refuses the same profile with a visible dialog. Other profiles remain independent.
The lease pins the root while allowing normal child publication. Independent
tests pass cross-process exclusion, aliases, publication, root replacement refusal
and abandoned-owner recovery. This is cooperative exclusion, not protection from
external profile editors. Public catalog tests pass all seven checks; catalog
metadata alone does not implement the download/onboarding journey.

The evaluator now shares its ordinary and candidate execution loop, authenticates
the archived manifest and every candidate body, and preserves structured failure
records. Runtime attribution hashes the selected executable and all immediate
ordinary companion DLLs. This is a measured directory inventory, not proof of
loaded modules or protection against later mutation. Independent example checks
pass 21 tests in the default and evaluation configurations. Candidate comparisons,
finalists, confirmation inference and blinded human judgment remain open.

Two additional real-path failures were found after the first integrated check:

- The verified upstream CPU backend ZIP failed extraction with a reserved DEFLATE
  block error. `BitReader::take` returned stored bytes without advancing its input
  cursor. A regression failed before the one-line repair, and now covers a final
  stored block, successive stored blocks, and stored-to-Huffman transitions,
  including exact consumption, truncation and output-cap refusal. Python zlib
  independently decodes all three vectors to the same bytes. All 165 updater tests
  pass after the fix, with strict Clippy clean. The rebuilt updater extracts the
  real archive: **51 files / 46,730,013 bytes**, all byte-identical to ZIP contents.
- The pinned backend's default verbosity emitted no hardware facts. Its actual
  info messages use `enabled`/`disabled` for Flash Attention. The launcher now
  requests info verbosity and a plain, colorless format; capability probing also
  requires those controls. The bounded parser accepts those observed values.
  Raw logs are discarded and file logging remains disabled. The original fast
  child regression also passes **60 complete captures / zero incomplete**.

Fresh release engine smokes with the independently hash-verified local Ling model
pass all three modes, including Ready and a complete admitted spelling correction
(`Parcel arived on Tuesday.` to `Parcel arrived on Tuesday.`):

| Mode | Retained request | Launch | Backend observation |
| --- | --- | --- | --- |
| CPU | 12 layers / Flash on | device none / 0 layers / Flash off | 0/25 GPU layers / Flash off |
| CUDA | 12 layers / Flash on | CUDA0 / 12 layers / Flash on | 12/25 GPU layers / Flash on |
| Auto | 12 layers / Flash on | device unspecified / 12 layers / Flash on | 12/25 GPU layers / Flash on |

The backend did not report a device ID in the filtered messages, so that observed
field remains unknown. The GPU device list independently reported an RTX 3060
Laptop GPU. Timings were uncontrolled, with other build activity, and are not
benchmarks. The earlier Qwen smoke reached Ready in each mode but all three
generated results failed correction admission; those failures are retained and
are not replaced by the later Ling results. Neither smoke establishes model or
prompt quality, a default winner, or native clipboard/UI acceptance.

Runtime receipts are under `.runtime/remaining-2026-10-18/`:
`profile-catalog-root-tests-01.log`, `catalog-root-public-tests-01.log`,
`candidate-runner-root-feature-tests-02.log`, `hardware-probe-root-repro-03.log`,
`inflate-stored-root-red-01.log`, `inflate-stored-root-green-01.log`,
`inflate-stored-root-clippy-01.log`, `hardware-log-format-root-01.json` through
`03.json`, and `hardware-real-root-01/` through `03/`. The first archive attempt
and unsuccessful Qwen runs remain intact. No product setup, startup registration,
profile import, signing, cutover or publication was performed.

After both real-path repairs, the full workspace/all-targets run passes **901 tests,
zero failures / 17 intentionally ignored**, across 54 suites
(`integrated-root-tests-11.log`). Strict workspace Clippy passes
(`integrated-root-clippy-11.log`), as do formatting (`integrated-root-fmt-12.log`),
all 171 frontend tests (`frontend-root-tests-10.log`) and the workspace release
build (`integrated-root-release-08.log`, exit 0). Source changes after these gates
are documentation only.

Build 08 identities (development integration, no fresh installer acceptance):

| Artifact | Bytes | SHA-256 |
| --- | ---: | --- |
| Desktop | 15,490,048 | `cdafb16f74615460eac1df5071d81fabe8053fb227293e0c0a62f00f61c05012` |
| UIA helper | 344,064 | `3a952421efc348fc0efdc624e53e19fafa6b7a9a9472f15a0d823389daf1c39f` |
| Clipboard helper | 305,152 | `e331ec65a36bc1bfee0d7a95262e117cdab8e01d6a47b32172780656105a153c` |
| Updater | 612,864 | `4884964acaabae5b7216d8346ed5a12d37bf8e0ff7882af7ec5bc8e749550f41` |

The separately built engine smoke records its own exact executable/model/backend
identities in `hardware-real-root-03/identities.json`. No native editing or model
quality acceptance transfers from these build and hardware checks. Acquisition UI,
installed updates, comparative evaluation and the existing physical/release gates
remain open.
