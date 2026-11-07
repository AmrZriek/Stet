//! Development matrix probe: every shipped built-in body against one model.
//!
//! Not part of the product and it selects no winner. It runs the same protection, message
//! composition, sampling default and admission path the app uses, so an admission failure
//! here is the owner-visible refusal, not a harness artifact. Every cell writes one record;
//! the run ends with a per-task summary of changed cells and refusals.
//!
//! Usage: prompt-matrix SERVER MODEL OUTPUT-DIR [auto|cpu|cuda]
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
const LOADING_BUDGET: Duration = Duration::from_secs(300);
const REQUEST_BUDGET: Duration = Duration::from_secs(180);

/// Which tasks must change this input, and which must return it unchanged. A cell outside
/// both lists is observed, never scored: these probes guide prompt tuning, they do not
/// replace a human reading the output.
struct Case {
    id: &'static str,
    input: &'static str,
    must_change: &'static [&'static str],
    must_keep: &'static [&'static str],
}

const CASES: &[Case] = &[
    Case {
        id: "typos",
        input: "I recieved teh package. It arived yesterday.",
        must_change: &["spelling", "full", "dictation"],
        must_keep: &[],
    },
    Case {
        id: "grammar",
        input: "They was walking to the stores and seen three cat.",
        must_change: &["full"],
        must_keep: &["spelling"],
    },
    Case {
        id: "dictation",
        input: "Um send twelve, no sorry, twenty boxes on Thursday. I mean Friday.",
        must_change: &["dictation", "full"],
        must_keep: &[],
    },
    Case {
        id: "notes",
        input: "- budget due friday\n- amr calls vendor\n- priya review",
        must_change: &["notes_prose", "notes_existing", "professional"],
        must_keep: &[],
    },
    Case {
        id: "protected",
        input: "Check `my_variable` at https://example.test/status with exit code 0.",
        must_change: &[],
        must_keep: &["spelling", "full"],
    },
    Case {
        id: "multiline",
        input: "  teh first paragraph has a typo and hte second line\nkeeps its break.\n\nA second paragraph with teh same problems stays.",
        must_change: &["spelling", "full"],
        must_keep: &[],
    },
    Case {
        id: "correct",
        input: "The package arrived yesterday afternoon.",
        must_change: &[],
        must_keep: &["spelling", "full"],
    },
];

fn sha(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn file_identity(path: &Path) -> Result<(u64, String), std::io::Error> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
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

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    if !(3..=4).contains(&args.len()) {
        return Err("usage: prompt-matrix SERVER MODEL OUTPUT-DIR [auto|cpu|cuda]".into());
    }
    let device = match args
        .get(3)
        .map(|value| value.to_string_lossy().into_owned())
    {
        None => BackendDevice::Auto,
        Some(value) => match value.as_str() {
            "auto" => BackendDevice::Auto,
            "cpu" => BackendDevice::Cpu,
            "cuda" => BackendDevice::Cuda,
            other => return Err(format!("unknown device {other}; use auto, cpu or cuda").into()),
        },
    };
    // Validate every case through the real protection entry point before launching a model.
    for case in CASES {
        full_correction(case.input, &[])
            .map_err(|error| format!("case {}: protection {error:?}", case.id))?;
        for task in case.must_change.iter().chain(case.must_keep) {
            Task::from_id(task)?;
        }
    }
    // A candidate directory lets prompt edits be measured through the same wrapper,
    // protection and admission path without rebuilding; unset means the shipped bodies.
    let candidates: Vec<(Task, String)> = match std::env::var("STET_PROMPT_DIR") {
        Ok(directory) => Task::ALL
            .iter()
            .map(|task| {
                let text = std::fs::read_to_string(format!("{directory}/{}.txt", task.id()))?;
                Ok::<_, Box<dyn std::error::Error>>((*task, text.trim().to_owned()))
            })
            .collect::<Result<_, _>>()?,
        Err(_) => Vec::new(),
    };
    let body_of = |task: Task| -> String {
        candidates
            .iter()
            .find(|(candidate, _)| *candidate == task)
            .map(|(_, text)| text.clone())
            .unwrap_or_else(|| task.body().to_owned())
    };
    std::fs::create_dir_all(&args[2])?;
    std::fs::write(args[2].join("source.rs"), include_str!("prompt-matrix.rs"))?;
    let mut report = json!({
        "schema": "prompt-matrix/1",
        "started_unix_ms": unix_ms(),
        "scope": "synthetic development probe; built-in bodies; one greedy sample per cell; no quality winner",
        "sampling": "engine default (frozen greedy request)",
        "runner": file_identity_json(&std::env::current_exe()?),
        "server": file_identity_json(&args[0]),
        "model": file_identity_json(&args[1]),
        "bodies": Task::ALL.iter().map(|task| {
            let body = body_of(*task);
            json!({
                "task": task.id(),
                "body_id": task.body_id(),
                "source": if candidates.is_empty() { "shipped" } else { "candidate-directory" },
                "sha256": sha(body.as_bytes()),
            })
        }).collect::<Vec<_>>(),
        "results": [],
    });
    let identity_error = report["server"]
        .get("error")
        .or_else(|| report["model"].get("error"))
        .cloned();
    if let Some(error) = identity_error {
        report["status"] = json!("input_error");
        report["startup_error"] = error.clone();
        write_json(&args[2].join("start.json"), &report)?;
        return Err(format!("artifact identity failed: {error}").into());
    }
    write_json(&args[2].join("start.json"), &report)?;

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
            write_json(&args[2].join("start.json"), &report)?;
            return Err(format!("backend start failed: {error:?}").into());
        }
    };
    report["resolved_launch_flags"] = backend.launch_report();
    report["observed_hardware"] = backend.hardware_observation();
    report["status"] = json!("running");
    write_json(&args[2].join("start.json"), &report)?;

    let mut summary: Vec<(String, usize, usize, usize, usize, usize)> = Task::ALL
        .iter()
        .map(|task| (task.id().to_owned(), 0, 0, 0, 0, 0))
        .collect();
    let mut sequence = 0;
    for task in Task::ALL {
        for case in CASES {
            sequence += 1;
            let identity = Identity {
                job: sequence,
                model: 1,
                config: 1,
            };
            let mut job = CorrectionJob::with_options(
                identity,
                full_correction(case.input, &[])
                    .map_err(|error| format!("case {}: protection {error:?}", case.id))?,
                if candidates.is_empty() {
                    Options::builtin(task)
                } else {
                    Options::override_instructions(task, &body_of(task))
                        .map_err(|error| format!("case {}: override {error:?}", case.id))?
                },
            );
            let started = Instant::now();
            let result = runtime.block_on(backend.correct_cancelable_sampled(
                &mut job,
                identity,
                Sampling::default(),
                CancellationToken::new(),
                |_| true,
            ));
            let output = job.corrected().map(str::to_owned);
            let changed = output.as_deref().is_some_and(|text| text != case.input);
            let expected = if case.must_change.contains(&task.id()) {
                "must_change"
            } else if case.must_keep.contains(&task.id()) {
                "must_keep"
            } else {
                "observe"
            };
            let verdict = match (expected, result.is_ok(), changed) {
                ("must_change", true, false) => "noop",
                ("must_change", true, true) => "changed",
                ("must_keep", true, false) => "kept",
                ("must_keep", true, true) => "changed",
                (_, false, _) => "refused",
                _ => "observed",
            };
            let row = summary
                .iter_mut()
                .find(|row| row.0 == task.id())
                .expect("summary follows Task::ALL");
            match verdict {
                "changed" => row.1 += 1,
                "kept" => row.2 += 1,
                "noop" => row.3 += 1,
                "refused" => row.4 += 1,
                _ => row.5 += 1,
            }
            write_json(
                &args[2].join(format!("{sequence:03}.json")),
                &json!({
                    "case": case.id,
                    "task": task.id(),
                    "body_id": task.body_id(),
                    "expected": expected,
                    "verdict": verdict,
                    "input": case.input,
                    "output": output,
                    "admitted": result.is_ok(),
                    "error": result.err().map(|error| format!("{error:?}")),
                    "elapsed_ms": started.elapsed().as_millis(),
                    "engine": backend.last_run,
                }),
            )?;
            println!(
                "{sequence:03} {} / {}: {verdict} ({} ms)",
                task.id(),
                case.id,
                started.elapsed().as_millis()
            );
        }
    }
    let mut lines = vec!["# Prompt matrix summary".to_owned(), String::new()];
    lines.push(
        "| Task | changed | kept | no-op where a change was due | refused | observed |".to_owned(),
    );
    lines.push("| --- | --- | --- | --- | --- | --- |".to_owned());
    for (task, changed, kept, noop, refused, observed) in &summary {
        lines.push(format!(
            "| {task} | {changed} | {kept} | {noop} | {refused} | {observed} |"
        ));
    }
    let text = lines.join("\n");
    std::fs::write(args[2].join("summary.md"), format!("{text}\n"))?;
    println!("\n{text}");
    Ok(())
}
