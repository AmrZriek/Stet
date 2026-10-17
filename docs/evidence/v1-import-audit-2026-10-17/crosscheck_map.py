#!/usr/bin/env python3
"""Package 7 audit step 2: cross-check MIGRATION-MAP.md against the real V1 source.

Inputs (read-only): ../v1-key-scan.json + docs/contracts/MIGRATION-MAP.md
Writes: map-crosscheck.md next to this script.
"""
import json
import re
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
V1 = Path(r"D:\Projects\Software\Stet")
MAP = HERE.parents[2] / "docs" / "contracts" / "MIGRATION-MAP.md"
SCAN = HERE / "v1-key-scan.json"

CFG_RECV = ("cfg", "config", "saved", "_cfg")

def is_cfg_receiver(recv: str) -> bool:
    r = recv.replace(" ", "")
    return any(t in r for t in CFG_RECV) and ("self" in r or r in ("cfg", "config", "_cfg", "saved"))

def is_config_hit(u) -> bool:
    # _get_param is the config accessor for the LLM managers (dynamic chat_ prefix).
    return is_cfg_receiver(u["receiver"]) or u["kind"].endswith("_get_param")

def main():
    scan = json.loads(SCAN.read_text(encoding="utf-8"))
    defaults = scan["defaults"]["default_config"]
    dkeys = {d["key"]: d for d in defaults}
    usage = scan["usage"]
    cfg_usage = [u for u in usage if is_config_hit(u)]
    reads = {}
    writes = {}
    for u in cfg_usage:
        if u["kind"].startswith("read"):
            reads.setdefault(u["key"], []).append(u)
        elif u["kind"].startswith("write"):
            writes.setdefault(u["key"], []).append(u)

    text = MAP.read_text(encoding="utf-8")
    rows = []
    for ln, line in enumerate(text.splitlines(), 1):
        m = re.match(r"^\|\s*`([^`]+)`\s*(?:\(([^)]*)\))?\s*\|([^|]*)\|([^|]*)\|([^|]*)\|(.*)\|\s*$", line)
        if m:
            rows.append({
                "map_line": ln,
                "key": m.group(1).strip(),
                "line_ref": (m.group(2) or "").strip(),
                "verdict": m.group(3).strip(),
                "dest": m.group(4).strip().strip("`"),
                "ui": m.group(5).strip(),
                "rule": m.group(6).strip(),
            })
    mapkeys = {r["key"]: r for r in rows}

    out = []
    A = out.append
    A("# MIGRATION-MAP vs actual V1 source - machine cross-check")
    A("")
    A(f"- V1 root: `{scan['v1_root']}`")
    A("- Map: `docs/contracts/MIGRATION-MAP.md`")
    A(f"- Scanner output: `v1-key-scan.json` ({len(scan['python_files'])} production Python files, "
      f"{len(scan['usage'])} literal key hits, {len(scan['dynamic_sites'])} dynamic key sites)")
    A(f"- Mapped table rows: {len(rows)}; DEFAULT_CONFIG literal keys: {len(dkeys)}")
    A("")

    A("## A. Map rows whose cited constants.py line does not hold the key")
    A("")
    A("Each map row cites `(N)` = the line in `stet/constants.py`. Verified against the real file.")
    A("")
    A("| map row | map line | cited line | actual key line | status |")
    A("|---|---|---|---|---|")
    bad_lines = 0
    for r in rows:
        d = dkeys.get(r["key"])
        cited = r["line_ref"]
        if d is None or not cited.isdigit():
            continue
        actual = d["line"]
        status = "OK" if int(cited) == actual else "STALE"
        if status == "STALE":
            bad_lines += 1
            A(f"| `{r['key']}` | {r['map_line']} | {cited} | {actual} | **{status}** |")
    if bad_lines == 0:
        A("| (none) | | | | all cited line numbers match |")
    A("")

    A("## B. DEFAULT_CONFIG keys with no mapping row")
    A("")
    missing = [k for k in dkeys if k not in mapkeys]
    if missing:
        for k in sorted(missing):
            A(f"- `{k}` (line {dkeys[k]['line']}, default `{dkeys[k]['value_repr']}`)")
    else:
        A("- (none)")
    A("")

    A("## C. Map rows whose key is NOT a literal DEFAULT_CONFIG key")
    A("")
    notdefault = [r for r in rows if r["key"] not in dkeys]
    if notdefault:
        A("| key | verdict | map line | consumer sites seen |")
        A("|---|---|---|---|")
        for r in notdefault:
            sites = [f"{u['file']}:{u['line']}" for u in cfg_usage if u["key"] == r["key"]]
            A(f"| `{r['key']}` | {r['verdict']} | {r['map_line']} | {', '.join(sites) or '**none**'} |")
    else:
        A("- (none)")
    A("")

    A("## D. DEFAULT_CONFIG keys never read or written through a config receiver")
    A("")
    A("Note: `chat_*` keys are resolved indirectly by `_get_param`'s `chat_` prefix, so this")
    A("table alone under-counts. Rows marked *prefix-resolved* are reachable that way.")
    A("")
    A("| key | read sites | write sites | note |")
    A("|---|---|---|---|")
    for k in sorted(dkeys):
        if k in reads or k in writes:
            continue
        note = "*prefix-resolved via `@get_param`*" if k.startswith("chat_") else "**truly unconsumed**"
        note = note.replace("`@get_param`", "`_get_param`")
        A(f"| `{k}` | 0 | 0 | {note} |")
    A("")

    A("## E. Config-surface keys read/written but absent from DEFAULT_CONFIG (dynamic/legacy)")
    A("")
    A("| key | read sites (file:line) | write sites | in map? |")
    A("|---|---|---|---|")
    extra = sorted(set(reads) | set(writes))
    for k in extra:
        if k in dkeys:
            continue
        r = [f"{u['file']}:{u['line']}" for u in reads.get(k, [])][:6]
        w = [f"{u['file']}:{u['line']}" for u in writes.get(k, [])][:6]
        A(f"| `{k}` | {', '.join(r) or '-'} | {', '.join(w) or '-'} | {'yes' if k in mapkeys else '**NO**'} |")
    A("")

    A("## F. Dynamic (non-literal) config-key access sites")
    A("")
    A("| file:line | kind | key expression |")
    A("|---|---|---|")
    for d in scan["dynamic_sites"]:
        if is_cfg_receiver(d["receiver"]) or d["kind"].endswith("_get_param"):
            A(f"| {d['file']}:{d['line']} | {d['kind']} | `{d['key_expr']}` |")
    A("")

    A("## G. Map prose citations of source ranges - existence / length check")
    A("")
    A("| cited range | exists | file lines | note |")
    A("|---|---|---|---|")
    for m in sorted(set(re.findall(r"`(stet/[a-z_/]+\.py):([0-9,\-]+)`", text))):
        rel, rng = m
        p = V1 / rel
        n = len(p.read_text(encoding="utf-8").splitlines()) if p.exists() else 0
        note = ""
        nums = [int(x) for x in re.findall(r"\d+", rng)]
        if n and nums and max(nums) > n:
            note = f"**range exceeds file length {n}**"
        A(f"| `{rel}:{rng}` | {'yes' if p.exists() else '**missing**'} | {n or '-'} | {note} |")
    A("")

    (HERE / "map-crosscheck.md").write_text("\n".join(out) + "\n", encoding="utf-8")
    print("wrote map-crosscheck.md")
    print("defaults:", len(dkeys), "map rows:", len(rows), "unmapped defaults:", len(missing),
          "stale cited lines:", bad_lines, "map rows not in defaults:", len(notdefault))

if __name__ == "__main__":
    main()