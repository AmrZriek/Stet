//! Corrected development-screen evaluator, version 2 (2026-10-18).
//!
//! Derived from the preserved `eval-corpus.rs` evaluator. This is deliberately
//! a new artifact: neither the frozen v1 evaluator nor the corpus is rewritten.
//! Results identify this evaluator and the actual compiled product sources and
//! are development data, not results from the original frozen v1 evaluator.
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
//!   eval-corpus-v2 verify <corpus-dir>
//!       Integrity and structural-admission check only. No model, no network, no
//!       native surface. Re-hashes every case file, rebuilds the corpus digest and
//!       reports each case's protection classification against its preregistered
//!       expectation, and recomputes the manifest's published balance, route and
//!       length-profile maps from the cases so a relabelled case set cannot pass as the
//!       frozen preregistration.
//!   eval-corpus-v2 run <corpus-dir> <llama-server.exe> <model.gguf> <model-id> <backend-id> <new-evidence-dir>
//!       Runs the frozen screen through the owned backend and writes per-case plus
//!       run-level JSON. The evidence directory must not already exist, so previous
//!       runs are preserved rather than overwritten.
//!
//! The original evaluator reference must still match the corpus's frozen pin.
//! Version 2 identifies its different source explicitly; it never re-pins v1.
//! A recorded protocol/expectation failure returns a nonzero process exit after
//! preserving `run.json`. Identity output on already-good input is not a repair
//! failure. Verify mode never starts a model or opens a native surface.

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use stet_v2_core::correction::{CorrectionJob, Identity, Task, WRAPPER_ID};
use stet_v2_core::protection::full_correction;
use stet_v2_engine::{BackendConfig, BackendState, EngineError, OwnedBackend};

/// The runner hashes its own source so a run record names the exact evaluator code.
const RUNNER_SOURCE: &str = include_str!("eval-corpus-v2.rs");
const RUNNER_PATH: &str = "crates/stet-engine/examples/eval-corpus-v2.rs";
const FROZEN_RUNNER_SOURCE: &str = include_str!("eval-corpus.rs");
const RUNNER_VERSION: u64 = 2;

// Embed the actual product sources used for this build. Runtime Git metadata
// alone could incorrectly attribute a stale executable to a newer checkout.
const COMPILED_SOURCES: &[(&str, &str)] = &[
    ("Cargo.toml", include_str!("../../../Cargo.toml")),
    ("Cargo.lock", include_str!("../../../Cargo.lock")),
    (
        "crates/stet-engine/Cargo.toml",
        include_str!("../Cargo.toml"),
    ),
    (
        "crates/stet-engine/src/lib.rs",
        include_str!("../src/lib.rs"),
    ),
    (
        "crates/stet-engine/src/chunk.rs",
        include_str!("../src/chunk.rs"),
    ),
    (
        "crates/stet-engine/src/metadata.rs",
        include_str!("../src/metadata.rs"),
    ),
    (
        "crates/stet-engine/src/process.rs",
        include_str!("../src/process.rs"),
    ),
    (
        "crates/stet-engine/src/stream.rs",
        include_str!("../src/stream.rs"),
    ),
    (
        "crates/stet-core/Cargo.toml",
        include_str!("../../stet-core/Cargo.toml"),
    ),
    (
        "crates/stet-core/src/lib.rs",
        include_str!("../../stet-core/src/lib.rs"),
    ),
    (
        "crates/stet-core/src/correction.rs",
        include_str!("../../stet-core/src/correction.rs"),
    ),
    (
        "crates/stet-core/src/protection.rs",
        include_str!("../../stet-core/src/protection.rs"),
    ),
    (
        "crates/stet-wire/Cargo.toml",
        include_str!("../../stet-wire/Cargo.toml"),
    ),
    (
        "crates/stet-wire/src/lib.rs",
        include_str!("../../stet-wire/src/lib.rs"),
    ),
    (
        "crates/stet-wire/src/codec.rs",
        include_str!("../../stet-wire/src/codec.rs"),
    ),
    (
        "crates/stet-wire/src/integer_json.rs",
        include_str!("../../stet-wire/src/integer_json.rs"),
    ),
    (RUNNER_PATH, RUNNER_SOURCE),
    (
        "crates/stet-engine/examples/eval-corpus.rs",
        FROZEN_RUNNER_SOURCE,
    ),
];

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
        eprintln!("eval-corpus-v2: {error}");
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
        "  eval-corpus-v2 verify <corpus-dir>",
        "  eval-corpus-v2 run <corpus-dir> <llama-server.exe> <model.gguf> <model-id> <backend-id> <new-evidence-dir>",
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

fn runner_identity(corpus: &Corpus) -> Value {
    json!({
        "path": RUNNER_PATH,
        "version": RUNNER_VERSION,
        "source_sha256": sha256_hex(RUNNER_SOURCE.as_bytes()),
        "matches_frozen_runner_source": false,
        "frozen_runner_source_sha256": corpus.runner_source_sha256,
        "frozen_reference_source_sha256": sha256_hex(FROZEN_RUNNER_SOURCE.as_bytes()),
        "frozen_reference_matches_pin": sha256_hex(FROZEN_RUNNER_SOURCE.as_bytes()) == corpus.runner_source_sha256,
        "result_scope": "development results from corrected evaluator v2; not original frozen-v1 evaluator results",
    })
}

fn source_inventory() -> Vec<(&'static str, &'static str)> {
    let mut files = COMPILED_SOURCES.to_vec();
    files.extend([
        ("crates/stet-core/prompts/sol-s1.txt", Task::Spelling.body()),
        (
            "crates/stet-core/prompts/base-v1-full.txt",
            Task::FullCorrection.body(),
        ),
        (
            "crates/stet-core/prompts/base-v1-rewrite.txt",
            Task::Rewrite.body(),
        ),
        (
            "crates/stet-core/prompts/base-v1-dictation.txt",
            Task::Dictation.body(),
        ),
        (
            "crates/stet-core/prompts/sol-n1a.txt",
            Task::NotesProse.body(),
        ),
        (
            "crates/stet-core/prompts/sol-n1b.txt",
            Task::ExistingNotes.body(),
        ),
        (
            "crates/stet-core/prompts/sol-p1.txt",
            Task::Professional.body(),
        ),
    ]);
    files.sort_by_key(|(path, _)| *path);
    files
}

fn git_output(root: &Path, args: &[&str]) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()?;
    if !output.status.success() {
        return Err("cannot establish evaluator checkout provenance with Git".into());
    }
    Ok(output.stdout)
}

fn component_identity(root: &Path, path: &str) -> Result<Value, Box<dyn std::error::Error>> {
    let revision = String::from_utf8(git_output(root, &["log", "-1", "--format=%H", "--", path])?)?;
    let status = String::from_utf8(git_output(
        root,
        &[
            "status",
            "--porcelain=v1",
            "--untracked-files=all",
            "--",
            path,
        ],
    )?)?;
    Ok(json!({
        "last_commit_touching_component":revision.trim(),
        "dirty_at_run":!status.is_empty(),
        "status_porcelain_v1":status,
    }))
}

/// The executable hash identifies the artifact that actually ran. Embedded
/// source hashes identify its product code independently of the corpus's old
/// freeze revision. Reject a stale binary before inference rather than label
/// today's checkout as its build source.
fn product_identity() -> Result<Value, Box<dyn std::error::Error>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()?;
    let head = String::from_utf8(git_output(&root, &["rev-parse", "HEAD"])?)?;
    let status = String::from_utf8(git_output(
        &root,
        &[
            "status",
            "--porcelain=v1",
            "--untracked-files=all",
            "--",
            "Cargo.toml",
            "Cargo.lock",
            "crates/stet-core",
            "crates/stet-engine",
            "crates/stet-wire",
        ],
    )?)?;
    let diff = git_output(
        &root,
        &[
            "diff",
            "--no-ext-diff",
            "--no-textconv",
            "--binary",
            "HEAD",
            "--",
            "Cargo.toml",
            "Cargo.lock",
            "crates/stet-core",
            "crates/stet-engine",
            "crates/stet-wire",
        ],
    )?;
    let mut digest_lines = String::new();
    let mut mismatched = Vec::new();
    let mut files = Vec::new();
    for (path, source) in source_inventory() {
        let compiled_sha256 = sha256_hex(source.as_bytes());
        let current_sha256 = std::fs::read(root.join(path))
            .ok()
            .map(|bytes| sha256_hex(&bytes));
        let matches = current_sha256.as_deref() == Some(compiled_sha256.as_str());
        if !matches {
            mismatched.push(path);
        }
        digest_lines.push_str(&format!("{path}\t{compiled_sha256}\n"));
        files.push(json!({"path":path, "compiled_sha256":compiled_sha256,
            "current_source_sha256":current_sha256, "matches_current_source":matches}));
    }
    let executable = std::env::current_exe()?;
    Ok(json!({
        "checkout_head_at_run":head.trim(),
        "checkout_product_paths_dirty":!status.is_empty(),
        "checkout_product_status_porcelain_v1":status,
        "checkout_tracked_product_diff_sha256":sha256_hex(&diff),
        "components":{
            "core":component_identity(&root, "crates/stet-core")?,
            "engine":component_identity(&root, "crates/stet-engine")?,
            "wire":component_identity(&root, "crates/stet-wire")?,
        },
        "compiled_source_set_sha256":sha256_hex(digest_lines.as_bytes()),
        "compiled_sources_match_checkout":mismatched.is_empty(),
        "mismatched_or_missing_source_files":mismatched,
        "compiled_sources":files,
        "evaluator_executable_sha256":sha256_file(&executable)?,
        "evaluator_executable_size_bytes":std::fs::metadata(executable)?.len(),
        "target_os":std::env::consts::OS,
        "target_arch":std::env::consts::ARCH,
        "attribution_policy":"runtime HEAD and dirty status describe the checkout; embedded source hashes and executable hash identify the actual build; mismatch blocks inference",
    }))
}

fn require_current_sources(identity: &Value) -> Result<(), String> {
    if identity["compiled_sources_match_checkout"] == json!(true) {
        Ok(())
    } else {
        Err("evaluator compiled product sources differ from the current checkout; rebuild before generating evidence".into())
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
    let product = product_identity()?;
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
        "runner": runner_identity(&corpus),
        "product_build": product,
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
    if sha256_hex(FROZEN_RUNNER_SOURCE.as_bytes()) != corpus.runner_source_sha256 {
        return Err("preserved v1 evaluator reference differs from the corpus pin".into());
    }
    require_current_sources(&product)?;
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
    if sha256_hex(FROZEN_RUNNER_SOURCE.as_bytes()) != corpus.runner_source_sha256 {
        return Err("preserved v1 evaluator reference differs from the corpus pin; do not re-pin it to evaluator v2".into());
    }
    let product = product_identity()?;
    require_current_sources(&product)?;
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
        let engine = backend.last_run.clone().unwrap_or(Value::Null);
        let corrected = job.corrected().map(str::to_owned);
        let met = protocol_expectation_met(
            &case.expected_outcome,
            failure,
            corrected.as_deref(),
            engine["finish_reason"].as_str(),
        );
        if !met {
            expectation_failures.push(case.id.clone());
        }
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
        "runner": runner_identity(&corpus),
        "product_build": product,
        "automation_outcome": if expectation_failures.is_empty() && preregistration_mismatches.is_empty() && stop_reason.is_none() {
            if counts.get("not_executed").copied().unwrap_or(0) == 0 { "completed" } else { "completed_with_unexecuted_cases" }
        } else { "failed" },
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
    println!(
        "{} cases, counts {:?}, expectation failures {:?}",
        corpus.cases.len(),
        counts,
        expectation_failures
    );
    preserve_report_and_outcome(
        evidence,
        &run,
        &expectation_failures,
        &preregistration_mismatches,
        stop_reason.as_deref(),
    )
}

fn preserve_report_and_outcome(
    evidence: &Path,
    report: &Value,
    expectation_failures: &[String],
    preregistration_mismatches: &[String],
    stop_reason: Option<&str>,
) -> Result<(), Box<dyn std::error::Error>> {
    // Evidence is written first. A completed process is not a passing screen
    // when any recorded case missed its protocol or frozen expectation.
    std::fs::write(
        evidence.join("run.json"),
        serde_json::to_vec_pretty(report)?,
    )?;
    run_outcome(
        expectation_failures,
        preregistration_mismatches,
        stop_reason,
    )?;
    Ok(())
}

fn protocol_expectation_met(
    expected: &str,
    failure: Option<&EngineError>,
    corrected: Option<&str>,
    finish: Option<&str>,
) -> bool {
    if expected == "overflow_refusal" {
        failure == Some(&EngineError::ContextOverflow) && corrected.is_none()
    } else {
        failure.is_none()
            && corrected.is_some_and(|text| !text.is_empty())
            && finish == Some("stop")
    }
}

fn run_outcome(
    expectation_failures: &[String],
    preregistration_mismatches: &[String],
    stop_reason: Option<&str>,
) -> Result<(), String> {
    if !preregistration_mismatches.is_empty() {
        return Err(
            "preregistration mismatch: preserve this run and re-freeze a new corpus version".into(),
        );
    }
    if let Some(reason) = stop_reason {
        return Err(format!(
            "run stopped by transport/protocol failure at {reason}"
        ));
    }
    if !expectation_failures.is_empty() {
        return Err(format!(
            "{} protocol/expectation failures; see preserved run.json: {}",
            expectation_failures.len(),
            expectation_failures.join(", ")
        ));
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
        if entry.status == "admitted"
            && entry.category != "already-good"
            && observations["output_identical_to_input"] == json!(true)
        {
            identical.push(entry.id.clone());
        }
        if entry.status == "admitted" && observations["finish_reason"].is_null() {
            missing_finish.push(entry.id.clone());
        }
        if entry.protocol_expectation_met == json!(false)
            && matches!(
                entry.length_profile.as_str(),
                "short" | "near-budget" | "overflow"
            )
        {
            long_for_profile.push(entry.id.clone());
        }
    }
    json!({
        "identical_to_input_outside_already_good_category": identical,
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

    #[test]
    fn any_recorded_expectation_failure_makes_the_run_fail() {
        assert!(run_outcome(&[], &[], None).is_ok());
        assert!(run_outcome(&["EV-007".into()], &[], None).is_err());
        assert!(run_outcome(&[], &["EV-041".into()], None).is_err());
        assert!(run_outcome(&[], &[], Some("EV-010: malformed SSE")).is_err());
    }

    #[test]
    fn failed_case_preserves_its_report_before_returning_an_error() {
        let scratch = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../.runtime/eval-v2-unit-tests")
            .join(format!(
                "{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
        std::fs::create_dir_all(&scratch).unwrap();
        let report = json!({
            "mode":"synthetic unit-test data; no model ran",
            "protocol_expectation_failures":["EV-007"],
            "automation_outcome":"failed",
        });
        assert!(
            preserve_report_and_outcome(&scratch, &report, &["EV-007".into()], &[], None).is_err()
        );
        let saved: Value =
            serde_json::from_slice(&std::fs::read(scratch.join("run.json")).unwrap()).unwrap();
        assert_eq!(saved, report);
        // Keep the tiny generated artifact in managed scratch; no deletion.
    }

    #[test]
    fn successful_engine_return_requires_complete_protocol_evidence() {
        assert!(protocol_expectation_met(
            "replaceable",
            None,
            Some("corrected"),
            Some("stop")
        ));
        assert!(!protocol_expectation_met(
            "replaceable",
            None,
            None,
            Some("stop")
        ));
        assert!(!protocol_expectation_met(
            "replaceable",
            None,
            Some(""),
            Some("stop")
        ));
        assert!(!protocol_expectation_met(
            "replaceable",
            None,
            Some("partial"),
            None
        ));
        assert!(!protocol_expectation_met(
            "replaceable",
            None,
            Some("partial"),
            Some("length")
        ));
        assert!(protocol_expectation_met(
            "overflow_refusal",
            Some(&EngineError::ContextOverflow),
            None,
            None
        ));
        assert!(!protocol_expectation_met(
            "overflow_refusal",
            Some(&EngineError::ContextOverflow),
            Some("partial"),
            None
        ));
    }

    fn observation(id: &str, category: &str, status: &str, met: Value) -> CaseRecord {
        CaseRecord {
            id: id.into(),
            category: category.into(),
            route: "FULL".into(),
            length_profile: "ordinary".into(),
            expected_outcome: "replaceable".into(),
            status: status.into(),
            protocol_expectation_met: met,
            record: json!({"deterministic_observations":{
                "output_identical_to_input":true, "finish_reason":"stop"
            }}),
        }
    }

    #[test]
    fn unchanged_already_good_text_and_unexecuted_cases_are_not_repair_failures() {
        let records = [
            observation("EV-001", "already-good", "admitted", json!(true)),
            observation("EV-007", "ordinary-correction", "admitted", json!(true)),
            observation("EV-029", "prose-to-notes", "not_executed", Value::Null),
        ];
        let flags = flag_counts(&records);
        assert_eq!(
            flags["identical_to_input_outside_already_good_category"],
            json!(["EV-007"])
        );
        assert_eq!(flags["length_profile_expectation_miss"], json!([]));
    }

    #[test]
    fn a_stale_executable_cannot_claim_the_current_product_checkout() {
        assert!(require_current_sources(&json!({"compiled_sources_match_checkout":true})).is_ok());
        assert!(
            require_current_sources(&json!({"compiled_sources_match_checkout":false})).is_err()
        );
        assert!(require_current_sources(&Value::Null).is_err());
    }

    #[test]
    fn v2_identity_does_not_claim_to_be_the_preserved_frozen_evaluator() {
        assert_ne!(
            sha256_hex(RUNNER_SOURCE.as_bytes()),
            sha256_hex(FROZEN_RUNNER_SOURCE.as_bytes())
        );
        let paths: std::collections::BTreeSet<_> =
            source_inventory().iter().map(|(path, _)| *path).collect();
        assert!(paths.contains("crates/stet-core/src/protection.rs"));
        assert!(paths.contains("crates/stet-engine/src/stream.rs"));
        assert!(paths.contains("crates/stet-core/prompts/sol-s1.txt"));
        assert!(paths.contains("Cargo.lock"));
        assert!(paths.contains(RUNNER_PATH));
    }
}
