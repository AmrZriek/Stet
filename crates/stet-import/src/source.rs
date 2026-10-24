//! Explicit source-profile selection and a read-only snapshot of it.
//!
//! There is no discovery here on purpose: the caller names one V1 profile root
//! and this module reads exactly two candidate files from it. Nothing is walked,
//! globbed or inferred, and no file is ever opened for writing.

use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use serde_json::Value;

use crate::error::{ImportError, ImportResult};
use crate::v1;

/// The V1 config file name inside a profile root.
pub const V1_CONFIG_FILE: &str = "config.json";
/// The V1 history file name inside a profile root.
pub const V1_HISTORY_FILE: &str = "history.jsonl";
/// The newest V1 config schema this importer understands.
///
/// V1 carries no schema field at all; a profile that names a version above this
/// is treated as future data and refused rather than guessed.
pub const SUPPORTED_V1_SCHEMA: u64 = 1;

/// One file read from the source profile.
#[derive(Clone, Debug)]
pub struct SourceFile {
    /// Absolute path that was read.
    pub path: PathBuf,
    /// Bytes exactly as they are on disk.
    pub bytes: Vec<u8>,
    /// Lowercase hex SHA-256 of `bytes`.
    pub sha256: String,
}

impl SourceFile {
    /// Byte length of the file.
    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    /// True when the file is empty.
    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }
}

/// A snapshot of the files an import reads, taken once before any write.
#[derive(Clone, Debug)]
pub struct SourceSnapshot {
    /// The selected profile root.
    pub profile_root: PathBuf,
    /// The config file.
    pub config: SourceFile,
    /// The history file, when one exists.
    pub history: Option<SourceFile>,
}

/// An explicitly selected V1 profile.
#[derive(Clone, Debug)]
pub struct SourceProfile {
    root: PathBuf,
}

impl SourceProfile {
    /// Select one V1 profile root explicitly.
    ///
    /// The root must be a directory that contains `config.json`. No parent
    /// directory, environment variable or installation path is searched; a
    /// caller that has not named a profile gets no profile.
    pub fn select(root: impl Into<PathBuf>) -> ImportResult<SourceProfile> {
        let root = root.into();
        if !root.exists() {
            return Err(ImportError::SourceMissing { path: root });
        }
        let metadata = fs::metadata(&root).map_err(|error| ImportError::SourceUnreadable {
            path: root.clone(),
            detail: error.to_string(),
        })?;
        if !metadata.is_dir() {
            return Err(ImportError::SourceNotAProfile {
                path: root,
                detail: "the selected path is not a directory".to_owned(),
            });
        }
        let config = root.join(V1_CONFIG_FILE);
        if !config.is_file() {
            return Err(ImportError::SourceNotAProfile {
                path: root,
                detail: format!("no {V1_CONFIG_FILE} in the selected directory"),
            });
        }
        Ok(SourceProfile {
            root: fs::canonicalize(absolute(&root)?).map_err(|error| {
                ImportError::SourceUnreadable {
                    path: root,
                    detail: error.to_string(),
                }
            })?,
        })
    }

    /// The selected profile root.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The config file this profile would read.
    pub fn config_path(&self) -> PathBuf {
        self.root.join(V1_CONFIG_FILE)
    }

    /// The history file this profile would read, when it exists.
    pub fn history_path(&self) -> Option<PathBuf> {
        let candidate = self.root.join(V1_HISTORY_FILE);
        candidate.is_file().then_some(candidate)
    }

    /// Read the profile once and classify it.
    pub fn snapshot(&self) -> ImportResult<SourceSnapshot> {
        let config = read_file(&self.config_path())?;
        let history = match self.history_path() {
            Some(path) => Some(read_file(&path)?),
            None => None,
        };
        let snapshot = SourceSnapshot {
            profile_root: self.root.clone(),
            config,
            history,
        };
        classify(&snapshot)?;
        Ok(snapshot)
    }
}

/// Read one file without ever creating or opening it for writing.
fn read_file(path: &Path) -> ImportResult<SourceFile> {
    let unreadable = |error: std::io::Error| ImportError::SourceUnreadable {
        path: path.to_path_buf(),
        detail: error.to_string(),
    };
    // Every source file must later fit a verbatim store archive. Enforce that
    // existing limit before allocating or parsing the owner's selected file,
    // including a file that grows while it is being read.
    let limit = stet_v2_store::DEFAULT_MAX_DOCUMENT_BYTES;
    let file = fs::File::open(path).map_err(unreadable)?;
    if file.metadata().map_err(unreadable)?.len() > limit {
        return Err(ImportError::SourceUnreadable {
            path: path.to_path_buf(),
            detail: format!("source file exceeds the {limit}-byte limit for its verbatim archive"),
        });
    }
    let mut bytes = Vec::new();
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(unreadable)?;
    if bytes.len() as u64 > limit {
        return Err(ImportError::SourceUnreadable {
            path: path.to_path_buf(),
            detail: format!(
                "source file grew above the {limit}-byte limit for its verbatim archive"
            ),
        });
    }
    Ok(SourceFile {
        path: path.to_path_buf(),
        sha256: v1::sha256_hex(&bytes),
        bytes,
    })
}

/// Resolve a path to absolute form and refuse parent-directory traversal.
fn absolute(path: &Path) -> ImportResult<PathBuf> {
    let resolved = std::path::absolute(path).map_err(|error| ImportError::InvalidRequest {
        detail: format!("cannot resolve {}: {error}", path.display()),
    })?;
    for component in resolved.components() {
        if matches!(component, Component::ParentDir) {
            return Err(ImportError::InvalidRequest {
                detail: format!("{} contains a parent-directory component", path.display()),
            });
        }
    }
    Ok(resolved)
}

/// Refuse corrupt, truncated and future-schema configs before anything is mapped.
///
/// A parse failure caused by reaching the end of the input is reported as
/// truncated rather than corrupt, because those are different causes and the
/// owner diagnosis differs.
fn classify(snapshot: &SourceSnapshot) -> ImportResult<()> {
    let path = &snapshot.config.path;
    let value: Value = match serde_json::from_slice(&snapshot.config.bytes) {
        Ok(value) => value,
        Err(error) => {
            let detail = error.to_string();
            return Err(match error.classify() {
                serde_json::error::Category::Eof => ImportError::SourceTruncated {
                    path: path.clone(),
                    detail,
                },
                _ => ImportError::SourceCorrupt {
                    path: path.clone(),
                    detail,
                },
            });
        }
    };
    if !value.is_object() {
        return Err(ImportError::SourceCorrupt {
            path: path.clone(),
            detail: "the config is not a JSON object".to_owned(),
        });
    }
    if let Some((key, found)) = future_schema_marker(&value) {
        return Err(ImportError::SourceFutureSchema {
            path: path.clone(),
            detail: format!("{key} = {found}, supported is {SUPPORTED_V1_SCHEMA}"),
        });
    }
    Ok(())
}

/// Find a schema marker that claims a version above what this importer knows.
///
/// V1 writes no version field, so any `*schema_version` member is either
/// hand-written or written by a later product; both are future data to us.
fn future_schema_marker(value: &Value) -> Option<(String, u64)> {
    let object = value.as_object()?;
    for (key, entry) in object {
        let looks_like_version = key == "schema_version"
            || key == "config_schema_version"
            || key.ends_with("_schema_version");
        if !looks_like_version {
            continue;
        }
        if let Some(number) = entry.as_u64()
            && number > SUPPORTED_V1_SCHEMA
        {
            return Some((key.clone(), number));
        }
    }
    None
}

impl SourceSnapshot {
    /// Re-read the source and prove the bytes are still the ones that were mapped.
    pub fn verify_unchanged(&self) -> ImportResult<()> {
        verify_one(&self.config)?;
        if let Some(history) = &self.history {
            verify_one(history)?;
        }
        Ok(())
    }
}

fn verify_one(original: &SourceFile) -> ImportResult<()> {
    let current = read_file(&original.path)?;
    if current.sha256 != original.sha256 {
        return Err(ImportError::SourceChanged {
            path: original.path.clone(),
            before: original.sha256.clone(),
            after: current.sha256,
        });
    }
    Ok(())
}
