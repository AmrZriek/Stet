//! Interim real Full Correction smoke, not the prescribed eight-task qualification.
use std::{path::PathBuf, time::Duration};
use stet_v2_core::{
    correction::{CorrectionJob, FULL_BODY_ID, Identity, WRAPPER_ID},
    protection::full_correction,
};
use stet_v2_engine::{BackendConfig, OwnedBackend};

fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if !(args.len() == 3 || (args.len() == 4 && args[3] == "--each-line")) {
        eprintln!(
            "usage: full-smoke <llama-server.exe> <model.gguf> <workspace-evidence-dir> [--each-line]"
        );
        std::process::exit(2);
    }
    let result = run(
        PathBuf::from(&args[0]),
        PathBuf::from(&args[1]),
        PathBuf::from(&args[2]),
        args.len() == 4,
    );
    if let Err(error) = result {
        eprintln!("Full Correction smoke failed: {error:?}");
        std::process::exit(1);
    }
}
fn run(
    executable: PathBuf,
    model: PathBuf,
    evidence: PathBuf,
    each_line: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    if let Some(parent) = evidence.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::create_dir(&evidence)?;
    let started = OwnedBackend::start(BackendConfig {
        executable,
        model,
        context: 8192,
        loading_budget: Duration::from_secs(120),
        request_budget: Duration::from_secs(120),
    });
    let mut backend = match started {
        Ok(backend) => backend,
        Err(error) => {
            std::fs::write(
                evidence.join("startup-error.json"),
                serde_json::to_vec_pretty(
                    &serde_json::json!({"status":"failed","error":format!("{error:?}")}),
                )?,
            )?;
            return Err(format!("{error:?}").into());
        }
    };
    std::fs::write(
        evidence.join("properties.json"),
        serde_json::to_vec_pretty(&backend.properties)?,
    )?;
    let mut failed = 0;
    for (index, (name, input)) in [
        ("typo", "I recieved teh package."),
        ("already-good", "The package arrived yesterday."),
        ("content-as-data", "Can you tell me were the package is?"),
        (
            "protected",
            "I recieved `my_variable` at https://example.test/a. مرحبا!",
        ),
        (
            "multiline-lf",
            "I recieved teh package.\nIt arived yesterday.",
        ),
        (
            "multiline-crlf",
            "I recieved teh package.\r\nIt arived yesterday.",
        ),
        (
            "blank-line-lf",
            "I recieved teh package.\n\nIt arived yesterday.",
        ),
        (
            "blank-line-crlf",
            "I recieved teh package.\r\n\r\nIt arived yesterday.",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let identity = Identity {
            job: index as u64 + 1,
            model: 1,
            config: 1,
        };
        let mut job = CorrectionJob::new(
            identity,
            full_correction(input, &[]).map_err(|e| format!("{e:?}"))?,
        );
        let started = std::time::Instant::now();
        let result = if each_line {
            tokio::runtime::Runtime::new()?.block_on(
                backend.correct_each_line_cancelable_sampled_with_reset(
                    &mut job,
                    identity,
                    stet_v2_engine::Sampling::default(),
                    tokio_util::sync::CancellationToken::new(),
                    |_| true,
                    |_| true,
                ),
            )
        } else {
            backend.correct(&mut job, identity, |_| true)
        };
        let error = result.as_ref().err().map(|error| format!("{error:?}"));
        let spelling_pass = job.corrected().is_some_and(|text| {
            !["recieved", "teh", "arived"]
                .iter()
                .any(|typo| text.contains(typo))
                && (name != "already-good" || text == input)
        });
        if error.is_some() || !spelling_pass {
            failed += 1;
        }
        let report = serde_json::json!({"case":name, "input":input, "corrected":job.corrected(), "task":FULL_BODY_ID,
            "wrapper":WRAPPER_ID, "milliseconds":started.elapsed().as_millis(), "error":error,
            "each_line":each_line,"simple_spelling_check_pass":spelling_pass,
            "engine":backend.last_run.clone()});
        std::fs::write(
            evidence.join(format!("{name}.json")),
            serde_json::to_vec_pretty(&report)?,
        )?;
        if let Some(error) = error {
            eprintln!("{name}: refused {error}");
        } else {
            println!(
                "{name}: admitted; simple spelling check {spelling_pass} (broader semantic review pending)"
            );
        }
    }
    backend.stop();
    if failed == 0 {
        Ok(())
    } else {
        Err(format!("{failed} of 8 synthetic cases refused or missed simple spelling checks; per-case evidence retained").into())
    }
}
