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

G4 retains a clearly named pure foreign-owner policy check. Its separate live
test actually republishes identical text and checks that the newer sequence
wins. G5 snapshots, publishes over, and restores real text/DIB/HDROP data, then
compares supported format bytes. Live fixtures save a current-user DPAPI-encrypted
recovery copy before writing and use guarded reverse-order cleanup. Internal
transaction nonce markers are intentionally excluded from restored user formats.
Recovery files remain local under `.runtime/native-tests/clipboard-recovery/`.

Default, no clipboard writes: `cargo test -p stet-native-tests`.

For explicit live tests, first build the helper beside the test `deps` directory:
`cargo build -p stet-v2-native --bin stet-v2-clipboard`. In PowerShell set
`$env:STET_GATE_CLIPBOARD='1'`, then run
`cargo test -p stet-native-tests --test gate4_attribution --test gate5_clipboard -- --ignored --test-threads=1`.
Use the same `--target-dir` for helper and tests when using an isolated build.

These tests do not close ordinary-browser, IME/mixed-DPI, or real lost/elevated
window acceptance gates. Those remain owner-observed qualification.
