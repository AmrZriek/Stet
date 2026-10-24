//! Replay a recorded correction attempt through the real protection and engine path.
//!
//! The loop for the "model dropped a protected marker / document structure" class: it
//! reads the newest line of `.runtime/p3-desktop/corrections.jsonl` that carries an
//! `original`, rebuilds the protection document from it, runs the live model, and exits
//! `0` when the attempt is admitted and `1` when it is refused. Run it after any change
//! to masking or admission, and against the record the owner just produced.
//!
//! usage: replay-refusal <llama-server.exe> <model.gguf> [record index, default last]
//!
//! `STET_REPLAY_LOG` points the loop at an archived record file instead of the live log.
//! The default uses the same workspace root as the desktop writer, regardless of cwd.
use serde_json::Value;
use std::{path::PathBuf, time::Duration};
use stet_v2_core::{
    correction::{CorrectionJob, Identity},
    protection::{ProtectedDocument, full_correction},
};
use stet_v2_engine::{BackendConfig, OwnedBackend};

const LOG: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../.runtime/p3-desktop/corrections.jsonl"
);

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 2 {
        eprintln!("usage: replay-refusal <llama-server.exe> <model.gguf> [record index]");
        std::process::exit(2);
    }
    let records = load_log();
    let Some(record) = pick(&records, args.get(2)) else {
        eprintln!(
            "no record in {} carries a non-empty `original`; run the app to produce one",
            log_path().display()
        );
        std::process::exit(2);
    };
    let original = record["original"].as_str().unwrap_or_default();
    println!(
        "record ts={} job={} outcome={} build={} originals={} bytes",
        record["ts"],
        record["job"],
        record["outcome"],
        record["build"],
        original.len()
    );

    let document = match full_correction(original, &[]) {
        Ok(document) => document,
        Err(error) => {
            println!("protection refused the original: {error:?}");
            std::process::exit(1);
        }
    };
    let messages = stet_v2_core::correction::messages(&document);
    report(&document, record, &messages.user);
    let config = BackendConfig {
        executable: PathBuf::from(&args[0]),
        model: PathBuf::from(&args[1]),
        context: 8192,
        loading_budget: Duration::from_secs(120),
        request_budget: Duration::from_secs(180),
    };
    let mut backend = OwnedBackend::start(config).expect("start backend");
    let identity = Identity {
        job: 1,
        model: 1,
        config: 1,
    };
    let mut job = CorrectionJob::new(identity, document);
    let outcome = backend.correct(&mut job, identity, |_| true);
    let run = backend.last_run.clone().unwrap_or(Value::Null);
    backend.stop();
    match outcome {
        Ok(_) => {
            let corrected = job.corrected().unwrap_or_default();
            println!(
                "ADMITTED; breaks {} -> {}",
                breaks(original),
                breaks(corrected)
            );
            println!("corrected: {corrected:?}");
        }
        Err(error) => {
            println!("REFUSED {error:?}");
            println!("admission_error: {}", run["admission_error"]);
            println!("raw_output: {:?}", run["raw_output"]);
            std::process::exit(1);
        }
    }
}

/// Marker-to-atom map and the recorded masked prompt, so a reader sees exactly which
/// spans the model had to keep and whether this replay reproduces the recorded masking.
fn report(document: &ProtectedDocument, record: &Value, user_message: &str) {
    let masked = document.masked();
    for (marker, atom) in document.protected() {
        println!("  {marker} = {atom:?}");
    }
    println!(
        "  masked {} chars, original {} chars",
        masked.chars().count(),
        document.original().chars().count()
    );
    if let Some(recorded) = record["evidence"]["messages"]
        .as_array()
        .and_then(|turns| turns.iter().find(|turn| turn["role"] == "user"))
        .and_then(|turn| turn["content"].as_str())
    {
        println!(
            "  recorded user message {} this replay's user message",
            if recorded == user_message { "==" } else { "!=" }
        );
    }
}

fn breaks(text: &str) -> usize {
    text.chars().filter(|c| *c == '\n' || *c == '\r').count()
}

fn log_path() -> PathBuf {
    std::env::var_os("STET_REPLAY_LOG").map_or_else(|| PathBuf::from(LOG), PathBuf::from)
}

fn load_log() -> Vec<Value> {
    let path = log_path();
    std::fs::read_to_string(&path)
        .map(|text| {
            text.lines()
                .filter_map(|line| serde_json::from_str::<Value>(line).ok())
                .collect()
        })
        .unwrap_or_default()
}

fn pick<'a>(records: &'a [Value], index: Option<&String>) -> Option<&'a Value> {
    let replayable: Vec<&Value> = records
        .iter()
        .filter(|record| {
            record["original"]
                .as_str()
                .is_some_and(|text| !text.is_empty())
        })
        .collect();
    match index {
        Some(text) => text
            .parse::<usize>()
            .ok()
            .and_then(|index| replayable.get(index).copied()),
        None => replayable.last().copied(),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn default_log_is_the_desktop_writer_path() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap();
        let resolved = std::path::Path::new(super::LOG).components().fold(
            std::path::PathBuf::new(),
            |mut path, c| {
                if c == std::path::Component::ParentDir {
                    path.pop();
                } else {
                    path.push(c.as_os_str());
                }
                path
            },
        );
        assert_eq!(resolved, root.join(".runtime/p3-desktop/corrections.jsonl"));
    }
}
