#!/usr/bin/env python3
"""Package 7 audit: schema-only inspection of the real V1 profile in the checkout.

Reads the live D:\Projects\Software\Stet config.json / history.jsonl READ-ONLY and
prints ONLY structural facts (key names, types, counts, list shapes, hashes).
It never prints, stores or hashes any value, so no personal content enters the
report. V1 is not modified.
"""
import hashlib
import json
import sys
from collections import Counter
from pathlib import Path

V1 = Path(r"D:\Projects\Software\Stet")
cfg_path = V1 / "config.json"
hist_path = V1 / "history.jsonl"


def sha(p):
    h = hashlib.sha256()
    h.update(p.read_bytes())
    return h.hexdigest()


def type_name(v):
    if isinstance(v, bool):
        return "bool"
    if isinstance(v, (int, float)):
        return "number"
    if isinstance(v, str):
        return "str"
    if isinstance(v, list):
        return "list"
    if isinstance(v, dict):
        return "dict"
    if v is None:
        return "null"
    return type(v).__name__


def shape(v, depth=0):
    if isinstance(v, list):
        return {"kind": "list", "len": len(v), "item_types": sorted({type_name(i) for i in v})}
    if isinstance(v, dict):
        return {"kind": "dict", "keys": sorted(v)[:40]}
    return {"kind": type_name(v)}


out = {}
out["config"] = {
    "path": str(cfg_path),
    "exists": cfg_path.exists(),
    "sha256": sha(cfg_path) if cfg_path.exists() else None,
    "bytes": cfg_path.stat().st_size if cfg_path.exists() else 0,
}
cfg = json.loads(cfg_path.read_text(encoding="utf-8"))
out["config"]["top_level_key_count"] = len(cfg)
out["config"]["keys"] = sorted(cfg)
out["config"]["key_types"] = {k: type_name(v) for k, v in sorted(cfg.items())}
for k in ("hotkeys", "correction_modes", "custom_templates", "recent_models", "protected_terms"):
    if k in cfg:
        out["config"][f"shape_{k}"] = shape(cfg[k])
if isinstance(cfg.get("hotkeys"), list):
    out["config"]["hotkey_field_sets"] = [sorted(h) for h in cfg["hotkeys"] if isinstance(h, dict)]
if isinstance(cfg.get("correction_modes"), list):
    out["config"]["mode_field_sets"] = [sorted(m) for m in cfg["correction_modes"] if isinstance(m, dict)]
    out["config"]["mode_names"] = [m.get("name") for m in cfg["correction_modes"] if isinstance(m, dict)]
    out["config"]["mode_builtin_flags"] = [m.get("builtin") for m in cfg["correction_modes"] if isinstance(m, dict)]
if isinstance(cfg.get("custom_templates"), list):
    out["config"]["template_names"] = [t.get("name") for t in cfg["custom_templates"] if isinstance(t, dict)]
    out["config"]["template_field_sets"] = [sorted(t) for t in cfg["custom_templates"] if isinstance(t, dict)]

DEFAULT_KEYS = set(json.loads((V1 / "v2-default-keys.json").read_text())) if (V1 / "v2-default-keys.json").exists() else None

# history: structure only
h = {"path": str(hist_path), "exists": hist_path.exists()}
if hist_path.exists():
    raw = hist_path.read_bytes()
    h["sha256"] = hashlib.sha256(raw).hexdigest()
    h["bytes"] = len(raw)
    lines = raw.decode("utf-8", "replace").splitlines()
    h["line_count"] = len(lines)
    valid, corrupt, keysets = 0, 0, Counter()
    fields = Counter()
    for ln in lines:
        s = ln.strip()
        if not s:
            continue
        try:
            obj = json.loads(s)
        except Exception:
            corrupt += 1
            continue
        if not isinstance(obj, dict):
            corrupt += 1
            continue
        valid += 1
        fields[tuple(sorted(obj))] += 1
    h["valid_records"] = valid
    h["corrupt_lines"] = corrupt
    h["record_field_sets"] = [list(k) for k in fields]
    h["record_field_set_counts"] = {str(list(k)): v for k, v in fields.items()}
out["history"] = h

(HERE := Path(__file__).resolve().parent) / "_unused"
(HERE / "live-profile-schema.json").write_text(json.dumps(out, indent=2), encoding="utf-8")
print("wrote live-profile-schema.json")
print("config keys:", out["config"]["top_level_key_count"], "| history records:", out["history"]["valid_records"])