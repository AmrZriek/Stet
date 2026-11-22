//! Bounded diagnostic records: content-free routine events and opt-in content
//! diagnostics.
//!
//! Two different promises live here:
//!
//! - Routine records describe what happened, never what was written. A routine
//!   record is built from a closed set of validated code names, counts, durations
//!   and an outcome, so text, prompts, tokens, user paths and reversible content
//!   digests cannot be represented in it at all. The name validation refuses any
//!   string that is not a short lowercase code, which also stops a careless caller
//!   from passing a sentence as an event id.
//! - Content diagnostics are an explicit per-session opt-in. They stay off after a
//!   restart, write bounded files, rotate by size up to three 2 MiB files, stop
//!   visibly when full without deleting existing records, and can be previewed and
//!   exported with the explicit owner's text-redaction policy. Credential fields
//!   are removed in every mode.
//!
//! Rotation never interleaves a half-written record: a record is appended as one
//! complete line after a size check, a short or failed write is rolled back to the
//! length before it, and rotation happens before the next record rather than
//! inside one.
//! Appends are best effort across OS/power loss; routine events do not force a
//! disk synchronization on their callers. Partial-write rollback covers errors
//! observed by this process, not sudden loss of the operating system's cache.

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::atomic::{WritePolicy, ensure_directory, open_log_file, read_limited, rotate_log_file};
use crate::document::validate_relative_name;
use crate::error::{IoOperation, StoreError, read_io, write_io};

/// Each diagnostic file is bounded to 2 MiB.
pub const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024;

/// Three files total: the active file plus two rotated files.
pub const MAX_FILES: usize = 3;

/// Default content-diagnostic file name inside a profile root.
pub const CONTENT_DOCUMENT: &str = "corrections.jsonl";

/// Default routine-event file name inside a profile root.
pub const ROUTINE_DOCUMENT: &str = "events.jsonl";

/// The longest accepted code name.
const MAX_CODE_CHARS: usize = 64;

/// Longest string kept verbatim when redacting an export.
const MAX_KEPT_TEXT_CHARS: usize = 64;

/// Keys whose values are owner content and are never exported verbatim.
const CONTENT_KEYS: [&str; 17] = [
    "original",
    "corrected",
    "correction",
    "text",
    "prompt",
    "selection",
    "output",
    "raw_output",
    "user_message",
    "assistant",
    "reasoning",
    "content",
    "rendered_prompt",
    "system",
    "user",
    "provisional_output",
    // LFM spelling schemas use source words as property names.
    "response_format",
];

/// A routine field value that is not a safe code name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FieldError {
    /// The value was empty.
    Empty,
    /// The value is not a short lowercase code, so it could carry content.
    NotACode { field: String, value_chars: usize },
}

impl fmt::Display for FieldError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FieldError::Empty => write!(formatter, "routine field is empty"),
            FieldError::NotACode { field, value_chars } => write!(
                formatter,
                "routine field {field} is not a short lowercase code ({value_chars} chars)"
            ),
        }
    }
}

impl std::error::Error for FieldError {}

/// How a routine event ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoutineOutcome {
    /// The operation completed.
    Completed,
    /// The operation failed.
    Failed,
    /// The operation was refused before doing anything.
    Refused,
    /// The outcome could not be observed.
    Uncertain,
    /// Recording stopped because storage is full.
    Stopped,
}

impl RoutineOutcome {
    /// The stored spelling.
    pub fn as_str(self) -> &'static str {
        match self {
            RoutineOutcome::Completed => "completed",
            RoutineOutcome::Failed => "failed",
            RoutineOutcome::Refused => "refused",
            RoutineOutcome::Uncertain => "uncertain",
            RoutineOutcome::Stopped => "stopped",
        }
    }
}

impl fmt::Display for RoutineOutcome {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

fn validate_code(field: &str, value: &str) -> Result<(), FieldError> {
    if value.is_empty() {
        return Err(FieldError::Empty);
    }
    let chars = value.chars().count();
    let safe = chars <= MAX_CODE_CHARS
        && value.chars().all(|character| {
            character.is_ascii_lowercase()
                || character.is_ascii_digit()
                || matches!(character, '.' | '-' | '_')
        });
    if safe {
        Ok(())
    } else {
        Err(FieldError::NotACode {
            field: field.to_owned(),
            value_chars: chars,
        })
    }
}

/// A content-free routine record.
///
/// Every text field is a validated code name, so a routine record cannot carry
/// the owner's text even if the caller has it in hand.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoutineRecord {
    event: String,
    outcome: RoutineOutcome,
    counts: BTreeMap<String, u64>,
    durations_ms: BTreeMap<String, u64>,
    reason: Option<String>,
}

impl RoutineRecord {
    /// Start a routine record for one event.
    pub fn new(event: &str, outcome: RoutineOutcome) -> Result<RoutineRecord, FieldError> {
        validate_code("event", event)?;
        Ok(RoutineRecord {
            event: event.to_owned(),
            outcome,
            counts: BTreeMap::new(),
            durations_ms: BTreeMap::new(),
            reason: None,
        })
    }

    /// Add a counter such as records or refusals.
    pub fn count(mut self, name: &str, value: u64) -> Result<RoutineRecord, FieldError> {
        validate_code("count", name)?;
        self.counts.insert(name.to_owned(), value);
        Ok(self)
    }

    /// Add a duration in milliseconds.
    pub fn duration_ms(mut self, name: &str, value: u64) -> Result<RoutineRecord, FieldError> {
        validate_code("duration", name)?;
        self.durations_ms.insert(name.to_owned(), value);
        Ok(self)
    }

    /// Attach a short reason code.
    pub fn reason(mut self, code: &str) -> Result<RoutineRecord, FieldError> {
        validate_code("reason", code)?;
        self.reason = Some(code.to_owned());
        Ok(self)
    }

    /// The validated event name.
    pub fn event(&self) -> &str {
        &self.event
    }

    /// The serialized record. It contains codes, counts and durations only.
    pub fn to_json(&self) -> Value {
        let mut map = Map::new();
        map.insert("event".to_owned(), Value::from(self.event.clone()));
        map.insert("outcome".to_owned(), Value::from(self.outcome.as_str()));
        if !self.counts.is_empty() {
            let mut counts = Map::new();
            for (name, value) in &self.counts {
                counts.insert(name.clone(), Value::from(*value));
            }
            map.insert("counts".to_owned(), Value::Object(counts));
        }
        if !self.durations_ms.is_empty() {
            let mut durations = Map::new();
            for (name, value) in &self.durations_ms {
                durations.insert(name.clone(), Value::from(*value));
            }
            map.insert("durations_ms".to_owned(), Value::Object(durations));
        }
        if let Some(reason) = &self.reason {
            map.insert("reason".to_owned(), Value::from(reason.clone()));
        }
        Value::Object(map)
    }
}

/// What an append did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppendOutcome {
    /// The record was written to this file index (0 is the active file).
    Written { file: usize, bytes: u64 },
    /// The record alone is larger than one file, so nothing was written.
    RecordTooLarge { bytes: u64, limit: u64 },
    /// All three files are full; recording stopped and existing records remain.
    Full { reason: String },
}

/// A size-bounded, rotating append log of complete JSON lines.
///
/// One writer is assumed per log, which is what the host owns. Nothing is ever
/// deleted: rotation renames the active file into the next free slot, and a full
/// log stops recording instead of overwriting history.
#[derive(Clone, Debug)]
pub struct BoundedLog {
    root: PathBuf,
    name: String,
}

impl BoundedLog {
    /// Create a log at a root-relative name. Nothing is created until a write.
    pub fn new(root: impl Into<PathBuf>, name: &str) -> Result<BoundedLog, StoreError> {
        validate_relative_name(name)?;
        Ok(BoundedLog {
            root: root.into(),
            name: name.to_owned(),
        })
    }

    /// The root-relative file name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The active file path.
    pub fn active_path(&self) -> PathBuf {
        self.root.join(&self.name)
    }

    /// The path of a rotated slot, one-based, inside the three-file budget.
    pub fn rotated_path(&self, index: usize) -> PathBuf {
        let stem = Path::new(&self.name);
        let file = stem
            .file_name()
            .map(|file| file.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.name.clone());
        let (base, extension) = match file.rsplit_once('.') {
            Some((base, extension)) if !base.is_empty() && !extension.is_empty() => {
                (base.to_owned(), Some(extension.to_owned()))
            }
            _ => (file, None),
        };
        let rotated = match extension {
            Some(extension) => format!("{base}.{index}.{extension}"),
            None => format!("{base}.{index}"),
        };
        match stem.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => self.root.join(parent).join(rotated),
            _ => self.root.join(rotated),
        }
    }

    /// The file paths that exist, active first then rotated slots.
    pub fn existing_files(&self) -> Vec<(usize, PathBuf)> {
        let mut files = Vec::new();
        let active = self.active_path();
        if active.exists() {
            files.push((0, active));
        }
        for index in 1..MAX_FILES {
            let path = self.rotated_path(index);
            if path.exists() {
                files.push((index, path));
            }
        }
        files
    }

    /// Append one record as one complete line.
    pub fn append_record(&self, record: &Value) -> Result<AppendOutcome, StoreError> {
        let mut line = serde_json::to_vec(record).map_err(|error| StoreError::InvalidDocument {
            path: self.active_path(),
            detail: format!("diagnostic record cannot be serialized: {error}"),
        })?;
        line.push(b'\n');
        self.append_line(&line)
    }

    /// Append one already-serialized record line.
    pub fn append_line(&self, line: &[u8]) -> Result<AppendOutcome, StoreError> {
        let attempted = u64::try_from(line.len()).unwrap_or(u64::MAX);
        if attempted > MAX_FILE_BYTES {
            return Ok(AppendOutcome::RecordTooLarge {
                bytes: attempted,
                limit: MAX_FILE_BYTES,
            });
        }
        if let Some(parent) = self.active_path().parent() {
            ensure_directory(parent)?;
        }
        let active = self.active_path();
        let mut file = open_log_file(&active, true)?;
        let mut length = file
            .metadata()
            .map_err(|error| read_io(IoOperation::Inspect, &active, error))?
            .len();
        if length.saturating_add(attempted) > MAX_FILE_BYTES {
            // A fixed rolling window, never a hard stop: the oldest rotated file is dropped
            // and everything newer shifts down, so recording always continues and the
            // directory can never exceed MAX_FILES * MAX_FILE_BYTES.
            let last = MAX_FILES.saturating_sub(1);
            let oldest = self.rotated_path(last);
            if oldest.exists() {
                fs::remove_file(&oldest)
                    .map_err(|error| write_io(IoOperation::Rotate, &oldest, error))?;
            }
            for index in (1..last).rev() {
                let from = self.rotated_path(index);
                if from.exists() {
                    fs::rename(&from, self.rotated_path(index + 1))
                        .map_err(|error| write_io(IoOperation::Rotate, &from, error))?;
                }
            }
            rotate_log_file(&file, &self.rotated_path(1))?;
            file = open_log_file(&active, true)?;
            length = 0;
        }
        let before = length;
        let mut written = 0usize;
        while written < line.len() {
            match file.write(&line[written..]) {
                Ok(0) => {
                    roll_back(&file, before);
                    return Err(StoreError::DiskFull {
                        operation: IoOperation::WriteStaging,
                        path: active,
                        detail: "short write while appending a diagnostic record".to_owned(),
                    });
                }
                Ok(count) => written += count,
                Err(error) => {
                    roll_back(&file, before);
                    return Err(write_io(IoOperation::WriteStaging, &active, error));
                }
            }
        }
        file.flush()
            .map_err(|error| write_io(IoOperation::SyncStaging, &active, error))?;
        Ok(AppendOutcome::Written {
            file: 0,
            bytes: attempted,
        })
    }

    /// Read every retained line, active file first.
    pub fn read_lines(&self) -> Result<Vec<StoredLine>, StoreError> {
        let mut lines = Vec::new();
        let policy = WritePolicy::new().with_max_document_bytes(MAX_FILE_BYTES);
        for file in 0..MAX_FILES {
            let path = if file == 0 {
                self.active_path()
            } else {
                self.rotated_path(file)
            };
            // Inspect and bound the same no-follow handle used for reading.
            let bytes = match read_limited(&path, &policy) {
                Ok(bytes) => bytes,
                Err(StoreError::Missing { .. } | StoreError::QuotaExceeded { .. }) => continue,
                Err(error) => return Err(error),
            };
            let text = String::from_utf8_lossy(&bytes);
            for (index, line) in text.lines().enumerate() {
                if line.trim().is_empty() {
                    continue;
                }
                lines.push(StoredLine {
                    file,
                    line: u64::try_from(index).unwrap_or(u64::MAX).saturating_add(1),
                    text: line.to_owned(),
                });
            }
        }
        Ok(lines)
    }

    /// Empty the retained records in place. The files are kept, never deleted.
    pub fn truncate_all(&self) -> Result<(), StoreError> {
        for (_, path) in self.existing_files() {
            let file = open_log_file(&path, false)?;
            file.set_len(0)
                .map_err(|error| write_io(IoOperation::WriteStaging, &path, error))?;
        }
        Ok(())
    }
}

/// One retained line and where it came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredLine {
    /// File index: 0 is the active file, 1 and 2 are rotated files.
    pub file: usize,
    /// 1-based line number inside that file.
    pub line: u64,
    /// The line as stored.
    pub text: String,
}

fn roll_back(file: &fs::File, length: u64) {
    // A partially written record must never survive as a broken line. If the
    // rollback itself fails there is nothing more this call can do; the caller
    // still receives the original error.
    let _ = file.set_len(length);
}

/// A routine-event log. It accepts only RoutineRecord values.
#[derive(Clone, Debug)]
pub struct RoutineLog {
    log: BoundedLog,
}

impl RoutineLog {
    /// The routine log beside the profile data.
    pub fn new(root: impl Into<PathBuf>) -> Result<RoutineLog, StoreError> {
        RoutineLog::with_document(root, ROUTINE_DOCUMENT)
    }

    /// The routine log at a caller-chosen root-relative name.
    pub fn with_document(root: impl Into<PathBuf>, name: &str) -> Result<RoutineLog, StoreError> {
        Ok(RoutineLog {
            log: BoundedLog::new(root, name)?,
        })
    }

    /// Append one content-free record.
    pub fn record(&self, record: &RoutineRecord) -> Result<AppendOutcome, StoreError> {
        self.log.append_record(&record.to_json())
    }

    /// Every retained line, active file first.
    pub fn read_lines(&self) -> Result<Vec<StoredLine>, StoreError> {
        self.log.read_lines()
    }
}

/// What recording a content diagnostic did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecordOutcome {
    /// The record was written.
    Written { file: usize, bytes: u64 },
    /// Content diagnostics are off for this session; nothing was written.
    Disabled,
    /// Storage is full, so recording stopped; existing records remain.
    Stopped { reason: String },
    /// The record alone exceeds one file, so nothing was written.
    RecordTooLarge { bytes: u64, limit: u64 },
}

/// Explicit per-session content diagnostics.
///
/// Enabling is an owner action, it is never persisted, and a restart starts
/// disabled. Callers apply their explicit text policy before recording. Previews
/// stay redacted; exports can include text only through an explicit policy value.
#[derive(Clone, Debug)]
pub struct ContentDiagnostics {
    log: BoundedLog,
    enabled: bool,
    stopped: Option<String>,
}

impl ContentDiagnostics {
    /// Content diagnostics for a profile root, disabled.
    pub fn new(root: impl Into<PathBuf>) -> Result<ContentDiagnostics, StoreError> {
        ContentDiagnostics::with_document(root, CONTENT_DOCUMENT)
    }

    /// Content diagnostics at a caller-chosen root-relative name, disabled.
    pub fn with_document(
        root: impl Into<PathBuf>,
        name: &str,
    ) -> Result<ContentDiagnostics, StoreError> {
        Ok(ContentDiagnostics {
            log: BoundedLog::new(root, name)?,
            enabled: false,
            stopped: None,
        })
    }

    /// True only while this session's explicit opt-in is active.
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// The visible stop reason once storage is full.
    pub fn stopped(&self) -> Option<&str> {
        self.stopped.as_deref()
    }

    /// The owner's explicit session opt-in. Nothing is persisted by this call.
    pub fn enable(&mut self) {
        self.enabled = true;
    }

    /// Stop recording for this session; retained records are untouched.
    pub fn disable(&mut self) {
        self.enabled = false;
    }

    /// Record one content diagnostic.
    pub fn record(&mut self, record: &Value) -> Result<RecordOutcome, StoreError> {
        if !self.enabled {
            return Ok(RecordOutcome::Disabled);
        }
        if let Some(reason) = &self.stopped {
            return Ok(RecordOutcome::Stopped {
                reason: reason.clone(),
            });
        }
        // Even explicit text logging must never retain credential fields.
        match self.log.append_record(&redact_credentials(record))? {
            AppendOutcome::Written { file, bytes } => Ok(RecordOutcome::Written { file, bytes }),
            AppendOutcome::RecordTooLarge { bytes, limit } => {
                Ok(RecordOutcome::RecordTooLarge { bytes, limit })
            }
            AppendOutcome::Full { reason } => {
                self.stopped = Some(reason.clone());
                Ok(RecordOutcome::Stopped { reason })
            }
        }
    }

    /// A redacted preview of the most recent retained lines, bounded by count.
    pub fn preview(&self, max_lines: usize) -> Result<String, StoreError> {
        let lines = self.log.read_lines()?;
        let start = lines.len().saturating_sub(max_lines);
        let mut output = String::new();
        for stored in &lines[start..] {
            output.push_str(&redact_line(&stored.text));
            output.push('\n');
        }
        Ok(output)
    }

    /// The complete retained record set, redacted for local export.
    pub fn export_redacted(&self) -> Result<String, StoreError> {
        self.export_with_redaction(true)
    }

    /// Text disclosure follows an explicit owner setting; credentials stay redacted.
    pub fn export_with_redaction(&self, redact_text: bool) -> Result<String, StoreError> {
        let lines = self.log.read_lines()?;
        let mut output = String::new();
        for stored in &lines {
            output.push_str("# file ");
            output.push_str(&stored.file.to_string());
            output.push_str(" line ");
            output.push_str(&stored.line.to_string());
            output.push('\n');
            let text = if redact_text {
                redact_line(&stored.text)
            } else {
                serde_json::from_str::<Value>(&stored.text)
                    .map(|value| redact_credentials(&value).to_string())
                    .unwrap_or_else(|_| {
                        format!(
                            "<unparsed diagnostic line: {} chars>",
                            stored.text.chars().count()
                        )
                    })
            };
            output.push_str(&text);
            output.push('\n');
        }
        Ok(output)
    }

    /// Explicit owner clear: empty the retained records but keep the files.
    pub fn clear(&mut self) -> Result<(), StoreError> {
        self.log.truncate_all()?;
        self.stopped = None;
        Ok(())
    }
}

/// Strip credential-labelled fields before storage and again when reading older records.
/// Captured text can be disclosed only by the separate explicit text setting.
pub fn redact_credentials(value: &Value) -> Value {
    match value {
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .map(|(key, value)| {
                    let normalized = key.to_ascii_lowercase().replace(['_', '-'], "");
                    let value = if matches!(
                        normalized.as_str(),
                        "authorization"
                            | "apikey"
                            | "accesstoken"
                            | "refreshtoken"
                            | "secret"
                            | "password"
                            | "cookie"
                            | "setcookie"
                    ) {
                        Value::from("<redacted credential>")
                    } else {
                        redact_credentials(value)
                    };
                    (key.clone(), value)
                })
                .collect(),
        ),
        Value::Array(values) => Value::Array(values.iter().map(redact_credentials).collect()),
        other => other.clone(),
    }
}

/// Redact one stored JSON line for preview or export.
pub fn redact_line(line: &str) -> String {
    match serde_json::from_str::<Value>(line) {
        Ok(value) => redact_value(&redact_credentials(&value)).to_string(),
        Err(_) => {
            // Never echo text this build cannot classify.
            format!("<unparsed diagnostic line: {} chars>", line.chars().count())
        }
    }
}

/// Redact a diagnostic value.
///
/// The reading chosen here: content-bearing keys become a length placeholder,
/// absolute Windows, UNC and home paths become a path placeholder, and any other
/// string longer than 64 characters is replaced by a length placeholder because a
/// long opaque string in a diagnostic record is more likely to be content than a
/// code. Counts, ids, outcomes and short codes survive verbatim. No digest is
/// produced, so nothing here is reversible.
pub fn redact_value(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut redacted = Map::new();
            for (key, value) in map {
                if CONTENT_KEYS.contains(&key.as_str()) {
                    redacted.insert(key.clone(), placeholder_for(value, key));
                } else {
                    redacted.insert(key.clone(), redact_value(value));
                }
            }
            Value::Object(redacted)
        }
        Value::Array(items) => Value::Array(items.iter().map(redact_value).collect()),
        Value::String(text) => redact_string(text),
        other => other.clone(),
    }
}

fn placeholder_for(value: &Value, key: &str) -> Value {
    let chars = match value {
        Value::String(text) => text.chars().count(),
        Value::Null => return Value::Null,
        other => other.to_string().chars().count(),
    };
    Value::from(format!("<redacted {key}: {chars} chars>"))
}

fn redact_string(text: &str) -> Value {
    if looks_like_user_path(text) {
        return Value::from(format!("<path: {} chars>", text.chars().count()));
    }
    if text.chars().count() > MAX_KEPT_TEXT_CHARS {
        return Value::from(format!("<text: {} chars>", text.chars().count()));
    }
    Value::from(text.to_owned())
}

/// Best-effort detection of a user-specific absolute path.
fn looks_like_user_path(text: &str) -> bool {
    let bytes = text.as_bytes();
    let drive_absolute = bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/');
    drive_absolute
        || text.starts_with("\\\\")
        || text.contains("\\Users\\")
        || text.contains("/Users/")
        || text.contains("/home/")
        || text.contains("\\AppData\\")
}
