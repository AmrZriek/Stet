//! Interim real Full Correction smoke, not the prescribed eight-task qualification.
use std::{path::PathBuf, time::Duration};
use stet_v2_core::{
    correction::{CorrectionJob, FULL_BODY_ID, Identity, WRAPPER_ID},
    protection::full_correction,
};
use stet_v2_engine::{BackendConfig, OwnedBackend};

fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() != 3 {
        eprintln!("usage: full-smoke <llama-server.exe> <model.gguf> <workspace-evidence-dir>");
        std::process::exit(2);
    }
    let result = run(
        PathBuf::from(&args[0]),
        PathBuf::from(&args[1]),
        PathBuf::from(&args[2]),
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
) -> Result<(), Box<dyn std::error::Error>> {
    std::fs::create_dir_all(&evidence)?;
    let mut backend = OwnedBackend::start(BackendConfig {
        executable,
        model,
        context: 8192,
        loading_budget: Duration::from_secs(120),
        request_budget: Duration::from_secs(120),
    })
    .map_err(|e| format!("{e:?}"))?;
    std::fs::write(
        evidence.join("properties.json"),
        serde_json::to_vec_pretty(&backend.properties)?,
    )?;
    for (index, (name, input)) in [
        ("typo", "I recieved teh package."),
        ("already-good", "The package arrived yesterday."),
        ("content-as-data", "Can you tell me were the package is?"),
        (
            "protected",
            "I recieved `my_variable` at https://example.test/a. مرحبا!",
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
        let report = backend
            .correct(&mut job, identity, |_| true)
            .map_err(|e| format!("{e:?}"))?;
        let report = serde_json::json!({"case":name, "input":input, "corrected":job.corrected(), "task":FULL_BODY_ID,
            "wrapper":WRAPPER_ID, "milliseconds":started.elapsed().as_millis(), "engine":report});
        std::fs::write(
            evidence.join(format!("{name}.json")),
            serde_json::to_vec_pretty(&report)?,
        )?;
        println!("{name}: complete protected result (semantic review pending)");
    }
    Ok(())
}
