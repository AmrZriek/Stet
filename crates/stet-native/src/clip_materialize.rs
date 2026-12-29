//! Killable clipboard helper (`clip-materialize`, §7).
//!
//! The sibling `stet-v2-clipboard clip-materialize` helper is the only
//! process that calls `GetClipboardData` on the host's behalf: a delayed
//! format makes that call synchronously ask its owner to render, and the
//! owner can take as long as it likes. The helper may block; the *caller*
//! enforces [`MATERIALIZE_TIMEOUT_MS`] as an absolute deadline across spawn,
//! request, read and cleanup, kills the helper past it and reaps it within a
//! bounded wait — the STA thread never runs a provider call. The helper never
//! writes to the clipboard.
//!
//! Wire (stderr = diagnostics):
//!
//! * request (one JSON object per line, <= [`MAX_LINE_BYTES`]):
//!   `{"op":"materialize","id":<u64>,"format":<u32>}`
//!   `{"op":"snapshot","id":<u64>}`
//! * materialize success:
//!   `{"id":<u64>,"ok":true,"size":<usize>,"sha256":"<hex>","bytes_hex":"..."}`
//!   — hex-framed, so one format is capped at [`MATERIALIZE_MAX_BYTES`].
//! * snapshot success: a header line
//!   `{"id":<u64>,"ok":true,"empty":<bool>,"seq":<u32>,"total":<usize>,
//!     "formats":[{"id":<u32>,"name":"...","size":<usize>,"sha256":"..."}],
//!     "synthesised":[{"id":<u32>,"name":"..."}]}`
//!   followed by exactly `total` raw bytes (concatenated in `formats`
//!   order). Binary payload framing is what keeps the aggregate bounded by
//!   the 32 MiB snapshot cap instead of the 1 MiB line cap.
//! * failure:
//!   `{"id":<u64|null>,"ok":false,"error":"<code>","detail":"...",
//!     "format":<u32>?,"name":"..."?,"total":<usize>?}`
//!   — the optional structured fields are how the caller rebuilds a typed
//!   error; it never parses `detail` prose.
//!
//! Every response field is mandatory: a frame that omits `size` or `sha256`
//! is a protocol violation, never "trust the bytes anyway".

use std::fs::File as ChildStdout;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::System::IO::CancelSynchronousIo;
use windows::Win32::System::Threading::WaitForSingleObject;

use crate::clip::{ClipError, FormatBlob, MAX_SNAPSHOT_BYTES, Snapshot};

/// §7: the caller kills the helper past this budget and refuses with
/// `materialization_timeout`, without mutating the clipboard.
pub const MATERIALIZE_TIMEOUT_MS: u64 = 1000;

/// Framing cap for the JSON request/header lines (one JSON object per line).
pub const MAX_LINE_BYTES: usize = 1024 * 1024;

/// Hex-framed materialize responses carry the payload plus its header inside
/// one line, so a single format is capped at half a line. Whole snapshots use
/// the binary payload framing instead and are bounded by the 32 MiB cap.
pub const MATERIALIZE_MAX_BYTES: usize = MAX_LINE_BYTES / 2;

/// How long the caller waits for a terminated helper to be reaped before
/// dropping its handle. TerminateProcess is asynchronous; this bounds the
/// wait without making cleanup unbounded.
const REAP_BUDGET_MS: u64 = 2000;

/// Pure outcome of one materialization wait.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaterializeOutcome {
    Completed,
    TimedOut,
}

/// Pure deadline decision used by the caller: only an answer that arrived
/// inside the budget completes; anything else — an answer at or past the
/// budget, no answer at all, or a zero budget ("do not start") — is a
/// timeout. With exactly two outcomes there is no honest third state for
/// "still waiting", so an unanswered wait is reported as a timeout.
pub fn decide_wait(elapsed_ms: u64, budget_ms: u64, answered: bool) -> MaterializeOutcome {
    if answered && elapsed_ms < budget_ms {
        MaterializeOutcome::Completed
    } else {
        // An answer past the budget is still a timeout: the caller has
        // already killed the helper and refused the job.
        MaterializeOutcome::TimedOut
    }
}

/// One parsed helper request. Unknown ops and mistyped fields are protocol
/// violations, never guesses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HelperRequest {
    Materialize { id: u64, format: u32 },
    Snapshot { id: u64 },
}

/// Strict parse of a helper request line.
pub fn parse_request(line: &str) -> Result<HelperRequest, String> {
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
    let id = value
        .require_u64("id")
        .map_err(|err| format!("protocol violation: {err}"))?;
    match op {
        "materialize" => {
            let format = value
                .require_u32("format")
                .map_err(|err| format!("protocol violation: {err}"))?;
            Ok(HelperRequest::Materialize { id, format })
        }
        "snapshot" => Ok(HelperRequest::Snapshot { id }),
        other => Err(format!("protocol violation: unknown op `{other}`")),
    }
}

/// Success response line for one materialized format.
pub fn response_ok(id: u64, bytes: &[u8]) -> String {
    let mut hex = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        hex.push(char::from_digit(u32::from(byte >> 4), 16).unwrap_or('0'));
        hex.push(char::from_digit(u32::from(byte & 0x0F), 16).unwrap_or('0'));
    }
    crate::json::Json::object(vec![
        ("id", crate::json::Json::UInt(id)),
        ("ok", crate::json::Json::Bool(true)),
        ("size", crate::json::Json::UInt(bytes.len() as u64)),
        (
            "sha256",
            crate::json::Json::string(crate::clip::fingerprint(bytes)),
        ),
        ("bytes_hex", crate::json::Json::string(hex)),
    ])
    .to_line()
}

/// Failure response line for `id`, without structured fields.
pub fn response_err(id: Option<u64>, code: &str, detail: &str) -> String {
    response_err_fields(id, code, detail, None, None, None)
}

/// Failure response line carrying the structured fields the caller maps onto
/// a typed [`ClipError`]. A code alone would force prose parsing.
pub fn response_err_fields(
    id: Option<u64>,
    code: &str,
    detail: &str,
    format: Option<u32>,
    name: Option<&str>,
    total: Option<usize>,
) -> String {
    let mut entries = vec![
        (
            "id",
            id.map(crate::json::Json::UInt)
                .unwrap_or(crate::json::Json::Null),
        ),
        ("ok", crate::json::Json::Bool(false)),
        ("error", crate::json::Json::string(code)),
        ("detail", crate::json::Json::string(detail)),
    ];
    if let Some(format) = format {
        entries.push(("format", crate::json::Json::Int(i64::from(format))));
    }
    if let Some(name) = name {
        entries.push(("name", crate::json::Json::string(name)));
    }
    if let Some(total) = total {
        entries.push(("total", crate::json::Json::UInt(total as u64)));
    }
    crate::json::Json::object(entries).to_line()
}

/// Failure frame for a helper-side [`ClipError`], with its structured fields.
pub fn snapshot_error_line(id: Option<u64>, err: &ClipError) -> String {
    let (format, name, total) = match err {
        ClipError::UnsupportedFormat { format, name } => (Some(*format), Some(name.as_str()), None),
        ClipError::SnapshotTooLarge { total } => (None, None, Some(*total)),
        _ => (None, None, None),
    };
    response_err_fields(id, err.code(), &err.describe(), format, name, total)
}

/// One format entry of a snapshot header.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnapshotFormatHeader {
    pub format: u32,
    pub name: String,
    pub size: usize,
    pub sha256: [u8; 32],
}

/// The parsed header of a snapshot response. The payload that follows the
/// header line carries the bytes in `formats` order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnapshotHeader {
    pub id: u64,
    pub seq: u32,
    pub initial_seq: Option<u32>,
    pub empty: bool,
    pub total: usize,
    pub formats: Vec<SnapshotFormatHeader>,
    pub synthesised: Vec<(u32, String)>,
}

impl SnapshotHeader {
    /// Each format is read directly into its final detached buffer. There is
    /// no additional aggregate payload allocation in the parent process.
    fn read_snapshot(self, reader: &mut impl Read) -> Result<Snapshot, HelperError> {
        let mut blobs = Vec::with_capacity(self.formats.len());
        for entry in self.formats {
            let mut bytes = vec![0u8; entry.size];
            reader.read_exact(&mut bytes).map_err(|err| {
                HelperError::Protocol(format!(
                    "reading snapshot format {} ({}) failed: {err}",
                    entry.format, entry.name
                ))
            })?;
            if crate::sha256::digest(&bytes) != entry.sha256 {
                return Err(HelperError::Protocol(format!(
                    "snapshot sha256 mismatch for format {} ({})",
                    entry.format, entry.name
                )));
            }
            blobs.push(FormatBlob {
                format: entry.format,
                name: entry.name,
                bytes,
            });
        }
        Ok(Snapshot {
            seq: self.seq,
            initial_seq: self.initial_seq,
            blobs,
            synthesised: self.synthesised,
            empty: self.empty,
        })
    }

    #[cfg(test)]
    pub fn into_snapshot(self, payload: &[u8]) -> Result<Snapshot, HelperError> {
        if payload.len() != self.total {
            return Err(HelperError::Protocol(format!(
                "snapshot payload of {} bytes does not match the declared {}",
                payload.len(),
                self.total
            )));
        }
        self.read_snapshot(&mut std::io::Cursor::new(payload))
    }
}

/// Build only the bounded success header. The helper streams each existing
/// format buffer directly to stdout, without a second whole-snapshot copy.
pub fn snapshot_response_ok(id: u64, snapshot: &Snapshot) -> String {
    let mut formats = Vec::with_capacity(snapshot.blobs.len());
    for blob in &snapshot.blobs {
        formats.push(crate::json::Json::object(vec![
            ("id", crate::json::Json::Int(i64::from(blob.format))),
            ("name", crate::json::Json::string(&blob.name)),
            ("size", crate::json::Json::UInt(blob.bytes.len() as u64)),
            ("sha256", crate::json::Json::string(blob.sha256_hex())),
        ]));
    }
    let synthesised: Vec<crate::json::Json> = snapshot
        .synthesised
        .iter()
        .map(|(format, name)| {
            crate::json::Json::object(vec![
                ("id", crate::json::Json::Int(i64::from(*format))),
                ("name", crate::json::Json::string(name)),
            ])
        })
        .collect();
    let mut fields = vec![
        ("id", crate::json::Json::UInt(id)),
        ("ok", crate::json::Json::Bool(true)),
        ("empty", crate::json::Json::Bool(snapshot.empty)),
        ("seq", crate::json::Json::Int(i64::from(snapshot.seq))),
        (
            "total",
            crate::json::Json::UInt(snapshot.total_bytes() as u64),
        ),
        ("formats", crate::json::Json::Array(formats)),
        ("synthesised", crate::json::Json::Array(synthesised)),
    ];
    if snapshot.initial_sequence() != snapshot.seq {
        fields.push((
            "initial_seq",
            crate::json::Json::Int(i64::from(snapshot.initial_sequence())),
        ));
    }
    crate::json::Json::object(fields).to_line()
}

/// Typed helper outcomes. `Reported` keeps the structured fields so the
/// caller never parses `detail` prose, and a `Timeout` is decided only by the
/// absolute deadline — never by matching words in a payload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HelperError {
    /// The absolute materialization deadline expired.
    Timeout,
    /// A helper or IO worker could not be confirmed terminated within cleanup.
    /// Its handles are retained; no response is ever accepted as success.
    Cleanup(String),
    /// The frame violated the documented protocol.
    Protocol(String),
    /// The helper reported a failure of its own.
    Reported {
        code: String,
        detail: String,
        format: Option<u32>,
        name: Option<String>,
        total: Option<usize>,
    },
}

impl std::fmt::Display for HelperError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            HelperError::Timeout => f.write_str("the helper deadline expired"),
            HelperError::Cleanup(detail) => write!(f, "helper cleanup failed: {detail}"),
            HelperError::Protocol(detail) => write!(f, "protocol violation: {detail}"),
            HelperError::Reported { code, detail, .. } => write!(f, "helper {code}: {detail}"),
        }
    }
}

impl std::error::Error for HelperError {}

fn map_helper_error(err: HelperError, format: Option<u32>) -> ClipError {
    match err {
        HelperError::Timeout => ClipError::MaterializationTimeout { format },
        HelperError::Cleanup(detail) => ClipError::HelperCleanup(detail),
        HelperError::Protocol(detail) => ClipError::HelperProtocol(detail),
        HelperError::Reported {
            code,
            detail,
            format: reported_format,
            name,
            total,
        } => match code.as_str() {
            "unsupported_clipboard_format" => match (reported_format, name) {
                (Some(format), Some(name)) => ClipError::UnsupportedFormat { format, name },
                _ => ClipError::HelperProtocol(format!(
                    "unsupported_clipboard_format without format/name: {detail}"
                )),
            },
            "snapshot_too_large" => match total {
                Some(total) => ClipError::SnapshotTooLarge { total },
                None => ClipError::HelperProtocol(format!(
                    "snapshot_too_large without a total: {detail}"
                )),
            },
            "clipboard_changed" => ClipError::ClipboardChanged,
            other => ClipError::Win32(format!("helper {other}: {detail}")),
        },
    }
}

/// Caller side: fetch one delayed format through the killable helper, kill
/// and reap it past `budget_ms`, and refuse with `materialization_timeout`.
/// The clipboard is never mutated by this path.
pub fn request_materialize(
    helper_exe: &Path,
    format: u32,
    budget_ms: u64,
) -> Result<Vec<u8>, ClipError> {
    let request = crate::json::Json::object(vec![
        ("op", crate::json::Json::string("materialize")),
        ("id", crate::json::Json::Int(1)),
        ("format", crate::json::Json::Int(i64::from(format))),
    ])
    .to_line();
    run_helper(helper_exe, budget_ms, request, move |stdout| {
        read_materialize_response(stdout, 1)
    })
    .map_err(|err| map_helper_error(err, Some(format)))
}

/// Caller side: read the whole clipboard through the killable helper. The
/// returned snapshot is a detached, verified copy; the host's STA thread
/// never ran a provider call.
pub fn request_snapshot(helper_exe: &Path, budget_ms: u64) -> Result<Snapshot, ClipError> {
    let request = crate::json::Json::object(vec![
        ("op", crate::json::Json::string("snapshot")),
        ("id", crate::json::Json::Int(1)),
    ])
    .to_line();
    run_helper(helper_exe, budget_ms, request, move |stdout| {
        read_snapshot_response(stdout, 1)
    })
    .map_err(|err| map_helper_error(err, None))
}

fn spawn_helper(helper_exe: &Path) -> Result<Child, String> {
    let (mut owned, stdout, stderr) =
        crate::process::Child::spawn(helper_exe, &["clip-materialize".into()])
            .map_err(|err| format!("spawning the materialize helper failed: {err}"))?;
    let stdin = owned.stdin.take();
    Ok(Child {
        owned,
        stdin,
        stdout: Some(stdout),
        _stderr: stderr,
    })
}

/// Uses the same suspended, allowlisted, kill-on-close launcher as UIA.
/// Retained cleanup owns the job as well as the process and pipe handles.
struct Child {
    owned: crate::process::Child,
    stdin: Option<std::fs::File>,
    stdout: Option<std::fs::File>,
    _stderr: std::fs::File,
}
impl Child {
    fn id(&self) -> u32 {
        self.owned.id()
    }
    fn kill(&self) -> std::io::Result<()> {
        self.owned.terminate()
    }
    fn try_wait(&self) -> std::io::Result<Option<()>> {
        self.owned.try_wait()
    }
}

/// Retain an unreaped process / unfinished IO thread instead of detaching a
/// potentially blocked reader. Further helper requests fail closed. The slot
/// is bounded to one request, and the PID remains available for diagnostics.
struct PendingCleanup {
    child: Child,
    _worker: Option<std::thread::JoinHandle<()>>,
}

static PENDING_CLEANUP: Mutex<Option<PendingCleanup>> = Mutex::new(None);

pub fn retained_helper_cleanup() -> Option<u32> {
    PENDING_CLEANUP
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_ref()
        .map(|pending| pending.child.id())
}

/// Terminate, cancel synchronous pipe IO, and confirm BOTH process and worker
/// completion under one bounded cleanup deadline. Cancellation alone is not
/// completion (per CancelSynchronousIo's documented contract).
fn reap(
    child: &mut Child,
    worker: Option<&std::thread::JoinHandle<()>>,
    stop: &AtomicBool,
) -> Result<(), HelperError> {
    stop.store(true, Ordering::SeqCst);
    let _ = child.kill();
    let deadline = Instant::now() + Duration::from_millis(REAP_BUDGET_MS);
    let mut process_done = false;
    let mut worker_done = worker.is_none();
    loop {
        if !process_done {
            match child.try_wait() {
                Ok(Some(_)) => process_done = true,
                Ok(None) => {}
                Err(err) => {
                    return Err(HelperError::Cleanup(format!(
                        "helper {} reap failed: {err}",
                        child.id()
                    )));
                }
            }
        }
        if let Some(worker) = worker
            && !worker_done
        {
            let thread_handle = HANDLE(worker.as_raw_handle());
            match unsafe { WaitForSingleObject(thread_handle, 0) } {
                WAIT_OBJECT_0 => worker_done = true,
                WAIT_TIMEOUT => {
                    // ERROR_NOT_FOUND can mean the worker is between IO calls.
                    // Retry cancellation during bounded cleanup, not a join.
                    let _ = unsafe { CancelSynchronousIo(thread_handle) };
                }
                other => {
                    return Err(HelperError::Cleanup(format!(
                        "helper {} worker wait returned {}",
                        child.id(),
                        other.0
                    )));
                }
            }
        }
        if process_done && worker_done {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(HelperError::Cleanup(format!(
                "helper {} exceeded {REAP_BUDGET_MS} ms cleanup: process_reaped={process_done}, io_worker_finished={worker_done}",
                child.id()
            )));
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// One request under an absolute deadline. Spawn is followed by a worker
/// owning BOTH request writing and response reading; neither pipe can block
/// the parent. A zero budget never spawns and late answers are refused.
fn run_helper<T, F>(
    helper_exe: &Path,
    budget_ms: u64,
    request: String,
    read: F,
) -> Result<T, HelperError>
where
    F: FnOnce(ChildStdout) -> Result<T, HelperError> + Send + 'static,
    T: Send + 'static,
{
    if budget_ms == 0 {
        return Err(HelperError::Timeout);
    }
    // Reserve the single cleanup slot for the entire request. A concurrent
    // request must not drop its child/worker when the slot is already taken.
    let mut pending = match PENDING_CLEANUP.try_lock() {
        Ok(pending) => pending,
        Err(std::sync::TryLockError::Poisoned(err)) => err.into_inner(),
        Err(std::sync::TryLockError::WouldBlock) => {
            return Err(HelperError::Protocol(
                "a materialization helper request is already in flight".to_string(),
            ));
        }
    };
    if let Some(pending) = pending.as_ref() {
        return Err(HelperError::Cleanup(format!(
            "prior helper {} has retained cleanup handles; refusing another process",
            pending.child.id()
        )));
    }
    let started = Instant::now();
    let deadline = started + Duration::from_millis(budget_ms);
    let mut child = spawn_helper(helper_exe).map_err(HelperError::Protocol)?;
    let stop = Arc::new(AtomicBool::new(false));
    let mut worker = None;
    let outcome = (|| -> Result<T, HelperError> {
        if Instant::now() >= deadline {
            return Err(HelperError::Timeout);
        }
        let mut stdin = child
            .stdin
            .take()
            .ok_or_else(|| HelperError::Protocol("helper stdin unavailable".to_string()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| HelperError::Protocol("helper stdout unavailable".to_string()))?;
        let (tx, rx) = mpsc::channel();
        let worker_stop = Arc::clone(&stop);
        worker = Some(
            std::thread::Builder::new()
                .name("stet-helper-io".into())
                .spawn(move || {
                    let answer = (|| {
                        if worker_stop.load(Ordering::SeqCst) {
                            return Err(HelperError::Timeout);
                        }
                        writeln!(stdin, "{request}")
                            .and_then(|()| stdin.flush())
                            .map_err(|err| {
                                HelperError::Protocol(format!(
                                    "writing the helper request failed: {err}"
                                ))
                            })?;
                        drop(stdin);
                        if worker_stop.load(Ordering::SeqCst) {
                            return Err(HelperError::Timeout);
                        }
                        read(stdout)
                    })();
                    let _ = tx.send((Instant::now(), answer));
                })
                .map_err(|err| HelperError::Protocol(format!("helper IO worker: {err}")))?,
        );
        let remaining = deadline.saturating_duration_since(Instant::now());
        match rx.recv_timeout(remaining) {
            Ok((answered_at, answer)) if answered_at < deadline && Instant::now() < deadline => {
                answer
            }
            Ok(_) | Err(mpsc::RecvTimeoutError::Timeout) => Err(HelperError::Timeout),
            Err(mpsc::RecvTimeoutError::Disconnected) => Err(HelperError::Protocol(
                "helper IO worker exited without answering".to_string(),
            )),
        }
    })();
    if let Err(err) = reap(&mut child, worker.as_ref(), &stop) {
        *pending = Some(PendingCleanup {
            child,
            _worker: worker,
        });
        return Err(err);
    }
    // The native thread HANDLE is signaled; this cannot wait on live pipe IO.
    if let Some(worker) = worker
        && worker.join().is_err()
    {
        return Err(HelperError::Protocol(
            "helper IO worker panicked".to_string(),
        ));
    }
    if Instant::now() >= deadline {
        return Err(HelperError::Timeout);
    }
    outcome
}

/// Read one materialize response line and its bytes.
fn read_materialize_response(
    stdout: ChildStdout,
    expected_id: u64,
) -> Result<Vec<u8>, HelperError> {
    let mut reader = BufReader::new(stdout);
    let line = match read_bounded_line(&mut reader, MAX_LINE_BYTES) {
        Ok(BoundedLine::Line(line)) => line,
        Ok(BoundedLine::Eof) => {
            return Err(HelperError::Protocol(
                "helper closed stdout before answering".to_string(),
            ));
        }
        Ok(BoundedLine::TooLong) => {
            return Err(HelperError::Protocol(format!(
                "helper response exceeds the {MAX_LINE_BYTES} byte frame cap"
            )));
        }
        Err(err) => {
            return Err(HelperError::Protocol(format!(
                "reading helper stdout failed: {err}"
            )));
        }
    };
    parse_materialize_ok(&line, expected_id)
}

/// Parse one materialize response line into its bytes. `id`, `ok`, `size`,
/// `sha256` and `bytes_hex` are all mandatory: a mismatch anywhere is a
/// protocol violation, never "trust the bytes anyway".
pub fn parse_materialize_ok(line: &str, expected_id: u64) -> Result<Vec<u8>, HelperError> {
    let value = crate::json::parse(line)
        .map_err(|err| HelperError::Protocol(format!("malformed response line: {err}")))?;
    let id = value
        .require_u64("id")
        .map_err(|err| HelperError::Protocol(format!("protocol violation: {err}")))?;
    if id != expected_id {
        return Err(HelperError::Protocol(format!(
            "response id {id} does not match request id {expected_id}"
        )));
    }
    let ok = value
        .require_bool("ok")
        .map_err(|err| HelperError::Protocol(format!("protocol violation: {err}")))?;
    if !ok {
        return Err(reported_error(&value));
    }
    let size = value
        .require_u64("size")
        .map_err(|err| HelperError::Protocol(format!("protocol violation: {err}")))?;
    let expected_sha = parse_digest(
        value
            .require_str("sha256")
            .map_err(|err| HelperError::Protocol(format!("protocol violation: {err}")))?,
    )?;
    let hex = value
        .require_str("bytes_hex")
        .map_err(|err| HelperError::Protocol(format!("protocol violation: {err}")))?;
    if !hex.len().is_multiple_of(2) {
        return Err(HelperError::Protocol(
            "bytes_hex has an odd number of characters".to_string(),
        ));
    }
    if hex.len() > MAX_LINE_BYTES {
        return Err(HelperError::Protocol(format!(
            "bytes_hex exceeds the {MAX_LINE_BYTES} byte frame cap"
        )));
    }
    if size != (hex.len() / 2) as u64 || size > MATERIALIZE_MAX_BYTES as u64 {
        return Err(HelperError::Protocol(format!(
            "declared size {size} does not match the bounded hex payload"
        )));
    }
    let bytes = decode_hex(hex)?;
    let observed = crate::sha256::digest(&bytes);
    if observed != expected_sha {
        return Err(HelperError::Protocol(
            "response sha256 does not match its payload".to_string(),
        ));
    }
    Ok(bytes)
}

fn reported_error(value: &crate::json::Json) -> HelperError {
    let code = value
        .get("error")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let detail = value
        .get("detail")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    HelperError::Reported {
        code,
        detail,
        format: value.get("format").and_then(|v| v.as_u32()),
        name: value
            .get("name")
            .and_then(|v| v.as_str())
            .map(str::to_string),
        total: value
            .get("total")
            .and_then(|v| v.as_u64())
            .map(|v| v.min(usize::MAX as u64) as usize),
    }
}

fn decode_hex(hex: &str) -> Result<Vec<u8>, HelperError> {
    let mut bytes = Vec::with_capacity(hex.len() / 2);
    let raw = hex.as_bytes();
    let mut i = 0;
    while i < raw.len() {
        let pair = std::str::from_utf8(&raw[i..i + 2])
            .map_err(|_| HelperError::Protocol("bytes_hex is not valid UTF-8".to_string()))?;
        let byte = u8::from_str_radix(pair, 16)
            .map_err(|_| HelperError::Protocol("bytes_hex is not hexadecimal".to_string()))?;
        bytes.push(byte);
        i += 2;
    }
    Ok(bytes)
}

fn parse_digest(hex: &str) -> Result<[u8; 32], HelperError> {
    if hex.len() != 64 {
        return Err(HelperError::Protocol(
            "sha256 must contain exactly 64 hex digits".to_string(),
        ));
    }
    fn nibble(value: u8) -> Option<u8> {
        match value {
            b'0'..=b'9' => Some(value - b'0'),
            b'a'..=b'f' => Some(value - b'a' + 10),
            b'A'..=b'F' => Some(value - b'A' + 10),
            _ => None,
        }
    }
    let mut digest = [0u8; 32];
    for (byte, pair) in digest.iter_mut().zip(hex.as_bytes().as_chunks::<2>().0) {
        let high = nibble(pair[0])
            .ok_or_else(|| HelperError::Protocol("sha256 is not hexadecimal".to_string()))?;
        let low = nibble(pair[1])
            .ok_or_else(|| HelperError::Protocol("sha256 is not hexadecimal".to_string()))?;
        *byte = high << 4 | low;
    }
    Ok(digest)
}

/// Parse the header line of a snapshot response. `id`, `ok`, `empty`, `seq`,
/// `total`, every `formats` entry and every `synthesised` entry are mandatory.
pub fn parse_snapshot_header(line: &str, expected_id: u64) -> Result<SnapshotHeader, HelperError> {
    let value = crate::json::parse(line)
        .map_err(|err| HelperError::Protocol(format!("malformed snapshot header: {err}")))?;
    let id = value
        .require_u64("id")
        .map_err(|err| HelperError::Protocol(format!("protocol violation: {err}")))?;
    if id != expected_id {
        return Err(HelperError::Protocol(format!(
            "snapshot id {id} does not match request id {expected_id}"
        )));
    }
    let ok = value
        .require_bool("ok")
        .map_err(|err| HelperError::Protocol(format!("protocol violation: {err}")))?;
    if !ok {
        return Err(reported_error(&value));
    }
    let empty = value
        .require_bool("empty")
        .map_err(|err| HelperError::Protocol(format!("protocol violation: {err}")))?;
    let seq = value
        .require_u32("seq")
        .map_err(|err| HelperError::Protocol(format!("protocol violation: {err}")))?;
    let initial_seq = match value.get("initial_seq") {
        Some(raw) => Some(
            u32::try_from(raw.as_i64().ok_or_else(|| {
                HelperError::Protocol(
                    "protocol violation: field `initial_seq` is not an integer".to_string(),
                )
            })?)
            .map_err(|_| {
                HelperError::Protocol(
                    "protocol violation: field `initial_seq` is out of u32 range".to_string(),
                )
            })?,
        ),
        None => None,
    };
    let total = usize::try_from(
        value
            .require_u64("total")
            .map_err(|err| HelperError::Protocol(format!("protocol violation: {err}")))?,
    )
    .map_err(|_| HelperError::Protocol("snapshot total does not fit usize".to_string()))?;
    if total > MAX_SNAPSHOT_BYTES {
        return Err(HelperError::Protocol(format!(
            "snapshot payload of {total} bytes exceeds the {MAX_SNAPSHOT_BYTES} byte cap"
        )));
    }
    let raw_formats = value
        .require("formats")
        .and_then(|v| {
            v.as_array()
                .ok_or_else(|| "field `formats` is not an array".to_string())
        })
        .map_err(|err| HelperError::Protocol(format!("protocol violation: {err}")))?;
    let mut formats = Vec::with_capacity(raw_formats.len());
    let mut declared = 0usize;
    let mut seen = std::collections::BTreeSet::new();
    for entry in raw_formats {
        let format = entry
            .require_u32("id")
            .map_err(|err| HelperError::Protocol(format!("protocol violation: {err}")))?;
        if format == 0 || !seen.insert(format) {
            return Err(HelperError::Protocol(
                "snapshot format ids must be nonzero and unique".to_string(),
            ));
        }
        let name = entry
            .require_str("name")
            .map_err(|err| HelperError::Protocol(format!("protocol violation: {err}")))?
            .to_string();
        let size = usize::try_from(
            entry
                .require_u64("size")
                .map_err(|err| HelperError::Protocol(format!("protocol violation: {err}")))?,
        )
        .map_err(|_| HelperError::Protocol("snapshot size does not fit usize".to_string()))?;
        declared = declared
            .checked_add(size)
            .filter(|sum| *sum <= MAX_SNAPSHOT_BYTES)
            .ok_or_else(|| {
                HelperError::Protocol("snapshot format sizes exceed the aggregate cap".to_string())
            })?;
        let sha256 = parse_digest(
            entry
                .require_str("sha256")
                .map_err(|err| HelperError::Protocol(format!("protocol violation: {err}")))?,
        )?;
        formats.push(SnapshotFormatHeader {
            format,
            name,
            size,
            sha256,
        });
    }
    if empty != formats.is_empty() || declared != total {
        return Err(HelperError::Protocol(
            "snapshot empty flag or summed format sizes contradict the header".to_string(),
        ));
    }
    let raw_synthesised = value
        .require("synthesised")
        .and_then(|v| {
            v.as_array()
                .ok_or_else(|| "field `synthesised` is not an array".to_string())
        })
        .map_err(|err| HelperError::Protocol(format!("protocol violation: {err}")))?;
    let mut synthesised = Vec::with_capacity(raw_synthesised.len());
    for entry in raw_synthesised {
        let format = entry
            .require_u32("id")
            .map_err(|err| HelperError::Protocol(format!("protocol violation: {err}")))?;
        let name = entry
            .require_str("name")
            .map_err(|err| HelperError::Protocol(format!("protocol violation: {err}")))?
            .to_string();
        synthesised.push((format, name));
    }
    Ok(SnapshotHeader {
        id,
        seq,
        initial_seq,
        empty,
        total,
        formats,
        synthesised,
    })
}

/// Read a snapshot response: bounded header line, then exactly `total` raw
/// bytes, then verify the header against the payload.
fn read_snapshot_response(stdout: ChildStdout, expected_id: u64) -> Result<Snapshot, HelperError> {
    let mut reader = BufReader::new(stdout);
    let line = match read_bounded_line(&mut reader, MAX_LINE_BYTES) {
        Ok(BoundedLine::Line(line)) => line,
        Ok(BoundedLine::Eof) => {
            return Err(HelperError::Protocol(
                "helper closed stdout before answering".to_string(),
            ));
        }
        Ok(BoundedLine::TooLong) => {
            return Err(HelperError::Protocol(format!(
                "snapshot header exceeds the {MAX_LINE_BYTES} byte frame cap"
            )));
        }
        Err(err) => {
            return Err(HelperError::Protocol(format!(
                "reading helper stdout failed: {err}"
            )));
        }
    };
    let header = parse_snapshot_header(&line, expected_id)?;
    header.read_snapshot(&mut reader)
}

/// A line read with a hard byte cap.
#[derive(Debug)]
enum BoundedLine {
    /// Clean EOF before any byte of a line.
    Eof,
    /// One line, without its terminator.
    Line(String),
    /// Oversized input. The one-shot protocol aborts without resynchronising.
    TooLong,
}

/// Read one LF-terminated frame with a hard bound. Oversize, invalid UTF-8,
/// and EOF mid-frame are terminal protocol errors; never drain untrusted IO.
fn read_bounded_line<R: BufRead>(reader: &mut R, cap: usize) -> std::io::Result<BoundedLine> {
    let mut buf = Vec::new();
    let read = reader
        .by_ref()
        .take(cap as u64 + 1)
        .read_until(b'\n', &mut buf)?;
    if read == 0 {
        return Ok(BoundedLine::Eof);
    }
    if buf.last() != Some(&b'\n') {
        return if buf.len() > cap {
            Ok(BoundedLine::TooLong)
        } else {
            Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "unterminated helper frame",
            ))
        };
    }
    buf.pop();
    if buf.last() == Some(&b'\r') {
        buf.pop();
    }
    let line = String::from_utf8(buf)
        .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;
    Ok(BoundedLine::Line(line))
}

/// Helper-process entry: read framed requests on stdin, answer each with a
/// framed response on stdout. Runs until EOF. This is the child side; the
/// caller enforces the deadline. Never writes to the clipboard.
pub fn helper_entry() -> i32 {
    let stdin = std::io::stdin();
    let mut reader = BufReader::new(stdin.lock());
    let mut out = std::io::BufWriter::new(std::io::stdout());
    loop {
        match read_bounded_line(&mut reader, MAX_LINE_BYTES) {
            Ok(BoundedLine::Eof) => break,
            Ok(BoundedLine::TooLong) => {
                eprintln!("clip-materialize: request exceeds {MAX_LINE_BYTES} byte frame cap");
                return 1;
            }
            Ok(BoundedLine::Line(line)) => {
                if line.trim().is_empty() {
                    continue;
                }
                answer_request(&mut out, &line);
            }
            Err(err) => {
                eprintln!("clip-materialize: stdin read failed: {err}");
                return 1;
            }
        }
    }
    0
}

fn write_line(out: &mut impl Write, line: &str) {
    let _ = out.write_all(line.as_bytes());
    let _ = out.write_all(b"\n");
    let _ = out.flush();
}

/// Answer one parsed request. Only this function decides between the hex
/// framing (one format) and the binary framing (a whole snapshot).
fn answer_request(out: &mut impl Write, line: &str) {
    match parse_request(line) {
        Ok(HelperRequest::Materialize { id, format }) => match helper_read_format(format) {
            Ok(bytes) => write_line(out, &response_ok(id, &bytes)),
            Err(detail) => write_line(out, &response_err(Some(id), "materialize_failed", &detail)),
        },
        Ok(HelperRequest::Snapshot { id }) => match crate::clip::helper_snapshot() {
            Ok(snapshot) => {
                let header = snapshot_response_ok(id, &snapshot);
                if header.len() > MAX_LINE_BYTES {
                    write_line(
                        out,
                        &response_err(
                            Some(id),
                            "protocol",
                            &format!("snapshot header exceeds the {MAX_LINE_BYTES} byte frame cap"),
                        ),
                    );
                    return;
                }
                if out.write_all(header.as_bytes()).is_err() || out.write_all(b"\n").is_err() {
                    return;
                }
                for blob in &snapshot.blobs {
                    if out.write_all(&blob.bytes).is_err() {
                        return;
                    }
                }
                let _ = out.flush();
            }
            Err(err) => {
                let line = snapshot_error_line(Some(id), &err);
                write_line(out, &line);
            }
        },
        Err(detail) => write_line(out, &response_err(None, "protocol", &detail)),
    }
}

/// Read one format's bytes on this (helper) thread. The helper is a console
/// process without an STA owner HWND, so it opens the clipboard ownerless; a
/// null handle means the system could not render or hand over the data, and
/// this helper never guesses at it.
fn helper_read_format(format: u32) -> Result<Vec<u8>, String> {
    unsafe {
        use windows::Win32::Foundation::{GetLastError, HGLOBAL, HWND, SetLastError, WIN32_ERROR};
        use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData};
        use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
        crate::clip::open_clipboard(HWND::default()).map_err(|err| err.describe())?;
        let result = (|| -> Result<Vec<u8>, String> {
            let handle =
                GetClipboardData(format).map_err(|_| "format not available".to_string())?;
            if handle.is_invalid() {
                return Err("the system did not render this format".to_string());
            }
            let global = HGLOBAL(handle.0);
            SetLastError(WIN32_ERROR(0));
            let size = GlobalSize(global);
            if size == 0 {
                if GetLastError().0 != 0 {
                    return Err("GlobalSize failed".to_string());
                }
                return Ok(Vec::new());
            }
            if size > MATERIALIZE_MAX_BYTES {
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
    fn helper_responses_preserve_the_full_request_id() {
        let id = u64::MAX;
        assert_eq!(
            parse_materialize_ok(&response_ok(id, b"text"), id).unwrap(),
            b"text"
        );
        let error = crate::json::parse(&response_err(Some(id), "protocol", "bad frame")).unwrap();
        assert_eq!(error.require_u64("id").unwrap(), id);
    }
    use crate::clip::{FormatBlob, Snapshot};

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
        assert_eq!(
            decide_wait(MATERIALIZE_TIMEOUT_MS - 1, MATERIALIZE_TIMEOUT_MS, true),
            MaterializeOutcome::Completed
        );
    }

    #[test]
    fn wait_decision_refuses_unanswered_and_zero_budget() {
        // An unanswered request inside its budget has not completed.
        assert_eq!(
            decide_wait(10, MATERIALIZE_TIMEOUT_MS, false),
            MaterializeOutcome::TimedOut
        );
        // A zero budget never completes, answered or not.
        assert_eq!(decide_wait(0, 0, false), MaterializeOutcome::TimedOut);
        assert_eq!(decide_wait(0, 0, true), MaterializeOutcome::TimedOut);
    }

    #[test]
    fn request_round_trip() {
        let line = crate::json::Json::object(vec![
            ("op", crate::json::Json::string("materialize")),
            ("id", crate::json::Json::Int(7)),
            ("format", crate::json::Json::Int(13)),
        ])
        .to_line();
        assert_eq!(
            parse_request(&line),
            Ok(HelperRequest::Materialize { id: 7, format: 13 })
        );
        let snapshot = crate::json::Json::object(vec![
            ("op", crate::json::Json::string("snapshot")),
            ("id", crate::json::Json::Int(9)),
        ])
        .to_line();
        assert_eq!(
            parse_request(&snapshot),
            Ok(HelperRequest::Snapshot { id: 9 })
        );
        assert!(parse_request(r#"{"op":"nope","id":1,"format":13}"#).is_err());
        // `materialize` requires a format; `snapshot` ignores extra fields.
        assert!(parse_request(r#"{"op":"materialize","id":1}"#).is_err());
        assert!(parse_request(r#"{"op":"snapshot","id":1,"format":13}"#).is_ok());
    }

    #[test]
    fn request_validation_rejects_wrong_types_and_missing_fields() {
        // A non-integer id is a protocol violation, never a default id.
        assert!(parse_request(r#"{"op":"materialize","id":"seven","format":13}"#).is_err());
        // A negative or out-of-range id/format is refused rather than wrapped.
        assert!(parse_request(r#"{"op":"materialize","id":-1,"format":13}"#).is_err());
        assert!(parse_request(r#"{"op":"materialize","id":1,"format":-1}"#).is_err());
        // A missing id cannot be correlated, so it is refused.
        assert!(parse_request(r#"{"op":"materialize","format":13}"#).is_err());
        assert!(parse_request(r#"{"op":"snapshot"}"#).is_err());
        // A missing or non-string op is refused.
        assert!(parse_request(r#"{"id":1,"format":13}"#).is_err());
        assert!(parse_request(r#"{"op":7,"id":1,"format":13}"#).is_err());
        // Malformed JSON is refused, never guessed.
        assert!(parse_request("not json").is_err());
        assert!(parse_request("").is_err());
        // An oversize request is refused on length before parsing.
        let oversize = format!(
            "{{\"op\":\"snapshot\",\"id\":1,\"pad\":\"{}\"}}",
            "x".repeat(MAX_LINE_BYTES)
        );
        let err = parse_request(&oversize).unwrap_err();
        assert!(err.contains("byte limit"), "{err}");
    }

    #[test]
    fn a_malformed_request_answers_without_a_correlatable_id() {
        // The parent correlates every reply by id. A request whose id could
        // not be read must not be answered with a fabricated one: the reply
        // carries no id and the parent fails the outstanding request by
        // deadline rather than mistaking it for an answer.
        let mut out = Vec::new();
        answer_request(&mut out, r#"{"op":"materialize","format":13}"#);
        let text = String::from_utf8(out).expect("utf8");
        assert!(text.ends_with('\n'), "{text:?}");
        let frame: crate::json::Json = crate::json::parse(text.trim()).expect("a json frame");
        assert_eq!(frame.get("ok").and_then(|v| v.as_bool()), Some(false));
        // The reply carries no usable integer id. The parent's `require_u64`
        // treats anything that is not an integer — including an explicit null —
        // as a protocol violation, so this can never be mistaken for the answer
        // to an outstanding request.
        assert!(
            frame.get("id").and_then(|v| v.as_u64()).is_none(),
            "no integer id may be invented: {text}"
        );
        // The failure is typed, not prose: `error` is "protocol" and the
        // reason rides beside it. A missing id is a distinct refusal from an
        // unparseable line, and neither invents an id to answer with.
        assert_eq!(
            frame.get("error").and_then(|v| v.as_str()),
            Some("protocol")
        );
        assert!(
            frame
                .get("detail")
                .and_then(|v| v.as_str())
                .is_some_and(|d| d.contains("missing field `id`")),
            "the detail should name the missing field: {text}"
        );
        // An unparseable line is answered as a protocol violation with no
        // correlatable id — never skipped silently, and never guessed at.
        let mut bad = Vec::new();
        answer_request(&mut bad, "   ");
        let text = String::from_utf8(bad).expect("utf8");
        let frame: crate::json::Json = crate::json::parse(text.trim()).expect("a json frame");
        assert_eq!(frame.get("ok").and_then(|v| v.as_bool()), Some(false));
        assert!(frame.get("id").and_then(|v| v.as_u64()).is_none(), "{text}");
        assert_eq!(
            frame.get("error").and_then(|v| v.as_str()),
            Some("protocol")
        );
        assert!(
            frame
                .get("detail")
                .and_then(|v| v.as_str())
                .is_some_and(|d| d.contains("malformed request line")),
            "an unparseable line names the parse failure: {text}"
        );
    }

    #[test]
    fn response_round_trip_with_mandatory_digest() {
        let bytes = b"hello".to_vec();
        let line = response_ok(3, &bytes);
        assert_eq!(parse_materialize_ok(&line, 3), Ok(bytes));
        assert!(parse_materialize_ok(&line, 4).is_err());
        // Corrupt one hex digit of the payload: the sha256 check must fail.
        let tampered = line.replacen("68656c6c6f", "68656c6c60", 1);
        assert!(parse_materialize_ok(&tampered, 3).is_err());
        // A missing checksum is a protocol violation, never "trust it".
        let no_sha = crate::json::Json::object(vec![
            ("id", crate::json::Json::Int(3)),
            ("ok", crate::json::Json::Bool(true)),
            ("size", crate::json::Json::Int(5)),
            ("bytes_hex", crate::json::Json::string("68656c6c6f")),
        ])
        .to_line();
        assert!(matches!(
            parse_materialize_ok(&no_sha, 3),
            Err(HelperError::Protocol(_))
        ));
        // A size that disagrees with the payload is refused.
        let bad_size = line.replacen("\"size\":5", "\"size\":6", 1);
        assert!(matches!(
            parse_materialize_ok(&bad_size, 3),
            Err(HelperError::Protocol(_))
        ));
    }

    #[test]
    fn helper_reported_failure_is_typed_not_prose() {
        let line = response_err(Some(9), "materialize_failed", "gone");
        match parse_materialize_ok(&line, 9) {
            Err(HelperError::Reported { code, .. }) => assert_eq!(code, "materialize_failed"),
            other => panic!("expected a reported failure, got {other:?}"),
        }
        // A timeout can never be inferred from the detail text.
        let timeout_lookalike = response_err(Some(9), "materialize_failed", "timeout!");
        match parse_materialize_ok(&timeout_lookalike, 9) {
            Err(HelperError::Reported { code, .. }) => assert_eq!(code, "materialize_failed"),
            other => panic!("expected a reported failure, got {other:?}"),
        }
    }

    #[test]
    fn structured_error_fields_map_onto_typed_clip_errors() {
        let unsupported = response_err_fields(
            Some(1),
            "unsupported_clipboard_format",
            "cannot duplicate",
            Some(512),
            Some("Private"),
            None,
        );
        match parse_snapshot_header(&unsupported, 1) {
            Err(HelperError::Reported {
                code, format, name, ..
            }) => {
                assert_eq!(code, "unsupported_clipboard_format");
                assert_eq!(format, Some(512));
                assert_eq!(name.as_deref(), Some("Private"));
            }
            other => panic!("expected a reported failure, got {other:?}"),
        }
        // Without the structured fields the caller must not guess a typed
        // refusal: the mapping turns the gap into a protocol violation.
        let missing_fields = response_err(Some(1), "unsupported_clipboard_format", "no fields");
        match parse_snapshot_header(&missing_fields, 1) {
            Err(HelperError::Reported {
                format: None,
                name: None,
                ..
            }) => {}
            other => panic!("expected an unfilled report, got {other:?}"),
        }
    }

    #[test]
    fn snapshot_header_round_trip_verifies_payload() {
        let mut snapshot = Snapshot {
            seq: 42,
            initial_seq: None,
            empty: false,
            synthesised: vec![(2, "Bitmap".to_string())],
            blobs: vec![
                FormatBlob {
                    format: 13,
                    name: "CF_UNICODETEXT".to_string(),
                    bytes: b"hello".to_vec(),
                },
                FormatBlob {
                    format: 8,
                    name: "CF_DIB".to_string(),
                    bytes: vec![0xAB; 40],
                },
            ],
        };
        let header = snapshot_response_ok(7, &snapshot);
        let payload: Vec<u8> = snapshot
            .blobs
            .iter()
            .flat_map(|blob| blob.bytes.iter().copied())
            .collect();
        let parsed = parse_snapshot_header(&header, 7).expect("header parses");
        assert_eq!(parsed.total, payload.len());
        assert_eq!(parsed.seq, 42);
        assert_eq!(parsed.initial_seq, None);
        assert_eq!(parsed.formats.len(), 2);
        assert_eq!(parsed.synthesised, vec![(2, "Bitmap".to_string())]);
        assert_eq!(parsed.into_snapshot(&payload), Ok(snapshot.clone()));

        // A delayed-render snapshot records the pre-render initial_seq when it
        // differs from settled seq, and round-trips it cleanly.
        snapshot.initial_seq = Some(40);
        let delayed_header = snapshot_response_ok(8, &snapshot);
        assert!(
            delayed_header.contains("\"initial_seq\":40"),
            "{delayed_header}"
        );
        let delayed_parsed = parse_snapshot_header(&delayed_header, 8).expect("delayed header");
        assert_eq!(delayed_parsed.initial_seq, Some(40));
        assert_eq!(delayed_parsed.into_snapshot(&payload), Ok(snapshot.clone()));
        snapshot.initial_seq = None;

        // The same frame read off a stream round-trips through the reader.
        let mut stream =
            std::io::Cursor::new([header.as_bytes(), b"\n".as_slice(), &payload].concat());
        let mut reader = BufReader::new(&mut stream);
        let first = match read_bounded_line(&mut reader, MAX_LINE_BYTES).expect("header line") {
            BoundedLine::Line(line) => line,
            _ => panic!("expected a complete header line"),
        };
        let parsed = parse_snapshot_header(&first, 7).expect("header parses");
        assert_eq!(parsed.read_snapshot(&mut reader), Ok(snapshot));
    }

    #[test]
    fn snapshot_header_tampering_is_refused() {
        let snapshot = Snapshot {
            seq: 1,
            initial_seq: None,
            empty: false,
            synthesised: Vec::new(),
            blobs: vec![FormatBlob {
                format: 13,
                name: "CF_UNICODETEXT".to_string(),
                bytes: b"hello".to_vec(),
            }],
        };
        let header = snapshot_response_ok(1, &snapshot);
        let payload = snapshot.blobs[0].bytes.clone();
        let parsed = parse_snapshot_header(&header, 1).expect("header parses");
        // A payload one byte short of the declared total is a protocol
        // violation, not a partial snapshot.
        assert!(matches!(
            parsed
                .clone()
                .read_snapshot(&mut std::io::Cursor::new(&payload[..payload.len() - 1])),
            Err(HelperError::Protocol(_))
        ));
        // A tampered payload fails its per-format digest.
        let mut tampered = payload.clone();
        tampered[0] ^= 0xFF;
        assert!(matches!(
            parsed.clone().into_snapshot(&tampered),
            Err(HelperError::Protocol(_))
        ));
        // A header whose sizes do not sum to the total is refused.
        let mut lying = parsed.clone();
        lying.total += 1;
        assert!(matches!(
            lying.into_snapshot(&payload),
            Err(HelperError::Protocol(_))
        ));
        // Missing mandatory fields are violations.
        assert!(parse_snapshot_header(r#"{"id":1,"ok":true,"empty":false}"#, 1).is_err());
        assert!(parse_snapshot_header(&header, 2).is_err());
    }

    #[test]
    fn empty_snapshot_round_trips() {
        let snapshot = Snapshot::empty(5);
        let header = snapshot_response_ok(3, &snapshot);
        let parsed = parse_snapshot_header(&header, 3).expect("header parses");
        assert_eq!(
            parsed.read_snapshot(&mut std::io::Cursor::new([])),
            Ok(snapshot)
        );
    }

    #[test]
    fn oversized_frame_fails_without_draining_the_untrusted_stream() {
        let bytes = vec![b'x'; MAX_LINE_BYTES + 10];
        let mut reader = std::io::Cursor::new(bytes);
        assert!(matches!(
            read_bounded_line(&mut reader, MAX_LINE_BYTES).expect("read"),
            BoundedLine::TooLong
        ));
        assert_eq!(reader.position(), (MAX_LINE_BYTES + 1) as u64);
    }

    #[test]
    fn bounded_line_reader_keeps_short_lines_and_crlf() {
        let mut stream = std::io::Cursor::new(b"one\r\ntwo\ntail".to_vec());
        let mut reader = BufReader::new(&mut stream);
        match read_bounded_line(&mut reader, 16).expect("read") {
            BoundedLine::Line(line) => assert_eq!(line, "one"),
            _ => panic!("expected first complete line"),
        }
        match read_bounded_line(&mut reader, 16).expect("read") {
            BoundedLine::Line(line) => assert_eq!(line, "two"),
            _ => panic!("expected second complete line"),
        }
        assert_eq!(
            read_bounded_line(&mut reader, 16)
                .expect_err("unterminated frame")
                .kind(),
            std::io::ErrorKind::UnexpectedEof
        );
    }

    #[test]
    fn malformed_utf8_is_not_repaired_into_a_valid_frame() {
        let mut reader = std::io::Cursor::new([b'"', 0xFF, b'"', b'\n']);
        assert_eq!(
            read_bounded_line(&mut reader, 16)
                .expect_err("invalid UTF-8")
                .kind(),
            std::io::ErrorKind::InvalidData
        );
    }

    #[test]
    fn snapshot_header_rejects_caps_and_inconsistent_sizes_before_reading() {
        let snapshot = Snapshot {
            seq: 1,
            initial_seq: None,
            empty: false,
            synthesised: Vec::new(),
            blobs: vec![FormatBlob {
                format: 13,
                name: "CF_UNICODETEXT".to_string(),
                bytes: b"hello".to_vec(),
            }],
        };
        let header = snapshot_response_ok(1, &snapshot);
        let too_large = header.replacen(
            "\"total\":5",
            &format!("\"total\":{}", MAX_SNAPSHOT_BYTES + 1),
            1,
        );
        assert!(matches!(
            parse_snapshot_header(&too_large, 1),
            Err(HelperError::Protocol(_))
        ));
        let wrong_total = header.replacen("\"total\":5", "\"total\":6", 1);
        assert!(matches!(
            parse_snapshot_header(&wrong_total, 1),
            Err(HelperError::Protocol(_))
        ));
        let wrong_empty = header.replacen("\"empty\":false", "\"empty\":true", 1);
        assert!(matches!(
            parse_snapshot_header(&wrong_empty, 1),
            Err(HelperError::Protocol(_))
        ));
    }

    #[test]
    fn zero_budget_never_spawns() {
        let exe = std::path::Path::new("definitely-not-a-real-helper.exe");
        // A zero budget is refused before any spawn attempt: the error is the
        // deadline, not a spawn failure.
        assert_eq!(
            request_materialize(exe, 13, 0),
            Err(ClipError::MaterializationTimeout { format: Some(13) })
        );
        assert_eq!(
            request_snapshot(exe, 0),
            Err(ClipError::MaterializationTimeout { format: None })
        );
    }

    /// Opt-in diagnosis of the real launcher/IO/reap path. Never publishes
    /// clipboard data or prints payloads; normal tests do not read the clipboard.
    #[test]
    #[ignore = "reads the live clipboard; requires STET_SNAPSHOT_HELPER"]
    fn live_snapshot_parent_deadline_diagnostic() {
        let exe = std::env::var_os("STET_SNAPSHOT_HELPER")
            .expect("set STET_SNAPSHOT_HELPER to the built clipboard helper");
        let started = Instant::now();
        let result = request_snapshot(Path::new(&exe), MATERIALIZE_TIMEOUT_MS);
        match &result {
            Ok(snapshot) => eprintln!(
                "snapshot_parent elapsed_ms={} formats={} bytes={} cleanup_retained={}",
                started.elapsed().as_millis(),
                snapshot.blobs.len(),
                snapshot.total_bytes(),
                retained_helper_cleanup().is_some()
            ),
            Err(error) => eprintln!(
                "snapshot_parent elapsed_ms={} error={} cleanup_retained={}",
                started.elapsed().as_millis(),
                error.code(),
                retained_helper_cleanup().is_some()
            ),
        }
        assert!(result.is_ok(), "bounded read-only parent snapshot failed");
    }
}
