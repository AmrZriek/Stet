# MIGRATION-MAP vs actual V1 source - machine cross-check

- V1 root: `D:\Projects\Software\Stet`
- Map: `docs/contracts/MIGRATION-MAP.md`
- Scanner output: `v1-key-scan.json` (43 production Python files, 572 literal key hits, 32 dynamic key sites)
- Mapped table rows: 96; DEFAULT_CONFIG literal keys: 94

## A. Map rows whose cited constants.py line does not hold the key

Each map row cites `(N)` = the line in `stet/constants.py`. Verified against the real file.

| map row | map line | cited line | actual key line | status |
|---|---|---|---|---|
| (none) | | | | all cited line numbers match |

## B. DEFAULT_CONFIG keys with no mapping row

- (none)

## C. Map rows whose key is NOT a literal DEFAULT_CONFIG key

| key | verdict | map line | consumer sites seen |
|---|---|---|---|
| `has_shown_tray_osd` | DROP runtime | 105 | stet/core/app.py:2710, stet/core/app.py:2711 |
| `patch_chunk_size` | DROP runtime | 106 | **none** |

## D. DEFAULT_CONFIG keys never read or written through a config receiver

Note: `chat_*` keys are resolved indirectly by `_get_param`'s `chat_` prefix, so this
table alone under-counts. Rows marked *prefix-resolved* are reachable that way.

| key | read sites | write sites | note |
|---|---|---|---|
| `chat_mtp_p_min` | 0 | 0 | *prefix-resolved via `_get_param`* |
| `chat_thinking_enabled` | 0 | 0 | *prefix-resolved via `_get_param`* |

## E. Config-surface keys read/written but absent from DEFAULT_CONFIG (dynamic/legacy)

| key | read sites (file:line) | write sites | in map? |
|---|---|---|---|
| `ac_model_path` | stet/core/config.py:155 | stet/core/config.py:161 | **NO** |
| `ac_same_as_chat` | stet/core/config.py:151 | stet/core/config.py:160 | **NO** |
| `correction_mode` | - | stet/core/config.py:167 | **NO** |
| `has_shown_tray_osd` | stet/core/app.py:2710 | stet/core/app.py:2711 | yes |
| `hotkey` | stet/ui/welcome_window.py:348 | stet/core/config.py:179 | **NO** |
| `silent_hotkey` | stet/ui/welcome_window.py:349 | stet/core/config.py:180 | **NO** |
| `silent_strength` | - | stet/core/config.py:181 | **NO** |

## F. Dynamic (non-literal) config-key access sites

| file:line | kind | key expression |
|---|---|---|
| stet/core/app.py:2010 | read:get | `legacy_key` |
| stet/core/config.py:489 | read:get | `key` |
| stet/llm/model_manager.py:368 | read:get | `prefixed_key` |
| stet/llm/model_manager.py:369 | read:get | `key` |
| stet/llm/model_manager.py:568 | read:get | `self.model_path_key` |
| stet/llm/model_manager.py:611 | read:get | `self.model_path_key` |
| stet/llm/model_manager.py:2468 | read:get | `self.keep_loaded_key` |
| stet/llm/model_manager.py:2474 | read:get | `self.idle_timeout_key` |

## G. Map prose citations of source ranges - existence / length check

| cited range | exists | file lines | note |
|---|---|---|---|
| `stet/constants.py:221-407` | yes | 427 |  |
| `stet/core/config.py:136-220` | yes | 507 |  |
| `stet/llm/model_manager.py:362-369,673-836,2194-2224,2440-2457` | yes | 2477 |  |
| `stet/ui/settings.py:972-1054,1147-1149` | yes | 1198 |  |

