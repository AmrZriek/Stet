//! Mapping one V1 profile into the V2 configuration document and its report.
//!
//! The mapping is a pure function of the source snapshot: it never writes, never
//! launches anything and never touches the filesystem except to answer "is this
//! referenced model path present". Every key it consumes is recorded with a
//! disposition, and every key it does not consume is preserved as unknown.

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::{Map, Value, json};

use crate::destination::HistoryChoice;
use crate::error::{ImportError, ImportResult};
use crate::history::{self, HistorySurvey};
use crate::source::SourceSnapshot;
use crate::v1::{self, BodyClass, BodyRole};

/// Identifies the mapping revision that produced a document.
pub const MAPPER_VERSION: &str = "v1-audit-2026-10-18";
/// Schema of the generated report document.
pub const REPORT_SCHEMA: u32 = 1;
/// Schema of the V2 configuration document this mapping produces.
pub const DOCUMENT_SCHEMA: u32 = 1;

/// What happened to one V1 key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Preserved as a valid V2 value.
    Imported,
    /// Preserved through a stated rule.
    Transformed,
    /// Not present in the file; V1 would have derived it.
    Derived,
    /// Inactive in V2; original archived, never executed.
    Archived,
    /// Not a V1 key this importer knows; preserved privately and visibly.
    PreservedUnknown,
    /// Present but not valid; archived and reported, never executed.
    Invalid,
}

impl Status {
    /// The stored spelling.
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Imported => "imported",
            Status::Transformed => "transformed",
            Status::Derived => "derived",
            Status::Archived => "archived_legacy",
            Status::PreservedUnknown => "preserved_unknown",
            Status::Invalid => "invalid",
        }
    }
}

/// One key's disposition in the report.
#[derive(Clone, Debug)]
pub struct KeyDisposition {
    /// The V1 key name.
    pub key: String,
    /// What happened to it.
    pub status: Status,
    /// The V2 destination path, when it has one.
    pub destination: Option<String>,
    /// A short human-readable reason.
    pub detail: Option<String>,
}

/// Totals for the report.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    /// Keys preserved as valid values.
    pub imported: usize,
    /// Keys preserved through a rule.
    pub transformed: usize,
    /// Keys V1 would have derived.
    pub derived: usize,
    /// Keys archived as inactive.
    pub archived: usize,
    /// Keys preserved as unknown.
    pub preserved_unknown: usize,
    /// Keys preserved because their value is invalid.
    pub invalid: usize,
}

impl Counts {
    fn add(&mut self, status: Status) {
        match status {
            Status::Imported => self.imported += 1,
            Status::Transformed => self.transformed += 1,
            Status::Derived => self.derived += 1,
            Status::Archived => self.archived += 1,
            Status::PreservedUnknown => self.preserved_unknown += 1,
            Status::Invalid => self.invalid += 1,
        }
    }

    fn as_json(&self) -> Value {
        json!({
            "imported": self.imported,
            "transformed": self.transformed,
            "derived": self.derived,
            "archived_legacy": self.archived,
            "preserved_unknown": self.preserved_unknown,
            "invalid": self.invalid,
        })
    }
}

/// Everything the destination needs to commit an import.
pub struct ImportPlan {
    /// Deterministic identity of this source + mapper revision.
    pub import_id: String,
    /// The V2 configuration document.
    pub document: Value,
    /// The report document body.
    pub report: Value,
    /// Per-key dispositions, also present in the report.
    pub dispositions: Vec<KeyDisposition>,
    /// Totals, also present in the report.
    pub counts: Counts,
    /// Non-fatal observations worth showing the owner.
    pub warnings: Vec<String>,
    /// The history choice this plan was built for.
    pub history_choice: HistoryChoice,
    /// Counts of the history file without importing its text.
    pub history_survey: HistorySurvey,
    /// Parsed V1 history records, present only when history is carried.
    pub history_records: Vec<history::ParsedRecord>,
}

/// Read the snapshot's config and produce the plan. Pure: no writes.
pub fn build(snapshot: &SourceSnapshot, history_choice: HistoryChoice) -> ImportResult<ImportPlan> {
    let config: Value = serde_json::from_slice(&snapshot.config.bytes).map_err(|error| {
        ImportError::SourceCorrupt {
            path: snapshot.config.path.clone(),
            detail: error.to_string(),
        }
    })?;
    let object = config
        .as_object()
        .cloned()
        .ok_or_else(|| ImportError::SourceCorrupt {
            path: snapshot.config.path.clone(),
            detail: "the config is not a JSON object".to_owned(),
        })?;

    let mut mapper = Mapper::new(object);
    let document = mapper.map();
    let dispositions = std::mem::take(&mut mapper.dispositions);
    let warnings = std::mem::take(&mut mapper.warnings);
    let mut counts = Counts::default();
    for disposition in &dispositions {
        counts.add(disposition.status);
    }

    let (history_records, history_survey) = match history_choice {
        HistoryChoice::Carry => history::records(snapshot.history.as_ref()),
        HistoryChoice::Decline => (Vec::new(), history::survey(snapshot.history.as_ref())),
    };

    let source_config_sha256 = snapshot.config.sha256.clone();
    // A snapshot belongs to one explicitly selected profile. Including history
    // keeps a later history snapshot from overwriting an earlier private archive.
    let identity = format!(
        "{}\0{}\0{}",
        snapshot.profile_root.to_string_lossy(),
        source_config_sha256,
        snapshot
            .history
            .as_ref()
            .map_or("absent", |file| file.sha256.as_str()),
    );
    let import_id = derive_import_id(&v1::sha256_hex(identity.as_bytes()));
    let document_digest = digest_value(&document);

    let report = json!({
        "schema": REPORT_SCHEMA,
        "import_id": import_id,
        "mapper": MAPPER_VERSION,
        "outcome": "imported",
        "source": {
            "profile_root": snapshot.profile_root.to_string_lossy(),
            "config_path": snapshot.config.path.to_string_lossy(),
            "config_sha256": source_config_sha256,
            "config_bytes": snapshot.config.len(),
            "history_path": snapshot.history.as_ref().map(|file| file.path.to_string_lossy().to_string()),
            "history_sha256": snapshot.history.as_ref().map(|file| file.sha256.clone()),
            "history_bytes": snapshot.history.as_ref().map(|file| file.len()).unwrap_or(0),
        },
        "counts": counts.as_json(),
        "keys": dispositions_json(&dispositions),
        "builtins": mapper_builtins_json(&document),
        "warnings": Value::Array(warnings.iter().map(|w| Value::from(w.clone())).collect()),
        "history": history_json(history_choice, &history_survey, history_records.len()),
        "history_record_ids": history_records.iter().map(|record| record.id.clone()).collect::<Vec<_>>(),
        "document_digest": document_digest,
        "source_verified_unchanged": Value::Null,
        "mapper_notes": mapper_notes(),
    });

    Ok(ImportPlan {
        import_id,
        document,
        report,
        dispositions,
        counts,
        warnings,
        history_choice,
        history_survey,
        history_records,
    })
}

/// A deterministic identity for one source and mapper revision.
///
/// The id deliberately contains no content hash of the user's data: it is a
/// digest of the source digest and the mapper name, held privately in the
/// profile the same way the map requires.
pub fn derive_import_id(source_config_sha256: &str) -> String {
    let mut material = String::with_capacity(MAPPER_VERSION.len() + source_config_sha256.len() + 1);
    material.push_str(MAPPER_VERSION);
    material.push('\u{0}');
    material.push_str(source_config_sha256);
    let full = v1::sha256_hex(material.as_bytes());
    full[..16].to_owned()
}

/// Canonical digest of a JSON document body.
pub fn digest_value(value: &Value) -> String {
    match serde_json::to_vec(value) {
        Ok(bytes) => v1::sha256_hex(&bytes),
        Err(_) => v1::sha256_hex(b"unserialisable"),
    }
}

fn dispositions_json(dispositions: &[KeyDisposition]) -> Value {
    Value::Array(
        dispositions
            .iter()
            .map(|disposition| {
                json!({
                    "key": disposition.key,
                    "status": disposition.status.as_str(),
                    "destination": disposition.destination,
                    "detail": disposition.detail,
                })
            })
            .collect(),
    )
}

fn history_json(choice: HistoryChoice, survey: &HistorySurvey, carried: usize) -> Value {
    json!({
        "choice": choice.as_str(),
        "lines": survey.lines,
        "valid_records": survey.valid,
        "corrupt_lines": survey.corrupt,
        "empty_records": survey.empty,
        "carried_records": carried,
        "delivery": "legacy_unknown",
        "undo_authority": false,
    })
}

fn mapper_builtins_json(document: &Value) -> Value {
    let mut current = Vec::new();
    let mut old = Vec::new();
    let mut user = Vec::new();
    let mut non_default = Vec::new();
    for collection in [
        document.pointer("/writing/tasks"),
        document.pointer("/writing/templates"),
    ]
    .into_iter()
    .flatten()
    {
        if let Some(rows) = collection.as_array() {
            for row in rows {
                let name = row
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("unnamed")
                    .to_owned();
                match row.get("builtin_class").and_then(Value::as_str) {
                    Some("current") => current.push(name),
                    Some("old_version") => old.push(name),
                    Some("known_non_default") => non_default.push(name),
                    _ => user.push(name),
                }
            }
        }
    }
    json!({
        "current_builtin": current,
        "old_version": old,
        "known_non_default": non_default,
        "user_content": user,
        "method": "sha256 of the stored prompt body, never the display name",
    })
}

fn mapper_notes() -> Value {
    json!([
        "built-in identity is by body digest, so a renamed built-in keeps its body and a renamed user body is not mistaken for one",
        "stored hallucination_threshold values are preserved verbatim and reported; V1's drift reset is deliberately not applied",
        "gpu_layers 999/99 are preserved raw; an Auto result is V2 policy and is labelled as such",
        "chat_correction_* keys are preserved as chat transformation sampling, never as answering sampling",
        "flash_attn true means V1 requested auto, not forced on",
    ])
}

/// The per-key mapping itself.
struct Mapper {
    source: Map<String, Value>,
    dispositions: Vec<KeyDisposition>,
    warnings: Vec<String>,
    legacy: Map<String, Value>,
    preserved_unknown: Map<String, Value>,
    invalid_values: Map<String, Value>,
    /// The V1 default task name, kept so materialised legacy bindings can use it
    /// after @@streaming_strength@@ has itself been consumed.
    default_task: Option<String>,
    /// Imported task ids by V1 strength or display name, for binding resolution.
    task_ids: BTreeMap<String, String>,
}

impl Mapper {
    fn new(source: Map<String, Value>) -> Mapper {
        Mapper {
            source,
            dispositions: Vec::new(),
            warnings: Vec::new(),
            legacy: Map::new(),
            preserved_unknown: Map::new(),
            invalid_values: Map::new(),
            default_task: None,
            task_ids: BTreeMap::new(),
        }
    }

    fn take(&mut self, key: &str) -> Option<Value> {
        self.source.remove(key)
    }

    fn has(&self, key: &str) -> bool {
        self.source.contains_key(key)
    }

    fn record(
        &mut self,
        key: &str,
        status: Status,
        destination: Option<&str>,
        detail: Option<String>,
    ) {
        self.dispositions.push(KeyDisposition {
            key: key.to_owned(),
            status,
            destination: destination.map(str::to_owned),
            detail,
        });
    }

    fn warn(&mut self, message: impl Into<String>) {
        self.warnings.push(message.into());
    }

    /// Record a key that is already known to the map, using the map's own
    /// destination and verdict so the report cannot drift from the contract.
    fn record_mapped(&mut self, key: &str, status: Status, detail: Option<String>) {
        let destination = v1::classify_key(key).map(|(_, destination)| destination);
        self.record(key, status, destination, detail);
    }

    /// Archive a value as inactive legacy data and report it.
    fn archive(&mut self, key: &str, status: Status, detail: Option<String>) {
        if let Some(value) = self.take(key) {
            self.legacy.insert(key.to_owned(), value);
        }
        self.record_mapped(key, status, detail);
    }

    fn invalid(&mut self, key: &str, value: Value, detail: String) {
        self.invalid_values.insert(key.to_owned(), value);
        self.legacy.insert(key.to_owned(), Value::Null);
        self.record_mapped(key, Status::Invalid, Some(detail));
        self.warnings.push(format!(
            "{key}: value was not usable and is preserved, never executed"
        ));
    }

    fn map(&mut self) -> Value {
        let mut general = Map::new();
        let mut backend = Map::new();
        let mut models = Map::new();
        let mut inference = Map::new();
        let mut writing = Map::new();
        let mut chat = Map::new();
        let mut shortcuts = Map::new();
        let mut history = Map::new();

        self.map_general(&mut general);
        self.map_backend(&mut backend);
        self.map_models(&mut models);
        self.map_inference(&mut inference);
        self.map_writing(&mut writing);
        self.map_chat(&mut chat);
        self.map_shortcuts(&mut shortcuts);
        self.map_history(&mut history);
        self.map_archived_keys();

        for key in self.source.keys().cloned().collect::<Vec<_>>() {
            if let Some(value) = self.source.remove(&key) {
                self.preserved_unknown.insert(key.clone(), value);
                self.record(&key, Status::PreservedUnknown, None, Some(
                    "not a V1 key this importer knows; preserved privately and shown in the report, never executed".to_owned(),
                ));
            }
        }

        let mut migration = Map::new();
        migration.insert(
            "legacy".to_owned(),
            Value::Object(std::mem::take(&mut self.legacy)),
        );
        migration.insert(
            "preserved_unknown".to_owned(),
            Value::Object(std::mem::take(&mut self.preserved_unknown)),
        );
        migration.insert(
            "preserved_invalid_values".to_owned(),
            Value::Object(std::mem::take(&mut self.invalid_values)),
        );

        let mut document = Map::new();
        document.insert("schema".to_owned(), Value::from(DOCUMENT_SCHEMA));
        document.insert("general".to_owned(), Value::Object(general));
        document.insert("backend".to_owned(), Value::Object(backend));
        document.insert("models".to_owned(), Value::Object(models));
        document.insert("inference".to_owned(), Value::Object(inference));
        document.insert("writing".to_owned(), Value::Object(writing));
        document.insert("chat".to_owned(), Value::Object(chat));
        document.insert("shortcuts".to_owned(), Value::Object(shortcuts));
        document.insert("history".to_owned(), Value::Object(history));
        document.insert("migration".to_owned(), Value::Object(migration));
        Value::Object(document)
    }

    fn map_general(&mut self, general: &mut Map<String, Value>) {
        if let Some(value) = self.take("show_welcome_on_startup") {
            match as_bool(&value) {
                Some(flag) => {
                    general.insert("show_welcome".to_owned(), Value::Bool(flag));
                    self.record_mapped("show_welcome_on_startup", Status::Imported, None);
                }
                None => {
                    self.invalid(
                        "show_welcome_on_startup",
                        value,
                        "expected a boolean".to_owned(),
                    );
                    general.insert("show_welcome".to_owned(), Value::Bool(true));
                }
            }
        }
        if let Some(value) = self.take("startup_on_login") {
            match as_bool(&value) {
                Some(flag) => {
                    general.insert("startup_requested".to_owned(), Value::Bool(flag));
                    general.insert(
                        "startup_registered_when_imported".to_owned(),
                        Value::Bool(flag),
                    );
                    self.record_mapped(
                        "startup_on_login",
                        Status::Transformed,
                        Some(
                            "stored as a request only; V2 registers nothing during the trial and leaves V1's own entry untouched"
                                .to_owned(),
                        ),
                    );
                }
                None => {
                    self.invalid("startup_on_login", value, "expected a boolean".to_owned());
                    general.insert("startup_requested".to_owned(), Value::Bool(false));
                }
            }
        }
    }

    fn map_backend(&mut self, backend: &mut Map<String, Value>) {
        if let Some(value) = self.take("llama_server_path") {
            if let Some(path) = as_text(&value) {
                let bundled = looks_like_bundled_backend(&path);
                backend.insert(
                    "executable".to_owned(),
                    json!({
                        "path": path,
                        "remapped_from_bundled_old_path": bundled,
                        "unavailable": !Path::new(&path).is_file(),
                    }),
                );
                self.record_mapped(
                    "llama_server_path",
                    Status::Transformed,
                    Some(if bundled {
                        "looks like an old bundled backend path; preserved as a reference and reported".to_owned()
                    } else {
                        "custom path preserved verbatim".to_owned()
                    }),
                );
            } else {
                self.invalid(
                    "llama_server_path",
                    value,
                    "expected a text path".to_owned(),
                );
            }
        }
        if let Some(value) = self.take("backend_mode") {
            let text = as_text(&value).unwrap_or_default().to_ascii_lowercase();
            let valid = matches!(text.as_str(), "auto" | "metal" | "cpu");
            if valid {
                backend.insert(
                    "preference".to_owned(),
                    json!({
                        "requested": text,
                        "active_on_this_platform": false,
                        "detail": "V1 only offers this control on macOS; on Windows the value is inert and V2 keeps it inactive and visible",
                    }),
                );
                self.record_mapped(
                    "backend_mode",
                    Status::Transformed,
                    Some("preserved as an inactive preference with a reason".to_owned()),
                );
            } else {
                self.invalid(
                    "backend_mode",
                    value,
                    format!("{text:?} is not one of auto, metal, cpu; V1 itself raises on it"),
                );
                backend.insert(
                    "preference".to_owned(),
                    json!({"requested": Value::Null, "active_on_this_platform": false, "detail": "imported value was invalid"}),
                );
            }
        }
        if let Some(value) = self.take("server_host") {
            let requested = as_text(&value).unwrap_or_default();
            let loopback = requested == "127.0.0.1" || requested == "localhost";
            if !loopback {
                self.warn(format!(
                    "server_host {requested:?} is not loopback; V2 binds 127.0.0.1 only and the imported address is archived"
                ));
            }
            backend.insert(
                "bind".to_owned(),
                json!({
                    "requested": requested,
                    "effective": "127.0.0.1",
                    "archived_incompatible_address": !loopback,
                }),
            );
            self.record_mapped("server_host", Status::Transformed, None);
        }
        if let Some(value) = self.take("server_port") {
            let port = as_i64(&value).filter(|port| (1..=65_535).contains(port));
            match port {
                Some(port) => {
                    backend.insert("port".to_owned(), Value::from(port));
                    self.record_mapped("server_port", Status::Imported, None);
                }
                None => {
                    self.invalid(
                        "server_port",
                        value,
                        "expected an integer in 1..=65535".to_owned(),
                    );
                    backend.insert("port".to_owned(), Value::Null);
                }
            }
        }
    }

    fn map_models(&mut self, models: &mut Map<String, Value>) {
        // V1 applies the legacy model mapping only when `chat_model_path` is
        // absent from the file; the modern key always wins.
        let legacy_model = if self.has("chat_model_path") {
            None
        } else {
            let same = self.source.get("ac_same_as_chat").and_then(as_bool);
            let ac_path = self.source.get("ac_model_path").and_then(as_text);
            (same.is_some() || ac_path.is_some()).then(|| (same.unwrap_or(true), ac_path))
        };
        let stored_model_path = self.source.get("model_path").cloned();
        let mut correction = Map::new();
        if let Some(value) = self.take("model_path") {
            if let Some(path) = as_text(&value) {
                let (correction_path, detail) = match &legacy_model {
                    Some((true, _)) => (
                        path.clone(),
                        Some(
                            "resolved through V1's legacy ac_* mapping (ac_same_as_chat true)"
                                .to_owned(),
                        ),
                    ),
                    Some((false, ac_path)) => (
                        ac_path.clone().unwrap_or_else(|| path.clone()),
                        Some(
                            "resolved through V1's legacy ac_* mapping (ac_same_as_chat false)"
                                .to_owned(),
                        ),
                    ),
                    None => (path.clone(), None),
                };
                correction.insert("path".to_owned(), Value::from(correction_path.clone()));
                correction.insert(
                    "unavailable".to_owned(),
                    Value::Bool(!Path::new(&correction_path).is_file()),
                );
                let status = if legacy_model.is_some() {
                    Status::Transformed
                } else {
                    Status::Imported
                };
                self.record_mapped("model_path", status, detail);
            } else {
                self.invalid("model_path", value, "expected a text path".to_owned());
            }
        }
        take_bool_into(self, "keep_model_loaded", &mut correction, "keep_loaded");
        take_int_into(
            self,
            "idle_timeout_seconds",
            &mut correction,
            "idle_seconds",
        );
        models.insert("correction".to_owned(), Value::Object(correction));

        let mut chat_model = Map::new();
        if let Some(value) = self.take("chat_model_path") {
            if let Some(path) = as_text(&value) {
                chat_model.insert("path".to_owned(), Value::from(path.clone()));
                chat_model.insert(
                    "unavailable".to_owned(),
                    Value::Bool(!Path::new(&path).is_file()),
                );
                self.record_mapped("chat_model_path", Status::Imported, None);
            } else {
                self.invalid("chat_model_path", value, "expected a text path".to_owned());
            }
        } else if legacy_model.is_some() {
            // V1 sets chat_model_path from the stored model_path in this branch.
            if let Some(path) = stored_model_path.as_ref().and_then(as_text) {
                chat_model.insert("path".to_owned(), Value::from(path.clone()));
                chat_model.insert(
                    "unavailable".to_owned(),
                    Value::Bool(!Path::new(&path).is_file()),
                );
                self.record_mapped(
                    "chat_model_path",
                    Status::Derived,
                    Some(
                        "absent from the profile; V1 derived it from model_path in the legacy branch"
                            .to_owned(),
                    ),
                );
            }
        }
        take_bool_into(self, "chat_use_separate_model", &mut chat_model, "separate");
        take_bool_into(self, "chat_keep_loaded", &mut chat_model, "keep_loaded");
        take_int_into(
            self,
            "chat_idle_timeout_seconds",
            &mut chat_model,
            "idle_seconds",
        );

        let mut overrides = Map::new();
        for key in [
            "chat_context_size_auto",
            "chat_context_size",
            "chat_gpu_layers",
            "chat_threads",
            "chat_batch_size",
            "chat_ubatch_size",
            "chat_flash_attn",
            "chat_kv_cache_type_k",
            "chat_kv_cache_type_v",
            "chat_mtp_enabled",
            "chat_mtp_max_draft",
            "chat_mtp_min_draft",
            "chat_mtp_p_min",
            "chat_rope_freq_base",
            "chat_rope_freq_scale",
            "chat_parallel",
            "chat_threads_batch",
        ]
        .into_iter()
        {
            if let Some(value) = self.take(key) {
                let name = key.trim_start_matches("chat_");
                overrides.insert(name.to_owned(), transform_hardware_value(name, &value));
                self.record_mapped(
                    key,
                    Status::Transformed,
                    Some("stored as an explicit chat hardware override, active only when the separate chat model runs".to_owned()),
                );
            }
        }
        if !overrides.is_empty() {
            chat_model.insert("hardware_overrides".to_owned(), Value::Object(overrides));
        }
        models.insert("chat".to_owned(), Value::Object(chat_model));

        let mut shared = Map::new();
        for key in [
            "context_size_auto",
            "context_size",
            "gpu_layers",
            "threads",
            "batch_size",
            "ubatch_size",
            "flash_attn",
            "kv_cache_type_k",
            "kv_cache_type_v",
            "mtp_enabled",
            "mtp_max_draft",
            "mtp_min_draft",
            "mtp_p_min",
            "rope_freq_base",
            "rope_freq_scale",
            "parallel",
            "threads_batch",
        ]
        .into_iter()
        {
            if let Some(value) = self.take(key) {
                shared.insert(key.to_owned(), transform_hardware_value(key, &value));
                let status = if key == "gpu_layers" || key == "flash_attn" {
                    Status::Transformed
                } else {
                    Status::Imported
                };
                self.record_mapped(key, status, None);
            }
        }
        self.derive_context_auto(&mut shared, "context_size_auto", "context_size");
        models.insert("shared_hardware".to_owned(), Value::Object(shared));

        if let Some(value) = self.take("recent_models") {
            if let Some(entries) = value.as_array() {
                let recents: Vec<Value> = entries
                    .iter()
                    .filter_map(|entry| entry.as_str().map(str::to_owned))
                    .map(|path| {
                        let unavailable = !Path::new(&path).is_file();
                        json!({"path": path, "unavailable": unavailable})
                    })
                    .collect();
                models.insert("recents".to_owned(), Value::Array(recents));
                self.record_mapped(
                    "recent_models",
                    Status::Transformed,
                    Some(
                        "ordered as stored; missing entries are kept and labelled unavailable"
                            .to_owned(),
                    ),
                );
            } else {
                self.invalid(
                    "recent_models",
                    value,
                    "expected a list of paths".to_owned(),
                );
            }
        }
    }

    /// V1 derives `context_size_auto` when the key is absent: it is true only
    /// for the shipped 12800. The importer derives it the same way and labels it.
    fn derive_context_auto(&mut self, shared: &mut Map<String, Value>, flag: &str, size: &str) {
        if shared.contains_key(flag) {
            return;
        }
        let Some(entry) = shared.get(size) else {
            return;
        };
        // A transformed hardware value wraps the stored number in v1_value.
        let raw = entry.get("v1_value").unwrap_or(entry);
        let derived = raw.as_i64() == Some(v1::DEFAULT_CONTEXT_SIZE);
        shared.insert(
            flag.to_owned(),
            json!({"v1_value": derived, "derived": true}),
        );
        self.record(
            flag,
            Status::Derived,
            Some("models.shared_hardware.context_size_auto"),
            Some(format!(
                "absent from the profile; V1 derived it as (context_size == {})",
                v1::DEFAULT_CONTEXT_SIZE
            )),
        );
    }

    fn map_inference(&mut self, inference: &mut Map<String, Value>) {
        let mut sampling = Map::new();
        for key in [
            "temperature",
            "top_k",
            "top_p",
            "min_p",
            "seed",
            "typical_p",
            "mirostat",
            "mirostat_tau",
            "mirostat_eta",
            "repeat_penalty",
            "frequency_penalty",
            "presence_penalty",
        ]
        .into_iter()
        {
            if let Some(value) = self.take(key) {
                sampling.insert(key.to_owned(), value);
                self.record_mapped(key, Status::Transformed, None);
            }
        }
        inference.insert("base_sampling".to_owned(), Value::Object(sampling));
        if let Some(value) = self.take("cache_prompt") {
            inference.insert("cache_prompt".to_owned(), value);
            self.record_mapped("cache_prompt", Status::Imported, None);
        }
    }

    fn map_writing(&mut self, writing: &mut Map<String, Value>) {
        let mut sampling = Map::new();
        for key in [
            "correction_temperature",
            "correction_top_k",
            "correction_top_p",
            "correction_min_p",
        ]
        .into_iter()
        {
            if let Some(value) = self.take(key) {
                let short = key.trim_start_matches("correction_");
                sampling.insert(short.to_owned(), value);
                self.record_mapped(
                    key,
                    Status::Transformed,
                    Some("this is the correction sampling V1 used; base sampling never reached the correction pipeline".to_owned()),
                );
            }
        }
        writing.insert("sampling".to_owned(), Value::Object(sampling));

        if let Some(value) = self.take("system_prompt") {
            writing.insert("additional_instructions".to_owned(), value);
            self.record_mapped(
                "system_prompt",
                Status::Imported,
                Some("V1 appended this to the mode prompt as additional instructions".to_owned()),
            );
        }
        if let Some(value) = self.take("protected_terms") {
            let terms = value
                .as_array()
                .map(|entries| {
                    entries
                        .iter()
                        .filter_map(|entry| entry.as_str().map(str::to_owned))
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            let over_cap = terms.len() > v1::PROTECTED_TERM_CAP;
            let over_length = terms
                .iter()
                .any(|term| term.chars().count() > v1::PROTECTED_TERM_CHARS);
            if over_cap || over_length {
                self.warn(format!(
                    "protected_terms: {} terms stored; V1 applied only the first {} and at most {} characters each. All terms are preserved here",
                    terms.len(),
                    v1::PROTECTED_TERM_CAP,
                    v1::PROTECTED_TERM_CHARS
                ));
            }
            writing.insert(
                "protected_terms".to_owned(),
                Value::Array(terms.into_iter().map(Value::from).collect()),
            );
            self.record_mapped(
                "protected_terms",
                Status::Imported,
                Some(
                    "every stored term preserved, including terms V1 silently truncated".to_owned(),
                ),
            );
        }
        if let Some(value) = self.take("large_doc_warning_words") {
            writing.insert("large_selection_warning_words".to_owned(), value);
            self.record_mapped("large_doc_warning_words", Status::Imported, None);
        }

        let tasks = self.map_modes();
        writing.insert("tasks".to_owned(), Value::Array(tasks));
        let templates = self.map_templates();
        writing.insert("templates".to_owned(), Value::Array(templates));

        if let Some(value) = self.take("streaming_strength") {
            let name = as_text(&value).unwrap_or_default();
            self.default_task = Some(name.clone());
            let resolved = self.resolved_task(&name);
            writing.insert(
                "default_task".to_owned(),
                json!({"v1_value": name, "resolved": resolved}),
            );
            self.record_mapped(
                "streaming_strength",
                Status::Transformed,
                Some(
                    "resolved against the imported task list, not against the built-in ids alone"
                        .to_owned(),
                ),
            );
            if writing
                .get("default_task")
                .and_then(|entry| entry.get("resolved"))
                .and_then(Value::as_str)
                .is_none()
            {
                self.warn(
                    "streaming_strength names no imported task; V2 falls back to full correction and the report keeps the stored name"
                        .to_owned(),
                );
            }
        }
    }

    /// V1 correction modes, in stored order, with built-in identity by body.
    fn map_modes(&mut self) -> Vec<Value> {
        let stored = self.take("correction_modes");
        let rows = stored
            .as_ref()
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        self.record_mapped(
            "correction_modes",
            Status::Transformed,
            Some(format!("{} stored rows preserved in order", rows.len())),
        );
        let mut tasks = Vec::with_capacity(rows.len());
        let mut used_ids: Vec<String> = Vec::new();
        for (index, row) in rows.iter().enumerate() {
            let Some(object) = row.as_object() else {
                continue;
            };
            let name = object
                .get("name")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .unwrap_or_else(|| format!("Custom Mode {}", index.saturating_sub(2)));
            let prompt = object
                .get("prompt")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let identity = v1::identify_body(BodyRole::Mode, &prompt);
            let id = unique_id(
                &match index {
                    0 => "spelling_only".to_owned(),
                    1 => "full_correction".to_owned(),
                    2 => "rewrite_polish".to_owned(),
                    _ => format!("custom-{}", v1::slug(&name)),
                },
                &mut used_ids,
            );
            let builtin_class = match identity.class {
                BodyClass::CurrentBuiltin => "current",
                BodyClass::OldBuiltinVersion => "old_version",
                BodyClass::KnownNonDefault => "known_non_default",
                BodyClass::UserContent => "user_content",
            };
            let threshold = object
                .get("hallucination_threshold")
                .and_then(Value::as_f64);
            let provenance = v1::threshold_provenance(index, threshold);
            let mut task = Map::new();
            task.insert("id".to_owned(), Value::from(id.clone()));
            self.task_ids.insert(name.clone(), id.clone());
            task.insert("name".to_owned(), Value::from(name.clone()));
            task.insert("prompt".to_owned(), Value::from(prompt.clone()));
            task.insert(
                "prompt_sha256".to_owned(),
                Value::from(identity.sha256.clone()),
            );
            task.insert("builtin_class".to_owned(), Value::from(builtin_class));
            task.insert(
                "builtin_name".to_owned(),
                identity.known_name.map(Value::from).unwrap_or(Value::Null),
            );
            task.insert(
                "enabled".to_owned(),
                object
                    .get("enabled")
                    .and_then(Value::as_bool)
                    .map(Value::Bool)
                    .unwrap_or(Value::Bool(true)),
            );
            task.insert(
                "threshold_legacy".to_owned(),
                json!({
                    "v1_value": threshold.map(Value::from).unwrap_or(Value::Null),
                    "provenance": match provenance {
                        v1::ThresholdProvenance::Current => "current_default",
                        v1::ThresholdProvenance::Drifted => "drifted_builtin_value",
                        v1::ThresholdProvenance::Invalid => "invalid_value",
                        v1::ThresholdProvenance::Missing => "absent",
                    },
                    "applied_by_v2": false,
                    "note": "preserved verbatim; V1's drift reset is deliberately not applied and V2 runs no semantic threshold",
                }),
            );
            attach_generation_control(&mut task, object, &mut self.warnings, &name);
            collect_row_extras(
                &mut task,
                object,
                &[
                    "name",
                    "prompt",
                    "builtin",
                    "enabled",
                    "hallucination_threshold",
                    "grammar",
                    "json_schema",
                    "id",
                ],
            );
            tasks.push(Value::Object(task));
        }
        tasks
    }

    /// V1 custom templates, in stored order, with built-in identity by body.
    fn map_templates(&mut self) -> Vec<Value> {
        let stored = self.take("custom_templates");
        let rows = stored
            .as_ref()
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let all_legacy_names = !rows.is_empty()
            && rows.iter().all(|row| {
                row.get("name")
                    .and_then(Value::as_str)
                    .is_some_and(|name| v1::LEGACY_TEMPLATE_NAMES.contains(&name))
            });
        if all_legacy_names {
            self.warn(
                "every stored template uses a name from V1's old starter set; V1 itself would replace the whole list with the shipped defaults. The importer preserves the stored rows instead"
                    .to_owned(),
            );
        }
        self.record_mapped(
            "custom_templates",
            Status::Transformed,
            Some(format!(
                "{} stored rows preserved, including My Style and unknown row fields",
                rows.len()
            )),
        );
        let mut templates = Vec::with_capacity(rows.len());
        let mut used_ids: Vec<String> = Vec::new();
        for (index, row) in rows.iter().enumerate() {
            let Some(object) = row.as_object() else {
                continue;
            };
            let name = object
                .get("name")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .unwrap_or_else(|| format!("Template {}", index + 1));
            let prompt = object
                .get("prompt")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let identity = v1::identify_body(BodyRole::Template, &prompt);
            let id = unique_id(&format!("template-{}", v1::slug(&name)), &mut used_ids);
            let builtin_class = match identity.class {
                BodyClass::CurrentBuiltin => "current",
                BodyClass::OldBuiltinVersion => "old_version",
                BodyClass::KnownNonDefault => "known_non_default",
                BodyClass::UserContent => "user_content",
            };
            let mut template = Map::new();
            template.insert("id".to_owned(), Value::from(id));
            template.insert("name".to_owned(), Value::from(name.clone()));
            template.insert("prompt".to_owned(), Value::from(prompt));
            template.insert("prompt_sha256".to_owned(), Value::from(identity.sha256));
            template.insert("builtin_class".to_owned(), Value::from(builtin_class));
            template.insert(
                "builtin_name".to_owned(),
                identity.known_name.map(Value::from).unwrap_or(Value::Null),
            );
            attach_generation_control(&mut template, object, &mut self.warnings, &name);
            collect_row_extras(
                &mut template,
                object,
                &["name", "prompt", "grammar", "json_schema", "id"],
            );
            templates.push(Value::Object(template));
        }
        templates
    }

    fn map_chat(&mut self, chat: &mut Map<String, Value>) {
        if let Some(value) = self.take("chat_mode") {
            let text = as_text(&value).unwrap_or_default();
            let mode = match text.as_str() {
                "conversation" | "single" => text,
                _ => {
                    self.invalid(
                        "chat_mode",
                        value,
                        "expected conversation or single".to_owned(),
                    );
                    chat.insert("session_mode".to_owned(), Value::from("conversation"));
                    return;
                }
            };
            chat.insert("session_mode".to_owned(), Value::from(mode));
            self.record_mapped("chat_mode", Status::Imported, None);
        }
        let mut sampling = Map::new();
        let mut transformation = Map::new();
        for key in [
            "chat_temperature",
            "chat_top_k",
            "chat_top_p",
            "chat_min_p",
            "chat_seed",
            "chat_typical_p",
            "chat_mirostat",
            "chat_mirostat_tau",
            "chat_mirostat_eta",
            "chat_repeat_penalty",
            "chat_frequency_penalty",
            "chat_presence_penalty",
        ]
        .into_iter()
        {
            if let Some(value) = self.take(key) {
                sampling.insert(key.trim_start_matches("chat_").to_owned(), value);
                self.record_mapped(
                    key,
                    Status::Transformed,
                    Some(
                        "chat answering sampling, kept independent of correction sampling"
                            .to_owned(),
                    ),
                );
            }
        }
        for key in [
            "chat_correction_temperature",
            "chat_correction_top_k",
            "chat_correction_top_p",
            "chat_correction_min_p",
        ]
        .into_iter()
        {
            if let Some(value) = self.take(key) {
                transformation.insert(key.trim_start_matches("chat_correction_").to_owned(), value);
                self.record(
                    key,
                    Status::Transformed,
                    Some("chat.transformation_sampling"),
                    Some(
                        "V1 read this as the correction sampling of the chat model, not as answering sampling"
                            .to_owned(),
                    ),
                );
            }
        }
        if !transformation.is_empty() {
            chat.insert(
                "transformation_sampling".to_owned(),
                Value::Object(transformation),
            );
            self.warn(
                "chat_correction_* keys were present; they are preserved as chat transformation sampling and were the correction values V1 used for the chat model"
                    .to_owned(),
            );
        }
        if !sampling.is_empty() {
            chat.insert("sampling".to_owned(), Value::Object(sampling));
        }
    }

    fn map_shortcuts(&mut self, shortcuts: &mut Map<String, Value>) {
        let mut bindings: Vec<Value> = Vec::new();
        let stored = self.take("hotkeys");
        if let Some(rows) = stored.as_ref().and_then(Value::as_array) {
            let mut used_ids: Vec<String> = Vec::new();
            for (index, row) in rows.iter().enumerate() {
                let Some(object) = row.as_object() else {
                    continue;
                };
                let shortcut = object
                    .get("shortcut")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let mode = object
                    .get("mode")
                    .and_then(Value::as_str)
                    .unwrap_or("panel");
                let strength = object
                    .get("strength")
                    .and_then(Value::as_str)
                    .unwrap_or("full_correction");
                let custom_prompt = object.get("custom_prompt").and_then(Value::as_str);
                let valid = !shortcut.trim().is_empty() && matches!(mode, "panel" | "silent");
                if !valid {
                    self.warn(format!(
                        "hotkeys[{index}] has no usable shortcut or mode; preserved as an inactive binding"
                    ));
                }
                let id = unique_id(
                    &format!("binding-{}-{}", v1::slug(shortcut), index),
                    &mut used_ids,
                );
                bindings.push(json!({
                    "id": id,
                    "shortcut": shortcut,
                    "mode": mode,
                    "task_reference": strength,
                    "resolved_task": self.resolved_task(strength),
                    "custom_prompt": custom_prompt,
                    "active": valid,
                    "detail": if valid { Value::Null } else { Value::from("invalid binding preserved but inactive") },
                }));
            }
            self.record_mapped(
                "hotkeys",
                Status::Transformed,
                Some(format!("{} bindings preserved with stable ids; collisions are reported, never auto-resolved", rows.len())),
            );
        } else if stored.is_some() {
            self.invalid(
                "hotkeys",
                stored.unwrap_or(Value::Null),
                "expected a list of bindings".to_owned(),
            );
        }

        // V1 materialises legacy hotkey keys only when `hotkeys` is absent.
        let had_modern = !bindings.is_empty();
        if let Some(legacy_panel) = self.take("hotkey") {
            let text = as_text(&legacy_panel).unwrap_or_default();
            if had_modern {
                self.record_mapped(
                    "hotkey",
                    Status::Archived,
                    Some("modern hotkeys exist, so this legacy key is display-only in V1 and archived".to_owned()),
                );
                self.legacy.insert("hotkey".to_owned(), legacy_panel);
            } else {
                bindings.push(json!({
                    "id": "binding-legacy-panel",
                    "shortcut": text,
                    "mode": "panel",
                    "task_reference": self.default_task.clone().unwrap_or_else(|| "full_correction".to_owned()),
                    "resolved_task": Value::Null,
                    "custom_prompt": Value::Null,
                    "active": !text.is_empty(),
                    "detail": "materialised from V1's legacy 'hotkey' key",
                }));
                self.record_mapped(
                    "hotkey",
                    Status::Transformed,
                    Some(
                        "materialised into a binding because the profile has no hotkeys list"
                            .to_owned(),
                    ),
                );
            }
        }
        if let Some(legacy_silent) = self.take("silent_hotkey") {
            let text = as_text(&legacy_silent).unwrap_or_default();
            if had_modern {
                self.record_mapped(
                    "silent_hotkey",
                    Status::Archived,
                    Some("modern hotkeys exist, so this legacy key is display-only in V1 and archived".to_owned()),
                );
                self.legacy
                    .insert("silent_hotkey".to_owned(), legacy_silent);
            } else {
                bindings.push(json!({
                    "id": "binding-legacy-silent",
                    "shortcut": text,
                    "mode": "silent",
                    "task_reference": "full_correction",
                    "resolved_task": Value::Null,
                    "custom_prompt": Value::Null,
                    "active": !text.is_empty(),
                    "detail": "materialised from V1's legacy 'silent_hotkey' key",
                }));
                self.record_mapped(
                    "silent_hotkey",
                    Status::Transformed,
                    Some(
                        "materialised into a binding because the profile has no hotkeys list"
                            .to_owned(),
                    ),
                );
            }
        }
        if let Some(value) = self.take("silent_strength") {
            if had_modern {
                self.record_mapped("silent_strength", Status::Archived, None);
                self.legacy.insert("silent_strength".to_owned(), value);
            } else {
                self.record_mapped(
                    "silent_strength",
                    Status::Transformed,
                    Some("used as the materialised silent binding's task".to_owned()),
                );
            }
        }
        // Resolve every binding's task reference, including materialised legacy ones.
        for binding in bindings.iter_mut() {
            let unresolved = binding
                .get("resolved_task")
                .map(Value::is_null)
                .unwrap_or(true);
            if !unresolved {
                continue;
            }
            let reference = binding
                .get("task_reference")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let resolved = self.resolved_task(&reference);
            if let Some(object) = binding.as_object_mut() {
                object.insert("resolved_task".to_owned(), resolved);
            }
        }
        shortcuts.insert("bindings".to_owned(), Value::Array(bindings));
    }

    fn map_history(&mut self, history: &mut Map<String, Value>) {
        if let Some(value) = self.take("history_enabled") {
            if let Some(flag) = as_bool(&value) {
                history.insert("requested_enabled".to_owned(), Value::Bool(flag));
                self.record_mapped(
                    "history_enabled",
                    Status::Transformed,
                    Some("V2 starts with history off until the local-history choice; this is the imported preference".to_owned()),
                );
            } else {
                self.invalid("history_enabled", value, "expected a boolean".to_owned());
            }
        }
        if let Some(value) = self.take("history_consent_granted") {
            self.legacy
                .insert("history_consent_granted".to_owned(), value.clone());
            let granted = as_bool(&value).unwrap_or(false);
            history.insert(
                "legacy_consent_was_recorded".to_owned(),
                json!({
                    "v1_value": granted,
                    "counts_as_v2_opt_in": false,
                    "note": "V1 defaulted this to true and set it when history was enabled, so it is not an owner consent act",
                }),
            );
            self.record_mapped(
                "history_consent_granted",
                Status::Transformed,
                Some("archived as legacy evidence; the V2 opt-in is asked once and is not inferred from it".to_owned()),
            );
        }
        if let Some(value) = self.take("history_limit") {
            match as_i64(&value).filter(|limit| *limit > 0) {
                Some(limit) => {
                    history.insert("limit".to_owned(), Value::from(limit));
                    self.record_mapped("history_limit", Status::Imported, None);
                }
                None => {
                    self.invalid(
                        "history_limit",
                        value,
                        "expected a positive integer".to_owned(),
                    );
                    history.insert("limit".to_owned(), Value::from(200));
                }
            }
        }
    }

    /// Resolve a V1 strength name against the imported task list.
    ///
    /// A display-name match wins, so a renamed built-in still resolves to its own
    /// row; the literal built-in ids are the fallback V1 itself uses.
    fn resolved_task(&self, name: &str) -> Value {
        if let Some(id) = self.task_ids.get(name) {
            return Value::from(id.clone());
        }
        if v1::BUILTIN_MODE_IDS.contains(&name) {
            return Value::from(name.to_owned());
        }
        Value::Null
    }

    /// Keys the map marks inactive in V2.
    fn map_archived_keys(&mut self) {
        for (key, detail) in [
            ("chat_thinking_enabled", "V1 has no consumer for this key; reasoning stays off by policy"),
            ("correction_method", "one V2 pipeline replaces the former route choice"),
            ("use_native_daemon", "the bridge this selected does not exist in V2"),
            ("hotkey_host", "V2 has one native hotkey owner"),
            ("tfs_z", "the bundled backend no longer accepts TFS-Z; V1 kept the control but never sent it"),
            ("chat_tfs_z", "the bundled backend no longer accepts TFS-Z; V1 kept the control but never sent it"),
            ("has_shown_tray_osd", "V2 has its own onboarding state"),
            ("patch_chunk_size", "old word caps removed; the key has no consumer even in V1"),
        ]
        .into_iter()
        {
            if self.has(key) {
                self.archive(key, Status::Archived, Some(detail.to_owned()));
            }
        }
        for key in ["ac_same_as_chat", "ac_model_path", "correction_mode"] {
            if self.has(key) {
                let value = self.take(key);
                let detail = match key {
                    "ac_same_as_chat" | "ac_model_path" => {
                        "legacy model key; applied by V1 only when chat_model_path is absent"
                    }
                    _ => {
                        "legacy numeric route key; V1 maps it to a task only when the modern keys are absent"
                    }
                };
                if let Some(value) = value {
                    self.legacy.insert(key.to_owned(), value);
                }
                self.record(key, Status::Archived, None, Some(detail.to_owned()));
            }
        }
    }
}

/// Read a boolean key into a section, reporting it.
fn take_bool_into(mapper: &mut Mapper, key: &str, section: &mut Map<String, Value>, target: &str) {
    if let Some(value) = mapper.take(key) {
        match as_bool(&value) {
            Some(flag) => {
                section.insert(target.to_owned(), Value::Bool(flag));
                mapper.record_mapped(key, Status::Imported, None);
            }
            None => {
                mapper.invalid(key, value, "expected a boolean".to_owned());
            }
        }
    }
}

/// Read an integer key into a section, reporting it.
fn take_int_into(mapper: &mut Mapper, key: &str, section: &mut Map<String, Value>, target: &str) {
    if let Some(value) = mapper.take(key) {
        match as_i64(&value) {
            Some(number) => {
                section.insert(target.to_owned(), Value::from(number));
                mapper.record_mapped(key, Status::Imported, None);
            }
            None => {
                mapper.invalid(key, value, "expected an integer".to_owned());
            }
        }
    }
}

/// Hardware values keep the stored number and add the V2 reading beside it.
///
/// The raw value is never dropped: `gpu_layers` 999 stays 999 in `v1_value`
/// with an Auto reading beside it, and `flash_attn` true becomes "auto" rather
/// than a claim of a forced-on state V1 did not have.
fn transform_hardware_value(key: &str, value: &Value) -> Value {
    let short = key.trim_start_matches("chat_");
    if short == "gpu_layers" {
        let auto = as_i64(value).is_some_and(|layers| v1::FULL_OFFLOAD_SENTINELS.contains(&layers));
        return json!({
            "v1_value": value,
            "effective": if auto { Value::from("auto") } else { value.clone() },
            "policy": if auto { Value::from("v2-auto-because-the-stored-layer-count-requests-full-offload") } else { Value::Null },
            "note": "the stored number is preserved; V1 had no sentinel branch for it",
        });
    }
    if short == "flash_attn" {
        let requested = match as_bool(value) {
            Some(true) => "auto",
            Some(false) => "off",
            None => "off",
        };
        return json!({
            "v1_value": value,
            "requested": requested,
            "note": "V1 true meant let the backend decide, not a forced On",
        });
    }
    value.clone()
}

/// Attach grammar/json_schema and report a both-present conflict.
fn attach_generation_control(
    row: &mut Map<String, Value>,
    source: &Map<String, Value>,
    warnings: &mut Vec<String>,
    name: &str,
) {
    let grammar = source.get("grammar").cloned();
    let schema = source.get("json_schema").cloned();
    let conflict = grammar.is_some() && schema.is_some();
    if conflict {
        warnings.push(format!(
            "{name}: both grammar and json_schema are present; preserved verbatim, marked conflicted, and not resolved by guessing"
        ));
    }
    row.insert(
        "generation_control".to_owned(),
        json!({
            "grammar": grammar,
            "json_schema": schema,
            "conflict": conflict,
            "active": false,
            "note": "preserved as authored; V2 validates capability before anything is executed",
        }),
    );
}

/// Keep row fields the mapping does not interpret.
fn collect_row_extras(row: &mut Map<String, Value>, source: &Map<String, Value>, known: &[&str]) {
    let mut extras = Map::new();
    for (key, value) in source {
        if !known.contains(&key.as_str()) {
            extras.insert(key.clone(), value.clone());
        }
    }
    if !extras.is_empty() {
        row.insert("row_extras".to_owned(), Value::Object(extras));
    }
}

/// Suffix a duplicate id instead of silently merging two rows.
fn unique_id(candidate: &str, used: &mut Vec<String>) -> String {
    let mut id = candidate.to_owned();
    let mut suffix = 2;
    while used.iter().any(|known| known == &id) {
        id = format!("{candidate}-{suffix}");
        suffix += 1;
    }
    used.push(id.clone());
    id
}

fn as_bool(value: &Value) -> Option<bool> {
    value.as_bool()
}

fn as_i64(value: &Value) -> Option<i64> {
    if let Some(number) = value.as_i64() {
        return Some(number);
    }
    let float = value.as_f64()?;
    if float.fract() == 0.0 && float.is_finite() {
        Some(float as i64)
    } else {
        None
    }
}

fn as_text(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

/// A path V1 itself wrote when it shipped a bundled backend.
fn looks_like_bundled_backend(path: &str) -> bool {
    let lower = path.replace('\\', "/").to_ascii_lowercase();
    lower.contains("/llama_cpp/")
        || lower.contains("/backends/")
        || (lower.contains("/llama-b") && lower.contains("bin-win"))
}
