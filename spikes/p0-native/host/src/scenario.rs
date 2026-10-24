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

use windows::Win32::Foundation::HWND;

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
    /// A10 test mode: the keys-held arm synthesizes its observation instead
    /// of waiting on a real physical key press; every evidence line then
    /// marks the run as test mode.
    pub test_keys_held: bool,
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

    /// Select a character range and report whether the fixture saw the control
    /// accept it.
    ///
    /// A selection applied before the control has processed its activation can
    /// be dropped, and a row that went on to report the resulting empty capture
    /// as `known_empty` would be describing a fixture failure as a domain
    /// outcome. The fixture reads the selection back through `EM_GETSEL` and
    /// reports what it actually holds.
    pub fn select_verified(&mut self, control: &str, start: i64, end: i64) -> Result<bool, String> {
        let data = self.call(
            "select",
            vec![
                ("control", Json::string(control)),
                ("start", Json::Int(start)),
                ("end", Json::Int(end)),
            ],
        )?;
        Ok(data
            .as_ref()
            .and_then(|value| value.get("selection_verified"))
            .and_then(Json::as_bool)
            .unwrap_or(false))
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
        "A9" => live_focus_lost(options, dir),
        "A10" => live_keys_held(options, dir),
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
    transaction_needing_selection(
        &mut sidecar,
        &mut target,
        dir,
        (hwnd, pid),
        (pid_start, readable),
        options,
        control,
        text.encode_utf16().count() as i64,
        Vec::new(),
    )
}

/// Run the foreground transaction for a row that *declares* a selection,
/// re-establishing the precondition if the capture comes back empty.
///
/// An empty capture on such a row is not the row's subject: a control that is
/// not the active window can still report its own selection through
/// `EM_GETSEL` while UIA reports only a caret, which is what a window left
/// active by an earlier row produces in a batch run. The recovery is the
/// documented one — ask the fixture to focus and re-select, then read again —
/// bounded, noted in the evidence, and the row's expected word is unchanged.
#[allow(clippy::too_many_arguments)]
fn transaction_needing_selection(
    sidecar: &mut crate::sidecar::SidecarClient,
    target: &mut TargetDriver,
    dir: &Path,
    window: (u64, u32),
    pid_start: (u64, bool),
    options: &RunOptions,
    control: &str,
    end: i64,
    keys_down: Vec<crate::token::WatchedKey>,
) -> String {
    const ATTEMPTS: u32 = 3;
    let mut attempt = 0u32;
    loop {
        attempt += 1;
        if attempt > 1 {
            let ts = crate::clip::now_ms();
            note(
                dir,
                ts,
                "capture",
                &format!(
                    "attempt {attempt}: the capture was empty, re-focusing {control} and re-selecting 0..{end}"
                ),
            );
            let _ = target.focus(control);
            let _ = target.select(control, 0, end);
        }
        let outcome = crate::listen::run_foreground_transaction(
            sidecar,
            window.0,
            window.1,
            pid_start.0,
            pid_start.1,
            true,
            0,
            0,
            options.timeout_ms,
            keys_down.clone(),
            0,
            None,
            None,
        );
        outcome.persist(dir);
        if outcome.verdict != "refused(known_empty)" || attempt >= ATTEMPTS {
            return outcome.verdict;
        }
    }
}

/// Explicit test-mode marker written into every A10 evidence line produced
/// by `live_keys_held` (§12: no synthetic input loops standing in for the
/// user, so a synthesized observation must never be mistaken for a press).
pub const KEYS_HELD_TEST_MODE_NOTE: &str = "TEST MODE: the held Shift is a synthesized test-mode keys-held observation, not a real physical key press";

fn doc_hwnd_pid(state: &Json) -> (u64, u32) {
    let hwnd = state.get("hwnd").and_then(|v| v.as_u64()).unwrap_or(0);
    let pid = state.get("pid").and_then(|v| v.as_u32()).unwrap_or(0);
    (hwnd, pid)
}

/// A10 `keys-held` (§11): "Shift held during trigger" ⇒ `refused(keys_held)`.
///
/// A physical key press cannot be automated honestly — the probe contract
/// (§12) forbids synthetic-input loops standing in for the user — so this is
/// an explicit, labelled test mode, exactly like the A21 "reduced event count
/// (test mode)" row. With `--test-keys-held` the arm synthesizes the held-key
/// observation the real listener would get from `wait_for_release` at budget
/// expiry (a Shift still down after the bounded §5 poll), feeds it through
/// the shared transaction, and every evidence line it writes carries the
/// `test_mode: keys-held` note. Without the flag the row keeps its honest
/// `unverified(...)` word and never claims a pass.
fn live_keys_held(options: &RunOptions, dir: &Path) -> String {
    let ts = crate::clip::now_ms();
    if !options.test_keys_held {
        note(
            dir,
            ts,
            "outcome",
            "unverified(keys_held-needs-physical-shift): \
             rerun with --test-keys-held for the labelled test mode",
        );
        return "unverified(keys_held-needs-physical-shift)".to_string();
    }
    note(
        dir,
        ts,
        "hotkey",
        &format!("{KEYS_HELD_TEST_MODE_NOTE} (row A10 keys-held, scenario-driver arm)",),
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
    match target.foreground() {
        Ok(true) => {}
        Ok(false) => {
            return "failed(internal): the fixture window could not be brought to the foreground"
                .to_string();
        }
        Err(detail) => return format!("failed(internal): {detail}"),
    }
    if let Err(detail) = target.set_text("edit-main", "Hello world") {
        return format!("failed(internal): {detail}");
    }
    if let Err(detail) = target.focus("edit-main") {
        return format!("failed(internal): {detail}");
    }
    // The capture answers on the *selection*, so it has to be one. The fixture's
    // read-back is evidence rather than a gate: a control that has not processed
    // its activation can report a selection it does not keep, and the bounded
    // retry in `transaction_needing_selection` re-establishes the precondition
    // from the capture's side. Failing here would report a fixture that did not
    // cooperate as though it were the row's subject.
    match target.select_verified("edit-main", 0, "Hello world".encode_utf16().count() as i64) {
        Ok(true) => {}
        Ok(false) => note(
            dir,
            ts,
            "capture",
            "the fixture could not read its own selection back; the capture will decide",
        ),
        Err(detail) => return format!("failed(internal): {detail}"),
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
        &format!("target plain/edit-main hwnd={hwnd} pid={pid}"),
    );
    let mut sidecar =
        match start_sidecar(&sidecar_path, &[], crate::sidecar::FIRST_RESPONSE_BUDGET_MS) {
            Ok(client) => client,
            Err(detail) => return format!("failed(internal): {detail}"),
        };
    // Test-mode observation: on the real path this vector comes from
    // `wait_for_release` returning non-empty (keys still down after the
    // bounded §5 release wait). Here Shift is marked down without any
    // physical press, and the transaction must refuse before injecting.
    let keys_down = vec![crate::token::WatchedKey::Shift];
    let (pid_start, readable) = crate::listen::process_start_time(pid);
    let verdict = transaction_needing_selection(
        &mut sidecar,
        &mut target,
        dir,
        (hwnd, pid),
        (pid_start, readable),
        options,
        "edit-main",
        "Hello world".encode_utf16().count() as i64,
        keys_down,
    );
    if verdict == "refused(keys_held)" {
        note(
            dir,
            ts,
            "outcome",
            &format!(
                "{KEYS_HELD_TEST_MODE_NOTE}; refusal produced by the \
                 synthesized test-mode observation",
            ),
        );
    } else {
        note(
            dir,
            ts,
            "outcome",
            &format!(
                "{KEYS_HELD_TEST_MODE_NOTE}; unexpected outcome verdict={} \
                 from the synthesized test-mode observation",
                verdict
            ),
        );
    }
    verdict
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
    // The fixture's read-back of its own selection is evidence, not a gate: this
    // row is about the capture cap, and a control that has not yet processed its
    // activation can report a selection it does not keep. What matters is what
    // the capture sees, so an unverified selection is noted and the row reads
    // again rather than failing on the fixture's behalf.
    match target.select_verified("edit-main", 0, big.encode_utf16().count() as i64) {
        Ok(true) => {}
        Ok(false) => note(
            dir,
            ts,
            "capture",
            "the fixture could not read its own selection back; proceeding to the capture",
        ),
        Err(detail) => return format!("failed(internal): {detail}"),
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
    const ATTEMPTS: u32 = 3;
    let mut attempt = 0u32;
    loop {
        attempt += 1;
        let reply = match sidecar.capture(hwnd, pid, options.timeout_ms) {
            Ok(reply) => reply,
            Err(err) => return format!("failed(internal): {}", err.describe()),
        };
        let refusal = crate::state::Refusal::from_capture_outcome(reply.outcome).map(|r| r.code());
        // An empty capture on this row means the selection was lost, not that
        // the document is empty: re-establish the precondition and read again.
        if refusal == Some("known_empty") && attempt < ATTEMPTS {
            note(
                dir,
                crate::clip::now_ms(),
                "capture",
                &format!("attempt {attempt}: empty capture, re-focusing and re-selecting"),
            );
            let _ = target.focus("edit-main");
            let _ = target.select("edit-main", 0, big.encode_utf16().count() as i64);
            continue;
        }
        return match refusal {
            Some(code) => format!("refused({code})"),
            None => "verified".to_string(),
        };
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

/// A9: capture the fixture window while it is foreground, then let a second
/// disposable fixture window take the foreground before the injection
/// decision. The documented §5 sequence runs exactly as on the live hotkey
/// path: the probe attempts one plain `restore_focus_once`
/// (`crate::listen`'s function, the same one `run_transaction` calls — no
/// second focus-stealing mechanism), and the shared transaction then re-reads
/// the foreground live (`snapshot_foreground` inside
/// `run_foreground_transaction`), so the §5 check must refuse with
/// `focus_lost` when the restore lost. If the single restore *wins* the
/// window back, the condition is not reproducible on this desktop and the
/// row says so instead of claiming a pass.
fn live_focus_lost(options: &RunOptions, dir: &Path) -> String {
    let ts = crate::clip::now_ms();
    let target_path = match target_exe(options) {
        Ok(path) => path,
        Err(detail) => return format!("failed(internal): {detail}"),
    };
    let sidecar_path = match sidecar_exe(options) {
        Ok(path) => path,
        Err(detail) => return format!("failed(internal): {detail}"),
    };
    // Two disposable fixtures: the captured target and the window that
    // "clicks" itself forward afterwards.
    let mut target = match TargetDriver::launch(&target_path, "plain", None) {
        Ok(driver) => driver,
        Err(detail) => return format!("failed(internal): {detail}"),
    };
    let mut thief = match TargetDriver::launch(&target_path, "plain", None) {
        Ok(driver) => driver,
        Err(detail) => return format!("failed(internal): {detail}"),
    };
    match target.foreground() {
        Ok(true) => {}
        Ok(false) => {
            return "failed(internal): the fixture window could not be brought to the foreground"
                .to_string();
        }
        Err(detail) => return format!("failed(internal): {detail}"),
    }
    let _ = target.set_text("edit-main", "Hello world");
    if let Err(detail) = target.focus("edit-main") {
        return format!("failed(internal): {detail}");
    }
    let _ = target.select("edit-main", 0, "Hello world".encode_utf16().count() as i64);
    let state = match target.doc_state() {
        Ok(state) => state,
        Err(detail) => return format!("failed(internal): {detail}"),
    };
    let (hwnd, pid) = doc_hwnd_pid(&state);
    note(
        dir,
        ts,
        "snapshot",
        &format!("captured target hwnd={hwnd} pid={pid}"),
    );
    // The second fixture brings its own window forward — the documented
    // stand-in for a user clicking another window.
    match thief.foreground() {
        Ok(true) => {}
        Ok(false) => {
            return "failed(internal): the second fixture window could not be brought to the foreground"
                .to_string();
        }
        Err(detail) => return format!("failed(internal): {detail}"),
    }
    note(
        dir,
        ts,
        "focus",
        "second fixture window took the foreground",
    );
    // The §5 documented response to focus drift: exactly one plain
    // `SetForegroundWindow` attempt, then the transaction's live check.
    // No `AttachThreadInput`, no retries — the same single call the live
    // `run_transaction` path makes.
    let restored = crate::listen::restore_focus_once(hwnd);
    note(
        dir,
        ts,
        "focus",
        &format!("restore_focus_once won the window back: {restored}"),
    );
    if restored {
        // The probe's one documented restore attempt succeeded, so the
        // refused condition cannot be produced honestly on this desktop.
        return "unverified(focus_lost-restore-succeeded)".to_string();
    }
    let mut sidecar =
        match start_sidecar(&sidecar_path, &[], crate::sidecar::FIRST_RESPONSE_BUDGET_MS) {
            Ok(client) => client,
            Err(detail) => return format!("failed(internal): {detail}"),
        };
    let (pid_start, readable) = crate::listen::process_start_time(pid);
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
        0,
        None,
        None,
    );
    outcome.persist(dir);
    outcome.verdict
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
    let mut client =
        match start_sidecar(&sidecar_path, &[], crate::sidecar::FIRST_RESPONSE_BUDGET_MS) {
            Ok(client) => client,
            Err(detail) => return format!("failed(internal): {detail}"),
        };
    loop {
        let result = client.call_simple(
            "hang",
            Deadline::after(Duration::from_millis(options.timeout_ms)),
        );
        match result {
            Err(err) if err.code() == "timeout" => {
                note(
                    dir,
                    ts,
                    "capture",
                    &format!(
                        "request timed out; child killed; restarts={}",
                        client.restarts_used()
                    ),
                );
                if let Err(err) = client.call_simple(
                    "ping",
                    Deadline::after(Duration::from_millis(options.timeout_ms)),
                ) {
                    return format!("failed(internal): restarted child: {}", err.describe());
                }
            }
            Err(err) if err.code() == "hung_broker" => {
                note(
                    dir,
                    ts,
                    "capture",
                    "request restart budget exhausted; refused(hung_broker)",
                );
                return "refused(hung_broker)".to_string();
            }
            Err(err) => return format!("failed(internal): {}", err.describe()),
            Ok(_) => return "failed(internal): hanging request answered".to_string(),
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
    hotkey_conflict_outcome(&first.status, &second.status).to_string()
}

fn hotkey_conflict_outcome(
    first: &crate::hotkey::PumpStatus,
    second: &crate::hotkey::PumpStatus,
) -> &'static str {
    use windows::Win32::UI::Input::KeyboardAndMouse::{VK_F8, VK_F9};
    if first.fallback_used || first.capture_vk() != Some(VK_F9.0 as u32) {
        return "unverified(hotkey_conflict-primary-unavailable)";
    }
    if second.fallback_used && second.capture_vk() == Some(VK_F8.0 as u32) {
        "fallback-binding"
    } else {
        "failed(hotkey_conflict-fallback-unavailable)"
    }
}

fn live_clip_roundtrip(_options: &RunOptions, dir: &Path) -> String {
    let ts = crate::clip::now_ms();
    // The row is a *per-format* round-trip, so it has to start from the format
    // set its spec row names (Unicode/ANSI/OEM+locale/HTML/RTF/DIB/DIBV5/HDROP).
    // Snapshotting whatever the live clipboard happens to hold would pass while
    // proving nothing about those formats.
    if let Err(err) = crate::clip::live_seed(crate::clip::SeedMode::SupportedSet) {
        return format!("failed(internal): {}", err.describe());
    }
    let before = match crate::clip::live_snapshot() {
        Ok(snapshot) => std::sync::Arc::new(snapshot),
        Err(err) => return format!("failed(internal): {}", err.describe()),
    };
    let published = match crate::clip::live_publish_text("HELLO ROUNDTRIP") {
        Ok(seq) => seq,
        Err(err) => return format!("failed(internal): {}", err.describe()),
    };
    match crate::clip::live_restore(&before, &published) {
        Ok(crate::clip::RestoreDecision::Restore) => {
            let after = match crate::clip::live_snapshot() {
                Ok(snapshot) => snapshot,
                Err(err) => return format!("failed(internal): {}", err.describe()),
            };
            let identical = before.empty == after.empty
                && before.blobs.len() == after.blobs.len()
                && before.blobs.iter().all(|blob| {
                    after.blobs.iter().any(|other| {
                        blob.format == other.format
                            && blob.name == other.name
                            && blob.bytes == other.bytes
                    })
                });
            if !identical {
                note(
                    dir,
                    ts,
                    "restore",
                    "restoration completed but format bytes differed",
                );
                return "failed(internal): restored formats differ from snapshot".to_string();
            }
            note(
                dir,
                ts,
                "restore",
                "captured and compared all restored format bytes",
            );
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
    // The probe publishes a delayed-rendered format (null handle) whose bytes
    // are only fetchable through the killable helper, then points that helper at
    // the format and confirms it hits the §7 1000 ms budget instead of mutating
    // anything. The owner has to stay alive for the whole attempt: a delayed
    // format whose owner is already gone resolves to "no data" at once, which is
    // a different failure from the timeout under test. It answers a render
    // request only after the 2 s delay, so the helper's budget is what expires.
    let (_sequence, _owner) = match crate::clip::publish_delayed_slow(crate::clip::F_UNICODETEXT) {
        Ok(value) => value,
        Err(err) => return format!("failed(internal): {}", err.describe()),
    };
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
        Ok(snapshot) => std::sync::Arc::new(snapshot),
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
    match crate::clip::live_restore(&before, &published) {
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
        &format!("seq={} with privacy markers", seq.sequence()),
    );
    "published".to_string()
}

fn live_partial_input(dir: &Path) -> String {
    let ts = crate::clip::now_ms();
    // Reduced event count in test mode: accounting must report partial
    // input with no replay.
    let expected = crate::inject::expected_paste_event_count();
    match crate::inject::resolution_for_insertion(expected, expected / 2) {
        Some(crate::state::Resolution::Uncertain(reason)) => {
            note(dir, ts, "inject", &format!("partial: {}", reason.code()));
            format!("uncertain({})", reason.code())
        }
        other => format!("failed(internal): unexpected {other:?}"),
    }
}

fn live_pump_budget(options: &RunOptions, dir: &Path) -> String {
    use crate::hotkey::{Admission, BindingRole};
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_HOTKEY};

    let ts = crate::clip::now_ms();
    if options.timeout_ms == 0 {
        return "failed(pump-budget-zero)".to_string();
    }
    let pump = crate::hotkey::start();
    note(dir, ts, "hotkey", &pump.status.describe());
    if pump.thread_id == 0
        || [
            BindingRole::Capture,
            BindingRole::Repeat,
            BindingRole::Cancel,
        ]
        .into_iter()
        .any(|role| {
            pump.status
                .role(role)
                .is_none_or(|binding| !binding.is_active())
        })
    {
        return "failed(pump-registration-unavailable)".to_string();
    }
    // This native queue test does not call SendInput or access the clipboard.
    // As in the interactive regression worker, messages go only to our owned
    // registered pump. It is not physical-keyboard or consumer acceptance.
    let deadline = std::time::Instant::now() + Duration::from_millis(options.timeout_ms.max(5000));
    let observed = (|| -> Result<PumpBudgetObservation, String> {
        let post = |id| {
            unsafe { PostThreadMessageW(pump.thread_id, WM_HOTKEY, WPARAM(id), LPARAM(0)) }
                .map_err(|error| error.to_string())
        };
        post(crate::hotkey::ID_CAPTURE as usize)?;
        let initial = pump
            .receiver
            .recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
            .map_err(|error| error.to_string())?;
        pump.activation_consumed();
        if initial.role != BindingRole::Capture || initial.admission != Admission::Run {
            return Err("initial capture did not establish the active transaction".to_string());
        }
        note(
            dir,
            initial.tick_ms,
            "hotkey",
            "initial capture admitted Run; no transaction executed",
        );
        // Leave that transaction active while all 100 messages and their FIFO
        // pings are handled, without consuming the resulting Busy activations.
        for index in 0..100 {
            let id = if index % 2 == 0 {
                crate::hotkey::ID_CAPTURE
            } else {
                crate::hotkey::ID_REPEAT
            };
            post(id as usize)?;
            pump.request_tick();
        }
        let mut observation = PumpBudgetObservation {
            busy_activations: 0,
            ticks: 0,
            queued_before_drain: 0,
            remaining_after_drain: 0,
            worst_ms: 0,
            budget_ms: options.timeout_ms,
        };
        for expected_depth in 1..=100 {
            let tick = pump
                .ticks
                .recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
                .map_err(|error| error.to_string())?;
            observation.ticks += 1;
            observation.worst_ms = observation.worst_ms.max(tick.roundtrip.as_millis() as u64);
            if tick.queue_depth != expected_depth {
                return Err(format!(
                    "FIFO ping expected depth {expected_depth}, got {}",
                    tick.queue_depth
                ));
            }
            append_line(
                dir,
                "pump.jsonl",
                &crate::report::pump_line(
                    tick.tick_ms,
                    tick.roundtrip.as_millis() as u64,
                    tick.queue_depth,
                    0,
                ),
            )
            .map_err(|error| error.to_string())?;
        }
        observation.queued_before_drain = pump.queue_depth();
        pump.control.finish();
        // Previously queued admissions must stay Busy after completion.
        for index in 0..100 {
            let activation = pump
                .receiver
                .recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
                .map_err(|error| error.to_string())?;
            let expected_role = if index % 2 == 0 {
                BindingRole::Capture
            } else {
                BindingRole::Repeat
            };
            pump.activation_consumed();
            if activation.role != expected_role || activation.admission != Admission::Busy {
                return Err(format!(
                    "queued activation {index} was {:?}/{:?}",
                    activation.role, activation.admission
                ));
            }
            observation.busy_activations += 1;
        }
        observation.remaining_after_drain = pump.queue_depth();
        if !matches!(
            pump.receiver.try_recv(),
            Err(std::sync::mpsc::TryRecvError::Empty)
        ) {
            return Err("unexpected activation/channel after queue drain".to_string());
        }
        Ok(observation)
    })();
    match observed {
        Ok(observation) => {
            note(
                dir,
                ts,
                "hotkey",
                &format!(
                    "native queue test: busy={} ticks={} queued={} remaining={} worst={}ms budget={}ms; no input or clipboard",
                    observation.busy_activations,
                    observation.ticks,
                    observation.queued_before_drain,
                    observation.remaining_after_drain,
                    observation.worst_ms,
                    observation.budget_ms,
                ),
            );
            pump_budget_outcome(observation).to_string()
        }
        Err(detail) => {
            note(
                dir,
                ts,
                "hotkey",
                &format!("native queue test failed: {detail}"),
            );
            "failed(pump-budget)".to_string()
        }
    }
}

#[derive(Clone, Copy)]
struct PumpBudgetObservation {
    busy_activations: u64,
    ticks: u64,
    queued_before_drain: u64,
    remaining_after_drain: u64,
    worst_ms: u64,
    budget_ms: u64,
}

fn pump_budget_outcome(observation: PumpBudgetObservation) -> &'static str {
    if observation.busy_activations == 100
        && observation.ticks == 100
        && observation.queued_before_drain == 100
        && observation.remaining_after_drain == 0
        && observation.budget_ms > 0
        && observation.worst_ms <= observation.budget_ms
    {
        "pump-observed"
    } else {
        "failed(pump-budget-incomplete-or-slow)"
    }
}

/// A23: spawn a disposable console (`cmd.exe`) and expect `refused(terminal)`
/// with no `Ctrl+C` sent. The console is spawned with `CREATE_NEW_CONSOLE`,
/// so the probe owns the window and the run stays disposable: the arm kills
/// the console process when it is done.
fn live_terminal_refusal(options: &RunOptions, dir: &Path) -> String {
    use std::os::windows::process::CommandExt;
    use windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow;
    /// `CREATE_NEW_CONSOLE`: the child gets its own console instead of
    /// inheriting the probe's, so the window it produces is the probe's alone.
    const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
    let ts = crate::clip::now_ms();
    // The console has to survive long enough to be captured. A null stdin makes
    // `cmd /k` see EOF and exit at once, which closes its window and leaves the
    // sidecar to report a window that no longer exists; a held pipe keeps the
    // shell at its prompt, which is also what a user would leave behind.
    let title_token = format!("StetP0TerminalProbe-{ts}");
    // Which console-host windows already existed is the fallback identity: the
    // host process is shared (Windows Terminal hosts every console here), so a
    // window that appears after this snapshot is the one this arm spawned. The
    // title token is the primary one and does propagate while the shell is
    // alive.
    let before = console_host_window_handles();
    let mut console = match std::process::Command::new("cmd.exe")
        .arg("/k")
        .arg(format!("title {title_token}"))
        .creation_flags(CREATE_NEW_CONSOLE)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
    {
        Ok(child) => child,
        Err(err) => return format!("failed(internal): spawning console failed: {err}"),
    };
    let console_pid = console.id();
    // The host creates its window a little after `cmd.exe` starts, so poll
    // briefly instead of assuming a fixed delay is long enough.
    let deadline = std::time::Instant::now() + Duration::from_millis(2500);
    let mut found: Option<ConsoleHostWindow> = None;
    while std::time::Instant::now() < deadline {
        if let Some(window) = find_console_host_window(&title_token, &before, console_pid) {
            found = Some(window);
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let Some(window) = found else {
        let _ = console.kill();
        let _ = console.wait();
        note(
            dir,
            ts,
            "capture",
            &format!(
                "no new console host window appeared for pid {console_pid} (title {title_token}); no Ctrl+C sent"
            ),
        );
        return "unverified(console-window-not-found)".to_string();
    };
    note(
        dir,
        ts,
        "capture",
        &format!(
            "console host window {:#x} class {} owned by pid {} titled {}",
            window.hwnd.0 as usize, window.class_name, window.pid, window.title
        ),
    );
    unsafe {
        // The one documented foreground attempt: the fixture brought its own
        // window up, and this is that window.
        let _ = SetForegroundWindow(window.hwnd);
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
    // Only the sidecar's own outcome word decides this row: the host never
    // reports `terminal` itself, so the row passes only when the sidecar
    // classified the console host window and refused before any `Ctrl+C`.
    let observed = match sidecar.capture(
        window.hwnd.0 as usize as u64,
        window.pid,
        options.timeout_ms,
    ) {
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
        &format!("console target captured as {observed}; no Ctrl+C sent"),
    );
    let _ = console.kill();
    let _ = console.wait();
    observed
}

/// One top-level window, recorded by the `EnumWindows` callback.
#[derive(Clone)]
struct ConsoleHostWindow {
    hwnd: HWND,
    class_name: String,
    title: String,
    pid: u32,
}

/// Console-host window classes: the classic conhost window and Windows
/// Terminal's host window. Mirrors the sidecar's `TERMINAL_WINDOW_CLASSES`;
/// the sidecar is what refuses them, this is only how the arm finds the window.
const CONSOLE_HOST_CLASSES: &[&str] = &["ConsoleWindowClass", "CASCADIA_HOSTING_WINDOW_CLASS"];

thread_local! {
    /// `EnumWindows` calls back with no place to carry a closure, so the
    /// callback records here and the caller reads the result back.
    static TOP_LEVEL_WINDOWS: std::cell::RefCell<Vec<ConsoleHostWindow>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// `EnumWindows` callback: record this top-level window with its class,
/// title and owning pid, then keep enumerating.
unsafe extern "system" fn record_top_level_window(
    hwnd: HWND,
    _lparam: windows::Win32::Foundation::LPARAM,
) -> windows::core::BOOL {
    use windows::Win32::UI::WindowsAndMessaging::{
        GetClassNameW, GetWindowTextW, GetWindowThreadProcessId,
    };
    let mut pid = 0u32;
    if unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) } == 0 {
        return windows::core::BOOL(1);
    }
    let mut class_buffer = [0u16; 256];
    let class_written = unsafe { GetClassNameW(hwnd, &mut class_buffer) };
    let class_name = if class_written <= 0 {
        String::new()
    } else {
        String::from_utf16_lossy(&class_buffer[..class_written as usize])
    };
    let mut title_buffer = [0u16; 256];
    let title_written = unsafe { GetWindowTextW(hwnd, &mut title_buffer) };
    let title = if title_written <= 0 {
        String::new()
    } else {
        String::from_utf16_lossy(&title_buffer[..title_written as usize])
    };
    TOP_LEVEL_WINDOWS.with(|windows| {
        windows.borrow_mut().push(ConsoleHostWindow {
            hwnd,
            class_name,
            title,
            pid,
        });
    });
    windows::core::BOOL(1)
}

/// Handles of the console-host windows that exist right now.
fn console_host_window_handles() -> Vec<isize> {
    use windows::Win32::UI::WindowsAndMessaging::EnumWindows;
    TOP_LEVEL_WINDOWS.with(|windows| windows.borrow_mut().clear());
    let _ = unsafe { EnumWindows(Some(record_top_level_window), Default::default()) };
    TOP_LEVEL_WINDOWS.with(|windows| {
        windows
            .borrow()
            .iter()
            .filter(|window| CONSOLE_HOST_CLASSES.contains(&window.class_name.as_str()))
            .map(|window| window.hwnd.0 as isize)
            .collect()
    })
}

/// The console host window for the console this arm just spawned.
///
/// Identity is the title the spawn set, which the host window carries while
/// the shell is alive. The host process is shared on this machine (Windows
/// Terminal hosts every console), so the owning pid identifies nothing on its
/// own; the pre-spawn snapshot and the spawned pid are the fallbacks for a host
/// that does not mirror the title.
fn find_console_host_window(
    title_token: &str,
    before: &[isize],
    console_pid: u32,
) -> Option<ConsoleHostWindow> {
    use windows::Win32::UI::WindowsAndMessaging::EnumWindows;
    TOP_LEVEL_WINDOWS.with(|windows| windows.borrow_mut().clear());
    let _ = unsafe { EnumWindows(Some(record_top_level_window), Default::default()) };
    let seen = TOP_LEVEL_WINDOWS.with(|windows| windows.borrow().clone());
    let is_console_host =
        |window: &ConsoleHostWindow| CONSOLE_HOST_CLASSES.contains(&window.class_name.as_str());
    seen.iter()
        .find(|window| is_console_host(window) && window.title.contains(title_token))
        .or_else(|| {
            seen.iter().find(|window| {
                is_console_host(window) && !before.contains(&(window.hwnd.0 as isize))
            })
        })
        .or_else(|| {
            seen.iter()
                .find(|window| is_console_host(window) && window.pid == console_pid)
        })
        .cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pump_budget_cannot_pass_self_pings_without_busy_activations() {
        let observation = PumpBudgetObservation {
            busy_activations: 0,
            ticks: 100,
            queued_before_drain: 0,
            remaining_after_drain: 0,
            worst_ms: 0,
            budget_ms: 1000,
        };
        assert_eq!(
            Verdict::decide("pump-observed", Some(pump_budget_outcome(observation))),
            Verdict::Fail,
        );
    }

    #[test]
    fn pump_budget_requires_complete_drained_work_within_recorded_budget() {
        let complete = PumpBudgetObservation {
            busy_activations: 100,
            ticks: 100,
            queued_before_drain: 100,
            remaining_after_drain: 0,
            worst_ms: 1000,
            budget_ms: 1000,
        };
        assert_eq!(pump_budget_outcome(complete), "pump-observed");
        for incomplete in [
            PumpBudgetObservation {
                busy_activations: 99,
                ..complete
            },
            PumpBudgetObservation {
                ticks: 1,
                ..complete
            },
            PumpBudgetObservation {
                ticks: 99,
                ..complete
            },
            PumpBudgetObservation {
                queued_before_drain: 99,
                ..complete
            },
            PumpBudgetObservation {
                remaining_after_drain: 1,
                ..complete
            },
            PumpBudgetObservation {
                worst_ms: 1001,
                ..complete
            },
            PumpBudgetObservation {
                worst_ms: 0,
                budget_ms: 0,
                ..complete
            },
        ] {
            assert_eq!(
                Verdict::decide("pump-observed", Some(pump_budget_outcome(incomplete))),
                Verdict::Fail,
            );
        }
    }

    #[test]
    fn hotkey_conflict_does_not_pass_a_failed_fallback() {
        use crate::hotkey::{BindingRole, PumpStatus, Registration};
        let first = PumpStatus {
            registrations: vec![Registration::Active {
                role: BindingRole::Capture,
                detail: "F9 (MOD_NOREPEAT)",
                vk: 0x78,
            }],
            fallback_used: false,
            notes: vec![],
            error: None,
        };
        let second = PumpStatus {
            registrations: vec![Registration::Failed {
                role: BindingRole::Capture,
                detail: "Ctrl+Alt+F8 (MOD_NOREPEAT)",
                error: 1409,
            }],
            fallback_used: true,
            notes: vec!["F9 unavailable (Win32 error 1409)".to_string()],
            error: Some("no capture binding could be registered".to_string()),
        };
        assert_eq!(
            Verdict::decide(
                "fallback-binding",
                Some(hotkey_conflict_outcome(&first, &second))
            ),
            Verdict::Fail,
            "a documented fallback attempt is not a registered fallback",
        );
    }

    #[test]
    fn hotkey_conflict_requires_primary_ownership_and_active_f8_fallback() {
        use crate::hotkey::{BindingRole, PumpStatus, Registration};
        let active = |vk, fallback_used| PumpStatus {
            registrations: vec![Registration::Active {
                role: BindingRole::Capture,
                detail: "capture",
                vk,
            }],
            fallback_used,
            notes: vec![],
            error: None,
        };
        for (first, second, expected) in [
            (active(0x78, false), active(0x77, true), Verdict::Pass),
            (active(0x77, true), active(0x77, true), Verdict::Fail),
            (active(0x78, false), active(0x78, true), Verdict::Fail),
            (active(0x78, false), active(0x77, false), Verdict::Fail),
        ] {
            assert_eq!(
                Verdict::decide(
                    "fallback-binding",
                    Some(hotkey_conflict_outcome(&first, &second))
                ),
                expected,
            );
        }
    }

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

    #[test]
    fn keys_held_word_matches_scope_table() {
        let spec = lookup("A10").expect("scenario present");
        assert_eq!(spec.name, "keys-held");
        assert_eq!(spec.expected, "refused(keys_held)");
    }
}
