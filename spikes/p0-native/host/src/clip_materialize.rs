//! Delayed-format materialization helper (`clip-materialize`, §7).
//!
//! Any clipboard format needing materialization (delayed rendering via
//! `SetClipboardData` with a null handle) is fetched through a killable
//! helper process — this binary re-invoked as `stet-p0-native
//! clip-materialize` — over inherited anonymous stdio pipes with framed,
//! bounded messages. The helper never runs on the OLE STA thread and never
//! in the host worker; the *caller* enforces `MATERIALIZE_TIMEOUT_MS` by
//! killing the helper on timeout, after which the job is refused with
//! `refused(materialization_timeout)` and the clipboard is untouched.
//!
//! Wire (one JSON object per line, ≤1 MiB, stderr = diagnostics):
//!
//! * request: `{"op":"materialize","id":<u64>,"format":<u32>}`
//! * success: `{"id":<u64>,"ok":true,"size":<usize>,"sha256":"<hex>","bytes_hex":"..."}`
//! * failure: `{"id":<u64>,"ok":false,"error":"<code>","detail":"..."}`

use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::time::{Duration, Instant};

use crate::clip::ClipError;

/// §7: the caller kills the helper past this budget and refuses with
/// `materialization_timeout`, without mutating the clipboard.
pub const MATERIALIZE_TIMEOUT_MS: u64 = 1000;

/// Framing cap shared with §9 (one JSON object per line, ≤1 MiB).
pub const MAX_LINE_BYTES: usize = 1024 * 1024;

/// Pure outcome of one materialization wait.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaterializeOutcome {
    Completed,
    TimedOut,
}

/// Pure deadline decision used by the caller: anything at or past the
/// budget is a timeout (a zero budget means "do not start").
pub fn decide_wait(elapsed_ms: u64, budget_ms: u64, answered: bool) -> MaterializeOutcome {
    if answered && elapsed_ms < budget_ms {
        MaterializeOutcome::Completed
    } else if answered && elapsed_ms >= budget_ms {
        // An answer that arrives after the budget is still a timeout: the
        // caller has already killed the helper and refused the job.
        MaterializeOutcome::TimedOut
    } else if elapsed_ms >= budget_ms {
        MaterializeOutcome::TimedOut
    } else {
        MaterializeOutcome::Completed
    }
}

/// One parsed materialization request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MaterializeRequest {
    pub id: u64,
    pub format: u32,
}

/// Strict parse of a helper request line. Unknown ops and mistyped fields
/// are protocol violations, never guesses.
pub fn parse_request(line: &str) -> Result<MaterializeRequest, String> {
    if line.len() > MAX_LINE_BYTES {
        return Err(format!(
            "request of {} bytes exceeds the {MAX_LINE_BYTES} byte limit",
            line.len()
        ));
    }
    let value = crate::json::parse(line).map_err(|err| format!("malformed request line: {err}"))?;
    let op = value
        .require_str("op")
        .map_err(|err| format!("protocol violation: {err}"))?;
    if op != "materialize" {
        return Err(format!("protocol violation: unknown op `{op}`"));
    }
    let id = value
        .require_u64("id")
        .map_err(|err| format!("protocol violation: {err}"))?;
    let format = value
        .require_u32("format")
        .map_err(|err| format!("protocol violation: {err}"))?;
    Ok(MaterializeRequest { id, format })
}

/// Success response line for `id` carrying `bytes`.
pub fn response_ok(id: u64, bytes: &[u8]) -> String {
    let mut hex = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        hex.push(char::from_digit(u32::from(byte >> 4), 16).unwrap_or('0'));
        hex.push(char::from_digit(u32::from(byte & 0x0F), 16).unwrap_or('0'));
    }
    crate::json::Json::object(vec![
        ("id", crate::json::Json::Int(id.min(i64::MAX as u64) as i64)),
        ("ok", crate::json::Json::Bool(true)),
        (
            "size",
            crate::json::Json::Int(bytes.len().min(i64::MAX as usize) as i64),
        ),
        (
            "sha256",
            crate::json::Json::string(crate::clip::fingerprint(bytes)),
        ),
        ("bytes_hex", crate::json::Json::string(hex)),
    ])
    .to_line()
}

/// Failure response line for `id`.
pub fn response_err(id: Option<u64>, code: &str, detail: &str) -> String {
    crate::json::Json::object(vec![
        (
            "id",
            id.map(|id| crate::json::Json::Int(id.min(i64::MAX as u64) as i64))
                .unwrap_or(crate::json::Json::Null),
        ),
        ("ok", crate::json::Json::Bool(false)),
        ("error", crate::json::Json::string(code)),
        ("detail", crate::json::Json::string(detail)),
    ])
    .to_line()
}

/// Parse one helper response line into its bytes. The caller compares the
/// sha256 itself; a mismatch is a protocol violation.
pub fn parse_response(line: &str, expected_id: u64) -> Result<Vec<u8>, String> {
    let value =
        crate::json::parse(line).map_err(|err| format!("malformed response line: {err}"))?;
    let id = value
        .require_u64("id")
        .map_err(|err| format!("protocol violation: {err}"))?;
    if id != expected_id {
        return Err(format!(
            "response id {id} does not match request id {expected_id}"
        ));
    }
    let ok = value
        .require_bool("ok")
        .map_err(|err| format!("protocol violation: {err}"))?;
    if !ok {
        let code = value.get("error").and_then(|v| v.as_str()).unwrap_or("");
        let detail = value.get("detail").and_then(|v| v.as_str()).unwrap_or("");
        return Err(format!("helper error {code}: {detail}"));
    }
    let hex = value
        .require_str("bytes_hex")
        .map_err(|err| format!("protocol violation: {err}"))?;
    if !hex.len().is_multiple_of(2) {
        return Err("protocol violation: bytes_hex has odd length".to_string());
    }
    let mut bytes = Vec::with_capacity(hex.len() / 2);
    let raw = hex.as_bytes();
    let mut i = 0;
    while i < raw.len() {
        let pair = std::str::from_utf8(&raw[i..i + 2])
            .map_err(|_| "bytes_hex is not ASCII".to_string())?;
        let byte = u8::from_str_radix(pair, 16).map_err(|_| "bytes_hex is not hex".to_string())?;
        bytes.push(byte);
        i += 2;
    }
    let observed = crate::clip::fingerprint(&bytes);
    if let Some(expected) = value.get("sha256").and_then(|v| v.as_str())
        && observed != expected
    {
        return Err("protocol violation: sha256 mismatch".to_string());
    }
    Ok(bytes)
}

/// Caller side: spawn this binary as the helper, hand it one request, and
/// enforce `budget_ms` (default [`MATERIALIZE_TIMEOUT_MS`]). On timeout the
/// child is killed and [`ClipError::MaterializationTimeout`] is returned;
/// the clipboard is never mutated by this path.
pub fn request_materialize(
    helper_exe: &std::path::Path,
    format: u32,
    budget_ms: u64,
) -> Result<Vec<u8>, ClipError> {
    let mut child = std::process::Command::new(helper_exe)
        .arg("clip-materialize")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .creation_flags(0x0800_0000)
        .spawn()
        .map_err(|err| ClipError::Win32(format!("spawning materialize helper failed: {err}")))?;
    let request = crate::json::Json::object(vec![
        ("op", crate::json::Json::string("materialize")),
        ("id", crate::json::Json::Int(1)),
        ("format", crate::json::Json::Int(i64::from(format))),
    ])
    .to_line();
    let stdin = child.stdin.take();
    let stdout = child.stdout.take();
    let (tx, rx) = std::sync::mpsc::channel::<Result<Vec<u8>, String>>();
    let _reader = std::thread::Builder::new()
        .name("materialize-reader".into())
        .spawn(move || {
            let answer = (|| -> Result<Vec<u8>, String> {
                if let Some(mut stdin) = stdin {
                    let _ = writeln!(stdin, "{request}");
                    let _ = stdin.flush();
                    drop(stdin);
                }
                let stdout = stdout.ok_or_else(|| "helper stdout unavailable".to_string())?;
                let mut reader = BufReader::new(stdout);
                let mut line = String::new();
                reader
                    .read_line(&mut line)
                    .map_err(|err| format!("reading helper stdout failed: {err}"))?;
                while line.ends_with('\n') || line.ends_with('\r') {
                    line.pop();
                }
                parse_response(&line, 1)
            })();
            let _ = tx.send(answer);
        });
    let start = Instant::now();
    let budget = Duration::from_millis(budget_ms);
    let elapsed = start.elapsed();
    if elapsed >= budget {
        let _ = child.kill();
        let _ = child.wait();
        return Err(ClipError::MaterializationTimeout { format });
    }
    match rx.recv_timeout(budget - elapsed) {
        Ok(Ok(bytes)) => Ok(bytes),
        Ok(Err(detail)) => {
            let _ = child.wait();
            if detail.contains("timeout") {
                Err(ClipError::MaterializationTimeout { format })
            } else {
                Err(ClipError::Win32(detail))
            }
        }
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
            let _ = child.kill();
            let _ = child.wait();
            Err(ClipError::MaterializationTimeout { format })
        }
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
            let _ = child.wait();
            Err(ClipError::Win32(
                "materialize helper exited without answering".to_string(),
            ))
        }
    }
}

/// Helper-process entry: read framed requests on stdin, materialize each
/// format from the clipboard, write framed responses on stdout. Runs until
/// EOF. This is the child side; the caller enforces the deadline.
pub fn helper_entry() -> i32 {
    let stdin = std::io::stdin();
    let mut reader = BufReader::new(stdin.lock());
    let mut out = std::io::BufWriter::new(std::io::stdout());
    let mut line = String::new();
    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {}
            Err(err) => {
                eprintln!("clip-materialize: stdin read failed: {err}");
                return 1;
            }
        }
        let trimmed = line.trim_end_matches(['\n', '\r']).to_string();
        if trimmed.is_empty() {
            continue;
        }
        let (id, response) = match parse_request(&trimmed) {
            Ok(request) => match helper_read_format(request.format) {
                Ok(bytes) => (Some(request.id), response_ok(request.id, &bytes)),
                Err(detail) => (
                    Some(request.id),
                    response_err(Some(request.id), "materialize_failed", &detail),
                ),
            },
            Err(detail) => (None, response_err(None, "protocol", &detail)),
        };
        let _ = id;
        out.write_all(response.as_bytes()).unwrap_or(());
        out.write_all(b"\n").unwrap_or(());
        let _ = out.flush();
    }
    0
}

/// Read one format's bytes on this (helper) thread. The helper is a
/// console process without an STA owner HWND, so it opens the clipboard
/// ownerless; a null handle means delayed rendering that this helper
/// cannot satisfy.
fn helper_read_format(format: u32) -> Result<Vec<u8>, String> {
    unsafe {
        use windows::Win32::Foundation::HGLOBAL;
        use windows::Win32::System::DataExchange::{
            CloseClipboard, GetClipboardData, OpenClipboard,
        };
        use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
        OpenClipboard(None).map_err(|_| "OpenClipboard failed".to_string())?;
        let result = (|| -> Result<Vec<u8>, String> {
            let handle =
                GetClipboardData(format).map_err(|_| "format not available".to_string())?;
            if handle.is_invalid() {
                return Err("delayed rendering cannot be satisfied here".to_string());
            }
            let global = HGLOBAL(handle.0);
            let size = GlobalSize(global);
            if size == 0 {
                return Ok(Vec::new());
            }
            if size > MAX_LINE_BYTES / 2 {
                return Err("format exceeds the helper frame budget".to_string());
            }
            let ptr = GlobalLock(global);
            if ptr.is_null() {
                return Err("GlobalLock failed".to_string());
            }
            let bytes = std::slice::from_raw_parts(ptr as *const u8, size).to_vec();
            let _ = GlobalUnlock(global);
            Ok(bytes)
        })();
        let _ = CloseClipboard();
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wait_decision_honors_budget() {
        assert_eq!(
            decide_wait(10, MATERIALIZE_TIMEOUT_MS, true),
            MaterializeOutcome::Completed
        );
        assert_eq!(
            decide_wait(MATERIALIZE_TIMEOUT_MS, MATERIALIZE_TIMEOUT_MS, false),
            MaterializeOutcome::TimedOut
        );
        assert_eq!(
            decide_wait(MATERIALIZE_TIMEOUT_MS + 1, MATERIALIZE_TIMEOUT_MS, true),
            MaterializeOutcome::TimedOut
        );
        assert_eq!(decide_wait(0, 0, false), MaterializeOutcome::TimedOut);
    }

    #[test]
    fn request_round_trip() {
        let request = MaterializeRequest { id: 7, format: 13 };
        let line = crate::json::Json::object(vec![
            ("op", crate::json::Json::string("materialize")),
            ("id", crate::json::Json::Int(7)),
            ("format", crate::json::Json::Int(13)),
        ])
        .to_line();
        assert_eq!(parse_request(&line), Ok(request));
        assert!(parse_request(r#"{"op":"nope","id":1,"format":13}"#).is_err());
    }

    #[test]
    fn response_round_trip_with_digest_check() {
        let bytes = b"hello".to_vec();
        let line = response_ok(3, &bytes);
        assert_eq!(parse_response(&line, 3), Ok(bytes));
        assert!(parse_response(&line, 4).is_err());
        // Corrupt one hex digit of the payload: the sha256 check must fail.
        let tampered = line.replacen("68656c6c6f", "68656c6c60", 1);
        assert!(parse_response(&tampered, 3).is_err());
    }

    #[test]
    fn error_response_parses_as_failure() {
        let line = response_err(Some(9), "materialize_failed", "gone");
        assert!(parse_response(&line, 9).is_err());
    }
}
