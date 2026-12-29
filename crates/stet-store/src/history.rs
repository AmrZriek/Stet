//! Opt-in correction history and its retention policy.
//!
//! History is a product decision, not an implementation convenience:
//!
//! - a fresh profile records nothing until the owner grants consent explicitly;
//! - consent can be withdrawn, which stops new records and keeps the existing
//!   ones visible instead of deleting them;
//! - an enabled history keeps at most HISTORY_CAP records with no invented
//!   expiry, evicting the oldest deterministically;
//! - clearing history is an explicit owner action that also drops the in-RAM undo
//!   state for those records;
//! - a history entry is never edit authority. Nothing here can replay a
//!   replacement, mint a fresh undo token, or re-commit an earlier correction,
//!   and imported or legacy records carry no undo authority at all.
//!
//! The document is stored as history.v2.jsonl inside the profile root, through
//! the same staged, atomic, recoverable Store as every other V2 document. The
//! file is rewritten as a whole on change so a record transition can never
//! interleave with another write; an interrupted rewrite leaves the previous
//! readable file in place and the previous whole file is retained as the
//! .previous backup. Unreadable lines are counted and reported with their line
//! numbers, and the valid records survive.
//!
//! History holds the owner's own text (the original and the corrected
//! selection), so this module never routes it to a log: content diagnostics are
//! the separate, explicit per-session opt-in in the diagnostics module.

use std::collections::BTreeMap;
use std::fmt;
use std::path::PathBuf;

use serde_json::{Map, Value};

use crate::document::{DocumentSpec, Schema};
use crate::error::StoreError;
use crate::store::Store;

/// The enabled history cap: at most this many records, oldest evicted first.
pub const HISTORY_CAP: usize = 200;

/// Byte ceiling for the retained journal, in addition to the entry ceiling. A handful of very
/// long records must never grow the file without bound; the oldest are dropped first, exactly
/// as the entry ceiling drops them.
pub const HISTORY_MAX_BYTES: usize = 8 * 1024 * 1024;

/// Encoded JSONL size, including escaping and the line separator.
fn record_bytes(entry: &HistoryEntry) -> usize {
    entry.to_json().to_string().len() + 1
}

/// The stored history document inside a profile root.
pub const HISTORY_DOCUMENT: &str = "history.v2.jsonl";

/// The current history-record schema.
pub const HISTORY_SCHEMA: u32 = 1;

/// The prefix of the retained-line-count header at the head of the journal.
const QUARANTINE_HEADER: &str = "# quarantined ";

/// The prefix of the provenance header that records consent.
const PROVENANCE_HEADER: &str = "# stet-history ";

/// How far a correction actually got.
///
/// The states are reported separately because "copied" and "verified" are
/// different promises, and "uncertain" must never be upgraded to "verified" by a
/// later read. A record that came from V1 or an import is "legacy_unknown".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum DeliveryState {
    /// Generated into the review surface; nothing was published.
    Generated,
    /// The correction was placed on the clipboard.
    Copied,
    /// Input was sent, but consumption could not be observed.
    Attempted,
    /// Paste chord and clipboard receipt completed, but full read-back was unavailable.
    Applied,
    /// The target document was read back and matched the correction.
    Verified,
    /// Input may or may not have landed; the outcome is not known.
    Uncertain,
    /// The correction or the delivery failed.
    Failed,
    /// A record carried over from V1 or an import whose delivery is unknown.
    LegacyUnknown,
}

impl DeliveryState {
    /// The stored spelling of this state.
    pub fn as_str(self) -> &'static str {
        match self {
            DeliveryState::Generated => "generated",
            DeliveryState::Copied => "copied",
            DeliveryState::Attempted => "attempted",
            DeliveryState::Applied => "applied",
            DeliveryState::Verified => "verified",
            DeliveryState::Uncertain => "uncertain",
            DeliveryState::Failed => "failed",
            DeliveryState::LegacyUnknown => "legacy_unknown",
        }
    }

    /// Parse a stored spelling. Unknown values are refused, never guessed.
    pub fn parse(text: &str) -> Option<DeliveryState> {
        Some(match text {
            "generated" => DeliveryState::Generated,
            "copied" => DeliveryState::Copied,
            "attempted" => DeliveryState::Attempted,
            "applied" => DeliveryState::Applied,
            "verified" => DeliveryState::Verified,
            "uncertain" => DeliveryState::Uncertain,
            "failed" => DeliveryState::Failed,
            "legacy_unknown" => DeliveryState::LegacyUnknown,
            _ => return None,
        })
    }
}

impl fmt::Display for DeliveryState {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// One correction history record.
///
/// The record stores text so the owner can read what happened. It carries no
/// token, capability or grant: is_undo_authority is false for every record this
/// module can load or produce.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryEntry {
    /// Stable record identity; delivery transitions update the same id.
    pub id: String,
    /// Seconds since the Unix epoch when the record was first written.
    pub timestamp: i64,
    /// The writing task's identity, when the host has one.
    pub task_id: Option<String>,
    /// How far the correction got.
    pub delivery: DeliveryState,
    /// The owner's original selection.
    pub original: String,
    /// The correction as produced, when one exists.
    pub corrected: Option<String>,
    /// A coarse target application name, never a path or a window handle.
    pub target_app: Option<String>,
    /// Whether the correction was subsequently undone.
    pub undone: bool,
    /// Schema version the record was stored under.
    pub schema: u32,
    /// True when the record came from V1 or an import rather than this profile.
    pub imported: bool,
}

impl HistoryEntry {
    /// Build a record that has not yet been stored.
    pub fn new(id: impl Into<String>, original: impl Into<String>) -> HistoryEntry {
        HistoryEntry {
            id: id.into(),
            timestamp: now_seconds(),
            task_id: None,
            delivery: DeliveryState::Generated,
            original: original.into(),
            corrected: None,
            target_app: None,
            undone: false,
            schema: HISTORY_SCHEMA,
            imported: false,
        }
    }

    /// History is never edit authority: no record can authorise a replacement,
    /// a retry or an undo.
    pub fn is_undo_authority(&self) -> bool {
        false
    }

    /// True when this record may be presented as a verified delivery.
    pub fn is_verified(&self) -> bool {
        self.delivery == DeliveryState::Verified && !self.imported && !self.undone
    }

    fn to_json(&self) -> Value {
        let mut map = Map::new();
        map.insert("schema".to_owned(), Value::from(self.schema));
        map.insert("id".to_owned(), Value::from(self.id.clone()));
        map.insert("timestamp".to_owned(), Value::from(self.timestamp));
        map.insert("task_id".to_owned(), optional_text(self.task_id.as_deref()));
        map.insert("delivery".to_owned(), Value::from(self.delivery.as_str()));
        map.insert("original".to_owned(), Value::from(self.original.clone()));
        map.insert(
            "corrected".to_owned(),
            optional_text(self.corrected.as_deref()),
        );
        map.insert(
            "target_app".to_owned(),
            optional_text(self.target_app.as_deref()),
        );
        map.insert("undone".to_owned(), Value::Bool(self.undone));
        map.insert("imported".to_owned(), Value::Bool(self.imported));
        Value::Object(map)
    }

    fn from_json(value: &Value) -> Result<HistoryEntry, String> {
        let schema = value
            .get("schema")
            .and_then(Value::as_u64)
            .and_then(|schema| u32::try_from(schema).ok())
            .ok_or_else(|| "record omits a schema version".to_owned())?;
        if schema > HISTORY_SCHEMA {
            return Err(format!(
                "record requires schema {schema}, this build stores {HISTORY_SCHEMA}"
            ));
        }
        let id = value
            .get("id")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
            .ok_or_else(|| "record omits a stable id".to_owned())?;
        let timestamp = value
            .get("timestamp")
            .and_then(Value::as_i64)
            .ok_or_else(|| "record omits a timestamp".to_owned())?;
        let delivery = value
            .get("delivery")
            .and_then(Value::as_str)
            .and_then(DeliveryState::parse)
            .ok_or_else(|| "record omits a known delivery state".to_owned())?;
        let original = value
            .get("original")
            .and_then(Value::as_str)
            .ok_or_else(|| "record omits the original".to_owned())?;
        Ok(HistoryEntry {
            id: id.to_owned(),
            timestamp,
            task_id: value
                .get("task_id")
                .and_then(Value::as_str)
                .map(str::to_owned),
            delivery,
            original: original.to_owned(),
            corrected: value
                .get("corrected")
                .and_then(Value::as_str)
                .map(str::to_owned),
            target_app: value
                .get("target_app")
                .and_then(Value::as_str)
                .map(str::to_owned),
            undone: value
                .get("undone")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            schema,
            imported: value
                .get("imported")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        })
    }
}

fn optional_text(text: Option<&str>) -> Value {
    match text {
        Some(text) => Value::from(text.to_owned()),
        None => Value::Null,
    }
}

fn now_seconds() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or_default()
}

/// Lines that could not be read, with their 1-based line numbers and reasons.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QuarantineReport {
    /// The 1-based line number of each unreadable record.
    pub lines: Vec<u64>,
    /// The reason each line was refused, in the same order.
    pub reasons: Vec<String>,
}

impl QuarantineReport {
    /// True when nothing was quarantined.
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// How many lines were quarantined.
    pub fn count(&self) -> usize {
        self.lines.len()
    }

    fn push(&mut self, line: u64, reason: String) {
        self.lines.push(line);
        self.reasons.push(reason);
    }
}

/// An undo grant explicitly minted for one verified record.
///
/// The grant lives only in RAM, expires, and is single use. It is dropped when
/// its record is cleared, evicted, transitions away from verified, or undone.
#[derive(Clone, Debug)]
struct UndoGrant {
    token: u64,
    expires_at: i64,
    consumed: bool,
}

/// The outcome of redeeming an undo grant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UndoRedeem {
    /// The grant is live; the caller may now perform the undo it authorises.
    Granted,
    /// No grant exists for that record (never minted, cleared, or already gone).
    NoGrant,
    /// The token does not match the live grant.
    WrongToken,
    /// The single-use grant was already spent.
    AlreadyUsed,
    /// The grant's time window closed.
    Expired,
}

/// The owner's explicit consent to record local history.
///
/// Only an owner action produces this value; there is no default, no migration
/// of V1 consent, and no way to construct it from stored data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Consent(bool);

impl Consent {
    /// The owner explicitly agreed to local history in this profile.
    pub fn owner_granted() -> Consent {
        Consent(true)
    }

    /// True only for owner-granted consent.
    pub fn is_owner_consent(self) -> bool {
        self.0
    }
}

/// The live owner's history: consent state, the records and the RAM undo store.
///
/// Nothing here polls, spawns a thread or watches the filesystem. Every call is a
/// short synchronous operation over a bounded document, and the host decides when
/// to call it.
#[derive(Debug)]
pub struct History {
    store: Store,
    spec: DocumentSpec,
    relative: String,
    cap: usize,
    enabled: bool,
    records: Vec<HistoryEntry>,
    undo: BTreeMap<String, UndoGrant>,
    next_token: u64,
    quarantine: QuarantineReport,
    provenance_present: bool,
    preserve_before_write: bool,
}

impl History {
    /// The history document for a profile root. Nothing is read or created yet.
    pub fn new(root: impl Into<PathBuf>) -> Result<History, StoreError> {
        History::with_document(root, HISTORY_DOCUMENT)
    }

    /// The history document at a caller-chosen name inside the profile root.
    pub fn with_document(root: impl Into<PathBuf>, name: &str) -> Result<History, StoreError> {
        let schema =
            Schema::current_only(HISTORY_SCHEMA).map_err(|error| StoreError::InvalidDocument {
                path: PathBuf::from(name),
                detail: error.to_string(),
            })?;
        let spec = DocumentSpec::new(name, schema)?;
        Ok(History {
            store: Store::new(root),
            relative: name.to_owned(),
            spec,
            cap: HISTORY_CAP,
            enabled: false,
            records: Vec::new(),
            undo: BTreeMap::new(),
            next_token: 1,
            quarantine: QuarantineReport::default(),
            provenance_present: false,
            preserve_before_write: false,
        })
    }

    /// The effective entry cap; never above HISTORY_CAP.
    pub fn cap(&self) -> usize {
        self.cap
    }

    /// Lower the cap for an owner-configured retention preference.
    ///
    /// The request is clamped into 1..=HISTORY_CAP, so the hard product maximum
    /// can never be widened. Trimming existing records above the new cap is a
    /// separate, explicit host preview action; this only bounds future writes.
    pub fn set_cap(&mut self, requested: usize) -> usize {
        self.cap = requested.clamp(1, HISTORY_CAP);
        self.cap
    }

    /// True only after explicit consent in this profile.
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// The stored records, oldest first.
    pub fn entries(&self) -> &[HistoryEntry] {
        &self.records
    }

    /// The unreadable lines found by the last load or save.
    pub fn quarantine(&self) -> &QuarantineReport {
        &self.quarantine
    }

    /// Read the document from disk into memory.
    ///
    /// Provenance is read from the file itself so a restart can never invent
    /// consent: a document without the provenance header is not treated as
    /// enabled, and its records are marked imported with legacy delivery and no
    /// undo authority. A file this build cannot recognise is retained under a
    /// quarantine name before the next write can replace it.
    pub fn load(&mut self) -> Result<(), StoreError> {
        match self.load_from_disk()? {
            Some(loaded) => {
                self.enabled = loaded.provenance;
                self.records = loaded.entries;
                self.quarantine = loaded.quarantine;
                self.provenance_present = loaded.provenance;
                self.preserve_before_write = loaded.unrecognised;
                self.undo.clear();
            }
            None => {
                self.enabled = false;
                self.records.clear();
                self.quarantine = QuarantineReport::default();
                self.provenance_present = false;
                self.preserve_before_write = false;
                self.undo.clear();
            }
        }
        Ok(())
    }

    /// Enable history for this profile. Requires explicit owner consent; a
    /// record is never written without both the consent value and the stored
    /// provenance flag.
    pub fn enable(&mut self, consent: Consent) -> Result<(), StoreError> {
        if !consent.is_owner_consent() {
            return Err(StoreError::InvalidDocument {
                path: self.store.root().join(&self.relative),
                detail: "history requires explicit owner consent".to_owned(),
            });
        }
        if self.enabled {
            return Ok(());
        }
        let enabled = true;
        self.commit(enabled, self.records.clone(), self.undo.clone())
    }

    /// Stop recording. Existing records stay on disk and in memory, which is the
    /// visible retained-not-deleted state the owner sees.
    pub fn disable(&mut self) -> Result<(), StoreError> {
        if !self.enabled {
            return Ok(());
        }
        let enabled = false;
        self.commit(enabled, self.records.clone(), self.undo.clone())
    }

    /// Record a correction if history is enabled and consented.
    ///
    /// Refuses when history is off (nothing is written and nothing is queued) and
    /// for empty or identical no-op content. When the cap is reached the oldest
    /// record is evicted first. Returns whether the record was written.
    pub fn record(&mut self, mut entry: HistoryEntry) -> Result<bool, StoreError> {
        if !self.enabled || !self.provenance_present {
            return Ok(false);
        }
        if entry.id.is_empty() || entry.original.is_empty() {
            return Ok(false);
        }
        if self.records.iter().any(|known| known.id == entry.id) {
            return self.replace_existing(entry);
        }
        if let Some(corrected) = entry.corrected.as_deref()
            && corrected == entry.original
        {
            return Ok(false);
        }
        entry.schema = HISTORY_SCHEMA;
        let mut records = self.records.clone();
        records.push(entry);
        let mut undo = self.undo.clone();
        self.enforce_limits(&mut records, &mut undo);
        self.commit(self.enabled, records, undo)?;
        Ok(true)
    }

    /// Record a delivery transition for an existing record id.
    ///
    /// A record can move towards a verified state only when the transition is
    /// truthful: an imported or legacy record can never be reported verified, and
    /// no read path turns an uncertain delivery into a verified one.
    pub fn transition(&mut self, id: &str, delivery: DeliveryState) -> Result<bool, StoreError> {
        if !self.enabled || !self.provenance_present {
            return Ok(false);
        }
        let Some(entry) = self.records.iter().find(|entry| entry.id == id) else {
            return Ok(false);
        };
        if entry.imported && matches!(delivery, DeliveryState::Verified | DeliveryState::Applied) {
            return Ok(false);
        }
        if matches!(
            entry.delivery,
            DeliveryState::Verified | DeliveryState::Applied
        ) && delivery == DeliveryState::Uncertain
        {
            return Ok(false);
        }
        let mut records = self.records.clone();
        let mut undo = self.undo.clone();
        let Some(entry) = records.iter_mut().find(|entry| entry.id == id) else {
            return Ok(false);
        };
        entry.delivery = delivery;
        if delivery != DeliveryState::Verified {
            undo.remove(id);
        }
        self.commit(self.enabled, records, undo)?;
        Ok(true)
    }

    /// Mark an entry undone after an owner-initiated undo succeeded, and drop its
    /// undo grant.
    pub fn mark_undone(&mut self, id: &str) -> Result<bool, StoreError> {
        if !self.enabled || !self.provenance_present {
            return Ok(false);
        }
        if !self.records.iter().any(|entry| entry.id == id) {
            return Ok(false);
        }
        let mut records = self.records.clone();
        let mut undo = self.undo.clone();
        if let Some(entry) = records.iter_mut().find(|entry| entry.id == id) {
            entry.undone = true;
        }
        undo.remove(id);
        self.commit(self.enabled, records, undo)?;
        Ok(true)
    }

    /// Explicit owner clear: remove the records from disk and memory and drop the
    /// RAM undo state for them.
    ///
    /// The previous whole file is retained as the .previous backup and any
    /// unreadable lines stay counted in the quarantine header, so a clear action
    /// is not a silent destruction of evidence.
    pub fn clear(&mut self) -> Result<(), StoreError> {
        if !self.enabled && self.records.is_empty() && !self.path().exists() {
            return Ok(());
        }
        self.commit(self.enabled, Vec::new(), BTreeMap::new())
    }

    /// Store an operator-visible undo grant for a record that a verified
    /// replacement created, and return the token.
    ///
    /// A grant can only be minted while history is enabled and consented, and it
    /// never touches history text. An imported or legacy record, or one not
    /// verified, can never hold one.
    pub fn grant_undo(&mut self, id: &str, now: i64, ttl_seconds: i64) -> Option<u64> {
        if !self.enabled || !self.provenance_present {
            return None;
        }
        if !self.can_undo(id) {
            return None;
        }
        let token = self.next_token;
        self.next_token = self.next_token.saturating_add(1);
        self.undo.insert(
            id.to_owned(),
            UndoGrant {
                token,
                expires_at: now.saturating_add(ttl_seconds),
                consumed: false,
            },
        );
        Some(token)
    }

    /// Redeem an undo grant exactly once. Expired, unknown, consumed or cleared
    /// grants are refused, and the refusal does not consume anything else.
    pub fn redeem_undo(&mut self, id: &str, token: u64, now: i64) -> UndoRedeem {
        let Some(grant) = self.undo.get_mut(id) else {
            return UndoRedeem::NoGrant;
        };
        if grant.token != token {
            return UndoRedeem::WrongToken;
        }
        if grant.consumed {
            return UndoRedeem::AlreadyUsed;
        }
        if now >= grant.expires_at {
            self.undo.remove(id);
            return UndoRedeem::Expired;
        }
        grant.consumed = true;
        if self.can_undo(id) {
            UndoRedeem::Granted
        } else {
            UndoRedeem::NoGrant
        }
    }

    /// Refuse any attempt to turn history into edit authority.
    ///
    /// Selecting a history entry may only prefill an editor with a previously
    /// corrected text the owner then reviews; it can never authorise a
    /// replacement. Exposed so callers have one named, testable answer instead of
    /// reimplementing the rule.
    pub fn is_edit_authority(_id: &str) -> bool {
        false
    }

    /// True when a stored record may mint an undo grant at all.
    pub fn can_undo(&self, id: &str) -> bool {
        self.records
            .iter()
            .find(|entry| entry.id == id)
            .is_some_and(|entry| !entry.imported && entry.is_verified())
    }

    /// Store a legacy or imported record.
    ///
    /// Imported records are marked imported with legacy delivery when their
    /// delivery is unknown, and never gain undo authority.
    pub fn record_imported(&mut self, mut entry: HistoryEntry) -> Result<bool, StoreError> {
        entry.imported = true;
        entry.schema = HISTORY_SCHEMA;
        if entry.delivery == DeliveryState::Generated {
            entry.delivery = DeliveryState::LegacyUnknown;
        }
        self.record(entry)
    }

    /// Carry consented legacy records without enabling future recording. One
    /// atomic commit preserves the previous opt-in state on failures or crashes.
    pub fn import_retained(
        &mut self,
        entries: Vec<HistoryEntry>,
        consent: Consent,
    ) -> Result<usize, StoreError> {
        if !consent.is_owner_consent() {
            return Err(StoreError::InvalidDocument {
                path: self.path(),
                detail: "importing history requires explicit owner consent".to_owned(),
            });
        }
        let mut records = self.records.clone();
        let mut carried = 0;
        for mut entry in entries {
            if entry.id.is_empty()
                || entry.original.is_empty()
                || entry.corrected.as_deref() == Some(entry.original.as_str())
                || records.iter().any(|known| known.id == entry.id)
            {
                continue;
            }
            entry.imported = true;
            entry.schema = HISTORY_SCHEMA;
            entry.delivery = DeliveryState::LegacyUnknown;
            records.push(entry);
            carried += 1;
        }
        if carried == 0 {
            return Ok(0);
        }
        let mut undo = self.undo.clone();
        self.enforce_limits(&mut records, &mut undo);
        self.commit(self.enabled, records, undo)?;
        Ok(carried)
    }

    /// True when the journal file exists on disk.
    pub fn exists(&self) -> bool {
        self.path().exists()
    }

    fn path(&self) -> PathBuf {
        self.store.root().join(&self.relative)
    }

    fn enforce_limits(
        &self,
        records: &mut Vec<HistoryEntry>,
        undo: &mut BTreeMap<String, UndoGrant>,
    ) {
        while records.len() > self.cap {
            let evicted = records.remove(0);
            undo.remove(&evicted.id);
        }
        // The byte ceiling is the second half of the same promise: retained history has a
        // size the owner can predict, and the oldest records are the ones that go.
        // Leave room for the slightly longer disabled header so Stop still fits.
        let mut bytes = encode_history(false, &[], &self.quarantine).len()
            + records.iter().map(record_bytes).sum::<usize>();
        while bytes > HISTORY_MAX_BYTES && records.len() > 1 {
            let evicted = records.remove(0);
            undo.remove(&evicted.id);
            bytes -= record_bytes(&evicted);
        }
    }

    fn replace_existing(&mut self, mut entry: HistoryEntry) -> Result<bool, StoreError> {
        let mut records = self.records.clone();
        let Some(existing) = records.iter_mut().find(|known| known.id == entry.id) else {
            return Ok(false);
        };
        if existing.imported && !entry.imported {
            // An imported record stays imported; a host write cannot launder it.
            return Ok(false);
        }
        entry.undone = existing.undone;
        entry.schema = HISTORY_SCHEMA;
        let id = entry.id.clone();
        let drop_undo = entry.delivery != DeliveryState::Verified;
        *existing = entry;
        let mut undo = self.undo.clone();
        if drop_undo {
            undo.remove(&id);
        }
        self.enforce_limits(&mut records, &mut undo);
        self.commit(self.enabled, records, undo)?;
        Ok(true)
    }

    /// Persist the candidate state and only then publish it in memory.
    fn commit(
        &mut self,
        enabled: bool,
        records: Vec<HistoryEntry>,
        undo: BTreeMap<String, UndoGrant>,
    ) -> Result<(), StoreError> {
        // Loading may have failed, or a newer Stet may have written the journal
        // since our last read. Neither permits this build to replace future data.
        self.load_from_disk()?;
        if self.preserve_before_write {
            self.store.preserve_unreadable(&self.spec)?;
            self.preserve_before_write = false;
        }
        let bytes = encode_history(enabled, &records, &self.quarantine);
        self.store.write_journal(&self.spec, &bytes)?;
        self.enabled = enabled;
        self.records = records;
        self.undo = undo;
        self.provenance_present = true;
        Ok(())
    }

    fn load_from_disk(&self) -> Result<Option<LoadedHistory>, StoreError> {
        let bytes = match self.store.read_journal(&self.spec) {
            Ok(bytes) => bytes,
            Err(StoreError::Missing { .. }) => return Ok(None),
            Err(error) => return Err(error),
        };
        refuse_future_history(&bytes, &self.path())?;
        Ok(Some(decode_history(&bytes)))
    }
}

fn refuse_future_history(bytes: &[u8], path: &std::path::Path) -> Result<(), StoreError> {
    for line in String::from_utf8_lossy(bytes).lines() {
        let body = line.strip_prefix(PROVENANCE_HEADER).unwrap_or(line);
        if let Ok(value) = serde_json::from_str::<Value>(body)
            && let Some(found) = value.get("schema").and_then(Value::as_u64)
            && found > u64::from(HISTORY_SCHEMA)
        {
            return Err(StoreError::FutureSchema {
                path: path.to_path_buf(),
                found: u32::try_from(found).unwrap_or(u32::MAX),
                supported: HISTORY_SCHEMA,
            });
        }
    }
    Ok(())
}

struct LoadedHistory {
    entries: Vec<HistoryEntry>,
    quarantine: QuarantineReport,
    provenance: bool,
    unrecognised: bool,
}

fn encode_history(
    enabled: bool,
    records: &[HistoryEntry],
    quarantine: &QuarantineReport,
) -> Vec<u8> {
    let mut out = String::new();
    let offence = quarantine_json(quarantine);
    out.push_str(QUARANTINE_HEADER);
    out.push_str(&offence.to_string());
    out.push('\n');
    let mut provenance = Map::new();
    provenance.insert("schema".to_owned(), Value::from(HISTORY_SCHEMA));
    provenance.insert("enabled".to_owned(), Value::Bool(enabled));
    provenance.insert("consent".to_owned(), Value::Bool(enabled));
    out.push_str(PROVENANCE_HEADER);
    out.push_str(&Value::Object(provenance).to_string());
    out.push('\n');
    for entry in records {
        out.push_str(&entry.to_json().to_string());
        out.push('\n');
    }
    out.into_bytes()
}

fn quarantine_json(report: &QuarantineReport) -> Value {
    let mut map = Map::new();
    map.insert(
        "count".to_owned(),
        Value::from(u64::try_from(report.count()).unwrap_or(u64::MAX)),
    );
    map.insert(
        "lines".to_owned(),
        Value::Array(report.lines.iter().map(|line| Value::from(*line)).collect()),
    );
    map.insert(
        "reasons".to_owned(),
        Value::Array(
            report
                .reasons
                .iter()
                .map(|reason| Value::from(reason.clone()))
                .collect(),
        ),
    );
    Value::Object(map)
}

fn decode_history(bytes: &[u8]) -> LoadedHistory {
    let text = String::from_utf8_lossy(bytes);
    let mut entries: Vec<HistoryEntry> = Vec::new();
    let mut quarantine = QuarantineReport::default();
    let mut provenance = false;
    let mut provenance_seen = false;
    for (index, line) in text.lines().enumerate() {
        let number = u64::try_from(index).unwrap_or(u64::MAX).saturating_add(1);
        if line.trim().is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix(PROVENANCE_HEADER) {
            match serde_json::from_str::<Value>(rest) {
                Ok(value) => {
                    provenance_seen = value.get("schema").and_then(Value::as_u64)
                        == Some(u64::from(HISTORY_SCHEMA))
                        && value.get("enabled").and_then(Value::as_bool).is_some()
                        && value.get("consent").and_then(Value::as_bool).is_some();
                    provenance = value.get("schema").and_then(Value::as_u64)
                        == Some(u64::from(HISTORY_SCHEMA))
                        && value.get("enabled").and_then(Value::as_bool) == Some(true)
                        && value.get("consent").and_then(Value::as_bool) == Some(true);
                }
                Err(error) => quarantine.push(number, format!("provenance is not JSON: {error}")),
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix(QUARANTINE_HEADER) {
            if let Ok(value) = serde_json::from_str::<Value>(rest)
                && let Some(lines) = value.get("lines").and_then(Value::as_array)
                && let Some(reasons) = value.get("reasons").and_then(Value::as_array)
            {
                for (line_number, reason) in lines.iter().zip(reasons.iter()) {
                    if let (Some(line_number), Some(reason)) =
                        (line_number.as_u64(), reason.as_str())
                        && !quarantine.lines.contains(&line_number)
                    {
                        quarantine.push(line_number, reason.to_owned());
                    }
                }
            }
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        match serde_json::from_str::<Value>(line) {
            Ok(value) => match HistoryEntry::from_json(&value) {
                Ok(mut entry) => {
                    if !provenance_seen {
                        // A file without this build's provenance header cannot
                        // vouch for any delivery claim it carries.
                        entry.imported = true;
                        entry.delivery = DeliveryState::LegacyUnknown;
                    }
                    entries.push(entry);
                }
                Err(reason) => quarantine.push(number, reason),
            },
            Err(error) => quarantine.push(number, format!("line is not JSON: {error}")),
        }
    }
    // Deduplicate by stable id, later line wins: a transition rewrites the record.
    let mut order: Vec<String> = Vec::new();
    let mut latest: BTreeMap<String, HistoryEntry> = BTreeMap::new();
    for entry in entries {
        if !latest.contains_key(&entry.id) {
            order.push(entry.id.clone());
        }
        latest.insert(entry.id.clone(), entry);
    }
    let entries = order
        .into_iter()
        .filter_map(|id| latest.remove(&id))
        .collect();
    LoadedHistory {
        entries,
        quarantine,
        provenance,
        unrecognised: !provenance_seen,
    }
}
