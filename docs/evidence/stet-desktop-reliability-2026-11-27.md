# Desktop reliability audit and repair, 2026-11-27

## Incident and cause

The running `build-7e16b97-20261126T231325` had logged two verified replacements
and a separate capture timeout. On November 27 Windows recorded wake at 09:08:54
and PnP removal of the RTX 3060 at 09:09:10. The app still showed Ready. A capture
succeeded through UI Automation at 09:29:22, Windows Application Error record
46024 recorded the `b12359` `llama.exe` fault in `ucrtbase.dll` with
`0xc0000409` at 09:29:23, and Stet logged the HTTP correction failure at
09:29:33 with zero preview frames. Times are Dubai time. A device-only probe
also reported no available CUDA device. The trigger for the backend abort and
its causal relationship to the earlier GPU removal remain unresolved.

The failed review retained the original while both direct model recovery
actions were disabled. Separate browser probes reproduced Ready accepting
another Load and the Edit dialog closing before the worker settled Save. The
November 22 remediation plan had already specified same-model reuse, draft
settlement and real WebView2 acceptance. Its acceptance cases exceeded what
the green suite had exercised as combined workflows. Workspace tests covered
individual sidecar, process and state transitions with fixtures. Web tests
used a synthetic bridge. The native close smoke exercised window visibility.
The running November 26 artifact's manifest carried no verification claim.
[November 22 acceptance plan](audit-2026-11-22-remediation-plan.md).

## Repair and verification

Source commit `33e2e7c78ee79eea97574049dc4fcc8280b3a801` repairs the model
error and Load/Rerun workflow, same-model Load, and edit acknowledgement.
Windows device/resume notifications trigger bounded revalidation of the
CUDA devices in use at launch. The UI exposes the settled worker outcome
for Save and preserves a refused draft. The [desktop UI contract](../../crates/stet-desktop/UI-CONTRACT.md)
owns the current behavior.

| Check | Result and scope |
| --- | --- |
| `cargo test --workspace --locked --offline` | 1,177 passed, 20 ignored, zero failures. The ignored set includes helper entry points and opt-in clipboard, download and hardware checks. |
| Web tests | 276 passed. |
| Python evaluation-tooling tests | 52 passed. |
| Formatting, strict Clippy and offline Windows release build | Passed. |
| Five headless Chromium checks | Real DOM with a synthetic native bridge, including edit settlement and retained-review controls. |
| `private-desktop-smoke.ps1 -ModelRecovery` | Passed on the staged executable with the real native bridge, `b12359` CUDA and LFM3 1.7B Q8 in an isolated Windows desktop/profile. The app reached Ready with GPU compute, disabled Load, logged `backend_failed server_exited` when the test stopped its own server, re-enabled Load, started a fresh server, and disabled Load again at Ready. X hid the native window after a nonactivating status reveal. |

The [private desktop smoke](../../tools/verify/README.md#private-desktop-regression)
documents the repeatable native check. The local logs for this run are under
`.runtime/recurrence-audit-2026-11-27/`, including `repair-native-final.log`,
`repair-native-final.sha256`, `repair-workspace.log` and `browser-repair-probe.log`.

## Local artifact and open acceptance

The staged local build is `build-33e2e7c-20261127T153246`. The desktop executable
SHA-256 is `a9c56fbbaa647ea812657f8ae243319e6c22f68480376272e7f4d99b330ed7a9`.
It matched before and after the native smoke and again after staging. All three
helper hashes matched the staged manifest. The source manifest records a dirty
working tree due to five pre-existing untracked paths. Tracked build inputs
matched the commit. The [build guide](../../dist/README.md) describes the
manifest and launch pointer.

At handoff, the desktop shortcut, Start menu shortcut and existing Stet startup
entry targeted this build. PID 4656 still ran the November 26 build to preserve
the open session. Verify the executable path before attributing observations to
the November 27 repair.

Physical GPU disappearance during a sleep/wake cycle, fresh editor Replace/Undo
and native Edit refusal settlement on this exact build still need evidence.
Model quality, installer/signing and clean-machine release qualification retain
their own checks. [Current owner checks](../OWNER-VERIFICATION.md#current-desktop-checks).
