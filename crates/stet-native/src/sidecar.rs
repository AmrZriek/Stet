//! Client for the windowless MTA UIA sidecar (§8, §9.1).
//!
//! The shared launcher uses suspended `CreateProcessW`, a kill-on-close job
//! before resume, and an explicit STARTUPINFOEXW handle list containing only
//! the three child pipe ends. Parent ends are non-inheritable. Frames are one
//! JSON object per line, ≤1 MiB, parsed strictly by [`crate::json`]; a
//! malformed frame is a loud [`SidecarError::Protocol`], never a guess.
//!
//! Deadlines (§8): the first-response budget is 250 ms, applied to the
//! readiness `ping`; every later request carries its own budget. A request
//! that exceeds its budget gets the child killed and restarted, up to
//! `MAX_RESTARTS_PER_LIFETIME` times, after which the client reports
//! `refused(hung_broker)`.

use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::process::Child;
use windows::Win32::Foundation::WAIT_OBJECT_0;
use windows::Win32::System::Threading::WaitForSingleObject;

use crate::json::Json;
use crate::state::CaptureOutcome;
use crate::token::{CaptureMethod, SelectionRange};

/// §9.1: one JSON object per line, ≤1 MiB.
pub const MAX_LINE_BYTES: usize = 1024 * 1024;

/// Complete-document evidence limit in UTF-16 units, shared by the wire contract.
pub const MAX_DOCUMENT_UNITS: usize = 65_536;

/// §8: the sidecar's first-response budget.
pub const FIRST_RESPONSE_BUDGET_MS: u64 = 250;

/// Bounded startup readiness warmup retries across cold CRT/COM init (N-2).
pub const STARTUP_WARMUP_PINGS: u32 = 3;
pub const STARTUP_WARMUP_BUDGET_MS: u64 = 1_000;

/// §8: at most three restarts per process lifetime (the probe's lifetime,
/// not the child's), then `refused(hung_broker)`.
pub const MAX_RESTARTS_PER_LIFETIME: u32 = 3;

/// Default per-request budget for capture/read_back once the child has shown
/// itself responsive. The scenarios pass explicit values; this is the floor.
pub const DEFAULT_REQUEST_BUDGET_MS: u64 = 1000;

/// Every failure this client can produce, each with a stable code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SidecarError {
    /// The child could not be started at all.
    Spawn(String),
    /// The child did not answer within the request's budget.
    Timeout { op: String, budget_ms: u64 },
    /// The restart budget is exhausted: `refused(hung_broker)`.
    HungBroker { restarts: u32 },
    /// §9.1 violation (bad frame, unknown id, duplicate response, oversize).
    Protocol(String),
    /// Pipe read/write failure.
    Io(String),
    /// The client has been shut down.
    NotRunning,
    /// The child answered `ok:false`; `code` is its error code.
    Remote {
        code: String,
        detail: Option<String>,
    },
    /// An unknown `outcome` word was returned (strict parse).
    UnknownOutcome(String),
}

impl SidecarError {
    pub fn code(&self) -> &'static str {
        match self {
            SidecarError::Spawn(_) => "sidecar_spawn_failed",
            SidecarError::Timeout { .. } => "timeout",
            SidecarError::HungBroker { .. } => "hung_broker",
            SidecarError::Protocol(_) => "protocol",
            SidecarError::Io(_) => "io",
            SidecarError::NotRunning => "not_running",
            SidecarError::Remote { .. } => "remote_error",
            SidecarError::UnknownOutcome(_) => "unknown_outcome",
        }
    }

    pub fn describe(&self) -> String {
        match self {
            SidecarError::Spawn(detail) => format!("sidecar spawn failed: {detail}"),
            SidecarError::Timeout { op, budget_ms } => {
                format!("sidecar `{op}` exceeded its {budget_ms} ms budget")
            }
            SidecarError::HungBroker { restarts } => {
                format!("sidecar unresponsive after {restarts} restarts; refusing as hung_broker")
            }
            SidecarError::Protocol(detail) => format!("sidecar protocol violation: {detail}"),
            SidecarError::Io(detail) => format!("sidecar pipe failure: {detail}"),
            SidecarError::NotRunning => "sidecar client is shut down".to_string(),
            SidecarError::Remote { code, detail } => match detail {
                Some(detail) => format!("sidecar error {code}: {detail}"),
                None => format!("sidecar error {code}"),
            },
            SidecarError::UnknownOutcome(word) => {
                format!("sidecar returned unknown outcome `{word}`")
            }
        }
    }
}

impl std::fmt::Display for SidecarError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.describe())
    }
}

impl std::error::Error for SidecarError {}

/// Restart accounting (§8). One instance per client lifetime.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RestartBudget {
    used: u32,
}

impl RestartBudget {
    pub fn used(&self) -> u32 {
        self.used
    }

    pub fn can_restart(&self) -> bool {
        self.used < MAX_RESTARTS_PER_LIFETIME
    }

    /// Consume one restart, or report exhaustion.
    pub fn record_restart(&mut self) -> Result<u32, SidecarError> {
        if !self.can_restart() {
            return Err(SidecarError::HungBroker {
                restarts: self.used,
            });
        }
        self.used += 1;
        Ok(self.used)
    }
}

/// A per-request deadline (§8: "caller deadlines").
#[derive(Clone, Copy, Debug)]
pub struct Deadline {
    end: Instant,
    budget: Duration,
}

impl Deadline {
    pub fn after(budget: Duration) -> Deadline {
        Deadline {
            end: Instant::now() + budget,
            budget,
        }
    }

    pub fn budget_ms(&self) -> u64 {
        self.budget.as_millis() as u64
    }

    /// Milliseconds left, saturating at 0 once expired.
    pub fn remaining_ms(&self) -> u64 {
        self.end
            .saturating_duration_since(Instant::now())
            .as_millis() as u64
    }

    pub fn expired(&self) -> bool {
        Instant::now() >= self.end
    }

    /// The wait to use for a blocking receive; `recv_timeout` needs a
    /// nonzero duration to distinguish "nothing yet" from "disconnected".
    pub fn recv_timeout(&self) -> Duration {
        let remaining = self.remaining_ms();
        Duration::from_millis(remaining.max(1))
    }
}

/// Split a byte buffer into complete newline-terminated frames.
///
/// Returns the frames plus the unconsumed tail. A partial frame longer than
/// §9.1's 1 MiB cap is a protocol violation rather than a reason to grow the
/// buffer without bound.
pub fn split_frames(buffer: &[u8]) -> Result<(Vec<&[u8]>, &[u8]), SidecarError> {
    let mut frames = Vec::new();
    let mut start = 0usize;
    for (index, byte) in buffer.iter().enumerate() {
        if *byte == b'\n' {
            let mut frame = &buffer[start..index];
            if frame.last() == Some(&b'\r') {
                frame = &frame[..frame.len() - 1];
            }
            frames.push(frame);
            start = index + 1;
        }
    }
    let tail = &buffer[start..];
    if tail.len() > MAX_LINE_BYTES {
        return Err(SidecarError::Protocol(format!(
            "unterminated frame of {} bytes exceeds the {MAX_LINE_BYTES} byte limit",
            tail.len()
        )));
    }
    if frames.iter().any(|frame| frame.len() > MAX_LINE_BYTES) {
        return Err(SidecarError::Protocol(format!(
            "frame exceeds the {MAX_LINE_BYTES} byte limit"
        )));
    }
    Ok((frames, tail))
}

/// One parsed §9.1 response line.
#[derive(Clone, Debug, PartialEq)]
pub struct SidecarFrame {
    pub id: u64,
    pub ok: bool,
    pub outcome: Option<CaptureOutcome>,
    pub error: Option<String>,
    pub detail: Option<String>,
    pub data: Option<Json>,
}

/// Parse and validate a response line without correlating its id: the
/// routing table decides which request a frame belongs to, so an unknown id
/// is reported there.
///
/// Strict by design: a missing `id`/`ok`, a non-bool `ok`, an unknown
/// `outcome` word, or an oversize line is [`SidecarError::Protocol`].
pub fn parse_frame(line: &str) -> Result<SidecarFrame, SidecarError> {
    if line.len() > MAX_LINE_BYTES {
        return Err(SidecarError::Protocol(format!(
            "response of {} bytes exceeds the {MAX_LINE_BYTES} byte limit",
            line.len()
        )));
    }
    let value = crate::json::parse(line)
        .map_err(|err| SidecarError::Protocol(format!("malformed response line: {err}")))?;
    let id = value.require_u64("id").map_err(SidecarError::Protocol)?;
    let ok = value.require_bool("ok").map_err(SidecarError::Protocol)?;
    let outcome = match value.get("outcome") {
        None | Some(Json::Null) => None,
        Some(Json::Str(word)) => Some(
            CaptureOutcome::parse(word)
                .ok_or_else(|| SidecarError::UnknownOutcome(word.clone()))?,
        ),
        Some(_) => {
            return Err(SidecarError::Protocol(
                "field `outcome` is not a string".to_string(),
            ));
        }
    };
    let error = match value.get("error") {
        None | Some(Json::Null) => None,
        Some(Json::Str(code)) => Some(code.clone()),
        Some(_) => {
            return Err(SidecarError::Protocol(
                "field `error` is not a string".to_string(),
            ));
        }
    };
    let detail = match value.get("detail") {
        None | Some(Json::Null) => None,
        Some(Json::Str(text)) => Some(text.clone()),
        Some(_) => {
            return Err(SidecarError::Protocol(
                "field `detail` is not a string".to_string(),
            ));
        }
    };
    let data = match value.get("data") {
        None | Some(Json::Null) => None,
        Some(other) => Some(other.clone()),
    };
    Ok(SidecarFrame {
        id,
        ok,
        outcome,
        error,
        detail,
        data,
    })
}

/// [`parse_frame`] plus the §9.1 id correlation check, for callers that know
/// which request the frame must answer.
pub fn parse_response(line: &str, expected_id: u64) -> Result<SidecarFrame, SidecarError> {
    let frame = parse_frame(line)?;
    if frame.id != expected_id {
        return Err(SidecarError::Protocol(format!(
            "response id {} does not match request id {expected_id}",
            frame.id
        )));
    }
    Ok(frame)
}

/// The §9.1 `data` object for a `selected` capture (identity fields are also
/// present for the refusal outcomes that carry an element).
#[derive(Clone, Debug, PartialEq)]
pub struct CaptureData {
    pub pid: u32,
    /// Owner of the verified top-level window, which can host another UIA process.
    pub window_pid: u32,
    pub hwnd: u64,
    pub element_runtime_id: Vec<i32>,
    pub control_type: String,
    pub class_name: String,
    pub name: String,
    pub automation_id: String,
    pub is_password: bool,
    pub selection_ranges: Vec<SelectionRange>,
    /// `None` when the sidecar refused to send an oversize selection
    /// (`truncated`), which is itself the evidence for that outcome.
    pub text: Option<String>,
    pub text_utf8_len: usize,
    pub text_sha256: String,
    pub capture_method: CaptureMethod,
    /// The whole target document when the sidecar obtained it whole; `None`
    /// on a refusal or an oversize document.
    pub document_text: Option<String>,
    /// True only when `document_text` is the whole document. A missing field
    /// parses as false: absence is never proof of completeness.
    pub document_complete: bool,
}

impl CaptureData {
    /// Parse strictly; any missing/wrongly typed §9.1 field is a protocol
    /// violation, because a half-read target token must never be trusted.
    pub fn parse(value: &Json) -> Result<CaptureData, SidecarError> {
        let protocol = |err: String| SidecarError::Protocol(err);
        let element_runtime_id = match value.get("element_runtime_id") {
            None | Some(Json::Null) => Vec::new(),
            Some(Json::Array(items)) => items
                .iter()
                .map(|item| {
                    item.as_i64()
                        .and_then(|i| i32::try_from(i).ok())
                        .ok_or_else(|| {
                            SidecarError::Protocol(
                                "element_runtime_id entry not an i32".to_string(),
                            )
                        })
                })
                .collect::<Result<Vec<i32>, SidecarError>>()?,
            Some(_) => {
                return Err(SidecarError::Protocol(
                    "element_runtime_id is not an array".to_string(),
                ));
            }
        };
        let selection_ranges = match value.get("selection_ranges") {
            None | Some(Json::Null) => Vec::new(),
            Some(Json::Array(items)) => items
                .iter()
                .map(|item| {
                    Ok(SelectionRange::new(
                        i32::try_from(
                            item.require("start")
                                .and_then(|v| {
                                    v.as_i64().ok_or_else(|| {
                                        "selection_ranges.start not an integer".to_string()
                                    })
                                })
                                .map_err(protocol)?,
                        )
                        .map_err(|_| {
                            SidecarError::Protocol("selection_ranges.start out of i32".to_string())
                        })?,
                        i32::try_from(
                            item.require("end")
                                .and_then(|v| {
                                    v.as_i64().ok_or_else(|| {
                                        "selection_ranges.end not an integer".to_string()
                                    })
                                })
                                .map_err(protocol)?,
                        )
                        .map_err(|_| {
                            SidecarError::Protocol("selection_ranges.end out of i32".to_string())
                        })?,
                    ))
                })
                .collect::<Result<Vec<SelectionRange>, SidecarError>>()?,
            Some(_) => {
                return Err(SidecarError::Protocol(
                    "selection_ranges is not an array".to_string(),
                ));
            }
        };
        let capture_method =
            CaptureMethod::parse(value.require_str("capture_method").map_err(protocol)?)
                .ok_or_else(|| SidecarError::Protocol("unknown capture_method".to_string()))?;
        let text = match value.get("text") {
            None | Some(Json::Null) => None,
            Some(Json::Str(text)) => Some(text.clone()),
            Some(_) => return Err(SidecarError::Protocol("text is not a string".to_string())),
        };
        let (document_text, document_complete, _) = parse_document_proof(value)?;
        let pid = value.require_u32("pid").map_err(protocol)?;
        let window_pid = if value.get("window_pid").is_some() {
            value.require_u32("window_pid").map_err(protocol)?
        } else {
            pid // Older sidecars accepted only same-process controls.
        };
        Ok(CaptureData {
            pid,
            window_pid,
            hwnd: value.require_u64("hwnd").map_err(protocol)?,
            element_runtime_id,
            control_type: value
                .require_str("control_type")
                .map_err(protocol)?
                .to_string(),
            class_name: value
                .require_str("class_name")
                .map_err(protocol)?
                .to_string(),
            name: value
                .get("name")
                .and_then(Json::as_str)
                .unwrap_or("")
                .to_string(),
            automation_id: value
                .get("automation_id")
                .and_then(Json::as_str)
                .unwrap_or("")
                .to_string(),
            is_password: value.require_bool("is_password").map_err(protocol)?,
            selection_ranges,
            text,
            text_utf8_len: value
                .get("text_utf8_len")
                .and_then(Json::as_i64)
                .unwrap_or(0)
                .max(0) as usize,
            text_sha256: value
                .get("text_sha256")
                .and_then(Json::as_str)
                .unwrap_or("")
                .to_string(),
            capture_method,
            document_text,
            document_complete,
        })
    }

    /// The control identity used by the §5 token.
    pub fn control_signature(&self) -> crate::token::ControlSignature {
        crate::token::ControlSignature::new(
            self.control_type.clone(),
            self.class_name.clone(),
            self.automation_id.clone(),
        )
    }

    /// Exactly one contiguous selected range, which is the only shape §4
    /// allows `selected` to have.
    pub fn single_range(&self) -> Option<SelectionRange> {
        match self.selection_ranges.as_slice() {
            [only] => Some(*only),
            _ => None,
        }
    }
}

/// A capture reply: the §4 outcome plus whatever data the sidecar supplied.
#[derive(Clone, Debug, PartialEq)]
pub struct CaptureReply {
    pub outcome: CaptureOutcome,
    pub data: Option<CaptureData>,
    /// Refusal metadata only; never selection or document authority.
    pub diagnostic: Option<Json>,
    pub error: Option<String>,
}

/// A `read_range` reply (§9.1).
#[derive(Clone, Debug, PartialEq)]
pub struct ReadRangeReply {
    pub text: Option<String>,
    pub text_utf8_len: usize,
    pub text_sha256: String,
    /// The child's own comparison against `expected_sha256`, when supplied.
    /// The host still compares the returned text itself.
    pub matches_expected: Option<bool>,
    /// Which path answered the read: `document_slice` for the whole-document
    /// text path, `value_pattern` for a value control.
    pub read_source: Option<String>,
    /// UTF-16 units in the returned text. Offsets are in units and
    /// `text_utf8_len` is in bytes, so a read of N units can legitimately be
    /// more than N bytes; without this the two counts get compared to each
    /// other and a correct read looks like a wrong span.
    pub text_units: Option<usize>,
    /// Total UTF-16 units in the document the read was sliced from.
    pub document_units_total: Option<usize>,
    /// The whole document when the sidecar obtained it whole; `None` on a
    /// refusal or an oversize document.
    pub document_text: Option<String>,
    /// True only when `document_text` is the whole document. A missing field
    /// parses as false: absence is never proof of completeness.
    pub document_complete: bool,
    /// Runtime id of the element the read came from; empty when unavailable.
    /// The parent compares it before trusting a complete-document readback, so
    /// an unavailable id refuses conservatively.
    pub element_runtime_id: Vec<i32>,
    /// Control signature of the element the read came from; `None` when any of
    /// its three identity fields is missing. The parent refuses a
    /// complete-document readback whose signature is absent.
    pub control_signature: Option<crate::token::ControlSignature>,
}

impl ReadRangeReply {
    pub fn parse(data: &Json) -> Result<ReadRangeReply, SidecarError> {
        let text = match data.get("text") {
            None | Some(Json::Null) => None,
            Some(Json::Str(text)) => Some(text.clone()),
            Some(_) => return Err(SidecarError::Protocol("text is not a string".to_string())),
        };
        let (document_text, document_complete, document_units_total) = parse_document_proof(data)?;
        let element_runtime_id = match data.get("element_runtime_id") {
            None | Some(Json::Null) => Vec::new(),
            Some(Json::Array(items)) => items
                .iter()
                .map(|item| {
                    item.as_i64()
                        .and_then(|i| i32::try_from(i).ok())
                        .ok_or_else(|| {
                            SidecarError::Protocol(
                                "element_runtime_id entry not an i32".to_string(),
                            )
                        })
                })
                .collect::<Result<Vec<i32>, SidecarError>>()?,
            Some(_) => {
                return Err(SidecarError::Protocol(
                    "element_runtime_id is not an array".to_string(),
                ));
            }
        };
        let identity_field = |name: &str| -> Result<Option<String>, SidecarError> {
            match data.get(name) {
                None | Some(Json::Null) => Ok(None),
                Some(Json::Str(value)) => Ok(Some(value.clone())),
                Some(_) => Err(SidecarError::Protocol(format!("{name} is not a string"))),
            }
        };
        let control_signature = match (
            identity_field("control_type")?,
            identity_field("class_name")?,
            identity_field("automation_id")?,
        ) {
            (Some(control_type), Some(class_name), Some(automation_id)) => Some(
                crate::token::ControlSignature::new(control_type, class_name, automation_id),
            ),
            _ => None,
        };
        Ok(ReadRangeReply {
            text,
            text_utf8_len: data
                .get("text_utf8_len")
                .and_then(Json::as_i64)
                .unwrap_or(0)
                .max(0) as usize,
            text_sha256: data
                .get("text_sha256")
                .and_then(Json::as_str)
                .unwrap_or("")
                .to_string(),
            matches_expected: match data.get("matches_expected") {
                None | Some(Json::Null) => None,
                Some(Json::Bool(value)) => Some(*value),
                Some(_) => {
                    return Err(SidecarError::Protocol(
                        "matches_expected is not a bool".to_string(),
                    ));
                }
            },
            read_source: data
                .get("read_source")
                .and_then(Json::as_str)
                .map(str::to_string),
            text_units: optional_count(data, "text_units")?,
            document_units_total,
            document_text,
            document_complete,
            element_runtime_id,
            control_signature,
        })
    }

    /// Does the observed text equal what injection intended to write? The
    /// comparison is on the text, not on the child's own verdict.
    pub fn equals(&self, expected: &str) -> bool {
        self.text.as_deref() == Some(expected)
    }
}

/// Interpret a frame as a capture reply, mapping a transport error into the
/// §4 taxonomy where the sidecar's code says so.
pub fn capture_reply(frame: SidecarFrame) -> Result<CaptureReply, SidecarError> {
    if !frame.ok {
        let code = frame.error.clone().unwrap_or_default();
        if let Some(outcome) = outcome_for_error_code(&code) {
            return Ok(CaptureReply {
                outcome,
                data: None,
                diagnostic: frame.data.as_ref().and_then(capture_diagnostic),
                error: Some(code),
            });
        }
        return Err(SidecarError::Remote {
            code,
            detail: frame.detail,
        });
    }
    let outcome = frame
        .outcome
        .ok_or_else(|| SidecarError::Protocol("successful reply without `outcome`".to_string()))?;
    // §9.1 gives the full capture payload to `selected`. A refusal carries the
    // evidence the child actually had (window, pattern, detail) and must not be
    // rejected for omitting fields the contract only requires on success.
    let data = match (outcome, frame.data.as_ref()) {
        (CaptureOutcome::Selected, Some(data)) => {
            let data = CaptureData::parse(data)?;
            // A selection is only useful for an edit when the whole document
            // it sits in came with it; anything else is a capped prefix.
            if !data.document_complete {
                return Err(SidecarError::Protocol(
                    "`selected` outcome without a complete document".to_string(),
                ));
            }
            Some(data)
        }
        (CaptureOutcome::Selected, None) => {
            return Err(SidecarError::Protocol(
                "`selected` outcome without data".to_string(),
            ));
        }
        _ => None,
    };
    Ok(CaptureReply {
        outcome,
        data,
        diagnostic: if outcome == CaptureOutcome::Selected {
            None
        } else {
            frame.data.as_ref().and_then(capture_diagnostic)
        },
        error: frame.error,
    })
}

/// Keep known identity/pattern metadata without logging text, names or ranges.
/// Nested metadata has one fixed level; it never becomes CaptureData.
fn capture_diagnostic(data: &Json) -> Option<Json> {
    let mut pairs = diagnostic_fields(data);
    for key in ["focused_element", "text_pattern_error"] {
        if let Some(nested) = data.get(key) {
            let fields = diagnostic_fields(nested);
            if !fields.is_empty() {
                pairs.push((key.to_string(), Json::Object(fields)));
            }
        }
    }
    (!pairs.is_empty()).then_some(Json::Object(pairs))
}

fn diagnostic_fields(data: &Json) -> Vec<(String, Json)> {
    data.as_object()
        .unwrap_or_default()
        .iter()
        .filter(|(key, value)| match (key.as_str(), value) {
            (
                "hwnd" | "pid" | "element_pid" | "control_type_id" | "deadline_remaining_ms",
                Json::Int(_),
            ) => true,
            (
                "control_type"
                | "class_name"
                | "automation_id"
                | "window_class"
                | "detail"
                | "stage"
                | "supported_selection"
                | "hresult",
                Json::Str(_),
            ) => true,
            ("is_password", Json::Bool(_)) => true,
            ("element_runtime_id", Json::Array(items)) => {
                items.iter().all(|item| matches!(item, Json::Int(_)))
            }
            _ => false,
        })
        .cloned()
        .collect()
}

/// The sidecar's `E_*` codes also carry the §4 outcome, so either channel
/// works (documented in §9.1: "the child never guesses").
pub fn outcome_for_error_code(code: &str) -> Option<CaptureOutcome> {
    Some(match code {
        "E_EMPTY_SELECTION" => CaptureOutcome::Empty,
        "E_NO_TEXT_PATTERN" => CaptureOutcome::Unsupported,
        "E_DEADLINE_EXCEEDED" => CaptureOutcome::Timeout,
        "E_AMBIGUOUS_RANGE" => CaptureOutcome::Ambiguous,
        "E_MULTIPLE_RANGES" => CaptureOutcome::MultipleRanges,
        "E_TRUNCATED" => CaptureOutcome::Truncated,
        "E_PROTECTED_FIELD" => CaptureOutcome::Protected,
        "E_ACCESS_DENIED" => CaptureOutcome::Denied,
        "E_TARGET_LOST" => CaptureOutcome::TargetLost,
        "E_ELEVATED_TARGET" | "E_ELEVATED" => CaptureOutcome::Elevated,
        "E_TERMINAL_TARGET" => CaptureOutcome::Terminal,
        _ => return None,
    })
}

/// Map a refusal `CaptureOutcome` onto the `E_*` code recognized by
/// [`outcome_for_error_code`].
pub fn error_code_for_outcome(outcome: CaptureOutcome) -> Option<&'static str> {
    Some(match outcome {
        CaptureOutcome::Selected => return None,
        CaptureOutcome::Empty => "E_EMPTY_SELECTION",
        CaptureOutcome::Unsupported => "E_NO_TEXT_PATTERN",
        CaptureOutcome::Timeout => "E_DEADLINE_EXCEEDED",
        CaptureOutcome::Ambiguous => "E_AMBIGUOUS_RANGE",
        CaptureOutcome::MultipleRanges => "E_MULTIPLE_RANGES",
        CaptureOutcome::Truncated => "E_TRUNCATED",
        CaptureOutcome::Protected => "E_PROTECTED_FIELD",
        CaptureOutcome::Denied => "E_ACCESS_DENIED",
        CaptureOutcome::TargetLost => "E_TARGET_LOST",
        CaptureOutcome::Elevated => "E_ELEVATED_TARGET",
        CaptureOutcome::Terminal => "E_TERMINAL_TARGET",
    })
}

/// Interpret a frame as a `read_range` reply for `range`.
///
/// Real `stet-v2-uia.exe` reports zero-length `read_range` queries (`0..0`
/// post-paste document readback) with `outcome: "empty"`, `error: "E_EMPTY_SELECTION"`,
/// and complete document data. That payload is parsed only when `range.start == range.end`;
/// non-empty range refusals and missing-data replies remain errors, and un-errored
/// non-`selected` outcomes map through [`error_code_for_outcome`].
pub fn read_range_reply(
    frame: SidecarFrame,
    range: SelectionRange,
) -> Result<ReadRangeReply, SidecarError> {
    let empty_range_document = frame.ok
        && range.start == range.end
        && frame.outcome == Some(CaptureOutcome::Empty)
        && matches!(frame.error.as_deref(), None | Some("E_EMPTY_SELECTION"))
        && frame.data.is_some();
    if !empty_range_document
        && (!frame.ok
            || frame
                .outcome
                .is_some_and(|outcome| outcome != CaptureOutcome::Selected)
            || frame.error.is_some())
    {
        let code = frame.error.unwrap_or_else(|| {
            frame
                .outcome
                .and_then(error_code_for_outcome)
                .map(str::to_owned)
                .unwrap_or_else(|| {
                    frame
                        .outcome
                        .map(|outcome| format!("OUTCOME_{}", outcome.code().to_ascii_uppercase()))
                        .unwrap_or_default()
                })
        });
        return Err(SidecarError::Remote {
            code,
            detail: frame.detail,
        });
    }
    match frame.data.as_ref() {
        Some(data) => ReadRangeReply::parse(data),
        None => Err(SidecarError::Protocol(
            "read_range reply without data".to_string(),
        )),
    }
}

/// The focused control's identity, including the runtime id §5 compares.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FocusedIdentity {
    pub signature: crate::token::ControlSignature,
    pub element_runtime_id: Vec<i32>,
}

/// Parse a `focused_signature` data object. A missing identity field refuses:
/// an incomplete identity cannot prove which control holds focus.
pub fn focused_identity(data: &Json) -> Option<FocusedIdentity> {
    let signature = crate::token::ControlSignature::new(
        data.get("control_type")?.as_str()?.to_string(),
        data.get("class_name")?.as_str()?.to_string(),
        data.get("automation_id")?.as_str()?.to_string(),
    );
    let element_runtime_id = match data.get("element_runtime_id") {
        None | Some(Json::Null) => Vec::new(),
        Some(Json::Array(items)) => items
            .iter()
            .map(|item| item.as_i64().and_then(|id| i32::try_from(id).ok()))
            .collect::<Option<Vec<i32>>>()?,
        Some(_) => return None,
    };
    Some(FocusedIdentity {
        signature,
        element_runtime_id,
    })
}

/// Build the `capture` request line (§9.1). `witness` asks the child to try
/// the ValuePattern/`EM_GETSEL` route before answering `unsupported`.
pub fn capture_request_line(
    id: u64,
    hwnd: u64,
    pid: u32,
    deadline_ms: u64,
    witness: bool,
) -> String {
    Json::object(vec![
        ("id", Json::UInt(id)),
        ("op", Json::string("capture")),
        ("hwnd", Json::UInt(hwnd)),
        ("pid", Json::Int(i64::from(pid))),
        ("deadline_ms", Json::UInt(deadline_ms)),
        ("witness", Json::Bool(witness)),
    ])
    .to_string()
}

/// Build the `focused_signature` request line (§9.1): the identity of the
/// element that currently holds focus inside the target window.
pub fn focused_signature_request(id: u64, hwnd: u64, pid: u32, deadline_ms: u64) -> String {
    Json::object(vec![
        ("id", Json::UInt(id)),
        ("op", Json::string("focused_signature")),
        ("hwnd", Json::UInt(hwnd)),
        ("pid", Json::Int(i64::from(pid))),
        ("deadline_ms", Json::UInt(deadline_ms)),
    ])
    .to_string()
}

/// Build the `read_range` request line (§9.1). `expected_sha256` lets the
/// child cross-check; the host still compares the returned text itself.
pub fn read_range_request(
    id: u64,
    hwnd: u64,
    pid: u32,
    range: SelectionRange,
    deadline_ms: u64,
    expected_sha256: Option<&str>,
) -> String {
    let mut fields = vec![
        ("id", Json::UInt(id)),
        ("op", Json::string("read_range")),
        ("hwnd", Json::UInt(hwnd)),
        ("pid", Json::Int(i64::from(pid))),
        ("start", Json::Int(i64::from(range.start))),
        ("end", Json::Int(i64::from(range.end))),
        ("deadline_ms", Json::UInt(deadline_ms)),
    ];
    if let Some(expected) = expected_sha256 {
        fields.push(("expected_sha256", Json::string(expected)));
    }
    Json::object(fields).to_string()
}

fn optional_count(data: &Json, name: &str) -> Result<Option<usize>, SidecarError> {
    match data.get(name) {
        None | Some(Json::Null) => Ok(None),
        Some(value) => value
            .as_i64()
            .and_then(|value| usize::try_from(value).ok())
            .map(Some)
            .ok_or_else(|| SidecarError::Protocol(format!("{name} is not a nonnegative count"))),
    }
}

fn parse_document_proof(
    data: &Json,
) -> Result<(Option<String>, bool, Option<usize>), SidecarError> {
    let document = match data.get("document_text") {
        None | Some(Json::Null) => None,
        Some(Json::Str(text)) => Some(text.as_str()),
        Some(_) => {
            return Err(SidecarError::Protocol(
                "document_text is not a string".to_string(),
            ));
        }
    };
    let complete = match data.get("document_complete") {
        None | Some(Json::Null) => false,
        Some(Json::Bool(value)) => *value,
        Some(_) => {
            return Err(SidecarError::Protocol(
                "document_complete is not a bool".to_string(),
            ));
        }
    };
    if complete != document.is_some() {
        return Err(SidecarError::Protocol(
            "document_complete and document_text disagree".to_string(),
        ));
    }
    let total = optional_count(data, "document_units_total")?;
    if let Some(text) = document {
        let actual = text.encode_utf16().take(MAX_DOCUMENT_UNITS + 1).count();
        if actual > MAX_DOCUMENT_UNITS || total != Some(actual) {
            return Err(SidecarError::Protocol(
                "complete document has missing, inconsistent or over-limit UTF-16 units"
                    .to_string(),
            ));
        }
    } else if total.is_some() {
        return Err(SidecarError::Protocol(
            "incomplete document cannot claim a total length".to_string(),
        ));
    }
    Ok((document.map(str::to_owned), complete, total))
}

/// Build the `ping`/`shutdown` request lines (no arguments beyond the op).
pub fn simple_request(id: u64, op: &str) -> String {
    Json::object(vec![("id", Json::UInt(id)), ("op", Json::string(op))]).to_string()
}

/// Compose a Windows command line from an executable path and arguments.
///
/// Applies the documented `CommandLineToArgvW` quoting rules (backslashes
/// are doubled before a quote, and a trailing backslash is doubled at the
/// end of a quoted argument), because `CreateProcessW` takes a single string
/// and the probe's own path contains a space.
pub fn build_command_line(exe: &Path, args: &[String]) -> Vec<u16> {
    let mut line = Vec::new();
    push_quoted(&mut line, &exe.to_string_lossy());
    for arg in args {
        line.push(b' ' as u16);
        push_quoted(&mut line, arg);
    }
    line.push(0);
    line
}

fn push_quoted(line: &mut Vec<u16>, argument: &str) {
    let needs_quotes =
        argument.is_empty() || argument.chars().any(|c| matches!(c, ' ' | '\t' | '"'));
    if !needs_quotes {
        line.extend(argument.encode_utf16());
        return;
    }
    line.push(b'"' as u16);
    let mut backslashes = 0usize;
    for ch in argument.chars() {
        match ch {
            '\\' => backslashes += 1,
            '"' => {
                // Double the backslashes, then escape the quote itself.
                for _ in 0..(backslashes * 2 + 1) {
                    line.push(b'\\' as u16);
                }
                backslashes = 0;
                line.push(b'"' as u16);
            }
            other => {
                for _ in 0..backslashes {
                    line.push(b'\\' as u16);
                }
                backslashes = 0;
                let mut utf16 = [0u16; 2];
                line.extend_from_slice(other.encode_utf16(&mut utf16));
            }
        }
    }
    // Trailing backslashes would escape the closing quote.
    for _ in 0..(backslashes * 2) {
        line.push(b'\\' as u16);
    }
    line.push(b'"' as u16);
}

/// Read the child's stdout frames and route each one to its waiter.
fn spawn_stdout_reader(stdout: std::fs::File, routes: Arc<Mutex<Routes>>) {
    let _ = std::thread::Builder::new()
        .name("sidecar-stdout".into())
        .spawn(move || {
            let mut reader = BufReader::new(stdout);
            let mut line = Vec::<u8>::new();
            loop {
                line.clear();
                // Bound the read itself, including room for CRLF. Waiting for
                // a terminator before checking the cap permits unbounded output.
                match reader
                    .by_ref()
                    .take((MAX_LINE_BYTES + 2) as u64)
                    .read_until(b'\n', &mut line)
                {
                    Ok(0) => break,
                    Ok(_) => {}
                    Err(err) => {
                        fail_routes(
                            &routes,
                            SidecarError::Io(format!("reading sidecar stdout failed: {err}")),
                        );
                        return;
                    }
                }
                if line.last() == Some(&b'\n') {
                    line.pop();
                }
                if line.last() == Some(&b'\r') {
                    line.pop();
                }
                if line.is_empty() {
                    continue;
                }
                if line.len() > MAX_LINE_BYTES {
                    fail_routes(
                        &routes,
                        SidecarError::Protocol(format!(
                            "sidecar line of {} bytes exceeds the {MAX_LINE_BYTES} byte limit",
                            line.len()
                        )),
                    );
                    return;
                }
                let text = match std::str::from_utf8(&line) {
                    Ok(text) => text,
                    Err(err) => {
                        fail_routes(
                            &routes,
                            SidecarError::Protocol(format!("sidecar line is not UTF-8: {err}")),
                        );
                        return;
                    }
                };
                match parse_frame(text) {
                    Ok(frame) => {
                        let error = routes
                            .lock()
                            .ok()
                            .and_then(|mut guard| guard.route(frame).err());
                        if let Some(error) = error {
                            fail_routes(&routes, error);
                            return;
                        }
                    }
                    Err(error) => {
                        fail_routes(&routes, error);
                        return;
                    }
                }
            }
            // EOF: the child exited or closed its stdout.
            fail_routes(
                &routes,
                SidecarError::Io("sidecar stdout closed".to_string()),
            );
        });
}

/// Drain the child's stderr into a bounded diagnostics buffer.
fn spawn_stderr_reader(stderr: std::fs::File, lines: Arc<Mutex<Vec<String>>>) {
    let _ = std::thread::Builder::new()
        .name("sidecar-stderr".into())
        .spawn(move || {
            let mut reader = BufReader::new(stderr);
            let mut buffer = [0u8; 4096];
            let mut carry = Vec::<u8>::new();
            loop {
                let read = match reader.read(&mut buffer) {
                    Ok(0) => break,
                    Ok(read) => read,
                    Err(_) => return,
                };
                carry.extend_from_slice(&buffer[..read]);
                while let Some(index) = carry.iter().position(|byte| *byte == b'\n') {
                    let line: Vec<u8> = carry.drain(..=index).collect();
                    push_stderr_line(&lines, &line[..line.len().saturating_sub(1)]);
                }
                if carry.len() > MAX_LINE_BYTES {
                    // Diagnostics only: drop the oversized partial line
                    // rather than growing without bound.
                    carry.clear();
                }
            }
        });
}

fn push_stderr_line(lines: &Arc<Mutex<Vec<String>>>, line: &[u8]) {
    if let Ok(mut guard) = lines.lock() {
        guard.push(String::from_utf8_lossy(line).to_string());
        if guard.len() > STDERR_KEEP_LINES {
            let drop_count = guard.len() - STDERR_KEEP_LINES;
            guard.drain(..drop_count);
        }
    }
}

fn fail_routes(routes: &Arc<Mutex<Routes>>, error: SidecarError) {
    if let Ok(mut guard) = routes.lock() {
        guard.fail_all(error);
    }
}

/// Diagnostics captured from the child's stderr, most recent last.
const STDERR_KEEP_LINES: usize = 64;

/// Configuration for the sidecar client.
#[derive(Clone, Debug)]
pub struct SidecarConfig {
    /// `--sidecar` override; otherwise the sibling of the host executable.
    pub exe: PathBuf,
    /// Extra child arguments (`--slow <ms>` for A13, `--hang` for A12).
    pub args: Vec<String>,
    /// First-response budget for readiness (§8: 250 ms).
    pub first_response_budget_ms: u64,
}

impl SidecarConfig {
    /// Resolve the child path: the `--sidecar` override, else
    /// `stet-v2-uia.exe` next to the running host (§8 "sibling of its
    /// own executable").
    pub fn resolve(override_path: Option<PathBuf>) -> Result<SidecarConfig, SidecarError> {
        let exe = match override_path {
            Some(path) => path,
            None => {
                let parent = std::env::current_exe()
                    .map_err(|err| SidecarError::Spawn(format!("current_exe failed: {err}")))?
                    .parent()
                    .map(Path::to_path_buf)
                    .ok_or_else(|| {
                        SidecarError::Spawn("host executable has no parent directory".to_string())
                    })?;
                parent.join("stet-v2-uia.exe")
            }
        };
        Ok(SidecarConfig {
            exe,
            args: Vec::new(),
            first_response_budget_ms: FIRST_RESPONSE_BUDGET_MS,
        })
    }

    /// `--slow <ms>` (§11 A13).
    pub fn with_slow(mut self, ms: u64) -> SidecarConfig {
        self.args.push("--slow".to_string());
        self.args.push(ms.to_string());
        self
    }

    /// `--hang` (§11 A12).
    pub fn with_hang(mut self) -> SidecarConfig {
        self.args.push("--hang".to_string());
        self
    }
}

/// Pending-request routing table.
#[derive(Default)]
struct Routes {
    waiting: HashMap<u64, Sender<Result<SidecarFrame, SidecarError>>>,
    warmup_abandoned: HashSet<u64>,
    fatal: Option<SidecarError>,
}

impl Routes {
    /// Install a waiter for `id`; a duplicate id is a protocol violation.
    fn register(
        &mut self,
        id: u64,
    ) -> Result<Receiver<Result<SidecarFrame, SidecarError>>, SidecarError> {
        if let Some(fatal) = &self.fatal {
            return Err(fatal.clone());
        }
        if self.waiting.contains_key(&id) {
            return Err(SidecarError::Protocol(format!(
                "request id {id} is already outstanding"
            )));
        }
        let (tx, rx) = mpsc::channel();
        self.waiting.insert(id, tx);
        Ok(rx)
    }

    fn abandon_warmup(&mut self, ids: &[u64]) {
        for id in ids {
            if self.waiting.remove(id).is_some() {
                self.warmup_abandoned.insert(*id);
            }
        }
    }

    /// Route a frame to its waiter; unknown ids are protocol violations.
    fn route(&mut self, frame: SidecarFrame) -> Result<(), SidecarError> {
        match self.waiting.remove(&frame.id) {
            Some(sender) => {
                let _ = sender.send(Ok(frame));
                Ok(())
            }
            None if self.warmup_abandoned.remove(&frame.id) => Ok(()),
            None => Err(SidecarError::Protocol(format!(
                "response for unknown request id {}",
                frame.id
            ))),
        }
    }

    /// Mark every waiter as failed and remember the cause.
    fn fail_all(&mut self, error: SidecarError) {
        if self.fatal.is_none() {
            self.fatal = Some(error.clone());
        }
        for (_, sender) in self.waiting.drain() {
            let _ = sender.send(Err(error.clone()));
        }
    }
}

/// One request id sequence per client lifetime.
#[derive(Debug, Default)]
struct RequestIds(AtomicU64);

impl RequestIds {
    fn next(&self) -> Result<u64, SidecarError> {
        let id = self.0.fetch_add(1, Ordering::SeqCst) + 1;
        if id == u64::MAX {
            return Err(SidecarError::Protocol(
                "request id space exhausted".to_string(),
            ));
        }
        Ok(id)
    }
}

/// The sidecar client: spawns, frames, correlates, kills and restarts.
pub struct SidecarClient {
    config: SidecarConfig,
    child: Option<Child>,
    routes: Arc<Mutex<Routes>>,
    ids: RequestIds,
    restarts: RestartBudget,
    stderr_lines: Arc<Mutex<Vec<String>>>,
    stopped: bool,
}

impl SidecarClient {
    /// Start the client and wait for readiness using bounded startup warmup
    /// pings (up to `STARTUP_WARMUP_PINGS` pings over `STARTUP_WARMUP_BUDGET_MS`).
    pub fn start(config: SidecarConfig) -> Result<SidecarClient, SidecarError> {
        let mut client = SidecarClient {
            config,
            child: None,
            routes: Arc::new(Mutex::new(Routes::default())),
            ids: RequestIds::default(),
            restarts: RestartBudget::default(),
            stderr_lines: Arc::new(Mutex::new(Vec::new())),
            stopped: false,
        };
        client.spawn_child()?;
        client.warmup_ping()?;
        Ok(client)
    }

    fn warmup_ping(&mut self) -> Result<(), SidecarError> {
        let total_ms = STARTUP_WARMUP_BUDGET_MS.max(self.config.first_response_budget_ms);
        let overall = Instant::now() + Duration::from_millis(total_ms);
        let mut pending: Vec<(u64, Receiver<Result<SidecarFrame, SidecarError>>)> = Vec::new();
        for attempt in 0..STARTUP_WARMUP_PINGS {
            let now = Instant::now();
            if now >= overall {
                break;
            }
            let remaining = overall.duration_since(now);
            let remaining_attempts = STARTUP_WARMUP_PINGS - attempt;
            let step_budget = (remaining / remaining_attempts).max(Duration::from_millis(1));
            let step_deadline = now + step_budget;

            let id = self.ids.next()?;
            let rx = self.lock_routes()?.register(id)?;
            if let Err(err) = self.write_frame(&simple_request(id, "ping")) {
                let mut ids: Vec<u64> = pending.iter().map(|(pid, _)| *pid).collect();
                ids.push(id);
                if let Ok(mut routes) = self.lock_routes() {
                    routes.abandon_warmup(&ids);
                }
                if let Some(child) = self.child.as_mut() {
                    child.kill();
                }
                self.child = None;
                return Err(err);
            }
            pending.push((id, rx));

            loop {
                for idx in 0..pending.len() {
                    match pending[idx].1.try_recv() {
                        Ok(Ok(_frame)) => {
                            let winner = pending[idx].0;
                            let others: Vec<u64> = pending
                                .iter()
                                .filter(|(pid, _)| *pid != winner)
                                .map(|(pid, _)| *pid)
                                .collect();
                            if !others.is_empty()
                                && let Ok(mut routes) = self.lock_routes()
                            {
                                routes.abandon_warmup(&others);
                            }
                            return Ok(());
                        }
                        Ok(Err(err)) => {
                            let ids: Vec<u64> = pending.iter().map(|(pid, _)| *pid).collect();
                            if let Ok(mut routes) = self.lock_routes() {
                                routes.abandon_warmup(&ids);
                            }
                            if let Some(child) = self.child.as_mut() {
                                child.kill();
                            }
                            self.child = None;
                            return Err(err);
                        }
                        Err(mpsc::TryRecvError::Empty) => {}
                        Err(mpsc::TryRecvError::Disconnected) => {
                            let ids: Vec<u64> = pending.iter().map(|(pid, _)| *pid).collect();
                            if let Ok(mut routes) = self.lock_routes() {
                                routes.abandon_warmup(&ids);
                            }
                            if let Some(child) = self.child.as_mut() {
                                child.kill();
                            }
                            self.child = None;
                            return Err(SidecarError::Io(
                                "sidecar reader for `ping` disconnected".to_string(),
                            ));
                        }
                    }
                }
                if Instant::now() >= step_deadline {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        let fatal = self.lock_routes().ok().and_then(|r| r.fatal.clone());
        let error = fatal.unwrap_or(SidecarError::Timeout {
            op: "ping".to_string(),
            budget_ms: total_ms,
        });
        if let Some(child) = self.child.as_mut() {
            child.kill();
        }
        self.child = None;
        if let Ok(mut routes) = self.lock_routes() {
            routes.fail_all(error.clone());
        }
        Err(error)
    }

    pub fn restarts_used(&self) -> u32 {
        self.restarts.used()
    }

    pub fn stderr_tail(&self) -> Vec<String> {
        self.stderr_lines
            .lock()
            .map(|lines| lines.clone())
            .unwrap_or_default()
    }

    fn spawn_child(&mut self) -> Result<(), SidecarError> {
        let (child, stdout, stderr) = Child::spawn(&self.config.exe, &self.config.args)?;
        // Old pipe readers retain their old table: their late EOF cannot fail
        // requests registered for the replacement child.
        self.routes = Arc::new(Mutex::new(Routes::default()));
        self.child = Some(child);
        // The reader threads own the pipes; they exit when the pipes close.
        spawn_stdout_reader(stdout, Arc::clone(&self.routes));
        spawn_stderr_reader(stderr, Arc::clone(&self.stderr_lines));
        Ok(())
    }

    /// Send one argument-free request (`ping`, `shutdown`) and wait for its
    /// correlated response.
    pub fn call_simple(
        &mut self,
        op: &str,
        deadline: Deadline,
    ) -> Result<SidecarFrame, SidecarError> {
        self.prepare_request()?;
        let id = self.ids.next()?;
        let receiver = self.lock_routes()?.register(id)?;
        self.write_frame(&simple_request(id, op))?;
        self.await_frame(receiver, op, &deadline)
    }

    /// `capture` (§9.1) with the sidecar's own strict reply validation.
    pub fn capture(
        &mut self,
        hwnd: u64,
        pid: u32,
        budget_ms: u64,
    ) -> Result<CaptureReply, SidecarError> {
        self.capture_request(hwnd, pid, budget_ms, false)
    }

    /// One independent witness capture: the child must try its ValuePattern/
    /// `EM_GETSEL` route before returning `unsupported`. Used only by the
    /// clipboard fallback; the copied text is never authority.
    pub fn witness(
        &mut self,
        hwnd: u64,
        pid: u32,
        budget_ms: u64,
    ) -> Result<CaptureReply, SidecarError> {
        self.capture_request(hwnd, pid, budget_ms, true)
    }

    fn capture_request(
        &mut self,
        hwnd: u64,
        pid: u32,
        budget_ms: u64,
        witness: bool,
    ) -> Result<CaptureReply, SidecarError> {
        self.prepare_request()?;
        let deadline = Deadline::after(Duration::from_millis(budget_ms));
        let id = self.ids.next()?;
        let receiver = self.lock_routes()?.register(id)?;
        self.write_frame(&capture_request_line(id, hwnd, pid, budget_ms, witness))?;
        match self.await_frame(receiver, "capture", &deadline) {
            Ok(frame) => capture_reply(frame),
            Err(error) => Err(error),
        }
    }

    /// `focused_signature` (§9.1): the live identity of the focused control,
    /// from the same UIA authority the capture used, preserving transport/remote
    /// failures distinctly from an absent or incomplete identity.
    pub fn focused_signature_checked(
        &mut self,
        hwnd: u64,
        pid: u32,
        budget_ms: u64,
    ) -> Result<Option<FocusedIdentity>, SidecarError> {
        self.prepare_request()?;
        let deadline = Deadline::after(Duration::from_millis(budget_ms));
        let id = self.ids.next()?;
        let receiver = self.lock_routes()?.register(id)?;
        self.write_frame(&focused_signature_request(id, hwnd, pid, budget_ms))?;
        let frame = self.await_frame(receiver, "focused_signature", &deadline)?;
        if !frame.ok
            || frame.error.is_some()
            || frame
                .outcome
                .is_some_and(|outcome| outcome != CaptureOutcome::Selected)
        {
            let code = frame.error.unwrap_or_else(|| {
                frame
                    .outcome
                    .and_then(error_code_for_outcome)
                    .map(str::to_owned)
                    .unwrap_or_else(|| {
                        frame
                            .outcome
                            .map(|outcome| {
                                format!("OUTCOME_{}", outcome.code().to_ascii_uppercase())
                            })
                            .unwrap_or_default()
                    })
            });
            return Err(SidecarError::Remote {
                code,
                detail: frame.detail,
            });
        }
        Ok(frame.data.as_ref().and_then(focused_identity))
    }

    /// Legacy Option wrapper over [`Self::focused_signature_checked`].
    pub fn focused_signature(
        &mut self,
        hwnd: u64,
        pid: u32,
        budget_ms: u64,
    ) -> Option<FocusedIdentity> {
        self.focused_signature_checked(hwnd, pid, budget_ms)
            .ok()
            .flatten()
    }

    /// `read_range` (§9.1) used for verification read-back.
    pub fn read_range(
        &mut self,
        hwnd: u64,
        pid: u32,
        range: SelectionRange,
        budget_ms: u64,
        expected_sha256: Option<&str>,
    ) -> Result<ReadRangeReply, SidecarError> {
        self.prepare_request()?;
        let deadline = Deadline::after(Duration::from_millis(budget_ms));
        let id = self.ids.next()?;
        let receiver = self.lock_routes()?.register(id)?;
        self.write_frame(&read_range_request(
            id,
            hwnd,
            pid,
            range,
            budget_ms,
            expected_sha256,
        ))?;
        let frame = self.await_frame(receiver, "read_range", &deadline)?;
        read_range_reply(frame, range)
    }

    /// Re-select an observed, digest-bound undo range. This never edits text.
    pub fn select_range(
        &mut self,
        target: &crate::token::TargetToken,
        budget_ms: u64,
    ) -> Result<CaptureReply, SidecarError> {
        self.prepare_request()?;
        let deadline = Deadline::after(Duration::from_millis(budget_ms));
        let id = self.ids.next()?;
        let receiver = self.lock_routes()?.register(id)?;
        let request = serde_json::json!({
            "id":id, "op":"select_range", "hwnd":target.hwnd, "pid":target.pid,
            "start":target.selection_range.start, "end":target.selection_range.end,
            "deadline_ms":budget_ms, "expected_sha256":target.original_document_sha256,
            "expected_text":target.original_text, "element_runtime_id":target.element_runtime_id,
        });
        self.write_frame(&request.to_string())?;
        capture_reply(self.await_frame(receiver, "select_range", &deadline)?)
    }

    /// Recover a failed transport for a NEW observation, never replay the
    /// request that failed. EOF/protocol errors otherwise leave the fatal
    /// routing table installed forever, so even a fresh capture cannot recover.
    fn prepare_request(&mut self) -> Result<(), SidecarError> {
        if self.stopped {
            return Err(SidecarError::NotRunning);
        }
        let fatal = self.lock_routes()?.fatal.clone();
        if let Some(error) = fatal {
            if matches!(error, SidecarError::HungBroker { .. }) {
                return Err(error);
            }
            self.handle_timeout(&error)?;
        }
        Ok(())
    }

    fn await_frame(
        &mut self,
        receiver: Receiver<Result<SidecarFrame, SidecarError>>,
        op: &str,
        deadline: &Deadline,
    ) -> Result<SidecarFrame, SidecarError> {
        match receiver.recv_timeout(deadline.recv_timeout()) {
            Ok(Ok(frame)) => Ok(frame),
            Ok(Err(error)) => Err(error),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let fatal = self.lock_routes()?.fatal.clone();
                let error = fatal.unwrap_or(SidecarError::Timeout {
                    op: op.to_string(),
                    budget_ms: deadline.budget_ms(),
                });
                self.handle_timeout(&error)?;
                Err(error)
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => Err(SidecarError::Io(format!(
                "sidecar reader for `{op}` disconnected"
            ))),
        }
    }

    /// A budget-exceeding request means a wedged child: kill it, then either
    /// restart (within the §8 budget) or refuse as `hung_broker`.
    fn handle_timeout(&mut self, error: &SidecarError) -> Result<(), SidecarError> {
        if let Some(child) = self.child.as_mut() {
            child.kill();
        }
        self.child = None;
        self.lock_routes()?.fail_all(error.clone());
        match self.restarts.record_restart() {
            Ok(_) => {
                self.spawn_child()?;
                self.warmup_ping()
            }
            Err(error) => {
                self.lock_routes()?.fatal = Some(error.clone());
                Err(error)
            }
        }
    }

    fn write_frame(&mut self, request: &str) -> Result<(), SidecarError> {
        let Some(child) = self.child.as_mut() else {
            return Err(SidecarError::Io("sidecar is not running".to_string()));
        };
        let mut bytes = request.as_bytes().to_vec();
        bytes.push(b'\n');
        let stdin = child
            .stdin
            .as_mut()
            .ok_or_else(|| SidecarError::Io("child stdin closed".into()))?;
        if let Err(err) = stdin.write_all(&bytes).and_then(|()| stdin.flush()) {
            // A child that died before answering leaves no reply, so its
            // stderr is the only evidence of why: attach it to the error.
            let tail = self.stderr_tail().join(" | ");
            let error = SidecarError::Io(format!(
                "writing request failed: {err} [child stderr: {tail}]"
            ));
            fail_routes(&self.routes, error.clone());
            return Err(error);
        }
        Ok(())
    }

    fn lock_routes(&self) -> Result<std::sync::MutexGuard<'_, Routes>, SidecarError> {
        self.routes
            .lock()
            .map_err(|_| SidecarError::Io("request routing table is poisoned".to_string()))
    }

    /// Ask the child to exit, then terminate it if it does not.
    pub fn shutdown(&mut self) {
        if self.stopped {
            return;
        }
        self.stopped = true;
        if self.child.is_some()
            && let Ok(id) = self.ids.next()
        {
            let receiver = self
                .lock_routes()
                .and_then(|mut routes| routes.register(id));
            if let Ok(receiver) = receiver
                && self.write_frame(&simple_request(id, "shutdown")).is_ok()
            {
                // Shutdown must not restart a child that fails to acknowledge.
                let _ = receiver.recv_timeout(Duration::from_millis(FIRST_RESPONSE_BUDGET_MS));
            }
        }
        if let Some(mut child) = self.child.take()
            && unsafe { WaitForSingleObject(child.process.0, FIRST_RESPONSE_BUDGET_MS as u32) }
                != WAIT_OBJECT_0
        {
            child.kill();
        }
    }
}

impl Drop for SidecarClient {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::process::anonymous_pipe;

    #[test]
    fn request_ids_are_not_clamped_before_reaching_the_peer() {
        for id in [i64::MAX as u64 + 1, u64::MAX] {
            let line = simple_request(id, "ping");
            let value = crate::json::parse(&line).unwrap();
            assert_eq!(value.require_u64("id").unwrap(), id);
        }
    }

    #[test]
    fn frames_split_on_newlines_and_keep_the_tail() {
        let buffer = b"{\"id\":1}\n{\"id\":2}\r\n{\"id\":3";
        let (frames, tail) = split_frames(buffer).unwrap();
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0], b"{\"id\":1}");
        assert_eq!(frames[1], b"{\"id\":2}", "trailing CR is stripped");
        assert_eq!(tail, b"{\"id\":3");
    }

    #[test]
    fn witness_request_is_a_capture_with_the_flag() {
        let plain = capture_request_line(1, 7, 42, 1000, false);
        assert!(plain.contains("\"witness\":false"), "{plain}");
        let witness = capture_request_line(1, 7, 42, 1000, true);
        assert!(witness.contains("\"witness\":true"), "{witness}");
        assert!(witness.contains("\"op\":\"capture\""), "{witness}");
    }

    #[test]
    fn focused_identity_keeps_the_runtime_id_or_refuses() {
        let identity = focused_identity(
            &crate::json::parse(
                r#"{"control_type":"Edit","class_name":"Edit","automation_id":"main","element_runtime_id":[1,2]}"#,
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(identity.element_runtime_id, vec![1, 2]);
        assert_eq!(identity.signature.automation_id, "main");
        assert!(
            focused_identity(&crate::json::parse(r#"{"control_type":"Edit"}"#).unwrap()).is_none()
        );
    }

    #[test]
    fn oversize_frames_are_rejected() {
        let mut buffer = vec![b'x'; MAX_LINE_BYTES + 1];
        let err = split_frames(&buffer).unwrap_err();
        assert_eq!(err.code(), "protocol");
        buffer.push(b'\n');
        let err = split_frames(&buffer).unwrap_err();
        assert_eq!(err.code(), "protocol");
    }

    #[test]
    fn oversized_stdout_fails_without_waiting_for_a_terminator() {
        let (read, write) = anonymous_pipe().unwrap();
        let mut writer = write.into_std_file();
        let mut routes = Routes::default();
        let receiver = routes.register(1).unwrap();
        let routes = Arc::new(Mutex::new(routes));
        spawn_stdout_reader(read.into_std_file(), routes);
        writer.write_all(&vec![b'x'; MAX_LINE_BYTES + 2]).unwrap();
        // Keep the write end open: waiting for newline or EOF would hide the cap.
        let error = receiver
            .recv_timeout(Duration::from_secs(1))
            .expect("an oversized partial frame must fail before newline or EOF")
            .unwrap_err();
        assert!(matches!(error, SidecarError::Protocol(_)));
    }

    #[test]
    fn parses_a_well_formed_capture_response() {
        let line = r#"{"id":9,"ok":true,"outcome":"selected","error":null,"data":{"pid":42,"hwnd":7,"element_runtime_id":[1,2],"control_type":"Edit","class_name":"Edit","name":"","automation_id":"edit-main","is_password":false,"selection_ranges":[{"start":0,"end":5}],"text":"Hello","text_utf8_len":5,"text_sha256":"abc","capture_method":"uia","document_text":"Hello world","document_complete":true,"document_units_total":11}}"#;
        let frame = parse_response(line, 9).unwrap();
        assert!(frame.ok);
        assert_eq!(frame.outcome, Some(CaptureOutcome::Selected));
        let reply = capture_reply(frame).unwrap();
        assert_eq!(reply.outcome, CaptureOutcome::Selected);
        assert!(reply.diagnostic.is_none());
        let data = reply.data.unwrap();
        assert_eq!(data.pid, 42);
        assert_eq!(data.window_pid, 42);
        assert_eq!(data.single_range(), Some(SelectionRange::new(0, 5)));
        assert_eq!(data.control_signature().automation_id, "edit-main");
        assert_eq!(data.capture_method, CaptureMethod::Uia);
        assert_eq!(data.document_text.as_deref(), Some("Hello world"));
        assert!(data.document_complete);
        // A selection without whole-document proof is a protocol violation:
        // a capped prefix can never authorize an edit.
        let line = r#"{"id":9,"ok":true,"outcome":"selected","error":null,"data":{"pid":42,"hwnd":7,"element_runtime_id":[1,2],"control_type":"Edit","class_name":"Edit","name":"","automation_id":"edit-main","is_password":false,"selection_ranges":[{"start":0,"end":5}],"text":"Hello","text_utf8_len":5,"text_sha256":"abc","capture_method":"uia"}}"#;
        let err = capture_reply(parse_response(line, 9).unwrap()).unwrap_err();
        assert_eq!(err.code(), "protocol");
    }

    #[test]
    fn rejects_protocol_violations_loudly() {
        // Wrong request id: the correlated wrapper enforces it.
        let err = parse_response(r#"{"id":3,"ok":true,"outcome":"selected"}"#, 4).unwrap_err();
        assert_eq!(err.code(), "protocol");
        // The routing table enforces the same rule for unrouted frames.
        let frame = parse_frame(r#"{"id":3,"ok":true,"outcome":"selected"}"#).unwrap();
        let mut routes = Routes::default();
        assert_eq!(routes.route(frame).unwrap_err().code(), "protocol");
        // Missing `ok`.
        let err = parse_response(r#"{"id":3,"outcome":"selected"}"#, 3).unwrap_err();
        assert_eq!(err.code(), "protocol");
        // Unknown outcome word.
        let err = parse_response(r#"{"id":3,"ok":true,"outcome":"probably"}"#, 3).unwrap_err();
        assert_eq!(err.code(), "unknown_outcome");
        // Malformed JSON.
        let err = parse_response("{oops}", 3).unwrap_err();
        assert_eq!(err.code(), "protocol");
        // Oversize line.
        let big = format!(
            "{{\"id\":3,\"ok\":true,\"pad\":\"{}\"}}",
            "x".repeat(MAX_LINE_BYTES)
        );
        assert_eq!(parse_response(&big, 3).unwrap_err().code(), "protocol");
    }

    #[test]
    fn selected_without_data_is_a_protocol_violation() {
        let frame = parse_response(r#"{"id":1,"ok":true,"outcome":"selected"}"#, 1).unwrap();
        let err = capture_reply(frame).unwrap_err();
        assert_eq!(err.code(), "protocol");
    }

    #[test]
    fn a_refusal_is_not_rejected_for_omitting_success_only_fields() {
        // §9.1 requires `capture_method` and the selection fields on `selected`
        // only. A refusal's data is diagnostic, so a real child answer — window,
        // control identity, reason, no text — must be accepted, not called a
        // protocol violation.
        for outcome in [
            "empty",
            "unsupported",
            "ambiguous",
            "truncated",
            "protected",
        ] {
            let line = format!(
                r#"{{"id":1,"ok":true,"outcome":"{outcome}","error":null,"data":{{"pid":42,"hwnd":7,"element_runtime_id":[1,2],"control_type":"Document","class_name":"RICHEDIT50W","name":"","automation_id":"edit-main","is_password":false,"detail":"no usable range"}}}}"#
            );
            let reply = capture_reply(parse_response(&line, 1).unwrap()).unwrap();
            assert_eq!(reply.outcome.code(), outcome);
            assert!(reply.data.is_none(), "{outcome} must not claim a selection");
        }
    }

    #[test]
    fn refusal_diagnostics_preserve_first_identity_without_selection_authority() {
        for ok in [true, false] {
            let line = format!(
                r#"{{"id":1,"ok":{ok},"outcome":"unsupported","error":"E_NO_TEXT_PATTERN","data":{{"hwnd":7,"pid":42,"hresult":"0x00000000","detail":"no usable text/selection pattern","focused_element":{{"hwnd":0,"pid":42,"element_runtime_id":[1,2],"control_type":"MenuItem","name":"private name","text":"private text"}},"text_pattern_error":{{"hresult":"0x80004002","detail":"no usable text/selection pattern"}},"name":"private name","text":"private text","document_text":"private document","selection_ranges":[{{"start":0,"end":5}}]}}}}"#
            );
            let reply = capture_reply(parse_response(&line, 1).unwrap()).unwrap();
            assert_eq!(reply.outcome, CaptureOutcome::Unsupported);
            assert_eq!(reply.error.as_deref(), Some("E_NO_TEXT_PATTERN"));
            assert!(reply.data.is_none(), "diagnostics must never admit an edit");
            let diagnostic = reply.diagnostic.expect("first refusal metadata survives");
            assert_eq!(diagnostic.get("hwnd"), Some(&Json::Int(7)));
            assert_eq!(diagnostic.get("hresult"), Some(&Json::string("0x00000000")));
            let focused = diagnostic.get("focused_element").unwrap();
            assert_eq!(focused.get("hwnd"), Some(&Json::Int(0)));
            assert_eq!(
                focused.get("element_runtime_id"),
                Some(&Json::Array(vec![Json::Int(1), Json::Int(2)]))
            );
            assert_eq!(
                diagnostic.get("text_pattern_error").unwrap().get("hresult"),
                Some(&Json::string("0x80004002"))
            );
            for metadata in [&diagnostic, focused] {
                for key in ["name", "text", "document_text", "selection_ranges"] {
                    assert!(metadata.get(key).is_none(), "{key} must not be logged");
                }
            }
        }
    }

    #[test]
    fn transport_error_codes_map_onto_the_outcome_taxonomy() {
        let frame = parse_response(
            r#"{"id":1,"ok":false,"outcome":null,"error":"E_PROTECTED_FIELD"}"#,
            1,
        )
        .unwrap();
        assert_eq!(
            capture_reply(frame).unwrap().outcome,
            CaptureOutcome::Protected
        );
        let frame = parse_response(
            r#"{"id":2,"ok":false,"outcome":null,"error":"E_INVALID_ARG","detail":"bad hwnd"}"#,
            2,
        )
        .unwrap();
        let err = capture_reply(frame).unwrap_err();
        assert_eq!(
            err,
            SidecarError::Remote {
                code: "E_INVALID_ARG".to_string(),
                detail: Some("bad hwnd".to_string())
            }
        );
        assert_eq!(outcome_for_error_code("E_UNKNOWN_OP"), None);
    }

    #[test]
    fn read_range_reply_comparison_uses_the_text_not_the_childs_verdict() {
        let data = Json::object(vec![
            ("text", Json::string("HELLO WORLD")),
            ("text_utf8_len", Json::Int(11)),
            ("text_sha256", Json::string("deadbeef")),
            ("matches_expected", Json::Bool(true)),
            ("document_text", Json::string("HELLO WORLD")),
            ("document_complete", Json::Bool(true)),
            ("document_units_total", Json::Int(11)),
            (
                "element_runtime_id",
                Json::Array(vec![Json::Int(7), Json::Int(9)]),
            ),
            ("control_type", Json::string("Edit")),
            ("class_name", Json::string("Edit")),
            ("automation_id", Json::string("edit-main")),
        ]);
        let reply = ReadRangeReply::parse(&data).unwrap();
        assert!(reply.equals("HELLO WORLD"));
        assert!(!reply.equals("HELLO WORLD "));
        assert!(reply.document_complete);
        assert_eq!(reply.document_text.as_deref(), Some("HELLO WORLD"));
        assert_eq!(reply.element_runtime_id, vec![7, 9]);
        let signature = reply.control_signature.expect("signature parsed");
        assert_eq!(signature.automation_id, "edit-main");
        // An explicit false from the child is recorded, not assumed.
        let data = Json::object(vec![
            ("text", Json::string("HELLO")),
            ("matches_expected", Json::Bool(false)),
            ("document_text", Json::string("HELLO")),
            ("document_complete", Json::Bool(true)),
            ("document_units_total", Json::Int(5)),
        ]);
        let reply = ReadRangeReply::parse(&data).unwrap();
        assert_eq!(reply.matches_expected, Some(false));
        // A reply without the identity fields parses as absent, not as a
        // fabricated signature: the parent refuses rather than compares.
        assert_eq!(reply.control_signature, None);
        assert!(reply.element_runtime_id.is_empty());
        assert_eq!(
            ReadRangeReply::parse(&Json::object(vec![("matches_expected", Json::Int(1))]))
                .unwrap_err()
                .code(),
            "protocol"
        );
    }

    #[test]
    fn document_proof_fields_are_parsed_strictly() {
        let base = || {
            vec![
                ("pid", Json::Int(42)),
                ("hwnd", Json::Int(1234)),
                ("control_type", Json::string("Edit")),
                ("class_name", Json::string("Edit")),
                ("is_password", Json::Bool(false)),
                ("capture_method", Json::string("uia")),
                ("text", Json::string("safe")),
                ("document_text", Json::string("safe")),
                ("document_complete", Json::Bool(true)),
                ("document_units_total", Json::Int(4)),
            ]
        };
        CaptureData::parse(&Json::object(base())).expect("valid negative-test fixture");
        for (name, value) in [
            ("document_complete", Json::Int(1)),
            ("document_text", Json::Int(3)),
            ("document_text", Json::Null),
            ("document_complete", Json::Bool(false)),
            ("element_runtime_id", Json::string("not-an-array")),
            ("control_type", Json::Int(5)),
            ("document_units_total", Json::Int(-1)),
            ("document_units_total", Json::Int(3)),
            ("document_units_total", Json::Null),
            ("document_units_total", Json::string("4")),
        ] {
            let mut fields = base();
            if let Some(field) = fields.iter_mut().find(|field| field.0 == name) {
                field.1 = value;
            } else {
                fields.push((name, value));
            }
            let data = Json::object(fields);
            assert_eq!(ReadRangeReply::parse(&data).unwrap_err().code(), "protocol");
            assert_eq!(CaptureData::parse(&data).unwrap_err().code(), "protocol");
        }
        let reply = ReadRangeReply::parse(&Json::object(Vec::new())).unwrap();
        assert!(!reply.document_complete);
        assert_eq!(reply.document_text, None);
    }

    #[test]
    fn complete_document_limit_is_checked_in_utf16_units() {
        for (units, allowed) in [(MAX_DOCUMENT_UNITS, true), (MAX_DOCUMENT_UNITS + 1, false)] {
            let data = Json::object(vec![
                ("document_text", Json::string("x".repeat(units))),
                ("document_complete", Json::Bool(true)),
                ("document_units_total", Json::Int(units as i64)),
            ]);
            assert_eq!(ReadRangeReply::parse(&data).is_ok(), allowed);
        }
        let data = Json::object(vec![
            ("document_text", Json::string("😀")),
            ("document_complete", Json::Bool(true)),
            ("document_units_total", Json::Int(1)),
        ]);
        assert_eq!(ReadRangeReply::parse(&data).unwrap_err().code(), "protocol");
    }

    #[test]
    fn restart_budget_stops_at_three() {
        let mut budget = RestartBudget::default();
        assert!(budget.can_restart());
        assert_eq!(budget.record_restart().unwrap(), 1);
        assert_eq!(budget.record_restart().unwrap(), 2);
        assert_eq!(budget.record_restart().unwrap(), 3);
        assert!(!budget.can_restart());
        let err = budget.record_restart().unwrap_err();
        assert_eq!(err.code(), "hung_broker");
        assert_eq!(err, SidecarError::HungBroker { restarts: 3 });
        assert_eq!(MAX_RESTARTS_PER_LIFETIME, 3);
    }

    #[test]
    fn deadline_reports_its_budget_and_expiry() {
        let deadline = Deadline::after(Duration::from_millis(FIRST_RESPONSE_BUDGET_MS));
        assert_eq!(deadline.budget_ms(), 250);
        assert!(!deadline.expired());
        assert!(deadline.remaining_ms() <= 250);
        // A zero budget is immediately expired, and the receive wait is
        // clamped to a nonzero duration so "nothing yet" stays detectable.
        let expired = Deadline::after(Duration::from_millis(0));
        assert!(expired.expired());
        assert_eq!(expired.recv_timeout(), Duration::from_millis(1));
    }

    #[test]
    fn routes_correlate_ids_and_refuse_unknown_or_duplicate_ones() {
        let mut routes = Routes::default();
        let receiver = routes.register(1).unwrap();
        // A duplicate id is a programming error, not a silent overwrite.
        assert_eq!(routes.register(1).unwrap_err().code(), "protocol");
        let frame = parse_response(r#"{"id":1,"ok":true,"outcome":null}"#, 1).unwrap();
        routes.route(frame.clone()).unwrap();
        assert_eq!(receiver.recv().unwrap().unwrap(), frame);
        // The same frame again has no waiter: unknown id.
        assert_eq!(routes.route(frame).unwrap_err().code(), "protocol");
    }

    #[test]
    fn failure_fans_out_to_every_waiter() {
        let mut routes = Routes::default();
        let first = routes.register(1).unwrap();
        let second = routes.register(2).unwrap();
        routes.fail_all(SidecarError::Timeout {
            op: "capture".to_string(),
            budget_ms: 250,
        });
        assert_eq!(first.recv().unwrap().unwrap_err().code(), "timeout");
        assert_eq!(second.recv().unwrap().unwrap_err().code(), "timeout");
        assert!(routes.fatal.is_some());
        // A later request sees the remembered failure immediately.
        assert_eq!(routes.register(3).unwrap_err().code(), "timeout");
    }

    #[test]
    fn request_ids_start_at_one_and_advance() {
        let ids = RequestIds::default();
        assert_eq!(ids.next().unwrap(), 1);
        assert_eq!(ids.next().unwrap(), 2);
    }

    #[test]
    fn command_line_quoting_follows_the_documented_rules() {
        let line = build_command_line(
            Path::new(r"D:\Projects\Software\Stet v2\stet-v2-uia.exe"),
            &["--slow".to_string(), "400".to_string()],
        );
        let text = String::from_utf16_lossy(&line[..line.len() - 1]);
        assert_eq!(
            text,
            r#""D:\Projects\Software\Stet v2\stet-v2-uia.exe" --slow 400"#
        );
        // A trailing backslash inside quotes must be doubled.
        let line = build_command_line(Path::new(r"C:\dir with space\"), &[]);
        let text = String::from_utf16_lossy(&line[..line.len() - 1]);
        assert_eq!(text, r#""C:\dir with space\\""#);
        // Embedded quotes are escaped with their preceding backslashes.
        let line = build_command_line(Path::new("plain.exe"), &[r#"say "hi""#.to_string()]);
        let text = String::from_utf16_lossy(&line[..line.len() - 1]);
        assert_eq!(text, r#"plain.exe "say \"hi\"""#);
    }

    #[test]
    fn command_line_round_trips_quotes_without_spaces() {
        use windows::Win32::Foundation::{HLOCAL, LocalFree};
        use windows::Win32::UI::Shell::CommandLineToArgvW;
        use windows::core::PCWSTR;

        let arguments = [r#"say"hi""#, r#"path\"quoted"#, "", "plain", "🎯"];
        let line = build_command_line(
            Path::new("plain.exe"),
            &arguments
                .iter()
                .map(|value| (*value).to_owned())
                .collect::<Vec<_>>(),
        );
        let mut count = 0;
        let argv = unsafe { CommandLineToArgvW(PCWSTR(line.as_ptr()), &mut count) };
        assert!(!argv.is_null());
        let parsed: Vec<String> = unsafe { std::slice::from_raw_parts(argv, count as usize) }
            .iter()
            .map(|value| unsafe { value.to_string().unwrap() })
            .collect();
        unsafe { LocalFree(Some(HLOCAL(argv.cast()))) };
        assert_eq!(parsed[0], "plain.exe");
        assert_eq!(&parsed[1..], arguments);
    }

    #[test]
    fn config_resolution_prefers_the_override() {
        let config = SidecarConfig::resolve(Some(PathBuf::from(r"C:\tmp\uia.exe"))).unwrap();
        assert_eq!(config.exe, PathBuf::from(r"C:\tmp\uia.exe"));
        assert_eq!(config.args, Vec::<String>::new());
        assert_eq!(config.first_response_budget_ms, FIRST_RESPONSE_BUDGET_MS);
        let config = config.with_hang();
        assert_eq!(config.args, vec!["--hang".to_string()]);
        let config = SidecarConfig::resolve(Some(PathBuf::from("uia.exe")))
            .unwrap()
            .with_slow(400);
        assert_eq!(config.args, vec!["--slow".to_string(), "400".to_string()]);
        // The default path is a sibling of the host executable.
        let default = SidecarConfig::resolve(None).unwrap();
        assert!(default.exe.ends_with("stet-v2-uia.exe"));
    }

    #[test]
    fn shutdown_is_idempotent_without_a_child() {
        let mut client = SidecarClient {
            config: SidecarConfig::resolve(Some(PathBuf::from("missing.exe"))).unwrap(),
            child: None,
            routes: Arc::new(Mutex::new(Routes::default())),
            ids: RequestIds::default(),
            restarts: RestartBudget::default(),
            stderr_lines: Arc::new(Mutex::new(Vec::new())),
            stopped: false,
        };
        client.shutdown();
        assert!(client.stopped);
        // A call after shutdown is refused rather than panicking.
        let err = client
            .call_simple("ping", Deadline::after(Duration::from_millis(1)))
            .unwrap_err();
        assert_eq!(err, SidecarError::NotRunning);
        client.shutdown();
    }

    #[test]
    fn read_range_accepts_zero_length_empty_document_readback_and_rejects_non_empty() {
        let line = r#"{"id":1,"ok":true,"outcome":"empty","error":"E_EMPTY_SELECTION","data":{"text":"","text_utf8_len":0,"text_sha256":"e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855","document_text":"Hello world","document_complete":true,"document_units_total":11,"element_runtime_id":[1,2],"control_type":"Edit","class_name":"Edit","automation_id":"edit-main"}}"#;
        let frame = parse_response(line, 1).unwrap();
        let reply = read_range_reply(frame.clone(), SelectionRange::new(0, 0)).unwrap();
        assert!(reply.document_complete);
        assert_eq!(reply.document_text.as_deref(), Some("Hello world"));
        assert_eq!(reply.element_runtime_id, vec![1, 2]);
        assert_eq!(
            reply.control_signature,
            Some(crate::token::ControlSignature::new(
                "Edit",
                "Edit",
                "edit-main"
            ))
        );

        // Non-empty range must still reject `empty` / `E_EMPTY_SELECTION`.
        let err = read_range_reply(frame, SelectionRange::new(0, 5)).unwrap_err();
        assert_eq!(
            err,
            SidecarError::Remote {
                code: "E_EMPTY_SELECTION".to_string(),
                detail: None
            }
        );

        // Zero-length `empty` without `data` or with `ok: false` must stay rejected.
        let no_data = parse_response(
            r#"{"id":2,"ok":true,"outcome":"empty","error":"E_EMPTY_SELECTION"}"#,
            2,
        )
        .unwrap();
        assert_eq!(
            read_range_reply(no_data, SelectionRange::new(0, 0)).unwrap_err(),
            SidecarError::Remote {
                code: "E_EMPTY_SELECTION".to_string(),
                detail: None
            }
        );

        let not_ok = parse_response(
            r#"{"id":3,"ok":false,"outcome":"empty","error":"E_EMPTY_SELECTION","data":{"document_text":"Hello world","document_complete":true,"document_units_total":11}}"#,
            3,
        )
        .unwrap();
        assert_eq!(
            read_range_reply(not_ok, SelectionRange::new(0, 0)).unwrap_err(),
            SidecarError::Remote {
                code: "E_EMPTY_SELECTION".to_string(),
                detail: None
            }
        );
    }

    #[test]
    fn read_range_maps_un_errored_non_selected_outcomes_through_error_taxonomy() {
        for outcome in [
            CaptureOutcome::Empty,
            CaptureOutcome::Unsupported,
            CaptureOutcome::Timeout,
            CaptureOutcome::Ambiguous,
            CaptureOutcome::MultipleRanges,
            CaptureOutcome::Truncated,
            CaptureOutcome::Protected,
            CaptureOutcome::Denied,
            CaptureOutcome::TargetLost,
            CaptureOutcome::Elevated,
            CaptureOutcome::Terminal,
        ] {
            let line = format!(
                r#"{{"id":7,"ok":true,"outcome":"{}","error":null}}"#,
                outcome.code()
            );
            let frame = parse_response(&line, 7).unwrap();
            let err = read_range_reply(frame, SelectionRange::new(0, 5)).unwrap_err();
            let SidecarError::Remote { code, .. } = err else {
                panic!("expected Remote error for {}, got {err:?}", outcome.code());
            };
            assert!(
                code.starts_with("E_"),
                "expected E_* error code for {}, got {code}",
                outcome.code()
            );
            assert_eq!(outcome_for_error_code(&code), Some(outcome));
        }
    }

    #[test]
    fn abandoned_warmup_ids_are_absorbed_without_poisoning_routes() {
        let mut routes = Routes::default();
        let _rx1 = routes.register(1).unwrap();
        let rx2 = routes.register(2).unwrap();
        routes.abandon_warmup(&[1]);
        let late = parse_response(r#"{"id":1,"ok":true,"outcome":"selected"}"#, 1).unwrap();
        routes.route(late.clone()).unwrap();
        assert!(routes.fatal.is_none());
        assert_eq!(routes.route(late).unwrap_err().code(), "protocol");
        let ok2 = parse_response(r#"{"id":2,"ok":true,"outcome":"selected"}"#, 2).unwrap();
        routes.route(ok2.clone()).unwrap();
        assert_eq!(rx2.recv().unwrap().unwrap(), ok2);
    }

    #[test]
    fn focused_signature_checked_distinguishes_absent_identity_from_transport_and_remote() {
        let mut client = SidecarClient {
            config: SidecarConfig::resolve(Some(PathBuf::from("missing.exe"))).unwrap(),
            child: None,
            routes: Arc::new(Mutex::new(Routes::default())),
            ids: RequestIds::default(),
            restarts: RestartBudget::default(),
            stderr_lines: Arc::new(Mutex::new(Vec::new())),
            stopped: false,
        };
        assert_eq!(STARTUP_WARMUP_PINGS, 3);
        assert_eq!(STARTUP_WARMUP_BUDGET_MS, 1_000);
        client.stopped = true;
        assert_eq!(
            client.focused_signature_checked(1, 2, 50),
            Err(SidecarError::NotRunning)
        );
        assert_eq!(client.focused_signature(1, 2, 50), None);
    }
}
