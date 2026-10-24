# Capture, Proof Workbench and import-removal completion

Verified 2026-10-24 in `D:/Projects/Software/Stet`, after workspace consolidation.
This completes the supplied handoff's remaining engineering checks. It does not
close the outstanding model-quality, hang, physical replacement or release gates.

## Scope and checks

- The inherited capture refusal explanations, warm UI and V1 import removal were
  reviewed in the working tree. No additional Rust or frontend change was needed.
- The removal sweep found no live `stet-import`, `import_pick`, `import_preview`,
  `import_run`, `choose_import_source` or `v1-profiles` references. Remaining hits
  describe removal or superseded history; archived and dated evidence was retained.
- Fixed stale logo links and palette/header descriptions in the desktop README,
  documentation entry point and semantic-index history. `logo.svg` is the reference;
  the removed exploration folder was not recreated.
- `cargo test --workspace --locked`: exit 0, **932 passed, 19 ignored, 0 failed**.
- `node crates/stet-desktop/web/tests/run.mjs`: exit 0, **208 passed, 0 failed**.
- `cargo clippy --workspace --all-targets --locked -- -D warnings`: exit 0.
- `cargo fmt --all -- --check`: exit 0.
- `cargo build --release --workspace --locked`: exit 0.
- Task diff whitespace check: clean. The full working-tree check flags only the
  inherited `crates/stet-core/prompts/base-v1-full.txt` change, excluded from this task.

Local command receipts are `.runtime/scratch/handoff-final-{tests,web,clippy,build}.log`.

## Live Windows verification

Candidate: `target/release/stet-v2-desktop.exe`, SHA-256
`4b0ef60a4f42a2fd91e92583f6b32e1b884da54427124a8b910b41261d9fa0ee`.
Base revision: `f5fc0f5`, with the handoff changes and inherited prompt edit present.
The prompt edit's SHA-256 was
`345dff30fdf1f22f31b1045e1eb7111e8a9f03bf44ffd2a7e6d9de46468d90a9`;
it is preserved outside this task's commit. This candidate therefore represents
the tested working tree, including that separate prompt edit.

The candidate ran as PID 25876 with `STET_VERIFY=1`, `STET_VERIFY_VIEW=review` and
an isolated synthetic profile at `.runtime/scratch/handoff-final/profile`.
No shortcuts, model loading or history recording were enabled in that profile.
The matching content-free runtime log is under that profile's `logs/` directory.

- Native screenshots inspected: Review, Models, General and standalone About.
- Live WebView: **760 x 560**, one **40 px** app bar, no horizontal overflow.
  Computed base/frame/panel/ink/amber values match the approved warm draft.
- Model settings opens Settings. Back returns to Review and hides there; help
  opens standalone About. The native title row drags the window.
- Minimize works; the computer-use helper confirmed the window was minimized.
  After restoring it, Close hid it with the process alive and tray available.
- The live inspect document has no `import` key, and markup has no import controls.
- Captured JavaScript errors/rejections during the window-control checks: none.
- The mechanical design scan returned compact-text and edge-aligned-footer
  warnings. The inspected layout remains deliberately compact like the approved
  draft; the document label measured 11 px despite the scan reporting 10 px.

The local Review WebView capture is `.runtime/scratch/handoff-final/review.png`;
it shows an empty synthetic profile, not a native capture or correction result.
The candidate was stopped after verification; the existing development instance
and owner profile were left running and unchanged. No build was published.

The owner profile's configured backend and model paths both exist. The supplied
handoff records earlier real model loading and Notepad capture after repairing
the backend path. Those operations were not repeated in this final UI pass.
