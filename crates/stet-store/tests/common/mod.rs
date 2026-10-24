#![allow(dead_code)] // each integration test binary uses a different subset

//! Shared fixtures for the store integration tests.
//!
//! Every case gets its own root under the platform temporary directory, keyed
//! by process id and a nanosecond stamp, so parallel test binaries never share a
//! directory. Nothing here reads or writes a real user profile, and the roots
//! are deliberately left in place rather than deleted.

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

/// A unique, not-yet-created directory for one test case.
pub fn temp_root(label: &str) -> PathBuf {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!(
        "stet-v2-store-{label}-{}-{stamp}",
        std::process::id()
    ))
}

/// A one-field document body for round-trip assertions.
pub fn body(value: &str) -> Value {
    json!({ "value": value })
}
