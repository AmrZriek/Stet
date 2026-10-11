# 00 — Boundary Accounting: what is Rust, what is Python, what is adapter

> Status: `DRAFT` — measured 2026-09-13, V1 = v1.5.0 @ `25c02a7`.
> Purpose: answer "how much of the codebase is Rust, how much is Python, and how
> much of it exists only to join the two" with numbers, so the rewrite starts from a
> known position.
> **Sources**: filesystem census over `D:/Projects/Software/Stet` excluding
> `venv/`, `archive/`, `graphify-out/`, `target/`, `llama-b10909-bin-*`;
> `crates/Cargo.toml`; `stet/constants.py` (`DEFAULT_CONFIG`); `config.json`;
> reference counts from `grep` over `stet/`, `tests/`, `scripts/`.

---

## 1. Headline split

| Component | Files | LOC | Share | V2 verdict |
|---|---:|---:|---:|---|
| Python application (`stet/`) | 42 | 30,085 | 69.6% | **DELETE** — logic extracted into specs |
| Python tests (`tests/`) | 85 | 25,074 | — | Mostly DELETE (see `05-test-map.md`) |
| Python harnesses (`scripts/`) | 24 | 6,478 | — | REPLACE by `eval/` (see `08-eval-harness.md`) |
| Python root tooling (build/release/run) | 4 | 2,074 | — | DELETE — Rust build/packaging replaces |
| **Rust workspace (`crates/`)** | **49** | **8,541** | **19.8%** | **KEEP + EXTEND — this is the V2 base** |
| llama.cpp server (C++) | binary | — | — | KEEP as subprocess (not a port target) |

The rewrite therefore starts with **8,541 lines of validated Rust** and a **30,085
line Python application to replace**. The Rust side is not a rewrite target; it is
the seed. `04-rust-inventory.md` decides what in it survives verbatim, what is
refactored, and what is deleted with the bridge.

---

## 2. Rust workspace breakdown

| Crate | Files | LOC | Role |
|---|---:|---:|---|
| `stet-core` | 34 | 5,808 | Hotkey host, capture agent, paste discipline, state machines, IPC dispatch |
| `stet-win32` | 10 (+4 test files, 426 L) | 1,892 | Direct Win32 FFI: window, input, clipboard, hook, security, launcher, pipe |
| `stet-uia-broker` | 3 | 415 | Out-of-process COM UI Automation sidecar (privilege isolation) |
| **Total** | **49** | **8,541** | |

Largest modules: `capture_agent.rs` 1,121 · `hotkey_host.rs` 612 · `handshake.rs`
368 · `session.rs` 340 · `dispatcher.rs` 323 · `main.rs` 288 · `lib.rs`
(broker) 290 · `security.rs` 234 · `clipboard.rs` (win32) 225 · `pipe.rs` 213.

---

## 3. The adapter boundary, measured

This is the layer that exists **only** because the app is two runtimes. It is the
part the user identified as "all the FFI and IPC adapters" that gets thrown away.

### 3.1 Rust modules that serve the bridge

| Module | LOC | Purpose | V2 |
|---|---:|---|---|
| `stet-core/src/handshake.rs` | 368 | HMAC-SHA256 `stet-hello-v1` proof-of-possession, semver compat | DELETE |
| `stet-core/src/session.rs` | 340 | Per-connection session state | DELETE |
| `stet-core/src/dispatcher.rs` | 323 | JSON-RPC method/event dispatch table | REFACTOR → in-process call surface |
| `stet-win32/src/pipe.rs` | 213 | Named-pipe syscalls, pipe ACL | DELETE |
| `stet-core/src/frame.rs` | 191 | 8-byte BE length-prefix frame codec | DELETE |
| `stet-core/src/codec.rs` | 166 | Frame encode/decode helpers | DELETE |
| `stet-core/src/verify.rs` | 104 | Handshake verification | DELETE |
| `stet-core/src/pipe_policy.rs` | 90 | Pipe security policy | DELETE |
| **Subtotal that dies outright** | **1,795** | | **21.0% of all Rust** |

Not counted above but bridge-adjacent: `stet-core/src/main.rs` (288 L) is the daemon
entry point — the binary survives but its *shape* changes (it becomes the
application host, not a pipe server). `stet-uia-broker/src/protocol.rs` (108) and
`main.rs` (17) stay: the broker remains the one legitimate sidecar, so its stdio
protocol is not bridge debt.

**Trust boundary note.** Deleting the pipe deletes an attack surface, but it also
deletes the HMAC handshake that currently guards cross-process commands. In V2 that
boundary is the process boundary itself plus the UIA broker pipe — the broker's
security posture must be reviewed in its own right (`04-rust-inventory.md`).

### 3.2 Python modules that exist to talk to Rust

| Module | LOC | Purpose | V2 |
|---|---:|---|---|
| `stet/core/ipc_client.py` | 611 | Framed JSON-RPC client, handshake, reconnect | DELETE |
| `stet/core/native_daemon.py` | 226 | Daemon spawn/supervise, Job Object, stale-instance reclaim | DELETE (supervision logic is re-implemented in Rust) |
| **Subtotal** | **837** | | **2.8% of Python** |

### 3.3 Python modules that duplicate work already in Rust

| Module | LOC | Duplicate of | V2 |
|---|---:|---|---|
| `stet/core/clipboard.py` | 533 | `stet-win32/src/clipboard.rs`, `capture_agent.rs` | DELETE |
| `stet/core/input.py` | 422 | `stet-win32/src/input.rs` | DELETE |
| **Subtotal** | **955** | | **3.2% of Python** |

Both runtimes implement Win32 capture/paste today because either can own it
(`hotkey_host` config, daemon-connect fallback). That dual ownership — and the
`_reconcile_hotkey_owner` / `_src`="daemon"|"ctypes"|"tray" dispatch branching it
requires in `app.py` — is the single clearest example of the architecture tax.

### 3.4 macOS standby batch (blocked on hardware, out of scope)

| Module | LOC |
|---|---:|
| `stet/core/input_macos.py` | 514 |
| `stet/core/macos_update.py` | 231 |
| `stet/core/macos_startup.py` | 208 |
| `stet/core/clipboard_macos.py` | 133 |
| `stet/core/macos_permissions.py` | 129 |
| `stet/core/macos_paths.py` | 83 |
| **Subtotal** | **1,298** (4.3% of Python) |

Dropped from the V2 plan entirely until a Mac is available. The partial macOS
support in `app.py`/`main.py` is a standing source of branching complexity.

---

## 4. Where the other 27,153 Python lines actually are

`30,085 − 837 − 955 − 1,298 = 26,995` lines are the real application.

| Area | LOC | Notes |
|---|---:|---|
| PyQt6 UI | 9,186 | `main_window.py` 2,931 · `settings_pages.py` 1,682 · `welcome_window.py` 1,506 · `settings.py` 1,198 · `downloader.py` 639 · `history_window.py` 406 · `components.py` 372 · `osd.py` 201 · `tray.py` 98 · QSS in `stet.qss` (1,120) |
| Core runtime (rest of `core/`) | 10,586 | `app.py` 3,661 · `typos.py` 4,391 · `text_utils.py` 1,800 · `config.py` 507 · `history.py` 160 · `utils.py` 67 |
| LLM layer | 4,221 | `model_manager.py` 2,477 · `backend_manager.py` 677 · `utils.py` 394 · `gguf_info.py` 288 · `backend_manifest.py` 137 · `worker.py` 138 · `messages.py` 110 |
| Packager / updater / installer | 2,345 | `windows_installer_payload.py` 1,587 · `update.py` 549 · `uninstall.py` 209 |
| Constants + entry | 656 | `constants.py` 427 · `main.py` 229 |

Two files deserve naming separately:

- **`typos.py` (4,391 L)** — a 4,300-entry typo map feeding the dictionary pre-pass.
  The pre-pass is dropped (D-V2-02). This is the largest single deletion in the
  codebase and it is 14.6% of `stet/`.
- **`windows_installer_payload.py` (1,587 L)** — an Inno Setup payload module,
  entirely a PyInstaller artefact. Dies with the packaging change.

---

## 5. Configuration reality check

`DEFAULT_CONFIG` = **94 top-level keys**; the live `config.json` carries **96**.

- **Present in config.json but absent from `DEFAULT_CONFIG`:** `patch_chunk_size`
  (documented as removed 2026-08-22, still persisted in the user's file, **0
  references in the entire Python tree** — a genuinely dead key still being
  written), and `has_shown_tray_osd` (UI state, 2 references).
- **`_get_param()` prefix resolution.** `model_manager.py:362-369` resolves an
  unprefixed key against `chat_<key>` when the manager owns the chat model. This
  matters for the cull: a naive "is `chat_temperature` referenced?" search returns
  FALSE for all 34 `chat_*` engine keys, because they are read as `temperature`
  with the prefix applied at runtime. **34 of 36 `chat_*` keys are live through
  this indirection** — only `chat_model_path` and `chat_use_separate_model` are
  referenced literally. Any audit that greps for the literal key name will
  mis-report the entire chat parameter page as dead.
- **Fallback-default drift.** The prefixed lookups fall back to the *unprefixed*
  value when a `chat_*` key is missing (`_get_param`, same block). Combined with
  duplicated per-page `cfg.get()` defaults in `settings.py`, this is the mechanism
  behind the documented "DEFAULT_CONFIG and settings.py fallbacks must stay in sync"
  gotcha. V2 must have exactly one source of defaults per key.
- **Duplicated keys.** The chat page re-exposes the full engine parameter set as a
  second family (`chat_*`) that shadows the first. **32 of the 36 `chat_*` keys in
  `DEFAULT_CONFIG` duplicate an unprefixed knob** (verified by set difference,
  2026-09-13) — the only four that are not duplicates are `chat_keep_loaded`,
  `chat_mode`, `chat_thinking_enabled` and `chat_use_separate_model`. Every knob
  below therefore appears twice:
  `threads`, `threads_batch`, `batch_size`, `ubatch_size`, `flash_attn`,
  `kv_cache_type_k/v`, `mtp_enabled`, `mtp_max_draft`, `mtp_min_draft`,
  `mtp_p_min`, `temperature`, `top_k`, `top_p`, `min_p`, `seed`, `typical_p`,
  `tfs_z`, `mirostat`, `mirostat_tau`, `mirostat_eta`, `repeat_penalty`,
  `frequency_penalty`, `presence_penalty`, `rope_freq_base`, `rope_freq_scale`,
  `parallel`, `context_size`, `context_size_auto`, `gpu_layers`, `keep_loaded`,
  `idle_timeout_seconds` → **32 pairs = 64 keys** where 32 would do.
- **Knobs disabled in the UI because the backend does not support them:**
  `chat_tfs_z_spin` / `tfs_z_spin` are constructed, populated from config, saved
  back to config, and rendered permanently disabled with a tooltip
  (`settings_pages.py:1496-1505`: "TFS-Z sampler removed upstream … Value is kept
  but not sent"). A knob that persists a value nothing reads is exactly the
  "not a one-to-one copy of what llama.cpp supports" problem.

Full per-knob verdicts: `03-ui-inventory.md`. Config schema: `02-core-pipeline.md`
§5.

---

## 6. What this means for the rewrite plan

1. **The Rust foundation is real but small relative to the job.** 8,541 lines exist;
   V2 needs a server supervisor, HTTP/SSE client, config store, history store,
   prompt/masking engine, orchestrator, updater, and a UI shell — roughly the
   content of `stet/llm/` (4,221 L) and `stet/core/text_utils.py` (1,800 L)
   re-expressed, plus new UI.
2. **The bridge removal is a 2,632-line deletion** (1,795 Rust + 837 Python) plus
   the dual-ownership branching inside `app.py`. It is not a rewrite task; it is a
   deletion that removes a category of bugs.
3. **The real work is the 9,186-line UI and the 10,586-line core runtime**, both of
   which are being replaced rather than ported.
4. **The config file must be migrated, not regenerated.** 94 keys, 32 duplicated
   chat/engine pairs, at least one provably dead key still being written. The V1→V2
   importer is the compatibility contract with existing users (`02-core-pipeline.md` §5,
   `manifests/`).
