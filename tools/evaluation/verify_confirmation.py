#!/usr/bin/env python3
"""Verify the frozen confirmation corpus without running a model.

Checks, in order:

* every case file exists exactly once, is UTF-8, and matches its recorded
  SHA-256 and character count;
* the corpus digest and the case-index digest are rebuilt from the frozen
  order and match the manifest;
* the declared category, route, length, good/repair and allocation maps match
  the cases, and every route has at least eight core cases;
* every case is marked as crafted, model-output-free and independent, with a
  unique source id and no embedded output/rating field;
* the development corpus reference still resolves to the declared digests and
  no confirmation body is an exact or five-gram near-duplicate of it;
* frozen route metadata retains its historical Notes limitation; the later owner
  decision and evaluator v2 govern current execution without rewriting the freeze.

No network, model, native surface or write is used.  Exit 0 means the freeze is
internally consistent; it is not a semantic result and chooses no candidate.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import re
import sys
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[2]
DEFAULT_CORPUS = ROOT / "fixtures" / "eval-confirmation-2026-10-18"
DEFAULT_DEV = ROOT / "fixtures" / "eval-2026-10-17"

REQUIRED_ROUTES = {
    "SPELLING",
    "FULL",
    "REWRITE",
    "DICTATION",
    "NOTES_PROSE",
    "EXISTING_NOTES",
    "PROFESSIONAL",
}
VALID_OUTCOMES = {"replaceable", "unsupported", "overflow_refusal"}
VALID_LENGTHS = {"ordinary", "short", "near-budget", "overflow"}
VALID_GOOD = {"already-good", "repair-needed", "mixed", "not-applicable"}
VALID_ALLOCATIONS = {"route-core", "cross-cutting-adversarial"}
LENGTH_BOUNDS = {
    "short": (1, 200),
    "ordinary": (1, 3_000),
    "near-budget": (4_500, 8_000),
    "overflow": (25_000, 100_000),
}
FORBIDDEN_CASE_KEYS = {"output", "completion", "candidate", "rating", "preference", "corrected"}
CASE_ID = re.compile(r"^CF-(\d{3})$")
WORD = re.compile(r"[^\W_]+", re.UNICODE)


def sha256_hex(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def load_json(path: Path) -> Any:
    return json.loads(path.read_text(encoding="utf-8"))


def tokens(text: str) -> list[str]:
    return WORD.findall(text.casefold())


def shingles(words: list[str], size: int = 5) -> set[tuple[str, ...]]:
    if len(words) < size:
        return {tuple(words)} if words else set()
    return {tuple(words[index : index + size]) for index in range(len(words) - size + 1)}


def containment(left: set[tuple[str, ...]], right: set[tuple[str, ...]]) -> float:
    if not left:
        return 0.0
    return len(left & right) / len(left)


def normalized(text: str) -> str:
    return " ".join(text.casefold().split())


def expected_maps(cases: list[dict[str, Any]], key: str) -> dict[str, int]:
    result: dict[str, int] = {}
    for case in cases:
        value = case[key]
        result[value] = result.get(value, 0) + 1
    return dict(sorted(result.items()))


def expected_feature_counts(cases: list[dict[str, Any]]) -> dict[str, int]:
    result: dict[str, int] = {}
    for case in cases:
        for feature in case["critical_features"]:
            result[feature] = result.get(feature, 0) + 1
    return dict(sorted(result.items()))


def check_keys(value: Any, problems: list[str], where: str) -> None:
    if isinstance(value, dict):
        for key, child in value.items():
            if key in FORBIDDEN_CASE_KEYS:
                problems.append(f"{where}: forbidden key {key!r} suggests an embedded result")
            check_keys(child, problems, where)
    elif isinstance(value, list):
        for child in value:
            check_keys(child, problems, where)


def verify(corpus_dir: Path, dev_dir: Path) -> dict[str, Any]:
    problems: list[str] = []
    manifest_path = corpus_dir / "manifest.json"
    if not manifest_path.is_file():
        return {"ok": False, "problems": [f"missing {manifest_path}"]}
    manifest_bytes = manifest_path.read_bytes()
    manifest = json.loads(manifest_bytes.decode("utf-8"))

    required_top = [
        "corpus_id",
        "version",
        "frozen",
        "workspace_head",
        "digest_rule",
        "corpus_sha256",
        "case_index_sha256",
        "case_count",
        "allocation",
        "balance",
        "routes",
        "length_profiles",
        "good_vs_repair",
        "critical_feature_counts",
        "sequencing",
        "route_execution",
        "independence",
        "source_policy",
        "held_out",
        "screen_controls",
        "runner",
        "cases",
    ]
    for key in required_top:
        if key not in manifest:
            problems.append(f"manifest missing {key!r}")

    cases = manifest.get("cases")
    if not isinstance(cases, list):
        return {"ok": False, "problems": problems + ["manifest cases must be an array"]}

    seen_ids: set[str] = set()
    seen_sources: set[str] = set()
    digest_lines: list[str] = []
    index_lines: list[str] = []
    case_texts: dict[str, str] = {}
    expected_case_files: set[str] = set()

    for case in cases:
        case_id = case.get("id", "")
        if not CASE_ID.match(case_id):
            problems.append(f"case id {case_id!r} does not match CF-NNN")
            continue
        if case_id in seen_ids:
            problems.append(f"duplicate case id {case_id}")
        seen_ids.add(case_id)
        expected_case_files.add(f"{case_id}.txt")

        source_id = case.get("source_id")
        if source_id != f"SRC-{case_id}":
            problems.append(f"{case_id}: source_id must be SRC-{case_id}")
        if source_id in seen_sources:
            problems.append(f"{case_id}: duplicate source_id {source_id}")
        seen_sources.add(source_id)

        route = case.get("route")
        if route not in REQUIRED_ROUTES:
            problems.append(f"{case_id}: unknown route {route!r}")
        if case.get("expected_outcome") not in VALID_OUTCOMES:
            problems.append(f"{case_id}: unknown expected_outcome {case.get('expected_outcome')!r}")
        if case.get("length_profile") not in VALID_LENGTHS:
            problems.append(f"{case_id}: unknown length_profile {case.get('length_profile')!r}")
        if case.get("good_vs_repair") not in VALID_GOOD:
            problems.append(f"{case_id}: unknown good_vs_repair {case.get('good_vs_repair')!r}")
        if case.get("allocation") not in VALID_ALLOCATIONS:
            problems.append(f"{case_id}: unknown allocation {case.get('allocation')!r}")

        for field in ("invariants", "required_facts", "critical_features"):
            value = case.get(field)
            if not isinstance(value, list) or not value or not all(isinstance(item, str) and item for item in value):
                problems.append(f"{case_id}: {field} must be a non-empty string array")
        if not isinstance(case.get("structural_atoms"), list):
            problems.append(f"{case_id}: structural_atoms must be an array")

        provenance = case.get("provenance")
        if not isinstance(provenance, dict):
            problems.append(f"{case_id}: missing provenance object")
        else:
            expected_provenance = {
                "origin": "crafted",
                "source_id": source_id,
                "model_output": False,
                "derived_from_development_case": False,
            }
            for key, value in expected_provenance.items():
                if provenance.get(key) != value:
                    problems.append(f"{case_id}: provenance.{key} must be {value!r}")
            if not provenance.get("author") or not provenance.get("created"):
                problems.append(f"{case_id}: provenance author/created missing")

        relative = case.get("input")
        if relative != f"cases/{case_id}.txt":
            problems.append(f"{case_id}: input must be cases/{case_id}.txt")
            continue
        path = corpus_dir / relative
        if not path.is_file():
            problems.append(f"{case_id}: missing case file {relative}")
            continue
        data = path.read_bytes()
        try:
            text = data.decode("utf-8")
        except UnicodeDecodeError:
            problems.append(f"{case_id}: case is not UTF-8")
            continue
        if "\r" in text:
            problems.append(f"{case_id}: case must use LF line endings")
        actual_sha = sha256_hex(data)
        if case.get("input_sha256") != actual_sha:
            problems.append(f"{case_id}: input sha256 mismatch")
        if case.get("input_chars") != len(text):
            problems.append(f"{case_id}: input_chars mismatch")
        if case.get("input_bytes") != len(data):
            problems.append(f"{case_id}: input_bytes mismatch")
        profile = case.get("length_profile")
        if profile in LENGTH_BOUNDS:
            low, high = LENGTH_BOUNDS[profile]
            if not low <= len(text) <= high:
                problems.append(
                    f"{case_id}: {profile} text has {len(text)} chars, outside {low}-{high}"
                )
        digest_lines.append(
            f"{case_id}\t{route}\t{case.get('expected_outcome')}\t{actual_sha}\n"
        )
        index_lines.append(f"{case_id}\t{source_id}\t{actual_sha}\n")
        case_texts[case_id] = text

        check_keys(case, problems, case_id)

    actual_files = {path.name for path in (corpus_dir / "cases").glob("*.txt")}
    for missing in sorted(expected_case_files - actual_files):
        problems.append(f"missing case file {missing}")
    for extra in sorted(actual_files - expected_case_files):
        problems.append(f"unexpected case file {extra}")

    if manifest.get("case_count") != len(cases):
        problems.append("manifest case_count does not match the cases array")
    if len(cases) < 60:
        problems.append(f"confirmation corpus has {len(cases)} cases; minimum is 60")

    corpus_digest = sha256_hex("".join(digest_lines).encode("utf-8"))
    index_digest = sha256_hex("".join(index_lines).encode("utf-8"))
    if manifest.get("corpus_sha256") != corpus_digest:
        problems.append("corpus_sha256 does not match the rebuilt digest")
    if manifest.get("case_index_sha256") != index_digest:
        problems.append("case_index_sha256 does not match the rebuilt index")

    map_keys = {
        "allocation": "allocation",
        "balance": "category",
        "routes": "route",
        "length_profiles": "length_profile",
        "good_vs_repair": "good_vs_repair",
    }
    for manifest_key, case_key in map_keys.items():
        expected = expected_maps(cases, case_key)
        if manifest.get(manifest_key) != expected:
            problems.append(f"manifest {manifest_key} map does not match the cases")
    if manifest.get("critical_feature_counts") != expected_feature_counts(cases):
        problems.append("manifest critical_feature_counts does not match the cases")

    route_core = expected_maps(
        [case for case in cases if case.get("allocation") == "route-core"], "route"
    )
    for route in sorted(REQUIRED_ROUTES):
        if route_core.get(route, 0) < 8:
            problems.append(f"route {route} has {route_core.get(route, 0)} core cases; minimum is 8")
    if expected_maps(cases, "allocation").get("cross-cutting-adversarial") != 4:
        problems.append("the corpus must contain exactly four cross-cutting adversarial cases")

    sequencing = manifest.get("sequencing", {})
    if sequencing.get("authoring_allowed_before_finalists") is not True:
        problems.append("sequencing must record that sealed authoring is allowed before finalists")
    if not sequencing.get("execution_gate"):
        problems.append("sequencing must record the execution gate")

    route_execution = manifest.get("route_execution", {})
    if set(route_execution) != REQUIRED_ROUTES:
        problems.append("route_execution must name all seven routes")
    if not str(route_execution.get("NOTES_PROSE", "")).startswith("blocked_pending_owner_policy"):
        problems.append("NOTES_PROSE must remain blocked pending owner policy")

    held_out = manifest.get("held_out", {})
    if held_out.get("written") is not True or held_out.get("executed") is not False:
        problems.append("held_out must be written and not executed")
    if held_out.get("used_for_finalist_selection") is not False:
        problems.append("held_out must not be used for finalist selection")

    source_policy = manifest.get("source_policy", {})
    if source_policy.get("model_output_used") is not False:
        problems.append("source_policy.model_output_used must be false")
    if source_policy.get("personal_writing_used") is not False:
        problems.append("source_policy.personal_writing_used must be false")

    independence = manifest.get("independence", {})
    dev_reference = independence.get("development_corpus", {})
    dev_manifest_path = dev_dir / "manifest.json"
    dev_manifest_sha = ""
    dev_corpus_digest = ""
    dev_texts: dict[str, str] = {}
    if not dev_manifest_path.is_file():
        problems.append(f"development corpus manifest is missing at {dev_manifest_path}")
    else:
        dev_manifest_bytes = dev_manifest_path.read_bytes()
        dev_manifest_sha = sha256_hex(dev_manifest_bytes)
        if dev_manifest_sha != dev_reference.get("manifest_sha256"):
            problems.append("development manifest hash does not match the independence record")
        dev_manifest = json.loads(dev_manifest_bytes.decode("utf-8"))
        dev_lines: list[str] = []
        for entry in dev_manifest.get("cases", []):
            data = (dev_dir / entry["input"]).read_bytes()
            actual = sha256_hex(data)
            dev_lines.append(
                f"{entry['id']}\t{entry['route']}\t{entry['expected_outcome']}\t{actual}\n"
            )
            dev_texts[entry["id"]] = data.decode("utf-8")
        dev_corpus_digest = sha256_hex("".join(dev_lines).encode("utf-8"))
        if dev_corpus_digest != dev_reference.get("corpus_sha256"):
            problems.append("development corpus digest does not match the independence record")
        if dev_reference.get("case_count") != len(dev_texts):
            problems.append("development case count does not match the independence record")

    max_containment = 0.0
    nearest = None
    threshold = float(independence.get("max_five_gram_containment", 0.3))
    dev_shingles = {
        case_id: shingles(tokens(text)) for case_id, text in dev_texts.items()
    }
    dev_normalized = {case_id: normalized(text) for case_id, text in dev_texts.items()}
    for case_id, text in case_texts.items():
        if normalized(text) in dev_normalized.values():
            problems.append(f"{case_id}: exact duplicate of a development case")
        case_shingles = shingles(tokens(text))
        for dev_id, dev_set in dev_shingles.items():
            score = containment(case_shingles, dev_set)
            if score > max_containment:
                max_containment = score
                nearest = {"confirmation": case_id, "development": dev_id}
            if score > threshold:
                problems.append(
                    f"{case_id}: five-gram containment {score:.3f} with {dev_id} exceeds {threshold}"
                )

    normalized_seen: dict[str, str] = {}
    for case_id, text in case_texts.items():
        value = normalized(text)
        if value in normalized_seen:
            problems.append(f"{case_id}: exact duplicate of {normalized_seen[value]}")
        normalized_seen[value] = case_id

    max_within = 0.0
    nearest_within = None
    within_threshold = float(independence.get("max_within_corpus_five_gram_containment", 0.3))
    case_shingles = {case_id: shingles(tokens(text)) for case_id, text in case_texts.items()}
    case_ids = sorted(case_shingles)
    for index, left in enumerate(case_ids):
        for right in case_ids[index + 1 :]:
            score = containment(case_shingles[left], case_shingles[right])
            if score > max_within:
                max_within = score
                nearest_within = {"left": left, "right": right}
            if score > within_threshold:
                problems.append(
                    f"{left}/{right}: within-corpus five-gram containment {score:.3f} "
                    f"exceeds {within_threshold}"
                )

    report = {
        "ok": not problems,
        "corpus_id": manifest.get("corpus_id"),
        "corpus_sha256": corpus_digest,
        "case_index_sha256": index_digest,
        "manifest_sha256": sha256_hex(manifest_bytes),
        "case_count": len(cases),
        "routes": expected_maps(cases, "route"),
        "length_profiles": expected_maps(cases, "length_profile"),
        "good_vs_repair": expected_maps(cases, "good_vs_repair"),
        "development_manifest_sha256": dev_manifest_sha,
        "development_corpus_sha256": dev_corpus_digest,
        "max_five_gram_containment": round(max_containment, 6),
        "nearest_development_case": nearest,
        "max_within_corpus_five_gram_containment": round(max_within, 6),
        "nearest_within_corpus_pair": nearest_within,
        "problems": problems,
    }
    return report


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--corpus", type=Path, default=DEFAULT_CORPUS)
    parser.add_argument("--dev", type=Path, default=DEFAULT_DEV)
    parser.add_argument("--json", action="store_true", help="print the full report")
    args = parser.parse_args()

    report = verify(args.corpus, args.dev)
    if args.json:
        print(json.dumps(report, ensure_ascii=False, indent=2))
    else:
        print(
            f"{'ok' if report['ok'] else 'FAILED'}: {report.get('case_count', 0)} cases, "
            f"corpus {report.get('corpus_sha256', '?')[:16]}..., "
            f"max dev five-gram containment {report.get('max_five_gram_containment', 0):.3f}"
        )
        for problem in report.get("problems", []):
            print(f"- {problem}", file=sys.stderr)
    return 0 if report["ok"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
