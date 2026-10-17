//! The destination V2 profile: consent, staging, the commit point and recovery.
//!
//! The import is ordered so that the configuration document is written **last**
//! (apart from the completion marker). Everything before it is either archival
//! data under `migration/<import-id>/` or additive legacy history records, so an
//! interrupted import never leaves a half-written configuration: either the
//! previous configuration still stands or there is none, and a re-run completes
//! the work from the pending marker.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use stet_v2_store::history::{Consent as StoreConsent, History};
use stet_v2_store::{DocumentSpec, Schema, Store, StoreError};

use crate::error::{ImportError, ImportResult};
use crate::plan::{self, ImportPlan};
use crate::source::SourceProfile;

/// The V2 configuration document this importer writes.
pub const CONFIG_DOCUMENT: &str = "config.v2.json";
/// The V2 history journal, when V1 history is carried.
pub const HISTORY_DOCUMENT: &str = "history.v2.jsonl";
/// Written last; its presence is what makes an import complete.
pub const COMPLETE_MARKER: &str = "complete.json";
/// Written first; its presence without a completion marker means "resume me".
pub const PENDING_MARKER: &str = "pending.json";
/// Verbatim copy of the V1 config, kept inside the profile.
pub const SOURCE_ARCHIVE: &str = "source-config.json";
/// Verbatim copy of the V1 history journal, only when history is carried.
pub const SOURCE_HISTORY_ARCHIVE: &str = "source-history.jsonl";

/// Whether the owner chose to carry V1 history.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryChoice {
    /// Settings only; no history text is copied.
    Decline,
    /// Settings plus history, marked legacy/unknown.
    Carry,
}

impl HistoryChoice {
    /// The stored spelling.
    pub fn as_str(self) -> &'static str {
        match self {
            HistoryChoice::Decline => "declined",
            HistoryChoice::Carry => "carried",
        }
    }
}

/// How a later re-import treats configuration the owner changed in V2.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportMode {
    /// Default: V2 edits win and are reported, never overwritten.
    PreserveV2Edits,
    /// Explicit replacement, requested by the owner for this import.
    ReplaceRequested,
}

/// What the owner consented to import.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConsentScope {
    /// Settings and other configuration only.
    SettingsOnly,
    /// Settings plus the V1 history journal.
    SettingsAndHistory,
}

impl ConsentScope {
    /// The stored spelling used in refusals and reports.
    pub fn as_str(self) -> &'static str {
        match self {
            ConsentScope::SettingsOnly => "settings-only",
            ConsentScope::SettingsAndHistory => "settings-and-history",
        }
    }
}

/// The owner's explicit consent for one scope.
///
/// The type has no other constructor, so an import cannot run without a caller
/// having chosen a scope deliberately. The history scope is a separate value
/// because carrying history text is a different permission from carrying
/// settings.
#[derive(Clone, Copy, Debug)]
pub struct Consent {
    scope: ConsentScope,
}

impl Consent {
    /// Consent for settings only.
    pub fn for_settings_only() -> Consent {
        Consent {
            scope: ConsentScope::SettingsOnly,
        }
    }

    /// Consent for settings and history.
    pub fn for_settings_and_history() -> Consent {
        Consent {
            scope: ConsentScope::SettingsAndHistory,
        }
    }

    /// The scope this consent covers.
    pub fn scope(self) -> ConsentScope {
        self.scope
    }

    /// True when this consent covers the requested history choice.
    pub fn covers_history(self, choice: HistoryChoice) -> bool {
        match choice {
            HistoryChoice::Decline => true,
            HistoryChoice::Carry => self.scope == ConsentScope::SettingsAndHistory,
        }
    }
}

/// One import request: where to write, under what consent, and how.
#[derive(Clone, Debug)]
pub struct ImportRequest {
    destination: PathBuf,
    consent: Consent,
    history: HistoryChoice,
    mode: ImportMode,
}

impl ImportRequest {
    /// A settings-only request that preserves V2 edits.
    pub fn new(destination: impl Into<PathBuf>, consent: Consent) -> ImportRequest {
        ImportRequest {
            destination: destination.into(),
            consent,
            history: HistoryChoice::Decline,
            mode: ImportMode::PreserveV2Edits,
        }
    }

    /// Choose whether V1 history is carried.
    pub fn with_history(mut self, choice: HistoryChoice) -> ImportRequest {
        self.history = choice;
        self
    }

    /// Choose how V2 edits are treated.
    pub fn with_mode(mut self, mode: ImportMode) -> ImportRequest {
        self.mode = mode;
        self
    }

    /// The destination profile root.
    pub fn destination(&self) -> &Path {
        &self.destination
    }

    /// The consent this request carries.
    pub fn consent(&self) -> Consent {
        self.consent
    }

    /// The history choice this request carries.
    pub fn history(&self) -> HistoryChoice {
        self.history
    }

    /// The import mode this request carries.
    pub fn mode(&self) -> ImportMode {
        self.mode
    }
}

/// The result of a completed import.
#[derive(Debug)]
pub struct ImportOutcome {
    /// Deterministic identity of the source + mapper revision.
    pub import_id: String,
    /// True when the configuration document was written by this run.
    pub document_written: bool,
    /// True when V2 edits were detected and left in place.
    pub v2_edits_preserved: bool,
    /// True when this run completed work a previous run started.
    pub resumed: bool,
    /// The report that was stored (or the previous report on a no-op re-run).
    pub report: Value,
}

/// Build the plan for a preview without writing anything.
pub fn preview(source: &SourceProfile) -> ImportResult<ImportPlan> {
    let snapshot = source.snapshot()?;
    plan::build(&snapshot, HistoryChoice::Decline)
}

/// Build the plan for a preview with an explicit history choice.
pub fn preview_with(source: &SourceProfile, history: HistoryChoice) -> ImportResult<ImportPlan> {
    let snapshot = source.snapshot()?;
    plan::build(&snapshot, history)
}

/// Import one explicitly selected V1 profile into a fresh V2 destination.
pub fn import(source: &SourceProfile, request: &ImportRequest) -> ImportResult<ImportOutcome> {
    if !request.consent.covers_history(request.history) {
        return Err(ImportError::ConsentMissing {
            scope: "settings and history",
        });
    }
    // Read the source once, classify it, and never read it again for content.
    let snapshot = source.snapshot()?;
    let plan = plan::build(&snapshot, request.history)?;

    let destination = absolute(&request.destination)?;
    let state = inspect_destination(&destination, &plan.import_id)?;

    let converge = state.complete
        && request.mode == ImportMode::PreserveV2Edits
        && !state.v2_edits
        && plan.history_records.is_empty();
    if converge {
        let report = state.prior_report.unwrap_or_else(|| plan.report.clone());
        return Ok(ImportOutcome {
            import_id: plan.import_id,
            document_written: false,
            v2_edits_preserved: false,
            resumed: false,
            report,
        });
    }

    let store = Store::new(&destination);
    let resumed = state.pending;

    // 1. Pending marker: from here on a re-run knows to resume rather than restart.
    let pending = json!({
        "schema": 1,
        "import_id": plan.import_id,
        "mapper": plan::MAPPER_VERSION,
        "source_config_sha256": snapshot.config.sha256,
        "history": request.history.as_str(),
    });
    store.save_raw(
        &migration_name(&plan.import_id, PENDING_MARKER),
        &serde_json::to_vec_pretty(&pending).unwrap_or_default(),
    )?;

    // 2. Verbatim archives, so a later reader can see exactly what V1 held.
    store.save_raw(
        &migration_name(&plan.import_id, SOURCE_ARCHIVE),
        &snapshot.config.bytes,
    )?;
    if request.history == HistoryChoice::Carry
        && let Some(history) = &snapshot.history
    {
        store.save_raw(
            &migration_name(&plan.import_id, SOURCE_HISTORY_ARCHIVE),
            &history.bytes,
        )?;
    }

    // 3. Additive legacy history records (never configuration).
    let carried = carry_history(&destination, &plan)?;

    // 4. Prove the source did not change while we read and staged it.
    snapshot.verify_unchanged()?;

    // 5. Commit point: the configuration document.
    let mut document_written = false;
    let v2_edits_preserved = state.v2_edits && request.mode == ImportMode::PreserveV2Edits;
    if !v2_edits_preserved {
        store.save(&document_spec()?, &plan.document)?;
        document_written = true;
    }

    // 6. The report, then the completion marker.
    let mut report = plan.report.clone();
    report["outcome"] = Value::from(if resumed { "resumed" } else { "imported" });
    report["document_written"] = Value::Bool(document_written);
    report["v2_edits_preserved"] = Value::Bool(v2_edits_preserved);
    report["replaced_v2_edits"] = Value::Bool(state.v2_edits && !v2_edits_preserved);
    report["resumed"] = Value::Bool(resumed);
    report["history_carried"] = Value::from(carried as u64);
    report["source_verified_unchanged"] = Value::Bool(true);
    store.save(&report_spec(&plan.import_id)?, &report)?;
    let complete = json!({
        "schema": 1,
        "import_id": plan.import_id,
        "document_digest": report.get("document_digest").cloned().unwrap_or(Value::Null),
        "history_carried": carried,
    });
    store.save_raw(
        &migration_name(&plan.import_id, COMPLETE_MARKER),
        &serde_json::to_vec_pretty(&complete).unwrap_or_default(),
    )?;

    // 7. Final proof, on the way out.
    snapshot.verify_unchanged()?;

    Ok(ImportOutcome {
        import_id: plan.import_id,
        document_written,
        v2_edits_preserved,
        resumed,
        report,
    })
}

fn document_spec() -> ImportResult<DocumentSpec> {
    let schema = Schema::current_only(plan::DOCUMENT_SCHEMA).map_err(|error| {
        ImportError::InvalidRequest {
            detail: format!("document schema is not valid: {error}"),
        }
    })?;
    DocumentSpec::new(CONFIG_DOCUMENT, schema).map_err(ImportError::from)
}

fn report_spec(import_id: &str) -> ImportResult<DocumentSpec> {
    let schema =
        Schema::current_only(plan::REPORT_SCHEMA).map_err(|error| ImportError::InvalidRequest {
            detail: format!("report schema is not valid: {error}"),
        })?;
    DocumentSpec::new(format!("migration/{import_id}/report.json"), schema)
        .map_err(ImportError::from)
}

fn migration_name(import_id: &str, file: &str) -> String {
    format!("migration/{import_id}/{file}")
}

/// Copy V1 records into the V2 history journal as legacy/unknown.
///
/// The store refuses new records unless history is enabled with provenance, so
/// the importer enables it with the owner's consent for this one write and then
/// restores the previous disabled state: carried history is retained and
/// visible, but carrying it does not opt the profile into recording new
/// history. Imported records can never become undo authority.
fn carry_history(destination: &Path, plan: &ImportPlan) -> ImportResult<usize> {
    if plan.history_records.is_empty() {
        return Ok(0);
    }
    let mut journal = History::with_document(destination, HISTORY_DOCUMENT)?;
    journal.load()?;
    let was_enabled = journal.is_enabled();
    if !was_enabled {
        journal.enable(StoreConsent::owner_granted())?;
    }
    let mut carried = 0;
    for record in &plan.history_records {
        if journal.record_imported(crate::history::to_entry(record))? {
            carried += 1;
        }
    }
    if !was_enabled {
        journal.disable()?;
    }
    Ok(carried)
}

/// What the destination already holds.
struct DestinationState {
    /// A completion marker for this exact import exists.
    complete: bool,
    /// A pending marker for this exact import exists.
    pending: bool,
    /// The stored report from the previous run, when there was one.
    prior_report: Option<Value>,
    /// The stored configuration document differs from the one this import wrote.
    v2_edits: bool,
}

/// Prove the destination is a fresh V2 profile or this same import, and read
/// what it already holds.
fn inspect_destination(destination: &Path, import_id: &str) -> ImportResult<DestinationState> {
    if !destination.exists() {
        return Ok(DestinationState {
            complete: false,
            pending: false,
            prior_report: None,
            v2_edits: false,
        });
    }
    if !destination.is_dir() {
        return Err(ImportError::DestinationNotDirectory {
            path: destination.to_path_buf(),
        });
    }
    assert_only_v2_artefacts(destination)?;
    assert_no_other_import(destination, import_id)?;

    let store = Store::new(destination);
    let prior_report = match store.load(&report_spec(import_id)?) {
        Ok(loaded) => Some(loaded.body),
        Err(StoreError::Missing { .. }) | Err(StoreError::MissingDirectory { .. }) => None,
        Err(error) => return Err(ImportError::Store(error)),
    };
    let complete = store
        .load_raw(&migration_name(import_id, COMPLETE_MARKER))
        .is_ok();
    let pending = store
        .load_raw(&migration_name(import_id, PENDING_MARKER))
        .is_ok();

    let current_document = match store.load(&document_spec()?) {
        Ok(loaded) => Some(loaded.body),
        Err(StoreError::Missing { .. }) | Err(StoreError::MissingDirectory { .. }) => None,
        Err(error) => return Err(ImportError::Store(error)),
    };
    let v2_edits = match (&prior_report, &current_document) {
        (Some(report), Some(document)) => {
            let recorded = report
                .get("document_digest")
                .and_then(Value::as_str)
                .unwrap_or_default();
            !recorded.is_empty() && recorded != plan::digest_value(document)
        }
        _ => false,
    };

    Ok(DestinationState {
        complete,
        pending,
        prior_report,
        v2_edits,
    })
}

/// Refuse a destination that holds anything this crate did not write.
///
/// This is what stops an import from writing into a V1 profile directory or an
/// unrelated folder: both contain files that are not V2 store artefacts.
fn assert_only_v2_artefacts(destination: &Path) -> ImportResult<()> {
    let entries = fs::read_dir(destination).map_err(|error| ImportError::SourceUnreadable {
        path: destination.to_path_buf(),
        detail: error.to_string(),
    })?;
    for entry in entries {
        let entry = entry.map_err(|error| ImportError::SourceUnreadable {
            path: destination.to_path_buf(),
            detail: error.to_string(),
        })?;
        let name = entry.file_name().to_string_lossy().to_string();
        if is_v2_artefact(&name) {
            continue;
        }
        return Err(ImportError::DestinationNotFresh {
            path: destination.to_path_buf(),
            detail: format!(
                "{name} is not a V2 profile artefact; choose an empty or new directory"
            ),
        });
    }
    Ok(())
}

/// True for the files and directories a V2 profile legitimately contains.
fn is_v2_artefact(name: &str) -> bool {
    matches!(
        name,
        CONFIG_DOCUMENT
            | "config.v2.previous.json"
            | "config.v2.next.json"
            | "config.previous.json"
            | "config.next.json"
            | HISTORY_DOCUMENT
            | "history.v2.previous.jsonl"
            | "history.v2.next.jsonl"
            | "migration"
            | "logs"
    ) || name.starts_with("config.rejected-")
        || name.starts_with("config.v2.rejected-")
}

/// Refuse to mix two different source profiles in one destination.
fn assert_no_other_import(destination: &Path, import_id: &str) -> ImportResult<()> {
    let migrations = destination.join("migration");
    if !migrations.is_dir() {
        return Ok(());
    }
    let entries = fs::read_dir(&migrations).map_err(|error| ImportError::SourceUnreadable {
        path: migrations.clone(),
        detail: error.to_string(),
    })?;
    for entry in entries {
        let entry = entry.map_err(|error| ImportError::SourceUnreadable {
            path: migrations.clone(),
            detail: error.to_string(),
        })?;
        let name = entry.file_name().to_string_lossy().to_string();
        if name != import_id {
            return Err(ImportError::DestinationNotFresh {
                path: destination.to_path_buf(),
                detail: format!(
                    "this profile already holds import {name}; a destination holds one source profile"
                ),
            });
        }
    }
    Ok(())
}

/// Resolve a destination path to absolute form.
fn absolute(path: &Path) -> ImportResult<PathBuf> {
    std::path::absolute(path).map_err(|error| ImportError::InvalidRequest {
        detail: format!("cannot resolve {}: {error}", path.display()),
    })
}
