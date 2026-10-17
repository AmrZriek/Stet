#!/usr/bin/env python3
"""Package 7 audit: exhaustive key-surface scan of the read-only V1 source.

Read-only: opens V1 files for reading only, writes only to the evidence dir.
Re-derives the MIGRATION-MAP's claim ("literal-call AST inspection") against the
actual V1 revision instead of trusting the historical count.

Usage:  python audit_v1_keys.py <v1_root> <out_json>
"""
import ast
import hashlib
import json
import os
import sys
from pathlib import Path

WRITE_OPS = {"set", "pop", "setdefault", "update"}
GET_OPS = {"get", "getdefault"}
CONFIG_RECEIVERS = ("cfg", "config", "saved", "self.cfg", "self.config", "self._cfg",
                    "_cfg", "self.settings", "settings")


def receiver_key(node):
    """Best-effort textual receiver of a call/subscript, for provenance."""
    return ast.unparse(node)[:80]


class Collector(ast.NodeVisitor):
    def __init__(self, path, rel):
        self.path = path
        self.rel = rel
        self.hits = []          # (line, kind, key, receiver)
        self.dynamic = []       # (line, kind, receiver, argtext)

    def _str_key(self, node):
        if isinstance(node, ast.Constant) and isinstance(node.value, str):
            return node.value
        return None

    def visit_Call(self, node):
        f = node.func
        if isinstance(f, ast.Attribute) and f.attr in WRITE_OPS | GET_OPS:
            recv = receiver_key(f.value)
            if node.args:
                k = self._str_key(node.args[0])
                kind = ("write" if f.attr in WRITE_OPS else "read") + ":" + f.attr
                if k is not None:
                    self.hits.append([node.lineno, kind, k, recv])
                elif f.attr in GET_OPS and len(node.args) >= 2:
                    # .get(key_expr, default) with non-literal key -> dynamic
                    self.dynamic.append([node.lineno, kind, recv,
                                         ast.unparse(node.args[0])[:120]])
        # _get_param("key") / _get_param(key)
        if isinstance(f, ast.Attribute) and f.attr in ("_get_param", "_param"):
            if node.args:
                k = self._str_key(node.args[0])
                if k is not None:
                    self.hits.append([node.lineno, "read:_get_param", k, "self"])
                else:
                    self.dynamic.append([node.lineno, "read:_get_param", "self",
                                         ast.unparse(node.args[0])[:120]])
        self.generic_visit(node)

    def visit_Subscript(self, node):
        if isinstance(node.ctx, (ast.Load, ast.Store, ast.Del)) and isinstance(node.slice, ast.Constant) \
                and isinstance(node.slice.value, str):
            recv = receiver_key(node.value)
            if any(t in recv for t in CONFIG_RECEIVERS):
                kind = {ast.Load: "read:[]", ast.Store: "write:[]", ast.Del: "delete:[]"}[type(node.ctx)]
                self.hits.append([node.lineno, kind, node.slice.value, recv])
        self.generic_visit(node)

    def visit_Compare(self, node):
        # key in cfg / key not in saved
        for op, right in zip(node.ops, node.comparators):
            if isinstance(op, (ast.In, ast.NotIn)):
                recv = receiver_key(right)
                if any(t in recv for t in CONFIG_RECEIVERS):
                    left = node.left
                    if isinstance(left, ast.Constant) and isinstance(left.value, str):
                        self.hits.append([node.lineno, "read:in", left.value, recv])
        self.generic_visit(node)


def sha256(p):
    h = hashlib.sha256()
    with open(p, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def literal_keys_from_assign(tree, name):
    """Extract the literal dict keys of a module-level ASSIGN (DEFAULT_CONFIG)."""
    for node in tree.body:
        targets = []
        value = None
        if isinstance(node, ast.Assign):
            targets, value = node.targets, node.value
        elif isinstance(node, ast.AnnAssign):
            targets, value = [node.target], node.value
        if not value or not isinstance(value, ast.Dict):
            continue
        for t in targets:
            if isinstance(t, ast.Name) and t.id == name:
                out = []
                for k, v in zip(value.keys, value.values):
                    if isinstance(k, ast.Constant) and isinstance(k.value, str):
                        out.append({
                            "key": k.value,
                            "line": k.lineno,
                            "value_repr": ast.unparse(v)[:400],
                            "value_type": type(v).__name__,
                        })
                return out
    return None


def main():
    v1 = Path(sys.argv[1]).resolve()
    out = Path(sys.argv[2]).resolve()
    pkg = v1 / "stet"
    files = sorted(p for p in pkg.rglob("*.py") if "__pycache__" not in p.parts)
    report = {
        "v1_root": str(v1),
        "scanned_package": str(pkg),
        "python_files": [],
        "usage": [],
        "defaults": {},
        "dynamic_sites": [],
        "parse_errors": [],
    }
    consts = pkg / "constants.py"
    tree = ast.parse(consts.read_text(encoding="utf-8"), filename=str(consts))
    report["defaults"] = {
        "source": str(consts.relative_to(v1)).replace("\\", "/"),
        "sha256": sha256(consts),
        "default_config": literal_keys_from_assign(tree, "DEFAULT_CONFIG"),
        "default_templates_names": None,
    }
    tmpl = literal_keys_from_assign(tree, "DEFAULT_TEMPLATES")
    if tmpl:
        report["defaults"]["default_templates_names"] = [t["key"] for t in tmpl]

    for p in files:
        rel = str(p.relative_to(v1)).replace("\\", "/")
        try:
            src = p.read_text(encoding="utf-8")
            t = ast.parse(src, filename=str(p))
        except Exception as e:  # noqa: BLE001
            report["parse_errors"].append([rel, str(e)])
            continue
        report["python_files"].append({
            "path": rel, "bytes": p.stat().st_size, "sha256": sha256(p),
        })
        c = Collector(p, rel)
        c.visit(t)
        for line, kind, key, recv in c.hits:
            report["usage"].append({"file": rel, "line": line, "kind": kind,
                                    "key": key, "receiver": recv})
        for line, kind, recv, argtext in c.dynamic:
            report["dynamic_sites"].append({"file": rel, "line": line, "kind": kind,
                                            "receiver": recv, "key_expr": argtext})

    # Aggregate per key: which files read/write it
    agg = {}
    for u in report["usage"]:
        a = agg.setdefault(u["key"], {"read": [], "write": [], "other": []})
        bucket = "read" if u["kind"].startswith("read") else \
                 "write" if u["kind"].startswith("write") else "other"
        a[bucket].append(f'{u["file"]}:{u["line"]}')
    dflt = [d["key"] for d in report["defaults"]["default_config"] or []]
    report["aggregate"] = {
        "default_keys": dflt,
        "default_key_count": len(dflt),
        "used_keys": sorted(agg),
        "used_key_count": len(agg),
        "defaults_with_no_consumer": [k for k in dflt if k not in agg],
        "used_keys_not_in_defaults": [k for k in sorted(agg) if k not in dflt],
        "per_key": {k: {"read": agg[k]["read"], "write": agg[k]["write"]}
                    for k in sorted(agg)},
    }
    out.write_text(json.dumps(report, indent=2), encoding="utf-8")
    print(f"wrote {out}")
    print(f"default keys: {len(dflt)}")
    print(f"used keys: {len(agg)}")
    print("defaults with no consumer:", report["aggregate"]["defaults_with_no_consumer"])
    print("used keys not in DEFAULT_CONFIG:", report["aggregate"]["used_keys_not_in_defaults"])
    print("dynamic sites:", len(report["dynamic_sites"]))
    print("parse errors:", report["parse_errors"])


if __name__ == "__main__":
    main()
