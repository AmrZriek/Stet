//! Release developer smoke for the public hardware request/evidence API.
//!
//! Usage:
//!   hardware-smoke <llama-server.exe> <model.gguf> <auto|cpu|cuda> <NEW-output.json>
//!
//! The output path is created exactly once and never overwritten. The helper records
//! requested, launched and backend-reported hardware facts, then runs one short synthetic
//! Spelling job. It is evidence, not a quality or performance comparison.

use serde_json::{Value, json};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use stet_v2_core::correction::{CorrectionJob, Identity, Task};
use stet_v2_core::protection::full_correction;
use stet_v2_engine::{
    BackendConfig, BackendDevice, FlashAttention, LaunchHardware, LaunchRequest, OwnedBackend,
};

const USAGE: &str =
    "usage: hardware-smoke <llama-server.exe> <model.gguf> <auto|cpu|cuda> <NEW-output.json>";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() == 1 && matches!(args[0].as_str(), "--help" | "-h") {
        println!("{USAGE}");
        return;
    }
    if args.len() != 4 {
        eprintln!("{USAGE}");
        std::process::exit(2);
    }
    let Some(device) = BackendDevice::from_setting(&args[2]) else {
        eprintln!("mode must be auto, cpu or cuda\n{USAGE}");
        std::process::exit(2);
    };
    let executable = PathBuf::from(&args[0]);
    let model = PathBuf::from(&args[1]);
    let output = PathBuf::from(&args[3]);
    if executable.as_os_str().is_empty() || model.as_os_str().is_empty() {
        eprintln!("server and model paths are required\n{USAGE}");
        std::process::exit(2);
    }
    if output.exists() {
        eprintln!("output path already exists; refusing to overwrite it");
        std::process::exit(2);
    }

    let report = match run(&executable, &model, device) {
        Ok(report) => report,
        Err(error) => json!({"schema":"hardware-smoke/1","status":"error","error":error}),
    };
    if let Err(error) = write_new(&output, &report) {
        eprintln!("could not write evidence: {error}");
        std::process::exit(2);
    }
    if report["status"] == "ok" {
        println!("PASS: hardware smoke completed; inspect the evidence file for observed facts.");
    } else {
        eprintln!("FAIL: hardware smoke did not complete; evidence was preserved.");
        std::process::exit(1);
    }
}

fn run(executable: &Path, model: &Path, device: BackendDevice) -> Result<Value, String> {
    let request = LaunchRequest {
        hardware: LaunchHardware {
            // Deliberately retained for every mode so CPU can show applied 0/off.
            gpu_layers: Some(12),
            flash_attention: FlashAttention::On,
        },
        device,
    };
    let mut report = json!({
        "schema": "hardware-smoke/1",
        "status": "starting",
        "mode": device.as_setting(),
        "requested": request.requested_report(),
        "evidence_scope": "developer-owned local smoke; one synthetic spelling input; no quality or performance qualification",
        "limitations": [
            "operator-selected executable/model paths are private evidence and are not recorded",
            "elapsed times are uncontrolled observations, not benchmarks",
            "a successful spelling admission is not a quality/default decision",
            "no native input, clipboard, UI or network authority is used"
        ]
    });
    let config = BackendConfig {
        executable: executable.to_owned(),
        model: model.to_owned(),
        context: 1024,
        loading_budget: Duration::from_secs(180),
        request_budget: Duration::from_secs(180),
    };
    let started = Instant::now();
    let runtime = tokio::runtime::Runtime::new().map_err(|error| format!("{error:?}"))?;
    let mut backend = match runtime.block_on(OwnedBackend::start_cancelable_request(
        config,
        request,
        tokio_util::sync::CancellationToken::new(),
    )) {
        Ok(backend) => backend,
        Err(error) => {
            report["status"] = json!("start_error");
            report["loading_milliseconds"] = json!(started.elapsed().as_millis());
            report["start_error"] = json!(format!("{error:?}"));
            return Ok(report);
        }
    };
    report["status"] = json!("ready");
    report["loading_milliseconds"] = json!(started.elapsed().as_millis());
    report["fell_back_to_cpu"] = json!(backend.fell_back_to_cpu());
    report["launch"] = backend.launch_report();
    report["observed"] = backend.hardware_observation();
    report["build_info"] = backend.properties["build_info"].clone();

    let original = "Parcel arived on Tuesday.";
    let document = match full_correction(original, &[]) {
        Ok(document) => document,
        Err(error) => {
            report["status"] = json!("generation_error");
            report["generation_error"] = json!(format!("{error:?}"));
            backend.stop();
            return Ok(report);
        }
    };
    let identity = Identity {
        job: 1,
        model: 1,
        config: 1,
    };
    let mut job = CorrectionJob::with_task(identity, document, Task::Spelling);
    let generated = Instant::now();
    let result = backend.correct(&mut job, identity, |_| true);
    report["generation_milliseconds"] = json!(generated.elapsed().as_millis());
    report["requested_report"] = backend
        .last_run
        .as_ref()
        .map(|report| report["requested"].clone())
        .unwrap_or(Value::Null);
    match result {
        Ok(_) => match job.corrected() {
            Some(corrected) => {
                report["status"] = json!("ok");
                report["corrected"] = json!(corrected);
                report["exact_original"] = json!(original);
            }
            None => {
                report["status"] = json!("generation_error");
                report["generation_error"] = json!("no complete corrected output");
            }
        },
        Err(error) => {
            report["status"] = json!("generation_error");
            report["generation_error"] = json!(format!("{error:?}"));
        }
    }
    backend.stop();
    Ok(report)
}

fn write_new(path: &Path, report: &Value) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(report).map_err(|error| error.to_string())?;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| error.to_string())?;
    file.write_all(&bytes).map_err(|error| error.to_string())?;
    file.write_all(b"\n").map_err(|error| error.to_string())?;
    file.sync_all().map_err(|error| error.to_string())
}
