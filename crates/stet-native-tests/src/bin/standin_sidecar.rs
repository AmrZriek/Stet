//! Test-only UIA sidecar stand-in for the Phase 4 physical acceptance gates.
//!
//! This is **not** the real sidecar (`crates/stet-uia`). It is a deterministic
//! stdio JSON responder that speaks exactly the §9.1 line protocol
//! `crates/stet-native`'s `SidecarClient` expects, so the production
//! `NativeSession::capture`/`replace` path can be driven against scripted
//! fixture replies without a real UIA target, real windows, or real `SendInput`.
//!
//! Behavior is driven entirely by `STET_STANDIN_*` environment variables, set
//! by the integration test before spawning this exe:
//!
//! - `STET_STANDIN_CAPTURE_OUTCOME` — `selected` (default) or a refusal word
//!   (`protected`, `target_lost`, `denied`, `elevated`, `empty`, `unsupported`,
//!   `timeout`, `ambiguous`, `multiple_ranges`, `truncated`).
//! - `STET_STANDIN_IS_PASSWORD` — `1` to mark the captured control a password
//!   control (produces the `protected` refusal the way the real sidecar does).
//! - `STET_STANDIN_HWND` / `STET_STANDIN_PID` — the fixture identity echoed back
//!   in `selected` replies (must match what the session captured).
//! - `STET_STANDIN_DOCUMENT` — the whole document text returned for `selected`
//!   and `read_range`.
//! - `STET_STANDIN_SELECTION_START` / `STET_STANDIN_SELECTION_END` — the
//!   selected range (UTF-16 units); the selected text is the document slice it
//!   names.
//! - `STET_STANDIN_HANG` — `1` to answer the readiness `ping` and then go
//!   silent on every later op, so the client's budget expires and it exercises
//!   the kill/restart/hung-broker path. This replaces the `--hang`/`--slow`
//!   flags the real sidecar rejects with `exit(2)`.
//! - `STET_STANDIN_CRASH_AFTER_PING` — `1` to exit immediately after the
//!   readiness `ping`, so capture/read_range hit a dead child (parent/child
//!   crash gate).
//! - `STET_STANDIN_SELECTION_RANGES` — `start,end` to report a second
//!   candidate range beside the requested one, so a `selected` reply can name
//!   more than one range and the host's strict single-range guard is driven.
//! - `STET_STANDIN_HANG_AFTER` — hang on capture-ish requests after this many
//!   have been answered (capture/read_range/select_range; `ping` excluded), so
//!   the initial capture can succeed and only revalidation hangs.
//! - `STET_STANDIN_CRASH_AFTER` — exit on capture-ish requests after this many
//!   have been answered, the same shape for a child that dies mid-transaction.
//!
//! Every reply carries the request `id`; an unknown op is answered with
//! `ok:false` and no outcome, exactly as §9.1 requires.

use std::io::{self, BufRead, Write};
use std::sync::LazyLock;
use std::sync::atomic::{AtomicU32, Ordering};

/// Parsed once; the process is short-lived.
struct Env {
    outcome: String,
    is_password: bool,
    hwnd: u64,
    pid: u32,
    document: String,
    sel_start: i32,
    sel_end: i32,
    hang: bool,
    crash_after_ping: bool,
    ping_delay_ms: Option<u64>,
    ambiguous_first: bool,
    read_range_error: Option<String>,
    /// A second candidate range reported beside the requested one, so a
    /// `selected` reply can name more than one range.
    multi_range: Option<(i32, i32)>,
    /// Hang on capture-ish requests after this many have been answered.
    hang_after: Option<u32>,
    /// Exit on capture-ish requests after this many have been answered.
    crash_after: Option<u32>,
}

/// Capture-ish requests answered so far, counted across the process lifetime.
/// `ping`/`shutdown` are not counted: readiness and teardown are not provider
/// work.
static ANSWERED: AtomicU32 = AtomicU32::new(0);
static PING_DELAYED: AtomicU32 = AtomicU32::new(0);

static ENV: LazyLock<Env> = LazyLock::new(|| {
    let get = |k: &str, d: &str| std::env::var(k).unwrap_or_else(|_| d.to_string());
    let top_hwnd = get("STET_STANDIN_HWND", "0").parse().unwrap_or(0);
    let element_hwnd = std::env::var("STET_STANDIN_ELEMENT_HWND")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(top_hwnd);
    Env {
        outcome: get("STET_STANDIN_CAPTURE_OUTCOME", "selected"),
        is_password: get("STET_STANDIN_IS_PASSWORD", "0") == "1",
        hwnd: element_hwnd,
        pid: get("STET_STANDIN_PID", "0").parse().unwrap_or(0),
        document: get("STET_STANDIN_DOCUMENT", "hello world"),
        sel_start: get("STET_STANDIN_SELECTION_START", "0")
            .parse()
            .unwrap_or(0),
        sel_end: get("STET_STANDIN_SELECTION_END", "5").parse().unwrap_or(5),
        hang: get("STET_STANDIN_HANG", "0") == "1",
        crash_after_ping: get("STET_STANDIN_CRASH_AFTER_PING", "0") == "1",
        ping_delay_ms: get("STET_STANDIN_PING_DELAY_MS", "")
            .parse()
            .ok()
            .filter(|ms| *ms > 0),
        ambiguous_first: get("STET_STANDIN_AMBIGUOUS_FIRST", "0") == "1",
        read_range_error: {
            let v = get("STET_STANDIN_READ_RANGE_ERROR", "");
            if v.is_empty() { None } else { Some(v) }
        },
        multi_range: get("STET_STANDIN_SELECTION_RANGES", "")
            .split(';')
            .find_map(|pair| {
                let mut parts = pair.split(',');
                let start = parts.next()?.trim().parse().ok()?;
                let end = parts.next()?.trim().parse().ok()?;
                Some((start, end))
            }),
        hang_after: get("STET_STANDIN_HANG_AFTER", "").parse().ok(),
        crash_after: get("STET_STANDIN_CRASH_AFTER", "").parse().ok(),
    }
});

/// UTF-16 unit count, the unit the wire contract uses for offsets.
fn utf16_units(s: &str) -> usize {
    s.encode_utf16().count()
}

/// Minimal JSON string escaping for replies.
fn json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Extract a top-level integer field by naive scan. The stand-in only needs
/// `id`, `op`, `start`, `end`; a full parser is unnecessary and this binary is
/// test-only.
fn field_i64(line: &str, key: &str) -> Option<i64> {
    let pat = format!("\"{key}\":");
    let at = line.find(&pat)? + pat.len();
    let rest = &line[at..];
    let mut end = 0;
    for (i, c) in rest.char_indices() {
        if c.is_ascii_digit() || (i == 0 && c == '-') {
            end = i + 1;
        } else if i > 0 && !(c.is_ascii_digit() || c == '-') {
            break;
        }
    }
    rest[..end].parse().ok()
}

fn field_str(line: &str, key: &str) -> Option<String> {
    let pat = format!("\"{key}\":");
    let at = line.find(&pat)? + pat.len();
    let rest = line[at..].trim_start();
    if !rest.starts_with('"') {
        return None;
    }
    let bytes = rest.as_bytes();
    let mut out = String::new();
    let mut i = 1;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' if i + 1 < bytes.len() => {
                match bytes[i + 1] {
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    _ => {}
                }
                i += 2;
            }
            b'"' => return Some(out),
            _ => {
                let ch = rest[i..].chars().next()?;
                out.push(ch);
                i += ch.len_utf8();
            }
        }
    }
    None
}

/// The \`selected\` capture/read data payload (§9.1): every required field, with
/// \`document_complete\` true so the parent accepts a complete-document readback.
fn selected_data(start: i32, end: i32) -> String {
    let env = &*ENV;
    let doc = &env.document;
    let units: Vec<u16> = doc.encode_utf16().collect();
    let s = start.max(0) as usize;
    let e = (end.max(0) as usize).min(units.len());
    let original = units
        .get(s..e)
        .map(String::from_utf16_lossy)
        .unwrap_or_default();
    format!(
        concat!(
            "\"data\":{{",
            "\"pid\":{pid},\"hwnd\":{hwnd},",
            "\"control_type\":\"Edit\",\"class_name\":\"Edit\",\"automation_id\":\"edit-main\",",
            "\"is_password\":{is_password},",
            "\"capture_method\":\"uia\",",
            "\"selection_ranges\":{ranges},",
            "\"text\":{original},",
            "\"text_utf8_len\":{original_len},",
            "\"text_sha256\":\"stet-standin\",",
            "\"document_text\":{doc},",
            "\"document_complete\":true,",
            "\"document_units_total\":{doc_units},",
            "\"element_runtime_id\":[1,2]",
            "}}"
        ),
        pid = env.pid,
        hwnd = env.hwnd,
        is_password = env.is_password,
        ranges = ranges_json(start, end),
        original = json_str(&original),
        original_len = original.len(),
        doc = json_str(doc),
        doc_units = utf16_units(doc),
    )
}

/// The selection ranges a \`selected\` reply names. Normally exactly the requested
/// range; the multi-range fixture adds a second candidate so the host-side
/// exactly-one-contiguous-range guard can be driven without a real
/// multi-selection desktop target.
fn ranges_json(start: i32, end: i32) -> String {
    let mut ranges = String::new();
    ranges.push_str(r#"[{"start":"#);
    ranges.push_str(&start.to_string());
    ranges.push_str(r#","end":"#);
    ranges.push_str(&end.to_string());
    ranges.push('}');
    if let Some((other_start, other_end)) = ENV.multi_range {
        ranges.push_str(r#",{"start":"#);
        ranges.push_str(&other_start.to_string());
        ranges.push_str(r#","end":"#);
        ranges.push_str(&other_end.to_string());
        ranges.push('}');
    }
    ranges.push(']');
    ranges
}

/// One response line for a parsed request.
fn respond(id: i64, op: &str, start: i32, end: i32, witness: bool) -> String {
    let env = &*ENV;
    match op {
        // `read_range`, `capture`, `witness` and `select_range` answer with the
        // same selected payload, or the same refusal. A capture-only override
        // lets the clipboard fallback be reached while the witness succeeds.
        "read_range" | "capture" | "witness" | "select_range" => {
            if matches!(op, "read_range" | "select_range")
                && let Some(code) = &env.read_range_error
            {
                return format!(
                    "{{\"id\":{id},\"ok\":false,\"outcome\":null,\"error\":\"{code}\"}}"
                );
            }
            if op == "capture"
                && !witness
                && env.ambiguous_first
                && ANSWERED.load(Ordering::SeqCst) == 1
            {
                return refusal(id, "ambiguous");
            }
            let unsupported_capture = op == "capture"
                && !witness
                && std::env::var("STET_STANDIN_CAPTURE_UNSUPPORTED")
                    .ok()
                    .as_deref()
                    == Some("1");
            if env.outcome == "selected" && !unsupported_capture {
                format!(
                    "{{\"id\":{id},\"ok\":true,\"outcome\":\"selected\",{}}}",
                    selected_data(start, end)
                )
            } else {
                refusal(
                    id,
                    if unsupported_capture {
                        "unsupported"
                    } else {
                        &env.outcome
                    },
                )
            }
        }
        "focused_signature" => format!(
            "{{\"id\":{id},\"ok\":true,\"data\":{{\"control_type\":\"Edit\",\"class_name\":\"Edit\",\"automation_id\":\"edit-main\",\"element_runtime_id\":[1,2]}}}}"
        ),
        "ping" => {
            if let Some(delay_ms) = env.ping_delay_ms
                && PING_DELAYED.swap(1, Ordering::SeqCst) == 0
            {
                std::thread::sleep(std::time::Duration::from_millis(delay_ms));
            }
            format!("{{\"id\":{id},\"ok\":true,\"outcome\":\"selected\"}}")
        }
        "shutdown" => format!("{{\"id\":{id},\"ok\":true,\"outcome\":\"selected\"}}"),
        _ => format!("{{\"id\":{id},\"ok\":false,\"error\":\"E_BAD_REQUEST\"}}"),
    }
}

/// A refusal reply: `ok:false` with the outcome word and its `E_*` code, so the
/// client's `outcome_for_error_code` maps it to the right `CaptureOutcome`.
fn refusal(id: i64, outcome: &str) -> String {
    let code = match outcome {
        "protected" => "E_PROTECTED_FIELD",
        "target_lost" => "E_TARGET_LOST",
        "denied" => "E_ACCESS_DENIED",
        "elevated" => "E_ELEVATED",
        "empty" => "E_EMPTY_SELECTION",
        "unsupported" => "E_NO_TEXT_PATTERN",
        "timeout" => "E_DEADLINE_EXCEEDED",
        "ambiguous" => "E_AMBIGUOUS_RANGE",
        "multiple_ranges" => "E_MULTIPLE_RANGES",
        "truncated" => "E_TRUNCATED",
        // The password control is reported as `protected` by the real sidecar.
        _ => "E_PROTECTED_FIELD",
    };
    format!(
        "{{\"id\":{id},\"ok\":true,\"outcome\":\"{outcome}\",\"error\":\"{code}\",\"is_password\":{pw}}}",
        pw = ENV.is_password
    )
}

fn main() {
    // Force lazy env read once at startup so a malformed var fails fast.
    let env = &*ENV;
    let stdin = io::stdin();
    let mut out = io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let line = line.trim().to_string();
        if line.is_empty() {
            continue;
        }
        let id = field_i64(&line, "id").unwrap_or(0);
        let op = field_str(&line, "op").unwrap_or_default();
        if env.crash_after_ping && op == "ping" {
            let _ = writeln!(out, "{{\"id\":{id},\"ok\":true,\"outcome\":\"selected\"}}");
            let _ = out.flush();
            // Crash: exit without answering anything else.
            std::process::exit(0);
        }
        // Scripted provider lifetime failure: count answered capture-ish
        // requests and fail the next one. This lets a test make the initial
        // capture succeed and have only the revalidation (or the read-back)
        // hang or die, which is the provider-lifetime case the contract names.
        if matches!(op.as_str(), "capture" | "read_range" | "select_range") {
            let answered = ANSWERED.fetch_add(1, Ordering::SeqCst) + 1;
            if env.crash_after.is_some_and(|limit| answered > limit) {
                std::process::exit(0);
            }
            if env.hang_after.is_some_and(|limit| answered > limit) {
                loop {
                    std::thread::sleep(std::time::Duration::from_secs(3600));
                }
            }
        }
        // The hang begins only after the readiness ping, so `start` succeeds and
        // the stall lands during capture — the hung-broker path the contract
        // exercises. Stay alive so the client's kill is meaningful.
        if env.hang && op != "ping" {
            loop {
                std::thread::sleep(std::time::Duration::from_secs(3600));
            }
        }
        let start = field_i64(&line, "start").unwrap_or(ENV.sel_start as i64) as i32;
        let end = field_i64(&line, "end").unwrap_or(ENV.sel_end as i64) as i32;
        let _ = writeln!(
            out,
            "{}",
            respond(id, &op, start, end, line.contains("\"witness\":true"))
        );
        let _ = out.flush();
    }
}
