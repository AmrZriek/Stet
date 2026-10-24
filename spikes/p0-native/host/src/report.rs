//! Evidence writers for the §10 artifacts (`report.rs`).
//!
//! Every automatable scenario (A1–A23) writes the same five artifacts under
//! `evidence/p2-<utc-stamp>-<scenario>/`: `events.jsonl`, `clipboard.jsonl`,
//! `document.jsonl`, `pump.jsonl`, `summary.json`. The verdict is computed
//! from `expected` vs `observed` and is never upgraded by hand:
//! `unverified` means the required observation did not happen.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::json::Json;

/// `pass` | `fail` | `unverified`, per §10.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Pass,
    Fail,
    Unverified,
}

impl Verdict {
    pub fn code(self) -> &'static str {
        match self {
            Verdict::Pass => "pass",
            Verdict::Fail => "fail",
            Verdict::Unverified => "unverified",
        }
    }

    pub fn parse(word: &str) -> Option<Verdict> {
        Some(match word {
            "pass" => Verdict::Pass,
            "fail" => Verdict::Fail,
            "unverified" => Verdict::Unverified,
            _ => return None,
        })
    }

    /// Pure verdict decision: equality of the observed and expected outcome
    /// words is a pass; a missing observation is `unverified`, never a
    /// guess; anything else is a fail.
    pub fn decide(expected: &str, observed: Option<&str>) -> Verdict {
        match observed {
            None => Verdict::Unverified,
            Some(seen) if seen == expected => Verdict::Pass,
            Some(_) => Verdict::Fail,
        }
    }
}

/// One `summary.json` (§10).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    pub scenario: String,
    pub expected: String,
    pub observed: String,
    pub verdict: Verdict,
    pub budgets_ms: Vec<(String, u64)>,
    pub artifacts: Vec<String>,
}

impl Summary {
    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("scenario", Json::string(&self.scenario)),
            ("expected", Json::string(&self.expected)),
            ("observed", Json::string(&self.observed)),
            ("verdict", Json::string(self.verdict.code())),
            (
                "budget_ms",
                Json::Object(
                    self.budgets_ms
                        .iter()
                        .map(|(stage, ms)| {
                            (stage.clone(), Json::Int((*ms).min(i64::MAX as u64) as i64))
                        })
                        .collect(),
                ),
            ),
            (
                "artifacts",
                Json::Array(self.artifacts.iter().map(Json::string).collect()),
            ),
        ])
    }

    pub fn parse(value: &Json) -> Result<Summary, String> {
        let budgets = match value.get("budget_ms") {
            None | Some(Json::Null) => Vec::new(),
            Some(Json::Object(entries)) => entries
                .iter()
                .map(|(key, item)| {
                    item.as_i64()
                        .map(|ms| (key.clone(), ms.max(0) as u64))
                        .ok_or_else(|| "budget_ms entry is not an integer".to_string())
                })
                .collect::<Result<Vec<(String, u64)>, String>>()?,
            Some(_) => return Err("budget_ms is not an object".to_string()),
        };
        let artifacts = match value.get("artifacts") {
            None | Some(Json::Null) => Vec::new(),
            Some(Json::Array(items)) => items
                .iter()
                .map(|item| {
                    item.as_str()
                        .map(str::to_string)
                        .ok_or_else(|| "artifacts entry is not a string".to_string())
                })
                .collect::<Result<Vec<String>, String>>()?,
            Some(_) => return Err("artifacts is not an array".to_string()),
        };
        Ok(Summary {
            scenario: value.require_str("scenario")?.to_string(),
            expected: value.require_str("expected")?.to_string(),
            observed: value.require_str("observed")?.to_string(),
            verdict: Verdict::parse(value.require_str("verdict")?)
                .ok_or_else(|| "unknown verdict".to_string())?,
            budgets_ms: budgets,
            artifacts,
        })
    }
}

/// Append one JSON line to `dir/<file>`, creating the directory.
pub fn append_line(dir: &Path, file: &str, value: &Json) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    let mut handle = OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join(file))?;
    writeln!(handle, "{}", value.to_line())?;
    Ok(())
}

/// The §10 artifacts a run directory actually holds, plus `summary.json`
/// (written immediately after this list is built). A row that never touched the
/// clipboard must not advertise a `clipboard.jsonl`: an artifacts list is a
/// claim about evidence, not a template.
pub fn artifacts_present(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .filter_map(|entry| {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    name.ends_with(".jsonl").then_some(name)
                })
                .collect()
        })
        .unwrap_or_default();
    names.push("summary.json".to_string());
    names.sort();
    names.dedup();
    names
}

/// Overwrite `dir/<file>` with `value` serialized as one line.
pub fn write_summary(dir: &Path, summary: &Summary) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    fs::write(dir.join("summary.json"), summary.to_json().to_line() + "\n")?;
    Ok(())
}

/// One `events.jsonl` row (§10).
pub fn event_line(ts_ms: u64, stage: &str, detail: &str, budget_ms: u64, notes: &str) -> Json {
    Json::object(vec![
        ("ts_ms", Json::Int(ts_ms.min(i64::MAX as u64) as i64)),
        ("stage", Json::string(stage)),
        ("detail", Json::string(detail)),
        (
            "budget_ms",
            Json::Int(budget_ms.min(i64::MAX as u64) as i64),
        ),
        ("notes", Json::string(notes)),
    ])
}

/// One `clipboard.jsonl` row (§10).
pub fn clipboard_line(
    ts_ms: u64,
    phase: &str,
    seq: u32,
    formats: &[(String, u32, usize, String, String)],
    outcome: &str,
) -> Json {
    Json::object(vec![
        ("ts_ms", Json::Int(ts_ms.min(i64::MAX as u64) as i64)),
        ("phase", Json::string(phase)),
        ("seq", Json::Int(i64::from(seq))),
        (
            "formats",
            Json::Array(
                formats
                    .iter()
                    .map(|(name, id, size, sha, head)| {
                        Json::object(vec![
                            ("name", Json::string(name)),
                            ("id", Json::Int(i64::from(*id))),
                            ("size", Json::Int((*size).min(i64::MAX as usize) as i64)),
                            ("sha256", Json::string(sha)),
                            ("head_hex", Json::string(head)),
                        ])
                    })
                    .collect(),
            ),
        ),
        ("outcome", Json::string(outcome)),
    ])
}

/// One `document.jsonl` row (§10).
pub fn document_line(
    ts_ms: u64,
    phase: &str,
    source: &str,
    utf8_len: usize,
    sha256: &str,
    expected_sha256: &str,
    matched: bool,
) -> Json {
    Json::object(vec![
        ("ts_ms", Json::Int(ts_ms.min(i64::MAX as u64) as i64)),
        ("phase", Json::string(phase)),
        ("source", Json::string(source)),
        (
            "utf8_len",
            Json::Int(utf8_len.min(i64::MAX as usize) as i64),
        ),
        ("sha256", Json::string(sha256)),
        ("expected_sha256", Json::string(expected_sha256)),
        ("match", Json::Bool(matched)),
    ])
}

/// One `pump.jsonl` row (§10).
pub fn pump_line(ts_ms: u64, roundtrip_ms: u64, queue_depth: u64, ui_thread_ms: u64) -> Json {
    Json::object(vec![
        ("ts_ms", Json::Int(ts_ms.min(i64::MAX as u64) as i64)),
        (
            "pump_roundtrip_ms",
            Json::Int(roundtrip_ms.min(i64::MAX as u64) as i64),
        ),
        (
            "queue_depth",
            Json::Int(queue_depth.min(i64::MAX as u64) as i64),
        ),
        (
            "ui_thread_ms",
            Json::Int(ui_thread_ms.min(i64::MAX as u64) as i64),
        ),
    ])
}

/// UTC-stamp directory for one scenario run:
/// `evidence/p2-<unix-secs>-<scenario>/`.
pub fn evidence_dir(base: &Path, scenario: &str, stamp_secs: u64) -> PathBuf {
    base.join(format!("p2-{stamp_secs}-{scenario}"))
}

/// Seconds since the UNIX epoch (evidence stamp only, never a deadline).
pub fn stamp_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verdict_is_never_upgraded() {
        assert_eq!(Verdict::decide("verified", Some("verified")), Verdict::Pass);
        assert_eq!(
            Verdict::decide("verified", Some("uncertain(x)")),
            Verdict::Fail
        );
        assert_eq!(Verdict::decide("verified", None), Verdict::Unverified);
    }

    #[test]
    fn summary_round_trip() {
        let summary = Summary {
            scenario: "A1".to_string(),
            expected: "verified".to_string(),
            observed: "verified".to_string(),
            verdict: Verdict::Pass,
            budgets_ms: vec![("capture".to_string(), 250)],
            artifacts: vec!["events.jsonl".to_string(), "summary.json".to_string()],
        };
        let line = summary.to_json().to_line();
        let parsed = Summary::parse(&crate::json::parse(&line).expect("valid json"))
            .expect("summary parses");
        assert_eq!(parsed, summary);
        assert!(Verdict::parse("bogus").is_none());
    }

    #[test]
    fn evidence_rows_serialize() {
        let event = event_line(1, "capture", "ok", 250, "");
        assert!(event.to_line().contains("\"stage\":\"capture\""));
        let doc = document_line(1, "after", "uia", 11, "aa", "aa", true);
        assert!(doc.to_line().contains("\"match\":true"));
        let pump = pump_line(1, 2, 0, 1);
        assert!(pump.to_line().contains("\"queue_depth\":0"));
        let clip = clipboard_line(1, "publish", 9, &[], "published");
        assert!(clip.to_line().contains("\"seq\":9"));
    }
}
