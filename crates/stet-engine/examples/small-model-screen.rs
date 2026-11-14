//! Development probe for compact prompts and sampling; never selects a winner.
//! Uses only synthetic development cases and the public protected correction path.
//! Requires --features stet-v2-core/evaluation for a real run; the default build
//! compiles and refuses the run with a typed message. Existing evidence is never
//! overwritten, and every run writes a startup receipt before launching a model.
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use stet_v2_core::correction::{CorrectionJob, Identity, Options, Task};
use stet_v2_core::protection::full_correction;
use stet_v2_engine::{
    BackendConfig, BackendDevice, LaunchHardware, LaunchRequest, OwnedBackend, Sampling,
};
use tokio_util::sync::CancellationToken;

const CONTEXT_TOKENS: usize = 8192;
const LOADING_BUDGET: Duration = Duration::from_secs(180);
const REQUEST_BUDGET: Duration = Duration::from_secs(180);

/// A vendor sampler starting point: temperature, top_k, top_p, min_p.
type Sampler = (f64, u64, f64, f64);

/// The Qwen-card starting point. Ling runs need their own 1.0 arm passed explicitly;
/// a 0.6 Ling run is never relabeled as the vendor setting.
const DEFAULT_SAMPLER: Sampler = (0.6, 20, 0.95, 0.0);

fn parse_sampler(text: &str) -> Result<Sampler, Box<dyn std::error::Error>> {
    let parts: Vec<&str> = text.split(',').map(str::trim).collect();
    if parts.len() != 4 {
        return Err("sampler must be TEMPERATURE,TOP_K,TOP_P,MIN_P".into());
    }
    let temperature = parts[0].parse::<f64>()?;
    let top_k = parts[1].parse::<u64>()?;
    let top_p = parts[2].parse::<f64>()?;
    let min_p = parts[3].parse::<f64>()?;
    if !temperature.is_finite()
        || !(0.0..=2.0).contains(&temperature)
        || top_k == 0
        || !top_p.is_finite()
        || !(0.0..=1.0).contains(&top_p)
        || !min_p.is_finite()
        || !(0.0..=1.0).contains(&min_p)
    {
        return Err("sampler value is not finite or is out of range".into());
    }
    Ok((temperature, top_k, top_p, min_p))
}

fn arms(sampled: Sampler) -> Vec<(String, bool, Option<Sampler>)> {
    let temperature = sampled.0;
    vec![
        ("baseline-greedy".to_owned(), false, None),
        (
            format!("baseline-sampled-t{temperature}"),
            false,
            Some(sampled),
        ),
        ("compact-greedy".to_owned(), true, None),
        (
            format!("compact-sampled-t{temperature}"),
            true,
            Some(sampled),
        ),
    ]
}

fn sha(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// Stream the file so model artifacts never enter memory whole.
fn file_identity(path: &Path) -> Result<(u64, String), std::io::Error> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    // Heap-allocated: a 1 MiB stack array overflowed the Windows main thread
    // before the startup receipt could be written.
    let mut buffer = vec![0u8; 1024 * 1024];
    let mut bytes = 0u64;
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        bytes += read as u64;
    }
    Ok((bytes, format!("{:x}", hasher.finalize())))
}

fn file_identity_json(path: &Path) -> Value {
    match file_identity(path) {
        Ok((bytes, sha256)) => json!({"path": path, "bytes": bytes, "sha256": sha256}),
        Err(error) => json!({"path": path, "error": error.to_string()}),
    }
}

fn write_json(path: &Path, value: &Value) -> Result<(), Box<dyn std::error::Error>> {
    std::fs::write(path, serde_json::to_vec_pretty(value)?)?;
    Ok(())
}

fn unix_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis())
        .unwrap_or(0)
}

fn sampler_json(sampled: Option<(f64, u64, f64, f64)>) -> Value {
    match sampled {
        Some((temperature, top_k, top_p, min_p)) => json!({
            "temperature": temperature,
            "top_k": top_k,
            "top_p": top_p,
            "min_p": min_p,
        }),
        None => {
            json!({"engine_default": "frozen greedy request (temperature 0.0, top_k 1, no top_p/min_p)"})
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    if !(4..=6).contains(&args.len()) {
        return Err(
            "usage: small-model-screen SERVER MODEL FIXTURE NEW-OUTPUT-DIR [TEMPERATURE,TOP_K,TOP_P,MIN_P] [cpu|cuda|auto]"
                .into(),
        );
    }
    let sampled = match args.get(4) {
        Some(value) => parse_sampler(&value.to_string_lossy())?,
        None => DEFAULT_SAMPLER,
    };
    let arms = arms(sampled);
    let device = match args
        .get(5)
        .and_then(|value| value.to_str())
        .unwrap_or("cpu")
    {
        "cpu" => BackendDevice::Cpu,
        "cuda" => BackendDevice::Cuda,
        "auto" => BackendDevice::Auto,
        _ => return Err("device must be cpu, cuda or auto".into()),
    };
    if !stet_v2_core::correction::EVALUATION_FEATURE_ENABLED {
        return Err(
            "the evaluation feature is required: --features stet-v2-core/evaluation".into(),
        );
    }
    let manifest_bytes = std::fs::read(args[2].join("cases.json"))?;
    let fixture: Value = serde_json::from_slice(&manifest_bytes)?;
    // Validate every prompt before creating evidence or launching a process.
    let bodies: Vec<_> = Task::ALL
        .iter()
        .map(|task| {
            let bytes = std::fs::read(args[2].join(format!("bodies/{}.txt", task.id())))?;
            let body = String::from_utf8(bytes)?;
            Options::evaluation_candidate(*task, &body)?;
            Ok::<_, Box<dyn std::error::Error>>((*task, body))
        })
        .collect::<Result<_, _>>()?;
    let cases = fixture["cases"].as_array().ok_or("missing cases")?;
    for case in cases {
        Task::from_id(case["task"].as_str().ok_or("task")?)?;
        full_correction(case["input"].as_str().ok_or("input")?, &[])
            .map_err(|error| format!("case protection: {error:?}"))?;
    }

    std::fs::create_dir(&args[3])?;
    std::fs::write(
        args[3].join("source.rs"),
        include_str!("small-model-screen.rs"),
    )?;
    let mut report = json!({
        "schema": "small-model-screen/2",
        "started_unix_ms": unix_ms(),
        "status": "starting",
        "scope": "synthetic development probe; no native authority; one sample per cell; no quality winner",
        "semantic_review": "pending human review",
        "exact_expected_scope": "literal string equality only; alternate valid phrasing is not a product failure; semantic review is separate",
        "fixture": {"path": args[2], "sha256": sha(&manifest_bytes), "bytes": manifest_bytes.len()},
        "runner": file_identity_json(&std::env::current_exe()?),
        "runner_source_sha256": sha(include_bytes!("small-model-screen.rs")),
        "engine_source_sha256": sha(include_bytes!("../src/lib.rs")),
        "core_source_sha256": sha(include_bytes!("../../stet-core/src/correction.rs")),
        "source_identity_scope": "runner source, engine lib.rs and core correction.rs; the executable hash covers the complete linked runner",
        "server": file_identity_json(&args[0]),
        "model": file_identity_json(&args[1]),
        "requested_launch": {
            "device": format!("{device:?}"),
            "context_tokens": CONTEXT_TOKENS,
            "loading_budget_ms": LOADING_BUDGET.as_millis(),
            "request_budget_ms": REQUEST_BUDGET.as_millis(),
        },
        "arms": arms.iter().map(|(name, compact, sampled)| json!({
            "arm": name,
            "body": if *compact { format!("{}/bodies", args[2].display()) } else { "builtin".to_owned() },
            "sampling": sampler_json(*sampled),
        })).collect::<Vec<_>>(),
        "results": [],
    });
    let identity_error = report["server"]
        .get("error")
        .or_else(|| report["model"].get("error"))
        .cloned();
    if let Some(error) = identity_error {
        report["status"] = json!("input_error");
        report["startup_error"] = error.clone();
        write_json(&args[3].join("start.json"), &report)?;
        return Err(format!("artifact identity failed: {error}").into());
    }
    write_json(&args[3].join("start.json"), &report)?;

    let runtime = tokio::runtime::Runtime::new()?;
    let mut backend = match runtime.block_on(OwnedBackend::start_cancelable_request(
        BackendConfig {
            executable: args[0].clone(),
            model: args[1].clone(),
            context: CONTEXT_TOKENS,
            loading_budget: LOADING_BUDGET,
            request_budget: REQUEST_BUDGET,
        },
        LaunchRequest {
            device,
            hardware: LaunchHardware::default(),
        },
        CancellationToken::new(),
    )) {
        Ok(backend) => backend,
        Err(error) => {
            report["status"] = json!("startup_failed");
            report["startup_error"] = json!(format!("{error:?}"));
            write_json(&args[3].join("start.json"), &report)?;
            return Err(format!("backend start failed: {error:?}").into());
        }
    };
    report["observed_hardware"] = backend.hardware_observation();
    report["resolved_launch_flags"] = backend.launch_report();
    report["status"] = json!("running");
    write_json(&args[3].join("start.json"), &report)?;

    let mut sequence = 0;
    for (arm, compact, sampled) in &arms {
        for case in cases {
            sequence += 1;
            let task = Task::from_id(case["task"].as_str().ok_or("task")?)?;
            let body = if *compact {
                &bodies
                    .iter()
                    .find(|(candidate, _)| *candidate == task)
                    .ok_or("body")?
                    .1
            } else {
                task.body()
            };
            let options = if let Some(body) = case["custom_body"].as_str() {
                Options::custom(body)?
            } else if let Some(body) = case["override_body"].as_str() {
                Options::override_instructions(task, body)?
            } else if *compact {
                Options::evaluation_candidate(task, body)?
            } else {
                Options::builtin(task)
            }
            .with_additional(case["additional"].as_str().unwrap_or(""));
            let identity = Identity {
                job: sequence,
                model: 1,
                config: 1,
            };
            let mut job = CorrectionJob::with_options(
                identity,
                full_correction(case["input"].as_str().ok_or("input")?, &[])
                    .map_err(|error| format!("case protection: {error:?}"))?,
                options,
            );
            let sampling = match *sampled {
                Some((temperature, top_k, top_p, min_p)) => Sampling {
                    temperature: Some(temperature),
                    top_k: Some(top_k),
                    top_p: Some(top_p),
                    min_p: Some(min_p),
                },
                None => Sampling::default(),
            };
            let started = Instant::now();
            backend.last_run = None;
            let result = runtime.block_on(backend.correct_cancelable_sampled(
                &mut job,
                identity,
                sampling,
                CancellationToken::new(),
                |_| true,
            ));
            let output = job.corrected();
            let record = json!({
                "case": case["id"],
                "arm": arm,
                "task": task.id(),
                "body_sha256": sha(job.instruction_body().as_bytes()),
                "instruction_route": if case["custom_body"].is_string() { "custom" }
                    else if case["override_body"].is_string() { "override" }
                    else if *compact { "evaluation" } else { "builtin" },
                "additional_instruction_sha256": job.additional_instruction().map(|text| sha(text.as_bytes())),
                "sampling": sampler_json(*sampled),
                "input": case["input"],
                "output": output,
                "output_sha256": output.map(|text| sha(text.as_bytes())),
                "admitted": result.is_ok(),
                "error": result.err().map(|error| format!("{error:?}")),
                "elapsed_ms": started.elapsed().as_millis(),
                "exact_expected": case.get("expected").map(|expected| output == expected.as_str()),
                "semantic_review": "pending human review",
                "engine": backend.last_run,
            });
            write_json(&args[3].join(format!("{sequence:03}.json")), &record)?;
            report["results"]
                .as_array_mut()
                .ok_or("results")?
                .push(record);
            // Keep a readable partial receipt if the process is interrupted.
            report["recorded"] = json!(sequence);
            report["updated_unix_ms"] = json!(unix_ms());
            write_json(&args[3].join("run.json"), &report)?;
            println!("{arm} {} recorded", case["id"]);
        }
    }
    backend.stop();
    report["status"] = json!("complete");
    report["finished_unix_ms"] = json!(unix_ms());
    report["recorded"] = json!(sequence);
    write_json(&args[3].join("run.json"), &report)?;
    println!("Development evidence: {}", Path::new(&args[3]).display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The development probe must remain independent of the sealed confirmation
    /// corpus. This compares inputs without printing held-out text.
    #[test]
    fn probe_inputs_stay_disjoint_from_sealed_confirmation() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let probe: Value = serde_json::from_slice(
            &std::fs::read(root.join("fixtures/small-model-probe-2026-10-20/cases.json"))
                .expect("probe fixture"),
        )
        .expect("probe JSON");
        let cases = probe["cases"].as_array().expect("probe cases");
        let confirmation = root.join("fixtures/eval-confirmation-2026-10-18/cases");
        for entry in std::fs::read_dir(&confirmation).expect("confirmation corpus") {
            let path = entry.expect("confirmation entry").path();
            if path.extension().and_then(|value| value.to_str()) != Some("txt") {
                continue;
            }
            let held_out = std::fs::read_to_string(&path).expect("confirmation case");
            let held_out = held_out.trim();
            for case in cases {
                let input = case["input"].as_str().expect("input").trim();
                assert!(
                    input != held_out && !held_out.contains(input) && !input.contains(held_out),
                    "probe case {} overlaps sealed confirmation {}",
                    case["id"],
                    path.file_name().unwrap_or_default().to_string_lossy()
                );
            }
        }
    }
}
