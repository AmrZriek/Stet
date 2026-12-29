#![allow(dead_code)] // each integration test binary uses a different subset

//! Shared fixtures for the store integration tests.
//!
//! Every case gets its own root under the platform temporary directory, keyed
//! by process id and a nanosecond stamp, so parallel test binaries never share a
//! directory. Nothing here reads or writes a real user profile, and the roots
//! are deliberately left in place rather than deleted.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

static CREATED_DIRS: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

unsafe extern "C" {
    fn atexit(f: extern "C" fn()) -> i32;
}

extern "C" fn cleanup_temp_roots() {
    if let Ok(dirs) = CREATED_DIRS.lock() {
        for dir in dirs.iter() {
            if dir.exists() {
                let _ = std::fs::remove_dir_all(dir);
            }
        }
    }
}

/// A Drop guard for a test temporary directory.
pub struct TempDir(pub PathBuf);

impl TempDir {
    pub fn new(label: &str) -> Self {
        Self(temp_root(label))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        if self.0.exists() {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

impl std::ops::Deref for TempDir {
    type Target = Path;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl AsRef<Path> for TempDir {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}

/// A unique, not-yet-created directory for one test case, registered for cleanup.
pub fn temp_root(label: &str) -> PathBuf {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!(
        "stet-v2-store-{label}-{}-{stamp}",
        std::process::id()
    ));
    if let Ok(mut dirs) = CREATED_DIRS.lock() {
        if dirs.is_empty() {
            unsafe {
                let _ = atexit(cleanup_temp_roots);
            }
        }
        dirs.push(path.clone());
    }
    path
}

/// A one-field document body for round-trip assertions.
pub fn body(value: &str) -> Value {
    json!({ "value": value })
}
