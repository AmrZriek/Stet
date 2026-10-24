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
//!   eval-corpus-v2 run-candidate <corpus-dir> <llama-server.exe> <model.gguf> <model-id> <backend-id> <new-evidence-dir> <archive-dir> <arm-id> [<route-id>]
//!       Evaluates one exact archived candidate body against only the corpus cases
//!       whose task matches that arm's selected route. Every other case is recorded as
//!       intentionally out of scope. Requires the nondefault core evaluation feature:
//!       `--features stet-v2-core/evaluation`. The archive must be the immutable
//!       manifest-sha-pinned development archive compiled into this runner.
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
use stet_v2_core::correction::{
    CorrectionJob, EVALUATION_FEATURE_ENABLED, Identity, Options, Task, WRAPPER_ID,
};
use stet_v2_core::protection::full_correction;
use stet_v2_engine::{BackendConfig, BackendState, EngineError, OwnedBackend};

/// The runner hashes its own source so a run record names the exact evaluator code.
const RUNNER_SOURCE: &str = include_str!("eval-corpus-v2.rs");
const RUNNER_PATH: &str = "crates/stet-engine/examples/eval-corpus-v2.rs";
const FROZEN_RUNNER_SOURCE: &str = include_str!("eval-corpus.rs");
const RUNNER_VERSION: u64 = 2;

/// Exact immutable development archive this runner is bound to. The manifest hash/size
/// is the root of trust; parsed arms are validated against one known schema and every
/// body is re-hashed, so a self-consistent but altered archive cannot relabel a body.
const CANDIDATE_ARCHIVE_ID: &str = "prompt-candidates-2026-10-19";
const CANDIDATE_ARCHIVE_SCHEMA_VERSION: u64 = 2;
const CANDIDATE_MANIFEST_SHA256: &str =
    "59ab06425beb828e9811b1e865f067aeb82d3e3e36b58084629db031640537e1";
const CANDIDATE_MANIFEST_BYTES: u64 = 27_670;

/// The reviewed archive's published arm count. The manifest hash is the root of trust;
/// this count and the schema checks only reject an ill-formed parse.
const CANDIDATE_ARM_COUNT: usize = 25;

/// Metadata parsed only after the exact reviewed manifest hash has been accepted.
struct TrustedArm {
    arm_id: String,
    archive_task: String,
    routes: Vec<String>,
    path: String,
    sha256: String,
    bytes: u64,
    line_endings: String,
}

fn known_archive_category(category: &str) -> bool {
    matches!(
        category,
        "spelling" | "full" | "rewrite" | "dictation" | "professional" | "notes"
    )
}

impl TrustedArm {
    fn from_manifest(entry: &Value) -> Result<Self, String> {
        let arm_id = text(entry, "arm_id")?;
        if arm_id.is_empty() {
            return Err("archive arm id is empty".into());
        }
        let archive_task = text(entry, "task")?;
        if !known_archive_category(&archive_task) {
            return Err(format!(
                "arm {arm_id}: unknown task category {archive_task:?}"
            ));
        }
        let routes = strings(entry, "routes")?;
        if routes.is_empty() {
            return Err(format!("arm {arm_id}: no allowed routes"));
        }
        for route in &routes {
            let task = Task::from_id(route)
                .map_err(|_| format!("arm {arm_id}: route {route:?} has no current task id"))?;
            if !archive_category_matches(task, &archive_task) {
                return Err(format!(
                    "arm {arm_id}: route {route:?} is not in archived task category {archive_task:?}"
                ));
            }
        }
        let body = field(entry, "body")?;
        let path = text(&body, "path")?;
        if !path.starts_with("bodies/") || !safe_archive_body_path(&path) {
            return Err(format!("arm {arm_id}: unsafe archive body path {path:?}"));
        }
        let sha256 = text(&body, "sha256")?;
        if sha256.len() != 64
            || !sha256
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        {
            return Err(format!("arm {arm_id}: body sha256 is not lowercase hex"));
        }
        let bytes = number(&body, "bytes")?;
        if bytes == 0 {
            return Err(format!("arm {arm_id}: body byte count is zero"));
        }
        let line_endings = text(&body, "line_endings")?;
        if !matches!(line_endings.as_str(), "LF" | "CRLF" | "none") {
            return Err(format!(
                "arm {arm_id}: unknown line_endings {line_endings:?}"
            ));
        }
        Ok(Self {
            arm_id,
            archive_task,
            routes,
            path,
            sha256,
            bytes,
            line_endings,
        })
    }
}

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
        "crates/stet-engine/src/hardware.rs",
        include_str!("../src/hardware.rs"),
    ),
    (
        "crates/stet-engine/src/telemetry.rs",
        include_str!("../src/telemetry.rs"),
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
            BackendTarget {
                executable: Path::new(&args[2]),
                model: Path::new(&args[3]),
                model_id: &args[4],
                backend_id: &args[5],
                evidence: Path::new(&args[6]),
            },
        ),
        9 if args[0] == "run-candidate" => run_candidate(
            Path::new(&args[1]),
            BackendTarget {
                executable: Path::new(&args[2]),
                model: Path::new(&args[3]),
                model_id: &args[4],
                backend_id: &args[5],
                evidence: Path::new(&args[6]),
            },
            Path::new(&args[7]),
            &args[8],
            None,
        ),
        10 if args[0] == "run-candidate" => run_candidate(
            Path::new(&args[1]),
            BackendTarget {
                executable: Path::new(&args[2]),
                model: Path::new(&args[3]),
                model_id: &args[4],
                backend_id: &args[5],
                evidence: Path::new(&args[6]),
            },
            Path::new(&args[7]),
            &args[8],
            Some(&args[9]),
        ),
        _ => Err(usage().into()),
    }
}

fn usage() -> String {
    [
        "usage:",
        "  eval-corpus-v2 verify <corpus-dir>",
        "  eval-corpus-v2 run <corpus-dir> <llama-server.exe> <model.gguf> <model-id> <backend-id> <new-evidence-dir>",
        "  eval-corpus-v2 run-candidate <corpus-dir> <llama-server.exe> <model.gguf> <model-id> <backend-id> <new-evidence-dir> <archive-dir> <arm-id> [<route-id>]",
        "",
        "run-candidate requires the nondefault core feature and a route when the arm allows more than one:",
        "  cargo run -q -p stet-v2-engine --example eval-corpus-v2 --features stet-v2-core/evaluation --locked -- \\",
        "    run-candidate <corpus-dir> <llama-server.exe> <model.gguf> <model-id> <backend-id> \\",
        "    <new-evidence-dir> fixtures/prompt-candidates-2026-10-19 SOL-F1",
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

fn sha256_file_with_len(path: &Path) -> Result<(u64, String), Box<dyn std::error::Error>> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0_u8; 1024 * 1024];
    let mut bytes = 0_u64;
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        bytes += read as u64;
        hasher.update(&buffer[..read]);
    }
    Ok((
        bytes,
        hasher
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect(),
    ))
}

fn sha256_file(path: &Path) -> Result<String, Box<dyn std::error::Error>> {
    Ok(sha256_file_with_len(path)?.1)
}

struct BackendFile {
    basename: String,
    bytes: u64,
    sha256: String,
}

/// Conservative immediate-directory inventory of the selected executable and every
/// ordinary regular `*.dll` beside it. This is not proof that a DLL was loaded and not
/// an inventory of Windows/NVIDIA system modules. Bytes are streamed through a bounded
/// buffer; no file contents are retained or logged.
fn inspect_backend_file(
    path: &Path,
    basename: &str,
) -> Result<BackendFile, Box<dyn std::error::Error>> {
    let metadata = std::fs::symlink_metadata(path)
        .map_err(|error| format!("cannot stat backend file {}: {error}", path.display()))?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(format!(
                "backend file {} is a reparse point; refusing to inventory it",
                path.display()
            )
            .into());
        }
    }
    #[cfg(not(windows))]
    if metadata.file_type().is_symlink() {
        return Err(format!(
            "backend file {} is a symlink; refusing to inventory it",
            path.display()
        )
        .into());
    }
    if !metadata.is_file() {
        return Err(format!(
            "backend inventory entry {} is not an ordinary file",
            path.display()
        )
        .into());
    }
    let (bytes, sha256) = sha256_file_with_len(path)
        .map_err(|error| format!("cannot hash backend file {}: {error}", path.display()))?;
    Ok(BackendFile {
        basename: basename.to_owned(),
        bytes,
        sha256,
    })
}

fn backend_runtime_inventory(executable: &Path) -> Result<Value, Box<dyn std::error::Error>> {
    let executable_name = executable
        .file_name()
        .ok_or("selected backend executable has no basename")?;
    let executable_basename = executable_name
        .to_str()
        .ok_or("selected backend executable basename is not UTF-8")?;
    let directory = match executable.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => std::path::PathBuf::from("."),
    };
    let mut files = vec![inspect_backend_file(executable, executable_basename)?];
    for entry in std::fs::read_dir(&directory).map_err(|error| {
        format!(
            "cannot read backend directory {}: {error}",
            directory.display()
        )
    })? {
        let entry = entry.map_err(|error| {
            format!(
                "cannot read an entry in backend directory {}: {error}",
                directory.display()
            )
        })?;
        if entry.file_name().as_os_str() == executable_name {
            continue;
        }
        let is_dll = Path::new(&entry.file_name())
            .extension()
            .is_some_and(|extension| extension.to_string_lossy().eq_ignore_ascii_case("dll"));
        if !is_dll {
            continue;
        }
        let basename = entry
            .file_name()
            .to_str()
            .ok_or_else(|| {
                format!(
                    "backend DLL in {} has a non-UTF-8 basename",
                    directory.display()
                )
            })?
            .to_owned();
        files.push(inspect_backend_file(&entry.path(), &basename)?);
    }
    files.sort_by(|left, right| left.basename.cmp(&right.basename));
    let mut digest_input = String::new();
    for file in &files {
        digest_input.push_str(&format!(
            "{}\t{}\t{}\n",
            file.basename, file.bytes, file.sha256
        ));
    }
    let selected = files
        .iter()
        .find(|file| file.basename == executable_basename)
        .ok_or("selected executable is missing from its own inventory")?;
    Ok(json!({
        "directory": directory.display().to_string(),
        "selected_executable": {
            "basename": selected.basename,
            "bytes": selected.bytes,
            "sha256": selected.sha256,
        },
        "entries": files.iter().map(|file| json!({
            "basename": file.basename,
            "bytes": file.bytes,
            "sha256": file.sha256,
        })).collect::<Vec<Value>>(),
        "entry_count": files.len(),
        "dll_count": files.len().saturating_sub(1),
        "aggregate_sha256": sha256_hex(digest_input.as_bytes()),
        "aggregate_rule": "sha256 over UTF-8 lines '<basename>\\t<bytes>\\t<sha256>\\n' in byte-order basename order; includes the selected executable and every immediate regular *.dll beside it",
        "selection_rule": "case-insensitive *.dll extension, immediate directory only, ordinary regular files only; unreadable, reparse/symlink or non-ordinary matching entries fail the run",
        "scope": "directory inventory only: not proof that every listed DLL was loaded and not an inventory of Windows/NVIDIA system modules",
        "limitations": "files can change after observation; this is not an integrity attestation against concurrent mutation",
    }))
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

fn archive_category_matches(task: Task, category: &str) -> bool {
    match category {
        "spelling" => task == Task::Spelling,
        "full" => task == Task::FullCorrection,
        "rewrite" => task == Task::Rewrite,
        "dictation" => task == Task::Dictation,
        "professional" => task == Task::Professional,
        "notes" => matches!(task, Task::NotesProse | Task::ExistingNotes),
        _ => false,
    }
}

/// The explicit route is optional only when the arm allows exactly one. A route must be
/// declared by the arm and belong to the arm's archived task category, so a prose body
/// can never be selected as spelling (and vice versa).
fn select_candidate_route(arm: &TrustedArm, explicit: Option<&str>) -> Result<Task, String> {
    let route = match explicit {
        Some(route) => arm
            .routes
            .iter()
            .find(|allowed| allowed.as_str() == route)
            .ok_or_else(|| {
                format!(
                    "route {route:?} is not allowed for arm {} (allowed: {:?})",
                    arm.arm_id, arm.routes
                )
            })?,
        None if arm.routes.len() == 1 => &arm.routes[0],
        None => {
            return Err(format!(
                "arm {} allows {:?}; pass the route explicitly",
                arm.arm_id, arm.routes
            ));
        }
    };
    let task = Task::from_id(route)
        .map_err(|_| format!("archive route {route:?} has no current task id"))?;
    if !archive_category_matches(task, &arm.archive_task) {
        return Err(format!(
            "route {route:?} is not in archived task category {:?}",
            arm.archive_task
        ));
    }
    Ok(task)
}

/// A body path must stay inside the archive: one or more normal components, never
/// absolute, never a prefix/drive alias, never a backslash alias, never `.` or `..`.
fn safe_archive_body_path(path: &str) -> bool {
    use std::path::{Component, Path as FsPath};
    !path.is_empty()
        && !path.contains('\\')
        && FsPath::new(path)
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
        && path
            .split('/')
            .all(|component| !component.is_empty() && component != "." && component != "..")
}

/// Read at most the pinned manifest's recorded byte count plus one. A shorter or longer
/// file is refused; the bound comes from the authenticated manifest, not a new cap.
fn read_bounded(path: &Path, expected: u64) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let mut file = std::fs::File::open(path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    let limit = expected
        .checked_add(1)
        .ok_or("archive byte count overflow")?;
    let mut bytes = Vec::new();
    file.by_ref()
        .take(limit)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    if bytes.len() as u64 != expected {
        return Err(format!(
            "{} is {} bytes; the immutable archive records {expected}",
            path.display(),
            bytes.len()
        )
        .into());
    }
    Ok(bytes)
}

struct CandidateArchive {
    dir: String,
    manifest_sha256: String,
    manifest_bytes: u64,
    arms: Vec<TrustedArm>,
    selected: usize,
    body: String,
}

impl CandidateArchive {
    fn arm(&self) -> &TrustedArm {
        &self.arms[self.selected]
    }
}

/// A validated single-arm run: the authenticated archive plus the one selected task.
struct CandidateContext {
    archive: CandidateArchive,
    task: Task,
}

#[derive(Clone, Copy)]
struct BackendTarget<'a> {
    executable: &'a Path,
    model: &'a Path,
    model_id: &'a str,
    backend_id: &'a str,
    evidence: &'a Path,
}

/// Verify the complete pinned archive before any backend or evidence directory exists.
/// The exact reviewed manifest SHA-256/size/id/schema is the root of trust; all arm
/// metadata is parsed only after that gate, then every body is bounded-read, UTF-8
/// checked, and matched against its manifest byte count and SHA-256.
fn load_candidate_archive(
    dir: &Path,
    arm_id: &str,
) -> Result<CandidateArchive, Box<dyn std::error::Error>> {
    let manifest_bytes = read_bounded(&dir.join("manifest.json"), CANDIDATE_MANIFEST_BYTES)?;
    let manifest_sha256 = sha256_hex(&manifest_bytes);
    if manifest_sha256 != CANDIDATE_MANIFEST_SHA256 {
        return Err(format!(
            "archive manifest sha256 {manifest_sha256} does not match the immutable {} pin",
            CANDIDATE_ARCHIVE_ID
        )
        .into());
    }
    let manifest: Value = serde_json::from_slice(&manifest_bytes)
        .map_err(|error| format!("archive manifest is not valid JSON: {error}"))?;
    if text(&manifest, "archive_id")? != CANDIDATE_ARCHIVE_ID {
        return Err(format!("archive id does not match {CANDIDATE_ARCHIVE_ID}").into());
    }
    if number(&manifest, "schema_version")? != CANDIDATE_ARCHIVE_SCHEMA_VERSION {
        return Err(format!(
            "archive schema_version does not match {CANDIDATE_ARCHIVE_SCHEMA_VERSION}"
        )
        .into());
    }
    let entries = field(&manifest, "arms")?
        .as_array()
        .cloned()
        .ok_or("archive manifest arms must be an array")?;
    let mut arms = Vec::with_capacity(entries.len());
    let mut seen = std::collections::BTreeSet::new();
    for entry in &entries {
        let arm = TrustedArm::from_manifest(entry)?;
        if !seen.insert(arm.arm_id.clone()) {
            return Err(format!("archive manifest repeats arm {}", arm.arm_id).into());
        }
        arms.push(arm);
    }
    if arms.len() != CANDIDATE_ARM_COUNT {
        return Err(format!(
            "archive manifest declares {} arms; the pinned archive has {CANDIDATE_ARM_COUNT}",
            arms.len()
        )
        .into());
    }
    let mut selected = None;
    let mut selected_body = None;
    for (index, arm) in arms.iter().enumerate() {
        let bytes = read_bounded(&dir.join(&arm.path), arm.bytes)?;
        let actual = sha256_hex(&bytes);
        if actual != arm.sha256 {
            return Err(format!(
                "arm {}: body sha256 {actual} does not match manifest {}",
                arm.arm_id, arm.sha256
            )
            .into());
        }
        let body = String::from_utf8(bytes)
            .map_err(|_| format!("arm {}: body is not UTF-8", arm.arm_id))?;
        if body.trim().is_empty() {
            return Err(format!("arm {}: body is whitespace-only", arm.arm_id).into());
        }
        if arm.arm_id == arm_id {
            selected = Some(index);
            selected_body = Some(body);
        }
    }
    let selected = selected.ok_or_else(|| {
        format!(
            "arm {arm_id:?} is not part of immutable archive {CANDIDATE_ARCHIVE_ID}; known arms: {:?}",
            arms.iter().map(|arm| arm.arm_id.as_str()).collect::<Vec<_>>()
        )
    })?;
    Ok(CandidateArchive {
        dir: dir.display().to_string(),
        manifest_sha256,
        manifest_bytes: CANDIDATE_MANIFEST_BYTES,
        arms,
        selected,
        body: selected_body.expect("the selected arm was verified above"),
    })
}

fn case_in_scope(case_route: &str, task: Task) -> bool {
    route_task(case_route) == Some(task)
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

/// Route availability follows the owner-approved structured Notes admission.
fn not_executed_reason(_route: &str) -> Option<&'static str> {
    None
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

#[derive(Clone, Copy)]
enum RunRequest<'a> {
    Builtin,
    Candidate {
        archive_dir: &'a Path,
        arm_id: &'a str,
        explicit_route: Option<&'a str>,
    },
}

#[derive(Default)]
struct RunProgress {
    counts: std::collections::BTreeMap<String, u64>,
    expectation_failures: Vec<String>,
    preregistration_mismatches: Vec<String>,
    stop_reason: Option<String>,
    bodies: std::collections::BTreeMap<String, String>,
    templates: Vec<String>,
    records: Vec<CaseRecord>,
    model_epoch: u64,
}

impl RunProgress {
    fn bump(&mut self, status: &str) {
        *self.counts.entry(status.to_owned()).or_insert(0) += 1;
    }
    fn count(&self, status: &str) -> u64 {
        self.counts.get(status).copied().unwrap_or(0)
    }
}

#[derive(Clone, Copy)]
enum CaseAction {
    NotExecuted {
        reason: &'static str,
        detail: &'static str,
    },
    OutOfScope,
    Run(Task),
}

fn classify_case(case: &Case, candidate: Option<&CandidateContext>) -> CaseAction {
    if let Some(candidate) = candidate {
        return if case_in_scope(&case.route, candidate.task) {
            CaseAction::Run(candidate.task)
        } else {
            CaseAction::OutOfScope
        };
    }
    match not_executed_reason(&case.route) {
        Some(reason) => CaseAction::NotExecuted {
            reason,
            detail: "the task route exists and is exposed in stet-v2-core; this pass does not execute it because structural output is refused by the exact-reconstruction contract; no substitute task was used",
        },
        None => match route_task(&case.route) {
            Some(task) => CaseAction::Run(task),
            None => CaseAction::NotExecuted {
                reason: "task_route_absent_in_public_api",
                detail: "no Task variant and no task body exist in stet-v2-core for this route at this freeze; no substitute task was used",
            },
        },
    }
}

/// Record a case that was not executed for a route/scope/stop reason. One shape is used
/// for the ordinary run and the candidate route; candidate context is additive.
fn write_skipped(
    evidence: &Path,
    case: &Case,
    action: CaseAction,
    candidate: Option<&CandidateContext>,
    stop_reason: Option<&str>,
) -> Result<CaseRecord, Box<dyn std::error::Error>> {
    let (status, reason, detail, adjudication) = match action {
        CaseAction::NotExecuted { reason, detail } => {
            ("not_executed", reason, detail, "pending human review")
        }
        CaseAction::OutOfScope => (
            "out_of_scope",
            "route_not_selected_by_archive_arm",
            "recorded as intentionally out of scope for this single-arm route; no built-in or substitute task was run and this case is not part of the inference denominator",
            "not evaluated: out of scope",
        ),
        CaseAction::Run(_) => (
            "not_run_due_to_early_stop",
            "engine_stop_before_case",
            "selected case was not executed because an unrecoverable backend/protocol failure stopped the run",
            "not evaluated: early stop",
        ),
    };
    let mut record = json!({
        "case": case.id,
        "route": case.route,
        "category": case.category,
        "expected_outcome": case.expected_outcome,
        "status": status,
        "reason": reason,
        "detail": detail,
        "protocol_expectation_met": Value::Null,
        "semantic_adjudication": adjudication,
    });
    if matches!(action, CaseAction::Run(_))
        && let Some(reason) = stop_reason
    {
        record["stopped_at"] = json!(reason);
    }
    if let Some(candidate) = candidate {
        record["archive_id"] = json!(CANDIDATE_ARCHIVE_ID);
        record["arm_id"] = json!(candidate.archive.arm().arm_id);
        record["selected_route"] = json!(candidate.task.id());
    }
    std::fs::write(
        evidence.join(format!("{}.json", case.id)),
        serde_json::to_vec_pretty(&record)?,
    )?;
    Ok(CaseRecord {
        id: case.id.clone(),
        route: case.route.clone(),
        category: case.category.clone(),
        length_profile: case.length_profile.clone(),
        expected_outcome: case.expected_outcome.clone(),
        status: status.into(),
        protocol_expectation_met: Value::Null,
        record,
    })
}

fn record_remaining(
    evidence: &Path,
    cases: &[Case],
    candidate: Option<&CandidateContext>,
    progress: &mut RunProgress,
    stop_reason: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    for case in cases {
        let action = classify_case(case, candidate);
        let entry = write_skipped(evidence, case, action, candidate, Some(stop_reason))?;
        progress.bump(&entry.status);
        progress.records.push(entry);
    }
    Ok(())
}

struct BodyChoice {
    options: Options,
    body_id: String,
    body_sha256: String,
    body_bytes: Option<u64>,
    candidate: Option<Value>,
}

fn choose_body(
    task: Task,
    candidate: Option<&CandidateContext>,
) -> Result<BodyChoice, Box<dyn std::error::Error>> {
    match candidate {
        None => Ok(BodyChoice {
            options: Options::builtin(task),
            body_id: task.body_id().to_owned(),
            body_sha256: task_body_sha256(task),
            body_bytes: None,
            candidate: None,
        }),
        Some(candidate) => {
            let arm = candidate.archive.arm();
            let options = Options::evaluation_candidate(task, &candidate.archive.body)
                .map_err(|error| format!("candidate body rejected by core: {error}"))?;
            Ok(BodyChoice {
                options,
                body_id: arm.arm_id.clone(),
                body_sha256: arm.sha256.clone(),
                body_bytes: Some(arm.bytes),
                candidate: Some(json!({
                    "archive_id": CANDIDATE_ARCHIVE_ID,
                    "archive_manifest_sha256": candidate.archive.manifest_sha256,
                    "archive_manifest_bytes": candidate.archive.manifest_bytes,
                    "arm_id": arm.arm_id,
                    "archive_task": arm.archive_task,
                    "selected_route": candidate.task.id(),
                    "body_path": arm.path,
                    "body_sha256": arm.sha256,
                    "body_bytes": arm.bytes,
                    "body_line_endings": arm.line_endings,
                })),
            })
        }
    }
}

fn add_candidate_fields(record: &mut Value, candidate: Option<&CandidateContext>) {
    if let Some(candidate) = candidate {
        let arm = candidate.archive.arm();
        record["task_body_id"] = json!(arm.arm_id);
        record["task_body_sha256"] = json!(arm.sha256);
        record["task_body_bytes"] = json!(arm.bytes);
        record["wrapper_id"] = json!(candidate.task.wrapper_id());
        record["selected_route"] = json!(candidate.task.id());
    }
}

struct BackendArtifacts {
    model_sha256: String,
    backend_sha256: String,
    inventory: Value,
}

struct RunSummary {
    corpus: Corpus,
    product: Value,
    model_id: String,
    backend_id: String,
    model_path: String,
    model_size_bytes: u64,
    model_sha256: String,
    backend_executable: String,
    backend_size_bytes: u64,
    backend_sha256: String,
    backend_inventory: Value,
    started_unix: i64,
    started: Instant,
}

impl RunSummary {
    fn new(
        corpus: Corpus,
        product: Value,
        target: BackendTarget<'_>,
        artifacts: BackendArtifacts,
        started: Instant,
        started_unix: i64,
    ) -> Self {
        Self {
            corpus,
            product,
            model_id: target.model_id.to_owned(),
            backend_id: target.backend_id.to_owned(),
            model_path: target.model.display().to_string(),
            model_size_bytes: std::fs::metadata(target.model)
                .map(|metadata| metadata.len())
                .unwrap_or(0),
            model_sha256: artifacts.model_sha256,
            backend_executable: target.executable.display().to_string(),
            backend_size_bytes: std::fs::metadata(target.executable)
                .map(|metadata| metadata.len())
                .unwrap_or(0),
            backend_sha256: artifacts.backend_sha256,
            backend_inventory: artifacts.inventory,
            started_unix,
            started,
        }
    }
}

fn screen(dir: &Path, target: BackendTarget<'_>) -> Result<(), Box<dyn std::error::Error>> {
    execute_run(dir, target, RunRequest::Builtin)
}

fn execute_run(
    dir: &Path,
    target: BackendTarget<'_>,
    request: RunRequest<'_>,
) -> Result<(), Box<dyn std::error::Error>> {
    if matches!(request, RunRequest::Candidate { .. }) && !EVALUATION_FEATURE_ENABLED {
        return Err(
            "run-candidate requires the nondefault core evaluation feature; rebuild with `--features stet-v2-core/evaluation`"
                .into(),
        );
    }
    let BackendTarget {
        executable,
        model,
        evidence,
        ..
    } = target;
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
    let candidate = match request {
        RunRequest::Builtin => None,
        RunRequest::Candidate {
            archive_dir,
            arm_id,
            explicit_route,
        } => {
            let archive = load_candidate_archive(archive_dir, arm_id)?;
            let task = select_candidate_route(archive.arm(), explicit_route)?;
            Some(CandidateContext { archive, task })
        }
    };
    let selected_total = candidate
        .as_ref()
        .map(|candidate| {
            corpus
                .cases
                .iter()
                .filter(|case| case_in_scope(&case.route, candidate.task))
                .count()
        })
        .unwrap_or(0);
    if candidate.is_some() && selected_total == 0 {
        return Err(format!(
            "selected route has no cases in corpus {}; refusing an empty comparison denominator",
            corpus.id
        )
        .into());
    }
    let product = product_identity()?;
    require_current_sources(&product)?;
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
    let artifacts = BackendArtifacts {
        model_sha256: sha256_file(model)?,
        backend_sha256: sha256_file(executable)?,
        inventory: backend_runtime_inventory(executable)?,
    };
    // Preserve earlier runs: never reuse or overwrite an evidence directory.
    std::fs::create_dir(evidence)
        .map_err(|error| format!("cannot create {}: {error}", evidence.display()))?;
    let started = Instant::now();
    let started_unix = unix_seconds(SystemTime::now());
    let mut progress = RunProgress::default();
    let mut backend = match OwnedBackend::start(config.clone()) {
        Ok(backend) => {
            progress.model_epoch = 1;
            std::fs::write(
                evidence.join("properties.json"),
                serde_json::to_vec_pretty(&backend.properties)?,
            )?;
            backend
        }
        Err(error) => {
            let reason = format!("backend start: {error:?}");
            progress.stop_reason = Some(reason.clone());
            record_remaining(
                evidence,
                &corpus.cases,
                candidate.as_ref(),
                &mut progress,
                &reason,
            )?;
            let summary =
                RunSummary::new(corpus, product, target, artifacts, started, started_unix);
            return finish_run(
                evidence,
                summary,
                progress,
                candidate.as_ref(),
                candidate.as_ref().map(|_| selected_total as u64),
            );
        }
    };
    let mut stop_before = None;
    for (index, case) in corpus.cases.iter().enumerate() {
        let action = classify_case(case, candidate.as_ref());
        if !matches!(action, CaseAction::Run(_)) {
            let entry = write_skipped(evidence, case, action, candidate.as_ref(), None)?;
            progress.bump(&entry.status);
            progress.records.push(entry);
            continue;
        }
        let CaseAction::Run(task) = action else {
            unreachable!()
        };
        let document = match full_correction(&case.input, &[]) {
            Ok(document) => document,
            Err(error) => {
                let met = case.expected_outcome == "unsupported";
                if !met {
                    progress.expectation_failures.push(case.id.clone());
                }
                let mut record = json!({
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
                add_candidate_fields(&mut record, candidate.as_ref());
                std::fs::write(
                    evidence.join(format!("{}.json", case.id)),
                    serde_json::to_vec_pretty(&record)?,
                )?;
                progress.bump("selection_refused");
                progress.records.push(CaseRecord {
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
            progress.preregistration_mismatches.push(case.id.clone());
            let mut record = json!({
                "case": case.id,
                "route": case.route,
                "expected_outcome": case.expected_outcome,
                "status": "preregistration_mismatch",
                "detail": "preregistered as an unsupported selection but the built protection admitted it",
                "semantic_adjudication": "pending human review",
            });
            add_candidate_fields(&mut record, candidate.as_ref());
            std::fs::write(
                evidence.join(format!("{}.json", case.id)),
                serde_json::to_vec_pretty(&record)?,
            )?;
            progress.bump("preregistration_mismatch");
            progress.records.push(CaseRecord {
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
            match OwnedBackend::start(config.clone()) {
                Ok(restarted) => {
                    backend = restarted;
                    progress.model_epoch += 1;
                    std::fs::write(
                        evidence.join(format!("properties-before-{}.json", case.id)),
                        serde_json::to_vec_pretty(&backend.properties)?,
                    )?;
                }
                Err(error) => {
                    let reason = format!("restart before {}: {error:?}", case.id);
                    progress.stop_reason = Some(reason);
                    stop_before = Some(index);
                    break;
                }
            }
        }
        let identity = Identity {
            job: index as u64 + 1,
            model: progress.model_epoch,
            config: 1,
        };
        let choice = choose_body(task, candidate.as_ref())?;
        let body_id = choice.body_id.clone();
        let body_sha256 = choice.body_sha256.clone();
        let mut job = CorrectionJob::with_options(identity, document, choice.options);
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
            progress.expectation_failures.push(case.id.clone());
        }
        let identical = corrected.as_deref() == Some(case.input.as_str());
        let status = if failure.is_none() {
            "admitted"
        } else {
            "engine_error"
        };
        let mut record = json!({
            "case": case.id,
            "route": case.route,
            "category": case.category,
            "length_profile": case.length_profile,
            "expected_outcome": case.expected_outcome,
            "task_body_id": body_id,
            "task_body_sha256": body_sha256,
            "wrapper_id": task.wrapper_id(),
            "status": status,
            "protocol_expectation_met": met,
            "error": failure.map(|error| format!("{error:?}")),
            "corrected": corrected,
            "engine": engine,
            "template_sha256": backend.template_sha256,
            "model_epoch": progress.model_epoch,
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
        if let Some(bytes) = choice.body_bytes {
            record["task_body_bytes"] = json!(bytes);
        }
        if let Some(candidate) = candidate.as_ref() {
            record["selected_route"] = json!(candidate.task.id());
        }
        if let Some(candidate_record) = choice.candidate {
            record["candidate"] = candidate_record;
        }
        std::fs::write(
            evidence.join(format!("{}.json", case.id)),
            serde_json::to_vec_pretty(&record)?,
        )?;
        progress.bodies.insert(body_id, body_sha256);
        progress.templates.push(backend.template_sha256.clone());
        progress.bump(status);
        println!(
            "{} {} {}",
            case.id,
            status,
            if met { "" } else { "EXPECTATION-MISS" }
        );
        progress.records.push(CaseRecord {
            id: case.id.clone(),
            route: case.route.clone(),
            category: case.category.clone(),
            length_profile: case.length_profile.clone(),
            expected_outcome: case.expected_outcome.clone(),
            status: status.into(),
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
                progress.stop_reason = Some(format!("{}: {error:?}", case.id));
                stop_before = Some(index + 1);
                break;
            }
        }
    }
    if let Some(start) = stop_before {
        let reason = progress
            .stop_reason
            .clone()
            .unwrap_or_else(|| "engine stop".into());
        record_remaining(
            evidence,
            &corpus.cases[start..],
            candidate.as_ref(),
            &mut progress,
            &reason,
        )?;
    }
    let summary = RunSummary::new(corpus, product, target, artifacts, started, started_unix);
    finish_run(
        evidence,
        summary,
        progress,
        candidate.as_ref(),
        candidate.as_ref().map(|_| selected_total as u64),
    )
}

fn finish_run(
    evidence: &Path,
    summary: RunSummary,
    progress: RunProgress,
    candidate: Option<&CandidateContext>,
    selected_total: Option<u64>,
) -> Result<(), Box<dyn std::error::Error>> {
    let executed = progress.count("admitted") + progress.count("engine_error");
    let automation_outcome = if !progress.expectation_failures.is_empty()
        || !progress.preregistration_mismatches.is_empty()
        || progress.stop_reason.is_some()
    {
        "failed"
    } else if candidate.is_none() && progress.count("not_executed") > 0 {
        "completed_with_unexecuted_cases"
    } else {
        "completed"
    };
    let mut run = json!({
        "mode": if candidate.is_some() { "run-candidate" } else { "run" },
        "corpus_id": summary.corpus.id.clone(),
        "corpus_version": summary.corpus.version,
        "frozen": summary.corpus.frozen.clone(),
        "corpus_sha256": summary.corpus.digest.clone(),
        "manifest_sha256": summary.corpus.manifest_sha256.clone(),
        "workspace_head_at_freeze": summary.corpus.workspace_head.clone(),
        "case_count": summary.corpus.cases.len(),
        "executed_count": executed,
        "runner": runner_identity(&summary.corpus),
        "product_build": summary.product,
        "automation_outcome": automation_outcome,
        "provenance": {
            "model_id": summary.model_id,
            "backend_id": summary.backend_id,
            "model_path": summary.model_path,
            "model_size_bytes": summary.model_size_bytes,
            "model_sha256": summary.model_sha256,
            "backend_executable": summary.backend_executable,
            "backend_size_bytes": summary.backend_size_bytes,
            "backend_sha256": summary.backend_sha256,
            "backend_inventory": summary.backend_inventory,
            "template_sha256": collect_templates(&progress.templates),
            "task_bodies": progress.bodies,
            "correction_wrapper_id": candidate.map(|candidate| candidate.task.wrapper_id()).unwrap_or(WRAPPER_ID),
            "notes_wrapper_id": stet_v2_core::correction::NOTES_WRAPPER_ID,
            "model_epochs": progress.model_epoch,
        },
        "controls": summary.corpus.screen.clone(),
        "environment": {
            "os": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
            "note": "GPU/CPU contention, free VRAM, thermal state and background load must be recorded by the operator in the run report; nothing here measures them.",
        },
        "started_unix": summary.started_unix,
        "finished_unix": unix_seconds(SystemTime::now()),
        "milliseconds": summary.started.elapsed().as_millis() as u64,
        "counts": progress.counts,
        "protocol_expectation_failures": progress.expectation_failures,
        "preregistration_mismatches": progress.preregistration_mismatches,
        "stopped_reason": progress.stop_reason,
        "flag_counts": flag_counts(&progress.records),
        "judge_policy": "Automated observations may flag a case for review only. They never choose a prompt, model or default.",
        "release_decision": "none: no winner, finalist, quality score or default is declared here; blind paired human preference with ties, critical-case adjudication and the held-out confirmation tranche remain owner-blocked",
        "records": progress.records.iter().map(|entry| json!({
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
    if let Some(candidate) = candidate {
        let arm = candidate.archive.arm();
        run["evaluation_feature"] = json!({
            "name": "stet-v2-core/evaluation",
            "enabled": EVALUATION_FEATURE_ENABLED,
            "nondefault": true,
            "policy": "candidate mode is refused unless the feature is compiled in; the default product build does not expose a candidate body",
        });
        run["candidate_archive"] = json!({
            "archive_id": CANDIDATE_ARCHIVE_ID,
            "archive_dir": candidate.archive.dir.clone(),
            "schema_version": CANDIDATE_ARCHIVE_SCHEMA_VERSION,
            "manifest_sha256": candidate.archive.manifest_sha256.clone(),
            "manifest_bytes": candidate.archive.manifest_bytes,
            "arm_count": candidate.archive.arms.len(),
            "arm_id": arm.arm_id.clone(),
            "archive_task": arm.archive_task.clone(),
            "allowed_routes": arm.routes.clone(),
            "selected_route": candidate.task.id(),
            "selected_task_id": candidate.task.id(),
            "body_path": arm.path.clone(),
            "body_sha256": arm.sha256.clone(),
            "body_bytes": arm.bytes,
            "body_line_endings": arm.line_endings.clone(),
            "wrapper_id": candidate.task.wrapper_id(),
            "verification": "exact reviewed manifest SHA-256/size/id/schema accepted as root of trust; every parsed arm's category/routes/path and every body's bounded read, UTF-8, byte count and SHA-256 were checked before the backend started; no Python verifier ran",
        });
        run["scope"] = json!({
            "selection_policy": "evaluate only corpus cases whose mapped task equals the selected archive route; every other case is recorded as intentionally out of scope",
            "selected_cases": selected_total.unwrap_or(0),
            "executed_cases": executed,
            "admitted_cases": run["counts"]["admitted"].as_u64().unwrap_or(0),
            "selection_refused_cases": run["counts"]["selection_refused"].as_u64().unwrap_or(0),
            "engine_error_cases": run["counts"]["engine_error"].as_u64().unwrap_or(0),
            "preregistration_mismatch_cases": run["counts"]["preregistration_mismatch"].as_u64().unwrap_or(0),
            "out_of_scope_cases": run["counts"]["out_of_scope"].as_u64().unwrap_or(0),
            "not_run_due_to_early_stop_cases": run["counts"]["not_run_due_to_early_stop"].as_u64().unwrap_or(0),
            "early_stop": run["stopped_reason"].clone(),
            "denominator_policy": "out-of-scope cases are never inferred, never counted as failures and never mixed with selected outcomes",
        });
    }
    println!(
        "{} cases, counts {:?}, expectation failures {:?}",
        run["case_count"], run["counts"], run["protocol_expectation_failures"]
    );
    preserve_report_and_outcome(
        evidence,
        &run,
        &run["protocol_expectation_failures"]
            .as_array()
            .expect("generated failure array")
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect::<Vec<_>>(),
        &run["preregistration_mismatches"]
            .as_array()
            .expect("generated mismatch array")
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect::<Vec<_>>(),
        run["stopped_reason"].as_str(),
    )
}

/// One exact archived candidate body, one selected route, one explicit denominator.
/// Validation and execution use the same pipeline as the built-in run.
fn run_candidate(
    dir: &Path,
    target: BackendTarget<'_>,
    archive_dir: &Path,
    arm_id: &str,
    explicit_route: Option<&str>,
) -> Result<(), Box<dyn std::error::Error>> {
    execute_run(
        dir,
        target,
        RunRequest::Candidate {
            archive_dir,
            arm_id,
            explicit_route,
        },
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
    fn notes_from_prose_executes_after_the_structured_notes_owner_decision() {
        assert_eq!(not_executed_reason("NOTES_PROSE"), None);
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
        assert!(paths.contains("crates/stet-engine/src/hardware.rs"));
        assert!(paths.contains("crates/stet-engine/src/telemetry.rs"));
        assert!(paths.contains("crates/stet-core/prompts/sol-s1.txt"));
        assert!(paths.contains("Cargo.lock"));
        assert!(paths.contains(RUNNER_PATH));
    }

    #[test]
    fn archive_body_paths_reject_traversal_absolute_and_backslash_aliases() {
        assert!(safe_archive_body_path("bodies/SOL-F1.txt"));
        for unsafe_path in [
            "",
            "../manifest.json",
            "bodies/../../manifest.json",
            "/etc/passwd",
            "C:/Windows/system.ini",
            "C:relative.txt",
            r"bodies\SOL-F1.txt",
            "./bodies/SOL-F1.txt",
            "bodies/./SOL-F1.txt",
            "bodies/SOL-F1.txt/..",
        ] {
            assert!(
                !safe_archive_body_path(unsafe_path),
                "{unsafe_path:?} must be refused"
            );
        }
    }

    fn archive_dir() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/prompt-candidates-2026-10-19")
    }

    #[test]
    fn a_single_route_arm_derives_its_route_and_a_two_route_arm_requires_one() {
        let full = load_candidate_archive(&archive_dir(), "SOL-F1").unwrap();
        assert_eq!(
            select_candidate_route(full.arm(), None),
            Ok(Task::FullCorrection)
        );
        assert_eq!(
            select_candidate_route(full.arm(), Some("full")),
            Ok(Task::FullCorrection)
        );
        assert!(select_candidate_route(full.arm(), Some("rewrite")).is_err());
        let notes = load_candidate_archive(&archive_dir(), "DRAFT-N1").unwrap();
        assert!(select_candidate_route(notes.arm(), None).is_err());
        assert_eq!(
            select_candidate_route(notes.arm(), Some("notes_prose")),
            Ok(Task::NotesProse)
        );
        assert_eq!(
            select_candidate_route(notes.arm(), Some("notes_existing")),
            Ok(Task::ExistingNotes)
        );
        assert!(select_candidate_route(notes.arm(), Some("full")).is_err());
    }

    #[test]
    fn every_parsed_arm_route_matches_its_archived_task_category() {
        let archive = load_candidate_archive(&archive_dir(), "SOL-F1").unwrap();
        assert_eq!(archive.arms.len(), CANDIDATE_ARM_COUNT);
        let mut seen = std::collections::BTreeSet::new();
        for arm in &archive.arms {
            assert!(seen.insert(&arm.arm_id), "duplicate arm {}", arm.arm_id);
            for route in &arm.routes {
                let task = Task::from_id(route).expect("parsed route has a current task");
                assert!(
                    archive_category_matches(task, &arm.archive_task),
                    "{} {} {}",
                    arm.arm_id,
                    route,
                    arm.archive_task
                );
            }
        }
    }

    #[test]
    fn scope_selects_exactly_the_mapped_task() {
        assert!(case_in_scope("FULL", Task::FullCorrection));
        assert!(!case_in_scope("FULL", Task::Rewrite));
        assert!(case_in_scope("NOTES_PROSE", Task::NotesProse));
        assert!(!case_in_scope("EXISTING_NOTES", Task::NotesProse));
        assert!(case_in_scope("EXISTING_NOTES", Task::ExistingNotes));
        assert!(!case_in_scope("unknown", Task::FullCorrection));
    }

    fn scratch_archive(name: &str) -> std::path::PathBuf {
        let real = archive_dir();
        let archive = load_candidate_archive(&real, "SOL-F1").unwrap();
        let scratch = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../.runtime/remaining-2026-10-18/candidate-runner-1017/example-unit-tests")
            .join(name)
            .join(format!(
                "{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
        std::fs::create_dir_all(scratch.join("bodies")).unwrap();
        for arm in &archive.arms {
            std::fs::copy(real.join(&arm.path), scratch.join(&arm.path)).unwrap();
        }
        std::fs::copy(real.join("manifest.json"), scratch.join("manifest.json")).unwrap();
        scratch
    }

    #[test]
    fn a_tampered_manifest_cannot_relabel_or_rewrite_a_body() {
        let scratch = scratch_archive("manifest-tamper");
        let manifest_path = scratch.join("manifest.json");
        let mut manifest: Value =
            serde_json::from_slice(&std::fs::read(&manifest_path).unwrap()).unwrap();
        let arms = manifest["arms"].as_array_mut().unwrap();
        let spelling = arms
            .iter_mut()
            .find(|arm| arm["arm_id"] == json!("BASE-V1-SPELLING"))
            .unwrap();
        spelling["task"] = json!("full");
        std::fs::write(
            &manifest_path,
            serde_json::to_vec_pretty(&manifest).unwrap(),
        )
        .unwrap();
        assert!(load_candidate_archive(&scratch, "SOL-F1").is_err());
        // The generated scratch is retained for inspection; nothing is deleted.
    }

    #[test]
    fn a_tampered_body_fails_its_manifest_hash_and_size() {
        let scratch = scratch_archive("body-tamper");
        let body_path = scratch.join("bodies/SOL-S1.txt");
        let mut bytes = std::fs::read(&body_path).unwrap();
        bytes.push(b' ');
        std::fs::write(&body_path, bytes).unwrap();
        assert!(load_candidate_archive(&scratch, "SOL-F1").is_err());
        // The generated scratch is retained for inspection; nothing is deleted.
    }

    #[test]
    fn the_immutable_archive_verifies_every_body_before_use() {
        let archive = load_candidate_archive(&archive_dir(), "SOL-F1").unwrap();
        assert_eq!(archive.arm().arm_id, "SOL-F1");
        assert_eq!(archive.manifest_sha256, CANDIDATE_MANIFEST_SHA256);
        assert_eq!(sha256_hex(archive.body.as_bytes()), archive.arm().sha256);
        assert!(load_candidate_archive(&archive_dir(), "not-an-arm").is_err());
    }

    #[test]
    fn bounded_archive_reads_refuse_short_and_long_files() {
        let scratch = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../.runtime/remaining-2026-10-18/candidate-runner-1017/example-unit-tests")
            .join(format!(
                "{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
        std::fs::create_dir_all(&scratch).unwrap();
        let exact = scratch.join("exact.txt");
        let long = scratch.join("long.txt");
        std::fs::write(&exact, b"abc").unwrap();
        std::fs::write(&long, b"abcd").unwrap();
        assert_eq!(read_bounded(&exact, 3).unwrap(), b"abc");
        assert!(read_bounded(&exact, 2).is_err());
        assert!(read_bounded(&exact, 4).is_err());
        assert!(read_bounded(&long, 3).is_err());
        // The generated scratch is retained for inspection; nothing is deleted.
    }

    fn inventory_scratch(name: &str) -> std::path::PathBuf {
        let scratch = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../.runtime/remaining-2026-10-18/candidate-runner-1017/example-unit-tests")
            .join("backend-inventory")
            .join(name)
            .join(format!(
                "{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
        std::fs::create_dir_all(&scratch).unwrap();
        scratch
    }

    #[test]
    fn backend_inventory_covers_immediate_dlls_and_excludes_other_entries() {
        let scratch = inventory_scratch("layout");
        let executable = scratch.join("server.exe");
        std::fs::write(&executable, b"exe-bytes").unwrap();
        std::fs::write(scratch.join("alpha.dll"), b"alpha-bytes").unwrap();
        std::fs::write(scratch.join("BETA.DLL"), b"beta").unwrap();
        std::fs::write(scratch.join("notes.txt"), b"not-a-dll").unwrap();
        std::fs::create_dir_all(scratch.join("nested")).unwrap();
        std::fs::write(scratch.join("nested/gamma.dll"), b"nested").unwrap();

        let inventory = backend_runtime_inventory(&executable).unwrap();
        let entries = inventory["entries"].as_array().unwrap();
        let names: Vec<&str> = entries
            .iter()
            .map(|entry| entry["basename"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["BETA.DLL", "alpha.dll", "server.exe"]);
        assert_eq!(inventory["entry_count"], json!(3));
        assert_eq!(inventory["dll_count"], json!(2));
        assert_eq!(
            inventory["selected_executable"]["sha256"],
            json!(sha256_hex(b"exe-bytes"))
        );
        for (name, bytes) in [
            ("BETA.DLL", b"beta".as_slice()),
            ("alpha.dll", b"alpha-bytes".as_slice()),
            ("server.exe", b"exe-bytes".as_slice()),
        ] {
            let entry = entries
                .iter()
                .find(|entry| entry["basename"] == json!(name))
                .unwrap();
            assert_eq!(entry["bytes"], json!(bytes.len()));
            assert_eq!(entry["sha256"], json!(sha256_hex(bytes)));
        }
        let mut lines = String::new();
        for entry in entries {
            lines.push_str(&format!(
                "{}\t{}\t{}\n",
                entry["basename"].as_str().unwrap(),
                entry["bytes"].as_u64().unwrap(),
                entry["sha256"].as_str().unwrap()
            ));
        }
        assert_eq!(
            inventory["aggregate_sha256"],
            json!(sha256_hex(lines.as_bytes()))
        );
        // The generated scratch is retained for inspection; nothing is deleted.
    }

    #[test]
    fn changing_a_dll_changes_the_inventory_digest_but_not_the_executable_hash() {
        let scratch = inventory_scratch("mutation");
        let executable = scratch.join("server.exe");
        let dll = scratch.join("helper.dll");
        std::fs::write(&executable, b"stable-exe").unwrap();
        std::fs::write(&dll, b"first").unwrap();
        let before = backend_runtime_inventory(&executable).unwrap();
        let mut bytes = std::fs::read(&dll).unwrap();
        bytes.push(b'!');
        std::fs::write(&dll, bytes).unwrap();
        let after = backend_runtime_inventory(&executable).unwrap();
        assert_eq!(
            before["selected_executable"]["sha256"],
            after["selected_executable"]["sha256"]
        );
        assert_ne!(before["aggregate_sha256"], after["aggregate_sha256"]);
        assert_ne!(
            before["entries"][0]["sha256"],
            after["entries"][0]["sha256"]
        );
        // The generated scratch is retained for inspection; nothing is deleted.
    }

    #[test]
    fn a_backend_with_no_companion_dlls_is_a_valid_inventory() {
        let scratch = inventory_scratch("no-dlls");
        let executable = scratch.join("server.exe");
        std::fs::write(&executable, b"only-exe").unwrap();
        let inventory = backend_runtime_inventory(&executable).unwrap();
        assert_eq!(inventory["entry_count"], json!(1));
        assert_eq!(inventory["dll_count"], json!(0));
        assert_eq!(
            inventory["aggregate_sha256"],
            json!(sha256_hex(
                format!("server.exe\t8\t{}\n", sha256_hex(b"only-exe")).as_bytes()
            ))
        );
        // The generated scratch is retained for inspection; nothing is deleted.
    }

    #[test]
    fn a_nonordinary_matching_entry_fails_the_inventory() {
        let scratch = inventory_scratch("nonordinary");
        let executable = scratch.join("server.exe");
        std::fs::write(&executable, b"exe").unwrap();
        std::fs::create_dir_all(scratch.join("trap.DLL")).unwrap();
        assert!(backend_runtime_inventory(&executable).is_err());
        // The generated scratch is retained for inspection; nothing is deleted.
    }

    #[test]
    fn candidate_mode_reports_the_missing_feature_before_reading_any_input() {
        if EVALUATION_FEATURE_ENABLED {
            return;
        }
        let error = run_candidate(
            Path::new("missing-corpus"),
            BackendTarget {
                executable: Path::new("missing-backend"),
                model: Path::new("missing-model"),
                model_id: "model-id",
                backend_id: "backend-id",
                evidence: Path::new("missing-evidence"),
            },
            Path::new("missing-archive"),
            "SOL-F1",
            None,
        )
        .unwrap_err();
        assert!(error.to_string().contains("evaluation feature"), "{error}");
    }
}
