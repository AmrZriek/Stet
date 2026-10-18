# Native orchestration and clipboard regression tests

G1–G3 drive production `NativeSession` with a scripted sidecar and explicit
per-session simulated OS observations. Capture must succeed before loss/reuse;
password/elevation must return the specific refusal; crashes and hangs must
reach the real pipe/deadline/restart paths. These are deterministic integration
checks, not physical window acceptance. Simulated sessions cannot inject input.

The fixture API is enabled only through a dev dependency's nondefault
`test-support` feature. Ordinary workspace/release builds use actual Win32
observations and ignore the removed `STET_TEST_FOREGROUND_HWND` environment
variable. No test changes process-wide foreground observations.

G6 exercises the production undo orchestration after a different-length Unicode
correction and verifies single use and lost-target refusal; its simulated
session stops before any clipboard publication or input.

G7 drives the input-accounting and no-replay invariants through the same
production `replace` path: a refused, cancelled, target-lost, empty or
oversize commit consumes the proof's single attempt, a second commit on that
proof is refused as stale, a proof is usable only by its own job, no delivery
claims a replacement it did not observe, and no unverified delivery mints undo
authority. The simulated session stops at the injection boundary, so these
cases prove the orchestration and accounting verdicts without live input;
the end-to-end verified path (four inserted events plus a document read-back)
remains live/manual.

G8 covers the focus/permission/provider exits without reopening G1-G3: the
scripted sidecar reports each refusal word (empty, unsupported, timeout,
ambiguous, multiple_ranges, denied, truncated, terminal, elevated, protected)
and the host must reach that exact reason, never a generic `target_lost`. It
also names the password classification (an element property, not an outcome
word), refuses a `selected` reply that names two candidate ranges instead of
guessing one, proves a provider that hangs only after the capture times out and
trips the three-restart `hung_broker` breaker rather than looping, and proves a
child that dies during revalidation refuses without committing or replaying.
Nothing in G8 injects input or touches the clipboard.

The stand-in has three scripted modes beyond the original outcome word:
`STET_STANDIN_SELECTION_RANGES` adds a second candidate range,
`STET_STANDIN_HANG_AFTER` and `STET_STANDIN_CRASH_AFTER` count answered
capture-ish requests and fail the next one, so a test can make the initial
capture succeed and have only the later transaction request hang or die.

G4 retains a clearly named pure foreign-owner policy check. Its separate live
test actually republishes identical text and checks that the newer sequence
wins. G5 snapshots, publishes over, and restores real text/DIB/HDROP data, then
compares supported format bytes. Live fixtures save a current-user DPAPI-encrypted
recovery copy before writing and use guarded reverse-order cleanup. Internal
transaction nonce markers are intentionally excluded from restored user formats.
Recovery files remain local under `.runtime/native-tests/clipboard-recovery/`.

Default, no clipboard writes: `cargo test -p stet-native-tests`.

The 2026-10-18 repair adds a separate explicit private-station probe:
`cargo run -p stet-v2-native --example deferred-clipboard-isolated --features test-support --locked`.
It creates/verifies a noninteractive private station in a dedicated child before
any clipboard access, simulates event counts without input, checks corrected-text
survival after owner HWND teardown and guarded prior restoration/newer-copy behavior.
It refuses station-creation failure and never falls back to the interactive clipboard.
On the review machine creation returned Access denied before clipboard access;
the behavioral assertions remain unexecuted. Compilation is not that OS proof.

For explicit live tests, first build the helper beside the test `deps` directory:
`cargo build -p stet-v2-native --bin stet-v2-clipboard`. In PowerShell set
`$env:STET_GATE_CLIPBOARD='1'`, then run
`cargo test -p stet-native-tests --test gate4_attribution --test gate5_clipboard -- --ignored --test-threads=1`.
Use the same `--target-dir` for helper and tests when using an isolated build.

These tests do not close ordinary-browser, IME/mixed-DPI, or real lost/elevated
window acceptance gates. Those remain owner-observed qualification.
