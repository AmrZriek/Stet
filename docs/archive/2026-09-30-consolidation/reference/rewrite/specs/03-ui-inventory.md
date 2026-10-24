# 03 — UI & Settings Inventory (V1)

> Status: `DRAFT` — synthesized 2026-09-13 from a verified recon pass over `stet/ui/`
> and `stet/core/constants.py`. Aesthetic direction lives in `09-ui-design.md`.
> Purpose: enumerate every screen, every interaction, and above all every setting
> knob with a verdict — so the cull is decided by evidence, not by feel.
>
> **Sources** (all `file:line` citations below are V1 @ v1.5.0): `stet/constants.py`, `stet/ui/settings_pages.py`,
> `stet/ui/settings.py`, `stet/ui/main_window.py`, `stet/ui/welcome_window.py`,
> `stet/ui/history_window.py`, `stet/ui/osd.py`, `stet/ui/tray.py`, `stet/ui/downloader.py`,
> `stet/ui/components.py`, `stet/ui/utils.py`, `stet/ui/vocabulary.py`, `stet/ui/stet.qss`.
>
> **Correction to a prior assumption, stated up front:** the user's recollection of
> "~44 llama.cpp knobs" is an *undercount*. There are **60 llama.cpp parameter
> widgets — 31 on the Model page and 29 on the duplicated Chat page — backed by 61
> distinct config keys**, of which **32 are chat-page duplicates of model-page
> knobs** (verified 2026-09-13 by set-differencing the 36 `chat_*` keys in
> `DEFAULT_CONFIG` against their unprefixed counterparts; the 4 that are *not*
> duplicates are `chat_keep_loaded`, `chat_mode`, `chat_thinking_enabled`,
> `chat_use_separate_model`). Also, **there is no three-knob "writing style" group**: grepping for
> `writing_style` / `style_preset` returns zero hits. The nearest thing is
> **Templates → "Write Like You"**, which is 3 free-text sample boxes plus a
> "Create Style Template" button that folds the samples into a single prompt string
> (`settings_pages.py:963-1003` → `:1007-1054`). The redundancy there is 4 widgets
> producing 1 string, not 3 competing modes.
> **→ DROPPED (`D-V2-09`)** — the user's decision, on overhead grounds; the new casual
> template covers the intent. It is **not** in the V2 settings surface.

---

## 1. Screen inventory

| Screen | Trigger | Geometry / behaviour | Key content |
|---|---|---|---|
| **CorrectionWindow** (panel review) | hotkey with `mode=panel` | min width 480, resizable + maximizable, frameless dark | Redline diff (mandatory), strength combo, templates pills, Edit-text toggle, Reset to Original, Accept/Copy/Cancel, `?` shortcuts overlay, per-change context menu |
| **EditChangeDialog** | context menu → "Edit this fix" | frameless `Popup` | Text editor; Esc cancels, Enter saves, Shift+Enter newline |
| **SettingsDialog** | tray "Settings…", gear button | `resize(900,820)`, min 580×680, clamped to 90% of screen; frameless with custom `WM_NCHITTEST` 8 px border; Win11 snap-layout via `HTMAXBUTTON` | Sidebar nav: About, Parameters (Model|Chat tabs), Correction Profiles, Correction Modes, Templates, Protected Terms |
| **WelcomeWindow** | startup when `show_welcome_on_startup`, or tray "Open Stet" | frameless, custom chrome | Hero + infographic, sample input, 3 strength radios, template pills (`FlowLayout`), Correct CTA, chat-mode combo, unified output panel, footer startup toggles |
| **HistoryWindow** | tray "Correction History…" | min 800×520; nested splitters 300/470 and 200/200 | Undo Correction, Delete Entry, Clear All, Copy original/corrected, "Keep correction history" |
| **SilentCorrectionOSD** | silent hotkey | bottom-centre, `y = screen.bottom − h − 52`; fade 160 ms in / hold 2500 ms (6000 ms when an action is present) / 400 ms out; loading pulse 800 ms | Status text + Undo action |
| **DownloadProgressDialog** | first-run offline-engine setup | frameless, draggable | File label, progress bar, stats, error label, Retry/Cancel |
| **Tray menu** | right-click tray icon (Windows `notify icon`) | native menu | `STET` header + status labels · Correct Text ▸ (built-ins + templates) · Copy last correction · Undo last replacement · Open Stet (bold) · Correction History… · Model: <status> ▸ · Settings… · Help && Diagnostics ▸ (Check for Updates / Open Log Folder / Copy Debug Info) · Run at Startup · Quit |
| **Generation Control dialog** | "Generation Control (JSON/Grammar)" in BOTH the profile editor and the template editor | modal | Grammar/JSON text area + "Pull Model Default" (`GET /props`) + Cancel/Save |

---

## 2. Setting-knob census (the core deliverable)

### 2.1 Counts

| Measure | Count |
|---|---:|
| Config keys persisted by the settings dialog | 74 |
| llama.cpp parameter widgets on the **Model** page | 31 |
| llama.cpp parameter widgets on the **Chat** page | 29 |
| **Total llama.cpp widgets exposed** | **60** |
| Distinct config keys backing those widgets | 61 |
| Chat-page widgets that duplicate a Model-page knob | **30** |
| Keys in `DEFAULT_CONFIG` (all, incl. non-engine) | 94 |
| Keys actually present in the live `config.json` | 96 |

### 2.2 Upstream reality check — does the bundled llama.cpp even have it?

| Knob family | Status in the bundled build | Evidence |
|---|---|---|
| `temperature`, `top_k`, `top_p`, `min_p`, `seed`, `typical_p`, `mirostat`, `mirostat_tau`, `mirostat_eta`, `repeat_penalty`, `frequency_penalty`, `presence_penalty` | **Honored** — sent in both the CLI argv and the request payload | `model_manager.py:806-818`, `:2193-2222` |
| `tfs_z` (and `chat_tfs_z`) | **Dead.** Sampler removed upstream; the value is deliberately **not sent** | `model_manager.py:2212-2216`; the UI widgets are constructed then hard-disabled with a self-documenting tooltip: "TFS-Z sampler removed upstream. Value is kept but not sent." (`settings_pages.py:577-588`, `:1490-1503`) |
| `chat_*` hardware/sampler family (`chat_typical_p`, `chat_tfs_z`, `chat_mirostat*`, `chat_rope_*`, `chat_parallel`, `chat_threads_batch`, `chat_ubatch_size`, `chat_batch_size`, …) | **Live, but only through prefix indirection and only when `chat_use_separate_model=True`.** A literal grep in `stet/llm/model_manager.py` returns **0 hits** for these keys; they resolve via `_get_param()`'s `chat_` prefix rule (`model_manager.py:362-369`) | See `00-boundary.md` §5 |

**Warning for whoever audits this next:** any cull that greps for literal `chat_*`
key names will mis-report the entire Chat page as dead. The prefix rule at
`model_manager.py:362-369` is the only reason those keys function. This single
indirection has already misled at least one analysis in this project.

### 2.3 Verdicts

**KEEP (27)** — load-bearing, one clear owner:
`model_path` · `llama_server_path` · `server_port` · `recent_models` ·
`keep_model_loaded` · `idle_timeout_seconds` · `chat_use_separate_model` ·
`chat_model_path` · `chat_keep_loaded` · `chat_idle_timeout_seconds` ·
`context_size` · `context_size_auto` · `gpu_layers` · `parallel` · `temperature` ·
`top_k` · `top_p` · `min_p` · `seed` · `repeat_penalty` · `system_prompt` ·
`hotkeys` · `custom_templates` · `correction_modes` · `protected_terms` ·
`chat_mode` · `history_enabled`

**SIMPLIFY (7)** — keep the capability, shrink the surface:
- `temperature`/`top_k`/`top_p`/`min_p` → expose **for chat only**; correction sampling is locked deterministic.
- `mirostat` + `mirostat_tau` + `mirostat_eta` → one `Mirostat (off/1/2)` selector; tau/eta become config-file-only.
- `kv_cache_type_k`/`_v` (+ chat pair) → 4 combos to **2 (or 1)** behind a single "quantize KV cache" toggle.
- `threads`/`threads_batch`/`ubatch_size`/`batch_size` → one collapsed **Advanced** group.
- `flash_attn` (+ chat) → **auto only**; drop the off switch.
- `rope_freq_base`/`rope_freq_scale` (+ chat) → config-file-only.
- `mtp_max_draft`/`mtp_min_draft`/`mtp_p_min` → expose only `mtp_enabled`; the draft tuning stays internal (`mtp_p_min` has **no UI at all** today).

**MERGE (3 groups)** — one control, two consumers, **without regressing separate-model users**:
- All chat duplicates of hardware knobs (`chat_gpu_layers`, `chat_parallel`, `chat_threads`, `chat_threads_batch`, `chat_batch_size`, `chat_ubatch_size`) → **one shared hardware block, with an opt-in "different settings for the chat model" override**.
  - **Critical constraint (raised by second-opinion review).** A naive merge *regresses* users who run `chat_use_separate_model = True`: today those users genuinely get two independently-tuned hardware configurations, and collapsing them to one silently removes a capability they rely on. The correct shape is **shared by default, overridable on request** — the override materialises only the keys the user actually diverges, and the UI shows "Chat: using shared settings" until they change one.
- MTP widgets (model + `chat_mtp_*`) → **one MTP group**, same override rule.
- Architecture widgets (`ctx_spin`/`ctx_auto`/`kv_cache_k`/`kv_cache_v`/`flash_attn` + chat copies) → **one Architecture group**, same override rule.

**DROP (15)** — provably inert or superseded:
`tfs_z` · `chat_tfs_z` (disabled in the UI, never sent — `model_manager.py:2212-2216`) ·
`chat_batch_size` · `chat_ubatch_size` · `chat_threads` · `chat_threads_batch` ·
`chat_parallel` · `chat_flash_attn` · `chat_rope_freq_base` · `chat_rope_freq_scale` ·
`backend_mode` (macOS-only, out of V2 scope) ·
`correction_temperature`/`correction_top_k`/`correction_top_p`/`correction_min_p`
(hidden keys whose values equal the base defaults — pure shadowing) ·
`patch_chunk_size` (proven dead: 0 references tree-wide, still written to the user's
`config.json` — see `00-boundary.md` §5)

> **Correction (verified 2026-09-13).** `typical_p` and `chat_typical_p` were
> **wrongly listed as DROP in an earlier draft of this section. They are LIVE** —
> both are sent in the request payload at `model_manager.py:2211` and `:2445`.
> They move to **SIMPLIFY**: keep the capability, put it behind Advanced. Do not
> delete them. (Caught by the second-opinion review; the earlier claim was mine.)

**ADD (2)**:
- A **model capability badge** (MTP / KV-quant / flash-attn / real ctx) driven by the GGUF probe, so no knob is ever shown as available when the model cannot use it.
- A single **Advanced disclosure** holding every remaining llama.cpp knob, collapsed by default.

Net: **61 engine keys → 1 shared hardware block + ~14 user-facing controls**, with
everything else in the Advanced disclosure or the config file.

---

## 3. Capability-detection gap (named user complaint)

Every item below is a setting that is **always active** regardless of whether the
loaded model or the bundled backend supports it.

| Setting | Gated today? | Real capability signal needed |
|---|---|---|
| `mtp_enabled` / `mtp_max_draft` / `mtp_min_draft` | **Yes** — this is the one that got it right | `_supports_mtp()` (`stet/llm/utils.py:78-100`): sibling draft file in the model dir, GGUF `{arch}.nextn_predict_layers`, a tensor named `nextn_proj`/`nextn.`, or an `-mtp`/`_mtp` filename. Wired at `settings.py:510-529`. **Copy this pattern for everything else.** |
| `kv_cache_type_k`/`_v` (+ chat) | No | Whether the runner accepts `--cache-type-k/v` on this backend with flash-attn; probe = read the type back from `/props`, or an argv-accept test |
| `flash_attn` / `chat_flash_attn` | No | Whether the GPU backend supports flash attention for this model's head dim. Today `auto` is passed and llama.cpp silently degrades (`model_manager.py:797-800`) — the UI implies a guarantee it cannot make |
| `context_size` / `chat_context_size` | Yes (partial) | GGUF `n_ctx_train` → `min(trained, 12800)`, floor 2048 (`model_manager.py:694-704`); UI shows `(effective: N)` (`settings_pages.py:119-160`) and the true value is read back from `/props` (`model_manager.py:1143-1147`). The requested value is a **ceiling**, which the UI does not say |
| `rope_freq_base`/`rope_freq_scale` (+ chat) | No | Per-architecture RoPE support; only meaningful for long-context extension → should not be a UI knob at all |
| `typical_p`, `tfs_z`, `mirostat*` | No | **Whether the sampler still exists in the bundled build.** `tfs_z` already fails this test outright |
| `grammar` / `json_schema` (per-profile AND per-template) | No | Whether GBNF is available (`/props default_generation_settings`, see the "Pull Model Default" button at `settings.py:1116-1140`). The gap is not a model gate — it is that the UI offers the control **per profile** with no indication of whether it is honored. **UNVERIFIED:** whether the per-profile path is consumed at all; the template path is confirmed (`main_window.py:1299-1328`) |
| `thinking` (`chat_thinking_enabled`) | Yes | GGUF `reasoning_capable`, already surfaced in the model-info row (`settings_pages.py:183-190`) — but the knob has **no UI control** and thinking is force-disabled server-side by argv anyway (`model_manager.py:787-792`). Key is in `DEFAULT_CONFIG` (`constants.py:225`): a config key with no control and no effect |
| `gpu_layers` | Partial | `query_free_vram_mb()` / `estimate_model_vram_mb()` (Decision 28) — a **post-hoc warning**, not a pre-load gate. V2's auto-tune (D44) replaces this entirely |

---

## 4. Theme tokens (input to the V2 design system)

| Role | Value |
|---|---|
| Background base | `#090a0b` |
| Surface | `#121315` |
| Raised | `#1c1d1f` |
| Border | `#28292c` |
| Border (focus) | `#d4a373` |
| Text body | `#ededee` |
| Text muted | `#88898c` |
| Text disabled | `#4b5563` |
| Accent | `#d4a373` |
| Primary button | `#C0B8A8` → `#A8A094` → `#8B857A` |
| Danger | `#f87171` |
| Success | `#4ade80` |
| Warn | `#fbbf24` |
| Loading | `#f59e0b` |
| Info | `#38bdf8` |
| Muted info | `#94a3b8` |
| Font family | `'IBM Plex Mono', 'Consolas', monospace` — 6 declarations, **LOCKED** |
| Font sizes | 10, 11, 12, 13, 14, 16, 18 |
| Radii | 0 (12 uses), 1 (2), 2 (1), 4 (7), 6 (1), 9 (1) |

`stet.qss` = 1,120 lines, **36 hex colours + 13 `rgba()` literals**.

**Border-radius is 0 in the majority of declarations.** The flat look is the design
identity, not an oversight — carry it deliberately or replace it deliberately, but
do not "fix" it by adding rounding. `09-ui-design.md` owns that call.

---

## 5. Verified dead UI

Only items confirmed by direct reference search — not inferred.

| Item | Evidence |
|---|---|
| `stet/ui/vocabulary.py` — entire module (`CANONICAL_ACTIONS`, `cull_dialog_actions`, `is_canonical_action`) | Referenced **only** by `tests/test_vocabulary.py`; zero call sites in `stet/` |
| `CorrectionWindow._accept_if_ready` | Only tests call it (`main_window.py:612-614`) |
| `TemplatesPage._insert_style_template` | Self-declared backward-compat alias, no caller (`settings_pages.py:1056-1058`) |
| `dialog._mode_reset_btns` | Appended and popped, never read (`settings_pages.py:1072, 1131, 1277, 1313-1314`) |
| `CorrectionModesPage._custom_previews` | Written, never read (`settings_pages.py:1144, 1284, 1308`) |
| `settings.py` `_compat = (self.templates_list_w, self.hotkeys_list_w)` | Comment states it exists "for static source-inspection tests" (`settings.py:471-473`) |
| OSD `info` state (`#38bdf8`) | `app.py:2223-2239` only ever emits `success` / `success_undo` / `loading` / `warning` |
| `WelcomeWindow._chat_combo` | A **second, non-persisted** conversation/single-message control duplicating `cfg["chat_mode"]` (`welcome_window.py:492-502` vs `settings.py` TemplatesPage) |
| Three near-identical inline `QMenu` stylesheets | Tray (`app.py:777-785`), corr-edit context menu (`main_window.py:2738-2742`), welcome context menu (`welcome_window.py:1052-1056`) — all duplicate the `QMenu` block in `stet.qss` |
| Inline stylesheets bypassing `stet.qss` | `history_window.py:55-105` (full dialog restyle), `downloader.py` (`_load_style` builds `qss_base + custom_qss`), `osd.py:52-53`, `settings.py:325`, `main_window.py:775` (`THEME.replace` checkmark hacks) |

### The stacked duplication in the design layer

Two theming mechanisms run in parallel: `stet.qss` (1,120 L) **and** per-widget inline
stylesheets that reconstruct or override parts of it. The `THEME`-constant
`.replace()` calls are string-surgery on a stylesheet at runtime. This is the single
biggest source of "hard to modify" in the UI layer, and it is why a QSS edit can
appear to do nothing.

---

## 6. Open items

1. **UNVERIFIED** — is the per-**profile** `grammar`/`json_schema` ever consumed?
   The template path is confirmed (`main_window.py:1299-1328`); the profile/hotkey
   path was not traced to a consumer. If it has none, that is another dead control.
2. **UNVERIFIED** — exact verdict tallies; the lists in §2.3 are the working
   verdicts but have not been machine-tallied against the 61-key set.
3. `backend_mode` and the whole `chat_*` hardware family are **gated by
   `chat_use_separate_model`** (`settings.py:499-507` disables the chat params tab),
   which means for the **default configuration** the entire Chat page is dead UI.
   That is the strongest single argument for the MERGE verdict in §2.3.
