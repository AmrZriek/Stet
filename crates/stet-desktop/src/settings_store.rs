//! The config.v2.json settings document and the runtime data root.
//!
//! Package 6 replaced the Package 3 settings.json writer: the product settings document is
//! the importer's config.v2.json shape, schema 1, written atomically through stet-store.
//! The old settings.json is read once (server + model paths) on first run and never deleted.
use crate::settings as legacy;
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use stet_v2_store::{DocumentSpec, Schema, Store, VERSION_FIELD};

pub const DOCUMENT: &str = "config.v2.json";
pub const SCHEMA_VERSION: u32 = 1;

/// Idle unload accepts whole seconds in this range. The runtime clamps a stored value
/// into the same range, so an imported profile can never make a model unload instantly.
pub const MIN_IDLE_SECONDS: u64 = 30;
pub const MAX_IDLE_SECONDS: u64 = 86_400;

/// Rendered but never settable (contract §14 G5), plus the importer's read-only selection
/// provenance. These stay in the document and are never mapped away.
pub const READONLY_PATHS: &[&str] = &[
    "models.shared_hardware.threads",
    "models.shared_hardware.batch_size",
    "models.shared_hardware.ubatch_size",
    "models.shared_hardware.threads_batch",
    "models.shared_hardware.parallel",
    "models.shared_hardware.kv_cache_type_k",
    "models.shared_hardware.kv_cache_type_v",
    "models.shared_hardware.mtp_enabled",
    "models.shared_hardware.mtp_max_draft",
    "models.shared_hardware.mtp_min_draft",
    "models.shared_hardware.mtp_p_min",
    "models.shared_hardware.rope_freq_base",
    "models.shared_hardware.rope_freq_scale",
    "models.chat.hardware_overrides",
    "history.limit",
    "writing.large_selection_warning_words",
    "writing.default_task",
    "inference.base_sampling",
    "inference.cache_prompt",
];

const DEDICATED_PATHS: &[&str] = &["writing.default_strength", "writing.default_template"];
const RESETTABLE_SECTIONS: [&str; 2] = ["general", "shortcuts"];

/// The built-in document. Its leaves are the shipped schema this build understands.
pub fn default_document() -> Value {
    json!({
        "schema": SCHEMA_VERSION,
        "general": {"show_welcome": true, "startup_requested": false},
        "backend": {
            "executable": {"path": null, "unavailable": true},
            "device": "auto"
        },
        "models": {
            "correction": {
                "path": null,
                "unavailable": true,
                "autoload": true,
                "keep_loaded": true,
                "idle_seconds": 300
            },
            "chat": {
                "path": null,
                "unavailable": true,
                "keep_loaded": false,
                "idle_seconds": 60
            },
            "shared_hardware": {
                "context_size": 8192,
                "gpu_layers": null,
                "flash_attn": "auto"
            },
            "recents": []
        },
        "inference": {},
        "writing": {
            "default_strength": "full",
            "default_template": null,
            "additional_instructions": "",
            "protected_terms": [],
            "sampling": {"temperature": 0.0, "top_k": 1, "top_p": 1.0, "min_p": 0.0},
            "tasks": [],
            "templates": []
        },
        "chat": {
            "session_mode": "conversation",
            "sampling": {"temperature": 0.0, "top_k": 1, "top_p": 1.0, "min_p": 0.0}
        },
        "shortcuts": {"bindings": [
            {"id": "review", "binding": "F9", "mode": "panel", "task": "full"},
            {"id": "silent", "binding": "F10", "mode": "silent", "task": "spelling"},
            {"id": "rewrite", "binding": "Shift+F9", "mode": "panel", "task": "rewrite"}
        ]},
        "history": {"requested_enabled": false, "limit": 200},
        "diagnostics": {"redact_text": true, "content_recording": true},
        "migration": {}
    })
}

/// The runtime data root. Production: %LOCALAPPDATA%\Stet\V2. Development: the workspace
/// .runtime/p3-desktop, resolved from the running executable at runtime — never from the
/// build-time checkout path, which a clean-machine installer would inherit. STET_DATA_ROOT
/// overrides both for verification.
pub fn data_root() -> PathBuf {
    // The override is verification-only (contract §15): with STET_VERIFY unset, the
    // production/development root is chosen exactly as a normal launch chooses it.
    let verify = std::env::var("STET_VERIFY").ok().as_deref() == Some("1");
    resolve_root(
        verify
            .then(|| {
                std::env::var_os("STET_DATA_ROOT")
                    .filter(|value| !value.is_empty())
                    .map(PathBuf::from)
            })
            .flatten(),
        std::env::current_exe().ok().as_deref(),
        cfg!(debug_assertions),
        user_profile_base(),
    )
}

/// Platform base directory for per-user application data: `%LOCALAPPDATA%` on
/// Windows and `~/Library/Application Support` on macOS.
#[cfg(windows)]
fn user_profile_base() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
}

#[cfg(target_os = "macos")]
fn user_profile_base() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|home| {
        PathBuf::from(home)
            .join("Library")
            .join("Application Support")
    })
}

#[cfg(not(any(windows, target_os = "macos")))]
fn user_profile_base() -> Option<PathBuf> {
    None
}

fn resolve_root(
    override_path: Option<PathBuf>,
    executable: Option<&Path>,
    development: bool,
    local_app_data: Option<PathBuf>,
) -> PathBuf {
    if let Some(path) = override_path {
        return path;
    }
    if development && let Some(root) = executable.and_then(development_root) {
        return root;
    }
    profile_root(local_app_data)
}

#[cfg(debug_assertions)]
fn development_root(executable: &Path) -> Option<PathBuf> {
    let repo = executable.ancestors().find(|directory| {
        directory.join("crates").join("stet-desktop").is_dir()
            && directory.join("Cargo.toml").is_file()
    })?;
    Some(repo.join(".runtime").join("p3-desktop"))
}

/// Release builds never resolve a checkout path: production uses the per-user root only.
#[cfg(not(debug_assertions))]
fn development_root(_executable: &Path) -> Option<PathBuf> {
    None
}

fn profile_root(local_app_data: Option<PathBuf>) -> PathBuf {
    let base = local_app_data.unwrap_or_else(|| {
        #[cfg(windows)]
        {
            std::env::var_os("USERPROFILE")
                .map(|home| PathBuf::from(home).join("AppData").join("Local"))
                .unwrap_or_else(|| PathBuf::from("."))
        }
        #[cfg(not(windows))]
        {
            user_profile_base().unwrap_or_else(|| PathBuf::from("."))
        }
    });
    base.join("Stet").join("V2")
}

pub struct SettingsDocument {
    pub root: PathBuf,
    store: Store,
    spec: DocumentSpec,
    body: Value,
    saved_body: Value,
    write_blocked: Option<String>,
    settings_paths: Vec<String>,
    warning: Option<String>,
}

impl SettingsDocument {
    /// Open (or create) the document. A document this build cannot understand keeps its
    /// bytes; the defaults stay usable and nothing is executed.
    pub fn open(root: impl Into<PathBuf>) -> SettingsDocument {
        let root = root.into();
        let store = Store::new(&root);
        let spec = document_spec().expect("the static document specification is valid");
        let mut warning = None;
        let mut persist = false;
        let mut write_blocked = None;
        let mut body = match store.load_optional(&spec) {
            Ok(Some(loaded)) => {
                if let Some(surface) = loaded.warning {
                    warning = Some(surface.detail);
                }
                if let Err(detail) = validate_shapes(&loaded.body) {
                    write_blocked = Some(detail.clone());
                    warning = Some(format!(
                        "The settings document has a shape this build does not understand, so defaults are in use and the file was kept unchanged: {detail}"
                    ));
                    default_document()
                } else {
                    // Resolve the importer's exact row identity before defaults supply a
                    // fresh-install strength that would hide the imported selection.
                    let derived = loaded.body["writing"]["default_strength"]
                        .as_str()
                        .is_none()
                        .then(|| derive_strength(&loaded.body));
                    let mut body = merge_defaults(loaded.body);
                    if let Some(derived) = derived {
                        body["writing"]["default_strength"] = json!(derived);
                        persist = true;
                    }
                    body
                }
            }
            Ok(None) => {
                persist = true;
                let mut fresh = default_document();
                if let Some(paths) = legacy::load(&root) {
                    fresh["backend"]["executable"] = json!({
                        "path": paths.server.to_string_lossy(),
                        "unavailable": !paths.server.is_file()
                    });
                    // Write only the path leaves: replacing the whole object would drop the
                    // lifecycle defaults this build ships.
                    fresh["models"]["correction"]["path"] = json!(paths.model.to_string_lossy());
                    fresh["models"]["correction"]["unavailable"] = json!(!paths.model.is_file());
                    warning = Some(
                        "Imported the development server and model paths from settings.json; the old file was kept."
                            .into(),
                    );
                }
                fresh
            }
            Err(error) => {
                write_blocked = Some(error.to_string());
                warning = Some(format!(
                    "Settings could not be read; defaults are in use and the previous file was kept: {error}"
                ));
                default_document()
            }
        };
        body[VERSION_FIELD] = json!(SCHEMA_VERSION);
        let settings_paths = settable_paths();
        let mut document = SettingsDocument {
            root,
            store,
            spec,
            saved_body: body.clone(),
            write_blocked,
            body,
            settings_paths,
            warning,
        };
        if persist && let Err(error) = document.save() {
            document.warning = Some(match document.warning.take() {
                Some(existing) => format!("{existing} Settings were not written: {error}"),
                None => format!("Settings were not written: {error}"),
            });
        }
        document
    }

    pub fn view(&self) -> Value {
        let mut body = self.body.clone();
        if let Some(object) = body.as_object_mut() {
            object.remove("migration");
        }
        body
    }

    pub fn body(&self) -> &Value {
        &self.body
    }

    pub fn settings_paths(&self) -> &[String] {
        &self.settings_paths
    }

    pub fn readonly_paths(&self) -> Vec<String> {
        READONLY_PATHS
            .iter()
            .map(|path| (*path).to_owned())
            .collect()
    }

    pub fn warning(&self) -> Option<&str> {
        self.warning.as_deref()
    }

    pub fn write_blocked_reason(&self) -> Option<&str> {
        self.write_blocked.as_deref()
    }

    pub fn save(&mut self) -> Result<(), String> {
        if let Some(reason) = &self.write_blocked {
            self.body = self.saved_body.clone();
            return Err(format!(
                "Settings are read-only because the existing document could not be understood: {reason}. The file was preserved."
            ));
        }
        self.refresh_unavailable();
        let result = self
            .store
            .save(&self.spec, &self.body)
            .map(|_| ())
            .map_err(|error| error.to_string());
        if result.is_ok() {
            self.saved_body = self.body.clone();
        } else {
            self.body = self.saved_body.clone();
        }
        result
    }

    pub fn set(&mut self, path: &str, value: Value) -> Result<(), String> {
        if !self.settings_paths.iter().any(|known| known == path) {
            return Err(format!(
                "{path} is not a settable setting in this build; nothing was written."
            ));
        }
        let defaults = default_document();
        let expected = leaf(&defaults, path)
            .ok_or_else(|| format!("{path} is not part of the shipped settings schema."))?;
        let accepted_shape = match path {
            "backend.device" => matches!(value.as_str(), Some("auto" | "cpu" | "cuda")),
            "models.shared_hardware.flash_attn" => value.is_boolean() || value == "auto",
            "models.shared_hardware.gpu_layers" => {
                value.is_null() || value.as_u64().and_then(|n| u32::try_from(n).ok()).is_some()
            }
            "writing.sampling.temperature"
            | "writing.sampling.top_k"
            | "writing.sampling.top_p"
            | "writing.sampling.min_p"
            | "chat.sampling.temperature"
            | "chat.sampling.top_k"
            | "chat.sampling.top_p"
            | "chat.sampling.min_p" => value.is_null() || value.is_number(),
            "models.correction.idle_seconds" | "models.chat.idle_seconds" => value
                .as_u64()
                .is_some_and(|seconds| (MIN_IDLE_SECONDS..=MAX_IDLE_SECONDS).contains(&seconds)),
            _ => compatible(expected, &value),
        };
        if !accepted_shape {
            return Err(format!(
                "{path} keeps its {} shape; the requested value was refused.",
                kind(expected)
            ));
        }
        write_leaf(&mut self.body, path, value)?;
        self.save()
    }

    /// Apply a complete sampler in one profile transaction, with normal rollback.
    pub fn set_sampling(
        &mut self,
        scope: &str,
        temperature: f64,
        top_k: u64,
        top_p: f64,
        min_p: f64,
    ) -> Result<(), String> {
        if !matches!(scope, "writing" | "chat")
            || !temperature.is_finite()
            || !(0.0..=2.0).contains(&temperature)
            || !(1..=65_536).contains(&top_k)
            || !top_p.is_finite()
            || !(0.0..=1.0).contains(&top_p)
            || !min_p.is_finite()
            || !(0.0..=1.0).contains(&min_p)
        {
            return Err("Invalid sampling preset; nothing was written.".into());
        }
        for (key, value) in [
            ("temperature", json!(temperature)),
            ("top_k", json!(top_k)),
            ("top_p", json!(top_p)),
            ("min_p", json!(min_p)),
        ] {
            write_leaf(&mut self.body, &format!("{scope}.sampling.{key}"), value)?;
        }
        self.save()
    }

    pub fn reset_section(&mut self, section: &str) -> Result<(), String> {
        if !RESETTABLE_SECTIONS.contains(&section) {
            return Err(format!(
                "{section} cannot be reset in this pass; only general and shortcuts are resettable."
            ));
        }
        let startup = self.body["general"]["startup_requested"].clone();
        self.body[section] = default_document()[section].clone();
        if section == "general" {
            self.body["general"]["startup_requested"] = startup;
        }
        self.save()
    }

    pub fn string(&self, path: &str) -> Option<&str> {
        self.body
            .pointer(&format!("/{}", path.replace('.', "/")))
            .and_then(Value::as_str)
    }

    pub fn boolean(&self, path: &str) -> Option<bool> {
        self.body
            .pointer(&format!("/{}", path.replace('.', "/")))
            .and_then(Value::as_bool)
    }

    pub fn number(&self, path: &str) -> Option<f64> {
        self.body
            .pointer(&format!("/{}", path.replace('.', "/")))
            .and_then(Value::as_f64)
    }

    pub fn context_size(&self) -> Result<usize, String> {
        self.body["models"]["shared_hardware"]["context_size"].as_u64()
            .filter(|size| (1024..=1_048_576).contains(size))
            .map(|size| size as usize)
            .ok_or_else(|| "The requested context size must be an integer between 1024 and 1048576 tokens; nothing was clamped.".into())
    }

    pub fn backend_executable(&self) -> Option<String> {
        self.body["backend"]["executable"]["path"]
            .as_str()
            .filter(|path| !path.is_empty())
            .map(str::to_owned)
    }

    /// The V2 shared device choice. Imported `backend.preference` is provenance and is never
    /// read here. Only a missing leaf gets the default Auto: a present non-text shape is
    /// preserved and refused instead of silently launching Auto.
    pub fn backend_device(&self) -> Result<&str, String> {
        self.body["backend"]["device"]
            .as_str()
            .ok_or_else(|| {
                "The stored backend device is not a text value. It was preserved; choose Auto, CPU or CUDA."
                    .into()
            })
    }

    pub fn correction_path(&self) -> Option<String> {
        self.body["models"]["correction"]["path"]
            .as_str()
            .filter(|path| !path.is_empty())
            .map(str::to_owned)
    }

    pub fn chat_path(&self) -> Option<String> {
        self.body["models"]["chat"]["path"]
            .as_str()
            .filter(|path| !path.is_empty())
            .map(str::to_owned)
    }

    /// Whether the correction model loads when Stet starts. `false` is not "disabled": the
    /// first capture loads it through the existing load-on-capture path.
    pub fn correction_autoload(&self) -> bool {
        self.body["models"]["correction"]["autoload"]
            .as_bool()
            .unwrap_or(true)
    }

    /// Whether a loaded scope is held between runs instead of released when idle.
    pub fn keep_loaded(&self, scope: &str) -> bool {
        let default = scope == "correction";
        self.body["models"][scope]["keep_loaded"]
            .as_bool()
            .unwrap_or(default)
    }

    /// The idle period in whole seconds, clamped into the accepted range. The scheduler reads
    /// through here so an imported value outside the range cannot unload instantly; new writes
    /// are validated instead of clamped.
    pub fn idle_seconds(&self, scope: &str) -> u64 {
        let default = if scope == "correction" { 300 } else { 60 };
        self.body["models"][scope]["idle_seconds"]
            .as_u64()
            .map(|seconds| seconds.clamp(MIN_IDLE_SECONDS, MAX_IDLE_SECONDS))
            .unwrap_or(default)
    }

    /// Write a model path in place. Replacing the whole scope object would drop the lifecycle
    /// leaves (`autoload`, `keep_loaded`, `idle_seconds`) stored beside it.
    fn write_model_path(&mut self, scope: &str, path: Option<&Path>) {
        self.body["models"][scope]["path"] = match path {
            Some(path) => json!(path.to_string_lossy()),
            None => Value::Null,
        };
        self.body["models"][scope]["unavailable"] = json!(path.is_some_and(|path| !path.is_file()));
    }

    pub fn set_paths(&mut self, server: &Path, model: &Path) -> Result<(), String> {
        if !server.is_file() || !model.is_file() {
            return Err("The selected server and model must both be existing files.".into());
        }
        self.body["backend"]["executable"] = path_leaf(&server.to_string_lossy());
        self.write_model_path("correction", Some(model));
        self.remember_recent(model);
        self.save()
    }

    /// A single-path server picker write. The path leaves are dedicated-action leaves (contract
    /// §14 G3), so settings_set refuses them; the pickers use this setter instead. Validation
    /// happens before any mutation, so a refusal cannot leave a half-written document.
    pub fn set_backend_path(&mut self, path: &Path) -> Result<(), String> {
        if !path.is_file() {
            return Err("The selected server must be an existing file.".into());
        }
        self.body["backend"]["executable"] = path_leaf(&path.to_string_lossy());
        self.save()
    }

    /// A single-path correction model picker write. It updates the path leaves in place and
    /// remembers the model as recent, preserving the lifecycle settings stored in the scope.
    pub fn set_correction_path(&mut self, path: &Path) -> Result<(), String> {
        if !path.is_file() {
            return Err("The selected model must be an existing file.".into());
        }
        self.write_model_path("correction", Some(path));
        self.remember_recent(path);
        self.save()
    }

    /// null inherits the correction model.
    pub fn set_chat_model(&mut self, path: Option<&Path>) -> Result<(), String> {
        if let Some(path) = path
            && !path.is_file()
        {
            return Err("The selected chat model must be an existing file.".into());
        }
        self.write_model_path("chat", path);
        if let Some(path) = path {
            self.remember_recent(path);
        }
        self.save()
    }

    pub fn use_recent(&mut self, path: &str, kind: &str) -> Result<(), String> {
        let candidate = Path::new(path);
        if !candidate.is_file() {
            return Err("That recent model file is no longer present.".into());
        }
        let scope = if kind == "chat" { "chat" } else { "correction" };
        self.write_model_path(scope, Some(candidate));
        self.save()
    }

    pub fn recents(&self) -> Vec<Value> {
        self.body["models"]["recents"]
            .as_array()
            .cloned()
            .unwrap_or_default()
    }

    pub fn remember_recent(&mut self, path: &Path) {
        let text = path.to_string_lossy().into_owned();
        let mut recents: Vec<Value> = self
            .recents()
            .into_iter()
            .filter(|entry| entry["path"].as_str() != Some(text.as_str()))
            .collect();
        recents.insert(0, json!({"path": text, "unavailable": !path.is_file()}));
        recents.truncate(10);
        self.body["models"]["recents"] = Value::Array(recents);
    }

    pub fn protected_terms(&self) -> Vec<String> {
        self.body["writing"]["protected_terms"]
            .as_array()
            .map(|terms| {
                terms
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn set_protected_terms(&mut self, terms: Vec<String>) -> Result<(), String> {
        self.body["writing"]["protected_terms"] = json!(terms);
        self.save()
    }

    pub fn bindings(&self) -> Vec<Value> {
        self.body["shortcuts"]["bindings"]
            .as_array()
            .cloned()
            .unwrap_or_default()
    }

    pub fn set_bindings(&mut self, bindings: Vec<Value>) -> Result<(), String> {
        self.body["shortcuts"]["bindings"] = Value::Array(bindings);
        self.save()
    }

    pub fn tasks(&self) -> Vec<Value> {
        self.body["writing"]["tasks"]
            .as_array()
            .cloned()
            .unwrap_or_default()
    }

    pub fn templates(&self) -> Vec<Value> {
        self.body["writing"]["templates"]
            .as_array()
            .cloned()
            .unwrap_or_default()
    }

    pub fn set_tasks(&mut self, tasks: Vec<Value>) -> Result<(), String> {
        self.body["writing"]["tasks"] = Value::Array(tasks);
        self.save()
    }

    pub fn set_templates(&mut self, templates: Vec<Value>) -> Result<(), String> {
        self.body["writing"]["templates"] = Value::Array(templates);
        self.save()
    }

    pub fn default_strength(&self) -> String {
        self.body["writing"]["default_strength"]
            .as_str()
            .filter(|id| !id.is_empty())
            .unwrap_or("full")
            .to_owned()
    }

    pub fn default_template(&self) -> Option<String> {
        self.body["writing"]["default_template"]
            .as_str()
            .filter(|id| !id.is_empty())
            .map(str::to_owned)
    }

    /// dedicated history consent writer (history_enable is the only path).
    pub fn set_history_requested(&mut self, enabled: bool) -> Result<(), String> {
        self.body["history"]["requested_enabled"] = Value::Bool(enabled);
        self.save()
    }

    pub fn set_diagnostic_recording(&mut self, enabled: bool) -> Result<(), String> {
        self.body["diagnostics"]["content_recording"] = Value::Bool(enabled);
        self.save()
    }

    /// dedicated chat mode writer (chat_mode_set is the only path).
    pub fn set_chat_session_mode(&mut self, conversation: bool) -> Result<(), String> {
        self.body["chat"]["session_mode"] = json!(if conversation {
            "conversation"
        } else {
            "single"
        });
        self.save()
    }

    pub fn set_strength(&mut self, id: &str) -> Result<(), String> {
        self.body["writing"]["default_strength"] = json!(id);
        // Selecting a strength also leaves template mode. Publish both leaves in
        // one transaction so a failed second write cannot leave an active proof
        // paired with a partially changed selection.
        self.body["writing"]["default_template"] = Value::Null;
        self.save()
    }

    pub fn set_template(&mut self, id: Option<&str>) -> Result<(), String> {
        self.body["writing"]["default_template"] = id.map(Value::from).unwrap_or(Value::Null);
        self.save()
    }

    fn refresh_unavailable(&mut self) {
        for (pointer, value) in [
            ("/backend/executable", self.backend_executable()),
            ("/models/correction", self.correction_path()),
            ("/models/chat", self.chat_path()),
        ] {
            let unavailable = value
                .as_deref()
                .is_none_or(|path| !Path::new(path).is_file());
            if let Some(object) = self
                .body
                .pointer_mut(pointer)
                .and_then(Value::as_object_mut)
            {
                object.insert("unavailable".to_owned(), Value::Bool(unavailable));
            }
        }
        if let Some(recents) = self.body["models"]["recents"].as_array_mut() {
            for entry in recents {
                let unavailable = entry["path"]
                    .as_str()
                    .is_none_or(|path| !Path::new(path).is_file());
                entry["unavailable"] = Value::Bool(unavailable);
            }
        }
    }

    /// The owner's additional instruction, trimmed; empty means no addition.
    pub fn additional_instructions(&self) -> String {
        self.body["writing"]["additional_instructions"]
            .as_str()
            .unwrap_or_default()
            .trim()
            .to_owned()
    }

    /// All four sampling leaves for one scope, with the reviewed defaults filled in.
    /// The engine receives only the values that differ from those defaults, so an
    /// untouched profile sends exactly the previous request bytes.
    pub fn sampling_leaves(&self, scope: &str) -> (f64, u64, f64, f64) {
        let section = if scope == "chat" { "chat" } else { "writing" };
        (
            self.number(&format!("{section}.sampling.temperature"))
                .unwrap_or(0.0),
            self.number(&format!("{section}.sampling.top_k"))
                .map(|value| {
                    if value.fract() == 0.0 && (1.0..=65_536.0).contains(&value) {
                        value as u64
                    } else {
                        0
                    }
                })
                .unwrap_or(1),
            self.number(&format!("{section}.sampling.top_p"))
                .unwrap_or(1.0),
            self.number(&format!("{section}.sampling.min_p"))
                .unwrap_or(0.0),
        )
    }
}

/// The importer's single path leaf shape (contract §14 G13): an object, never a bare string.
fn path_leaf(path: &str) -> Value {
    json!({"path": path, "unavailable": false})
}

fn document_spec() -> Result<DocumentSpec, String> {
    let schema = Schema::current_only(SCHEMA_VERSION).map_err(|error| error.to_string())?;
    DocumentSpec::new(DOCUMENT, schema).map_err(|error| error.to_string())
}

/// A document whose structural shapes disagree with the frozen schema is refused rather
/// than coerced: paths are object shapes, never invented.
fn validate_shapes(body: &Value) -> Result<(), String> {
    let object = body.as_object().ok_or("the document is not an object")?;
    if object.get(VERSION_FIELD).and_then(Value::as_u64) != Some(SCHEMA_VERSION as u64) {
        return Err("the document does not declare schema 1".into());
    }
    if let Some(provenance) = body.pointer("/writing/default_task") {
        let provenance = provenance
            .as_object()
            .ok_or("writing.default_task is not import provenance")?;
        for field in ["resolved", "v1_value", "value"] {
            if provenance
                .get(field)
                .is_some_and(|value| !value.is_null() && !value.is_string())
            {
                return Err(format!("writing.default_task.{field} is not text or none"));
            }
        }
    }
    fn walk(value: &Value, expected: &Value, path: &str) -> Result<(), String> {
        // A future/imported device shape is preserved for the UI to refuse; it is never
        // coerced to Auto and never launches anything.
        if path == "backend.device" {
            return Ok(());
        }
        if path == "models.shared_hardware.flash_attn" && !value.is_object() {
            return if value.is_boolean() || value == "auto" {
                Ok(())
            } else {
                Err(format!("{path} is not Auto, On or Off"))
            };
        }
        if matches!(
            path,
            "models.shared_hardware.gpu_layers" | "models.shared_hardware.flash_attn"
        ) && value.is_object()
            && value.get("v1_value").is_some()
        {
            let original = &value["v1_value"];
            return if (path.ends_with("gpu_layers") && original.is_number())
                || (path.ends_with("flash_attn") && original.is_boolean())
            {
                Ok(())
            } else {
                Err(format!("{path} has invalid import provenance"))
            };
        }
        match expected {
            Value::Object(defaults) => {
                let actual = value
                    .as_object()
                    .ok_or_else(|| format!("{path} is not an object"))?;
                for (key, expected) in defaults {
                    if let Some(value) = actual.get(key) {
                        walk(
                            value,
                            expected,
                            &if path.is_empty() {
                                key.clone()
                            } else {
                                format!("{path}.{key}")
                            },
                        )?;
                    }
                }
            }
            Value::Array(_) => {
                let entries = value
                    .as_array()
                    .ok_or_else(|| format!("{path} is not a list"))?;
                for entry in entries {
                    if path == "writing.protected_terms" {
                        if !entry.is_string() {
                            return Err(format!("{path} contains a non-text term"));
                        }
                    } else {
                        let row = entry
                            .as_object()
                            .ok_or_else(|| format!("{path} contains a non-object row"))?;
                        for field in [
                            "id",
                            "name",
                            "prompt",
                            "instructions",
                            "binding",
                            "shortcut",
                            "mode",
                            "task",
                            "taskId",
                        ] {
                            if row.get(field).is_some_and(|value| !value.is_string()) {
                                return Err(format!("{path}.{field} is not text"));
                            }
                        }
                        if row.get("enabled").is_some_and(|value| !value.is_boolean()) {
                            return Err(format!("{path}.enabled is not a boolean"));
                        }
                        if row
                            .get("generation_control")
                            .is_some_and(|value| !value.is_object())
                        {
                            return Err(format!("{path}.generation_control is not an object"));
                        }
                        if path == "models.recents" {
                            if row
                                .get("path")
                                .is_some_and(|value| !value.is_null() && !value.is_string())
                            {
                                return Err(format!("{path}.path is not text or none"));
                            }
                            if row
                                .get("unavailable")
                                .is_some_and(|value| !value.is_boolean())
                            {
                                return Err(format!("{path}.unavailable is not a boolean"));
                            }
                        }
                    }
                }
            }
            Value::Null if path == "models.shared_hardware.gpu_layers" => {
                if !value.is_null() && value.as_u64().and_then(|n| u32::try_from(n).ok()).is_none()
                {
                    return Err(format!("{path} is not a non-negative integer or none"));
                }
            }
            _ if matches!(
                path,
                "models.correction.idle_seconds" | "models.chat.idle_seconds"
            ) =>
            {
                if value.as_u64().is_none() {
                    return Err(format!("{path} is not a non-negative integer"));
                }
            }
            _ if matches!(
                path,
                "writing.sampling.temperature"
                    | "writing.sampling.top_k"
                    | "writing.sampling.top_p"
                    | "writing.sampling.min_p"
                    | "chat.sampling.temperature"
                    | "chat.sampling.top_k"
                    | "chat.sampling.top_p"
                    | "chat.sampling.min_p"
            ) =>
            {
                if !value.is_null() && !value.is_number() {
                    return Err(format!("{path} is not a number or none"));
                }
            }
            _ if !compatible(expected, value) => {
                return Err(format!("{path} has an unsupported value shape"));
            }
            _ => {}
        }
        Ok(())
    }
    walk(body, &default_document(), "")
}

fn derive_strength(body: &Value) -> String {
    let resolved = body["writing"]["default_task"]["resolved"]
        .as_str()
        .unwrap_or_default();
    if body["writing"]["tasks"]
        .as_array()
        .is_some_and(|rows| rows.iter().any(|row| row["id"].as_str() == Some(resolved)))
    {
        return resolved.to_owned();
    }
    match resolved {
        "spelling" | "spelling_only" => "spelling",
        "rewrite" | "rewrite_polish" => "rewrite",
        _ => "full",
    }
    .to_owned()
}

fn merge_defaults(mut body: Value) -> Value {
    let defaults = default_document();
    merge(&mut body, &defaults);
    body
}

fn merge(target: &mut Value, defaults: &Value) {
    if let (Some(target), Some(defaults)) = (target.as_object_mut(), defaults.as_object()) {
        for (key, value) in defaults {
            match target.get_mut(key) {
                Some(existing) => merge(existing, value),
                None => {
                    target.insert(key.clone(), value.clone());
                }
            }
        }
    }
}

fn leaf<'a>(body: &'a Value, path: &str) -> Option<&'a Value> {
    body.pointer(&format!("/{}", path.replace('.', "/")))
}

fn write_leaf(body: &mut Value, path: &str, value: Value) -> Result<(), String> {
    let mut parts = path.split('.');
    let Some(last) = parts.next_back() else {
        return Err("Empty settings path.".into());
    };
    let mut current = body;
    for part in parts {
        let Some(object) = current.as_object_mut() else {
            return Err(format!("{path} does not address a settings object."));
        };
        current = object
            .entry(part)
            .or_insert_with(|| Value::Object(Map::new()));
    }
    let Some(object) = current.as_object_mut() else {
        return Err(format!("{path} does not address a settings object."));
    };
    object.insert(last.to_owned(), value);
    Ok(())
}

fn kind(value: &Value) -> &'static str {
    match value {
        Value::Null => "text or none",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "text",
        Value::Array(_) => "list",
        Value::Object(_) => "object",
    }
}

fn compatible(expected: &Value, value: &Value) -> bool {
    match expected {
        Value::Null => value.is_null() || value.is_string(),
        _ => std::mem::discriminant(expected) == std::mem::discriminant(value),
    }
}

/// Every leaf this build accepts through settings_set.
fn settable_paths() -> Vec<String> {
    fn walk(value: &Value, prefix: &str, out: &mut Vec<String>) {
        match value {
            Value::Object(object) => {
                for (key, value) in object {
                    let path = if prefix.is_empty() {
                        key.clone()
                    } else {
                        format!("{prefix}.{key}")
                    };
                    walk(value, &path, out);
                }
            }
            Value::Array(_) => {}
            _ => out.push(prefix.to_owned()),
        }
    }
    let mut paths = Vec::new();
    let defaults = default_document();
    for (key, value) in defaults.as_object().expect("object document") {
        if matches!(
            key.as_str(),
            "schema" | "migration" | "shortcuts" | "writing" | "models" | "backend"
        ) {
            continue;
        }
        walk(value, key, &mut paths);
    }
    // Dedicated actions own these; settings_set refuses them (contract §14 G16).
    paths.push("backend.device".into());
    paths.push("models.shared_hardware.context_size".into());
    paths.push("models.shared_hardware.gpu_layers".into());
    paths.push("models.shared_hardware.flash_attn".into());
    // Model lifecycle leaves. `autoload` is correction-only: Chat is always lazy.
    paths.push("models.correction.autoload".into());
    paths.push("models.correction.keep_loaded".into());
    paths.push("models.correction.idle_seconds".into());
    paths.push("models.chat.keep_loaded".into());
    paths.push("models.chat.idle_seconds".into());
    for (key, value) in defaults["writing"].as_object().expect("writing section") {
        if matches!(key.as_str(), "tasks" | "templates" | "protected_terms") {
            continue;
        }
        walk(value, &format!("writing.{key}"), &mut paths);
    }
    const DEDICATED_ACTIONS: [&str; 6] = [
        "history.requested_enabled",
        "diagnostics.content_recording",
        "chat.session_mode",
        "backend.executable.path",
        "models.correction.path",
        "models.chat.path",
    ];
    paths.retain(|path| {
        !READONLY_PATHS.contains(&path.as_str())
            && !DEDICATED_PATHS.contains(&path.as_str())
            && !DEDICATED_ACTIONS.contains(&path.as_str())
    });
    paths.sort();
    paths.dedup();
    paths
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagnostic_text_redaction_defaults_on_and_is_a_persisted_boolean() {
        let root = fixture("diagnostic-redaction");
        let mut settings = SettingsDocument::open(&root);
        assert_eq!(settings.boolean("diagnostics.redact_text"), Some(true));
        settings
            .set("diagnostics.redact_text", json!(false))
            .unwrap();
        assert_eq!(
            SettingsDocument::open(&root).boolean("diagnostics.redact_text"),
            Some(false)
        );
        assert!(
            settings
                .set("diagnostics.redact_text", json!("false"))
                .is_err()
        );
    }

    fn fixture(name: &str) -> PathBuf {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("stet-settings-{name}-{stamp}"));
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn unreadable_or_unknown_settings_remain_read_only_after_a_user_edit() {
        for bytes in [
            br#"{"schema":999,"future":"preserve me"}"#.as_slice(),
            br#"{"schema":1,"backend":{"executable":"invalid shape"}}"#.as_slice(),
            br#"{"schema":1,"writing":{"default_task":"invalid provenance"}}"#.as_slice(),
            b"{broken".as_slice(),
        ] {
            let root = fixture("read-only");
            let path = root.join(DOCUMENT);
            std::fs::write(&path, bytes).unwrap();
            let mut document = SettingsDocument::open(&root);
            let before = document.body().clone();
            assert!(document.set("general.show_welcome", json!(false)).is_err());
            assert_eq!(std::fs::read(&path).unwrap(), bytes);
            assert_eq!(document.body(), &before);
        }
    }

    #[test]
    fn a_failed_save_restores_the_last_saved_settings_in_memory() {
        let root = fixture("save-failure");
        let mut document = SettingsDocument::open(&root);
        let before = document.body().clone();
        let preserved = root.with_extension("preserved");
        std::fs::rename(&root, &preserved).unwrap();
        std::fs::write(&root, b"not a directory").unwrap();
        assert!(document.set("general.show_welcome", json!(false)).is_err());
        assert_eq!(document.body(), &before);
        let stored: Value =
            serde_json::from_slice(&std::fs::read(preserved.join(DOCUMENT)).unwrap()).unwrap();
        assert_eq!(stored, before);
    }

    #[test]
    fn selecting_a_strength_changes_both_selection_leaves_atomically() {
        let root = fixture("strength-transaction");
        let mut document = SettingsDocument::open(&root);
        document.set_template(Some("professional")).unwrap();
        document.set_strength("spelling").unwrap();
        assert_eq!(document.default_strength(), "spelling");
        assert_eq!(document.default_template(), None);
        let reopened = SettingsDocument::open(&root);
        assert_eq!(reopened.default_strength(), "spelling");
        assert_eq!(reopened.default_template(), None);

        document.set_template(Some("dictation")).unwrap();
        let before = document.body().clone();
        let preserved = root.with_extension("preserved");
        std::fs::rename(&root, &preserved).unwrap();
        std::fs::write(&root, b"not a directory").unwrap();
        assert!(document.set_strength("rewrite").is_err());
        assert_eq!(document.body(), &before);
        let stored: Value =
            serde_json::from_slice(&std::fs::read(preserved.join(DOCUMENT)).unwrap()).unwrap();
        assert_eq!(stored, before);
    }

    #[test]
    fn a_fresh_profile_writes_the_default_document_once() {
        let root = fixture("fresh");
        let document = SettingsDocument::open(&root);
        let path = root.join(DOCUMENT);
        assert!(path.is_file(), "config.v2.json is written on first run");
        let stored: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(stored["schema"], 1);
        assert_eq!(stored["writing"]["default_strength"], "full");
        let reopened = SettingsDocument::open(&root);
        assert_eq!(reopened.body(), document.body());
        assert!(reopened.view().get("migration").is_none());
    }

    #[test]
    fn backend_device_is_a_validated_v2_leaf_separate_from_import_provenance() {
        let root = fixture("backend-device");
        std::fs::write(
            root.join(DOCUMENT),
            serde_json::to_vec(&json!({
                "schema":1,
                "backend":{
                    "device":"cuda",
                    "preference":{"requested":"metal","active_on_this_platform":false,"detail":"inert"}
                }
            }))
            .unwrap(),
        )
        .unwrap();
        let mut document = SettingsDocument::open(&root);
        assert_eq!(document.backend_device().unwrap(), "cuda");
        assert_eq!(
            document.body()["backend"]["preference"]["requested"],
            "metal",
            "imported provenance is kept separate"
        );
        assert!(
            document.set("backend.device", json!("vulkan")).is_err(),
            "unknown V2 device values are refused at the write boundary"
        );
        document.set("backend.device", json!("cpu")).unwrap();
        assert_eq!(
            SettingsDocument::open(&root).backend_device().unwrap(),
            "cpu"
        );
        assert_eq!(
            document.body()["backend"]["preference"]["requested"],
            "metal"
        );
    }

    #[test]
    fn a_legacy_settings_document_seeds_paths_once_and_is_never_deleted() {
        let root = fixture("legacy");
        let legacy_path = root.join(legacy::LEGACY_FILE);
        std::fs::write(
            &legacy_path,
            br#"{"schema":1,"server":"C:\\tools\\llama-server.exe","model":"C:\\models\\a.gguf"}"#,
        )
        .unwrap();
        let document = SettingsDocument::open(&root);
        assert_eq!(
            document.backend_executable().as_deref(),
            Some("C:\\tools\\llama-server.exe")
        );
        assert_eq!(
            document.correction_path().as_deref(),
            Some("C:\\models\\a.gguf")
        );
        assert!(legacy_path.is_file(), "the old settings file is retained");
        let stored: Value =
            serde_json::from_slice(&std::fs::read(root.join(DOCUMENT)).unwrap()).unwrap();
        assert_eq!(stored["backend"]["executable"]["unavailable"], true);
    }

    #[test]
    fn set_accepts_only_published_leaves_and_refuses_type_changes() {
        let root = fixture("set");
        let mut document = SettingsDocument::open(&root);
        for path in [
            "general.show_welcome",
            "general.startup_requested",
            "models.shared_hardware.context_size",
            "writing.sampling.temperature",
        ] {
            assert!(
                document.settings_paths().iter().any(|known| known == path),
                "{path} must be settable"
            );
        }
        // Dedicated actions own the path/consent/mode/selection leaves (contract §14 G16).
        for dedicated in [
            "models.correction.path",
            "models.chat.path",
            "backend.executable.path",
            "history.requested_enabled",
            "chat.session_mode",
        ] {
            assert!(
                !document
                    .settings_paths()
                    .iter()
                    .any(|known| known == dedicated),
                "{dedicated} must not be settable through settings_set"
            );
        }
        for excluded in [
            "writing.default_strength",
            "writing.default_template",
            "writing.default_task",
            "writing.protected_terms",
            "writing.tasks",
            "shortcuts.bindings",
            "history.limit",
            "models.shared_hardware.parallel",
            "inference.cache_prompt",
            "migration.import_id",
        ] {
            assert!(
                document.set(excluded, json!(true)).is_err(),
                "{excluded} must not be settable"
            );
        }
        document.set("general.show_welcome", json!(false)).unwrap();
        assert!(document.set("general.show_welcome", json!("yes")).is_err());
        assert!(document.set("models.correction.path", json!(null)).is_err());
    }

    #[test]
    fn only_general_and_shortcuts_can_be_reset() {
        let root = fixture("reset");
        let mut document = SettingsDocument::open(&root);
        document
            .set("writing.sampling.temperature", json!(0.7))
            .unwrap();
        for section in ["writing", "migration", "history", "backend", "models"] {
            assert!(document.reset_section(section).is_err());
        }
        assert!(document.reset_section("general").is_ok());
        assert!(document.reset_section("shortcuts").is_ok());
        assert_eq!(document.number("writing.sampling.temperature"), Some(0.7));
    }

    #[test]
    fn sampling_null_roundtrips_cleanly_across_reopen() {
        let root = fixture("sampling-null");
        let mut document = SettingsDocument::open(&root);
        document
            .set("writing.sampling.temperature", Value::Null)
            .unwrap();
        document.set("chat.sampling.top_k", Value::Null).unwrap();
        let reopened = SettingsDocument::open(&root);
        assert!(
            reopened.warning().is_none(),
            "null sampling must not block settings on reopen: {:?}",
            reopened.warning()
        );
        assert_eq!(reopened.number("writing.sampling.temperature"), None);
        assert_eq!(reopened.sampling_leaves("writing").0, 0.0);
        assert_eq!(reopened.sampling_leaves("chat").1, 1);
    }

    #[test]
    fn selections_are_strings_and_imported_provenance_is_read_only() {
        let root = fixture("selections");
        std::fs::write(
            root.join(DOCUMENT),
            br#"{"schema":1,"writing":{"default_task":{"v1_value":"full_correction","resolved":"full"}}}"#,
        )
        .unwrap();
        let mut document = SettingsDocument::open(&root);
        assert_eq!(document.default_strength(), "full");
        document.set_strength("rewrite").unwrap();
        document.set_template(Some("notes")).unwrap();
        let stored: Value =
            serde_json::from_slice(&std::fs::read(root.join(DOCUMENT)).unwrap()).unwrap();
        assert_eq!(stored["writing"]["default_strength"], "rewrite");
        assert_eq!(stored["writing"]["default_template"], "notes");
        assert_eq!(stored["writing"]["default_task"]["resolved"], "full");
    }

    #[test]
    fn imported_resolved_rows_win_before_defaults_without_replacing_their_bodies() {
        for id in [
            "spelling_only",
            "full_correction",
            "rewrite_polish",
            "custom-my-style",
        ] {
            let root = fixture("import-selection");
            let row = json!({"id":id, "name":"Full Correction", "prompt":"  My ORIGINAL body.\r\nKeep it.  ",
                "builtin_class":"old_version", "enabled":true});
            let body = json!({"schema":1, "writing":{"tasks":[row.clone()],
                "default_task":{"v1_value":"Full Correction","resolved":id}}});
            std::fs::write(root.join(DOCUMENT), serde_json::to_vec(&body).unwrap()).unwrap();
            let mut document = SettingsDocument::open(&root);
            assert_eq!(document.default_strength(), id);
            assert_eq!(document.tasks(), vec![row.clone()]);
            assert_eq!(SettingsDocument::open(&root).default_strength(), id);
            document.set_strength("rewrite").unwrap();
            let reopened = SettingsDocument::open(&root);
            assert_eq!(
                reopened.default_strength(),
                "rewrite",
                "later V2 selection wins over provenance"
            );
            assert_eq!(reopened.tasks(), vec![row]);
        }
    }

    #[test]
    fn malformed_known_section_shapes_are_read_only_and_never_panic_or_change_bytes() {
        for pointer in [
            "/writing",
            "/models",
            "/chat",
            "/shortcuts",
            "/backend",
            "/general",
            "/writing/sampling",
            "/writing/tasks",
            "/writing/protected_terms",
            "/models/recents",
            "/shortcuts/bindings",
            "/chat/sampling",
            "/models/correction/path",
            "/general/show_welcome",
        ] {
            let root = fixture("malformed-section");
            let mut body = default_document();
            *body.pointer_mut(pointer).unwrap() = json!("wrong shape");
            if pointer == "/models/correction/path" {
                *body.pointer_mut(pointer).unwrap() = json!({"bad":true});
            }
            let bytes = serde_json::to_vec(&body).unwrap();
            std::fs::write(root.join(DOCUMENT), &bytes).unwrap();
            let mut document = SettingsDocument::open(&root);
            assert!(document.warning().is_some(), "{pointer}");
            assert!(
                document.set("general.show_welcome", json!(false)).is_err(),
                "{pointer}"
            );
            assert_eq!(
                std::fs::read(root.join(DOCUMENT)).unwrap(),
                bytes,
                "{pointer}"
            );
        }
        for (pointer, value) in [
            ("/models/recents", json!(["bad row"])),
            ("/writing/tasks", json!([null])),
            ("/writing/protected_terms", json!([1])),
        ] {
            let root = fixture("malformed-row");
            let mut body = default_document();
            *body.pointer_mut(pointer).unwrap() = value;
            let bytes = serde_json::to_vec(&body).unwrap();
            std::fs::write(root.join(DOCUMENT), &bytes).unwrap();
            let mut document = SettingsDocument::open(&root);
            assert!(document.set("general.show_welcome", json!(false)).is_err());
            assert_eq!(std::fs::read(root.join(DOCUMENT)).unwrap(), bytes);
        }
    }

    #[test]
    fn imported_hardware_provenance_remains_readable_and_preserved() {
        let root = fixture("hardware-provenance");
        let hardware = json!({"gpu_layers":{"v1_value":999,"effective":"auto"},
            "flash_attn":{"v1_value":true,"requested":"auto"}});
        let body = json!({"schema":1,"models":{"shared_hardware":hardware}});
        std::fs::write(root.join(DOCUMENT), serde_json::to_vec(&body).unwrap()).unwrap();
        let document = SettingsDocument::open(&root);
        assert_eq!(
            document.body()["models"]["shared_hardware"]["gpu_layers"],
            hardware["gpu_layers"]
        );
        assert_eq!(
            document.body()["models"]["shared_hardware"]["flash_attn"],
            hardware["flash_attn"]
        );
        assert!(document.warning().is_none());
    }

    #[test]
    fn path_shapes_are_objects_with_recomputed_availability() {
        let root = fixture("paths");
        let mut document = SettingsDocument::open(&root);
        let server = root.join("server.exe");
        let model = root.join("model.gguf");
        std::fs::write(&server, b"x").unwrap();
        std::fs::write(&model, b"y").unwrap();
        document.set_paths(&server, &model).unwrap();
        assert_eq!(
            document.backend_executable(),
            Some(server.to_string_lossy().into_owned())
        );
        let stored: Value =
            serde_json::from_slice(&std::fs::read(root.join(DOCUMENT)).unwrap()).unwrap();
        assert_eq!(stored["backend"]["executable"]["unavailable"], false);
        assert_eq!(stored["models"]["recents"][0]["unavailable"], false);
        assert!(
            document
                .set_chat_model(Some(&root.join("missing.gguf")))
                .is_err()
        );
    }

    #[test]
    fn single_path_pickers_write_importer_shaped_paths_and_refuse_missing_files() {
        let root = fixture("single-path");
        let mut document = SettingsDocument::open(&root);
        let server = root.join("llama-server.exe");
        let model = root.join("picked.gguf");
        std::fs::write(&server, b"x").unwrap();
        std::fs::write(&model, b"y").unwrap();

        document.set_backend_path(&server).unwrap();
        assert_eq!(
            document.backend_executable(),
            Some(server.to_string_lossy().into_owned())
        );
        document.set_correction_path(&model).unwrap();
        assert_eq!(
            document.correction_path(),
            Some(model.to_string_lossy().into_owned())
        );
        assert_eq!(
            document.recents()[0]["path"].as_str(),
            Some(model.to_string_lossy().as_ref()),
            "a picked model is remembered as a recent"
        );

        // The persisted shapes are the importer's objects, not bare strings (contract §14 G13).
        let stored: Value =
            serde_json::from_slice(&std::fs::read(root.join(DOCUMENT)).unwrap()).unwrap();
        assert_eq!(
            stored["backend"]["executable"]["path"].as_str(),
            Some(server.to_string_lossy().as_ref())
        );
        assert_eq!(stored["backend"]["executable"]["unavailable"], false);
        assert_eq!(
            stored["models"]["correction"]["path"].as_str(),
            Some(model.to_string_lossy().as_ref())
        );
        assert_eq!(stored["models"]["correction"]["unavailable"], false);
        assert_eq!(stored["models"]["recents"][0]["unavailable"], false);

        // Lifecycle leaves live beside the path and survive every path writer. Replacing the
        // whole scope object (the old behaviour) silently reset the owner's choices.
        assert_eq!(stored["models"]["correction"]["autoload"], true);
        assert_eq!(stored["models"]["correction"]["keep_loaded"], true);
        assert_eq!(stored["models"]["correction"]["idle_seconds"], 300);
        document
            .set("models.correction.autoload", json!(false))
            .unwrap();
        document
            .set("models.correction.idle_seconds", json!(60))
            .unwrap();
        document.set_paths(&server, &model).unwrap();
        let stored: Value =
            serde_json::from_slice(&std::fs::read(root.join(DOCUMENT)).unwrap()).unwrap();
        assert_eq!(stored["models"]["correction"]["autoload"], false);
        assert_eq!(stored["models"]["correction"]["keep_loaded"], true);
        assert_eq!(stored["models"]["correction"]["idle_seconds"], 60);
        assert!(!document.correction_autoload());
        assert_eq!(document.idle_seconds("correction"), 60);
        // An out-of-range period is refused on write, never clamped into a surprising value.
        let before = document.body().clone();
        for refused in [
            json!(0),
            json!(MIN_IDLE_SECONDS - 1),
            json!(MAX_IDLE_SECONDS + 1),
        ] {
            assert!(
                document
                    .set("models.correction.idle_seconds", refused)
                    .is_err()
            );
        }
        assert_eq!(document.body(), &before);

        // A path that is not an existing file is refused and changes nothing.
        let before = document.body().clone();
        for missing in [root.join("missing-server.exe"), root.join("missing.gguf")] {
            assert!(document.set_backend_path(&missing).is_err());
            assert!(document.set_correction_path(&missing).is_err());
            assert!(!missing.exists());
        }
        assert_eq!(document.body(), &before);

        // The generic settings_set path still refuses these dedicated leaves (contract §14 G3).
        assert!(
            document
                .set("backend.executable.path", json!("C:/x"))
                .is_err()
        );
        assert!(
            document
                .set("models.correction.path", json!("C:/x"))
                .is_err()
        );
    }

    #[test]
    fn a_disagreeing_document_shape_is_refused_rather_than_coerced() {
        let root = fixture("shape");
        std::fs::write(
            root.join(DOCUMENT),
            br#"{"schema":1,"backend":{"executable":"C:\\bare.exe"}}"#,
        )
        .unwrap();
        let before = std::fs::read(root.join(DOCUMENT)).unwrap();
        let document = SettingsDocument::open(&root);
        assert!(
            document
                .warning()
                .is_some_and(|warning| warning.contains("does not understand"))
        );
        assert_eq!(document.backend_executable(), None);
        assert_eq!(std::fs::read(root.join(DOCUMENT)).unwrap(), before);
    }

    #[test]
    fn the_data_root_is_chosen_at_runtime_not_from_the_build_checkout() {
        let base = if cfg!(windows) {
            PathBuf::from("C:\\Users\\owner\\AppData\\Local")
        } else {
            PathBuf::from("/Users/owner/Library/Application Support")
        };
        assert_eq!(
            resolve_root(
                None,
                Some(Path::new("C:\\Program Files\\StetV2\\stet-v2-desktop.exe")),
                false,
                Some(base.clone()),
            ),
            base.join("Stet").join("V2")
        );
        assert_eq!(
            resolve_root(
                Some(PathBuf::from("D:\\verify\\root")),
                Some(Path::new("C:\\Program Files\\StetV2\\stet-v2-desktop.exe")),
                false,
                None,
            ),
            PathBuf::from("D:\\verify\\root")
        );
    }
}
