//! Read-only V1 profile importer for Stet V2.
//!
//! The importer reads one V1 profile that the caller names explicitly, maps it
//! into a V2 configuration document, and writes that document into a separate
//! V2 destination through the versioned store. It never writes to the V1 tree,
//! never copies model weights and never imports history text unless the owner
//! consented to that separate scope.
//!
//! Three promises shape the API:
//!
//! 1. **Selection is explicit.** [`SourceProfile::select`] takes a path. Nothing
//!    is discovered from the environment, no parent directory is searched, and a
//!    caller that names nothing imports nothing.
//! 2. **Preview is free.** [`preview`] returns the full plan and report without
//!    writing a byte.
//! 3. **The commit point is the configuration document.** An interrupted import
//!    leaves the destination's configuration unchanged and a re-run completes
//!    the work from the pending marker; a later re-import never overwrites edits
//!    the owner made in V2 unless replacement is explicitly requested.
//!
//! What is preserved: custom prompts, strengths (correction modes), templates,
//! My Style rows, grammar and json_schema, protected terms, sampling precedence,
//! distinct chat overrides, model references as paths. What is preserved but
//! never executed: unknown keys, invalid values, drifted thresholds and legacy
//! keys with no V2 meaning. Built-ins are identified by body digest, never by
//! display name.

mod destination;
mod error;
mod history;
mod plan;
mod source;

pub mod v1;

pub use destination::{
    COMPLETE_MARKER, CONFIG_DOCUMENT, Consent, ConsentScope, HISTORY_DOCUMENT, HistoryChoice,
    ImportMode, ImportOutcome, ImportRequest, PENDING_MARKER, SOURCE_ARCHIVE,
    SOURCE_HISTORY_ARCHIVE, import, preview, preview_with,
};
pub use error::{ImportError, ImportResult};
pub use history::{HistorySurvey, ParsedRecord};
pub use plan::{Counts, ImportPlan, KeyDisposition, MAPPER_VERSION, Status};
pub use source::{
    SUPPORTED_V1_SCHEMA, SourceFile, SourceProfile, SourceSnapshot, V1_CONFIG_FILE, V1_HISTORY_FILE,
};
