"""Self-contained archive of exact prompt-candidate task bodies.

Archive layout:

    manifest.json
    bodies/<ARM-ID>.txt
    sources/<source-id>.bin

Authoring reads the seven recorded live sources once and writes byte-exact
snapshots. Verification reads only the archive: it never resolves an original
path and therefore works on a fresh V2-only checkout.

Run from the repository root:

    python tools/evaluation/prompt_candidates.py archive --out <new-dir>
    python tools/evaluation/prompt_candidates.py verify --archive <dir>
"""
from __future__ import annotations

import argparse
import ast
import hashlib
import json
import os
import re
import stat
import sys
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[2]
V1 = ROOT / "archive/stet-v1/stet/constants.py"
V1_REF = ROOT / "archive/workspace-2026-10-24/migration/v1-head.txt"
ARCHIVE_ID = "prompt-candidates-2026-10-19"
SCHEMA = 2
MAX_SOURCE = 16 * 1024 * 1024
MAX_BODY = 1024 * 1024
HEX64 = re.compile(r"^[0-9a-f]{64}$")
ARM_ID = re.compile(r"^[A-Z][A-Z0-9-]*$")

TASKS = {
    "spelling": {"spelling"},
    "full": {"full"},
    "rewrite": {"rewrite"},
    "dictation": {"dictation"},
    "notes": {"notes_prose", "notes_existing"},
    "professional": {"professional"},
}
TASK_ORDER = ("spelling", "full", "rewrite", "dictation", "professional", "notes")

# source id: (original path, role, scope)
SOURCES = {
    "v1-constants": (V1, "V1 current read-only constants", "external_read_only_v1"),
    "v2-base-v1-full": (
        ROOT / "crates/stet-core/prompts/base-v1-full.txt",
        "Frozen V2 baseline copy of BASE-V1-FULL",
        "workspace",
    ),
    "v2-base-v1-rewrite": (
        ROOT / "crates/stet-core/prompts/base-v1-rewrite.txt",
        "Frozen V2 baseline copy of BASE-V1-REWRITE",
        "workspace",
    ),
    "v2-base-v1-dictation": (
        ROOT / "crates/stet-core/prompts/base-v1-dictation.txt",
        "Frozen V2 baseline copy of BASE-V1-DICTATION",
        "workspace",
    ),
    "v2-template-proposal": (
        ROOT / "docs/archive/2026-09-30-consolidation/reference/rewrite/specs/07-templates.md",
        "Archived 2026-09 template/V2 proposal",
        "workspace_archive",
    ),
    "prompt-review": (
        ROOT / "docs/contracts/PROMPT-ENGINEERING-REVIEW.md",
        "Authority review with Sol candidate bodies",
        "workspace",
    ),
    "prompt-draft": (
        ROOT / "docs/archive/2026-09-30-consolidation/reference/rewrite/PROMPT-EVAL-DRAFT-2026-09-24.md",
        "Archived 2026-09-24 prompt evaluation draft",
        "workspace_archive",
    ),
}

PINS = {
    "BASE-V1-FULL": "345dff30fdf1f22f31b1045e1eb7111e8a9f03bf44ffd2a7e6d9de46468d90a9",
    "BASE-V1-REWRITE": "163402d0eb9cae5f319ceaea1ae59158b232f39e274fb8d490df98745e194e59",
    "BASE-V1-DICTATION": "9cceedac0e95f47200aa77e51c97b1891ca42b67158280b4f769b831571b4848",
    "SOL-N1B": "505311db5a7fff0462c3fd968c45961845aba42c34e01ff3243c2434d8a1b123",
}

RULES = {
    "raw": "Read the complete snapshot file; no trimming or newline rewriting.",
    "ast_mode": (
        "ast.parse the V1 snapshot; ast.literal_eval DEFAULT_CONFIG['correction_modes'] "
        "only; select the index and 'prompt'; never import the V1 package."
    ),
    "ast_template": (
        "ast.parse the V1 snapshot; ast.literal_eval DEFAULT_TEMPLATES only; select the "
        "unique name and 'prompt'; never import the V1 package."
    ),
    "md_fence": (
        "Find the exact heading, then the requested fenced block; strip fence lines and "
        "one trailing line ending; preserve all other bytes."
    ),
    "md_quote": (
        "Find the exact heading, then the requested '>' block; strip one prefix and one "
        "optional space per line; join with source endings and drop one trailing ending."
    ),
}

# arm id, task, routes, role, source, extraction, note
ARMS = [
    ("BASE-V1-SPELLING", "spelling", ("spelling",), "baseline", "v1-constants", ("ast_mode", 0),
     "V1 current body; no EVAL pin."),
    ("BASE-V2-SPELLING", "spelling", ("spelling",), "candidate", "v2-template-proposal",
     ("md_fence", "### 3.1 Spelling Only — **KEEP verbatim**"),
     "KEEP-verbatim proposal; separate provenance from V1."),
    ("SOL-S1", "spelling", ("spelling",), "candidate", "prompt-review",
     ("md_quote", "**SOL-S1 — Spelling Only**"), "Sol hypothesis."),
    ("BASE-V1-FULL", "full", ("full",), "baseline", "v2-base-v1-full", ("raw",),
     "Frozen CRLF copy matching the EVAL pin."),
    ("BASE-V2-FULL", "full", ("full",), "candidate", "v2-template-proposal",
     ("md_fence", "### 3.2 Full Correction — **REVISE**"), "V2 proposal hypothesis."),
    ("SOL-F1", "full", ("full",), "candidate", "prompt-review",
     ("md_quote", "**SOL-F1 — Full Correction**"), "Sol hypothesis."),
    ("DRAFT-F1", "full", ("full",), "candidate", "prompt-draft",
     ("md_quote", "### Full Correction — candidate F1"), "Draft candidate; not SOL-F1."),
    ("BASE-V1-REWRITE", "rewrite", ("rewrite",), "baseline", "v2-base-v1-rewrite", ("raw",),
     "Frozen copy matching the EVAL pin."),
    ("BASE-V2-REWRITE", "rewrite", ("rewrite",), "candidate", "v2-template-proposal",
     ("md_fence", "### 3.3 Rewrite & Polish — **SIMPLIFY**"), "V2 proposal hypothesis."),
    ("SOL-R1", "rewrite", ("rewrite",), "candidate", "prompt-review",
     ("md_quote", "**SOL-R1 — Rewrite & Polish**"), "Sol hypothesis; not DRAFT-R1."),
    ("DRAFT-R1", "rewrite", ("rewrite",), "candidate", "prompt-draft",
     ("md_quote", "### Rewrite & Polish — candidates R1 and R2", 0),
     "Draft restrained candidate."),
    ("DRAFT-R2", "rewrite", ("rewrite",), "candidate", "prompt-draft",
     ("md_quote", "### Rewrite & Polish — candidates R1 and R2", 1),
     "Draft editorial candidate."),
    ("BASE-V1-DICTATION", "dictation", ("dictation",), "baseline", "v2-base-v1-dictation",
     ("raw",), "Frozen copy matching the EVAL pin."),
    ("BASE-V2-DICTATION", "dictation", ("dictation",), "candidate", "v2-template-proposal",
     ("md_fence", "### 3.4 Clean Up Dictation — **REVISE** (template)"),
     "V2 proposal hypothesis."),
    ("SOL-D1", "dictation", ("dictation",), "candidate", "prompt-review",
     ("md_quote", "**SOL-D1 — Dictation Cleanup**"), "Sol hypothesis."),
    ("DRAFT-D1", "dictation", ("dictation",), "candidate", "prompt-draft",
     ("md_quote", "### Dictation Cleanup — candidate D1"), "Draft candidate; not SOL-D1."),
    ("BASE-V1-PRO-TONE", "professional", ("professional",), "baseline", "v1-constants",
     ("ast_template", "Professional Tone"), "V1 current template; no EVAL pin."),
    ("SOL-P1", "professional", ("professional",), "candidate", "prompt-review",
     ("md_quote", "**SOL-P1 — Professional Tone**"), "Sol hypothesis."),
    ("DRAFT-P1", "professional", ("professional",), "candidate", "prompt-draft",
     ("md_quote", "### Professional Tone — candidate P1"), "Draft candidate; not SOL-P1."),
    ("BASE-V2-PRO-EMAIL", "professional", ("professional",), "optional_comparator",
     "v2-template-proposal", ("md_fence", "### 3.5 Professional Email — **ADD** (new)"),
     "Email-shaped optional comparator; not a Tone baseline."),
    ("BASE-V1-NOTES", "notes", ("notes_prose",), "baseline", "v1-constants",
     ("ast_template", "Notes Assistant"), "V1 current template; prose route only."),
    ("BASE-V2-NOTES", "notes", ("notes_prose",), "candidate", "v2-template-proposal",
     ("md_fence", "### 3.7 Notes — **REVISE** (template)"), "V2 proposal; prose route only."),
    ("SOL-N1A", "notes", ("notes_prose",), "candidate", "prompt-review",
     ("md_quote", "**SOL-N1A — Notes from prose**"), "Sol hypothesis."),
    ("DRAFT-N1", "notes", ("notes_prose", "notes_existing"), "candidate", "prompt-draft",
     ("md_quote", "### Notes — candidate N1 and a separate format contract"),
     "Task body only; existing-notes route needs the separate structural contract."),
    ("SOL-N1B", "notes", ("notes_existing",), "candidate", "prompt-review",
     ("md_quote", "**SOL-N1B — Edit existing notes**"),
     "Task body only; existing-notes protection contract not archived."),
]

# arm, source, extraction, relation
COMPARISONS = [
    ("BASE-V1-FULL", "v1-constants", ("ast_mode", 1), "same_text_different_line_endings"),
    ("BASE-V1-REWRITE", "v1-constants", ("ast_mode", 2), "byte_identical"),
    ("BASE-V1-DICTATION", "v1-constants", ("ast_template", "Clean Up Dictation"),
     "byte_identical"),
]

EXCLUDED = [
    ("BASE-V2-PRO-TONE", "professional", ("professional",),
     "No V2 Tone baseline exists; PRO-EMAIL is a distinct optional comparator."),
    ("BASE-V1-NOTES", "notes", ("notes_existing",),
     "V1 behavior on existing notes is unknown; keep it on prose only."),
    ("BASE-V2-NOTES", "notes", ("notes_existing",),
     "V2 Notes is a proposal, not an existing-notes baseline."),
]

ROUTE_CONTRACTS = {
    "notes_prose": "Prose-to-notes body only; wrapper/pipeline not archived.",
    "notes_existing": (
        "Requires the separate existing-note structural/protection contract; that "
        "contract is not archived. Prompt text alone is insufficient."
    ),
    "professional": "PRO-EMAIL is an optional email-shaped comparator, not a Tone baseline.",
}


class ArchiveError(Exception):
    pass


class ArchiveExists(ArchiveError):
    pass


def sha(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def endings(text: str) -> str:
    crlf = "\r\n" in text
    rest = text.replace("\r\n", "")
    lf, cr = "\n" in rest, "\r" in rest
    if crlf and not lf and not cr:
        return "CRLF"
    if lf and not crlf and not cr:
        return "LF"
    if not crlf and not lf and not cr:
        return "none"
    return "mixed"


def normalized(text: str) -> str:
    return text.replace("\r\n", "\n").replace("\r", "\n")


def reparse(path: Path) -> bool:
    if path.is_symlink():
        return True
    if os.name != "nt":
        return False
    attrs = getattr(path.lstat(), "st_file_attributes", 0)
    return bool(attrs & getattr(stat, "FILE_ATTRIBUTE_REPARSE_POINT", 0))


def read_file(path: Path, limit: int, label: str) -> bytes:
    if not path.exists():
        raise ArchiveError(f"{label} is missing: {path}")
    if reparse(path):
        raise ArchiveError(f"{label} is a link/reparse point: {path}")
    if not path.is_file():
        raise ArchiveError(f"{label} is not an ordinary file: {path}")
    if path.stat().st_size > limit:
        raise ArchiveError(f"{label} exceeds {limit} bytes")
    data = path.read_bytes()
    if len(data) > limit:
        raise ArchiveError(f"{label} grew beyond {limit} bytes")
    return data


def text_of(data: bytes, label: str) -> str:
    try:
        value = data.decode("utf-8")
    except UnicodeDecodeError as error:
        raise ArchiveError(f"{label} is not UTF-8: {error}") from error
    if value.startswith("\ufeff"):
        raise ArchiveError(f"{label} has a UTF-8 BOM")
    return value


def split_lines(text: str) -> list[tuple[str, str]]:
    out = []
    for raw in text.splitlines(keepends=True):
        if raw.endswith("\r\n"):
            out.append((raw[:-2], "\r\n"))
        elif raw.endswith("\n") or raw.endswith("\r"):
            out.append((raw[:-1], raw[-1]))
        else:
            out.append((raw, ""))
    return out


def join_lines(parts: list[tuple[str, str]]) -> str:
    value = "".join(a + b for a, b in parts)
    for suffix in ("\r\n", "\n", "\r"):
        if value.endswith(suffix):
            return value[: -len(suffix)]
    return value


def ast_value(tree: ast.AST, name: str) -> ast.AST:
    for node in tree.body:
        if isinstance(node, ast.AnnAssign) and isinstance(node.target, ast.Name):
            if node.target.id == name and node.value is not None:
                return node.value
        if isinstance(node, ast.Assign):
            if any(isinstance(t, ast.Name) and t.id == name for t in node.targets):
                return node.value
    raise ArchiveError(f"V1 AST: {name} not found")


def dict_node(node: ast.AST, key: str) -> ast.AST:
    if not isinstance(node, ast.Dict):
        raise ArchiveError("V1 AST: expected a dictionary literal")
    found = [v for k, v in zip(node.keys, node.values)
             if isinstance(k, ast.Constant) and k.value == key]
    if len(found) != 1:
        raise ArchiveError(f"V1 AST: expected one key {key!r}")
    return found[0]


def extract_ast(text: str, spec: tuple) -> tuple[str, dict[str, int]]:
    tree = ast.parse(text)
    if spec[0] == "ast_mode":
        index = int(spec[1])
        modes = ast_value(tree, "DEFAULT_CONFIG")
        mode_list = dict_node(modes, "correction_modes")
        if not isinstance(mode_list, ast.List) or index >= len(mode_list.elts):
            raise ArchiveError("V1 AST: correction_modes index out of range")
        prompt = dict_node(mode_list.elts[index], "prompt")
    else:
        name = spec[1]
        templates = ast_value(tree, "DEFAULT_TEMPLATES")
        if not isinstance(templates, ast.List):
            raise ArchiveError("V1 AST: DEFAULT_TEMPLATES is not a list")
        matches = []
        for item in templates.elts:
            if not isinstance(item, ast.Dict):
                continue
            try:
                label = dict_node(item, "name")
            except ArchiveError:
                continue
            if isinstance(label, ast.Constant) and label.value == name:
                matches.append(dict_node(item, "prompt"))
        if len(matches) != 1:
            raise ArchiveError(f"V1 AST: expected one template {name!r}")
        prompt = matches[0]
    value = ast.literal_eval(prompt)
    if not isinstance(value, str):
        raise ArchiveError("V1 AST: prompt is not a string literal")
    return value, {"start_line": prompt.lineno, "end_line": prompt.end_lineno}


def section(lines: list[tuple[str, str]], start: int) -> int:
    fenced = False
    for index in range(start + 1, len(lines)):
        content = lines[index][0]
        if content.startswith("```"):
            fenced = not fenced
            continue
        if not fenced and (content.startswith("#") or content.startswith("**SOL-")):
            return index
    return len(lines)


def extract_markdown(text: str, spec: tuple) -> tuple[str, dict[str, int]]:
    lines = split_lines(text)
    heading = spec[1]
    found = [i for i, (content, _) in enumerate(lines) if content == heading]
    if len(found) != 1:
        raise ArchiveError(f"markdown: heading {heading!r} occurs {len(found)} times")
    start = found[0]
    end = section(lines, start)
    if spec[0] == "md_fence":
        fences = []
        index = start + 1
        while index < end:
            if lines[index][0].startswith("```"):
                close = index + 1
                while close < end and not lines[close][0].startswith("```"):
                    close += 1
                if close >= end:
                    raise ArchiveError(f"markdown: unclosed fence after {heading!r}")
                fences.append((index, close))
                index = close + 1
            else:
                index += 1
        if not fences:
            raise ArchiveError(f"markdown: no fence after {heading!r}")
        opening, closing = fences[0]
        body = join_lines(lines[opening + 1:closing])
        return body, {"start_line": opening + 2, "end_line": closing}

    index = int(spec[2]) if len(spec) > 2 else 0
    blocks = []
    cursor = start + 1
    while cursor < end:
        if not lines[cursor][0].startswith(">"):
            cursor += 1
            continue
        block = []
        block_start = cursor
        while cursor < end and lines[cursor][0].startswith(">"):
            content, ending = lines[cursor]
            content = content[2:] if content.startswith("> ") else ("" if content == ">" else content[1:])
            block.append((content, ending))
            cursor += 1
        blocks.append((block, block_start + 1, cursor))
    if index >= len(blocks):
        raise ArchiveError(f"markdown: requested block {index}, found {len(blocks)}")
    block, start_line, end_line = blocks[index]
    return join_lines(block), {"start_line": start_line, "end_line": end_line}


def extract(text: str, spec: tuple) -> tuple[str, dict[str, int]]:
    kind = spec[0]
    if kind == "raw":
        return text, {"start_line": 1, "end_line": len(split_lines(text))}
    if kind in ("ast_mode", "ast_template"):
        return extract_ast(text, spec)
    if kind in ("md_fence", "md_quote"):
        return extract_markdown(text, spec)
    raise ArchiveError(f"unknown extraction {kind!r}")


def check_body(text: str, label: str) -> None:
    if not text.strip():
        raise ArchiveError(f"{label}: blank body")
    if "\x00" in text:
        raise ArchiveError(f"{label}: NUL in body")
    if text.startswith("\ufeff"):
        raise ArchiveError(f"{label}: BOM in body")
    if len(text.encode()) > MAX_BODY:
        raise ArchiveError(f"{label}: body too large")


def body_record(text: str) -> dict[str, Any]:
    data = text.encode()
    return {"sha256": sha(data), "bytes": len(data), "chars": len(text),
            "line_endings": endings(text)}


def live_sources() -> dict[str, dict[str, Any]]:
    out = {}
    for source_id, (path, role, scope) in SOURCES.items():
        data = read_file(path, MAX_SOURCE, f"source {source_id}")
        text = text_of(data, f"source {source_id}")
        record = {"source_id": source_id, "original_path": path.as_posix(),
                  "snapshot_path": f"sources/{source_id}.bin", "role": role,
                  "scope": scope, "sha256": sha(data), "bytes": len(data),
                  "line_endings": endings(text), "text": text, "data": data}
        if source_id == "v1-constants":
            try:
                record["v1_repository_ref"] = V1_REF.read_text(encoding="ascii").strip()
            except OSError:
                record["v1_repository_ref"] = None
            record["revision_note"] = (
                "Working-tree hash is authoritative; the preserved pre-cutover V1 "
                "HEAD was read, so equality with that commit is not established."
            )
        out[source_id] = record
    return out


def build() -> tuple[dict[str, Any], dict[str, str], dict[str, bytes]]:
    sources = live_sources()
    arms, bodies = [], {}
    for arm_id, task, routes, role, source_id, spec, note in ARMS:
        text, span = extract(sources[source_id]["text"], spec)
        check_body(text, arm_id)
        record = body_record(text)
        pin = PINS.get(arm_id)
        if pin is not None and pin != record["sha256"]:
            raise ArchiveError(f"{arm_id}: hash does not match EVAL pin")
        arms.append({
            "arm_id": arm_id, "task": task, "routes": sorted(routes),
            "comparison_role": role, "source_id": source_id,
            "extraction": {"kind": spec[0], "args": list(spec[1:]), "source_span": span},
            "body": {"path": f"bodies/{arm_id}.txt", **record},
            "pin": {"status": "match", "expected_sha256": pin} if pin else {"status": "not_pinned"},
            "note": note,
        })
        bodies[arm_id] = text

    comparisons = []
    for arm_id, source_id, spec, relation in COMPARISONS:
        text, span = extract(sources[source_id]["text"], spec)
        record = body_record(text)
        item = {"arm_id": arm_id, "source_id": source_id,
                "extraction": {"kind": spec[0], "args": list(spec[1:]), "source_span": span},
                "body_sha256": record["sha256"], "bytes": record["bytes"],
                "line_endings": record["line_endings"], "relation": relation}
        body = bodies[arm_id]
        item["text_equal"] = (
            normalized(text) == normalized(body)
            if relation == "same_text_different_line_endings" else text == body
        )
        comparisons.append(item)

    arms.sort(key=lambda a: (TASK_ORDER.index(a["task"]), a["arm_id"]))
    included = {(a["arm_id"], a["task"], tuple(a["routes"])) for a in arms}
    excluded = [{"arm_id": aid, "task": task, "routes": sorted(routes), "reason": reason}
                for aid, task, routes, reason in EXCLUDED]
    for item in excluded:
        key = (item["arm_id"], item["task"], tuple(item["routes"]))
        if key in included:
            raise ArchiveError(f"excluded slot duplicates included arm: {key}")

    groups: dict[str, list[str]] = {}
    for arm in arms:
        groups.setdefault(arm["body"]["sha256"], []).append(arm["arm_id"])
    collisions = [{"sha256": digest, "arm_ids": sorted(ids)}
                  for digest, ids in sorted(groups.items()) if len(ids) > 1]
    coverage = {}
    for task in TASK_ORDER:
        chosen = [a for a in arms if a["task"] == task]
        if not chosen:
            raise ArchiveError(f"no arms for task {task}")
        coverage[task] = {"arm_ids": [a["arm_id"] for a in chosen],
                          "routes": sorted({r for a in chosen for r in a["routes"]})}

    clean_sources = []
    for source_id in sorted(sources):
        item = {k: v for k, v in sources[source_id].items() if k not in ("text", "data")}
        clean_sources.append(item)
    manifest = {
        "archive_id": ARCHIVE_ID, "archive_date": "2026-10-19", "schema_version": SCHEMA,
        "purpose": "Exact task-body archive for prompt screening; development asset, no quality claim.",
        "scope": {
            "task_bodies_only": True, "wrapper_included": False,
            "message_serialization_included": False, "chat_template_included": False,
            "model_included": False, "evaluation_corpus_included": False,
            "full_v1_product_route_included": False,
        },
        "extraction_rules": RULES,
        "sources": clean_sources, "arms": arms, "comparisons": comparisons,
        "excluded_arms": excluded, "coverage": coverage,
        "content_collisions": collisions, "route_contracts": ROUTE_CONTRACTS,
        "freeze_status": {
            "status": "development_unfrozen",
            "does_not_repin": ["fixtures/eval-2026-10-17",
                               "fixtures/eval-confirmation-2026-10-18",
                               "fixtures/eval-spelling-2026-10-18"],
        },
        "summary": {"included_arms": len(arms), "excluded_slots": len(excluded),
                    "sources": len(clean_sources), "content_collision_groups": len(collisions)},
    }
    return manifest, bodies, {sid: sources[sid]["data"] for sid in sources}


def archive(out: Path) -> Path:
    if os.path.lexists(out):
        raise ArchiveExists(f"refusing to overwrite existing archive: {out}")
    manifest, bodies, sources = build()
    out.parent.mkdir(parents=True, exist_ok=True)
    out.mkdir()
    (out / "bodies").mkdir()
    (out / "sources").mkdir()
    for arm_id, text in bodies.items():
        (out / "bodies" / f"{arm_id}.txt").write_bytes(text.encode())
    for source_id, data in sources.items():
        (out / "sources" / f"{source_id}.bin").write_bytes(data)
    (out / "manifest.json").write_bytes(
        (json.dumps(manifest, ensure_ascii=False, indent=2, sort_keys=True) + "\n").encode("utf-8")
    )
    return out


def require(condition: bool, message: str) -> None:
    if not condition:
        raise ArchiveError(message)


def hash_field(value: Any, label: str) -> str:
    require(isinstance(value, str) and bool(HEX64.fullmatch(value)), f"{label}: bad hash")
    return value


def archive_path(root: Path, value: Any, folder: str, name: str) -> Path:
    require(isinstance(value, str) and value, f"{folder}/{name}: path missing")
    rel = Path(value)
    require(not rel.is_absolute(), f"{folder}/{name}: absolute path")
    require(".." not in rel.parts, f"{folder}/{name}: traversal")
    require(rel.parts == (folder, name), f"{folder}/{name}: expected {folder}/{name}")
    return root / rel


def manifest_sources(root: Path, manifest: dict[str, Any]) -> dict[str, dict[str, Any]]:
    items = manifest.get("sources")
    require(isinstance(items, list) and items, "sources missing")
    out = {}
    for item in items:
        require(isinstance(item, dict), "source is not an object")
        sid = item.get("source_id")
        require(isinstance(sid, str) and sid and sid not in out, f"bad/duplicate source {sid!r}")
        require(isinstance(item.get("original_path"), str) and item["original_path"],
                f"{sid}: original_path missing")
        path = archive_path(root, item.get("snapshot_path"), "sources", f"{sid}.bin")
        data = read_file(path, MAX_SOURCE, f"snapshot {sid}")
        require(item.get("sha256") == sha(data), f"{sid}: snapshot hash changed")
        require(item.get("bytes") == len(data), f"{sid}: snapshot bytes changed")
        text = text_of(data, f"snapshot {sid}")
        require(item.get("line_endings") == endings(text), f"{sid}: line endings changed")
        out[sid] = {**item, "text": text}
    return out


def verify(root: Path) -> dict[str, Any]:
    require(root.exists(), f"archive missing: {root}")
    require(not reparse(root), "archive root is a link/reparse point")
    manifest = json.loads(read_file(root / "manifest.json", MAX_BODY, "manifest.json"))
    require(isinstance(manifest, dict), "manifest is not an object")
    require(manifest.get("schema_version") == SCHEMA, "wrong schema")
    require(manifest.get("archive_id") == ARCHIVE_ID, "wrong archive id")
    scope = manifest.get("scope")
    require(isinstance(scope, dict), "scope missing")
    require(scope.get("task_bodies_only") is True, "not body-only")
    for key in ("wrapper_included", "message_serialization_included", "chat_template_included",
                "model_included", "evaluation_corpus_included", "full_v1_product_route_included"):
        require(scope.get(key) is False, f"scope must exclude {key}")
    require((root / "bodies").is_dir() and not reparse(root / "bodies"), "unsafe bodies dir")
    require((root / "sources").is_dir() and not reparse(root / "sources"), "unsafe sources dir")
    rules = manifest.get("extraction_rules")
    require(isinstance(rules, dict) and rules, "extraction rules missing")
    sources = manifest_sources(root, manifest)
    require(set(sources) == set(SOURCES), "source inventory differs from the declared archive")
    arms = manifest.get("arms")
    require(isinstance(arms, list) and arms, "arms missing")
    expected_arms = {row[0]: row[1:6] for row in ARMS}
    seen = set()
    paths = set()
    included = set()
    for arm in arms:
        require(isinstance(arm, dict), "arm is not an object")
        aid = arm.get("arm_id")
        require(isinstance(aid, str) and bool(ARM_ID.fullmatch(aid)), f"bad arm id {aid!r}")
        require(aid in expected_arms, f"unknown archive arm {aid}")
        require(aid not in seen, f"duplicate arm {aid}")
        seen.add(aid)
        task = arm.get("task")
        require(task in TASKS, f"{aid}: bad task")
        routes = arm.get("routes")
        require(isinstance(routes, list) and routes, f"{aid}: routes missing")
        require(routes == sorted(set(routes)) and set(routes) <= TASKS[task], f"{aid}: bad routes")
        require(arm.get("comparison_role") in {"baseline", "candidate", "optional_comparator"},
                f"{aid}: bad role")
        sid = arm.get("source_id")
        require(sid in sources, f"{aid}: unknown source")
        extraction = arm.get("extraction")
        require(isinstance(extraction, dict), f"{aid}: extraction missing")
        require(isinstance(extraction.get("args"), list), f"{aid}: extraction args missing")
        spec = (extraction.get("kind"), *extraction.get("args", []))
        expected_task, expected_routes, expected_role, expected_source, expected_spec = expected_arms[aid]
        require((task, routes, arm["comparison_role"], sid, spec) ==
                (expected_task, sorted(expected_routes), expected_role, expected_source, expected_spec),
                f"{aid}: route, role or source selector differs from its declared arm")
        require(spec[0] in rules, f"{aid}: unknown extraction kind")
        text, span = extract(sources[sid]["text"], spec)
        require(span == extraction.get("source_span"), f"{aid}: source span changed")
        check_body(text, aid)
        body = arm.get("body")
        require(isinstance(body, dict), f"{aid}: body missing")
        path = archive_path(root, body.get("path"), "bodies", f"{aid}.txt")
        require(body["path"] not in paths, f"{aid}: duplicate body path")
        paths.add(body["path"])
        data = read_file(path, MAX_BODY, f"body {aid}")
        actual = text_of(data, f"body {aid}")
        require(body.get("sha256") == sha(data), f"{aid}: body hash changed")
        require(body.get("bytes") == len(data), f"{aid}: body bytes changed")
        require(body.get("chars") == len(actual), f"{aid}: body chars changed")
        require(body.get("line_endings") == endings(actual), f"{aid}: body endings changed")
        require(actual == text, f"{aid}: body differs from source")
        pin = arm.get("pin")
        require(isinstance(pin, dict), f"{aid}: pin missing")
        expected = PINS.get(aid)
        if expected is None:
            require(pin == {"status": "not_pinned"}, f"{aid}: unexpected pin status")
        else:
            require(pin == {"status": "match", "expected_sha256": expected}
                    and body["sha256"] == expected,
                    f"{aid}: pin mismatch")
        require(isinstance(arm.get("note"), str) and arm["note"], f"{aid}: note missing")
        key = (aid, task, tuple(routes))
        require(key not in included, f"duplicate arm/task/routes {key}")
        included.add(key)

    require(seen == set(expected_arms), "archive is missing declared candidate arms")

    comparisons = manifest.get("comparisons")
    require(isinstance(comparisons, list), "comparisons missing")
    arms_by_id = {a["arm_id"]: a for a in arms}
    for item in comparisons:
        require(isinstance(item, dict), "comparison is not an object")
        aid = item.get("arm_id")
        require(aid in arms_by_id, f"comparison {aid}: unknown arm")
        sid = item.get("source_id")
        require(sid in sources, f"comparison {aid}: unknown source")
        extraction = item.get("extraction")
        require(isinstance(extraction, dict), f"comparison {aid}: extraction missing")
        spec = (extraction.get("kind"), *extraction.get("args", []))
        text, span = extract(sources[sid]["text"], spec)
        require(span == extraction.get("source_span"), f"comparison {aid}: span changed")
        require(item.get("body_sha256") == sha(text.encode()), f"comparison {aid}: hash changed")
        require(item.get("bytes") == len(text.encode()), f"comparison {aid}: bytes changed")
        require(item.get("line_endings") == endings(text), f"comparison {aid}: endings changed")
        relation = item.get("relation")
        body = (root / arms_by_id[aid]["body"]["path"]).read_bytes().decode("utf-8")
        if relation == "same_text_different_line_endings":
            require(item.get("text_equal") == (normalized(text) == normalized(body)),
                    f"comparison {aid}: normalization claim changed")
        elif relation == "byte_identical":
            require(item.get("text_equal") == (text == body), f"comparison {aid}: identity claim changed")
        else:
            raise ArchiveError(f"comparison {aid}: unknown relation")

    excluded = manifest.get("excluded_arms")
    require(isinstance(excluded, list), "excluded_arms missing")
    excluded_keys = set()
    for item in excluded:
        require(isinstance(item, dict), "excluded arm is not an object")
        aid, task, routes = item.get("arm_id"), item.get("task"), item.get("routes")
        require(isinstance(aid, str) and bool(ARM_ID.fullmatch(aid)), "bad excluded arm")
        require(task in TASKS, f"excluded {aid}: bad task")
        require(isinstance(routes, list) and routes, f"excluded {aid}: routes missing")
        require(routes == sorted(set(routes)) and set(routes) <= TASKS[task],
                f"excluded {aid}: bad routes")
        key = (aid, task, tuple(routes))
        require(key not in excluded_keys and key not in included, f"duplicate excluded {key}")
        require(isinstance(item.get("reason"), str) and item["reason"], f"excluded {aid}: reason missing")
        excluded_keys.add(key)

    groups: dict[str, list[str]] = {}
    for arm in arms:
        groups.setdefault(arm["body"]["sha256"], []).append(arm["arm_id"])
    collisions = [{"sha256": digest, "arm_ids": sorted(ids)}
                  for digest, ids in sorted(groups.items()) if len(ids) > 1]
    require(manifest.get("content_collisions") == collisions, "collision map changed")
    coverage = {}
    for task in TASK_ORDER:
        chosen = [a for a in arms if a["task"] == task]
        require(chosen, f"no arms for task {task}")
        coverage[task] = {"arm_ids": [a["arm_id"] for a in chosen],
                          "routes": sorted({r for a in chosen for r in a["routes"]})}
    require(manifest.get("coverage") == coverage, "coverage changed")
    summary = manifest.get("summary")
    require(isinstance(summary, dict), "summary missing")
    require(summary.get("included_arms") == len(arms), "summary arms changed")
    require(summary.get("excluded_slots") == len(excluded), "summary excluded changed")
    require(summary.get("sources") == len(sources), "summary sources changed")
    require(summary.get("content_collision_groups") == len(collisions), "summary collisions changed")
    return manifest


def body_digest(root: Path) -> str:
    digest = hashlib.sha256()
    for path in sorted((root / "bodies").glob("*.txt")):
        digest.update(path.name.encode() + b"\0" + path.read_bytes())
    return digest.hexdigest()


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    make = sub.add_parser("archive", help="create a new archive; never overwrite")
    make.add_argument("--out", required=True, type=Path)
    check = sub.add_parser("verify", help="read-only self-contained verification")
    check.add_argument("--archive", required=True, type=Path)
    args = parser.parse_args(argv)
    try:
        if args.command == "archive":
            out = archive(args.out)
            manifest = verify(out)
            print(f"archived {manifest['summary']['included_arms']} arms, "
                  f"{manifest['summary']['sources']} sources at {out}")
        else:
            manifest = verify(args.archive)
            print(f"verified {manifest['summary']['included_arms']} arms, "
                  f"{manifest['summary']['content_collision_groups']} collision groups")
    except ArchiveError as error:
        print(f"error: {error}", file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
