# Independent verification of the consolidated Gemini review

Date: 2026-10-24, Asia/Dubai. Inspected baseline: `b9ed6c3`. Input:
`reviews/MEGA-REVIEW.md` plus its referenced census/reproducer notes, supplied as
untracked local review material. The input says it audited `c1b2d29`; that older
commit exists, but some claims are already contradicted by the current code.

The owner requested verification and repair, then explicitly delegated technical
judgment: the review is a collection of leads, not implementation authority.
This report records decisions against actual callers, contracts and tests.

## Result and limits

Confirmed defects received bounded fixes and regression coverage. Suggestions
that remove safeguards, rely on an unproved failure mechanism, or merely prescribe
a new architecture were not applied wholesale. No runtime/profile cleanup,
publication, installation, external contact or physical input test was performed.

The review's file certification percentages and P0 totals are unsupported. It
cites nonexistent test files, its core census contains a literal truncated-output
footer, and several reproducer snippets model hypothetical behavior instead of
calling Stet. A green unit suite cannot certify every file or establish physical,
model-quality, installation/update or release acceptance.

## Core and engine claims

| Claim | Independent verdict and disposition |
| --- | --- |
| Mathematical `<` crashes document admission | Real typed `UnsupportedSyntax` refusal, not a process crash. Ordinary comparison openers now stay prose in the XML lexical view; source offsets and actual tag protection remain exact. Mixed prose/XML and malformed-markup regressions protect the boundary. |
| Empty `stop` completion permanently disables the backend | Confirmed. Properly terminated empty streams now reach admission. Correction and chat return an empty-output refusal while retaining Ready; actual two-request HTTP/owned-process tests prove the next request succeeds. Malformed transport still produces Error. |
| Two 10 ms pipe polls waste idle wakeups | Confirmed by source. Replaced with blocking reads and explicit synchronous-I/O cancellation during teardown, including the cancel-before-read race. Held writer, rapid child exit, byte bounds and deadline tests remain required. No battery/CPU percentage was measured. |
| Protected atom substrings make manual edits ambiguous | Real conservative behavior, explicitly tested as a safety contract. Blanket word-boundary matching changes arbitrary atom provenance assumptions. Retained refusal and exact-original restoration; did not relax protection. |
| URL/path regexes absorb punctuation | True conservative matching; URL/path bytes may legally contain those characters. Blanket stripping can expose protected bytes to rewriting. No demonstrated safe general replacement in the review. |
| Large single-line inputs cannot be arbitrarily chunked | Deliberate structural-boundary contract: refuse indivisible input instead of inventing splits or admitting a partial document. Retained. |
| Duplicate SHA implementations prove defects | Maintenance observation. Native/UIA SHA modules already wrap RustCrypto; test helpers have existing known-vector/frozen-body checks. No unrelated cryptographic rewrite. |

## Native and UIA claims

| Claim | Independent verdict and disposition |
| --- | --- |
| Three lifetime broker restarts permanently lock out UIA | Behavior confirmed; required by DECISION-BRIEF requirement 11 and the broker correctness matrix. A rolling reset would weaken the required circuit breaker. Retained and tested. |
| Held Windows keys change Ctrl+V into an OS shortcut | Confirmed. Both Windows keys now participate in release waiting and the final injection precheck. Tests observe/refuse keys without sending real input. |
| Partial SendInput may leave Ctrl held | Partial insertion remains an uncertain outcome. Adding an unconditional second input batch conflicts with one-attempt/no-replay policy and can release a newly physically held key. The claimed V-up interception mechanism was not established. No speculative cleanup input added. |
| Native JSON rounds unsigned values | Confirmed. Added UInt parsing/serialization/accessors while preserving its existing float API. High-bit integers round-trip exactly. |
| Token, focus, sidecar and clipboard values clamp to i64::MAX | Confirmed at shared serialization boundaries; removed saturation for u64 IDs, HWNDs, epochs, timestamps and sizes. Actual parser roundtrips include u64::MAX. Allocated payload sizes remain bounded. |
| UIA handle arguments narrow through signed integers | Confirmed related boundary mismatch. Capture/focus/read/select/dump use unsigned HWND values consistently; negative numeric handles refuse parsing. |
| SAFEARRAY bound arithmetic overflows | Confirmed signed subtraction overflow. Compute bounds in i64 before the existing 64-element cap. Legal negative lower bounds remain supported; the review's suggestion to reject them is wrong. |
| DIB needs a blanket 40-byte precheck | Rejected. Current code checks individual slices, supported headers, extents and overflow. Blanket minimum 40 would break supported 12-byte BITMAPCOREHEADER data. |
| Free retained Arc when DestroyWindow fails | Unsafe prescription: a still-live HWND must not reference freed state. Retention is deliberate; ordinary failure on the owning STA was not reproduced. |
| Raw HWND casts / stable refusal strings are defects | Maintainability observations without a wrong result at the checked boundary. No broad native transaction refactor. |
| Password fallback bypass | No demonstrated bypass. UIA password-property read errors are not converted to Unsupported; fallback requires independent witnessed evidence and preserves non-Unsupported refusal distinctions. |
| Merge native JSON into integer-only wire JSON | Different float, API and validation contracts; wholesale substitution is not behavior-preserving. Fixed the demonstrated unsigned defect at its existing seam. |

## Storage, tooling and dependency claims

| Claim | Independent verdict and disposition |
| --- | --- |
| Add FILE_SHARE_DELETE to fix ordinary settings save failures | Proposed fix disproved with real Windows calls: legacy FileRenameInfo replacement still refuses an open destination with share modes 1, 5 and 7. Production sharing/parent safeguards retained. A regression proves refusal preserves original and stage, then retry succeeds after reader release. Ordinary Store callers drop owned readers before replacement; desktop inspect reads in-memory state. No internal settings self-overlap or owner hang reproduced. |
| Diagnostic File::flush is not an OS disk barrier | True; diagnostics promise bounded best-effort logging, not power-loss durability. Clarified this. Synchronous disk flushing on every routine event would add waits to caller paths. Versioned documents retain their durable write policy. |
| Missing tilde ban permits 8.3 artifact redirection | No demonstrated bypass: final handle paths are checked and occupied artifact destinations cannot be replaced. Literal tilde is a legal filename character. No blanket ban. |
| Wire JSON error offset is off by one | Confirmed on the production serde adapter. Fixed non-EOF column conversion; EOF stays input length. Tests include multiline UTF-8 and exact offending-byte locations. |
| Import fallback_id is dead | Confirmed; removed the unused helper/import without changing history behavior. |
| Packaging tests require ignored historical runtime files | Confirmed in an actual fresh-root baseline run. Scratch parents are self-created; selectors use committed reviewed license supplements/provenance. All 29 tests also pass in a fresh isolated root without historical runtime files. No skipped test workaround. |
| Prune direct Tauri internal dependencies | Rejected: manifest explicitly pins a qualified compatibility graph because newer compatible-range internals failed. Transitive presence does not make those pins purposeless. |
| UIA direct serde dependencies are unused | True optional manifest cleanup; no application defect. Left manifests/lock unchanged. |
| Workspace serde features / different Windows API versions are defects | Cargo feature unification and separate windows/windows-sys API generations are not themselves failures. No incompatible type crossing, duplicate behavior bug or broken build demonstrated. |

## Desktop, frontend and documentation claims

| Claim | Independent verdict and disposition |
| --- | --- |
| OSD waits up to five seconds on worker/hotkey callers | Confirmed. Acknowledgement and watchdog now run asynchronously. Timeout still hides the failed status and invokes the visible fallback. Superseded timers cancel; no sleeping OS thread per status. Broadcast wakeup prevents an older waiter consuming a newer acknowledgement. |
| Registry/filesystem queries and snapshot work occur on the synchronous inspect command | Confirmed repeated work, unproved original hang attribution. Moved inspection to a blocking runtime task so it does not execute on Tauri's UI dispatch path. Preserved current external startup-state readback and the approved poll transport. |
| File picker can silently sit behind editor and block worker | Current code already shows the main window, parents the picker and explains cancellation. Model-unloaded/no-review admission and exclusive picker ownership are deliberate. Allowing conflicting operations while a picker is open would require a different concurrency contract. OS-dialog/network-share stalls were not reproduced. |
| Closing with no tray can hide the only visible window | Confirmed missing failure guard. Close-to-tray now requires managed tray handles; a failed tray initialization leaves the window visible. Windows hiding a successfully registered tray icon in overflow is normal OS behavior, not evidence of failed registration. |
| Header model lamp never changes | Confirmed. It now uses the same availability model as its status text, including Ready/Error/Unloaded/Loading. It does not borrow an unrelated review-busy color. |
| Four shipped update actions absent from frontend allowlist | Confirmed. Install/restart/rollback/recover now pass through actionRequest to the existing host handlers. No update was installed or invoked in verification. |
| Context menu throws for absent/null segments | Confirmed defensive gap; guard the array shape before lookup. A stale target regression calls the shipped function. |
| ArrowUp enters the wrong menu item from outside the buttons | Confirmed. Entry chooses first/last by direction and safely handles an empty menu. Actual handler regression failed before repair. |
| Diagnostics-toggle click boolean is inverted | The checkbox's change delegation owns its native checked state; the click entry is not reached for that element. No demonstrated wrong toggle. |
| TreeWalker parent can become null during copy | Not demonstrated: traversal and range handling are synchronous over descendants of the attached review node with no asynchronous suspension. No speculative rewrite. |
| Missing mobile diff key / redundant hidden CSS | Responsive visibility and redundant CSS are design/maintenance observations; no lost correction action established. No aesthetic redesign. |
| ESM imports appear below tests | Valid module syntax: imports are statically linked before execution. Not a defect. The complete frontend suite passes. |
| Legacy reader checks metadata then reads unbounded bytes | Confirmed bounded-read gap. Read at most 16 KiB + 1 from the same open file and enforce the actual byte count. Boundary tests cover exact limit and one byte over. |
| Model custom-entry lookups clone vectors | Confirmed avoidable allocations. Reused the existing borrowed lookup helper for effective-task selection. Existing task/template behavior tests remain required. |
| Settings spec expect/panic | The spec is a static build-owned invariant, not user input; malformed persisted files already have a read-only recovery path. No unrecovered user-data panic demonstrated. |
| Dot-path settings traversal bypasses Rust types | Setter checks an explicit allowed-leaf list, shipped defaults and compatible value shape before mutation. No arbitrary path traversal demonstrated. |
| Recents unbounded/duplicated under concurrency | Existing cap/dedup and serialized settings ownership contradict the alleged ordinary-app race. |
| Hotkey SetTimer arbitrary ID dispatch | Current implementation retains the actual timer ID and uses its message window; earlier repair has a supported-ID regression. Review description is stale. |
| Hotkey Drop polls for bounded shutdown | True bounded shutdown behavior, not idle polling. Avoiding an indefinite join is deliberate. No persistent leak or new defect reproduced. |
| Shortcut '+' and navigation keys unsupported | Supported key vocabulary is explicit and refuses unsupported input. Expanding it is feature work, not correction of a silent wrong binding. |
| Tray menus rebuild on every poll and lose events | Current code throttles sync, updates fixed items in place, rebuilds only changed lists. Actual dropped events not reproduced. Test unwrap is not a production crash. |
| ChatEngine unused / source embedded for tests | Confirmed cleanup: removed unused trait; source invariant text now exists only inside the test module, preserving the complete production-source check. |
| Chat emits consecutive user roles | Confirmed source-reference and failed-reply cases. Coalesce adjacent same-role engine turns without changing the visible transcript or losing reference/questions. Regression covers source plus an unanswered question and retry. |
| Legacy diagnostics.rs has hardcoded limits/rotation | Uncompiled legacy file; no production caller. Production uses stet-store diagnostics. No customer bug repaired in that stub. |
| Whole-executable hashing / export lock allocations cause hang | Hash is a one-time provenance requirement; export redaction already occurs after releasing the log lock. No original hang reproduced from either claim. |
| Root README omits active crates | Confirmed; production crate inventory corrected. Tauri qualification wording remains accurate while interaction gates are open. |
| Older handoffs / .todo_base are current authority | Historical execution snapshots need clear provenance pointers; active authority remains docs/README, STATUS and TODO. No history or artifacts removed. |

## Architecture and cleanup decisions

`main.rs` has too many responsibilities, but file length and JSON use do not prove
the specified six-module architecture is necessary. Prefer extracting existing
window/IPC/operation responsibilities without behavior changes, then introducing
typed lifecycle/identity state where it prevents invalid transitions. Preserve
single resource ownership and useful private tests. Existing engine/hotkey/tray
modules should not acquire duplicate wrapper layers merely to hit a line target.
The owner received this assessment during the repair. No wholesale architecture
migration was needed to fix the demonstrated defects.

Phase push events are not automatically missing functionality: UI-CONTRACT section
6 explicitly keeps inspect polling as state transport. Current code already labels
provisional/refused output and retains refused previews; the review's description
of unconditional preview disappearance is stale. Phase clearing on settle is
correct while persistent model state and failures remain visible. A 400 ms idle
poll is within the contract; it is not proof that loading state cannot be seen.

The `.runtime` map explicitly identifies active profiles, live engine repros,
inherited-work snapshots and referenced evidence among the suggested deletion
targets. `spikes` retain historical probe evidence. Disk totals were not remeasured
and do not establish disposability. No files/directories were deleted or moved.

## Verification

Subsystem evidence before integration:

- Core/engine: 149 passed, 0 failed, 12 ignored, including actual red/green
  comparison and decoder regressions plus owned-backend recovery and drain races.
- Native/UIA: 212 passed, 0 failed, 1 ignored; nine new regressions, seven observed
  failing before fixes. Targeted strict Clippy and formatting passed.
- Store/wire: 110 passed, 0 failed; actual offset failure and Windows rename
  isolation. No production file-sharing change retained.
- Packaging: 29 passed in both the workspace and a fresh isolated root; original
  baseline in a fresh root fails with FileNotFoundError.
- Frontend independent review: 210 passed, 0 failed.

Final integration gates (all exit 0):

| Command | Result |
| --- | --- |
| `cargo test --workspace --locked --offline` | 963 passed, 0 failed, 19 explicitly ignored; final source includes the additional malformed-attribute regression |
| `node crates/stet-desktop/web/tests/run.mjs` | 210 passed, 0 failed/skipped |
| `python -m unittest discover -s tools/evaluation/tests` | 52 passed |
| `python -m unittest discover -s tools/packaging/tests -p test_dependency_notices.py` | 29 passed, also 29 passed from a fresh isolated root |
| `cargo clippy --workspace --all-targets --locked --offline -- -D warnings` | Pass on final source |
| `cargo fmt --all -- --check` | Pass |
| `git diff --check` | Pass |
| `cargo build --release --workspace --locked --offline` | Pass, Windows optimized build, 1m 55s |

Release build outputs at `target/release` (mutable build output, not published,
installed, launched or substituted for the owner's running app):

| Executable | Bytes | SHA-256 |
| --- | ---: | --- |
| `stet-v2-desktop.exe` | 16265216 | `58b6855c910c45e45d78aabcc693e7213c583c458d77fe1041fa8e10ae601bbb` |
| `stet-v2-uia.exe` | 344576 | `475b487f7d3facb6829ae0ffd95936315fc105bca07a98fef524b2211c1c7281` |
| `stet-v2-clipboard.exe` | 306688 | `e74a8bc5ebc3c270d673bd8ea213b87f924c8895688f4a31f7e938519fc3e505` |
| `stet-v2-update.exe` | 619008 | `b0cb3142a18880a32152a770a66e285390de2177fe16b0bbe5ac8cf82a65e283` |

Raw local logs and build-identities.json live in
`.runtime/mega-review-2026-10-24/`; this committed report is the portable evidence
summary. Physical input/clipboard gates, real-model quality, original owner hang,
power-loss durability and installation/update acceptance remain unverified.
