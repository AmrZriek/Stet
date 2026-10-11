//! The §8 CLI: subcommands, global overrides, and the `--live` gate.
//!
//! Any subcommand that creates windows, sends input, or mutates the real
//! clipboard requires the explicit `--live` acknowledgement flag and
//! otherwise exits with a clear refusal message. Read-only commands
//! (`scenarios list`, `clip-dump`, `uia-ping`) and the `clip-materialize`
//! helper entry run without it. CLI argument parsing is unit-tested without
//! side effects; wire JSON uses serde_json.

use std::path::PathBuf;

use crate::clip::{FormatBlob, Snapshot};
use crate::report::Verdict;
use crate::scenario::{self, RunOptions};

pub const USAGE: &str = "\
stet-p0-native — package-2 disposable native probe (P2-SCOPE §8)

usage:
  stet-p0-native [globals] <subcommand> [subcommand-args] [globals]

globals (may appear before or after the subcommand; last one wins):
  --sidecar <path>       override for stet-p0-native-uia.exe
                         (default: sibling of this executable)
  --target <path>        override for stet-p0-native-target.exe
                         (default: sibling of this executable)
  --evidence-dir <dir>   evidence root (default: evidence)
  --timeout-ms <n>       per-request budget in ms (default: 1000)
  --live                 acknowledgement: allow creating windows, sending
                         input, or mutating the real clipboard
  --test-keys-held       labelled test mode for the A10 keys-held row: the
                         arm synthesizes the held-key observation (no real
                         physical key press); every evidence line for the
                         run marks it as test mode
  -h, --help             print this usage

subcommands:
  scenarios list                 list the automatable rows A1-A23
  scenarios run <name|id>        run one row (live work needs --live;
                                 without it, writes unverified artifacts)
  scenarios run-all              run every row
  clip-seed --mode <mode>        seed the clipboard (--live);
                                 modes: supported-set, private-unsupported,
                                 delayed-provider, oversize
  clip-dump [--out <file>]       snapshot metadata as JSON (read-only)
  clip-publish --text <text>     publish text with privacy markers (--live)
  clip-restore --snapshot <file> restore a dumped snapshot (--live;
                                 newer copies always win)
  clip-materialize               helper-process entry (framed stdio)
  target-launch --scenario <name> [--title <t>]
                                 launch the fake target with inherited
                                 stdio until it exits (--live)
  uia-ping [--slow <ms>] [--hang] ping the sidecar (readiness budget 250 ms)
  listen [--max-activations <n>] [--seconds <n>]
                                 hotkey listener (F9/Shift+F9/F10) on the live
                                 desktop; registers global hotkeys and sends
                                 input (--live)
  regress [--isolated-clipboard] [--case <name>]
                                 non-clipboard broker/protocol checks plus a
                                 bounded real interactive hotkey pump by default;
                                 --case pump_queued_busy_cancel selects that pump;
                                 --isolated-clipboard runs only fresh private
                                 clipboard cases (--case <name> selects one);
                                 no SendInput or interactive clipboard access
";

/// Global options shared by every subcommand.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Globals {
    pub sidecar: Option<PathBuf>,
    pub target: Option<PathBuf>,
    pub evidence_dir: PathBuf,
    pub timeout_ms: u64,
    pub live: bool,
    /// A10 test mode: the keys-held arm synthesizes its observation.
    pub test_keys_held: bool,
}

impl Default for Globals {
    fn default() -> Globals {
        Globals {
            sidecar: None,
            target: None,
            evidence_dir: PathBuf::from("evidence"),
            timeout_ms: 1000,
            live: false,
            test_keys_held: false,
        }
    }
}

/// One parsed subcommand.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Help,
    ScenariosList,
    ScenariosRun {
        name: String,
    },
    ScenariosRunAll,
    ClipSeed {
        mode: String,
    },
    ClipDump {
        out: Option<PathBuf>,
    },
    ClipPublish {
        text: String,
    },
    ClipRestore {
        snapshot: PathBuf,
    },
    ClipMaterialize,
    TargetLaunch {
        scenario: String,
        title: Option<String>,
    },
    UiaPing {
        slow: Option<u64>,
        hang: bool,
    },
    Listen {
        max_activations: Option<u64>,
        seconds: Option<u64>,
    },
    Regress {
        isolated_clipboard: bool,
        case: Option<String>,
        worker: bool,
    },
}

/// A fully parsed invocation (argv without the program name).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invocation {
    pub globals: Globals,
    pub command: Command,
}

impl Command {
    /// True when the subcommand creates windows, sends input, or mutates
    /// the real clipboard: it refuses without `--live`.
    pub fn needs_live(&self) -> bool {
        match self {
            Command::ClipSeed { .. }
            | Command::ClipPublish { .. }
            | Command::ClipRestore { .. }
            | Command::TargetLaunch { .. }
            | Command::Listen { .. } => true,
            Command::Help
            | Command::ScenariosList
            | Command::ScenariosRun { .. }
            | Command::ScenariosRunAll
            | Command::ClipDump { .. }
            | Command::ClipMaterialize
            | Command::UiaPing { .. }
            | Command::Regress { .. } => false,
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            Command::Help => "help",
            Command::ScenariosList => "scenarios list",
            Command::ScenariosRun { .. } => "scenarios run",
            Command::ScenariosRunAll => "scenarios run-all",
            Command::ClipSeed { .. } => "clip-seed",
            Command::ClipDump { .. } => "clip-dump",
            Command::ClipPublish { .. } => "clip-publish",
            Command::ClipRestore { .. } => "clip-restore",
            Command::ClipMaterialize => "clip-materialize",
            Command::TargetLaunch { .. } => "target-launch",
            Command::UiaPing { .. } => "uia-ping",
            Command::Listen { .. } => "listen",
            Command::Regress { .. } => "regress",
        }
    }
}

/// Strict parse of argv (without argv[0]). No side effects.
pub fn parse(args: &[String]) -> Result<Invocation, String> {
    let mut globals = Globals::default();
    let mut sub_tokens: Vec<String> = Vec::new();
    let mut index = 0;

    while index < args.len() {
        match args[index].as_str() {
            "-h" | "--help" => {
                return Ok(Invocation {
                    globals,
                    command: Command::Help,
                });
            }
            "--live" => {
                globals.live = true;
                index += 1;
            }
            "--test-keys-held" => {
                globals.test_keys_held = true;
                index += 1;
            }
            "--sidecar" => {
                index += 1;
                globals.sidecar = Some(PathBuf::from(take_value(args, &mut index, "--sidecar")?));
            }
            "--target" => {
                index += 1;
                globals.target = Some(PathBuf::from(take_value(args, &mut index, "--target")?));
            }
            "--evidence-dir" => {
                index += 1;
                globals.evidence_dir =
                    PathBuf::from(take_value(args, &mut index, "--evidence-dir")?);
            }
            "--timeout-ms" => {
                index += 1;
                let raw = take_value(args, &mut index, "--timeout-ms")?;
                globals.timeout_ms = raw
                    .parse::<u64>()
                    .map_err(|_| format!("--timeout-ms is not a non-negative integer: `{raw}`"))?;
            }
            _ => {
                sub_tokens.push(args[index].clone());
                index += 1;
            }
        }
    }

    let (head, tail) = sub_tokens
        .split_first()
        .ok_or_else(|| "no subcommand given; see --help".to_string())?;

    let command = match head.as_str() {
        "scenarios" => parse_scenarios(tail)?,
        "clip-seed" => {
            validate_no_unexpected_flags(tail, &["--mode"])?;
            Command::ClipSeed {
                mode: flag_value(tail, "--mode")?.to_string(),
            }
        }
        "clip-dump" => {
            validate_no_unexpected_flags(tail, &["--out"])?;
            Command::ClipDump {
                out: optional_flag(tail, "--out")?.map(PathBuf::from),
            }
        }
        "clip-publish" => {
            validate_no_unexpected_flags(tail, &["--text"])?;
            Command::ClipPublish {
                text: flag_value(tail, "--text")?.to_string(),
            }
        }
        "clip-restore" => {
            validate_no_unexpected_flags(tail, &["--snapshot"])?;
            Command::ClipRestore {
                snapshot: PathBuf::from(flag_value(tail, "--snapshot")?),
            }
        }
        "clip-materialize" => {
            reject_flags(tail, "clip-materialize")?;
            Command::ClipMaterialize
        }
        "target-launch" => {
            validate_no_unexpected_flags(tail, &["--scenario", "--title"])?;
            Command::TargetLaunch {
                scenario: flag_value(tail, "--scenario")?.to_string(),
                title: optional_flag(tail, "--title")?.map(str::to_string),
            }
        }
        "uia-ping" => {
            validate_no_unexpected_flags(tail, &["--slow", "--hang"])?;
            Command::UiaPing {
                slow: optional_flag(tail, "--slow")?
                    .map(|raw| {
                        raw.parse::<u64>()
                            .map_err(|_| format!("--slow is not a non-negative integer: `{raw}`"))
                    })
                    .transpose()?,
                hang: tail.iter().any(|arg| arg == "--hang"),
            }
        }
        "listen" => {
            validate_no_unexpected_flags(tail, &["--max-activations", "--seconds"])?;
            Command::Listen {
                max_activations: optional_flag(tail, "--max-activations")?
                    .map(|raw| {
                        raw.parse::<u64>().map_err(|_| {
                            format!("--max-activations is not a non-negative integer: `{raw}`")
                        })
                    })
                    .transpose()?,
                seconds: optional_flag(tail, "--seconds")?
                    .map(|raw| {
                        raw.parse::<u64>().map_err(|_| {
                            format!("--seconds is not a non-negative integer: `{raw}`")
                        })
                    })
                    .transpose()?,
            }
        }
        "regress" => {
            validate_no_unexpected_flags(tail, &["--isolated-clipboard", "--case", "--worker"])?;
            Command::Regress {
                isolated_clipboard: tail.iter().any(|arg| arg == "--isolated-clipboard"),
                case: optional_flag(tail, "--case")?.map(ToString::to_string),
                worker: tail.iter().any(|arg| arg == "--worker"),
            }
        }
        other => return Err(format!("unknown subcommand `{other}`; see --help")),
    };
    Ok(Invocation { globals, command })
}

fn validate_no_unexpected_flags(args: &[String], allowed_flags: &[&str]) -> Result<(), String> {
    for arg in args {
        if arg.starts_with('-') && !allowed_flags.contains(&arg.as_str()) {
            return Err(format!("unknown flag `{arg}`; see --help"));
        }
    }
    Ok(())
}

fn take_value(args: &[String], index: &mut usize, flag: &str) -> Result<String, String> {
    args.get(*index)
        .cloned()
        .ok_or_else(|| format!("{flag} needs a value; see --help"))
        .inspect(|_| *index += 1)
}

fn flag_value<'a>(args: &'a [String], flag: &str) -> Result<&'a str, String> {
    for (i, arg) in args.iter().enumerate() {
        if arg == flag {
            if let Some(val) = args.get(i + 1).filter(|v| !v.starts_with('-')) {
                return Ok(val.as_str());
            }
            return Err(format!("{flag} needs a value; see --help"));
        }
    }
    Err(format!("{flag} is required; see --help"))
}

fn optional_flag<'a>(args: &'a [String], flag: &str) -> Result<Option<&'a str>, String> {
    for (i, arg) in args.iter().enumerate() {
        if arg == flag {
            if let Some(val) = args.get(i + 1).filter(|v| !v.starts_with('-')) {
                return Ok(Some(val.as_str()));
            }
            return Err(format!("{flag} needs a value; see --help"));
        }
    }
    Ok(None)
}

fn reject_flags(args: &[String], command: &str) -> Result<(), String> {
    if let Some(flag) = args.iter().find(|arg| arg.starts_with('-')) {
        return Err(format!(
            "{command} takes no flags (got `{flag}`); see --help"
        ));
    }
    if !args.is_empty() {
        return Err(format!("{command} takes no arguments; see --help"));
    }
    Ok(())
}

fn parse_scenarios(args: &[String]) -> Result<Command, String> {
    if let Some(flag) = args.iter().find(|arg| arg.starts_with('-')) {
        return Err(format!("unknown flag `{flag}`; see --help"));
    }
    match args.first().map(String::as_str) {
        Some("list") => {
            if args.len() != 1 {
                return Err("scenarios list takes no arguments; see --help".to_string());
            }
            Ok(Command::ScenariosList)
        }
        Some("run") => match args.get(1) {
            Some(name) if args.len() == 2 => Ok(Command::ScenariosRun { name: name.clone() }),
            Some(_) => Err("scenarios run takes exactly one name; see --help".to_string()),
            None => Err("scenarios run needs a scenario name or id; see --help".to_string()),
        },
        Some("run-all") => {
            if args.len() != 1 {
                return Err("scenarios run-all takes no arguments; see --help".to_string());
            }
            Ok(Command::ScenariosRunAll)
        }
        Some(other) => Err(format!("unknown scenarios verb `{other}`; see --help")),
        None => Err("scenarios needs a verb (list|run|run-all); see --help".to_string()),
    }
}

/// Refusal printed when a mutating subcommand runs without `--live`.
pub fn live_refusal(command: &Command) -> String {
    format!(
        "refused(not_live): `{}` creates windows, sends input, or mutates the real clipboard; \
         rerun with --live",
        command.name()
    )
}

fn run_options(globals: &Globals) -> RunOptions {
    RunOptions {
        sidecar_exe: globals.sidecar.clone(),
        target_exe: globals.target.clone(),
        evidence_dir: globals.evidence_dir.clone(),
        timeout_ms: globals.timeout_ms,
        live: globals.live,
        test_keys_held: globals.test_keys_held,
        stamp_secs: crate::report::stamp_secs(),
    }
}

/// Execute a parsed invocation. Returns the process exit code.
pub fn run(invocation: &Invocation) -> i32 {
    match run_command(invocation) {
        Ok(()) => 0,
        Err(failure) => {
            eprintln!("stet-p0-native: {failure}");
            failure.exit_code()
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Failure {
    message: String,
    exit_code: i32,
}

impl Failure {
    fn runtime(message: impl Into<String>) -> Failure {
        Failure {
            message: message.into(),
            exit_code: 1,
        }
    }

    fn exit_code(&self) -> i32 {
        self.exit_code
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

fn run_command(invocation: &Invocation) -> Result<(), Failure> {
    let command = &invocation.command;
    if command.needs_live() && !invocation.globals.live {
        return Err(Failure::runtime(live_refusal(command)));
    }
    match command {
        Command::Help => {
            print!("{USAGE}");
            Ok(())
        }
        Command::ScenariosList => {
            for spec in scenario::SCENARIOS {
                println!("{}  {}  expected {}", spec.id, spec.name, spec.expected);
            }
            Ok(())
        }
        Command::ScenariosRun { name } => {
            let spec = scenario::lookup(name)
                .ok_or_else(|| Failure::runtime(format!("unknown scenario `{name}`")))?;
            let summary = scenario::run_scenario(spec, &run_options(&invocation.globals));
            println!(
                "{}: expected {} observed {} verdict {}",
                spec.id,
                summary.expected,
                summary.observed,
                summary.verdict.code()
            );
            if summary.verdict == Verdict::Pass {
                Ok(())
            } else {
                Err(Failure::runtime(format!(
                    "scenario {} did not pass ({})",
                    spec.id,
                    summary.verdict.code()
                )))
            }
        }
        Command::ScenariosRunAll => {
            let mut options = run_options(&invocation.globals);
            // The suite runs every row in the mode its spec row defines. A10's is
            // a test mode, because a physically held key cannot be synthesised
            // honestly; the evidence it writes is labelled TEST MODE, and a
            // single-row run without `--test-keys-held` stays unverified instead.
            options.test_keys_held = true;
            println!("A10 runs in its documented test mode; its evidence is labelled TEST MODE");
            let mut failed = 0u32;
            for spec in scenario::SCENARIOS {
                let summary = scenario::run_scenario(spec, &options);
                println!(
                    "{} {}: expected {} observed {} verdict {}",
                    spec.id,
                    spec.name,
                    summary.expected,
                    summary.observed,
                    summary.verdict.code()
                );
                if summary.verdict != Verdict::Pass {
                    failed += 1;
                }
            }
            if failed == 0 {
                Ok(())
            } else {
                Err(Failure::runtime(format!(
                    "{failed} scenario(s) did not pass"
                )))
            }
        }
        Command::ClipSeed { mode } => {
            let seed = crate::clip::SeedMode::parse(mode).ok_or_else(|| {
                Failure::runtime(format!(
                    "unknown seed mode `{mode}` (supported-set|private-unsupported|delayed-provider|oversize)"
                ))
            })?;
            let seq =
                crate::clip::live_seed(seed).map_err(|err| Failure::runtime(err.describe()))?;
            println!("seeded {} seq={seq}", seed.name());
            Ok(())
        }
        Command::ClipDump { out } => {
            let snapshot =
                crate::clip::live_snapshot().map_err(|err| Failure::runtime(err.describe()))?;
            let line = dump_line(&snapshot);
            match out {
                Some(path) => std::fs::write(path, line + "\n")
                    .map_err(|err| Failure::runtime(format!("writing dump failed: {err}")))?,
                None => println!("{line}"),
            }
            Ok(())
        }
        Command::ClipPublish { text } => {
            let publication = crate::clip::live_publish_text(text)
                .map_err(|err| Failure::runtime(err.describe()))?;
            println!("published seq={}", publication.sequence());
            Ok(())
        }
        Command::ClipRestore { snapshot } => {
            let raw = std::fs::read_to_string(snapshot)
                .map_err(|err| Failure::runtime(format!("reading snapshot failed: {err}")))?;
            let parsed = crate::json::parse(raw.trim_end())
                .map_err(|err| Failure::runtime(format!("snapshot is not valid JSON: {err}")))?;
            let snap = std::sync::Arc::new(
                load_snapshot(&parsed)
                    .map_err(|detail| Failure::runtime(format!("snapshot invalid: {detail}")))?,
            );
            match crate::clip::live_restore_capture(&snap) {
                Ok(crate::clip::RestoreDecision::Restore) => {
                    println!("restored seq={}", snap.seq);
                    Ok(())
                }
                Ok(crate::clip::RestoreDecision::SkipNewerCopy) => {
                    println!("restore_skipped(newer_copy)");
                    Ok(())
                }
                Ok(crate::clip::RestoreDecision::DeferUnobserved) => {
                    println!("restore_deferred");
                    Ok(())
                }
                Err(err) => Err(Failure::runtime(err.describe())),
            }
        }
        Command::ClipMaterialize => {
            std::process::exit(crate::clip_materialize::helper_entry());
        }
        Command::TargetLaunch { scenario, title } => {
            let exe = scenario::sibling_exe(
                invocation.globals.target.as_deref(),
                "stet-p0-native-target",
            )
            .map_err(Failure::runtime)?;
            let mut cmd = std::process::Command::new(&exe);
            cmd.arg("--scenario").arg(scenario);
            if let Some(title) = title {
                cmd.arg("--title").arg(title);
            }
            println!("launching {} --scenario {scenario}", exe.display());
            let mut child = cmd
                .stdin(std::process::Stdio::inherit())
                .stdout(std::process::Stdio::inherit())
                .stderr(std::process::Stdio::inherit())
                .spawn()
                .map_err(|err| Failure::runtime(format!("spawning target failed: {err}")))?;
            let status = child
                .wait()
                .map_err(|err| Failure::runtime(format!("waiting for target failed: {err}")))?;
            if status.success() {
                Ok(())
            } else {
                Err(Failure::runtime(format!("target exited with {status}")))
            }
        }
        Command::UiaPing { slow, hang } => {
            let exe =
                scenario::sibling_exe(invocation.globals.sidecar.as_deref(), "stet-p0-native-uia")
                    .map_err(Failure::runtime)?;
            let mut extra = Vec::new();
            if let Some(ms) = slow {
                extra.push("--slow".to_string());
                extra.push(ms.to_string());
            }
            if *hang {
                extra.push("--hang".to_string());
            }
            let mut client =
                scenario::start_sidecar(&exe, &extra, crate::sidecar::FIRST_RESPONSE_BUDGET_MS)
                    .map_err(Failure::runtime)?;
            let deadline = crate::sidecar::Deadline::after(std::time::Duration::from_millis(
                invocation.globals.timeout_ms,
            ));
            match client.call_simple("ping", deadline) {
                Ok(_) => {
                    println!("pong restarts={}", client.restarts_used());
                    Ok(())
                }
                Err(err) => Err(Failure::runtime(err.describe())),
            }
        }
        Command::Listen {
            max_activations,
            seconds,
        } => {
            let code = crate::listen::listen_entry(
                invocation.globals.sidecar.clone(),
                invocation.globals.evidence_dir.clone(),
                invocation.globals.timeout_ms,
                crate::listen::ListenLimits {
                    max_activations: *max_activations,
                    seconds: *seconds,
                },
            );
            if code == 0 {
                Ok(())
            } else {
                Err(Failure {
                    message: "listen exited abnormally".to_string(),
                    exit_code: code,
                })
            }
        }
        Command::Regress {
            isolated_clipboard,
            case,
            worker,
        } => crate::regression::run_regress(*isolated_clipboard, case.as_deref(), *worker)
            .map_err(Failure::runtime),
    }
}

/// Serialize a snapshot including `bytes_hex` so `clip-restore` can replay
/// the exact bytes.
fn dump_line(snapshot: &Snapshot) -> String {
    crate::json::Json::object(vec![
        ("seq", crate::json::Json::Int(snapshot.seq as i64)),
        ("empty", crate::json::Json::Bool(snapshot.empty)),
        (
            "formats",
            crate::json::Json::Array(
                snapshot
                    .blobs
                    .iter()
                    .map(|blob| {
                        crate::json::Json::object(vec![
                            ("name", crate::json::Json::string(&blob.name)),
                            ("id", crate::json::Json::Int(blob.format as i64)),
                            (
                                "size",
                                crate::json::Json::Int(
                                    blob.bytes.len().min(i64::MAX as usize) as i64
                                ),
                            ),
                            ("sha256", crate::json::Json::string(blob.sha256_hex())),
                            ("head_hex", crate::json::Json::string(blob.head_hex())),
                            ("bytes_hex", crate::json::Json::string(hex_of(&blob.bytes))),
                        ])
                    })
                    .collect(),
            ),
        ),
        // Seen and skipped, so a restore knows what the clipboard held without
        // being able to put that representation back itself.
        (
            "synthesised_skipped",
            crate::json::Json::Array(
                snapshot
                    .synthesised
                    .iter()
                    .map(|(format, name)| {
                        crate::json::Json::object(vec![
                            ("name", crate::json::Json::string(name)),
                            ("id", crate::json::Json::Int(*format as i64)),
                            (
                                "reason",
                                crate::json::Json::string(
                                    "synthesised from a captured representation",
                                ),
                            ),
                        ])
                    })
                    .collect(),
            ),
        ),
    ])
    .to_line()
}

fn hex_of(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(HEX[usize::from(byte >> 4)] as char);
        out.push(HEX[usize::from(byte & 0x0F)] as char);
    }
    out
}

fn unhex(raw: &str) -> Result<Vec<u8>, String> {
    if !raw.len().is_multiple_of(2) {
        return Err("bytes_hex has odd length".to_string());
    }
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    let mut i = 0;
    while i < bytes.len() {
        let pair = std::str::from_utf8(&bytes[i..i + 2])
            .map_err(|_| "bytes_hex is not ASCII".to_string())?;
        out.push(u8::from_str_radix(pair, 16).map_err(|_| "bytes_hex is not hex".to_string())?);
        i += 2;
    }
    Ok(out)
}

/// Strict parse of a `clip-dump` snapshot, validating digests and sizes so
/// a hand-edited file can never restore guessed bytes.
fn load_snapshot(value: &crate::json::Json) -> Result<Snapshot, String> {
    let seq = value.require_u64("seq").map_err(|err| err.to_string())? as u32;
    let empty = value
        .get("empty")
        .and_then(|v| v.as_bool())
        .ok_or_else(|| "field `empty` is not a bool".to_string())?;
    let formats = match value.get("formats") {
        None | Some(crate::json::Json::Null) => Vec::new(),
        Some(crate::json::Json::Array(items)) => items
            .iter()
            .map(|item| {
                let name = item.require_str("name")?.to_string();
                let format = item.require_u64("id")? as u32;
                let size = item.require_u64("size")? as usize;
                let sha256 = item.require_str("sha256")?.to_string();
                let bytes = unhex(item.require_str("bytes_hex")?)?;
                if bytes.len() != size {
                    return Err(format!("format {name}: size field disagrees with bytes"));
                }
                let blob = FormatBlob {
                    format,
                    name,
                    bytes,
                };
                if blob.sha256_hex() != sha256 {
                    return Err(format!("format {}: sha256 mismatch", blob.name));
                }
                Ok(blob)
            })
            .collect::<Result<Vec<FormatBlob>, String>>()?,
        Some(_) => return Err("field `formats` is not an array".to_string()),
    };
    // A synthesised representation is part of what the clipboard held, so it
    // survives a dump/restore round-trip; its absence in an older file is fine.
    let synthesised = match value.get("synthesised_skipped") {
        None | Some(crate::json::Json::Null) => Vec::new(),
        Some(crate::json::Json::Array(items)) => items
            .iter()
            .map(|item| {
                let name = item.require_str("name")?.to_string();
                let id = item.require_u64("id")? as u32;
                Ok((id, name))
            })
            .collect::<Result<Vec<(u32, String)>, String>>()?,
        Some(_) => return Err("field `synthesised_skipped` is not an array".to_string()),
    };
    Ok(Snapshot {
        seq,
        blobs: formats,
        synthesised,
        empty,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| word.to_string()).collect()
    }

    #[test]
    fn parses_globals_and_list() {
        let invocation = parse(&argv(&[
            "--evidence-dir",
            "out",
            "--timeout-ms",
            "250",
            "scenarios",
            "list",
        ]))
        .expect("parses");
        assert_eq!(invocation.globals.evidence_dir, PathBuf::from("out"));
        assert_eq!(invocation.globals.timeout_ms, 250);
        assert_eq!(invocation.command, Command::ScenariosList);
    }

    #[test]
    fn overrides_and_live_flag() {
        let invocation = parse(&argv(&[
            "--sidecar",
            "s.exe",
            "--target",
            "t.exe",
            "--live",
            "clip-seed",
            "--mode",
            "oversize",
        ]))
        .expect("parses");
        assert!(invocation.globals.live);
        assert_eq!(invocation.globals.sidecar, Some(PathBuf::from("s.exe")));
        assert_eq!(
            invocation.command,
            Command::ClipSeed {
                mode: "oversize".to_string()
            }
        );
    }

    #[test]
    fn mutating_commands_need_live() {
        let mutating = [
            Command::ClipSeed {
                mode: "x".to_string(),
            },
            Command::ClipPublish {
                text: "x".to_string(),
            },
            Command::ClipRestore {
                snapshot: PathBuf::from("s"),
            },
            Command::TargetLaunch {
                scenario: "plain".to_string(),
                title: None,
            },
        ];
        for command in mutating {
            assert!(command.needs_live(), "{}", command.name());
            assert!(live_refusal(&command).contains("--live"));
        }
        assert!(!Command::ScenariosList.needs_live());
        assert!(!Command::ClipDump { out: None }.needs_live());
    }

    #[test]
    fn gate_refuses_without_side_effects() {
        // No clipboard/window/process is touched: the gate fires first.
        let invocation = Invocation {
            globals: Globals::default(),
            command: Command::ClipSeed {
                mode: "supported-set".to_string(),
            },
        };
        assert_eq!(run(&invocation), 1);
    }

    #[test]
    fn rejects_unknown_words() {
        assert!(parse(&argv(&[])).is_err());
        assert!(parse(&argv(&["nope"])).is_err());
        assert!(parse(&argv(&["scenarios", "bogus"])).is_err());
        assert!(parse(&argv(&["clip-seed"])).is_err());
        assert!(parse(&argv(&["--bogus", "scenarios", "list"])).is_err());
        assert!(parse(&argv(&["--timeout-ms", "abc", "scenarios", "list"])).is_err());
    }

    #[test]
    fn usage_lists_every_subcommand() {
        for word in [
            "scenarios",
            "clip-seed",
            "clip-dump",
            "clip-publish",
            "clip-restore",
            "clip-materialize",
            "target-launch",
            "uia-ping",
            "--live",
            "--sidecar",
            "--target",
            "--evidence-dir",
            "--timeout-ms",
        ] {
            assert!(USAGE.contains(word), "usage missing {word}");
        }
    }

    #[test]
    fn snapshot_dump_round_trip_validates_digests() {
        let snapshot = Snapshot {
            seq: 9,
            blobs: vec![FormatBlob {
                format: 13,
                name: "CF_UNICODETEXT".to_string(),
                bytes: b"hi".to_vec(),
            }],
            synthesised: vec![(2, "CF_BITMAP".to_string())],
            empty: false,
        };
        let line = dump_line(&snapshot);
        let value = crate::json::parse(&line).expect("valid json");
        assert_eq!(load_snapshot(&value).expect("round trip"), snapshot);
        let tampered = line.replacen("\"size\":2", "\"size\":3", 1);
        let value = crate::json::parse(&tampered).expect("valid json");
        assert!(load_snapshot(&value).is_err());
    }

    #[test]
    fn globals_after_subcommand_scenarios_run_all() {
        let invocation = parse(&argv(&[
            "scenarios",
            "run-all",
            "--live",
            "--evidence-dir",
            "evidence",
        ]))
        .expect("parses");
        assert!(invocation.globals.live);
        assert_eq!(invocation.globals.evidence_dir, PathBuf::from("evidence"));
        assert_eq!(invocation.command, Command::ScenariosRunAll);
    }

    #[test]
    fn globals_after_subcommand_scenarios_run_a1() {
        let invocation = parse(&argv(&[
            "scenarios",
            "run",
            "A1",
            "--live",
            "--timeout-ms",
            "1500",
        ]))
        .expect("parses");
        assert!(invocation.globals.live);
        assert_eq!(invocation.globals.timeout_ms, 1500);
        assert_eq!(
            invocation.command,
            Command::ScenariosRun {
                name: "A1".to_string()
            }
        );
    }

    #[test]
    fn globals_and_subcommand_flags_listen() {
        let invocation = parse(&argv(&[
            "listen",
            "--live",
            "--evidence-dir",
            "evidence",
            "--max-activations",
            "3",
        ]))
        .expect("parses");
        assert!(invocation.globals.live);
        assert_eq!(invocation.globals.evidence_dir, PathBuf::from("evidence"));
        assert_eq!(
            invocation.command,
            Command::Listen {
                max_activations: Some(3),
                seconds: None,
            }
        );
    }

    #[test]
    fn globals_before_subcommand_still_work() {
        let invocation = parse(&argv(&[
            "--live",
            "--evidence-dir",
            "evidence",
            "scenarios",
            "run-all",
        ]))
        .expect("parses");
        assert!(invocation.globals.live);
        assert_eq!(invocation.globals.evidence_dir, PathBuf::from("evidence"));
        assert_eq!(invocation.command, Command::ScenariosRunAll);
    }

    #[test]
    fn unknown_flag_after_subcommand_rejected() {
        let err1 = parse(&argv(&["scenarios", "run-all", "--bogus"])).unwrap_err();
        assert!(err1.contains("unknown flag `--bogus`"));

        let err2 = parse(&argv(&["scenarios", "run", "A1", "--unknown-flag"])).unwrap_err();
        assert!(err2.contains("unknown flag `--unknown-flag`"));

        let err3 = parse(&argv(&["listen", "--what-is-this"])).unwrap_err();
        assert!(err3.contains("unknown flag `--what-is-this`"));
    }

    #[test]
    fn subcommand_option_not_consumed_as_global() {
        let invocation =
            parse(&argv(&["clip-seed", "--mode", "oversize", "--live"])).expect("parses correctly");
        assert!(invocation.globals.live);
        assert_eq!(
            invocation.command,
            Command::ClipSeed {
                mode: "oversize".to_string()
            }
        );
    }

    #[test]
    fn repeated_global_last_wins_and_repeated_live_ok() {
        let invocation = parse(&argv(&[
            "--timeout-ms",
            "1000",
            "scenarios",
            "run-all",
            "--live",
            "--timeout-ms",
            "2500",
            "--live",
        ]))
        .expect("parses");
        assert!(invocation.globals.live);
        assert_eq!(invocation.globals.timeout_ms, 2500);
        assert_eq!(invocation.command, Command::ScenariosRunAll);
    }

    #[test]
    fn test_keys_held_flag_parses_as_global() {
        let invocation = parse(&argv(&[
            "scenarios",
            "run",
            "A10",
            "--live",
            "--test-keys-held",
            "--timeout-ms",
            "1500",
        ]))
        .expect("parses");
        assert!(invocation.globals.live);
        assert!(invocation.globals.test_keys_held);
        assert_eq!(invocation.globals.timeout_ms, 1500);
        assert_eq!(
            invocation.command,
            Command::ScenariosRun {
                name: "A10".to_string()
            }
        );
    }

    #[test]
    fn scenarios_positional_checks_remain_strict() {
        assert!(parse(&argv(&["scenarios", "run-all", "extra"])).is_err());
        assert!(parse(&argv(&["scenarios", "list", "extra"])).is_err());
        assert!(parse(&argv(&["scenarios", "run", "A1", "extra"])).is_err());
        assert!(parse(&argv(&["scenarios", "run"])).is_err());
    }

    #[test]
    fn regress_command_parses_flags() {
        let invocation = parse(&argv(&["regress"])).expect("parses basic regress");
        assert_eq!(
            invocation.command,
            Command::Regress {
                isolated_clipboard: false,
                case: None,
                worker: false,
            }
        );
        assert!(!invocation.command.needs_live());

        let iso = parse(&argv(&[
            "regress",
            "--isolated-clipboard",
            "--case",
            "empty_rich_roundtrip",
        ]))
        .expect("parses isolated regress");
        assert_eq!(
            iso.command,
            Command::Regress {
                isolated_clipboard: true,
                case: Some("empty_rich_roundtrip".to_string()),
                worker: false,
            }
        );
    }
}
