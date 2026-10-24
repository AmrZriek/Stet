//! Versioned document identity, decoding and schema-walk plumbing.
//!
//! Every stored document names its schema version in the [`VERSION_FIELD`]
//! member of its top-level JSON object. A document whose version is newer than
//! the specification is refused before its body is exposed, and a document from
//! an older version is upgraded by an explicit, ordered walk of single-step
//! migrations.

use std::fmt;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::error::StoreError;

/// The member every stored document uses to name its schema version.
pub const VERSION_FIELD: &str = "schema";

/// Where a loaded body came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocumentSource {
    /// The current document.
    Current,
    /// The last readable backup, used because the current document is corrupt.
    Previous,
}

/// Category of a non-fatal condition worth showing to the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WarningKind {
    /// An older document was upgraded to the current schema in memory.
    Migrated,
    /// The current document was corrupt; the backup supplied the body.
    RecoveredPrevious,
}

/// A surfaced, non-fatal storage condition.
#[derive(Clone, Debug)]
pub struct StoreWarning {
    /// Which condition occurred.
    pub kind: WarningKind,
    /// Human-readable detail for the host to present.
    pub detail: String,
    /// Where unreadable bytes were retained, when that applies.
    pub quarantine: Option<PathBuf>,
}

/// A decoded document, ready for the host to use.
#[derive(Clone, Debug)]
pub struct LoadedDocument {
    /// The document body, always carrying the current schema version.
    pub body: Value,
    /// The schema version the body now conforms to.
    pub schema: u32,
    /// Whether the body came from the current file or its backup.
    pub source: DocumentSource,
    /// The version the file was stored as, when an upgrade ran.
    pub migrated_from: Option<u32>,
    /// A condition the host should surface to the user.
    pub warning: Option<StoreWarning>,
    /// Where unreadable bytes were retained, when the current file was corrupt.
    pub quarantine: Option<PathBuf>,
}

/// What a completed save did.
#[derive(Clone, Debug)]
pub struct SaveReport {
    /// The document that now holds the new bytes.
    pub path: PathBuf,
    /// The staging sibling that was replaced onto the document.
    pub staging: PathBuf,
    /// Bytes written.
    pub bytes: u64,
    /// The backup of the previous readable document, when one was kept.
    pub previous: Option<PathBuf>,
    /// Where an unreadable current document was retained, when one was found.
    pub quarantined: Option<PathBuf>,
}

/// A single `from -> to` schema step. Steps move exactly one version.
#[derive(Clone)]
pub struct MigrationStep {
    /// Schema version this step reads.
    pub from: u32,
    /// Schema version this step produces; must be `from + 1`.
    pub to: u32,
    /// The rewrite. It must not fail for data the schema itself produced.
    pub apply: fn(&mut Map<String, Value>) -> Result<(), String>,
}

impl fmt::Debug for MigrationStep {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("MigrationStep")
            .field("from", &self.from)
            .field("to", &self.to)
            .finish_non_exhaustive()
    }
}

/// Why a schema cannot be constructed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SchemaError {
    /// Schema versions start at 1.
    ZeroCurrent,
    /// The first step must read the first older version.
    StepDoesNotStartAtOne { found: u32 },
    /// Steps must be supplied in order and continue from the previous one.
    StepOutOfOrder { expected: u32, found: u32 },
    /// A step must move exactly one version.
    StepSkipsVersion { from: u32, to: u32 },
    /// The last step must produce the current version.
    StepEndsBeforeCurrent { to: u32, current: u32 },
}

impl fmt::Display for SchemaError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SchemaError::ZeroCurrent => {
                write!(formatter, "schema current version must be at least 1")
            }
            SchemaError::StepDoesNotStartAtOne { found } => {
                write!(
                    formatter,
                    "first migration step must read schema 1, not {found}"
                )
            }
            SchemaError::StepOutOfOrder { expected, found } => {
                write!(
                    formatter,
                    "expected a migration reading schema {expected}, found {found}"
                )
            }
            SchemaError::StepSkipsVersion { from, to } => {
                write!(
                    formatter,
                    "migration must move one version, got {from} -> {to}"
                )
            }
            SchemaError::StepEndsBeforeCurrent { to, current } => {
                write!(
                    formatter,
                    "migrations end at schema {to} but current is {current}"
                )
            }
        }
    }
}

impl std::error::Error for SchemaError {}

/// The current version of a document plus the ordered steps that reach it.
#[derive(Clone, Debug)]
pub struct Schema {
    current: u32,
    steps: Vec<MigrationStep>,
}

impl Schema {
    /// A document that has never changed shape.
    pub fn current_only(current: u32) -> Result<Schema, SchemaError> {
        Schema::with_steps(current, Vec::new())
    }

    /// A document at `current` with an explicit `older -> newer` walk.
    ///
    /// Steps must be contiguous: the first reads schema 1, each subsequent step
    /// reads the previous step's output, and the last produces `current`.
    ///
    /// An empty walk is allowed for a document that first shipped at `current`;
    /// such a document refuses an older file with a typed
    /// [`StoreError::Migration`] rather than guessing a rewrite.
    pub fn with_steps(current: u32, steps: Vec<MigrationStep>) -> Result<Schema, SchemaError> {
        if current == 0 {
            return Err(SchemaError::ZeroCurrent);
        }
        if steps.is_empty() {
            return Ok(Schema { current, steps });
        }
        let mut expected = 1_u32;
        for step in &steps {
            if step.from != expected {
                return Err(if expected == 1 {
                    SchemaError::StepDoesNotStartAtOne { found: step.from }
                } else {
                    SchemaError::StepOutOfOrder {
                        expected,
                        found: step.from,
                    }
                });
            }
            if step.to != step.from.saturating_add(1) {
                return Err(SchemaError::StepSkipsVersion {
                    from: step.from,
                    to: step.to,
                });
            }
            expected = step.to;
        }
        if expected != current {
            return Err(SchemaError::StepEndsBeforeCurrent {
                to: expected,
                current,
            });
        }
        Ok(Schema { current, steps })
    }

    /// The version this schema stores.
    pub fn current(&self) -> u32 {
        self.current
    }

    /// How many single-version steps exist.
    pub fn step_count(&self) -> usize {
        self.steps.len()
    }

    /// Walk `body` from `from` to the current version.
    ///
    /// Returns the resulting version. A missing step or a failing step is a
    /// [`StoreError::Migration`] at the call site; the body is never partially
    /// accepted because the caller discards it on error.
    pub(crate) fn upgrade(
        &self,
        body: &mut Map<String, Value>,
        mut from: u32,
    ) -> Result<u32, String> {
        while from < self.current {
            let step = self
                .steps
                .iter()
                .find(|step| step.from == from)
                .ok_or_else(|| format!("no migration step reads schema {from}"))?;
            (step.apply)(body)?;
            from = step.to;
            body.insert(VERSION_FIELD.to_owned(), Value::from(from));
        }
        Ok(from)
    }
}

/// A named document and the schema it is stored under.
#[derive(Clone, Debug)]
pub struct DocumentSpec {
    name: String,
    schema: Schema,
}

impl DocumentSpec {
    /// Define a document inside a store root.
    ///
    /// `name` is relative to the store root and may contain subdirectories.
    /// Absolute paths, drive prefixes, `..` components and NULs are rejected so
    /// a specification can never address a file outside its store.
    pub fn new(name: impl Into<String>, schema: Schema) -> Result<DocumentSpec, StoreError> {
        let name = name.into();
        validate_relative_name(&name)?;
        Ok(DocumentSpec { name, schema })
    }

    /// The root-relative document name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The current schema of this document.
    pub fn schema(&self) -> &Schema {
        &self.schema
    }

    /// The version this document stores.
    pub fn current(&self) -> u32 {
        self.schema.current
    }

    /// The current document path inside `root`.
    pub(crate) fn current_path(&self, root: &Path) -> PathBuf {
        root.join(&self.name)
    }

    /// The staging sibling used for the next write.
    pub(crate) fn staging_path(&self, root: &Path) -> PathBuf {
        root.join(derived_name(&self.name, "next"))
    }

    /// The backup of the last readable document.
    pub(crate) fn previous_path(&self, root: &Path) -> PathBuf {
        root.join(derived_name(&self.name, "previous"))
    }

    /// A quarantine name for unreadable bytes.
    pub(crate) fn quarantine_path(&self, root: &Path, stamp: u128) -> PathBuf {
        root.join(derived_name(&self.name, &format!("rejected-{stamp}")))
    }
}

/// Why a document could not be decoded.
pub(crate) enum DecodeError {
    /// The bytes are not a document of the expected shape.
    Invalid(String),
    /// The document names a schema newer than the specification.
    Future { found: u32, supported: u32 },
}

/// Decode a document body and read its declared version.
pub(crate) fn decode(
    bytes: &[u8],
    supported: u32,
) -> Result<(u32, Map<String, Value>), DecodeError> {
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|error| DecodeError::Invalid(format!("document is not valid JSON: {error}")))?;
    let body = match value {
        Value::Object(body) => body,
        _ => {
            return Err(DecodeError::Invalid(
                "document body is not a JSON object".to_owned(),
            ));
        }
    };
    let version = match body.get(VERSION_FIELD) {
        Some(Value::Number(number)) => number.as_u64().ok_or_else(|| {
            DecodeError::Invalid(format!(
                "schema version {:?} is not a positive integer",
                Value::Number(number.clone())
            ))
        })?,
        Some(other) => {
            return Err(DecodeError::Invalid(format!(
                "schema version {other} is not an integer"
            )));
        }
        None => {
            return Err(DecodeError::Invalid(format!(
                "document omits the {VERSION_FIELD} member"
            )));
        }
    };
    if version == 0 {
        return Err(DecodeError::Invalid(
            "schema 0 is not a stored version".to_owned(),
        ));
    }
    if version > u64::from(supported) {
        return Err(DecodeError::Future {
            found: u32::try_from(version).unwrap_or(u32::MAX),
            supported,
        });
    }
    Ok((version as u32, body))
}

/// Reject traversal and Windows path aliases before any store mutation.
pub(crate) fn validate_relative_name(name: &str) -> Result<(), StoreError> {
    let path = Path::new(name);
    let invalid = |detail: &str| {
        Err(StoreError::InvalidPath {
            path: PathBuf::from(name),
            detail: detail.to_owned(),
        })
    };
    if name.is_empty() {
        return invalid("document name is empty");
    }
    if path.is_absolute() {
        return invalid("document name must be relative to the store root");
    }
    // Components normalizes interior '.' and repeated separators. Check the
    // original spelling so an alias cannot target another document or stream.
    for part in name.split(['/', '\\']) {
        if let Err(detail) = validate_windows_component(part) {
            return invalid(detail);
        }
    }
    for component in path.components() {
        match component {
            std::path::Component::Normal(_) => {}
            _ => {
                return invalid(
                    "document name must not contain '.', '..', a root or a drive prefix",
                );
            }
        }
    }
    Ok(())
}

/// Shared by document names and artifact directory/file components.
pub(crate) fn validate_windows_component(name: &str) -> Result<(), &'static str> {
    if name.is_empty() || matches!(name, "." | "..") {
        return Err("path component is empty or a relative alias");
    }
    if name.ends_with('.') || name.ends_with(' ') {
        return Err("path component ends with a period or space, which Windows normalizes");
    }
    if name.chars().any(|character| {
        character < ' '
            || matches!(
                character,
                '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'
            )
    }) {
        return Err("path component contains an alternate-data-stream or reserved character");
    }
    let stem = name
        .split('.')
        .next()
        .unwrap_or(name)
        .trim_end_matches(' ')
        .to_ascii_uppercase();
    let numbered_device = |prefix: &str| {
        stem.strip_prefix(prefix).is_some_and(|number| {
            matches!(
                number,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
    };
    if matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" | "CLOCK$"
    ) || numbered_device("COM")
        || numbered_device("LPT")
    {
        return Err("path component is a Windows reserved device name");
    }
    if name.encode_utf16().count() > 255 {
        return Err("path component exceeds the Windows 255-unit limit");
    }
    Ok(())
}

/// `games/settings.json` + `next` becomes `games/settings.next.json`.
fn derived_name(name: &str, marker: &str) -> String {
    let path = Path::new(name);
    let file = path
        .file_name()
        .map(|file| file.to_string_lossy().into_owned())
        .unwrap_or_else(|| name.to_owned());
    let (stem, extension) = match file.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() && !extension.is_empty() => {
            (stem.to_owned(), Some(extension.to_owned()))
        }
        _ => (file.clone(), None),
    };
    let derived = match extension {
        Some(extension) => format!("{stem}.{marker}.{extension}"),
        None => format!("{stem}.{marker}"),
    };
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => {
            parent.join(derived).to_string_lossy().into_owned()
        }
        _ => derived,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(from: u32) -> MigrationStep {
        MigrationStep {
            from,
            to: from + 1,
            apply: |_| Ok(()),
        }
    }

    #[test]
    fn schema_requires_a_contiguous_walk_to_current() {
        assert_eq!(
            Schema::current_only(0).unwrap_err(),
            SchemaError::ZeroCurrent
        );
        assert!(Schema::current_only(1).is_ok());
        assert_eq!(
            Schema::with_steps(2, vec![step(2)]).unwrap_err(),
            SchemaError::StepDoesNotStartAtOne { found: 2 }
        );
        assert_eq!(
            Schema::with_steps(3, vec![step(1), step(3)]).unwrap_err(),
            SchemaError::StepOutOfOrder {
                expected: 2,
                found: 3
            }
        );
        assert_eq!(
            Schema::with_steps(
                3,
                vec![MigrationStep {
                    from: 1,
                    to: 3,
                    apply: |_| Ok(())
                }]
            )
            .unwrap_err(),
            SchemaError::StepSkipsVersion { from: 1, to: 3 }
        );
        assert_eq!(
            Schema::with_steps(3, vec![step(1)]).unwrap_err(),
            SchemaError::StepEndsBeforeCurrent { to: 2, current: 3 }
        );
        let schema = Schema::with_steps(3, vec![step(1), step(2)]).unwrap();
        assert_eq!(schema.current(), 3);
        assert_eq!(schema.step_count(), 2);
    }

    #[test]
    fn upgrade_walks_every_step_once_and_stamps_the_version() {
        let schema = Schema::with_steps(
            3,
            vec![
                MigrationStep {
                    from: 1,
                    to: 2,
                    apply: |body| {
                        body.insert("two".to_owned(), Value::Bool(true));
                        Ok(())
                    },
                },
                MigrationStep {
                    from: 2,
                    to: 3,
                    apply: |body| {
                        body.insert("three".to_owned(), Value::Bool(true));
                        Ok(())
                    },
                },
            ],
        )
        .unwrap();
        let mut body = Map::new();
        body.insert(VERSION_FIELD.to_owned(), Value::from(1));
        assert_eq!(schema.upgrade(&mut body, 1).unwrap(), 3);
        assert_eq!(body.get(VERSION_FIELD), Some(&Value::from(3)));
        assert_eq!(body.get("two"), Some(&Value::Bool(true)));
        assert_eq!(body.get("three"), Some(&Value::Bool(true)));
        assert_eq!(schema.upgrade(&mut body, 3).unwrap(), 3);
        assert_eq!(schema.step_count(), 2);
    }

    #[test]
    fn upgrade_reports_a_missing_step_and_a_failing_step() {
        let schema = Schema::current_only(3).unwrap();
        let mut body = Map::new();
        assert!(
            schema
                .upgrade(&mut body, 1)
                .unwrap_err()
                .contains("schema 1")
        );

        let schema = Schema::with_steps(
            2,
            vec![MigrationStep {
                from: 1,
                to: 2,
                apply: |_| Err("data cannot be mapped".to_owned()),
            }],
        )
        .unwrap();
        assert_eq!(
            schema.upgrade(&mut body, 1).unwrap_err(),
            "data cannot be mapped"
        );
    }

    #[test]
    fn document_names_stay_inside_the_store() {
        let schema = Schema::current_only(1).unwrap();
        assert!(DocumentSpec::new("settings.json", schema.clone()).is_ok());
        assert!(DocumentSpec::new("migration/abc/report.json", schema.clone()).is_ok());
        assert!(DocumentSpec::new("", schema.clone()).is_err());
        assert!(DocumentSpec::new("../escape.json", schema.clone()).is_err());
        assert!(DocumentSpec::new("a/../../escape.json", schema.clone()).is_err());
        assert!(DocumentSpec::new("/absolute.json", schema.clone()).is_err());
        assert!(DocumentSpec::new("C:/absolute.json", schema.clone()).is_err());
        assert!(DocumentSpec::new("./relative.json", schema.clone()).is_err());
        assert!(DocumentSpec::new("nul\u{0}.json", schema).is_err());
    }

    #[test]
    fn derived_names_keep_the_directory_and_the_extension() {
        assert_eq!(
            Path::new(&derived_name("settings.json", "next")),
            Path::new("settings.next.json")
        );
        assert_eq!(
            Path::new(&derived_name("migration/abc/report.json", "previous")),
            Path::new("migration")
                .join("abc")
                .join("report.previous.json")
        );
        assert_eq!(
            Path::new(&derived_name("config", "next")),
            Path::new("config.next")
        );
        assert_eq!(
            Path::new(&derived_name(".hidden", "next")),
            Path::new(".hidden.next")
        );
    }

    #[test]
    fn decode_refuses_future_missing_and_non_object_documents() {
        assert!(matches!(
            decode(br#"{"schema":9}"#, 3),
            Err(DecodeError::Future {
                found: 9,
                supported: 3
            })
        ));
        assert!(matches!(decode(br#"{"schema":3}"#, 3), Ok((3, _))));
        assert!(matches!(decode(b"{}", 3), Err(DecodeError::Invalid(_))));
        assert!(matches!(decode(b"[]", 3), Err(DecodeError::Invalid(_))));
        assert!(matches!(
            decode(br#"{"schema":"3"}"#, 3),
            Err(DecodeError::Invalid(_))
        ));
        assert!(matches!(
            decode(br#"{"schema":0}"#, 3),
            Err(DecodeError::Invalid(_))
        ));
        assert!(matches!(
            decode(br#"{"schema":-1}"#, 3),
            Err(DecodeError::Invalid(_))
        ));
    }
}
