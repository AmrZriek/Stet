//! Crafted, noninteractive admission/recovery probe through the product engine.
use std::{path::PathBuf, time::Duration};
use stet_v2_core::{
    correction::{CorrectionError, CorrectionJob, Identity},
    protection::full_correction,
};
use stet_v2_engine::{BackendConfig, BackendState, EngineError, OwnedBackend};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() != 3 {
        return Err(
            "usage: context-overflow-smoke <llama-server.exe> <model.gguf> <new-evidence-dir>"
                .into(),
        );
    }
    let evidence = PathBuf::from(&args[2]);
    std::fs::create_dir(&evidence)?;
    let config = BackendConfig {
        executable: PathBuf::from(&args[0]),
        model: PathBuf::from(&args[1]),
        context: 8192,
        loading_budget: Duration::from_secs(120),
        request_budget: Duration::from_secs(120),
    };
    let mut backend = OwnedBackend::start(config.clone()).map_err(|e| format!("{e:?}"))?;
    std::fs::write(
        evidence.join("properties.json"),
        serde_json::to_vec_pretty(&backend.properties)?,
    )?;
    let identity = Identity {
        job: 1,
        model: 1,
        config: 1,
    };
    let original = "The package arrived yesterday. ".repeat(2000);
    let mut job = CorrectionJob::new(
        identity,
        full_correction(&original, &[]).map_err(|e| format!("{e:?}"))?,
    );
    let result = backend.correct(&mut job, identity, |_| true);
    let replacement = job.take_replacement(identity);
    let measurements = backend.last_run.as_ref();
    let over_budget = measurements.is_some_and(|report| {
        let required = report["input_tokens"]
            .as_u64()
            .and_then(|input| input.checked_add(report["requested"]["output_tokens"].as_u64()?))
            .and_then(|total| total.checked_add(report["requested"]["margin_tokens"].as_u64()?));
        required
            .zip(report["slot_capacity"].as_u64())
            .is_some_and(|(needed, capacity)| needed > capacity)
    });
    let refused = result == Err(EngineError::ContextOverflow)
        && job.original() == original
        && job.corrected().is_none()
        && replacement == Err(CorrectionError::NotComplete)
        && backend.state() == BackendState::Ready
        && over_budget;
    std::fs::write(
        evidence.join("overflow.json"),
        serde_json::to_vec_pretty(&serde_json::json!({
            "passed":refused,"original":original,"original_unchanged":job.original()==original,
            "error":result.err().map(|e|format!("{e:?}")),"corrected":job.corrected(),
            "replacement_error":replacement.err().map(|e|format!("{e:?}")),"engine":backend.last_run,
            "native_input_authority":false
        }))?,
    )?;
    if !refused {
        return Err("overflow admission invariant failed; inspect overflow.json".into());
    }

    // A capacity refusal retains the healthy backend for a fresh smaller job.
    std::fs::write(
        evidence.join("recovery-properties.json"),
        serde_json::to_vec_pretty(&backend.properties)?,
    )?;
    let identity = Identity {
        job: 2,
        model: 1,
        config: 1,
    };
    let mut job = CorrectionJob::new(
        identity,
        full_correction("I recieved teh package.", &[]).map_err(|e| format!("{e:?}"))?,
    );
    let result = backend.correct(&mut job, identity, |_| true);
    let recovered = result.is_ok() && job.corrected() == Some("I received the package.");
    std::fs::write(
        evidence.join("recovery.json"),
        serde_json::to_vec_pretty(&serde_json::json!({
            "passed":recovered,"error":result.err().map(|e|format!("{e:?}")),
            "corrected":job.corrected(),"engine":backend.last_run,"model_epoch":1,
            "native_input_authority":false
        }))?,
    )?;
    backend.stop();
    if !recovered {
        return Err("small-job recovery failed; inspect recovery.json".into());
    }
    println!(
        "PASS: measured overflow refused, original preserved, proof ineligible; the same ready backend corrected the smaller job. No native input or clipboard access."
    );
    Ok(())
}
