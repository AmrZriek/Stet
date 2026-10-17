//! Versioned local storage for Stet V2 product data.
//!
//! This crate owns durable, host-local state: settings, profiles, history and
//! diagnostics records. It holds no UI, no window or process handles and no
//! network access. Writes are atomic and recoverable; an unreadable, corrupt or
//! future-schema file is quarantined and reported rather than silently replaced.
//!
//! Boundaries:
//! - [`settings`] owns the isolated V2 settings document.
//! - [`history`] owns opt-in correction history and its retention policy.
//! - [`diagnostics`] owns the bounded diagnostic record files.
//!
//! Callers that need to present a failure surface read the returned [`StoreError`]
//! instead of assuming the previous value survived.
