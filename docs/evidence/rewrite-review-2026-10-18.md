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
