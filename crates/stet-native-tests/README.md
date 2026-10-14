# Phase 4 physical-gate integration tests.

These drive the **real** production path in `stet-native` (not the
`spikes/p0-native` probe, which owns parallel copies and imports nothing from
`stet-native`). Each test spawns the test-only sidecar stand-in
(`src/bin/standin_sidecar.rs` in this crate), points a `NativeSession` at it,
and asserts the delivery/clipboard outcome the Phase 4 contract requires.

Nothing here touches the shipping artifacts, and no test sends real `SendInput`
or writes to a real clipboard unless the clipboard gate explicitly opts in
(guarded by `STET_GATE_CLIPBOARD`, because a live clipboard round-trip mutates
the owner's desktop). Gates 1–3 stop at the pre-injection refusal, which needs
no input and no clipboard at all.

Run: `cargo test -p stet-native-tests`