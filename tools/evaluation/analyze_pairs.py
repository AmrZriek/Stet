#!/usr/bin/env python3
"""Analyze completed blinded ratings without choosing a winner.

Inputs are the public ``pairs.jsonl`` and completed ``ratings.jsonl``, the
public ``blind-manifest.json``, the custodian's sealed ``mapping.json`` and
``sealed-manifest.json``.  The tool validates that the pair and mapping bytes
match the recorded hashes, reveals the A/B orientation only to compute paired
counts, and reports:

* wins, ties and losses per candidate pair, overall and by route;
* paired win-minus-loss estimates with a case-resampled 95% bootstrap interval;
* the six rubric dimensions as pass/fail/not-applicable counts;
* critical failures as separate gates, never averaged into a preference score;
* unnecessary-edit counts and denominators;
* pairs with either side ``not_executed`` excluded from preferences,
  dimensions and critical denominators (an infrastructure stop is not a verdict).

It never invents a preference, never treats a repeat run as an independent case
and never declares a prompt/model/default winner.  An interval that includes
zero is reported as inconclusive, as the evaluation plan requires.
"""
from __future__ import annotations

import argparse
import hashlib
import itertools
import json
import random
import sys
from collections import defaultdict
from pathlib import Path
from typing import Any

TOOL = "analyze_pairs.py"
VERSION = 1
VALID_PREFERENCE = {"A", "B", "tie"}
DIMENSIONS = [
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


def parse_jsonl(data: bytes, label: str) -> list[dict[str, Any]]:
    rows: list[dict[str, Any]] = []
    for number, line in enumerate(data.decode("utf-8").splitlines(), 1):
        if not line.strip():
            continue
        try:
            value = json.loads(line)
        except json.JSONDecodeError as error:
            raise ValueError(f"{label}:{number}: invalid JSON: {error}") from error
        if not isinstance(value, dict):
            raise ValueError(f"{label}:{number}: each row must be an object")
        rows.append(value)
    return rows


def load_jsonl(path: Path) -> list[dict[str, Any]]:
    return parse_jsonl(path.read_bytes(), str(path))


def parse_json_object(data: bytes, label: str) -> dict[str, Any]:
    value = json.loads(data.decode("utf-8"))
    if not isinstance(value, dict):
        raise ValueError(f"{label} must be a JSON object")
    return value


def load_json_object(path: Path, label: str) -> dict[str, Any]:
    return parse_json_object(path.read_bytes(), label)


def percentile(sorted_values: list[float], fraction: float) -> float:
    if not sorted_values:
        raise ValueError("empty percentile input")
    index = int(round(fraction * (len(sorted_values) - 1)))
    return sorted_values[max(0, min(index, len(sorted_values) - 1))]


def bootstrap_interval(
    outcomes: list[int], resamples: int, seed: int, left: str, right: str, route: str
) -> list[float] | None:
    if len(outcomes) < 2:
        return None
    if resamples <= 0:
        raise ValueError("bootstrap resamples must be positive")
    material = f"{seed}\0{left}\0{right}\0{route}".encode("utf-8")
    rng = random.Random(int.from_bytes(hashlib.sha256(material).digest()[:8], "big"))
    means: list[float] = []
    size = len(outcomes)
    for _ in range(resamples):
        total = 0
        for _ in range(size):
            total += rng.choice(outcomes)
        means.append(total / size)
    means.sort()
    return [round(percentile(means, 0.025), 6), round(percentile(means, 0.975), 6)]


def summarize(
    outcomes: list[int],
    resamples: int,
    seed: int,
    left: str,
    right: str,
    route: str,
) -> dict[str, Any]:
    wins = sum(1 for value in outcomes if value > 0)
    losses = sum(1 for value in outcomes if value < 0)
    ties = len(outcomes) - wins - losses
    n = len(outcomes)
    estimate = (wins - losses) / n if n else None
    interval = bootstrap_interval(outcomes, resamples, seed, left, right, route)
    if interval is None or estimate is None:
        position = "insufficient_data"
    elif interval[0] <= 0 <= interval[1]:
        position = "inconclusive"
    elif interval[0] > 0:
        position = "positive"
    else:
        position = "negative"
    return {
        "cases": n,
        "wins": wins,
        "ties": ties,
        "losses": losses,
        "win_minus_loss": round(estimate, 6) if estimate is not None else None,
        "ci95": interval,
        "bootstrap_resamples": resamples if interval is not None else 0,
        "interval_position": position,
    }


def empty_dimension() -> dict[str, int]:
    return {"pass": 0, "fail": 0, "not_applicable": 0}


def validate_output(rating: dict[str, Any], side: str, pair_id: str) -> None:
    output = rating.get(side)
    if not isinstance(output, dict):
        raise ValueError(f"{pair_id}: rating.{side} must be an object")
    for field in DIMENSIONS:
        value = output.get(field)
        if value not in RATING_VALUES:
            raise ValueError(f"{pair_id}: rating.{side}.{field} is missing or invalid")
    if output.get("critical_flag") not in CRITICAL_VALUES:
        raise ValueError(f"{pair_id}: rating.{side}.critical_flag is missing or invalid")
    edits = output.get("unnecessary_edits")
    if not isinstance(edits, list) or not all(isinstance(item, str) for item in edits):
        raise ValueError(f"{pair_id}: rating.{side}.unnecessary_edits must be a string array")
    if not isinstance(output.get("evidence", ""), str):
        raise ValueError(f"{pair_id}: rating.{side}.evidence must be a string")


def analyze(
    pairs_path: Path,
    ratings_path: Path,
    mapping_path: Path,
    manifest_path: Path | None = None,
    sealed_manifest_path: Path | None = None,
    bootstrap_resamples: int = 10_000,
    seed: int = 20261018,
) -> dict[str, Any]:
    if manifest_path is None or sealed_manifest_path is None:
        raise ValueError("analysis requires both the public and sealed blind manifests")
    pairs_bytes = pairs_path.read_bytes()
    mapping_bytes = mapping_path.read_bytes()
    pairs = parse_jsonl(pairs_bytes, str(pairs_path))
    ratings = load_jsonl(ratings_path)
    mapping = parse_json_object(mapping_bytes, "mapping.json")
    public_manifest = load_json_object(manifest_path, "public blind manifest")
    sealed_manifest = load_json_object(sealed_manifest_path, "sealed blind manifest")

    if public_manifest.get("tool") != "blind_pairs.py" or public_manifest.get("version") != 1:
        raise ValueError("unexpected public blind manifest")
    if sealed_manifest.get("tool") != "blind_pairs.py" or sealed_manifest.get("version") != 1:
        raise ValueError("unexpected sealed blind manifest")

    pairs_sha256 = sha256_hex(pairs_bytes)
    if public_manifest.get("pairs_sha256") != pairs_sha256:
        raise ValueError("pairs.jsonl does not match the public blind manifest")
    if sealed_manifest.get("pairs_sha256") != pairs_sha256:
        raise ValueError("pairs.jsonl does not match the sealed manifest")
    if sealed_manifest.get("mapping_sha256") != sha256_hex(mapping_bytes):
        raise ValueError("mapping.json does not match the sealed manifest")
    if sealed_manifest.get("ratings_sha256") != public_manifest.get("ratings_sha256"):
        raise ValueError("sealed and public manifests disagree on the ratings template")

    corpus_id = public_manifest.get("corpus_id")
    corpus_sha256 = public_manifest.get("corpus_sha256")
    if not isinstance(corpus_id, str) or not corpus_id:
        raise ValueError("public blind manifest has no corpus_id")
    if not isinstance(corpus_sha256, str) or not corpus_sha256:
        raise ValueError("public blind manifest has no corpus_sha256")
    for label, value in (
        ("sealed manifest", sealed_manifest),
        ("mapping.json", mapping),
    ):
        if value.get("corpus_id") != corpus_id or value.get("corpus_sha256") != corpus_sha256:
            raise ValueError(f"{label} corpus identity does not match the public manifest")

    if not all(
        isinstance(row, dict) and isinstance(row.get("pair_id"), str) and row["pair_id"]
        for row in pairs
    ):
        raise ValueError("each pair row needs a non-empty string pair_id")
    pair_by_id = {row["pair_id"]: row for row in pairs}
    if len(pair_by_id) != len(pairs):
        raise ValueError("duplicate pair_id in pairs.jsonl")
    if not all(
        isinstance(row, dict) and isinstance(row.get("pair_id"), str) and row["pair_id"]
        for row in ratings
    ):
        raise ValueError("each rating row needs a non-empty string pair_id")
    rating_by_id = {row["pair_id"]: row for row in ratings}
    if len(rating_by_id) != len(ratings):
        raise ValueError("duplicate pair_id in ratings.jsonl")
    if set(pair_by_id) != set(rating_by_id):
        raise ValueError("ratings.jsonl does not cover exactly the pairs in pairs.jsonl")

    mapping_rows = mapping.get("pairs")
    if not isinstance(mapping_rows, list):
        raise ValueError("mapping.json must contain a pairs array")
    mapping_by_id: dict[str, dict[str, Any]] = {}
    for row in mapping_rows:
        if not isinstance(row, dict) or not isinstance(row.get("pair_id"), str):
            raise ValueError("each mapping row needs a string pair_id")
        pair_id = row["pair_id"]
        if pair_id in mapping_by_id:
            raise ValueError(f"duplicate pair_id in mapping.json: {pair_id}")
        mapping_by_id[pair_id] = row
    if set(mapping_by_id) != set(pair_by_id):
        raise ValueError("mapping.json does not cover exactly the pairs in pairs.jsonl")

    candidates = sealed_manifest.get("candidates")
    if (
        not isinstance(candidates, list)
        or len(candidates) < 2
        or not all(isinstance(candidate, str) and candidate for candidate in candidates)
        or len(set(candidates)) != len(candidates)
    ):
        raise ValueError("sealed manifest must list at least two unique candidate ids")
    candidates = sorted(candidates)
    mapping_candidates = mapping.get("candidates")
    if (
        not isinstance(mapping_candidates, list)
        or not all(isinstance(candidate, str) for candidate in mapping_candidates)
        or sorted(mapping_candidates) != candidates
    ):
        raise ValueError("mapping.json candidates do not match the sealed manifest")
    if mapping.get("seed") != sealed_manifest.get("seed"):
        raise ValueError("mapping.json seed does not match the sealed manifest")
    if mapping.get("bundle_sha256") != sealed_manifest.get("bundle_sha256"):
        raise ValueError("mapping.json bundle hash does not match the sealed manifest")
    if mapping.get("pairs_sha256") != pairs_sha256:
        raise ValueError("mapping.json pairs hash does not match pairs.jsonl")
    if mapping.get("ratings_sha256") != public_manifest.get("ratings_sha256"):
        raise ValueError("mapping.json ratings hash does not match the public manifest")

    if public_manifest.get("pair_count") != len(pairs):
        raise ValueError("public blind manifest pair_count does not match pairs.jsonl")
    case_ids: set[str] = set()
    for row in pair_by_id.values():
        case_id = row.get("case_id")
        if not isinstance(case_id, str) or not case_id:
            raise ValueError("each pair row needs a non-empty string case_id")
        case_ids.add(case_id)
    if public_manifest.get("case_count") != len(case_ids):
        raise ValueError("public blind manifest case_count does not match pairs.jsonl")

    expected_assignments = set(itertools.combinations(candidates, 2))
    assignments_by_case: dict[str, set[tuple[str, str]]] = defaultdict(set)
    for pair_id, mapping_row in mapping_by_id.items():
        pair = pair_by_id[pair_id]
        case_id = pair["case_id"]
        if mapping_row.get("case_id") != case_id:
            raise ValueError(f"{pair_id}: mapping case_id does not match the pair")
        candidate_a = mapping_row.get("candidate_a")
        candidate_b = mapping_row.get("candidate_b")
        if candidate_a not in candidates or candidate_b not in candidates:
            raise ValueError(f"{pair_id}: mapping names an unknown candidate")
        if candidate_a == candidate_b:
            raise ValueError(f"{pair_id}: a pair needs two distinct candidates")
        assignment = tuple(sorted((candidate_a, candidate_b)))
        if assignment in assignments_by_case[case_id]:
            raise ValueError(f"{case_id}: duplicate candidate assignment in mapping.json")
        assignments_by_case[case_id].add(assignment)
    for case_id in sorted(case_ids):
        if assignments_by_case.get(case_id, set()) != expected_assignments:
            raise ValueError(
                f"{case_id}: mapping.json does not assign every candidate pair exactly once"
            )

    comparisons: dict[tuple[str, str], dict[str, list[tuple[str, int]]]] = defaultdict(
        lambda: defaultdict(list)
    )
    dimension_counts: dict[str, dict[str, dict[str, int]]] = {
        candidate: {field: empty_dimension() for field in DIMENSIONS}
        for candidate in candidates
    }
    critical_counts: dict[str, dict[str, Any]] = {
        candidate: {
            "outputs": 0,
            "critical_outputs": 0,
            "by_flag": defaultdict(int),
            "by_route": defaultdict(int),
        }
        for candidate in candidates
    }
    unnecessary_edits: dict[str, dict[str, int]] = {
        candidate: {"pairs_with_edits": 0, "total_spans": 0} for candidate in candidates
    }
    preference_counts = {"A": 0, "B": 0, "tie": 0}
    not_executed_pairs = 0

    for pair_id, pair in pair_by_id.items():
        mapping_row = mapping_by_id[pair_id]
        if mapping_row.get("case_id") != pair.get("case_id"):
            raise ValueError(f"{pair_id}: mapping case_id does not match the pair")
        candidate_a = mapping_row.get("candidate_a")
        candidate_b = mapping_row.get("candidate_b")
        if candidate_a not in candidates or candidate_b not in candidates:
            raise ValueError(f"{pair_id}: mapping names an unknown candidate")
        if candidate_a == candidate_b:
            raise ValueError(f"{pair_id}: a pair needs two distinct candidates")

        rating = rating_by_id[pair_id]
        if rating.get("case_id") != pair.get("case_id"):
            raise ValueError(f"{pair_id}: rating case_id does not match the pair")
        preference = rating.get("preference")
        if preference not in VALID_PREFERENCE:
            raise ValueError(f"{pair_id}: preference is missing or invalid")
        validate_output(rating, "a", pair_id)
        validate_output(rating, "b", pair_id)

        if pair.get("a_status") == "not_executed" or pair.get("b_status") == "not_executed":
            not_executed_pairs += 1
            continue

        preference_counts[preference] += 1

        left, right = sorted([candidate_a, candidate_b])
        if preference == "tie":
            outcome = 0
        else:
            winner = candidate_a if preference == "A" else candidate_b
            outcome = 1 if winner == left else -1
        comparisons[(left, right)][pair["route"]].append((pair["case_id"], outcome))

        for side, candidate in (("a", candidate_a), ("b", candidate_b)):
            output = rating[side]
            for field in DIMENSIONS:
                dimension_counts[candidate][field][output[field]] += 1
            critical = output["critical_flag"]
            critical_counts[candidate]["outputs"] += 1
            if critical != "none":
                critical_counts[candidate]["critical_outputs"] += 1
                critical_counts[candidate]["by_flag"][critical] += 1
                critical_counts[candidate]["by_route"][pair["route"]] += 1
            edits = output["unnecessary_edits"]
            if edits:
                unnecessary_edits[candidate]["pairs_with_edits"] += 1
                unnecessary_edits[candidate]["total_spans"] += len(edits)

    comparison_reports: list[dict[str, Any]] = []
    for (left, right) in sorted(comparisons):
        routes = comparisons[(left, right)]
        overall_cases = [
            outcome
            for route_cases in routes.values()
            for _, outcome in route_cases
        ]
        report = {
            "candidate_left": left,
            "candidate_right": right,
            "overall": summarize(
                overall_cases, bootstrap_resamples, seed, left, right, "all"
            ),
            "by_route": {},
        }
        for route in sorted(routes):
            report["by_route"][route] = summarize(
                [outcome for _, outcome in routes[route]],
                bootstrap_resamples,
                seed,
                left,
                right,
                route,
            )
        comparison_reports.append(report)

    dimension_report: dict[str, dict[str, Any]] = {}
    for candidate in candidates:
        fields: dict[str, Any] = {}
        for field in DIMENSIONS:
            counts = dimension_counts[candidate][field]
            denominator = counts["pass"] + counts["fail"]
            fields[field] = {
                **counts,
                "rate": round(counts["pass"] / denominator, 6) if denominator else None,
            }
        dimension_report[candidate] = fields

    critical_report: dict[str, Any] = {}
    for candidate in candidates:
        counts = critical_counts[candidate]
        critical_report[candidate] = {
            "outputs": counts["outputs"],
            "critical_outputs": counts["critical_outputs"],
            "by_flag": dict(sorted(counts["by_flag"].items())),
            "by_route": dict(sorted(counts["by_route"].items())),
        }

    return {
        "tool": TOOL,
        "version": VERSION,
        "corpus_id": corpus_id,
        "corpus_sha256": corpus_sha256,
        "pair_count": len(pairs),
        "case_count": len(case_ids),
        "candidates": candidates,
        "ratings": {
            "pairs": len(ratings),
            "complete": True,
            "preference_counts": preference_counts,
        },
        "execution": {
            "pairs": len(pairs),
            "comparable_pairs": len(pairs) - not_executed_pairs,
            "not_executed_pairs": not_executed_pairs,
            "rule": (
                "A pair with either side not_executed is excluded from preferences, "
                "dimensions and critical denominators; an infrastructure stop is not "
                "a model verdict."
            ),
        },
        "comparisons": comparison_reports,
        "dimensions": dimension_report,
        "critical_failures": critical_report,
        "unnecessary_edits": unnecessary_edits,
        "decision": {
            "declared_winner": None,
            "rule": (
                "Critical failures are gates, not points. A comparison whose 95% paired "
                "bootstrap interval includes zero is inconclusive. No automated judge may "
                "choose a prompt, model or default; human preference and adjudication follow."
            ),
            "note": "This report contains no automatic winner or release decision.",
        },
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--pairs", type=Path, required=True)
    parser.add_argument("--ratings", type=Path, required=True)
    parser.add_argument("--mapping", type=Path, required=True)
    parser.add_argument("--out", type=Path)
    parser.add_argument("--bootstrap", type=int, default=10_000)
    parser.add_argument("--seed", type=int, default=20261018)
    parser.add_argument("--manifest", type=Path, required=True)
    parser.add_argument("--sealed-manifest", type=Path, required=True)
    args = parser.parse_args()

    try:
        report = analyze(
            args.pairs,
            args.ratings,
            args.mapping,
            args.manifest,
            args.sealed_manifest,
            bootstrap_resamples=args.bootstrap,
            seed=args.seed,
        )
    except (OSError, ValueError) as error:
        print(f"analyze_pairs: {error}", file=sys.stderr)
        return 1

    data = (json.dumps(report, ensure_ascii=False, indent=2) + "\n").encode("utf-8")
    if args.out is None:
        sys.stdout.buffer.write(data)
    else:
        try:
            with args.out.open("xb") as handle:
                handle.write(data)
        except FileExistsError:
            print(f"analyze_pairs: refusing to overwrite {args.out}", file=sys.stderr)
            return 1
        except OSError as error:
            print(f"analyze_pairs: cannot write {args.out}: {error}", file=sys.stderr)
            return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
