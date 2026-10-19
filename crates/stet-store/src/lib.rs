//! Versioned local storage for Stet V2 product data.
//!
//! This crate owns durable, host-local state: settings, profiles, history and
//! diagnostics records. It holds no UI, no window or process handles and no
//! network access. Writes are atomic and recoverable; an unreadable, corrupt or
//! future-schema file is quarantined and reported rather than silently replaced.
//!
//! Boundaries:
//! - [`DocumentSpec`] names one stored document and its schema walk.
//! - [`Schema`] carries the current version and the ordered single-version
//!   migrations that reach it.
//! - [`Store`] is the directory: stage, flush, atomic replace, backup,
//!   quarantine and the typed failure surface.
//! - [`WritePolicy`] holds the byte limit and the deterministic full-volume
//!   simulation used by the failure-surface tests.
//!
//! Callers that need to present a failure surface read the returned
//! [`StoreError`] instead of assuming the previous value survived.
//!
//! - [`history`] owns the opt-in correction journal and its retention policy.
//! - [`diagnostics`] owns content-free routine records plus the explicit
//!   per-session content diagnostics with their bounded rotation and redacted
//!   preview/export.

mod atomic;
mod document;
mod error;
mod store;

pub mod artifacts;
pub mod diagnostics;
pub mod history;
pub mod publication;

pub use atomic::{DEFAULT_MAX_DOCUMENT_BYTES, WritePolicy};
pub use document::{
    DocumentSource, DocumentSpec, LoadedDocument, MigrationStep, SaveReport, Schema, SchemaError,
    StoreWarning, VERSION_FIELD, WarningKind,
};
pub use error::{IoOperation, StoreError};
pub use publication::{HeldDirectory, PublicationError};
pub use store::{PreparedRawWrite, Store};
