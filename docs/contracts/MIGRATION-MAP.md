# Migration and settings map

> **Superseded for import, 2026-10-24.** The V1 import feature, its crate, its fixtures and its
> UI entry point were removed. This document remains as the historical key-mapping evidence for
> values already stored in `config.v2.json`; nothing here describes a shipped import, preview or
> migration path. The settings document is still the persisted V2 shape described below, and its
> `migration` section remains as stored provenance only.

Status: adopted planning contract, 2026-09-26. Authority: DECISION-BRIEF.md decisions 17-20 and clarifications. This replaces the incomplete old KEEP/DROP counts. Generated from the actual DEFAULT_CONFIG AST without importing V1 or printing private values: **94 defaults plus 2 live-only keys**, each classified below. Source baseline and consumers: `stet/constants.py:221-407`, `stet/llm/model_manager.py:362-369,673-836,2194-2224,2440-2457`, `stet/ui/settings.py:972-1054,1147-1149`, `stet/core/config.py:136-220`.

KEEP means valid value preservation. TRANSFORM means the stated rule; tests assert that rule, not blanket equality. DROP runtime means inactive in V2, with original preserved in the V1 files and migration archive. No import operation mutates or renames V1 files. Invalid/unsupported values are preserved in the archive, reported, and never executed silently. Config schema is versioned and parsed without launching models or registering hotkeys.

## Exhaustive current-key disposition

| V1 key (source line) | Verdict | V2 destination | UI location | Rule |
|---|---|---|---|---|
| `show_welcome_on_startup` (223) | KEEP | `general.show_welcome` | General | Preserve Boolean. |
| `chat_thinking_enabled` (225) | DROP runtime | `migration.legacy` | Chat | Archive; reasoning remains server-disabled by existing policy. |
| `startup_on_login` (226) | TRANSFORM | `general.startup_requested` | General | Preserve preference, do not register startup during side-by-side trial. |
| `llama_server_path` (229) | TRANSFORM | `backend.executable` | Models | Remap only positively identified old bundled path; preserve custom path; missing path visible. |
| `backend_mode` (232) | TRANSFORM | `backend.preference` | Models | Auto/CUDA/CPU on Windows; Auto/Metal/CPU on Mac. Preserve unavailable preference as inactive with reason. |
| `model_path` (233) | KEEP | `models.correction.path` | Models | Preserve missing paths, mark unavailable; no silent substitute. |
| `server_host` (235) | TRANSFORM | `backend.bind` | Models / advanced | 127.0.0.1 only; incompatible imported address archived and reported. |
| `server_port` (236) | KEEP | `backend.port` | Models / advanced | Validate integer 1..65535; imported explicit value is fixed; fresh profile Auto; collisions visible. |
| `context_size_auto` (237) | KEEP | `models.shared_hardware.context_size_auto` | Models / advanced | Preserve requested value and distinguish effective/capability state. |
| `context_size` (238) | KEEP | `models.shared_hardware.context_size` | Models / advanced | Preserve requested value and distinguish effective/capability state. |
| `gpu_layers` (239) | TRANSFORM | `models.shared_hardware.gpu_layers` | Models / advanced | 999/99 legacy full-offload sentinels become Auto with visible report; other explicit counts preserved. Never infer runtime VRAM fit. |
| `threads` (240) | KEEP | `models.shared_hardware.threads` | Models / advanced | Preserve requested value and distinguish effective/capability state. |
| `batch_size` (241) | KEEP | `models.shared_hardware.batch_size` | Models / advanced | Preserve requested value and distinguish effective/capability state. |
| `ubatch_size` (242) | KEEP | `models.shared_hardware.ubatch_size` | Models / advanced | Preserve requested value and distinguish effective/capability state. |
| `flash_attn` (243) | TRANSFORM | `models.shared_hardware.flash_attn` | Models / advanced | V1 Boolean true=>On, false=>Off; new default Auto. Unsupported request visible, no silent success. |
| `kv_cache_type_k` (244) | KEEP | `models.shared_hardware.kv_cache_type_k` | Models / advanced | Preserve requested value and distinguish effective/capability state. |
| `kv_cache_type_v` (245) | KEEP | `models.shared_hardware.kv_cache_type_v` | Models / advanced | Preserve requested value and distinguish effective/capability state. |
| `mtp_enabled` (246) | KEEP | `models.shared_hardware.mtp_enabled` | Models / advanced | Preserve requested value and distinguish effective/capability state. |
| `mtp_max_draft` (247) | KEEP | `models.shared_hardware.mtp_max_draft` | Models / advanced | Preserve requested value and distinguish effective/capability state. |
| `mtp_min_draft` (248) | KEEP | `models.shared_hardware.mtp_min_draft` | Models / advanced | Preserve requested value and distinguish effective/capability state. |
| `mtp_p_min` (249) | KEEP | `models.shared_hardware.mtp_p_min` | Models / advanced | Preserve requested value and distinguish effective/capability state. |
| `temperature` (250) | TRANSFORM | `inference.base_sampling.temperature` | Models / advanced | Preserve. Chat sampling stays independent with shared model; correction has explicit effective snapshot. |
| `top_k` (251) | TRANSFORM | `inference.base_sampling.top_k` | Models / advanced | Preserve. Chat sampling stays independent with shared model; correction has explicit effective snapshot. |
| `top_p` (252) | TRANSFORM | `inference.base_sampling.top_p` | Models / advanced | Preserve. Chat sampling stays independent with shared model; correction has explicit effective snapshot. |
| `min_p` (253) | TRANSFORM | `inference.base_sampling.min_p` | Models / advanced | Preserve. Chat sampling stays independent with shared model; correction has explicit effective snapshot. |
| `correction_temperature` (257) | TRANSFORM | `writing.sampling.temperature` | Writing / advanced | LIVE override wins over unprefixed value; retain, then use baseline if absent. |
| `correction_top_k` (258) | TRANSFORM | `writing.sampling.top_k` | Writing / advanced | LIVE override wins over unprefixed value; retain, then use baseline if absent. |
| `correction_top_p` (259) | TRANSFORM | `writing.sampling.top_p` | Writing / advanced | LIVE override wins over unprefixed value; retain, then use baseline if absent. |
| `correction_min_p` (260) | TRANSFORM | `writing.sampling.min_p` | Writing / advanced | LIVE override wins over unprefixed value; retain, then use baseline if absent. |
| `seed` (261) | TRANSFORM | `inference.base_sampling.seed` | Models / advanced | Preserve. Chat sampling stays independent with shared model; correction has explicit effective snapshot. |
| `typical_p` (262) | TRANSFORM | `inference.base_sampling.typical_p` | Models / advanced | Preserve. Chat sampling stays independent with shared model; correction has explicit effective snapshot. |
| `tfs_z` (263) | DROP runtime | `migration.legacy` | None | Backend path does not send TFS-Z; archive value. |
| `mirostat` (264) | TRANSFORM | `inference.base_sampling.mirostat` | Models / advanced | Preserve. Chat sampling stays independent with shared model; correction has explicit effective snapshot. |
| `mirostat_tau` (265) | TRANSFORM | `inference.base_sampling.mirostat_tau` | Models / advanced | Preserve. Chat sampling stays independent with shared model; correction has explicit effective snapshot. |
| `mirostat_eta` (266) | TRANSFORM | `inference.base_sampling.mirostat_eta` | Models / advanced | Preserve. Chat sampling stays independent with shared model; correction has explicit effective snapshot. |
| `repeat_penalty` (267) | TRANSFORM | `inference.base_sampling.repeat_penalty` | Models / advanced | Preserve. Chat sampling stays independent with shared model; correction has explicit effective snapshot. |
| `frequency_penalty` (268) | TRANSFORM | `inference.base_sampling.frequency_penalty` | Models / advanced | Preserve. Chat sampling stays independent with shared model; correction has explicit effective snapshot. |
| `presence_penalty` (269) | TRANSFORM | `inference.base_sampling.presence_penalty` | Models / advanced | Preserve. Chat sampling stays independent with shared model; correction has explicit effective snapshot. |
| `rope_freq_base` (270) | KEEP | `models.shared_hardware.rope_freq_base` | Models / advanced | Preserve requested value and distinguish effective/capability state. |
| `rope_freq_scale` (271) | KEEP | `models.shared_hardware.rope_freq_scale` | Models / advanced | Preserve requested value and distinguish effective/capability state. |
| `parallel` (272) | KEEP | `models.shared_hardware.parallel` | Models / advanced | Preserve explicit slot count (new default 1); correction chunks stay sequential; derive actual per-slot capacity. |
| `threads_batch` (273) | KEEP | `models.shared_hardware.threads_batch` | Models / advanced | Preserve requested value and distinguish effective/capability state. |
| `keep_model_loaded` (274) | KEEP | `models.correction.keep_loaded` | Models | Preserve. `false` releases the correction backend after `idle_seconds` unused. |
| `idle_timeout_seconds` (275) | KEEP | `models.correction.idle_seconds` | Models / advanced | Preserve the period. V2 accepts 30–86400 seconds; an imported value outside that range is clamped at runtime and published clamped. |
| `cache_prompt` (276) | KEEP | `inference.cache_prompt` | Models / advanced | Preserve; shared unless an explicit legacy chat_cache_prompt exists. |
| `recent_models` (277) | TRANSFORM | `models.recents` | Models | Preserve ordered unique paths including missing entries labeled unavailable; no filesystem deletion. |
| `chat_model_path` (279) | KEEP | `models.chat.path` | Chat | Preserve even if separate model disabled. |
| `chat_use_separate_model` (280) | KEEP | `models.chat.separate` | Chat | Preserve Boolean; unused overrides remain stored. |
| `chat_keep_loaded` (281) | KEEP | `models.chat.keep_loaded` | Chat | Independent lifecycle preference for a separate Chat backend; an inherited Chat shares the correction clock. |
| `chat_idle_timeout_seconds` (282) | KEEP | `models.chat.idle_seconds` | Chat / advanced | Independent lifecycle preference. V2 accepts 30–86400 seconds; clamped at runtime like the correction period. |
| `chat_context_size_auto` (283) | TRANSFORM | `models.chat.hardware_overrides.context_size_auto` | Chat / advanced | Store explicit imported override even while inactive. Preserve requested value and distinguish effective/capability state. |
| `chat_context_size` (284) | TRANSFORM | `models.chat.hardware_overrides.context_size` | Chat / advanced | Store explicit imported override even while inactive. Preserve requested value and distinguish effective/capability state. |
| `chat_gpu_layers` (285) | TRANSFORM | `models.chat.hardware_overrides.gpu_layers` | Chat / advanced | Store explicit imported override even while inactive. 999/99 legacy full-offload sentinels become Auto with visible report; other explicit counts preserved. Never infer runtime VRAM fit. |
| `chat_threads` (286) | TRANSFORM | `models.chat.hardware_overrides.threads` | Chat / advanced | Store explicit imported override even while inactive. Preserve requested value and distinguish effective/capability state. |
| `chat_batch_size` (287) | TRANSFORM | `models.chat.hardware_overrides.batch_size` | Chat / advanced | Store explicit imported override even while inactive. Preserve requested value and distinguish effective/capability state. |
| `chat_ubatch_size` (288) | TRANSFORM | `models.chat.hardware_overrides.ubatch_size` | Chat / advanced | Store explicit imported override even while inactive. Preserve requested value and distinguish effective/capability state. |
| `chat_flash_attn` (289) | TRANSFORM | `models.chat.hardware_overrides.flash_attn` | Chat / advanced | Store explicit imported override even while inactive. V1 Boolean true=>On, false=>Off; new default Auto. Unsupported request visible, no silent success. |
| `chat_kv_cache_type_k` (290) | TRANSFORM | `models.chat.hardware_overrides.kv_cache_type_k` | Chat / advanced | Store explicit imported override even while inactive. Preserve requested value and distinguish effective/capability state. |
| `chat_kv_cache_type_v` (291) | TRANSFORM | `models.chat.hardware_overrides.kv_cache_type_v` | Chat / advanced | Store explicit imported override even while inactive. Preserve requested value and distinguish effective/capability state. |
| `chat_mtp_enabled` (292) | TRANSFORM | `models.chat.hardware_overrides.mtp_enabled` | Chat / advanced | Store explicit imported override even while inactive. Preserve requested value and distinguish effective/capability state. |
| `chat_mtp_max_draft` (293) | TRANSFORM | `models.chat.hardware_overrides.mtp_max_draft` | Chat / advanced | Store explicit imported override even while inactive. Preserve requested value and distinguish effective/capability state. |
| `chat_mtp_min_draft` (294) | TRANSFORM | `models.chat.hardware_overrides.mtp_min_draft` | Chat / advanced | Store explicit imported override even while inactive. Preserve requested value and distinguish effective/capability state. |
| `chat_mtp_p_min` (295) | TRANSFORM | `models.chat.hardware_overrides.mtp_p_min` | Chat / advanced | Store explicit imported override even while inactive. Preserve requested value and distinguish effective/capability state. |
| `chat_temperature` (296) | TRANSFORM | `chat.sampling.temperature` | Chat / advanced | Preserve. Chat sampling stays independent with shared model; correction has explicit effective snapshot. |
| `chat_top_k` (297) | TRANSFORM | `chat.sampling.top_k` | Chat / advanced | Preserve. Chat sampling stays independent with shared model; correction has explicit effective snapshot. |
| `chat_top_p` (298) | TRANSFORM | `chat.sampling.top_p` | Chat / advanced | Preserve. Chat sampling stays independent with shared model; correction has explicit effective snapshot. |
| `chat_min_p` (299) | TRANSFORM | `chat.sampling.min_p` | Chat / advanced | Preserve. Chat sampling stays independent with shared model; correction has explicit effective snapshot. |
| `chat_seed` (300) | TRANSFORM | `chat.sampling.seed` | Chat / advanced | Preserve. Chat sampling stays independent with shared model; correction has explicit effective snapshot. |
| `chat_typical_p` (301) | TRANSFORM | `chat.sampling.typical_p` | Chat / advanced | Preserve. Chat sampling stays independent with shared model; correction has explicit effective snapshot. |
| `chat_tfs_z` (302) | DROP runtime | `migration.legacy` | None | Backend path does not send TFS-Z; archive value. |
| `chat_mirostat` (303) | TRANSFORM | `chat.sampling.mirostat` | Chat / advanced | Preserve. Chat sampling stays independent with shared model; correction has explicit effective snapshot. |
| `chat_mirostat_tau` (304) | TRANSFORM | `chat.sampling.mirostat_tau` | Chat / advanced | Preserve. Chat sampling stays independent with shared model; correction has explicit effective snapshot. |
| `chat_mirostat_eta` (305) | TRANSFORM | `chat.sampling.mirostat_eta` | Chat / advanced | Preserve. Chat sampling stays independent with shared model; correction has explicit effective snapshot. |
| `chat_repeat_penalty` (306) | TRANSFORM | `chat.sampling.repeat_penalty` | Chat / advanced | Preserve. Chat sampling stays independent with shared model; correction has explicit effective snapshot. |
| `chat_frequency_penalty` (307) | TRANSFORM | `chat.sampling.frequency_penalty` | Chat / advanced | Preserve. Chat sampling stays independent with shared model; correction has explicit effective snapshot. |
| `chat_presence_penalty` (308) | TRANSFORM | `chat.sampling.presence_penalty` | Chat / advanced | Preserve. Chat sampling stays independent with shared model; correction has explicit effective snapshot. |
| `chat_rope_freq_base` (309) | TRANSFORM | `models.chat.hardware_overrides.rope_freq_base` | Chat / advanced | Store explicit imported override even while inactive. Preserve requested value and distinguish effective/capability state. |
| `chat_rope_freq_scale` (310) | TRANSFORM | `models.chat.hardware_overrides.rope_freq_scale` | Chat / advanced | Store explicit imported override even while inactive. Preserve requested value and distinguish effective/capability state. |
| `chat_parallel` (311) | TRANSFORM | `models.chat.hardware_overrides.parallel` | Chat / advanced | Store explicit imported override even while inactive. Preserve explicit slot count (new default 1); correction chunks stay sequential; derive actual per-slot capacity. |
| `chat_threads_batch` (312) | TRANSFORM | `models.chat.hardware_overrides.threads_batch` | Chat / advanced | Store explicit imported override even while inactive. Preserve requested value and distinguish effective/capability state. |
| `hotkeys` (314) | TRANSFORM | `shortcuts.bindings` | Shortcuts | Stable IDs; preserve shortcut/action/task/custom prompt; invalid/conflicting entries inactive with reason; transactional registration. |
| `system_prompt` (320) | KEEP | `writing.additional_instructions` | Writing / advanced | Preserve text; immutable protection/output contracts still apply. |
| `correction_method` (322) | DROP runtime | `migration.legacy` | None | One new pipeline; archive former route choice. |
| `use_native_daemon` (326) | DROP runtime | `migration.legacy` | None | Bridge absent. |
| `hotkey_host` (330) | DROP runtime | `migration.legacy` | None | One native owner. |
| `history_enabled` (332) | TRANSFORM | `history.requested_enabled` | General / History | V2 starts off until local-history choice; retain imported preference in report. |
| `history_consent_granted` (333) | TRANSFORM | `migration.legacy_history_consent` | General / History | Default true in V1 is not sufficient V2 opt-in; archive and ask once in onboarding. |
| `history_limit` (334) | KEEP | `history.limit` | General / History | Preserve positive integer; new default 200; preview trimming before applying a lower cap. |
| `large_doc_warning_words` (337) | KEEP | `writing.large_selection_warning_words` | Writing / advanced | Advisory confirmation only; never token-fit calculation or chunk threshold. |
| `protected_terms` (339) | KEEP | `writing.protected_terms` | Writing | Preserve every term; escaped literal longest-match and original matched bytes; no silent truncation to 200. |
| `streaming_strength` (343) | TRANSFORM | `writing.default_task` | Writing | Preserve task identity/name mapping; rename obsolete key. |
| `custom_templates` (345) | TRANSFORM | `writing.templates` | Writing | Preserve ALL user rows including My Style, grammar/json_schema and unknown fields in archive; built-ins matched by exact known content/version. |
| `chat_mode` (347) | KEEP | `chat.session_mode` | Chat | conversation or single; invalid value archived with visible default. |
| `correction_modes` (350) | TRANSFORM | `writing.tasks` | Writing | Stable built-in/custom IDs, names/prompts/enabled/grammar/schema kept; only removed semantic guard fields inactive. |
| `has_shown_tray_osd` (live only) | DROP runtime | `migration.legacy` | None | V2 has its own onboarding state. |
| `patch_chunk_size` (live only) | DROP runtime | `migration.legacy` | None | Old word caps removed; preserve source archive only. |

## V2 lifecycle leaves and runtime meaning

`models.correction.autoload` is a V2 leaf with no V1 source. It is `true` on a fresh profile and
offers two choices: load the correction model when Stet starts, or wait for the first shortcut and
load through the existing `load_on_capture` path. `STET_VERIFY=1` suppresses the startup load.

The three lifecycle leaves are policy, not a scheduler in the UI. A clock belongs to a loaded
process: it starts when the backend becomes `Ready`, restarts on use, and restarts when the policy
changes. An open proof defers release without pausing the clock. A separate Chat backend has its
own clock and controls; a Chat that inherits the correction model shares that process and clock
and shows no duplicate controls. Manual Unload and Restart stop both backends.

Path writers (`paths_set`, `chat_model_set`, `recents_use`) update only the path leaves, so these
lifecycle values survive a file change instead of being reset with the scope object.

## Legacy/dynamic keys and nested data

Literal-call AST inspection found no additional top-level live key beyond `has_shown_tray_osd` and old welcome shortcut keys; `mode`, `strength`, `_src`, `shortcut` and `custom_prompt` are nested binding fields, not new top-level settings. Dynamic `_get_param` prefixes require the following explicit handling. Implementation must rerun coverage against its exact source snapshot; a new key fails map coverage until classified.

| Source | Rule |
|---|---|
| `ac_same_as_chat`, `ac_model_path` | Apply V1 documented legacy model mapping only if current model keys absent; modern keys win. Preserve originals in report. |
| `correction_mode` numeric | Map 0 to spelling and 1 to full default task only when modern default absent; do not restore old pipeline route. |
| `hotkey`, `silent_hotkey`, `silent_strength` | Materialize tuples only when `hotkeys` absent; modern list wins. |
| `chat_correction_temperature/top_k/top_p/min_p` | If present, preserve in explicit chat-model transformation sampling override; never confuse with ordinary answering sampling. Their dynamic lookup is documented at `model_manager.py:2191-2193`. |
| `chat_cache_prompt` and dynamically prefixed supported engine key | Preserve explicit chat override by the matching base rule; unknown keys archive only. |
| `hotkeys[].mode/strength/custom_prompt/_src` | Map panel/silent and task/custom prompt; `_src` bridge provenance becomes inactive metadata. |
| `correction_modes[].hallucination_threshold`, profile ratio fields | Drop runtime; original archive retained. |
| template/task `grammar`, `json_schema` | Preserve content; validate and capability-gate. If both present, mark conflict and require editing rather than guessing precedence. |
| My Style / customized built-in-name template | Keep as ordinary template. No name-based deletion or prompt overwrite. |
| old Write Like You sample fields | Archive-only; created template remains live. |
| all otherwise unknown keys/row fields | Preserve in original import archive/report; no executable behavior, no silent deletion. |

## Storage and migration transaction

Windows installed V2 profile: `%LOCALAPPDATA%/Stet/V2/`; binaries: `%LOCALAPPDATA%/Programs/StetV2/versions/<version>/`. Mac profile: `~/Library/Application Support/Stet/V2/`; logs: `~/Library/Logs/Stet/V2/`; caches/download staging: `~/Library/Caches/Stet/V2/`. Explicit portable profile is opt-in; development default is `std v2/.runtime/` and never discovers/imports a profile silently.

V1 Windows source path is its selected installation/runtime root `config.json` and `history.jsonl`; current checkout root is one candidate, not a machine-wide universal path. V1 Mac normal path is `~/Library/Application Support/Stet/`. Ask the user to select among multiple discovered profiles during onboarding; retain exact source path and hash in private migration metadata.

V2 files: `config.v2.json`, `history.v2.jsonl`, `migration/<import-id>/source-config.json`, optional opted-in `source-history.jsonl`, and `report.json`. Archive creation itself contains personal configuration; keep it in the user's profile and out of support exports by default. If history is declined, do not copy its text into an archive. No model weights copied by importer; preserve references. Use temporary sibling writes, flush, atomic replace and a completion marker only after all outputs succeed; interrupted staging remains recoverable. Idempotency keys include source profile identity, schema and record IDs/content digest held privately; never log content hashes. Automatic import happens once. Later explicit re-import previews changes; V2 edits win unless the user chooses replacement.

History v2 record contract: schema_version, stable id, timestamp, task_id, delivery_state (generated/copied/attempted/verified/uncertain/failed/legacy_unknown), original, corrected, optional coarse target app, undone. Update by atomic bounded-file rewrite; no V1-incompatible shared tombstones. Missing/corrupt lines are quarantined with line/reason counts; valid records survive. Preserve imported `undone` flags but never issue undo tokens. A text record is written only with history enabled and consent; no record for empty or identical no-op. Delivery transitions update the same record ID. Failed/incomplete outputs never acquire a verified status.

Disabling history stops recording and leaves existing records visible. Clear-history is an explicit operation that empties V2 history and RAM undo; it does not erase V1 history or migration archives without separately selected cleanup. Retention-cap pruning and log rotation are product data policies, not permission for an implementation agent to delete workspace files. Backups/archives survive until explicit cleanup approval.

## Required migration evidence

- Coverage: all source defaults, live-only, legacy and dynamic supported keys classified; no duplicate destination collision without explicit precedence.
- Value preservation and per-key transforms, nested custom templates/modes/grammar, differing shared/chat hardware and sampling, absent/invalid/missing model paths.
- Interrupted import, corrupt JSON/history, unknown future schema, full disk/read-only directory, write failure and idempotence; V1 hashes unchanged.
- V1→V2→V1→V2 including history clear and verified V2 undo. No V2 write to V1 history; reopening V1 retains its own settings/history.
- Hotkey conflict visible, startup preference stored but not registered during trial, no V1 process termination; new schema downgrade refuses write and keeps profile recoverable.

## Surface coverage outside config keys

Writing owns protected terms, built-in/custom modes and template editor; Shortcuts owns each binding's key/action/task. Models owns backend/executable/model/recents/load/unload, requested/effective hardware and advanced samplers; Chat owns session mode and separate-model overrides, with inheritance explained. General owns startup/welcome/history. About & Diagnostics owns Support, version/update, logs and redacted export. Tray mirrors actions rather than inventing independent settings. Review and History preserve selectable reading surfaces, contextual word actions, copy/recovery and truthful undo eligibility. The UI sample's visuals are not changed by this map.

## Verified against V1 source c220ed6d (2026-10-17)

Status: add-only correction section, appended 2026-10-17 under the Package 7 audit
(`docs/evidence/v1-import-audit-2026-10-17/REPORT-v1-import-audit-2026-10-17.md`). Nothing above is
rewritten or deleted. **Where this section and an earlier row disagree, this section supersedes the
earlier row explicitly**, and only for the facts named here: the keys, verdicts and destinations above
still stand. Verified by AST scan of the on-disk V1 tree at commit `c220ed6d86051ba0a1908dea7120a7e895f9696a`
(43 production files, 94 `DEFAULT_CONFIG` keys, 0 unmapped, 0 wrong line citations) plus
re-implementations of V1's merge and `_get_param` functions; see `key-table.md` and
`probes.json` in that directory.

| Earlier row | Correction (supersedes) |
|---|---|
| `backend_mode` (232) — "Auto/CUDA/CPU on Windows; Auto/Metal/CPU on Mac" | V1 accepts only `auto`, `metal`, `cpu` (`stet/llm/backend_manager.py:29`); any other value raises `BackendError` (`:636`). The control exists only on macOS (`stet/ui/settings_pages.py:303`), and on non-macOS the value is inert (`backend_manager.py:643-650`). **There is no CUDA value in this revision.** Import: accept only the three, keep it inactive with a reason where it cannot act, archive anything else and never execute it. |
| `flash_attn` (243), `chat_flash_attn` (289) — "V1 Boolean true=>On, false=>Off" | V1 sends `"--flash-attn", "auto" if flash_attn else "off"` (`stet/llm/model_manager.py:789-790`), and V2 adds a CPU-fallback forced-off path (`:1285-1307`). **There is no V1 "On" state.** Import `true` as "request flash attention where the backend supports it" (Auto) and `false` as Off; report the V1 provenance rather than claiming a forced setting. |
| Dynamic row `chat_correction_temperature/top_k/top_p/min_p` — "preserve in explicit chat-model transformation sampling override" | These keys are **also** the correction-sampling values used by the chat model manager, because `_get_param` tests membership in `DEFAULT_CONFIG` (`stet/llm/model_manager.py:362-369`) and `chat_correction_*` is not a default key, so the lookup falls through to the unprefixed `correction_*` value (`:2194-2208`). Import them into the chat transformation sampling group **and** preserve that provenance; never fold them into chat answering sampling. |
| `gpu_layers` (239), `chat_gpu_layers` (285) — "999/99 legacy full-offload sentinels become Auto" | V1 has **no sentinel branch**: the number is passed to `--n-gpu-layers` (`stet/llm/model_manager.py:777-778`) and clamped to the model layer count by `suggest_gpu_layers` (`stet/llm/utils.py:332-394`). Converting 999/99 to Auto is a **V2 policy transform, not a V1 sentinel conversion**; the importer preserves the raw V1 number in provenance and reports that Auto came from V2 policy. |
| `has_shown_tray_osd`, `patch_chunk_size` labelled "(live only)" | `has_shown_tray_osd` is live but is not a `DEFAULT_CONFIG` key (`stet/core/app.py:2710-2711`). `patch_chunk_size` has **no consumer at all** in this revision; it persists only because V1 re-saves unknown merged keys (`stet/core/config.py:118-125, 391-429`). Both must be archived and reported, never executed. |
| `correction_modes` (350) — nested row fields incl. `hallucination_threshold` "Drop runtime" | The threshold **is** live in V1: the config row is authoritative for the divergence guard (`stet/llm/model_manager.py:1532-1544, 2055-2066`), and drifted built-in values are reset on load (`stet/core/config.py:41-107`). V2 still drops runtime semantic guards by policy, but the import must archive each stored threshold, preserve the stored body verbatim (never apply the V1 drift reset), and report it as inert legacy data. |

Two further facts the rows above do not state, recorded here so the importer is not guessed from them:

1. **Built-in identity needs a set of known versions, not one body.** V1 itself rewrites stored bodies at
   load — old Rewrite & Polish mode bodies (`config.py:308-313`), the old Spelling Only prefixes
   (`:315-324`), any body carrying `RULES (non-negotiable):` or `EXAMPLES:` (`:333-341`),
   the old rewrite-polish template body and emoji-bearing template names (`:232-296`). A row whose
   body matches none of the known versions is user content and must be preserved verbatim even when its
   display name equals a built-in name.
2. **Protected terms were truncated by V1.** `build_user_protection_re` keeps `terms[:200]` and
   60 characters per term (`stet/core/text_utils.py:44-61`). The KEEP rule above ("preserve every term")
   is therefore a V2 requirement, not a description of V1: the importer preserves all terms and reports
   which ones V1 could not have applied.