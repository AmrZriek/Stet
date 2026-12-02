---
name: stet-workflow
description: >-
  Stet project runbook for live log/GPU triage, warm isolated release builds,
  VRAM-safe private desktop smoke tests, full test gates, and targeted navigation
  of large Rust/JS source files. Activate when triaging, building, verifying, or
  debugging Stet V2.
---

# Stet V2 Workflow Runbook

Use this workflow when investigating incidents, building binaries, or running verification gates in `D:/Projects/Software/Stet`.

## 1. Live Incident Triage (Read-Only, First Step)

```powershell
pwsh -NoProfile -File tools/verify/triage-live.ps1
```

Checks running `stet-v2-desktop`/`stet-v2-uia`/`llama` PIDs and SHA-256 hashes vs `dist/current.json`, `nvidia-smi` VRAM and compute PID registration, the tail of `events.jsonl` (with `uia_control_type` + `stage_*` refusal breakdowns), `corrections.jsonl`, `panic.log`, and Windows Event Log `1000`/`1002`.

## 2. Building When Live Stet Holds `target/release/` Open

When `triage-live.ps1` shows `stet-v2-desktop.exe` or `stet-v2-uia.exe` running from `target/release/`, **do not** run `cargo build --release` into `target/` and **do not** stop the user's running instance without approval. Reuse one warm isolated target dir:

```powershell
cargo build --release --locked --target-dir .runtime/candidate-target --bin stet-v2-desktop --bin stet-v2-uia
```

## 3. Private Desktop Smoke (VRAM-Aware)

Always check `nvidia-smi` free VRAM before invoking `-ModelRecovery`:

- **Live `llama.exe` active (`< 2,200 MiB` free VRAM)**:
  ```powershell
  pwsh -NoProfile -File tools/verify/private-desktop-smoke.ps1 `
    -Executable .runtime/candidate-target/release/stet-v2-desktop.exe -StatusOnly
  ```
- **Free VRAM `>= 2,200 MiB` (e.g., after user-approved stop of live Stet)**:
  ```powershell
  pwsh -NoProfile -File tools/verify/private-desktop-smoke.ps1 `
    -Executable target/release/stet-v2-desktop.exe `
    -Server D:\Projects\Software\Stet\.runtime\backends\llama-b12359-bin-win-cuda-12.4-x64\llama.exe `
    -Model E:\AI\LLM\LiquidAI\LFM3-1.7B-GGUF\LFM3-1.7B-Q8_0.gguf `
    -ModelRecovery
  ```

## 4. Standard Verification Gates

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo test -p stet-native-tests --locked -- --test-threads=1
node crates/stet-desktop/web/tests/run.mjs
```

## 5. Navigating Large Files & Refreshing Indexes

Before opening `main.rs`, `clip.rs`, `lfm3.rs`, `transaction.rs`, `app.js`, `uia.rs`, or multi-section docs:

```powershell
codebase-memory-mcp cli search_graph --project D-Projects-Software-Stet --name-pattern ".*<Symbol>.*"
semsearch "<conceptual question>" -c stet --task code -k 8
rg -n "<exact_id_or_error>" crates/ docs/
```

After substantive source or doc edits, refresh both indexes:

```powershell
codebase-memory-mcp cli index_repository --repo-path D:/Projects/Software/Stet --persistence false
E:\AI\eg2-index\.venv\Scripts\python.exe -B E:\AI\Harness\tools\build_corpora.py stet
```
