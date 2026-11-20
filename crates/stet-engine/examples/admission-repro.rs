//! One-shot reproduction of one live correction admission outcome through the real engine.
//!
//! This harness adds no product code: it composes the production Full Correction prompt
//! (protection::full_correction then CorrectionJob), starts the owned backend with the
//! launch request the desktop app resolved for that profile, and drives
//! OwnedBackend::correct_cancelable_sampled_with_reset - the exact call the desktop
//! correction pass makes, including its streaming and reset callbacks.
//!
//! The input text is private owner text. The harness prints masked structure only, and its
//! evidence files replace every prompt/raw-output string with a character count and SHA-256
//! digest (scrub). Keep the output directory inside the gitignored runtime scratch area.
//!
//! usage: admission-repro <llama.exe> <model.gguf> <input.txt> <new-evidence-dir>
//!                       [production|explicit] [auto|cpu|cuda]
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use stet_v2_core::correction::{CorrectionError, CorrectionJob, Identity, Task};
use stet_v2_core::protection::{ProtectionError, full_correction};
use stet_v2_engine::{
    BackendConfig, BackendDevice, EngineError, FlashAttention, LaunchHardware, LaunchRequest,
    OwnedBackend, Sampling,
};
use tokio_util::sync::CancellationToken;

const CONTEXT_TOKENS: usize = 8192;
const LOADING_BUDGET: Duration = Duration::from_secs(120);
const REQUEST_BUDGET: Duration = Duration::from_secs(120);
const SHAPE_CHARS: usize = 40;
const CONTENT_DELIMITER: &str = "STET_CONTENT_";

#[derive(Default)]
struct Capture {
    raw: String,
    chunks: usize,
    resets: usize,
}

fn sha256(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.as_bytes()))
}

fn chars(text: &str) -> usize {
    text.chars().count()
}

fn line_breaks(text: &str) -> usize {
    text.chars().filter(|character| *character == '\n').count()
}

/// Ordered runs of line breaks, matching the engine's layout check for this LF-only input.
fn break_runs(text: &str) -> Vec<usize> {
    let mut runs = Vec::new();
    let mut count = 0_usize;
    for character in text.chars() {
        if character == '\n' {
            count += 1;
        } else if !character.is_whitespace() && count != 0 {
            runs.push(count);
            count = 0;
        }
    }
    if count != 0 {
        runs.push(count);
    }
    runs
}

/// Structure-preserving redaction: runs of five or more alphanumeric characters become
/// the token <wN>. Short function words, punctuation and line breaks stay, so a shape can be
/// read without the private words themselves.
fn mask_words(text: &str) -> String {
    fn flush(word: &mut String, out: &mut String) {
        if chars(word) >= 5 {
            out.push_str(&format!("<w{}>", chars(word)));
        } else {
            out.push_str(word);
        }
        word.clear();
    }
    let mut out = String::new();
    let mut word = String::new();
    for character in text.chars() {
        if character.is_alphanumeric() {
            word.push(character);
        } else {
            flush(&mut word, &mut out);
            out.push(character);
        }
    }
    flush(&mut word, &mut out);
    out
}

fn head_chars(text: &str, count: usize) -> String {
    text.chars().take(count).collect()
}

fn tail_chars(text: &str, count: usize) -> String {
    text.chars()
        .skip(chars(text).saturating_sub(count))
        .collect()
}

/// The marker namespace the document masked its protected atoms with, derived without
/// reaching into private core state: the prefix is __STET_<nonce>_.
fn marker_prefix(masked: &str) -> Option<String> {
    let start = masked.find("__STET_")?;
    let after = start + "__STET_".len();
    let end = after + masked[after..].find('_')? + 1;
    Some(masked[start..end].to_owned())
}

/// The admission subtype code mirrors the desktop routine-log codes; an engine example
/// cannot import them from the desktop crate, so they are restated here deliberately.
fn admission_code(error: &CorrectionError) -> &'static str {
    match error {
        CorrectionError::StaleResult => "admission_stale_result",
        CorrectionError::IncompleteOutput => "admission_incomplete_output",
        CorrectionError::ProtocolFailure => "admission_protocol_failure",
        CorrectionError::Cancelled => "admission_cancelled",
        CorrectionError::AlreadyAttempted => "admission_already_attempted",
        CorrectionError::NotComplete => "admission_not_complete",
        CorrectionError::OutputLengthAnomaly => "admission_output_length_anomaly",
        CorrectionError::Protection(error) => match error {
            ProtectionError::EmptySelection => "admission_empty_selection",
            ProtectionError::TooLarge => "admission_too_large",
            ProtectionError::InvalidSpan => "admission_invalid_span",
            ProtectionError::InvalidTerms => "admission_invalid_terms",
            ProtectionError::MarkerMismatch => "admission_marker_mismatch",
            ProtectionError::LayoutMismatch => "admission_layout_mismatch",
            ProtectionError::SyntaxMismatch => "admission_syntax_mismatch",
            ProtectionError::EmptyOutput => "admission_empty_output",
            ProtectionError::AmbiguousEdit => "admission_ambiguous_edit",
            ProtectionError::UnsupportedSyntax => "admission_unsupported_syntax",
        },
    }
}

fn error_code(error: &EngineError) -> &'static str {
    match error {
        EngineError::Admission(admission) => admission_code(admission),
        EngineError::ContextOverflow => "context_overflow",
        EngineError::Cancelled => "cancelled",
        EngineError::Protocol => "protocol",
        EngineError::Http => "http",
        EngineError::Spawn => "spawn",
        EngineError::Configuration => "configuration",
        EngineError::LoadingDeadline => "loading_deadline",
        EngineError::Sampling(_) => "sampling",
        _ => "other",
    }
}

/// Replace every field that can hold prompt or model text with its shape and digest.
fn scrub(value: &Value) -> Value {
    match value {
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .map(|(key, inner)| {
                    let scrubbed = if matches!(
                        key.as_str(),
                        "raw_output" | "rendered_prompt" | "content" | "system" | "user"
                    ) {
                        inner.as_str().map_or_else(
                            || scrub(inner),
                            |text| json!({"chars": chars(text), "sha256": sha256(text)}),
                        )
                    } else {
                        scrub(inner)
                    };
                    (key.clone(), scrubbed)
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(scrub).collect()),
        other => other.clone(),
    }
}

fn write_json(path: &Path, value: &Value) -> Result<(), Box<dyn std::error::Error>> {
    std::fs::write(path, serde_json::to_vec_pretty(value)?)?;
    Ok(())
}

fn line_shapes(text: &str) -> Vec<usize> {
    text.split('\n').map(chars).collect()
}

/// Counts of characters that the protection layer reads as markup, so a syntax-signature
/// change can be spotted without printing the words.
fn markup_counts(text: &str) -> Value {
    let count = |needle: char| {
        text.chars()
            .filter(|character| *character == needle)
            .count()
    };
    json!({
        "open_angle": count('<'),
        "ampersand": count('&'),
        "backtick": count('`'),
        "asterisk": count('*'),
        "underscore": count('_'),
        "hash": count('#'),
        "open_bracket": count('['),
        "close_bracket": count(']'),
        "backslash": count('\\'),
    })
}

/// Re-run the admission path's own layout checks against the captured text, so a refusal can
/// be attributed to one check without ever printing the private words.
fn diagnosis(original: &str, raw: &str) -> Value {
    let reconstruct = match full_correction(original, &[]) {
        Ok(document) => document
            .reconstruct(raw)
            .err()
            .map(|error| format!("{error:?}")),
        Err(error) => Some(format!("protection: {error:?}")),
    };
    let original_tail = &original[original.trim_end().len()..];
    let raw_tail = &raw[raw.trim_end().len()..];
    let tail_refuses = line_breaks(raw_tail) > line_breaks(original_tail);
    let restored = format!("{}{}", raw.trim_end(), original_tail);
    let breaks_equal = break_runs(&restored) == break_runs(original);
    json!({
        "reconstruct_error": reconstruct,
        "layout": {
            "original_tail_chars": chars(original_tail),
            "original_tail_newlines": line_breaks(original_tail),
            "raw_tail_chars": chars(raw_tail),
            "raw_tail_newlines": line_breaks(raw_tail),
            "tail_check_refuses": tail_refuses,
            "break_runs_equal_after_tail_restore": breaks_equal,
            "layout_refuses": tail_refuses || !breaks_equal,
        },
        "structure": {
            "original_lines": line_shapes(original).len(),
            "raw_lines": line_shapes(raw).len(),
            "original_line_chars": line_shapes(original),
            "raw_line_chars": line_shapes(raw),
            "original_leading_whitespace_chars": chars(&original[..original.len() - original.trim_start().len()]),
            "raw_leading_whitespace_chars": chars(&raw[..raw.len() - raw.trim_start().len()]),
        },
        "markup": {
            "original": markup_counts(original),
            "raw": markup_counts(raw),
        },
    })
}

fn parse_device(name: &str) -> Result<BackendDevice, Box<dyn std::error::Error>> {
    match name {
        "auto" => Ok(BackendDevice::Auto),
        "cpu" => Ok(BackendDevice::Cpu),
        "cuda" => Ok(BackendDevice::Cuda),
        other => Err(format!("unknown device {other}; use auto, cpu or cuda").into()),
    }
}

fn parse_sampling(mode: &str) -> Result<Sampling, Box<dyn std::error::Error>> {
    match mode {
        // What the live desktop request actually sent: its stored temperature 0.0 and top_k 1
        // are the frozen defaults, so only those two keys exist on the wire.
        "production" => Ok(Sampling::default()),
        // The same four stored values passed explicitly, including top_p 1.0 and min_p 0.0.
        "explicit" => Ok(Sampling {
            temperature: Some(0.0),
            top_k: Some(1),
            top_p: Some(1.0),
            min_p: Some(0.0),
        }),
        other => Err(format!("unknown sampling mode {other}; use production or explicit").into()),
    }
}

fn sampler_report(mode: &str, sampling: Sampling) -> Value {
    json!({
        "mode": mode,
        "wire": {
            "temperature": sampling.temperature.unwrap_or(0.0),
            "top_k": sampling.top_k.unwrap_or(1),
            "top_p": sampling.top_p,
            "min_p": sampling.min_p,
        },
        "key_presence": {
            "temperature": "always sent",
            "top_k": "always sent",
            "top_p": if sampling.top_p.is_some() { "sent" } else { "absent; backend default applies" },
            "min_p": if sampling.min_p.is_some() { "sent" } else { "absent; backend default applies" },
        },
        "stored_profile": {
            "temperature": 0.0,
            "top_k": 1,
            "top_p": 1.0,
            "min_p": 0.0,
        },
    })
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    if args.len() < 4 || args.len() > 6 {
        return Err(
            "usage: admission-repro <llama.exe> <model.gguf> <input.txt> <new-evidence-dir> \
             [production|explicit] [auto|cpu|cuda]"
                .into(),
        );
    }
    let executable = PathBuf::from(&args[0]);
    let model = PathBuf::from(&args[1]);
    let input_path = PathBuf::from(&args[2]);
    let evidence = PathBuf::from(&args[3]);
    let mode = args.get(4).map_or_else(
        || "production".to_owned(),
        |value| value.to_string_lossy().into_owned(),
    );
    let device = args.get(5).map_or_else(
        || "cpu".to_owned(),
        |value| value.to_string_lossy().into_owned(),
    );
    let sampling = parse_sampling(&mode)?;
    let device = parse_device(&device)?;
    if !executable.is_file() || !model.is_file() || !input_path.is_file() {
        return Err("server, model or input file is missing".into());
    }

    let original = std::fs::read_to_string(&input_path)?;
    let source_characters = chars(&original);
    let document = full_correction(&original, &[]).map_err(|error| format!("{error:?}"))?;
    let masked = document.masked().to_owned();
    let markers: Vec<String> = document
        .protected()
        .map(|(marker, _)| marker.to_owned())
        .collect();
    let prefix = marker_prefix(&masked);
    let masked_equals_original = masked == original;

    let parent = evidence
        .parent()
        .ok_or("the evidence directory needs a parent")?;
    std::fs::create_dir_all(parent)?;
    // Never overwrite a previous run: the evidence path names one exact observation.
    std::fs::create_dir(&evidence)?;

    let runtime = tokio::runtime::Runtime::new()?;
    let loading_started = Instant::now();
    let config = BackendConfig {
        executable,
        model,
        context: CONTEXT_TOKENS,
        loading_budget: LOADING_BUDGET,
        request_budget: REQUEST_BUDGET,
    };
    // The live profile stored device Auto, gpu_layers Auto and flash attention Off; the
    // device argument only changes where the same weights are computed.
    let request = LaunchRequest {
        hardware: LaunchHardware {
            gpu_layers: None,
            flash_attention: FlashAttention::Off,
        },
        device,
    };
    let mut backend = runtime
        .block_on(OwnedBackend::start_cancelable_request(
            config,
            request,
            CancellationToken::new(),
        ))
        .map_err(|error| format!("backend start: {error:?}"))?;
    let loading_ms = loading_started.elapsed().as_millis();
    write_json(&evidence.join("properties.json"), &backend.properties)?;

    let identity = Identity {
        job: 1,
        model: 1,
        config: 1,
    };
    let mut job = CorrectionJob::with_task(identity, document, Task::FullCorrection);
    let state = RefCell::new(Capture::default());
    let started = Instant::now();
    let result = runtime.block_on(backend.correct_cancelable_sampled_with_reset(
        &mut job,
        identity,
        sampling,
        CancellationToken::new(),
        |chunk| {
            let mut capture = state.borrow_mut();
            capture.raw.push_str(chunk);
            capture.chunks += 1;
            true
        },
        |completed| {
            let mut capture = state.borrow_mut();
            capture.raw.clear();
            capture.raw.push_str(completed);
            capture.resets += 1;
            true
        },
    ));
    let elapsed_ms = started.elapsed().as_millis();
    let capture = state.into_inner();
    let raw = &capture.raw;

    let (outcome, corrected) = match &result {
        Ok(_) => (
            json!({"admitted": true, "error": Value::Null, "admission_code": Value::Null}),
            job.corrected().map(|text| {
                json!({"chars": chars(text), "sha256": sha256(text), "identical_to_original": text == original})
            }),
        ),
        Err(error) => (
            json!({
                "admitted": false,
                "error": format!("{error:?}"),
                "engine_error": error_code(error),
                "admission_code": match error {
                    EngineError::Admission(admission) => json!(admission_code(admission)),
                    _ => Value::Null,
                },
                "kind": match error {
                    EngineError::Admission(_) => "admission",
                    _ => "transport_or_capacity",
                },
            }),
            None,
        ),
    };

    let surviving_markers = markers
        .iter()
        .filter(|marker| raw.contains(marker.as_str()))
        .count();
    let record = json!({
        "schema": "admission-repro/1",
        "input": {
            "path": input_path,
            "chars": source_characters,
            "bytes": original.len(),
            "sha256": sha256(&original),
            "line_breaks": line_breaks(&original),
            "masked_chars": chars(&masked),
            "masked_equals_original": masked_equals_original,
            "protected_atoms": markers.len(),
            "marker_prefix": prefix,
            "layout_break_runs": break_runs(&original),
        },
        "route": {
            "task": Task::FullCorrection.id(),
            "body_id": Task::FullCorrection.body_id(),
            "wrapper_id": job.wrapper_id(),
            "message_chars": {
                "system": chars(&job.messages().system),
                "user": chars(&job.messages().user),
            },
            "message_sha256": {
                "system": sha256(&job.messages().system),
                "user": sha256(&job.messages().user),
            },
        },
        "launch": {
            "device": device.as_setting(),
            "gpu_layers": "auto",
            "flash_attention": "off",
            "context_tokens": CONTEXT_TOKENS,
            "loading_budget_ms": LOADING_BUDGET.as_millis(),
            "request_budget_ms": REQUEST_BUDGET.as_millis(),
            "loading_ms": loading_ms,
            "resolved": backend.launch_report(),
            "observed_hardware": backend.hardware_observation(),
        },
        "sampler": sampler_report(&mode, sampling),
        "outcome": outcome,
        "elapsed_ms": elapsed_ms,
        "stream": {
            "chunks": capture.chunks,
            "reset_events": capture.resets,
            "raw_chars": chars(raw),
            "raw_bytes": raw.len(),
            "raw_sha256": sha256(raw),
            "raw_line_breaks": line_breaks(raw),
            "raw_break_runs": break_runs(raw),
            "layout_break_runs_match": break_runs(raw) == break_runs(&original),
            "identical_to_original": raw == &original,
            "identical_to_masked": raw == &masked,
            "marker_mentions": prefix.as_ref().map_or(0, |prefix| raw.matches(prefix.as_str()).count()),
            "markers_expected": markers.len(),
            "markers_surviving": surviving_markers,
            "content_delimiter_echoed": raw.contains(CONTENT_DELIMITER),
            "shape": {
                "first": mask_words(&head_chars(raw, SHAPE_CHARS)),
                "last": mask_words(&tail_chars(raw, SHAPE_CHARS)),
                "masking": "runs of 5 or more alphanumeric characters shown as <wN>; punctuation and line breaks kept",
            },
        },
        "corrected": corrected,
        "engine_state_after": format!("{:?}", backend.state()),
        "diagnosis": diagnosis(&original, raw),
        "engine_report": backend.last_run.as_ref().map(scrub),
    });
    write_json(&evidence.join("run.json"), &record)?;

    println!("outcome.admitted: {}", record["outcome"]["admitted"]);
    println!("outcome.error: {}", record["outcome"]["error"]);
    println!(
        "outcome.admission_code: {}",
        record["outcome"]["admission_code"]
    );
    println!("elapsed_ms: {elapsed_ms} (loading_ms: {loading_ms})");
    println!(
        "raw: chars={} sha256={} identical_to_original={} identical_to_masked={}",
        record["stream"]["raw_chars"],
        record["stream"]["raw_sha256"],
        record["stream"]["identical_to_original"],
        record["stream"]["identical_to_masked"]
    );
    println!(
        "markers: expected={} surviving={} mentions={} delimiter_echoed={}",
        record["stream"]["markers_expected"],
        record["stream"]["markers_surviving"],
        record["stream"]["marker_mentions"],
        record["stream"]["content_delimiter_echoed"]
    );
    println!(
        "shape.first: {}",
        record["stream"]["shape"]["first"]
            .as_str()
            .unwrap_or_default()
    );
    println!(
        "shape.last: {}",
        record["stream"]["shape"]["last"]
            .as_str()
            .unwrap_or_default()
    );
    println!(
        "diagnosis: reconstruct={} layout_refuses={} tail_refuses={} breaks_equal={}",
        record["diagnosis"]["reconstruct_error"],
        record["diagnosis"]["layout"]["layout_refuses"],
        record["diagnosis"]["layout"]["tail_check_refuses"],
        record["diagnosis"]["layout"]["break_runs_equal_after_tail_restore"]
    );
    println!("evidence: {}", evidence.display());
    backend.stop();
    Ok(())
}

fn main() {
    if let Err(error) = run() {
        eprintln!("admission repro: {error}");
        std::process::exit(1);
    }
}
