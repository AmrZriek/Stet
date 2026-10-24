//! Frozen development-screen runner for Package 8 (non-blocking half).
//!
//! This example executes the preregistered 48-case development screen against the
//! **public Rust engine** and records structured per-case evidence. It deliberately has
//! no native input authority: it imports only `stet-v2-core` (task bodies, message
//! path, protection) and `stet-v2-engine` (owned backend, complete-result admission).
//! It never touches a clipboard, never injects input and never writes to a reviewed
//! document.
//!
//! What it does NOT do: it does not choose a prompt, model or default winner, it does
//! not score taste or voice, and it does not run the owner's blind paired judgement.
//! Automated observations may only flag a case for human review. Semantic
//! adjudication stays `pending human review` in every record.
//!
//! Modes:
//!   eval-corpus verify <corpus-dir>
//!       Integrity and structural-admission check only. No model, no network, no
//!       native surface. Re-hashes every case file, rebuilds the corpus digest and
//!       reports each case's protection classification against its preregistered
//!       expectation, and recomputes the manifest's published balance, route and
//!       length-profile maps from the cases so a relabelled case set cannot pass as the
//!       frozen preregistration.
//!   eval-corpus run <corpus-dir> <llama-server.exe> <model.gguf> <model-id> <backend-id> <new-evidence-dir>
//!       Runs the frozen screen through the owned backend and writes per-case plus
//!       run-level JSON. The evidence directory must not already exist, so previous
//!       runs are preserved rather than overwritten.
//!
//! The corpus digest rule is declared in the corpus manifest; a mutated corpus is
//! refused instead of silently run as if it were the frozen screen. The runner also
//! refuses to execute when its own source hash differs from the manifest's
//! `runner.source_sha256`, so a run record always names the evaluator that produced it.
//! Editing this example therefore requires updating that manifest line (and re-recording
//! the run), which is the intended friction: the corpus and its evaluator freeze together.

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use stet_v2_core::correction::{CorrectionJob, Identity, Task, WRAPPER_ID};
use stet_v2_core::protection::full_correction;
use stet_v2_engine::{BackendConfig, BackendState, EngineError, OwnedBackend};

/// The runner hashes its own source so a run record names the exact evaluator code.
const RUNNER_SOURCE: &str = include_str!("eval-corpus.rs");
const RUNNER_PATH: &str = "crates/stet-engine/examples/eval-corpus.rs";

struct Case {
    id: String,
    category: String,
    route: String,
    length_profile: String,
    expected_outcome: String,
    input: String,
    protected_spans: usize,
    invariants: Vec<String>,
    atoms: Vec<String>,
}

impl Case {
    fn invariants(&self) -> Value {
        json!(self.invariants)
    }
    fn atoms(&self) -> Value {
        json!(self.atoms)
    }
}

struct CaseRecord {
    id: String,
    route: String,
    category: String,
    length_profile: String,
    expected_outcome: String,
    status: String,
    protocol_expectation_met: Value,
    record: Value,
}

struct Corpus {
    id: String,
    runner_source_sha256: String,
    version: u64,
    frozen: String,
    digest: String,
    manifest_sha256: String,
    workspace_head: String,
    screen: Value,
    cases: Vec<Case>,
    problems: Vec<String>,
}

fn main() {
    if let Err(error) = run() {
        eprintln!("eval-corpus: {error}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.len() {
        2 if args[0] == "verify" => verify(Path::new(&args[1])),
        7 if args[0] == "run" => screen(
            Path::new(&args[1]),
            Path::new(&args[2]),
            Path::new(&args[3]),
            &args[4],
            &args[5],
            Path::new(&args[6]),
        ),
        _ => Err(usage().into()),
    }
}

fn usage() -> String {
    [
        "usage:",
        "  eval-corpus verify <corpus-dir>",
        "  eval-corpus run <corpus-dir> <llama-server.exe> <model.gguf> <model-id> <backend-id> <new-evidence-dir>",
        "",
        "<model-id> and <backend-id> are operator provenance strings, for example",
        "  <model-id>    \"Ling-3.0-tiny-UD-Q4_K_XL source:... licence:...\"",
        "  <backend-id>  \"llama-server b10944/b6b003d2c\"",
        "The runner hashes the model artifact and the backend executable itself; the",
        "strings carry the source/licence/revision provenance a file hash cannot.",
    ]
    .join("\n")
}

fn field(value: &Value, key: &str) -> Result<Value, String> {
    value
        .get(key)
        .cloned()
        .ok_or_else(|| format!("manifest is missing {key:?}"))
}

fn text(value: &Value, key: &str) -> Result<String, String> {
    field(value, key)?
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| format!("{key:?} must be a string"))
}

fn number(value: &Value, key: &str) -> Result<u64, String> {
    field(value, key)?
        .as_u64()
        .ok_or_else(|| format!("{key:?} must be a non-negative integer"))
}

fn strings(value: &Value, key: &str) -> Result<Vec<String>, String> {
    let array = field(value, key)?;
    let array = array
        .as_array()
        .ok_or_else(|| format!("{key:?} must be an array"))?;
    array
        .iter()
        .map(|item| {
            item.as_str()
                .map(str::to_owned)
                .ok_or_else(|| format!("{key:?} must hold strings"))
        })
        .collect()
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn sha256_file(path: &Path) -> Result<String, Box<dyn std::error::Error>> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0_u8; 1024 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

fn unix_seconds(time: SystemTime) -> i64 {
    match time.duration_since(UNIX_EPOCH) {
        Ok(elapsed) => elapsed.as_secs() as i64,
        Err(_) => -1,
    }
}

fn route_task(route: &str) -> Option<Task> {
    match route {
        "SPELLING" => Some(Task::Spelling),
        "FULL" => Some(Task::FullCorrection),
        "REWRITE" => Some(Task::Rewrite),
        "DICTATION" => Some(Task::Dictation),
        "NOTES_PROSE" => Some(Task::NotesProse),
        "EXISTING_NOTES" => Some(Task::ExistingNotes),
        "PROFESSIONAL" => Some(Task::Professional),
        _ => None,
    }
}

/// A route whose task exists but which this pass must not execute.
///
/// Notes-from-prose is exposed in stet-v2-core (Task::NotesProse, SOL-N1A), but
/// structural prose-to-notes output is refused by the exact-reconstruction
/// contract (measured MarkerMismatch). Recording a pass or a fail for it would
/// invent an outcome the contract does not allow, so its cases are recorded
/// not_executed with this reason and no substitute task is used.
fn not_executed_reason(route: &str) -> Option<&'static str> {
    match route {
        "NOTES_PROSE" => {
            Some("exact reconstruction admits in-place edits only; owner decision pending")
        }
        _ => None,
    }
}

fn task_body_sha256(task: Task) -> String {
    sha256_hex(task.body().as_bytes())
}

/// The preregistration publishes its case distribution. A corpus whose cases no longer add
/// up to the published balance, routes or length profiles has been relabelled, and must be
/// re-frozen as a new version rather than run under the old claims.
fn check_declared_map(
    manifest: &Value,
    key: &str,
    actual: &std::collections::BTreeMap<&str, u64>,
    problems: &mut Vec<String>,
) {
    let Some(declared) = manifest.get(key).and_then(Value::as_object) else {
        problems.push(format!("manifest is missing the {key:?} map"));
        return;
    };
    for (name, count) in declared {
        let published = count.as_u64().unwrap_or(u64::MAX);
        let observed = actual.get(name.as_str()).copied().unwrap_or(0);
        if published != observed {
            problems.push(format!(
                "{key}.{name}: manifest says {published}, the cases add up to {observed}"
            ));
        }
    }
    for (name, count) in actual {
        if !declared.contains_key(*name) {
            problems.push(format!(
                "{key}.{name}: {count} cases are not declared in the manifest"
            ));
        }
    }
}

fn load_corpus(dir: &Path) -> Result<Corpus, Box<dyn std::error::Error>> {
    let manifest_path = dir.join("manifest.json");
    let manifest_bytes = std::fs::read(&manifest_path)
        .map_err(|error| format!("cannot read {}: {error}", manifest_path.display()))?;
    let manifest: Value = serde_json::from_slice(&manifest_bytes)
        .map_err(|error| format!("{} is not valid JSON: {error}", manifest_path.display()))?;
    let mut problems = Vec::new();
    let declared: Vec<Value> = field(&manifest, "cases")?
        .as_array()
        .cloned()
        .ok_or("manifest cases must be an array")?;
    let mut cases = Vec::new();
    let mut digest_input = String::new();
    for entry in &declared {
        let id = text(entry, "id")?;
        let route = text(entry, "route")?;
        let expected_outcome = text(entry, "expected_outcome")?;
        let relative = text(entry, "input")?;
        let bytes = std::fs::read(dir.join(&relative))
            .map_err(|error| format!("case {id}: cannot read {relative}: {error}"))?;
        let actual = sha256_hex(&bytes);
        let declared_hash = text(entry, "input_sha256")?;
        if actual != declared_hash {
            problems.push(format!(
                "case {id}: input sha256 {actual} does not match manifest {declared_hash}"
            ));
        }
        let input =
            String::from_utf8(bytes).map_err(|_| format!("case {id}: input is not UTF-8"))?;
        let chars = input.chars().count() as u64;
        if chars != number(entry, "input_chars")? {
            problems.push(format!(
                "case {id}: input_chars is {chars}, manifest disagrees"
            ));
        }
        digest_input.push_str(&format!("{id}\t{route}\t{expected_outcome}\t{actual}\n"));
        // Structural admission is a mechanical property of the fixture, not a semantic
        // result: it is safe to evaluate before any model output exists.
        let protected_spans = match full_correction(&input, &[]) {
            Ok(document) => document.protected().count(),
            Err(_) => 0,
        };
        cases.push(Case {
            category: text(entry, "category")?,
            length_profile: text(entry, "length_profile")?,
            invariants: strings(entry, "invariants")?,
            atoms: strings(entry, "structural_atoms")?,
            id,
            route,
            expected_outcome,
            input,
            protected_spans,
        });
    }
    let digest = sha256_hex(digest_input.as_bytes());
    let declared_digest = text(&manifest, "corpus_sha256")?;
    if digest != declared_digest {
        problems.push(format!(
            "corpus digest {digest} does not match frozen manifest digest {declared_digest}"
        ));
    }
    let declared_count = number(&manifest, "case_count")?;
    if declared_count != cases.len() as u64 {
        problems.push(format!(
            "manifest case_count is {declared_count} but {} cases were read",
            cases.len()
        ));
    }
    let mut seen = std::collections::BTreeSet::new();
    for case in &cases {
        if !seen.insert(case.id.clone()) {
            problems.push(format!("case {} appears more than once", case.id));
        }
        if route_task(&case.route).is_none() {
            problems.push(format!("case {}: unknown route {}", case.id, case.route));
        }
        if !matches!(
            case.expected_outcome.as_str(),
            "replaceable" | "unsupported" | "overflow_refusal"
        ) {
            problems.push(format!(
                "case {}: unknown expected_outcome {}",
                case.id, case.expected_outcome
            ));
        }
    }
    let mut by_category: std::collections::BTreeMap<&str, u64> = std::collections::BTreeMap::new();
    let mut by_route: std::collections::BTreeMap<&str, u64> = std::collections::BTreeMap::new();
    let mut by_length: std::collections::BTreeMap<&str, u64> = std::collections::BTreeMap::new();
    for case in &cases {
        *by_category.entry(case.category.as_str()).or_insert(0) += 1;
        *by_route.entry(case.route.as_str()).or_insert(0) += 1;
        *by_length.entry(case.length_profile.as_str()).or_insert(0) += 1;
    }
    check_declared_map(&manifest, "balance", &by_category, &mut problems);
    check_declared_map(&manifest, "routes", &by_route, &mut problems);
    check_declared_map(&manifest, "length_profiles", &by_length, &mut problems);
    Ok(Corpus {
        id: text(&manifest, "corpus_id")?,
        version: number(&manifest, "version")?,
        frozen: text(&manifest, "frozen")?,
        digest,
        manifest_sha256: sha256_hex(&manifest_bytes),
        workspace_head: text(&manifest, "workspace_head")?,
        runner_source_sha256: text(&field(&manifest, "runner")?, "source_sha256")?,
        screen: field(&manifest, "screen_controls")?,
        cases,
        problems,
    })
}

fn verify(dir: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let corpus = load_corpus(dir)?;
    let source_sha256 = sha256_hex(RUNNER_SOURCE.as_bytes());
    let mut observations = Vec::new();
    for case in &corpus.cases {
        let (classification, refused) = match full_correction(&case.input, &[]) {
            Ok(document) => (
                format!("admitted:{}_protected_spans", document.protected().count()),
                false,
            ),
            Err(error) => (format!("refused:{error:?}"), true),
        };
        let expected_refusal = case.expected_outcome == "unsupported";
        observations.push(json!({
            "id": case.id,
            "route": case.route,
            "category": case.category,
            "length_profile": case.length_profile,
            "expected_outcome": case.expected_outcome,
            "protection": classification,
            "preregistration_expectation_met": refused == expected_refusal,
        }));
    }
    let unmet: Vec<Value> = observations
        .iter()
        .filter(|observation| observation["preregistration_expectation_met"] == json!(false))
        .cloned()
        .collect();
    let report = json!({
        "mode": "verify",
        "corpus_id": corpus.id,
        "corpus_version": corpus.version,
        "frozen": corpus.frozen,
        "corpus_sha256": corpus.digest,
        "manifest_sha256": corpus.manifest_sha256,
        "workspace_head_at_freeze": corpus.workspace_head,
        "case_count": corpus.cases.len(),
        "runner": {
            "path": RUNNER_PATH,
            "source_sha256": source_sha256,
            "matches_frozen_runner_source": source_sha256 == corpus.runner_source_sha256,
            "frozen_runner_source_sha256": corpus.runner_source_sha256,
        },
        "integrity_problems": corpus.problems,
        "unmet_cases": unmet,
        "cases": observations,
        "note": "Integrity and structural admission only. No model ran; no semantic claim follows.",
    });
    println!("{}", serde_json::to_string_pretty(&report)?);
    if !corpus.problems.is_empty() {
        return Err("corpus integrity check failed; re-freeze as a new version".into());
    }
    if !unmet.is_empty() {
        return Err("a case contradicts its preregistered structural expectation".into());
    }
    Ok(())
}

fn screen(
    dir: &Path,
    executable: &Path,
    model: &Path,
    model_id: &str,
    backend_id: &str,
    evidence: &Path,
) -> Result<(), Box<dyn std::error::Error>> {
    let corpus = load_corpus(dir)?;
    if !corpus.problems.is_empty() {
        return Err(format!(
            "corpus integrity check failed, refusing to run as the frozen screen: {}",
            corpus.problems.join("; ")
        )
        .into());
    }
    let source_sha256 = sha256_hex(RUNNER_SOURCE.as_bytes());
    if source_sha256 != corpus.runner_source_sha256 {
        return Err(format!(
            "runner source sha256 {source_sha256} differs from the frozen runner {}; a frozen-screen run must use the frozen runner",
            corpus.runner_source_sha256
        )
        .into());
    }
    // Preserve earlier runs: never reuse or overwrite an evidence directory.
    std::fs::create_dir(evidence)
        .map_err(|error| format!("cannot create {}: {error}", evidence.display()))?;
    let started = Instant::now();
    let started_unix = unix_seconds(SystemTime::now());
    let context = number(&corpus.screen, "slot_context")? as usize;
    let loading_budget = Duration::from_secs(number(&corpus.screen, "loading_budget_seconds")?);
    let request_budget = Duration::from_secs(number(&corpus.screen, "request_budget_seconds")?);
    let config = BackendConfig {
        executable: executable.to_path_buf(),
        model: model.to_path_buf(),
        context,
        loading_budget,
        request_budget,
    };
    let model_sha256 = sha256_file(model)?;
    let backend_sha256 = sha256_file(executable)?;
    let mut backend =
        OwnedBackend::start(config.clone()).map_err(|error| format!("start: {error:?}"))?;
    std::fs::write(
        evidence.join("properties.json"),
        serde_json::to_vec_pretty(&backend.properties)?,
    )?;
    let mut model_epoch = 1_u64;
    let mut counts: std::collections::BTreeMap<String, u64> = std::collections::BTreeMap::new();
    let mut expectation_failures: Vec<String> = Vec::new();
    let mut preregistration_mismatches: Vec<String> = Vec::new();
    let mut stop_reason: Option<String> = None;
    let mut bodies: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::new();
    let mut templates: Vec<String> = Vec::new();
    let mut records: Vec<CaseRecord> = Vec::new();
    let mut executed = 0_u64;
    for (index, case) in corpus.cases.iter().enumerate() {
        let not_executed = match not_executed_reason(&case.route) {
            Some(reason) => Some((
                reason,
                "the task route exists and is exposed in stet-v2-core; this pass does not execute it because structural output is refused by the exact-reconstruction contract; no substitute task was used",
            )),
            None => match route_task(&case.route) {
                Some(_) => None,
                None => Some((
                    "task_route_absent_in_public_api",
                    "no Task variant and no task body exist in stet-v2-core for this route at this freeze; no substitute task was used",
                )),
            },
        };
        if let Some((reason, detail)) = not_executed {
            let record = json!({
                "case": case.id,
                "route": case.route,
                "category": case.category,
                "expected_outcome": case.expected_outcome,
                "status": "not_executed",
                "reason": reason,
                "detail": detail,
                "protocol_expectation_met": Value::Null,
                "semantic_adjudication": "pending human review",
            });
            std::fs::write(
                evidence.join(format!("{}.json", case.id)),
                serde_json::to_vec_pretty(&record)?,
            )?;
            counts.insert(
                "not_executed".into(),
                counts.get("not_executed").unwrap_or(&0) + 1,
            );
            records.push(CaseRecord {
                id: case.id.clone(),
                route: case.route.clone(),
                category: case.category.clone(),
                length_profile: case.length_profile.clone(),
                expected_outcome: case.expected_outcome.clone(),
                status: "not_executed".into(),
                protocol_expectation_met: Value::Null,
                record,
            });
            continue;
        }
        let task = route_task(&case.route).expect("the route mapping was checked above");
        let document = match full_correction(&case.input, &[]) {
            Ok(document) => document,
            Err(error) => {
                let met = case.expected_outcome == "unsupported";
                if !met {
                    expectation_failures.push(case.id.clone());
                }
                let record = json!({
                    "case": case.id,
                    "route": case.route,
                    "category": case.category,
                    "expected_outcome": case.expected_outcome,
                    "status": "selection_refused",
                    "protection_error": format!("{error:?}"),
                    "protocol_expectation_met": met,
                    "corrected": Value::Null,
                    "expected_invariants": case.invariants(),
                    "semantic_adjudication": "pending human review",
                });
                std::fs::write(
                    evidence.join(format!("{}.json", case.id)),
                    serde_json::to_vec_pretty(&record)?,
                )?;
                counts.insert(
                    "selection_refused".into(),
                    counts.get("selection_refused").unwrap_or(&0) + 1,
                );
                records.push(CaseRecord {
                    id: case.id.clone(),
                    route: case.route.clone(),
                    category: case.category.clone(),
                    length_profile: case.length_profile.clone(),
                    expected_outcome: case.expected_outcome.clone(),
                    status: "selection_refused".into(),
                    protocol_expectation_met: json!(met),
                    record,
                });
                continue;
            }
        };
        if case.expected_outcome == "unsupported" {
            // A preregistered unsupported case that protection admits means the frozen
            // expectation is wrong. Report it; do not quietly test a different question.
            preregistration_mismatches.push(case.id.clone());
            let record = json!({
                "case": case.id,
                "route": case.route,
                "expected_outcome": case.expected_outcome,
                "status": "preregistration_mismatch",
                "detail": "preregistered as an unsupported selection but the built protection admitted it",
                "semantic_adjudication": "pending human review",
            });
            std::fs::write(
                evidence.join(format!("{}.json", case.id)),
                serde_json::to_vec_pretty(&record)?,
            )?;
            counts.insert(
                "preregistration_mismatch".into(),
                counts.get("preregistration_mismatch").unwrap_or(&0) + 1,
            );
            records.push(CaseRecord {
                id: case.id.clone(),
                route: case.route.clone(),
                category: case.category.clone(),
                length_profile: case.length_profile.clone(),
                expected_outcome: case.expected_outcome.clone(),
                status: "preregistration_mismatch".into(),
                protocol_expectation_met: json!(false),
                record,
            });
            continue;
        }
        if backend.state() != BackendState::Ready {
            backend.stop();
            backend = OwnedBackend::start(config.clone())
                .map_err(|error| format!("restart before {}: {error:?}", case.id))?;
            model_epoch += 1;
            std::fs::write(
                evidence.join(format!("properties-before-{}.json", case.id)),
                serde_json::to_vec_pretty(&backend.properties)?,
            )?;
        }
        let identity = Identity {
            job: index as u64 + 1,
            model: model_epoch,
            config: 1,
        };
        let mut job = CorrectionJob::with_task(identity, document, task);
        let case_started = Instant::now();
        let result = backend.correct(&mut job, identity, |_| true);
        let elapsed = case_started.elapsed();
        let failure = result.as_ref().err();
        let overflow = failure == Some(&EngineError::ContextOverflow);
        let met = if case.expected_outcome == "overflow_refusal" {
            overflow
        } else {
            failure.is_none()
        };
        if !met {
            expectation_failures.push(case.id.clone());
        }
        let engine = backend.last_run.clone().unwrap_or(Value::Null);
        let corrected = job.corrected().map(str::to_owned);
        let identical = corrected.as_deref() == Some(case.input.as_str());
        let record = json!({
            "case": case.id,
            "route": case.route,
            "category": case.category,
            "length_profile": case.length_profile,
            "expected_outcome": case.expected_outcome,
            "task_body_id": task.body_id(),
            "task_body_sha256": task_body_sha256(task),
            "wrapper_id": WRAPPER_ID,
            "status": if failure.is_none() { "admitted" } else { "engine_error" },
            "protocol_expectation_met": met,
            "error": failure.map(|error| format!("{error:?}")),
            "corrected": corrected,
            "engine": engine,
            "template_sha256": backend.template_sha256,
            "model_epoch": model_epoch,
            "milliseconds": elapsed.as_millis() as u64,
            "expected_invariants": case.invariants(),
            "structural_atoms": case.atoms(),
            "deterministic_observations": {
                "output_identical_to_input": identical,
                "protected_spans": case.protected_spans,
                "finish_reason": engine["finish_reason"].clone(),
                "input_tokens": engine["input_tokens"].clone(),
                "slot_capacity": engine["slot_capacity"].clone(),
            },
            "semantic_adjudication": "pending human review: automated observations flag only and never select a release",
        });
        std::fs::write(
            evidence.join(format!("{}.json", case.id)),
            serde_json::to_vec_pretty(&record)?,
        )?;
        let status = record["status"].as_str().unwrap_or("unknown").to_owned();
        bodies.insert(task.body_id().to_owned(), task_body_sha256(task));
        templates.push(backend.template_sha256.clone());
        counts.insert(status.clone(), counts.get(&status).unwrap_or(&0) + 1);
        executed += 1;
        println!(
            "{} {} {}",
            case.id,
            status,
            if met { "" } else { "EXPECTATION-MISS" }
        );
        records.push(CaseRecord {
            id: case.id.clone(),
            route: case.route.clone(),
            category: case.category.clone(),
            length_profile: case.length_profile.clone(),
            expected_outcome: case.expected_outcome.clone(),
            status,
            protocol_expectation_met: json!(met),
            record,
        });
        if let Some(error) = failure {
            // Transport/protocol death means later jobs are not independent evidence.
            let recoverable = matches!(
                error,
                EngineError::ContextOverflow | EngineError::Admission(_)
            );
            if !recoverable {
                stop_reason = Some(format!("{}: {error:?}", case.id));
                break;
            }
        }
    }
    let run = json!({
        "mode": "run",
        "corpus_id": corpus.id,
        "corpus_version": corpus.version,
        "frozen": corpus.frozen,
        "corpus_sha256": corpus.digest,
        "manifest_sha256": corpus.manifest_sha256,
        "workspace_head_at_freeze": corpus.workspace_head,
        "case_count": corpus.cases.len(),
        "executed_count": executed,
        "runner": {
            "path": RUNNER_PATH,
            "source_sha256": source_sha256,
            "matches_frozen_runner_source": true,
        },
        "provenance": {
            "model_id": model_id,
            "backend_id": backend_id,
            "model_path": model.display().to_string(),
            "model_size_bytes": std::fs::metadata(model).map(|m| m.len()).unwrap_or(0),
            "model_sha256": model_sha256,
            "backend_executable": executable.display().to_string(),
            "backend_size_bytes": std::fs::metadata(executable).map(|m| m.len()).unwrap_or(0),
            "backend_sha256": backend_sha256,
            "template_sha256": collect_templates(&templates),
            "task_bodies": bodies,
            "wrapper_id": WRAPPER_ID,
            "model_epochs": model_epoch,
        },
        "controls": corpus.screen,
        "environment": {
            "os": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
            "note": "GPU/CPU contention, free VRAM, thermal state and background load must be recorded by the operator in the run report; nothing here measures them.",
        },
        "started_unix": started_unix,
        "finished_unix": unix_seconds(SystemTime::now()),
        "milliseconds": started.elapsed().as_millis() as u64,
        "counts": counts,
        "protocol_expectation_failures": expectation_failures,
        "preregistration_mismatches": preregistration_mismatches,
        "stopped_reason": stop_reason,
        "flag_counts": flag_counts(&records),
        "judge_policy": "Automated observations may flag a case for review only. They never choose a prompt, model or default.",
        "release_decision": "none: no winner and no default is declared here; blind paired human preference with ties, critical-case adjudication and the held-out confirmation tranche remain owner-blocked",
        "records": records.iter().map(|entry| json!({
            "id": entry.id,
            "route": entry.route,
            "category": entry.category,
            "length_profile": entry.length_profile,
            "expected_outcome": entry.expected_outcome,
            "status": entry.status,
            "protocol_expectation_met": entry.protocol_expectation_met,
            "deterministic_observations": entry.record["deterministic_observations"].clone(),
            "semantic_adjudication": entry.record["semantic_adjudication"].clone(),
        })).collect::<Vec<Value>>(),
    });
    std::fs::write(evidence.join("run.json"), serde_json::to_vec_pretty(&run)?)?;
    println!(
        "{} cases, counts {:?}, expectation failures {:?}",
        corpus.cases.len(),
        counts,
        expectation_failures
    );
    if !preregistration_mismatches.is_empty() {
        return Err("preregistration mismatch: re-freeze the corpus as a new version".into());
    }
    if let Some(reason) = stop_reason {
        return Err(format!("run stopped by transport/protocol failure at {reason}").into());
    }
    Ok(())
}

/// Deterministic signals that may ask a human to look at a case. They are flags, not
/// scores: no value here can select a prompt, a model or a release.
fn flag_counts(records: &[CaseRecord]) -> Value {
    let mut identical = Vec::new();
    let mut missing_finish = Vec::new();
    let mut long_for_profile = Vec::new();
    for entry in records {
        let observations = &entry.record["deterministic_observations"];
        if entry.status == "admitted" && observations["output_identical_to_input"] == json!(true) {
            identical.push(entry.id.clone());
        }
        if entry.status == "admitted" && observations["finish_reason"].is_null() {
            missing_finish.push(entry.id.clone());
        }
        let admitted = entry.status == "admitted";
        if admitted == (entry.expected_outcome == "overflow_refusal") {
            long_for_profile.push(entry.id.clone());
        }
    }
    json!({
        "identical_to_input_in_categories_that_require_edits": identical,
        "admitted_without_recorded_finish_reason": missing_finish,
        "length_profile_expectation_miss": long_for_profile,
        "policy": "flags for human review only",
    })
}

fn collect_templates(templates: &[String]) -> Value {
    let mut unique = templates.to_vec();
    unique.sort();
    unique.dedup();
    json!(unique)
}

#[cfg(test)]
mod route_dispatch_tests {
    use super::*;

    #[test]
    fn every_frozen_route_resolves_to_its_public_task_id() {
        for (route, task) in [
            ("SPELLING", Task::Spelling),
            ("FULL", Task::FullCorrection),
            ("REWRITE", Task::Rewrite),
            ("DICTATION", Task::Dictation),
            ("NOTES_PROSE", Task::NotesProse),
            ("EXISTING_NOTES", Task::ExistingNotes),
            ("PROFESSIONAL", Task::Professional),
        ] {
            assert_eq!(route_task(route), Some(task), "{route}");
        }
        assert_eq!(route_task("not_a_route"), None);
    }

    #[test]
    fn notes_from_prose_is_not_executed_with_the_owner_reason() {
        assert_eq!(
            not_executed_reason("NOTES_PROSE"),
            Some("exact reconstruction admits in-place edits only; owner decision pending")
        );
        for route in [
            "SPELLING",
            "FULL",
            "REWRITE",
            "DICTATION",
            "EXISTING_NOTES",
            "PROFESSIONAL",
        ] {
            assert_eq!(not_executed_reason(route), None, "{route}");
        }
    }
}
