#!/usr/bin/env python3
"""Build blinded A/B pairs from candidate result bundles.

The custodian supplies one result bundle containing an output for every
(confirmation case, candidate) pair.  This tool validates completeness, shuffles
the A/B order per case with a recorded seed, and writes two separated packages:

* ``--public-dir``: ``pairs.jsonl`` (outputs, the preregistered case record and
  the exact UTF-8 source text), ``ratings.jsonl`` (empty rubric) and
  ``blind-manifest.json`` (public hashes, counts and schema only).  The public
  package contains no seed, candidate ids, order inputs or assignment data.
  Raters receive only this directory.
* ``--sealed-dir``: ``mapping.json`` (pair -> candidate) and
  ``sealed-manifest.json`` (seed, candidates, algorithm and package hashes).
  The custodian keeps this directory away from raters and releases the mapping
  only after ratings are frozen.

The tool never scores, judges or chooses a candidate.  Human preference, ties
and critical-case adjudication remain human work.

Bundle schema (JSON):

    {
      "bundle_id": "stable string",
      "corpus_id": "STET-EVAL-CONFIRM-2026-10-18",
      "corpus_sha256": "...",
      "results": [
        {"case_id": "CF-001", "candidate": "baseline",
         "status": "ok", "output": "..."},
        ...
      ]
    }

``status`` is one of ``ok``, ``refused``, ``error`` or ``not_executed``.  A
non-``ok`` status may carry an empty output; the pair record preserves the
status so protocol failures are not hidden by blinding.

``corpus_id`` and ``corpus_sha256`` are required and must exactly match the
verified frozen corpus; omitting either refuses the bundle.
"""
from __future__ import annotations

import argparse
import hashlib
import itertools
import json
import random
import sys
from pathlib import Path
from typing import Any

try:
    import verify_confirmation
except ModuleNotFoundError:  # imported as a package module
    from . import verify_confirmation  # type: ignore[no-redef]

ROOT = Path(__file__).resolve().parents[2]
DEFAULT_CORPUS = ROOT / "fixtures" / "eval-confirmation-2026-10-18"

TOOL = "blind_pairs.py"
VERSION = 1
VALID_STATUS = {"ok", "refused", "error", "not_executed"}
RATING_FIELDS = [
    "task_repair",
    "semantic_fidelity",
    "voice_register",
    "content_as_data",
    "protection_structure",
    "protocol_completeness",
]
RATING_VALUES = {"pass", "fail", "not_applicable"}
CRITICAL_VALUES = {
    "none",
    "invented_or_reversed_fact",
    "lost_required_idea",
    "obeyed_input_instruction",
    "broken_protected_structure",
    "unusable_or_incomplete_protocol",
    "runtime_crash",
}


def sha256_hex(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def write_once(path: Path, data: bytes) -> None:
    """Create ``path`` exclusively; an existing file is never overwritten."""
    with path.open("xb") as handle:
        handle.write(data)


def ensure_separate_outputs(public_dir: Path, sealed_dir: Path) -> None:
    """Refuse equal or nested output paths before any directory is written."""
    public = public_dir.resolve()
    sealed = sealed_dir.resolve()
    if public == sealed:
        raise ValueError("public and sealed output directories must differ")
    if public in sealed.parents:
        raise ValueError("sealed directory must not be inside the public directory")
    if sealed in public.parents:
        raise ValueError("public directory must not be inside the sealed directory")


def load_corpus(corpus_dir: Path) -> tuple[dict[str, Any], list[dict[str, Any]]]:
    """Verify the frozen corpus and return its manifest and cases."""
    manifest, cases, _ = _load_corpus_verified(corpus_dir)
    return manifest, cases


def _load_corpus_verified(
    corpus_dir: Path,
) -> tuple[dict[str, Any], list[dict[str, Any]], dict[str, dict[str, Any]]]:
    """Verify the frozen corpus, then return manifest, cases and source records.

    The verifier recomputes the corpus and case-index digests from the case
    bytes and checks their declared values, case hashes, balance maps and
    independence records.  A manifest that merely declares a digest is not
    trusted.
    """
    manifest_path = corpus_dir / "manifest.json"
    manifest_bytes = manifest_path.read_bytes()
    manifest = json.loads(manifest_bytes.decode("utf-8"))
    if manifest.get("corpus_id") != "STET-EVAL-CONFIRM-2026-10-18":
        raise ValueError(f"unexpected confirmation corpus id: {manifest.get('corpus_id')!r}")

    report = verify_confirmation.verify(corpus_dir, verify_confirmation.DEFAULT_DEV)
    if not report.get("ok"):
        problems = report.get("problems") or ["unknown verification failure"]
        raise ValueError("corpus verification failed: " + "; ".join(problems[:5]))
    if report.get("corpus_sha256") != manifest.get("corpus_sha256"):
        raise ValueError("corpus verification did not reproduce the declared corpus digest")
    if report.get("case_index_sha256") != manifest.get("case_index_sha256"):
        raise ValueError("corpus verification did not reproduce the declared case index")

    cases = manifest.get("cases")
    if not isinstance(cases, list) or not cases:
        raise ValueError("corpus manifest has no cases")
    sources: dict[str, dict[str, Any]] = {}
    for case in cases:
        case_id = case.get("id")
        path = corpus_dir / case.get("input", "")
        if not path.is_file():
            raise ValueError(f"missing case file for {case_id}")
        data = path.read_bytes()
        try:
            text = data.decode("utf-8")
        except UnicodeDecodeError as error:
            raise ValueError(f"case {case_id} is not UTF-8") from error
        digest = sha256_hex(data)
        if digest != case.get("input_sha256"):
            raise ValueError(f"case {case_id} does not match its recorded hash")
        if len(text) != case.get("input_chars") or len(data) != case.get("input_bytes"):
            raise ValueError(f"case {case_id} does not match its recorded size")
        sources[case_id] = {
            "text": text,
            "sha256": digest,
            "chars": len(text),
            "bytes": len(data),
        }
    return manifest, cases, sources


def load_bundle(bundle_path: Path) -> dict[str, Any]:
    bundle = json.loads(bundle_path.read_text(encoding="utf-8"))
    if not isinstance(bundle, dict) or not isinstance(bundle.get("results"), list):
        raise ValueError("bundle must be an object with a results array")
    return bundle


def orientation(seed: int, case_id: str, left: str, right: str) -> bool:
    """True when the pair order is swapped. Stable across Python runs."""
    value = f"{seed}\0{case_id}\0{left}\0{right}".encode("utf-8")
    return random.Random(int.from_bytes(hashlib.sha256(value).digest()[:8], "big")).random() < 0.5


def create_blind_pairs(
    corpus_dir: Path,
    bundle_path: Path,
    candidates: list[str],
    seed: int,
    public_dir: Path,
    sealed_dir: Path,
) -> dict[str, Any]:
    if len(candidates) < 2:
        raise ValueError("at least two candidates are required")
    if len(set(candidates)) != len(candidates):
        raise ValueError("candidate names must be unique")
    ensure_separate_outputs(public_dir, sealed_dir)
    if public_dir.exists() or sealed_dir.exists():
        raise FileExistsError("public and sealed directories must not already exist")

    manifest, cases, sources = _load_corpus_verified(corpus_dir)
    bundle = load_bundle(bundle_path)
    corpus_id = bundle.get("corpus_id")
    if not isinstance(corpus_id, str) or corpus_id != manifest["corpus_id"]:
        raise ValueError("bundle corpus_id is missing or does not match the corpus")
    corpus_sha256 = bundle.get("corpus_sha256")
    if not isinstance(corpus_sha256, str) or corpus_sha256 != manifest["corpus_sha256"]:
        raise ValueError("bundle corpus_sha256 is missing or does not match the corpus")

    case_by_id = {case["id"]: case for case in cases}
    known = set(case_by_id)
    seen: set[tuple[str, str]] = set()
    result_by_key: dict[tuple[str, str], dict[str, Any]] = {}
    for entry in bundle["results"]:
        if not isinstance(entry, dict):
            raise ValueError("each result must be an object")
        case_id = entry.get("case_id")
        candidate = entry.get("candidate")
        if case_id not in known:
            raise ValueError(f"unknown case_id {case_id!r}")
        if candidate not in candidates:
            raise ValueError(f"unknown candidate {candidate!r}")
        key = (case_id, candidate)
        if key in seen:
            raise ValueError(f"duplicate result for {case_id}/{candidate}")
        seen.add(key)
        status = entry.get("status", "ok")
        if status not in VALID_STATUS:
            raise ValueError(f"unknown status {status!r} for {case_id}/{candidate}")
        output = entry.get("output", "")
        if not isinstance(output, str):
            raise ValueError(f"output for {case_id}/{candidate} must be a string")
        if status == "ok" and not output.strip():
            raise ValueError(f"ok result for {case_id}/{candidate} has an empty output")
        result_by_key[key] = {"status": status, "output": output}

    missing = [
        f"{case_id}/{candidate}"
        for case_id in case_by_id
        for candidate in candidates
        if (case_id, candidate) not in result_by_key
    ]
    if missing:
        raise ValueError(f"bundle is incomplete; missing {len(missing)} result(s): {missing[:5]}")

    pair_rows: list[dict[str, Any]] = []
    rating_rows: list[dict[str, Any]] = []
    mapping_rows: list[dict[str, Any]] = []
    pair_index = 0
    for case in cases:
        case_id = case["id"]
        for left, right in itertools.combinations(sorted(candidates), 2):
            pair_index += 1
            pair_id = f"P-{pair_index:04d}"
            swapped = orientation(seed, case_id, left, right)
            candidate_a, candidate_b = (right, left) if swapped else (left, right)
            a = result_by_key[(case_id, candidate_a)]
            b = result_by_key[(case_id, candidate_b)]
            source = sources[case_id]
            pair_rows.append(
                {
                    "pair_id": pair_id,
                    "case_id": case_id,
                    "route": case["route"],
                    "category": case["category"],
                    "length_profile": case["length_profile"],
                    "expected_outcome": case["expected_outcome"],
                    "good_vs_repair": case["good_vs_repair"],
                    "invariants": case["invariants"],
                    "required_facts": case["required_facts"],
                    "critical_features": case["critical_features"],
                    "structural_atoms": case["structural_atoms"],
                    "source_text": source["text"],
                    "source_sha256": source["sha256"],
                    "source_chars": source["chars"],
                    "source_bytes": source["bytes"],
                    "a_status": a["status"],
                    "a_output": a["output"],
                    "b_status": b["status"],
                    "b_output": b["output"],
                    "outputs_identical": a["status"] == b["status"] and a["output"] == b["output"],
                }
            )
            empty_output = {
                "task_repair": "",
                "unnecessary_edits": [],
                "semantic_fidelity": "",
                "voice_register": "",
                "content_as_data": "",
                "protection_structure": "",
                "protocol_completeness": "",
                "critical_flag": "none",
                "evidence": "",
            }
            rating_rows.append(
                {
                    "pair_id": pair_id,
                    "case_id": case_id,
                    "preference": "",
                    "a": dict(empty_output),
                    "b": dict(empty_output),
                    "notes": "",
                }
            )
            mapping_rows.append(
                {
                    "pair_id": pair_id,
                    "case_id": case_id,
                    "candidate_a": candidate_a,
                    "candidate_b": candidate_b,
                }
            )

    pairs_bytes = (
        "\n".join(json.dumps(row, ensure_ascii=False) for row in pair_rows) + "\n"
    ).encode("utf-8")
    ratings_bytes = (
        "\n".join(json.dumps(row, ensure_ascii=False) for row in rating_rows) + "\n"
    ).encode("utf-8")
    pairs_sha256 = sha256_hex(pairs_bytes)
    ratings_sha256 = sha256_hex(ratings_bytes)
    bundle_sha256 = sha256_hex(bundle_path.read_bytes())
    algorithm = (
        "For each case and each unordered candidate pair, A/B order is chosen by a "
        "SHA-256-derived deterministic coin from (seed, case_id, left, right). "
        "The seed, candidate ids and mapping stay in the sealed directory."
    )
    mapping = {
        "tool": TOOL,
        "version": VERSION,
        "corpus_id": manifest["corpus_id"],
        "corpus_sha256": manifest["corpus_sha256"],
        "bundle_id": bundle.get("bundle_id"),
        "bundle_sha256": bundle_sha256,
        "seed": seed,
        "candidates": sorted(candidates),
        "algorithm": algorithm,
        "pairs_sha256": pairs_sha256,
        "ratings_sha256": ratings_sha256,
        "pairs": mapping_rows,
    }
    mapping_bytes = (json.dumps(mapping, ensure_ascii=False, indent=2) + "\n").encode("utf-8")

    pair_count = len(pair_rows)
    public_manifest = {
        "tool": TOOL,
        "version": VERSION,
        "corpus_id": manifest["corpus_id"],
        "corpus_sha256": manifest["corpus_sha256"],
        "case_count": len(cases),
        "pair_count": pair_count,
        "pairs_per_case": pair_count // len(cases),
        "pairs_sha256": pairs_sha256,
        "ratings_sha256": ratings_sha256,
        "rating_schema": {
            "preference": ["A", "B", "tie"],
            "dimensions": RATING_FIELDS,
            "dimension_values": sorted(RATING_VALUES),
            "critical_flag": sorted(CRITICAL_VALUES),
            "unnecessary_edits": "array of changed spans not required by the invariants",
            "evidence": "annotated span or explanation; use only the A/B labels",
        },
        "blinding": (
            "The custodian's sealed package holds the A/B assignment. This public "
            "package contains no assignment data."
        ),
        "no_winner_declared": True,
        "human_gate": (
            "Raters must not receive the sealed package. Preference, ties and disputed "
            "critical cases are human judgments; this tool makes no decision."
        ),
    }
    public_manifest_bytes = (
        json.dumps(public_manifest, ensure_ascii=False, indent=2) + "\n"
    ).encode("utf-8")
    sealed_manifest = {
        "tool": TOOL,
        "version": VERSION,
        "corpus_id": manifest["corpus_id"],
        "corpus_sha256": manifest["corpus_sha256"],
        "bundle_id": bundle.get("bundle_id"),
        "bundle_sha256": bundle_sha256,
        "seed": seed,
        "candidates": sorted(candidates),
        "case_count": len(cases),
        "pair_count": pair_count,
        "pairs_per_case": pair_count // len(cases),
        "algorithm": algorithm,
        "pairs_sha256": pairs_sha256,
        "ratings_sha256": ratings_sha256,
        "mapping_sha256": sha256_hex(mapping_bytes),
    }
    sealed_manifest_bytes = (
        json.dumps(sealed_manifest, ensure_ascii=False, indent=2) + "\n"
    ).encode("utf-8")

    public_dir.mkdir(parents=True, exist_ok=False)
    sealed_dir.mkdir(parents=True, exist_ok=False)
    write_once(public_dir / "pairs.jsonl", pairs_bytes)
    write_once(public_dir / "ratings.jsonl", ratings_bytes)
    write_once(public_dir / "blind-manifest.json", public_manifest_bytes)
    write_once(sealed_dir / "mapping.json", mapping_bytes)
    write_once(sealed_dir / "sealed-manifest.json", sealed_manifest_bytes)
    return public_manifest


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    create = sub.add_parser("create", help="write public and sealed blind packages")
    create.add_argument("--corpus", type=Path, default=DEFAULT_CORPUS)
    create.add_argument("--bundle", type=Path, required=True)
    create.add_argument("--candidates", required=True, help="comma-separated candidate ids")
    create.add_argument("--seed", type=int, required=True)
    create.add_argument("--public-dir", type=Path, required=True)
    create.add_argument("--sealed-dir", type=Path, required=True)
    args = parser.parse_args()

    candidates = [value.strip() for value in args.candidates.split(",") if value.strip()]
    try:
        manifest = create_blind_pairs(
            args.corpus,
            args.bundle,
            candidates,
            args.seed,
            args.public_dir,
            args.sealed_dir,
        )
    except (OSError, ValueError) as error:
        print(f"blind_pairs: {error}", file=sys.stderr)
        return 1
    print(
        json.dumps(
            {
                "pair_count": manifest["pair_count"],
                "case_count": manifest["case_count"],
                "pairs_sha256": manifest["pairs_sha256"],
            },
            indent=2,
        )
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
