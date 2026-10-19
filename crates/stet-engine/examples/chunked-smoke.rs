//! Real-server sequential chunking and readiness evidence, with no native authority.
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    io::Read,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use stet_v2_core::{
    correction::{CorrectionJob, Identity},
    protection::full_correction,
};
use stet_v2_engine::{BackendConfig, BackendState, FlashAttention, LaunchHardware, OwnedBackend};

fn hash(path: &Path) -> std::io::Result<String> {
    let mut input = std::fs::File::open(path)?;
    let mut digest = Sha256::new();
    let mut buffer = [0; 65536];
    loop {
        let count = input.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        digest.update(&buffer[..count]);
    }
    Ok(format!("{:x}", digest.finalize()))
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() != 3 && args.len() != 5 {
        return Err(
            "usage: chunked-smoke <llama-server.exe> <model.gguf> <new-evidence-dir> [<auto|gpu-layers> <auto|on|off>]".into(),
        );
    }
    let hardware = if args.len() == 5 {
        let gpu = args[3].to_str().ok_or("GPU layers must be UTF-8")?;
        LaunchHardware {
            gpu_layers: if gpu == "auto" {
                None
            } else {
                Some(gpu.parse::<u32>()?)
            },
            flash_attention: match args[4].to_str() {
                Some("auto") => FlashAttention::Auto,
                Some("on") => FlashAttention::On,
                Some("off") => FlashAttention::Off,
                _ => return Err("Flash attention must be auto, on or off".into()),
            },
        }
    } else {
        LaunchHardware::default()
    };
    let destination = PathBuf::from(&args[2]);
    std::fs::create_dir(&destination)?;
    let config = BackendConfig {
        executable: PathBuf::from(&args[0]),
        model: PathBuf::from(&args[1]),
        context: 1024,
        loading_budget: Duration::from_secs(180),
        request_budget: Duration::from_secs(180),
    };
    let mut identity_report = json!({"server_sha256":hash(&config.executable)?,
        "model_sha256":hash(&config.model)?, "probe_sha256":hash(&std::env::current_exe()?)?,
        "source_sha256":format!("{:x}", Sha256::digest(include_bytes!("chunked-smoke.rs"))),
        "requested_context":config.context, "requested_launch_hardware":format!("{hardware:?}"), "native_input_authority":false,
        "semantic_qualification":false});
    std::fs::write(
        destination.join("identity.json"),
        serde_json::to_vec_pretty(&identity_report)?,
    )?;
    let start = Instant::now();
    let mut backend =
        match tokio::runtime::Runtime::new()?.block_on(OwnedBackend::start_cancelable_hardware(
            config,
            hardware,
            tokio_util::sync::CancellationToken::new(),
        )) {
            Ok(backend) => backend,
            Err(error) => {
                identity_report["loading_error"] = json!(format!("{error:?}"));
                std::fs::write(
                    destination.join("identity.json"),
                    serde_json::to_vec_pretty(&identity_report)?,
                )?;
                return Err(format!("readiness failed: {error:?}").into());
            }
        };
    identity_report["loading_milliseconds"] = json!(start.elapsed().as_millis());
    identity_report["ready"] = json!(backend.state() == BackendState::Ready);
    identity_report["properties"] = backend.properties.clone();
    std::fs::write(
        destination.join("identity.json"),
        serde_json::to_vec_pretty(&identity_report)?,
    )?;
    let original: String = (1..=64)
        .map(|n| format!("Parcel {n} arived on Tuesday.\r\n"))
        .collect();
    let identity = Identity {
        job: 1,
        model: 1,
        config: 1,
    };
    let mut job = CorrectionJob::new(
        identity,
        full_correction(&original, &[]).map_err(|e| format!("{e:?}"))?,
    );
    let start = Instant::now();
    let result = backend.correct(&mut job, identity, |_| true);
    let report = backend.last_run.as_ref();
    let chunked = report.is_some_and(|r| r["chunks"].as_u64().is_some_and(|n| n > 1));
    let complete = result.is_ok() && job.corrected().is_some() && chunked;
    let exact_expected = job.corrected() == Some(original.replace("arived", "arrived").as_str());
    let logical_expected = job.corrected().is_some_and(|text| {
        text.replace("\r\n", "\n").replace('\r', "\n")
            == original.replace("arived", "arrived").replace("\r\n", "\n")
    });
    std::fs::write(
        destination.join("chunking.json"),
        serde_json::to_vec_pretty(&json!({
        "passed":complete, "exact_expected":exact_expected, "logical_expected":logical_expected,
        "error":result.err().map(|e| format!("{e:?}")),
        "original_retained":job.original()==original, "corrected":job.corrected(), "engine":report,
        "milliseconds":start.elapsed().as_millis(), "native_input_authority":false,
        "semantic_adjudication":"pending human review"}))?,
    )?;
    backend.stop();
    if !complete {
        return Err("real-server chunking failed; inspect saved evidence".into());
    }
    println!(
        "PASS: ready/template/tokenizer probes and complete multi-chunk reconstruction; exact expected repair: {exact_expected}. Semantic qualification pending."
    );
    Ok(())
}
