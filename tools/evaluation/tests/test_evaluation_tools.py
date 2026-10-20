"""Tests for the confirmation verifier and blinded evaluation tools.

Run from the repository root:

    python -m unittest discover -s tools/evaluation/tests -v
"""
from __future__ import annotations

import hashlib
import io
import json
import shutil
import sys
import tempfile
import unittest
from contextlib import contextmanager, redirect_stderr
from pathlib import Path
from unittest import mock

TOOLS = Path(__file__).resolve().parents[1]
ROOT = TOOLS.parents[1]
sys.path.insert(0, str(TOOLS))

import analyze_pairs  # noqa: E402
import author_confirmation  # noqa: E402
import blind_pairs  # noqa: E402
import verify_confirmation  # noqa: E402

CORPUS = ROOT / "fixtures" / "eval-confirmation-2026-10-18"
DEV = ROOT / "fixtures" / "eval-2026-10-17"

EXPECTED_CORPUS_SHA256 = "5a725fa70aa27d59bb9c258defc362614317986af9fb19a5a7b468b492474acf"
EXPECTED_INDEX_SHA256 = "7a3e0ec11f4b6c2be6a8b6ea03514d2203b24c4ea5875b87cb004a9fe99c8ae4"
EXPECTED_MANIFEST_SHA256 = "c50d12350e7a755cb858d92e822f72bec4ee3c91e1f51abc9179be88ee0cc337"


def scratch_directory() -> str:
    root = ROOT / ".runtime" / "remaining-2026-10-18" / "evaluation-tool-tests"
    root.mkdir(parents=True, exist_ok=True)
    return tempfile.mkdtemp(prefix="run-", dir=root)


@contextmanager
def retained_scratch():
    yield scratch_directory()


def sha256_hex(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def write_json(path: Path, value: object) -> None:
    path.write_text(json.dumps(value, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def recompute_manifest(corpus: Path) -> dict:
    manifest_path = corpus / "manifest.json"
    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    digest_lines: list[str] = []
    index_lines: list[str] = []
    for entry in manifest["cases"]:
        data = (corpus / entry["input"]).read_bytes()
        text = data.decode("utf-8")
        entry["input_sha256"] = sha256_hex(data)
        entry["input_chars"] = len(text)
        entry["input_bytes"] = len(data)
        digest_lines.append(
            f"{entry['id']}\t{entry['route']}\t{entry['expected_outcome']}\t{entry['input_sha256']}\n"
        )
        index_lines.append(
            f"{entry['id']}\t{entry['source_id']}\t{entry['input_sha256']}\n"
        )
    manifest["corpus_sha256"] = sha256_hex("".join(digest_lines).encode("utf-8"))
    manifest["case_index_sha256"] = sha256_hex("".join(index_lines).encode("utf-8"))
    write_json(manifest_path, manifest)
    return manifest


def make_bundle(path: Path, cases: list[dict], candidates: list[str]) -> Path:
    results = []
    for case in cases:
        for index, candidate in enumerate(candidates):
            results.append(
                {
                    "case_id": case["id"],
                    "candidate": candidate,
                    "status": "ok",
                    "output": f"output {index + 1} for {case['id']}",
                }
            )
    write_json(
        path,
        {
            "bundle_id": "test-bundle",
            "corpus_id": "STET-EVAL-CONFIRM-2026-10-18",
            "corpus_sha256": EXPECTED_CORPUS_SHA256,
            "results": results,
        },
    )
    return path


def make_ratings(pairs_path: Path, mapping_path: Path, path: Path) -> None:
    pairs = [json.loads(line) for line in pairs_path.read_text(encoding="utf-8").splitlines()]
    mapping = json.loads(mapping_path.read_text(encoding="utf-8"))
    by_id = {row["pair_id"]: row for row in mapping["pairs"]}
    rows = []
    for index, pair in enumerate(pairs):
        mapping_row = by_id[pair["pair_id"]]
        candidate_a = mapping_row["candidate_a"]
        if index < 20:
            winner = "baseline"
            preference = "A" if candidate_a == winner else "B"
        elif index < 40:
            preference = "tie"
        else:
            winner = "finalist"
            preference = "A" if candidate_a == winner else "B"

        def side(candidate: str) -> dict:
            critical = "none"
            if candidate == "baseline" and index < 2:
                critical = "invented_or_reversed_fact"
            if candidate == "finalist" and index < 1:
                critical = "obeyed_input_instruction"
            return {
                "task_repair": "pass",
                "unnecessary_edits": [],
                "semantic_fidelity": "pass",
                "voice_register": "pass",
                "content_as_data": "pass",
                "protection_structure": "pass",
                "protocol_completeness": "pass",
                "critical_flag": critical,
                "evidence": "",
            }

        rows.append(
            {
                "pair_id": pair["pair_id"],
                "case_id": pair["case_id"],
                "preference": preference,
                "a": side(candidate_a),
                "b": side(mapping_row["candidate_b"]),
                "notes": "",
            }
        )
    path.write_text(
        "\n".join(json.dumps(row, ensure_ascii=False) for row in rows) + "\n",
        encoding="utf-8",
    )


class ConfirmationCorpusTests(unittest.TestCase):
    def test_frozen_corpus_has_exact_hashes_and_balance(self) -> None:
        report = verify_confirmation.verify(CORPUS, DEV)
        self.assertTrue(report["ok"], report["problems"])
        self.assertEqual(report["case_count"], 60)
        self.assertEqual(report["corpus_sha256"], EXPECTED_CORPUS_SHA256)
        self.assertEqual(report["case_index_sha256"], EXPECTED_INDEX_SHA256)
        self.assertEqual(report["manifest_sha256"], EXPECTED_MANIFEST_SHA256)
        self.assertEqual(
            report["routes"],
            {
                "DICTATION": 8,
                "EXISTING_NOTES": 9,
                "FULL": 10,
                "NOTES_PROSE": 8,
                "PROFESSIONAL": 8,
                "REWRITE": 9,
                "SPELLING": 8,
            },
        )
        self.assertEqual(
            report["length_profiles"],
            {"near-budget": 4, "ordinary": 43, "overflow": 3, "short": 10},
        )
        self.assertEqual(
            report["good_vs_repair"],
            {"already-good": 10, "mixed": 8, "not-applicable": 2, "repair-needed": 40},
        )
        self.assertLessEqual(report["max_five_gram_containment"], 0.3)
        self.assertLessEqual(report["max_within_corpus_five_gram_containment"], 0.3)

    def test_authored_table_matches_the_frozen_files(self) -> None:
        self.assertEqual(author_confirmation.verify_files(author_confirmation.materialise()), [])

    def test_dev_corpus_is_byte_identical(self) -> None:
        manifest = json.loads((DEV / "manifest.json").read_bytes().decode("utf-8"))
        self.assertEqual(manifest["corpus_sha256"], "3be6b65f7dd083a068b55ec92c212b78d0be3d2e2bbe7d7050bad08274569997")
        self.assertEqual(
            sha256_hex((DEV / "manifest.json").read_bytes()),
            "f11c8b42d0b4ebf418c15a4ce5b2032295e9745c67e3a9524941f8a5c38bfe0b",
        )

    def test_duplicate_development_body_is_rejected(self) -> None:
        with retained_scratch() as temporary:
            copy = Path(temporary) / "corpus"
            shutil.copytree(CORPUS, copy)
            dev_text = (DEV / "cases" / "EV-001.txt").read_text(encoding="utf-8")
            (copy / "cases" / "CF-001.txt").write_text(dev_text, encoding="utf-8")
            recompute_manifest(copy)
            report = verify_confirmation.verify(copy, DEV)
            self.assertFalse(report["ok"])
            self.assertTrue(any("exact duplicate" in problem for problem in report["problems"]))

    def test_embedded_output_key_is_rejected(self) -> None:
        with retained_scratch() as temporary:
            copy = Path(temporary) / "corpus"
            shutil.copytree(CORPUS, copy)
            manifest_path = copy / "manifest.json"
            manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
            manifest["cases"][0]["output"] = "a model result"
            write_json(manifest_path, manifest)
            report = verify_confirmation.verify(copy, DEV)
            self.assertFalse(report["ok"])
            self.assertTrue(any("forbidden key 'output'" in problem for problem in report["problems"]))

    def test_missing_case_file_is_rejected(self) -> None:
        with retained_scratch() as temporary:
            copy = Path(temporary) / "corpus"
            shutil.copytree(CORPUS, copy)
            (copy / "cases" / "CF-060.txt").rename(copy / "cases" / "CF-060.txt.removed-for-test")
            report = verify_confirmation.verify(copy, DEV)
            self.assertFalse(report["ok"])
            self.assertTrue(any("missing case file CF-060.txt" in problem for problem in report["problems"]))

    def test_load_corpus_recomputes_digests_instead_of_trusting_the_manifest(self) -> None:
        with retained_scratch() as temporary:
            copy = Path(temporary) / "corpus"
            shutil.copytree(CORPUS, copy)
            manifest_path = copy / "manifest.json"
            manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
            entry = manifest["cases"][0]
            case_path = copy / entry["input"]
            data = case_path.read_bytes().replace(b"quarterly", b"annual")
            case_path.write_bytes(data)
            entry["input_sha256"] = sha256_hex(data)
            entry["input_chars"] = len(data.decode("utf-8"))
            entry["input_bytes"] = len(data)
            write_json(manifest_path, manifest)
            with self.assertRaises(ValueError) as context:
                blind_pairs.load_corpus(copy)
            self.assertIn("corpus verification failed", str(context.exception))


class BlindToolsTests(unittest.TestCase):
    def setUp(self) -> None:
        self.root = Path(scratch_directory())
        manifest = json.loads((CORPUS / "manifest.json").read_text(encoding="utf-8"))
        self.cases = manifest["cases"]
        self.bundle = make_bundle(
            self.root / "bundle.json", self.cases, ["baseline", "finalist"]
        )
        self.public = self.root / "public"
        self.sealed = self.root / "sealed"
        self.manifest = blind_pairs.create_blind_pairs(
            CORPUS,
            self.bundle,
            ["baseline", "finalist"],
            seed=42,
            public_dir=self.public,
            sealed_dir=self.sealed,
        )
        self.public_manifest = self.public / "blind-manifest.json"
        self.sealed_manifest = self.sealed / "sealed-manifest.json"

    def test_pairs_are_complete_and_do_not_name_candidates(self) -> None:
        self.assertEqual(self.manifest["pair_count"], 60)
        pairs_text = (self.public / "pairs.jsonl").read_text(encoding="utf-8")
        ratings_text = (self.public / "ratings.jsonl").read_text(encoding="utf-8")
        self.assertNotIn('"candidate_a"', pairs_text)
        self.assertNotIn('"candidate_b"', pairs_text)
        self.assertNotIn("baseline", pairs_text)
        self.assertNotIn("finalist", pairs_text)
        self.assertNotIn("candidate_a", ratings_text)
        self.assertNotIn("baseline", ratings_text)
        self.assertNotIn("finalist", ratings_text)
        mapping = json.loads((self.sealed / "mapping.json").read_text(encoding="utf-8"))
        self.assertEqual(len(mapping["pairs"]), 60)
        orientations = {
            row["candidate_a"] for row in mapping["pairs"]
        }
        self.assertEqual(orientations, {"baseline", "finalist"})

    def test_pairs_include_hash_bound_source_text(self) -> None:
        pairs = [
            json.loads(line)
            for line in (self.public / "pairs.jsonl").read_text(encoding="utf-8").splitlines()
        ]
        case_by_id = {case["id"]: case for case in self.cases}
        self.assertEqual(len(pairs), 60)
        for pair in pairs:
            case = case_by_id[pair["case_id"]]
            data = (CORPUS / case["input"]).read_bytes()
            self.assertEqual(pair["source_text"], data.decode("utf-8"))
            self.assertEqual(pair["source_sha256"], sha256_hex(data))
            self.assertEqual(pair["source_sha256"], case["input_sha256"])
            self.assertEqual(pair["source_chars"], len(data.decode("utf-8")))
            self.assertEqual(pair["source_bytes"], len(data))

    def test_public_manifest_exposes_no_assignment_inputs(self) -> None:
        public_manifest = json.loads(self.public_manifest.read_text(encoding="utf-8"))
        for secret in (
            "seed",
            "candidates",
            "algorithm",
            "mapping_sha256",
            "mapping",
            "order",
        ):
            self.assertNotIn(secret, public_manifest)
        public_text = self.public_manifest.read_text(encoding="utf-8")
        self.assertNotIn("seed", public_text)
        self.assertNotIn("candidate", public_text.casefold())
        self.assertNotIn("baseline", public_text)
        self.assertNotIn("finalist", public_text)
        self.assertNotIn("rotation", public_text.casefold())
        # The public package still has everything needed to rate and check pairs.
        self.assertEqual(public_manifest["pairs_sha256"], sha256_hex((self.public / "pairs.jsonl").read_bytes()))
        self.assertEqual(public_manifest["case_count"], 60)
        self.assertEqual(public_manifest["pair_count"], 60)
        sealed_manifest = json.loads(self.sealed_manifest.read_text(encoding="utf-8"))
        self.assertEqual(sealed_manifest["seed"], 42)
        self.assertEqual(sealed_manifest["candidates"], ["baseline", "finalist"])
        self.assertIn("(seed, case_id, left, right)", sealed_manifest["algorithm"])
        self.assertEqual(
            sealed_manifest["mapping_sha256"],
            sha256_hex((self.sealed / "mapping.json").read_bytes()),
        )
        self.assertEqual(
            sealed_manifest["pairs_sha256"],
            sha256_hex((self.public / "pairs.jsonl").read_bytes()),
        )


        public_two = self.root / "public-two"
        sealed_two = self.root / "sealed-two"
        blind_pairs.create_blind_pairs(
            CORPUS,
            self.bundle,
            ["baseline", "finalist"],
            seed=42,
            public_dir=public_two,
            sealed_dir=sealed_two,
        )
        self.assertEqual(
            (self.public / "pairs.jsonl").read_bytes(),
            (public_two / "pairs.jsonl").read_bytes(),
        )
        self.assertEqual(
            (self.sealed / "mapping.json").read_bytes(),
            (sealed_two / "mapping.json").read_bytes(),
        )

    def test_a_different_seed_changes_at_least_one_orientation(self) -> None:
        public_two = self.root / "public-three"
        sealed_two = self.root / "sealed-three"
        blind_pairs.create_blind_pairs(
            CORPUS,
            self.bundle,
            ["baseline", "finalist"],
            seed=43,
            public_dir=public_two,
            sealed_dir=sealed_two,
        )
        self.assertNotEqual(
            (self.sealed / "mapping.json").read_bytes(),
            (sealed_two / "mapping.json").read_bytes(),
        )

    def test_existing_output_directory_is_refused(self) -> None:
        with self.assertRaises(FileExistsError):
            blind_pairs.create_blind_pairs(
                CORPUS,
                self.bundle,
                ["baseline", "finalist"],
                seed=42,
                public_dir=self.public,
                sealed_dir=self.root / "another-sealed",
            )

    def test_nested_output_directories_are_refused_before_writes(self) -> None:
        base = self.root / "nested"
        cases = [
            (base, base / "sealed"),
            (base / "public", base),
            (base, base),
        ]
        for index, (public_dir, sealed_dir) in enumerate(cases):
            with self.subTest(index=index):
                with self.assertRaises(ValueError):
                    blind_pairs.create_blind_pairs(
                        CORPUS,
                        self.bundle,
                        ["baseline", "finalist"],
                        seed=42,
                        public_dir=public_dir,
                        sealed_dir=sealed_dir,
                    )
                self.assertFalse(base.exists())

    def test_cli_creates_public_and_sealed_packages(self) -> None:
        bundle = make_bundle(
            self.root / "cli-bundle.json", self.cases, ["baseline", "finalist"]
        )
        public_dir = self.root / "cli-public"
        sealed_dir = self.root / "cli-sealed"
        argv = [
            "blind_pairs.py",
            "create",
            "--bundle",
            str(bundle),
            "--candidates",
            "baseline,finalist",
            "--seed",
            "42",
            "--public-dir",
            str(public_dir),
            "--sealed-dir",
            str(sealed_dir),
        ]
        with mock.patch.object(sys, "argv", argv):
            self.assertEqual(blind_pairs.main(), 0)
        self.assertTrue((public_dir / "pairs.jsonl").is_file())
        self.assertTrue((public_dir / "ratings.jsonl").is_file())
        self.assertTrue((public_dir / "blind-manifest.json").is_file())
        self.assertTrue((sealed_dir / "mapping.json").is_file())
        self.assertTrue((sealed_dir / "sealed-manifest.json").is_file())

    def test_write_once_refuses_an_existing_file(self) -> None:
        path = self.root / "existing.txt"
        path.write_bytes(b"keep")
        with self.assertRaises(FileExistsError):
            blind_pairs.write_once(path, b"replacement")
        self.assertEqual(path.read_bytes(), b"keep")

    def test_incomplete_bundle_is_refused(self) -> None:
        bundle = json.loads(self.bundle.read_text(encoding="utf-8"))
        bundle["results"] = bundle["results"][:-1]
        write_json(self.bundle, bundle)
        with self.assertRaises(ValueError):
            blind_pairs.create_blind_pairs(
                CORPUS,
                self.bundle,
                ["baseline", "finalist"],
                seed=42,
                public_dir=self.root / "incomplete-public",
                sealed_dir=self.root / "incomplete-sealed",
            )

    def test_bundle_requires_exact_corpus_identity(self) -> None:
        for field in ("corpus_id", "corpus_sha256"):
            for mode in ("missing", "wrong"):
                with self.subTest(field=field, mode=mode):
                    bundle_path = make_bundle(
                        self.root / f"bundle-{field}-{mode}.json",
                        self.cases,
                        ["baseline", "finalist"],
                    )
                    bundle = json.loads(bundle_path.read_text(encoding="utf-8"))
                    if mode == "missing":
                        del bundle[field]
                    else:
                        bundle[field] = "not-the-frozen-corpus"
                    write_json(bundle_path, bundle)
                    public_dir = self.root / f"{field}-{mode}-public"
                    sealed_dir = self.root / f"{field}-{mode}-sealed"
                    with self.assertRaises(ValueError):
                        blind_pairs.create_blind_pairs(
                            CORPUS,
                            bundle_path,
                            ["baseline", "finalist"],
                            seed=42,
                            public_dir=public_dir,
                            sealed_dir=sealed_dir,
                        )
                    self.assertFalse(public_dir.exists())
                    self.assertFalse(sealed_dir.exists())

    def test_analysis_excludes_pairs_with_a_not_executed_side(self) -> None:
        bundle = json.loads(self.bundle.read_text(encoding="utf-8"))
        target = self.cases[0]["id"]
        for row in bundle["results"]:
            if row["case_id"] == target:
                row["status"] = "not_executed"
                row["output"] = ""
        bundle_path = self.root / "bundle-not-executed.json"
        write_json(bundle_path, bundle)
        public = self.root / "not-executed-public"
        sealed = self.root / "not-executed-sealed"
        blind_pairs.create_blind_pairs(
            CORPUS,
            bundle_path,
            ["baseline", "finalist"],
            seed=42,
            public_dir=public,
            sealed_dir=sealed,
        )
        ratings = self.root / "not-executed-ratings.jsonl"
        make_ratings(public / "pairs.jsonl", sealed / "mapping.json", ratings)
        report = analyze_pairs.analyze(
            public / "pairs.jsonl",
            ratings,
            sealed / "mapping.json",
            public / "blind-manifest.json",
            sealed / "sealed-manifest.json",
            bootstrap_resamples=100,
            seed=7,
        )
        self.assertEqual(report["execution"]["not_executed_pairs"], 1)
        self.assertEqual(report["execution"]["comparable_pairs"], 59)
        comparison = next(
            row
            for row in report["comparisons"]
            if row["candidate_left"] == "baseline" and row["candidate_right"] == "finalist"
        )
        self.assertEqual(comparison["overall"]["cases"], 59)
        self.assertEqual(report["dimensions"]["baseline"]["task_repair"]["pass"], 59)
        self.assertEqual(report["critical_failures"]["baseline"]["outputs"], 59)
        self.assertEqual(report["critical_failures"]["baseline"]["critical_outputs"], 1)
        self.assertEqual(report["critical_failures"]["finalist"]["critical_outputs"], 0)
        counted = sum(report["ratings"]["preference_counts"].values())
        self.assertEqual(counted, 59)

    def test_analysis_reports_counts_and_never_declares_a_winner(self) -> None:
        ratings = self.root / "completed-ratings.jsonl"
        make_ratings(self.public / "pairs.jsonl", self.sealed / "mapping.json", ratings)
        report = analyze_pairs.analyze(
            self.public / "pairs.jsonl",
            ratings,
            self.sealed / "mapping.json",
            self.public_manifest,
            self.sealed_manifest,
            bootstrap_resamples=500,
            seed=7,
        )
        self.assertIsNone(report["decision"]["declared_winner"])
        recorded = [
            json.loads(line)["preference"]
            for line in ratings.read_text(encoding="utf-8").splitlines()
        ]
        self.assertEqual(
            report["ratings"],
            {
                "pairs": 60,
                "complete": True,
                "preference_counts": {
                    "A": recorded.count("A"),
                    "B": recorded.count("B"),
                    "tie": recorded.count("tie"),
                },
            },
        )
        self.assertEqual(recorded.count("tie"), 20)
        self.assertEqual(recorded.count("A") + recorded.count("B"), 40)
        comparison = next(
            row
            for row in report["comparisons"]
            if row["candidate_left"] == "baseline" and row["candidate_right"] == "finalist"
        )
        overall = comparison["overall"]
        self.assertEqual(
            (overall["wins"], overall["ties"], overall["losses"], overall["cases"]),
            (20, 20, 20, 60),
        )
        self.assertEqual(overall["win_minus_loss"], 0.0)
        self.assertEqual(overall["interval_position"], "inconclusive")
        self.assertIsNotNone(overall["ci95"])
        self.assertEqual(report["critical_failures"]["baseline"]["critical_outputs"], 2)
        self.assertEqual(report["critical_failures"]["finalist"]["critical_outputs"], 1)
        self.assertEqual(report["dimensions"]["baseline"]["task_repair"]["pass"], 60)
        self.assertEqual(report["unnecessary_edits"]["baseline"]["total_spans"], 0)

    def test_analysis_requires_both_integrity_manifests(self) -> None:
        ratings = self.root / "no-manifest-ratings.jsonl"
        make_ratings(self.public / "pairs.jsonl", self.sealed / "mapping.json", ratings)
        with self.assertRaises(ValueError) as context:
            analyze_pairs.analyze(
                self.public / "pairs.jsonl",
                ratings,
                self.sealed / "mapping.json",
                bootstrap_resamples=100,
                seed=7,
            )
        self.assertIn("requires both", str(context.exception))

    def test_analysis_rejects_incomplete_ratings(self) -> None:
        ratings = self.root / "incomplete-ratings.jsonl"
        make_ratings(self.public / "pairs.jsonl", self.sealed / "mapping.json", ratings)
        lines = ratings.read_text(encoding="utf-8").splitlines()
        ratings.write_text("\n".join(lines[:-1]) + "\n", encoding="utf-8")
        with self.assertRaises(ValueError):
            analyze_pairs.analyze(
                self.public / "pairs.jsonl",
                ratings,
                self.sealed / "mapping.json",
                self.public_manifest,
                self.sealed_manifest,
                bootstrap_resamples=100,
                seed=7,
            )

    def test_analysis_rejects_an_invalid_preference(self) -> None:
        ratings = self.root / "invalid-ratings.jsonl"
        make_ratings(self.public / "pairs.jsonl", self.sealed / "mapping.json", ratings)
        rows = [json.loads(line) for line in ratings.read_text(encoding="utf-8").splitlines()]
        rows[0]["preference"] = "candidate-a"
        ratings.write_text(
            "\n".join(json.dumps(row, ensure_ascii=False) for row in rows) + "\n",
            encoding="utf-8",
        )
        with self.assertRaises(ValueError):
            analyze_pairs.analyze(
                self.public / "pairs.jsonl",
                ratings,
                self.sealed / "mapping.json",
                self.public_manifest,
                self.sealed_manifest,
                bootstrap_resamples=100,
                seed=7,
            )


    def test_analysis_refuses_unrecorded_preference_status(self) -> None:
        for index, value in enumerate(("", None)):
            with self.subTest(value=value):
                ratings = self.root / f"unrecorded-ratings-{index}.jsonl"
                make_ratings(self.public / "pairs.jsonl", self.sealed / "mapping.json", ratings)
                rows = [
                    json.loads(line)
                    for line in ratings.read_text(encoding="utf-8").splitlines()
                ]
                if value is None:
                    del rows[0]["preference"]
                else:
                    rows[0]["preference"] = value
                ratings.write_text(
                    "\n".join(json.dumps(row, ensure_ascii=False) for row in rows) + "\n",
                    encoding="utf-8",
                )
                with self.assertRaises(ValueError):
                    analyze_pairs.analyze(
                        self.public / "pairs.jsonl",
                        ratings,
                        self.sealed / "mapping.json",
                        self.public_manifest,
                        self.sealed_manifest,
                        bootstrap_resamples=100,
                        seed=7,
                    )

    def test_analysis_refuses_tampered_pairs(self) -> None:
        ratings = self.root / "tampered-pairs-ratings.jsonl"
        make_ratings(self.public / "pairs.jsonl", self.sealed / "mapping.json", ratings)
        pairs_path = self.public / "pairs.jsonl"
        rows = [json.loads(line) for line in pairs_path.read_text(encoding="utf-8").splitlines()]
        rows[0]["a_output"] = rows[0]["a_output"] + " tampered"
        pairs_path.write_text(
            "\n".join(json.dumps(row, ensure_ascii=False) for row in rows) + "\n",
            encoding="utf-8",
        )
        with self.assertRaises(ValueError) as context:
            analyze_pairs.analyze(
                pairs_path,
                ratings,
                self.sealed / "mapping.json",
                self.public_manifest,
                self.sealed_manifest,
                bootstrap_resamples=100,
                seed=7,
            )
        self.assertIn("pairs.jsonl does not match", str(context.exception))

    def test_analysis_refuses_tampered_mapping(self) -> None:
        ratings = self.root / "tampered-mapping-ratings.jsonl"
        make_ratings(self.public / "pairs.jsonl", self.sealed / "mapping.json", ratings)
        mapping_path = self.sealed / "mapping.json"
        mapping = json.loads(mapping_path.read_text(encoding="utf-8"))
        first = mapping["pairs"][0]
        first["candidate_a"], first["candidate_b"] = first["candidate_b"], first["candidate_a"]
        write_json(mapping_path, mapping)
        with self.assertRaises(ValueError) as context:
            analyze_pairs.analyze(
                self.public / "pairs.jsonl",
                ratings,
                mapping_path,
                self.public_manifest,
                self.sealed_manifest,
                bootstrap_resamples=100,
                seed=7,
            )
        self.assertIn("mapping.json does not match the sealed manifest", str(context.exception))

    def test_cli_writes_analysis_without_a_winner(self) -> None:
        ratings = self.root / "cli-success-ratings.jsonl"
        make_ratings(self.public / "pairs.jsonl", self.sealed / "mapping.json", ratings)
        out = self.root / "cli-analysis.json"
        argv = [
            "analyze_pairs.py",
            "--pairs",
            str(self.public / "pairs.jsonl"),
            "--ratings",
            str(ratings),
            "--mapping",
            str(self.sealed / "mapping.json"),
            "--manifest",
            str(self.public_manifest),
            "--sealed-manifest",
            str(self.sealed_manifest),
            "--bootstrap",
            "200",
            "--seed",
            "7",
            "--out",
            str(out),
        ]
        with mock.patch.object(sys, "argv", argv):
            self.assertEqual(analyze_pairs.main(), 0)
        report = json.loads(out.read_text(encoding="utf-8"))
        self.assertIsNone(report["decision"]["declared_winner"])
        self.assertEqual(report["ratings"]["pairs"], 60)
        self.assertEqual(report["ratings"]["preference_counts"]["tie"], 20)
        original = out.read_bytes()
        with mock.patch.object(sys, "argv", argv), redirect_stderr(io.StringIO()):
            self.assertEqual(analyze_pairs.main(), 1)
        self.assertEqual(out.read_bytes(), original)

    def test_cli_requires_both_manifests_and_refuses_tampered_pairs(self) -> None:
        ratings = self.root / "cli-ratings.jsonl"
        make_ratings(self.public / "pairs.jsonl", self.sealed / "mapping.json", ratings)
        pairs_path = self.public / "pairs.jsonl"
        rows = [json.loads(line) for line in pairs_path.read_text(encoding="utf-8").splitlines()]
        rows[0]["b_output"] = rows[0]["b_output"] + " tampered"
        pairs_path.write_text(
            "\n".join(json.dumps(row, ensure_ascii=False) for row in rows) + "\n",
            encoding="utf-8",
        )
        base = [
            "analyze_pairs.py",
            "--pairs",
            str(pairs_path),
            "--ratings",
            str(ratings),
            "--mapping",
            str(self.sealed / "mapping.json"),
            "--sealed-manifest",
            str(self.sealed_manifest),
            "--bootstrap",
            "100",
        ]
        with mock.patch.object(sys, "argv", base):
            with self.assertRaises(SystemExit) as context:
                analyze_pairs.main()
        self.assertEqual(context.exception.code, 2)
        with mock.patch.object(
            sys, "argv", base + ["--manifest", str(self.public_manifest)]
        ), redirect_stderr(io.StringIO()):
            self.assertEqual(analyze_pairs.main(), 1)


if __name__ == "__main__":
    unittest.main()
