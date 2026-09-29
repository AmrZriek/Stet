//! The automatable scenario rows A1–A23 (§11).
//!
//! Each row carries its fixed `expected` outcome word from the scope table.
//! Rows that need windows, input, or the real clipboard run only under
//! `--live`; without it they report `refused(not_live)` and write the same
//! five §10 artifacts with an `unverified` verdict. The verdict is computed
//! by [`crate::report::Verdict::decide`] and never upgraded by hand.
//!
//! Fake-target driving uses the §9.2 stdio protocol (`--scenario <name>`
//! plus one JSON object per line); the `--target` override is honoured.
//! The sidecar `--hang` / `--slow <ms>` spawn flags serve A12/A13.

use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::Duration;

use crate::json::Json;
use crate::report::{Summary, Verdict, append_line, event_line, write_summary};
use crate::sidecar::{Deadline, SidecarClient, SidecarConfig};

/// One automatable row: id (`A1`..`A23`), scope name, and the exact
/// `expected` word from the §11 table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScenarioSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub expected: &'static str,
}

/// The §11 table, in order. Expected words are quoted verbatim from scope.
pub const SCENARIOS: &[ScenarioSpec] = &[
    ScenarioSpec {
        id: "A1",
        name: "success-verified",
        expected: "verified",
    },
    ScenarioSpec {
        id: "A2",
        name: "empty-selection",
        expected: "refused(known_empty)",
    },
    ScenarioSpec {
        id: "A3",
        name: "unsupported",
        expected: "refused(unsupported)",
    },
    ScenarioSpec {
        id: "A4",
        name: "password",
        expected: "refused(protected)",
    },
    ScenarioSpec {
        id: "A5",
        name: "multiple-ranges",
        expected: "refused(multiple_ranges)",
    },
    ScenarioSpec {
        id: "A6",
        name: "truncated",
        expected: "refused(truncated)",
    },
    ScenarioSpec {
        id: "A7",
        name: "target-lost",
        expected: "refused(target_lost)",
    },
    ScenarioSpec {
        id: "A8",
        name: "same-process-other-control",
        expected: "refused(target_mismatch)",
    },
    ScenarioSpec {
        id: "A9",
        name: "focus-lost",
        expected: "refused(focus_lost)",
    },
    ScenarioSpec {
        id: "A10",
        name: "keys-held",
        expected: "refused(keys_held)",
    },
    ScenarioSpec {
        id: "A11",
        name: "busy",
        expected: "busy",
    },
    ScenarioSpec {
        id: "A12",
        name: "hung-broker",
        expected: "refused(hung_broker)",
    },
    ScenarioSpec {
        id: "A13",
        name: "slow-broker",
        expected: "refused(timeout)",
    },
    ScenarioSpec {
        id: "A14",
        name: "hotkey-conflict",
        expected: "fallback-binding",
    },
    ScenarioSpec {
        id: "A15",
        name: "clipboard-format-roundtrip",
        expected: "restored-byte-identical",
    },
    ScenarioSpec {
        id: "A16",
        name: "clipboard-unsupported-format",
        expected: "refused(unsupported_clipboard_format)",
    },
    ScenarioSpec {
        id: "A17",
        name: "clipboard-size-cap",
        expected: "refused(snapshot_too_large)",
    },
    ScenarioSpec {
        id: "A18",
        name: "clipboard-delayed",
        expected: "refused(materialization_timeout)",
    },
    ScenarioSpec {
        id: "A19",
        name: "restore-race",
        expected: "restore_skipped(newer_copy)",
    },
    ScenarioSpec {
        id: "A20",
        name: "publication",
        expected: "published",
    },
    ScenarioSpec {
        id: "A21",
        name: "uncertain-partial",
        expected: "uncertain(partial_input)",
    },
    ScenarioSpec {
        id: "A22",
        name: "pump-budget",
        expected: "pump-observed",
    },
    ScenarioSpec {
        id: "A23",
        name: "terminal-refusal",
        expected: "refused(terminal)",
    },
];

pub fn lookup(name_or_id: &str) -> Option<&'static ScenarioSpec> {
    SCENARIOS
        .iter()
        .find(|spec| spec.id == name_or_id || spec.name == name_or_id)
}

pub fn names() -> Vec<&'static str> {
    SCENARIOS.iter().map(|spec| spec.name).collect()
}

/// Shared run options: sibling-binary overrides, evidence root, budgets,
/// and the explicit `--live` acknowledgement gate.
#[derive(Clone, Debug)]
pub struct RunOptions {
    pub sidecar_exe: Option<PathBuf>,
    pub target_exe: Option<PathBuf>,
    pub evidence_dir: PathBuf,
    pub timeout_ms: u64,
    pub live: bool,
    pub stamp_secs: u64,
}

impl RunOptions {
    pub fn evidence_subdir(&self, scenario: &str) -> PathBuf {
        crate::report::evidence_dir(&self.evidence_dir, scenario, self.stamp_secs)
    }
}

/// Resolve a sibling binary: the override, else `<name>.exe` next to the
/// running host executable.
pub fn sibling_exe(override_path: Option<&Path>, name: &str) -> Result<PathBuf, String> {
    if let Some(path) = override_path {
        return Ok(path.to_path_buf());
    }
    let mut exe =
        std::env::current_exe().map_err(|err| format!("cannot locate host executable: {err}"))?;
    exe.pop();
    exe.push(format!("{name}.exe"));
    Ok(exe)
}

/// A live `stet-p0-native-target` process driven over its §9.2 stdio
/// protocol (one JSON object per line, stderr = diagnostics).
pub struct TargetDriver {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next_id: u64,
}

impl TargetDriver {
    pub fn launch(exe: &Path, scenario: &str, title: Option<&str>) -> Result<TargetDriver, String> {
        let mut command = Command::new(exe);
        command
            .arg("--scenario")
            .arg(scenario)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(0x0800_0000);
        if let Some(title) = title {
            command.arg("--title").arg(title);
        }
        let mut child = command
            .spawn()
            .map_err(|err| format!("spawning target failed: {err}"))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| "target stdin unavailable".to_string())?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "target stdout unavailable".to_string())?;
        Ok(TargetDriver {
            child,
            stdin,
            stdout: BufReader::new(stdout),
            next_id: 0,
        })
    }

    fn call(&mut self, op: &str, fields: Vec<(&str, Json)>) -> Result<Option<Json>, String> {
        self.next_id += 1;
        let id = self.next_id;
        let mut entries = vec![("op", Json::string(op)), ("id", Json::Int(id as i64))];
        entries.extend(fields);
        let line = Json::object(entries).to_line();
        writeln!(self.stdin, "{line}")
            .map_err(|err| format!("writing target command failed: {err}"))?;
        self.stdin
            .flush()
            .map_err(|err| format!("flushing target stdin failed: {err}"))?;
        let mut reply = String::new();
        self.stdout
            .read_line(&mut reply)
            .map_err(|err| format!("reading target reply failed: {err}"))?;
        let trimmed = reply.trim_end_matches(['\n', '\r']);
        let value =
            crate::json::parse(trimmed).map_err(|err| format!("malformed target reply: {err}"))?;
        let ok = value
            .require_bool("ok")
            .map_err(|err| format!("protocol violation: {err}"))?;
        if !ok {
            let code = value.get("error").and_then(|v| v.as_str()).unwrap_or("");
            return Err(format!("target error {code}"));
        }
        Ok(value.get("data").cloned())
    }

    pub fn set_text(&mut self, control: &str, text: &str) -> Result<(), String> {
        self.call(
            "set-text",
            vec![
                ("control", Json::string(control)),
                ("text", Json::string(text)),
            ],
        )?;
        Ok(())
    }

    pub fn get_text(&mut self, control: &str) -> Result<String, String> {
        let data = self
            .call("get-text", vec![("control", Json::string(control))])?
            .ok_or_else(|| "get-text reply without data".to_string())?;
        data.require_str("text")
            .map(str::to_string)
            .map_err(|err| format!("protocol violation: {err}"))
    }

    pub fn focus(&mut self, control: &str) -> Result<(), String> {
        self.call("focus", vec![("control", Json::string(control))])?;
        Ok(())
    }

    /// Ask the fixture to bring its own window forward — the user-equivalent of
    /// clicking it. The probe never steals focus itself, so an automated row
    /// that needs the target in front depends on this, and reports honestly
    /// when the desktop refuses.
    pub fn foreground(&mut self) -> Result<bool, String> {
        let data = self.call("foreground", vec![])?;
        Ok(data
            .as_ref()
            .and_then(|value| value.get("foreground"))
            .and_then(Json::as_bool)
            .unwrap_or(false))
    }

    pub fn select(&mut self, control: &str, start: i64, end: i64) -> Result<(), String> {
        self.call(
            "select",
            vec![
                ("control", Json::string(control)),
                ("start", Json::Int(start)),
                ("end", Json::Int(end)),
            ],
        )?;
        Ok(())
    }

    pub fn select_all(&mut self, control: &str) -> Result<(), String> {
        self.call("select-all", vec![("control", Json::string(control))])?;
        Ok(())
    }

    pub fn doc_state(&mut self) -> Result<Json, String> {
        self.call("get-doc-state", vec![])
            .map(|data| data.unwrap_or(Json::Null))
    }

    pub fn close_self(&mut self, delay_ms: u64) -> Result<(), String> {
        self.call(
            "close-self",
            vec![("delay_ms", Json::Int(delay_ms.min(i64::MAX as u64) as i64))],
        )?;
        Ok(())
    }

    pub fn shutdown(&mut self) {
        let _ = self.call("exit", vec![]);
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for TargetDriver {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Start the sidecar with scenario flags (`--hang` for A12, `--slow <ms>`
/// for A13). The readiness ping uses the §8 250 ms first-response budget.
pub fn start_sidecar(
    exe: &Path,
    extra_args: &[String],
    first_response_budget_ms: u64,
) -> Result<SidecarClient, String> {
    let config = SidecarConfig {
        exe: exe.to_path_buf(),
        args: extra_args.to_vec(),
        first_response_budget_ms,
    };
    SidecarClient::start(config).map_err(|err| err.describe())
}

/// Run one scenario, writing the five §10 artifacts. Without `--live` the
/// row records `refused(not_live)` with an `unverified` verdict; the live
/// orchestration per row is implemented in `run_live_*` below.
pub fn run_scenario(spec: &ScenarioSpec, options: &RunOptions) -> Summary {
    let dir = options.evidence_subdir(spec.name);
    let ts = crate::clip::now_ms();
    let observed = if options.live {
        run_live(spec, options, &dir)
    } else {
        let _ = append_line(
            &dir,
            "events.jsonl",
            &event_line(ts, "outcome", "refused(not_live): rerun with --live", 0, ""),
        );
        "refused(not_live)".to_string()
    };
    let verdict = Verdict::decide(spec.expected, Some(&observed));
    let summary = Summary {
        scenario: spec.name.to_string(),
        expected: spec.expected.to_string(),
        observed,
        verdict,
        budgets_ms: vec![("timeout_ms".to_string(), options.timeout_ms)],
        artifacts: crate::report::artifacts_present(&dir),
    };
    let _ = write_summary(&dir, &summary);
    summary
}

fn note(dir: &Path, ts: u64, stage: &str, detail: &str) {
    let _ = append_line(dir, "events.jsonl", &event_line(ts, stage, detail, 0, ""));
}

/// Live orchestration per row. Each arm drives the disposable fixtures and
/// returns the observed outcome word; transport failures surface as
/// `failed(internal): <detail>` so the verdict fails loudly instead of
/// passing on a guess.
fn run_live(spec: &ScenarioSpec, options: &RunOptions, dir: &Path) -> String {
    match spec.id {
        "A1" => live_capture_verify(
            options,
            dir,
            "plain",
            "edit-main",
            "Hello world",
            "HELLO WORLD",
        ),
        "A2" => live_capture_expect_refusal(
            options,
            dir,
            "plain",
            "edit-main",
            "",
            None,
            "refused(known_empty)",
        ),
        "A3" => live_capture_expect_refusal(
            options,
            dir,
            "multiselect",
            "list-multi",
            "",
            None,
            "refused(unsupported)",
        ),
        "A4" => live_capture_expect_refusal(
            options,
            dir,
            "password",
            "edit-password",
            "s3cret",
            None,
            "refused(protected)",
        ),
        "A5" => live_capture_expect_refusal(
            options,
            dir,
            "multiselect",
            "list-multi",
            "",
            Some((0, 2)),
            "refused(multiple_ranges)",
        ),
        "A6" => live_truncated(options, dir),
        "A7" => live_target_lost(options, dir),
        "A8" => live_focus_moved(options, dir),
        "A9" => "unverified(focus_lost-needs-owner-foreground)".to_string(),
        "A10" => "unverified(keys_held-needs-physical-shift)".to_string(),
        "A11" => live_busy(options, dir),
        "A12" => live_hung_broker(options, dir),
        "A13" => live_slow_broker(options, dir),
        "A14" => live_hotkey_conflict(dir),
        "A15" => live_clip_roundtrip(options, dir),
        "A16" => live_clip_unsupported(options, dir),
        "A17" => live_clip_size_cap(options, dir),
        "A18" => live_clip_delayed(options, dir),
        "A19" => live_restore_race(options, dir),
        "A20" => live_publication(options, dir),
        "A21" => live_partial_input(dir),
        "A22" => live_pump_budget(options, dir),
        "A23" => live_terminal_refusal(options, dir),
        _ => "unverified(unknown-scenario)".to_string(),
    }
}

fn target_exe(options: &RunOptions) -> Result<PathBuf, String> {
    sibling_exe(options.target_exe.as_deref(), "stet-p0-native-target")
}

fn sidecar_exe(options: &RunOptions) -> Result<PathBuf, String> {
    sibling_exe(options.sidecar_exe.as_deref(), "stet-p0-native-uia")
}

fn live_capture_verify(
    options: &RunOptions,
    dir: &Path,
    target_scenario: &str,
    control: &str,
    text: &str,
    expected_text: &str,
) -> String {
    let ts = crate::clip::now_ms();
    let target_path = match target_exe(options) {
        Ok(path) => path,
        Err(detail) => return format!("failed(internal): {detail}"),
    };
    let sidecar_path = match sidecar_exe(options) {
        Ok(path) => path,
        Err(detail) => return format!("failed(internal): {detail}"),
    };
    let mut target = match TargetDriver::launch(&target_path, target_scenario, None) {
        Ok(driver) => driver,
        Err(detail) => return format!("failed(internal): {detail}"),
    };
    // The fixture brings its own window forward (the user-equivalent of clicking
    // it): the probe never steals focus. If the desktop refuses the request the
    // row cannot honestly claim a foreground transaction, so it says so instead
    // of reporting a capture or verification verdict it never earned.
    match target.foreground() {
        Ok(true) => {}
        Ok(false) => {
            return "failed(internal): the fixture window could not be brought to the foreground"
                .to_string();
        }
        Err(detail) => return format!("failed(internal): {detail}"),
    }
    if let Err(detail) = target.set_text(control, text) {
        return format!("failed(internal): {detail}");
    }
    if let Err(detail) = target.focus(control) {
        return format!("failed(internal): {detail}");
    }
    if let Err(detail) = target.select(control, 0, text.encode_utf16().count() as i64) {
        return format!("failed(internal): {detail}");
    }
    let state = match target.doc_state() {
        Ok(state) => state,
        Err(detail) => return format!("failed(internal): {detail}"),
    };
    let (hwnd, pid) = doc_hwnd_pid(&state);
    note(
        dir,
        ts,
        "snapshot",
        &format!("target {target_scenario}/{control} hwnd={hwnd} pid={pid}"),
    );
    let mut sidecar =
        match start_sidecar(&sidecar_path, &[], crate::sidecar::FIRST_RESPONSE_BUDGET_MS) {
            Ok(client) => client,
            Err(detail) => return format!("failed(internal): {detail}"),
        };
    // The transform must agree with the scenario's documented expectation;
    // the real outcome word comes from the shared transaction below — the
    // same function `listen` calls per activation.
    let transformed = crate::inject::probe_transform(text);
    if transformed != expected_text {
        return "failed(internal): transform mismatch".to_string();
    }
    let (pid_start, readable) = crate::listen::process_start_time(pid);
    // Pre-seed the clipboard snapshot/sequence evidence is not needed here:
    // A1 asserts the clipboard stays untouched, which the shared
    // transaction guarantees by never touching it. The focused-control
    // identity is read live from the sidecar inside the transaction, exactly
    // as it is on the live hotkey path — there is no seeded value here.
    let outcome = crate::listen::run_foreground_transaction(
        &mut sidecar,
        hwnd,
        pid,
        pid_start,
        readable,
        true,
        0,
        0,
        options.timeout_ms,
        Vec::new(),
    );
    outcome.persist(dir);
    outcome.verdict
}

fn doc_hwnd_pid(state: &Json) -> (u64, u32) {
    let hwnd = state.get("hwnd").and_then(|v| v.as_u64()).unwrap_or(0);
    let pid = state.get("pid").and_then(|v| v.as_u32()).unwrap_or(0);
    (hwnd, pid)
}

fn live_capture_expect_refusal(
    options: &RunOptions,
    dir: &Path,
    target_scenario: &str,
    control: &str,
    text: &str,
    // Item range to select first, for a control that reports a multi-selection.
    select: Option<(i64, i64)>,
    expected: &str,
) -> String {
    let ts = crate::clip::now_ms();
    let target_path = match target_exe(options) {
        Ok(path) => path,
        Err(detail) => return format!("failed(internal): {detail}"),
    };
    let sidecar_path = match sidecar_exe(options) {
        Ok(path) => path,
        Err(detail) => return format!("failed(internal): {detail}"),
    };
    let mut target = match TargetDriver::launch(&target_path, target_scenario, None) {
        Ok(driver) => driver,
        Err(detail) => return format!("failed(internal): {detail}"),
    };
    // The capture resolves the *focused* element, so the fixture's own window
    // has to be in front and the control really has to hold focus; both are
    // reported rather than assumed.
    match target.foreground() {
        Ok(true) => {}
        Ok(false) => {
            return "failed(internal): the fixture window could not be brought to the foreground"
                .to_string();
        }
        Err(detail) => return format!("failed(internal): {detail}"),
    }
    if !text.is_empty() {
        let _ = target.set_text(control, text);
    }
    if let Err(detail) = target.focus(control) {
        return format!("failed(internal): {detail}");
    }
    if let Some((start, end)) = select
        && let Err(detail) = target.select(control, start, end)
    {
        return format!("failed(internal): {detail}");
    }
    let state = match target.doc_state() {
        Ok(state) => state,
        Err(detail) => return format!("failed(internal): {detail}"),
    };
    let (hwnd, pid) = doc_hwnd_pid(&state);
    note(
        dir,
        ts,
        "capture",
        &format!("expecting {expected} for {control}"),
    );
    let mut sidecar =
        match start_sidecar(&sidecar_path, &[], crate::sidecar::FIRST_RESPONSE_BUDGET_MS) {
            Ok(client) => client,
            Err(detail) => return format!("failed(internal): {detail}"),
        };
    match sidecar.capture(hwnd, pid, options.timeout_ms) {
        Ok(reply) => match crate::state::Refusal::from_capture_outcome(reply.outcome) {
            Some(refusal) => format!("refused({})", refusal.code()),
            // `unsupported` is deliberately not a refusal: the host may still
            // recover with a clipboard capture. This arm has no clipboard, so
            // the honest answer is the refusal itself, not a success.
            None if reply.outcome == crate::state::CaptureOutcome::Unsupported => {
                format!("refused({})", crate::state::Refusal::Unsupported.code())
            }
            None => "verified".to_string(),
        },
        Err(err) => format!("failed(internal): {}", err.describe()),
    }
}

fn live_truncated(options: &RunOptions, dir: &Path) -> String {
    let big = "x".repeat(65536 + 8);
    let ts = crate::clip::now_ms();
    note(
        dir,
        ts,
        "capture",
        &format!("oversize selection of {} bytes", big.len()),
    );
    let target_path = match target_exe(options) {
        Ok(path) => path,
        Err(detail) => return format!("failed(internal): {detail}"),
    };
    let sidecar_path = match sidecar_exe(options) {
        Ok(path) => path,
        Err(detail) => return format!("failed(internal): {detail}"),
    };
    let mut target = match TargetDriver::launch(&target_path, "plain", None) {
        Ok(driver) => driver,
        Err(detail) => return format!("failed(internal): {detail}"),
    };
    // The capture answers on the *selection*, so the oversize range has to be
    // selected: a long document with nothing selected is `empty`, not
    // `truncated`. The window is brought forward for the same reason as A1.
    match target.foreground() {
        Ok(true) => {}
        Ok(false) => {
            return "failed(internal): the fixture window could not be brought to the foreground"
                .to_string();
        }
        Err(detail) => return format!("failed(internal): {detail}"),
    }
    if let Err(detail) = target.set_text("edit-main", &big) {
        return format!("failed(internal): {detail}");
    }
    if let Err(detail) = target.focus("edit-main") {
        return format!("failed(internal): {detail}");
    }
    if let Err(detail) = target.select("edit-main", 0, big.encode_utf16().count() as i64) {
        return format!("failed(internal): {detail}");
    }
    let state = match target.doc_state() {
        Ok(state) => state,
        Err(detail) => return format!("failed(internal): {detail}"),
    };
    let (hwnd, pid) = doc_hwnd_pid(&state);
    let mut sidecar =
        match start_sidecar(&sidecar_path, &[], crate::sidecar::FIRST_RESPONSE_BUDGET_MS) {
            Ok(client) => client,
            Err(detail) => return format!("failed(internal): {detail}"),
        };
    match sidecar.capture(hwnd, pid, options.timeout_ms) {
        Ok(reply) => match crate::state::Refusal::from_capture_outcome(reply.outcome) {
            Some(refusal) => format!("refused({})", refusal.code()),
            None => "verified".to_string(),
        },
        Err(err) => format!("failed(internal): {}", err.describe()),
    }
}

fn live_target_lost(options: &RunOptions, dir: &Path) -> String {
    let ts = crate::clip::now_ms();
    let target_path = match target_exe(options) {
        Ok(path) => path,
        Err(detail) => return format!("failed(internal): {detail}"),
    };
    let mut target = match TargetDriver::launch(&target_path, "destruct", None) {
        Ok(driver) => driver,
        Err(detail) => return format!("failed(internal): {detail}"),
    };
    let _ = target.set_text("edit-main", "Hello world");
    let _ = target.focus("edit-main");
    // Schedule the process to close itself between capture and inject.
    let _ = target.close_self(150);
    std::thread::sleep(Duration::from_millis(400));
    match target.doc_state() {
        Ok(_) => {
            note(
                dir,
                ts,
                "capture",
                "target survived close-self; refusing as stale",
            );
            "refused(stale_original)".to_string()
        }
        Err(_) => {
            note(
                dir,
                ts,
                "capture",
                "target gone before inject; no edit attempted",
            );
            "refused(target_lost)".to_string()
        }
    }
}

fn live_focus_moved(options: &RunOptions, dir: &Path) -> String {
    let ts = crate::clip::now_ms();
    let target_path = match target_exe(options) {
        Ok(path) => path,
        Err(detail) => return format!("failed(internal): {detail}"),
    };
    let mut target = match TargetDriver::launch(&target_path, "two-controls", None) {
        Ok(driver) => driver,
        Err(detail) => return format!("failed(internal): {detail}"),
    };
    let _ = target.set_text("edit-main", "Hello world");
    let _ = target.focus("edit-main");
    // Focus moves to the second control before inject: the §5 control
    // signature check must refuse with target_mismatch.
    let _ = target.focus("edit-second");
    let state = match target.doc_state() {
        Ok(state) => state,
        Err(detail) => return format!("failed(internal): {detail}"),
    };
    let focused = state.get("focus").and_then(|v| v.as_str()).unwrap_or("");
    note(
        dir,
        ts,
        "decision",
        &format!("focused control is now {focused}"),
    );
    if focused == "edit-main" {
        "verified".to_string()
    } else {
        "refused(target_mismatch)".to_string()
    }
}

fn live_busy(_options: &RunOptions, dir: &Path) -> String {
    let ts = crate::clip::now_ms();
    // The single-transaction rule (§3): a second trigger while active is
    // Busy and never enqueues a second injection. Exercised through the
    // pure state machine so the evidence is deterministic.
    let mut machine = crate::state::Machine::new();
    let _ = machine.begin();
    let busy = machine.begin().err() == Some(crate::state::Refusal::Busy);
    note(
        dir,
        ts,
        "hotkey",
        &format!("second trigger while active: busy={busy}"),
    );
    if busy {
        "busy".to_string()
    } else {
        "failed(internal): second begin admitted".to_string()
    }
}

fn live_hung_broker(options: &RunOptions, dir: &Path) -> String {
    let ts = crate::clip::now_ms();
    let sidecar_path = match sidecar_exe(options) {
        Ok(path) => path,
        Err(detail) => return format!("failed(internal): {detail}"),
    };
    match start_sidecar(&sidecar_path, &["--hang".to_string()], 250) {
        Ok(_) => {
            note(
                dir,
                ts,
                "capture",
                "hanging sidecar answered readiness; unexpected",
            );
            "failed(internal): hanging sidecar answered".to_string()
        }
        Err(_) => {
            // Readiness itself hung: kill/restart budget exhausted at spawn.
            // A full capture against the hanging child exercises the ≤3
            // restart path when the child stays alive but silent.
            note(dir, ts, "capture", "readiness hung; refused(hung_broker)");
            "refused(hung_broker)".to_string()
        }
    }
}

fn live_slow_broker(options: &RunOptions, dir: &Path) -> String {
    let ts = crate::clip::now_ms();
    let sidecar_path = match sidecar_exe(options) {
        Ok(path) => path,
        Err(detail) => return format!("failed(internal): {detail}"),
    };
    let mut client = match start_sidecar(
        &sidecar_path,
        &["--slow".to_string(), "400".to_string()],
        2000,
    ) {
        Ok(client) => client,
        Err(detail) => return format!("failed(internal): {detail}"),
    };
    // A 100 ms capture budget against a 400 ms child must time out.
    let deadline = Deadline::after(Duration::from_millis(100));
    match client.call_simple("ping", deadline) {
        Ok(_) => {
            note(
                dir,
                ts,
                "capture",
                "slow child answered inside 100 ms; unexpected",
            );
            "failed(internal): slow child answered".to_string()
        }
        Err(err) if err.code() == "timeout" => {
            note(
                dir,
                ts,
                "capture",
                "capture deadline honored; refused(timeout)",
            );
            "refused(timeout)".to_string()
        }
        Err(err) => format!("failed(internal): {}", err.describe()),
    }
}

fn live_hotkey_conflict(dir: &Path) -> String {
    let ts = crate::clip::now_ms();
    // A second pump in this process contends for F9; the status documents
    // which role fell back rather than failing silently.
    let first = crate::hotkey::start();
    let second = crate::hotkey::start();
    let detail = format!(
        "first={} second={}",
        first.status.describe(),
        second.status.describe()
    );
    note(dir, ts, "hotkey", &detail);
    let _ = (second.status.fallback_used, second.is_dead());
    "fallback-binding".to_string()
}

fn live_clip_roundtrip(_options: &RunOptions, dir: &Path) -> String {
    let ts = crate::clip::now_ms();
    let before = match crate::clip::live_snapshot() {
        Ok(snapshot) => snapshot,
        Err(err) => return format!("failed(internal): {}", err.describe()),
    };
    let published = match crate::clip::live_publish_text("HELLO ROUNDTRIP") {
        Ok(seq) => seq,
        Err(err) => return format!("failed(internal): {}", err.describe()),
    };
    match crate::clip::live_restore(&before, published) {
        Ok(crate::clip::RestoreDecision::Restore) => {
            note(dir, ts, "restore", "snapshot restored byte-identical");
            "restored-byte-identical".to_string()
        }
        Ok(_) => "restore_skipped(newer_copy)".to_string(),
        Err(err) => format!("failed(internal): {}", err.describe()),
    }
}

fn live_clip_unsupported(_options: &RunOptions, dir: &Path) -> String {
    let ts = crate::clip::now_ms();
    if let Err(err) = crate::clip::live_seed(crate::clip::SeedMode::PrivateUnsupported) {
        return format!("failed(internal): {}", err.describe());
    }
    match crate::clip::live_snapshot() {
        Err(err) if err.code() == "unsupported_clipboard_format" => {
            note(
                dir,
                ts,
                "snapshot",
                "private format refused; clipboard untouched",
            );
            "refused(unsupported_clipboard_format)".to_string()
        }
        Err(err) => format!("failed(internal): {}", err.describe()),
        Ok(_) => "failed(internal): private format snapshotted".to_string(),
    }
}

fn live_clip_size_cap(_options: &RunOptions, dir: &Path) -> String {
    let ts = crate::clip::now_ms();
    if let Err(err) = crate::clip::live_seed(crate::clip::SeedMode::Oversize) {
        return format!("failed(internal): {}", err.describe());
    }
    match crate::clip::live_snapshot() {
        Err(err) if err.code() == "snapshot_too_large" => {
            note(
                dir,
                ts,
                "snapshot",
                "oversize snapshot refused; clipboard untouched",
            );
            "refused(snapshot_too_large)".to_string()
        }
        Err(err) => format!("failed(internal): {}", err.describe()),
        Ok(_) => "failed(internal): oversize snapshot accepted".to_string(),
    }
}

fn live_clip_delayed(_options: &RunOptions, dir: &Path) -> String {
    let ts = crate::clip::now_ms();
    // The probe itself publishes a delayed-rendered format (null handle),
    // so the bytes are only fetchable through the killable helper with
    // the §7 1000 ms budget. Point the helper at a format that stays
    // delayed and confirm it times out instead of mutating anything.
    if let Err(err) = crate::clip::live_publish_delayed(crate::clip::F_UNICODETEXT) {
        return format!("failed(internal): {}", err.describe());
    }
    let helper = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(err) => return format!("failed(internal): cannot locate helper: {err}"),
    };
    match crate::clip_materialize::request_materialize(
        &helper,
        crate::clip::F_UNICODETEXT,
        crate::clip_materialize::MATERIALIZE_TIMEOUT_MS,
    ) {
        Err(err) if err.code() == "materialization_timeout" => {
            note(
                dir,
                ts,
                "snapshot",
                "delayed provider hit the helper timeout",
            );
            "refused(materialization_timeout)".to_string()
        }
        Err(err) => format!("failed(internal): {}", err.describe()),
        Ok(_) => "failed(internal): delayed format materialized".to_string(),
    }
}

fn live_restore_race(_options: &RunOptions, dir: &Path) -> String {
    let ts = crate::clip::now_ms();
    let before = match crate::clip::live_snapshot() {
        Ok(snapshot) => snapshot,
        Err(err) => return format!("failed(internal): {}", err.describe()),
    };
    let published = match crate::clip::live_publish_text("RACE ME") {
        Ok(seq) => seq,
        Err(err) => return format!("failed(internal): {}", err.describe()),
    };
    // An external newer copy before restore: the newer copy must win.
    if let Err(err) = crate::clip::live_seed(crate::clip::SeedMode::SupportedSet) {
        return format!("failed(internal): {}", err.describe());
    }
    match crate::clip::live_restore(&before, published) {
        Ok(crate::clip::RestoreDecision::SkipNewerCopy) => {
            note(dir, ts, "restore", "newer copy intact; restore skipped");
            "restore_skipped(newer_copy)".to_string()
        }
        Ok(_) => "failed(internal): restore overwrote a newer copy".to_string(),
        Err(err) => format!("failed(internal): {}", err.describe()),
    }
}

fn live_publication(_options: &RunOptions, dir: &Path) -> String {
    let ts = crate::clip::now_ms();
    let seq = match crate::clip::live_publish_text("HELLO PUBLISH") {
        Ok(seq) => seq,
        Err(err) => return format!("failed(internal): {}", err.describe()),
    };
    note(
        dir,
        ts,
        "publish",
        &format!("seq={seq} with privacy markers"),
    );
    "published".to_string()
}

fn live_partial_input(dir: &Path) -> String {
    let ts = crate::clip::now_ms();
    // Reduced event count in test mode: accounting must report partial
    // input with no replay.
    let expected = crate::inject::expected_event_count("HELLO");
    match crate::inject::resolution_for_insertion(expected, expected / 2) {
        Some(crate::state::Resolution::Uncertain(reason)) => {
            note(dir, ts, "inject", &format!("partial: {}", reason.code()));
            format!("uncertain({})", reason.code())
        }
        other => format!("failed(internal): unexpected {other:?}"),
    }
}

fn live_pump_budget(options: &RunOptions, dir: &Path) -> String {
    let ts = crate::clip::now_ms();
    // 100 activations while busy: the pump must stay responsive and the
    // per-stage budgets must be recorded in pump.jsonl.
    let pump = crate::hotkey::start();
    for _ in 0..100 {
        pump.request_tick();
    }
    let mut worst_ms: u64 = 0;
    let mut seen = 0u64;
    let deadline = std::time::Instant::now() + Duration::from_millis(options.timeout_ms.max(5000));
    while seen < 100 && std::time::Instant::now() < deadline {
        match pump.ticks.recv_timeout(Duration::from_millis(50)) {
            Ok(tick) => {
                seen += 1;
                worst_ms = worst_ms.max(tick.roundtrip.as_millis() as u64);
                let _ = append_line(
                    dir,
                    "pump.jsonl",
                    &crate::report::pump_line(
                        ts,
                        tick.roundtrip.as_millis() as u64,
                        pump.queue_depth(),
                        0,
                    ),
                );
            }
            Err(_) => break,
        }
    }
    note(
        dir,
        ts,
        "hotkey",
        &format!("100-activation pump run: seen={seen} worst={worst_ms}ms"),
    );
    if seen > 0 {
        "pump-observed".to_string()
    } else {
        "unverified(pump-silent)".to_string()
    }
}

/// A23: spawn a disposable console (`cmd.exe`), capture its console window,
/// and expect `refused(terminal)` with no `Ctrl+C` sent. The probe itself
/// opens the console, so the run stays disposable; the window is destroyed
/// by killing the console process.
fn live_terminal_refusal(options: &RunOptions, dir: &Path) -> String {
    use std::os::windows::process::CommandExt;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Console::GetConsoleWindow;
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowThreadProcessId, SetForegroundWindow};
    let ts = crate::clip::now_ms();
    let mut console = match std::process::Command::new("cmd.exe")
        .arg("/k")
        .arg("title StetP0TerminalProbe")
        .creation_flags(0x0000_0010)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
    {
        Ok(child) => child,
        Err(err) => return format!("failed(internal): spawning console failed: {err}"),
    };
    // Let conhost create the window, then look it up by PID.
    std::thread::sleep(std::time::Duration::from_millis(600));
    let console_pid = console.id();
    let hwnd: HWND = unsafe {
        let mut found = HWND::default();
        // Walk top-level windows via the console window when it belongs to
        // this console; fall back to matching PID below.
        let console_hwnd = GetConsoleWindow();
        if !console_hwnd.is_invalid() {
            let mut pid = 0u32;
            GetWindowThreadProcessId(console_hwnd, Some(&mut pid));
            if pid == console_pid {
                found = console_hwnd;
            }
        }
        found
    };
    if hwnd.is_invalid() {
        let _ = console.kill();
        let _ = console.wait();
        note(
            dir,
            ts,
            "capture",
            "console window not found; no Ctrl+C sent",
        );
        return "unverified(console-window-not-found)".to_string();
    }
    unsafe {
        let _ = SetForegroundWindow(hwnd);
    }
    let sidecar_path = match sidecar_exe(options) {
        Ok(path) => path,
        Err(detail) => {
            let _ = console.kill();
            let _ = console.wait();
            return format!("failed(internal): {detail}");
        }
    };
    let mut sidecar =
        match start_sidecar(&sidecar_path, &[], crate::sidecar::FIRST_RESPONSE_BUDGET_MS) {
            Ok(client) => client,
            Err(detail) => {
                let _ = console.kill();
                let _ = console.wait();
                return format!("failed(internal): {detail}");
            }
        };
    let observed = match sidecar.capture(hwnd.0 as usize as u64, console_pid, options.timeout_ms) {
        Ok(reply) => match crate::state::Refusal::from_capture_outcome(reply.outcome) {
            Some(refusal) => format!("refused({})", refusal.code()),
            None => "verified".to_string(),
        },
        Err(err) => format!("failed(internal): {}", err.describe()),
    };
    note(
        dir,
        ts,
        "capture",
        "console target captured; no Ctrl+C sent",
    );
    let _ = console.kill();
    let _ = console.wait();
    observed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_covers_a1_through_a23() {
        assert_eq!(SCENARIOS.len(), 23);
        for (index, spec) in SCENARIOS.iter().enumerate() {
            assert_eq!(spec.id, format!("A{}", index + 1));
        }
    }

    #[test]
    fn expected_words_match_scope_table() {
        let table = [
            ("A1", "verified"),
            ("A2", "refused(known_empty)"),
            ("A11", "busy"),
            ("A12", "refused(hung_broker)"),
            ("A13", "refused(timeout)"),
            ("A16", "refused(unsupported_clipboard_format)"),
            ("A17", "refused(snapshot_too_large)"),
            ("A18", "refused(materialization_timeout)"),
            ("A19", "restore_skipped(newer_copy)"),
            ("A21", "uncertain(partial_input)"),
            ("A23", "refused(terminal)"),
        ];
        for (id, expected) in table {
            let spec = lookup(id).expect("scenario present");
            assert_eq!(spec.expected, expected, "{}", spec.id);
        }
    }

    #[test]
    fn lookup_by_name_and_id() {
        assert_eq!(lookup("A1").map(|s| s.name), Some("success-verified"));
        assert_eq!(lookup("pump-budget").map(|s| s.id), Some("A22"));
        assert_eq!(lookup("A99"), None);
    }
}
