# Audit resolution ledger

Status: every checkbox in `../rewrite/REVIEW-2026-09-24.md` has a planning disposition, 2026-09-26. **Resolved means the plan has an answer; it does not mean the implementation or desktop test has passed.** Historical audit checkboxes are left unchanged to preserve provenance. Each row cites its exact source line and the binding decision numbers in DECISION-BRIEF.md; EVIDENCE.md distinguishes current source confirmations and corrections.

Categories: DEFECT = verified current-code defect; CONTRACT = V2 plan contradiction/missing implementation contract; DECISION = foundational product/architecture choice; TASK = normal implementation task; DOC = documentation-only correction; REJECTED/DEFERRED = recommendation not adopted, reason given; RUNTIME = claim requiring desktop/model testing. Some items contain secondary concerns; the primary category controls scheduling and the disposition states the residual test obligation.

| Audit source line | Item | Category | Decision | Resolution / remaining evidence |
|---|---|---|---|---|
| [L13](../rewrite/REVIEW-2026-09-24.md:13) | Clipboard owner | DEFECT | 9 | Owned HWND, checked writes; native probe before reuse. |
| [L14](../rewrite/REVIEW-2026-09-24.md:14) | Target authorization | DEFECT | 7 | Capture token plus live control/range verification. |
| [L15](../rewrite/REVIEW-2026-09-24.md:15) | Paste false success | DEFECT | 8 | Inserted events are attempted, document observation verifies. |
| [L16](../rewrite/REVIEW-2026-09-24.md:16) | Restore race | DEFECT | 9-10 | Lock-time sequence/ownership check; newer copy wins. |
| [L17](../rewrite/REVIEW-2026-09-24.md:17) | Rich clipboard preservation | CONTRACT | 9 | Detached supported formats, bounded materialization; refuse unsupported snapshot. |
| [L18](../rewrite/REVIEW-2026-09-24.md:18) | Copy attribution/known empty | CONTRACT | 6,9 | Stable target/selection/input evidence; no clear-before-copy or known-empty fallback. |
| [L19](../rewrite/REVIEW-2026-09-24.md:19) | Enter/focus incident | RUNTIME | 7 | Define release/focus/selection gate; exact IDE cause still requires trace. |
| [L20](../rewrite/REVIEW-2026-09-24.md:20) | Unsafe undo | DEFECT | 8 | Verified replacement and live range only; otherwise Copy original. |
| [L21](../rewrite/REVIEW-2026-09-24.md:21) | Duplicate paste fallback | DEFECT | 8 | At-most-once, uncertainty never auto-replayed. |
| [L31](../rewrite/REVIEW-2026-09-24.md:31) | Blocking pump | CONTRACT | 11 | Pump snapshots/enqueues; separate input worker and isolated COM. |
| [L32](../rewrite/REVIEW-2026-09-24.md:32) | STA/MTA confusion | CONTRACT | 11 | UIA windowless MTA; OLE separate STA. Old spec error, not a claimed runtime reproduction. |
| [L33](../rewrite/REVIEW-2026-09-24.md:33) | Protection exception | CONTRACT | 5 | Exact restoration failure prevents commit; semantic guards remain dropped. |
| [L34](../rewrite/REVIEW-2026-09-24.md:34) | Cold readiness | CONTRACT | 12 | Load/status then invoke again; no stale capture queue. |
| [L35](../rewrite/REVIEW-2026-09-24.md:35) | Server exposure | DECISION | 13 | Owned loopback child and ephemeral API key; no remote mode. |
| [L36](../rewrite/REVIEW-2026-09-24.md:36) | Diagnostics privacy | DECISION | 18 | Content-free routine logs; opt-in local content diagnostics and redacted preview. |
| [L37](../rewrite/REVIEW-2026-09-24.md:37) | Wrong privacy format name | DEFECT | 9-10 | Correct registered name and payloads; Win+V behavior still needs testing. |
| [L38](../rewrite/REVIEW-2026-09-24.md:38) | History states | CONTRACT | 8,18 | Generated/copied/attempted/verified/uncertain; only verified grants undo. |
| [L42](../rewrite/REVIEW-2026-09-24.md:42) | Downgrade after rename | CONTRACT | 17 | Copy/import, V1 paths intact; old plan defect rather than V1 defect. |
| [L43](../rewrite/REVIEW-2026-09-24.md:43) | Shared incompatible history | CONTRACT | 17 | Separate versioned V2 file; old plan defect. |
| [L44](../rewrite/REVIEW-2026-09-24.md:44) | Missing config keys | CONTRACT | 17,19 | MIGRATION-MAP classifies 94 defaults+2 live-only plus legacy/dynamic keys. |
| [L45](../rewrite/REVIEW-2026-09-24.md:45) | Identical versus transformed values | CONTRACT | 17 | Assert per-key transforms/precedence, not blanket equality. |
| [L46](../rewrite/REVIEW-2026-09-24.md:46) | Deployment paths/rollback | CONTRACT | 17,23 | Separate profile/binaries, staged versions; downgrade rehearsal. |
| [L52](../rewrite/REVIEW-2026-09-24.md:52) | Rust host/bridge | DECISION | 1-2 | Independent workspace, selected reuse; retain V1 through cutover. |
| [L53](../rewrite/REVIEW-2026-09-24.md:53) | Hotkey ownership | TASK | 11,19 | RegisterHotKey only; modifier observation hook; conflict/response test. |
| [L54](../rewrite/REVIEW-2026-09-24.md:54) | Capture before window | TASK | 6,12 | No activating panel until capture; nonactivating loading status only. |
| [L55](../rewrite/REVIEW-2026-09-24.md:55) | Real UIA child | DEFECT | 11 | Current direct call confirmed; spawned child deadline/kill/restart gate. |
| [L56](../rewrite/REVIEW-2026-09-24.md:56) | Remove old complexity | DECISION | 2,5 | No pre-pass/bridge; preserve actual behavior invariants. |
| [L57](../rewrite/REVIEW-2026-09-24.md:57) | My Style saved data | DECISION | 3,17 | Drop generator, retain saved editable row. |
| [L58](../rewrite/REVIEW-2026-09-24.md:58) | Silent without semantic guards | DECISION | 5,19 | Retain silent choice under structural/native gates; default spelling and clear first-use description. |
| [L59](../rewrite/REVIEW-2026-09-24.md:59) | Closed chunk policy | TASK | 14 | Overflow-only sequential; completeness regression, no tuning study. |
| [L60](../rewrite/REVIEW-2026-09-24.md:60) | Mac scope | DECISION | 1 | Later release with foundations now; Windows result is no Mac proof. |
| [L61](../rewrite/REVIEW-2026-09-24.md:61) | Screen readers | DEFERRED | 20-21 | D-V2-08 stands; keyboard/selectable proof required; AT demand reopens framework. |
| [L62](../rewrite/REVIEW-2026-09-24.md:62) | Word context actions | CONTRACT | 19 | Stable hit target/action IDs, keyboard menu, edit/protect/copy states. |
| [L63](../rewrite/REVIEW-2026-09-24.md:63) | History and onboarding | CONTRACT | 18-20 | Readable detail, opt-in history and honest setup/error states. |
| [L64](../rewrite/REVIEW-2026-09-24.md:64) | Tray routes | CONTRACT | 20 | Complete mirrored actions and eligibility, no duplicate state. |
| [L68](../rewrite/REVIEW-2026-09-24.md:68) | Real UI spike | CONTRACT | 21 | Selection/editing/RTL/keyboard/scale gate; painted text insufficient. |
| [L69](../rewrite/REVIEW-2026-09-24.md:69) | Visual direction | DECISION | 19,22 | Functional shape retained; independent sample remains unfrozen/unmodified. |
| [L83](../rewrite/REVIEW-2026-09-24.md:83) | Context-menu regression | TASK | 19,21 | Port behaviors and public outcome tests, discard Qt internals. |
| [L84](../rewrite/REVIEW-2026-09-24.md:84) | Desktop capture matrix | RUNTIME | 6-11 | Native/browser/Electron/IDE/terminal/elevated/multirange/focus phases. |
| [L85](../rewrite/REVIEW-2026-09-24.md:85) | Clipboard race matrix | RUNTIME | 9-10 | Formats, locks, new copies, delayed owners/managers and late completion. |
| [L86](../rewrite/REVIEW-2026-09-24.md:86) | Paste/undo matrix | RUNTIME | 7-8 | Zero/partial input, focus denial, slow consumer, document edit, expiry. |
| [L87](../rewrite/REVIEW-2026-09-24.md:87) | Every gate fails V1 claim | DOC | 2 | Only comparable legacy regressions must fail V1; new schemas get direct tests. |
| [L88](../rewrite/REVIEW-2026-09-24.md:88) | Eval standing criteria | DECISION | 24 | Eight dimensions; diagnostic columns separate; no arbitrary aggregate winner. |
| [L89](../rewrite/REVIEW-2026-09-24.md:89) | Removed tuning sweeps | REJECTED | 14,24 | No guard-threshold or chunk-word sweep; signed policy stands. |
| [L93](../rewrite/REVIEW-2026-09-24.md:93) | Historical index statuses | DOC | 1,14 | Preserve recorded correction; new authority is std v2 handoff. |
| [L94](../rewrite/REVIEW-2026-09-24.md:94) | Streaming claim too broad | DOC | 14 | Nonstreaming result only; SSE regression later. |
| [L95](../rewrite/REVIEW-2026-09-24.md:95) | Clear retries/forced release | CONTRACT | 6,9,11 | One natural wait; no unconditional clear or physical-key release. |
| [L96](../rewrite/REVIEW-2026-09-24.md:96) | Guard recovery contradiction | CONTRACT | 5 | Only declared structural/protocol failure paths survive. |
| [L97](../rewrite/REVIEW-2026-09-24.md:97) | Stale test invariants | REJECTED | 5,14 | No threshold/word-cap/refusal/length rejection tests; keep structural and completion tests. |
| [L98](../rewrite/REVIEW-2026-09-24.md:98) | Broken migration link | DOC | 17 | Historical fix retained; new migration map takes precedence. |
| [L99](../rewrite/REVIEW-2026-09-24.md:99) | UI recommendation status | DOC | 19,22 | Sample is not approved pixels; new logo direction is testable candidate. |
| [L100](../rewrite/REVIEW-2026-09-24.md:100) | Exhaustive audit claim | DOC | 2 | Source review has limits and explicit corrections. |
| [L104](../rewrite/REVIEW-2026-09-24.md:104) | Ling speed arithmetic | DOC | 16 | 2.86x preserved; no quality inference. |
| [L105](../rewrite/REVIEW-2026-09-24.md:105) | Ling quality inference | DOC | 16,24 | Challenger only; quality not measured in throughput run. |
| [L106](../rewrite/REVIEW-2026-09-24.md:106) | Permanent unsupported backend claim | DOC | 13,16 | Scope to recorded build/test date; no assertion about future/upstream support. |
| [L107](../rewrite/REVIEW-2026-09-24.md:107) | Weight versus runtime fit | RUNTIME | 16,24 | Measure model+KV+runtime/display load; local offload setting not universal. |
| [L108](../rewrite/REVIEW-2026-09-24.md:108) | Model provenance | TASK | 16,24 | Upstream identity/license/converter/quantizer/hash/load before release inclusion. |
| [L112](../rewrite/REVIEW-2026-09-24.md:112) | Strengths/templates | DECISION | 3 | Exactly three strengths and Dictation/Notes/Professional Tone defaults. |
| [L113](../rewrite/REVIEW-2026-09-24.md:113) | Voice-preserving rewrite | DECISION | 4,24 | Restrained R1 first hypothesis; editorial comparator and held-out choice. |
| [L114](../rewrite/REVIEW-2026-09-24.md:114) | Structured Notes | DECISION | 3-5 | Exact protected spans; prose/edit-existing task options; see binding clarifications. |
| [L115](../rewrite/REVIEW-2026-09-24.md:115) | Task wrapper contradiction | CONTRACT | 5 | Task-specific format rules; content-as-data common to transforms. |
| [L116](../rewrite/REVIEW-2026-09-24.md:116) | Untested prompt claims | DOC | 4,24 | No universal/measured winner claims from wording or principles alone. |
| [L117](../rewrite/REVIEW-2026-09-24.md:117) | Stale prompt parameter table | DOC | 5,17 | Old thresholds inactive; preserve custom instructions and live sampling. |
| [L121](../rewrite/REVIEW-2026-09-24.md:121) | Impossible fixtures | DOC | 24 | Recorded fixture correction retained; freeze valid invariants before outputs. |
| [L127](../rewrite/REVIEW-2026-09-24.md:127) | History privacy | DECISION | 18 | Off by default, explicit local-history choice including migration, clear semantics. |
| [L128](../rewrite/REVIEW-2026-09-24.md:128) | Bundled-ready onboarding claim | CONTRACT | 12,16 | No bundled model guarantee; choose local file/download with actual readiness. |
| [L129](../rewrite/REVIEW-2026-09-24.md:129) | Keyboard versus AT | CONTRACT | 20-21 | Keyboard journey gate; screen-reader support deferred explicitly. |
| [L130](../rewrite/REVIEW-2026-09-24.md:130) | Settings destinations | DECISION | 19 | Six functional sections, complete mapping, collapsed advanced. |
| [L131](../rewrite/REVIEW-2026-09-24.md:131) | App-neutral tests | TASK | 6 | Representative apps as fixtures, never app-name workaround routing. |
| [L132](../rewrite/REVIEW-2026-09-24.md:132) | RTL/markup stress | TASK | 24 | Mixed Arabic/English, Obsidian and full/fragment XML cases in evaluation. |
| [L138](../rewrite/REVIEW-2026-09-24.md:138) | Per-shortcut tuples | CONTRACT | 19 | Preserve action/task per shortcut, custom mappings and registration rollback. |
| [L139](../rewrite/REVIEW-2026-09-24.md:139) | Every model control | CONTRACT | 13,19 | All live keys mapped; requested/effective/capability state; explicit backend choice. |
| [L140](../rewrite/REVIEW-2026-09-24.md:140) | Chat session/model | CONTRACT | 20 | Conversation/single; independent sampling, inherited hardware with overrides. |
| [L141](../rewrite/REVIEW-2026-09-24.md:141) | Chat reading surface | DECISION | 20 | Ask visible with disabled reason; focused input owns Enter, return to proof. |
| [L142](../rewrite/REVIEW-2026-09-24.md:142) | Tray and Support | CONTRACT | 20 | Carry complete action inventory and eligibility. |
| [L143](../rewrite/REVIEW-2026-09-24.md:143) | Adjacent review controls | CONTRACT | 19 | Inline actions; task change regenerates original; no duplicate ledger. |
| [L144](../rewrite/REVIEW-2026-09-24.md:144) | Onboarding/identity constraints | RUNTIME | 12,21-22 | Narrow/large text/readiness journeys; actual icon-size comparison. |
| [L145](../rewrite/REVIEW-2026-09-24.md:145) | Complete persona walkthroughs | TASK | 19-21 | Advanced, everyday, novice and keyboard end-to-end journeys with visible results. |
| [L149](../rewrite/REVIEW-2026-09-24.md:149) | Sample footer/help edit | DOC | 19 | Preserve functional help placement; no sample edits this session. |
| [L150](../rewrite/REVIEW-2026-09-24.md:150) | Sample Ask/action arrangement | DOC | 20 | Preserve function and focus rules; sample is not runtime evidence. |
| [L151](../rewrite/REVIEW-2026-09-24.md:151) | Adopt existing/draft logo | REJECTED | 22 | Later owner rejection wins; new proofreader mark direction, existing reference only. |
| [L152](../rewrite/REVIEW-2026-09-24.md:152) | Progressive disclosure | DECISION | 19 | Six sections, collapsed advanced, conditional chat override controls. |
| [L169](../rewrite/REVIEW-2026-09-24.md:169) | Mac release gate | DECISION | 1 | Windows first; real Mac integration starts when hardware available, before Mac support claim. |
| [L170](../rewrite/REVIEW-2026-09-24.md:170) | Mac behavior assets | TASK | 2 | Retain behavior/tests as reference; no Python deletion. |
| [L171](../rewrite/REVIEW-2026-09-24.md:171) | Native outcomes/permission UX | CONTRACT | 6,11 | Task-level outcome vocabulary, platform-native permission details. |
| [L172](../rewrite/REVIEW-2026-09-24.md:172) | Native deployment adapters | DECISION | 1,23 | Windows per-user installer; later Mac13+ Apple Silicon .app/DMG/signing/login-item. |
| [L173](../rewrite/REVIEW-2026-09-24.md:173) | Symmetric platform matrix | TASK | 1,24 | Shared contracts on each OS; hardware tests separate, Mac blocked means not validated. |

## Additional finding-register corrections

F1 is verified for the streaming UI path versus patch path, without accepting the old exhaustive path count. F2's timeout-to-empty behavior is verified; it cannot explain every observed first-press failure by itself. F3's opaque outcomes/fallback and focus risks motivate the transaction contract, but the exact IDE Enter/Alt+Tab incident still needs a runtime trace. F4's direct broker call is verified. F5's short-text description and omitted-strength claim are not supported by current source; see EVIDENCE.md for corrected predicates. F6's recorded pathological eval result remains historical evidence; no new model comparison was run. F7's inconsistent module totals are replaced by a 49-file reuse map and application-call integration gates. F8 removals apply only where current consumers are absent; notably correction sampling is live and retained. F9 styling measurements remain historical sample evidence; new UI needs its own keyboard/contrast/layout verification.

## Decisions that supersede historical recommendations

- Separate workspace and retained V1 replace in-place extension and deletion-as-cutover.
- Mac-ready architecture plus later hardware-qualified release replaces blanket exclusion.
- Automatic replacement with safe reselect/retry recovery replaces a routine manual-copy workflow; unsafe target verification still refuses editing.
- Private child stdio and explicit inherited handles replace a publicly addressable UIA named-pipe proposal. If a future implementation changes transport, it must supply equivalent peer/ACL security evidence.
- Supported detached clipboard formats and killable materialization replace a claim of universal rich-format restoration.
- Structural/protocol integrity is a deliberate narrow exception to literal no-output-rejection language. Semantic guard removal remains.
- Saved My Style/custom prompts and real correction/chat tuning survive import; default consent does not enable new history silently.
- No additional chunking-policy experiment, no presumed prompt quality winner, no revived UI-sample freeze.

All remaining work is assigned to the ordered packages in IMPLEMENTATION-PLAN.md; no open ordinary product choice is handed back to the owner. Hardware/evaluation gates are pending evidence, not undecided preferences.
