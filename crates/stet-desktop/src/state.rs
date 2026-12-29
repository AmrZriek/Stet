//! Host surface state and the action vocabulary that does not need the correction worker.
use crate::chat::ChatState;
use crate::history_ui::HistoryUi;
use crate::models;
use crate::settings_store::SettingsDocument;
use crate::shortcuts::{self, BindingStatus};
use crate::update_ui::UpdateState;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use stet_v2_core::correction::{Options, Task};
use stet_v2_engine::{BackendDevice, Sampling};
use stet_v2_store::diagnostics::ContentDiagnostics;
use tokio_util::sync::CancellationToken;

#[cfg(target_os = "macos")]
const STARTUP_REGISTERED_NOTICE: &str = "Stet is registered to start in the tray when you log in.";
#[cfg(not(target_os = "macos"))]
const STARTUP_REGISTERED_NOTICE: &str = "Stet is registered to start in the tray with Windows.";
#[cfg(target_os = "macos")]
const STARTUP_DISABLED_NOTICE: &str = "Stet will no longer start when you log in.";
#[cfg(not(target_os = "macos"))]
const STARTUP_DISABLED_NOTICE: &str = "Stet will no longer start with Windows.";
#[cfg(target_os = "macos")]
const STARTUP_UNCHECKED_REASON: &str = "Login startup has not been checked.";
#[cfg(not(target_os = "macos"))]
const STARTUP_UNCHECKED_REASON: &str = "Windows startup has not been checked.";
#[cfg(target_os = "macos")]
const STARTUP_REPLACE_EXPLICIT: &str =
    "Use the explicit startup replace control so registration can be verified.";
#[cfg(not(target_os = "macos"))]
const STARTUP_REPLACE_EXPLICIT: &str =
    "Use the explicit Windows startup replace control so registration can be verified.";
#[cfg(target_os = "macos")]
const STARTUP_TOGGLE_EXPLICIT: &str =
    "Use the explicit startup toggle so registration can be verified.";
#[cfg(not(target_os = "macos"))]
const STARTUP_TOGGLE_EXPLICIT: &str =
    "Use the explicit Windows startup toggle so registration can be verified.";

fn startup_reset_notice() -> &'static str {
    #[cfg(target_os = "macos")]
    {
        "General settings were reset. Startup keeps its existing preference; use its switch to change registration."
    }
    #[cfg(not(target_os = "macos"))]
    {
        "General settings were reset. Windows startup keeps its existing preference; use its switch to change registration."
    }
}

/// Work that must run in the single correction worker (backend, native or chat).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Deferred {
    Rerun,
    Load,
    Unload,
    Restart,
    Quit,
    ChatSend,
    ChatCancel,
    ClearUndo,
}

pub const VIEWS: [&str; 12] = [
    "review",
    "history",
    "chat",
    "about",
    "welcome",
    "settings",
    "settings.general",
    "settings.shortcuts",
    "settings.writing",
    "settings.models",
    "settings.chat",
    "settings.about",
];

pub struct RunSelection {
    pub task: Task,
    pub task_id: String,
    pub strength_id: String,
    pub template_id: Option<String>,
    /// The custom strength/template body used verbatim, when one is selected.
    pub instructions: Option<String>,
    /// The owner's additional instruction appended after the wrapper (empty = none).
    pub additional: String,
    pub terms: Vec<String>,
}

impl RunSelection {
    /// Build a fresh generation from the captured original using this selection.
    pub fn prepare_rerun(
        &self,
        previous: &stet_v2_core::correction::CorrectionJob,
        generation: u64,
    ) -> Result<stet_v2_core::correction::CorrectionJob, String> {
        use stet_v2_core::{correction::CorrectionJob, protection::full_correction};
        let mut identity = previous.identity();
        // Native authority belongs to the capture, not to each generated proof.
        // Advance the configuration epoch so an old generation is still stale.
        identity.config = identity
            .config
            .checked_add(1)
            .ok_or("The generation counter is exhausted. Capture a new selection.")?
            .max(generation);
        Ok(CorrectionJob::with_options(
            identity,
            full_correction(previous.original(), &self.terms).map_err(protection_error_message)?,
            self.options()?,
        ))
    }

    /// The core route for this run. A custom body still goes through the same protection,
    /// wrapper and reconstruction path as a built-in body.
    pub fn options(&self) -> Result<Options, String> {
        let base = match &self.instructions {
            Some(text) => (if self.task_id == "custom" { Options::custom(text) } else { Options::override_instructions(self.task, text) }).map_err(|_| {
                format!(
                    "The custom instruction for {} is empty. Add instruction text in Settings · Writing before running.",
                    self.task_id
                )
            })?,
            None => Options::builtin(self.task),
        };
        Ok(base.with_additional(&self.additional))
    }
}

fn protection_error_message(error: stet_v2_core::protection::ProtectionError) -> String {
    use stet_v2_core::protection::ProtectionError;
    match error {
        ProtectionError::EmptySelection => {
            "The selected text is empty. Select text before running.".into()
        }
        ProtectionError::TooLarge => {
            "The selected text exceeds Stet's supported size limit.".into()
        }
        ProtectionError::InvalidSpan => {
            "The selected text contains an invalid range and could not be prepared.".into()
        }
        ProtectionError::InvalidTerms => {
            "One or more protected terms in Settings · Writing are invalid.".into()
        }
        ProtectionError::MarkerMismatch => {
            "A protected span or term was altered and could not be restored safely.".into()
        }
        ProtectionError::LayoutMismatch => {
            "The document layout could not be preserved safely.".into()
        }
        ProtectionError::SyntaxMismatch => {
            "The document's formatting or markup could not be preserved safely.".into()
        }
        ProtectionError::EmptyOutput => "The model returned no text.".into(),
        ProtectionError::AmbiguousEdit => {
            "The proposed edit could not be matched cleanly to the original text.".into()
        }
        ProtectionError::UnsupportedSyntax => {
            "This selection contains syntax that Stet cannot safely protect.".into()
        }
    }
}

/// Only values that differ from the reviewed greedy defaults are sent, so an untouched
/// profile keeps exactly the previous request bytes.
pub fn sampling_for(settings: &SettingsDocument, scope: &str) -> Sampling {
    let (temperature, top_k, top_p, min_p) = settings.sampling_leaves(scope);
    let mut sampling = Sampling::default();
    if temperature != 0.0 {
        sampling.temperature = Some(temperature);
    }
    if top_k != 1 {
        sampling.top_k = Some(top_k);
    }
    if top_p != 1.0 {
        sampling.top_p = Some(top_p);
    }
    if min_p != 0.0 {
        sampling.min_p = Some(min_p);
    }
    sampling
}

pub struct Host {
    pub root: PathBuf,
    pub settings: SettingsDocument,
    pub history: HistoryUi,
    pub chat: ChatState,
    pub update: UpdateState,
    pub diagnostics: ContentDiagnostics,
    pub events: crate::runtime_events::RuntimeEvents,
    pub view: String,
    pub shortcut_status: Vec<BindingStatus>,
    pub shortcut_conflict: Option<(String, String)>,
    pub warning: Option<String>,
    pub pending_navigate: Option<String>,
    pub pending_notice: Option<String>,
    pub chat_cancel: CancellationToken,
    pub tray_available: bool,
    pub startup: Value,
    /// Last measured effective sampling per scope (null until a run is measured).
    pub writing_effective: Option<Value>,
    pub chat_effective: Option<Value>,
    pub writing_requests: Option<std::sync::Arc<std::sync::Mutex<Vec<Value>>>>,
    pub chat_requests: Option<std::sync::Arc<std::sync::Mutex<Vec<Value>>>>,
    pub chat_runtime: Option<Value>,
    /// Whether a separate Chat backend is loaded. Inactive when Chat inherits the correction
    /// model, where the correction backend's own state is the truth.
    pub chat_loaded: bool,
    /// Exact launch flags for the owned backend and what it reported at startup. These are
    /// deliberately separate from the requested settings leaf.
    pub hardware_launched: Option<Value>,
    pub hardware_observed: Option<Value>,
    pub hardware_cpu_degraded: bool,
    pub hardware_error: Option<String>,
    /// Per-slot capacity the engine measured from `/slots` on the last run for each scope. A
    /// new launch clears both; a measurement belongs to one owned process, not the settings.
    pub writing_context: Option<Value>,
    pub chat_context: Option<Value>,
    pub download: crate::downloads::DownloadState,
}

/// The measured capacity and token counts from one engine run. `slot_capacity` is the `/slots`
/// value the engine measured before admission; a chunked run keeps it on the last completion
/// attempt, so fall back there rather than reporting null.
fn measured_context(report: &Value) -> Value {
    let capacity = if report["slot_capacity"].is_null() {
        report["completion_attempts"]
            .as_array()
            .and_then(|attempts| attempts.last())
            .map(|attempt| attempt["slot_capacity"].clone())
            .unwrap_or(Value::Null)
    } else {
        report["slot_capacity"].clone()
    };
    json!({
        "slot_capacity": capacity,
        "input_tokens": report["input_tokens"].clone(),
        "selected_content_tokens": report["selected_content_tokens"].clone(),
    })
}

impl Host {
    /// Recording stays session-only. Text disclosure follows the persisted owner
    /// setting; routine events and credential fields never become content logs.
    /// Turning recording off takes effect even if the profile cannot be written.
    pub fn set_diagnostic_recording(&mut self, enabled: bool) -> Result<(), String> {
        if !enabled {
            self.diagnostics.disable();
        }
        self.settings.set_diagnostic_recording(enabled).map_err(|error| {
            if enabled {
                format!("Recording could not be enabled: {error}")
            } else {
                format!("Recording is off for this session. The preference could not be saved: {error}")
            }
        })?;
        if enabled {
            self.diagnostics.enable();
        }
        Ok(())
    }

    pub fn record_diagnostic(&mut self, entry: &Value) -> Result<(), String> {
        use stet_v2_store::diagnostics::{RecordOutcome, redact_credentials, redact_value};
        let redact = self.settings.boolean("diagnostics.redact_text") != Some(false);
        let mut stored = if redact {
            redact_value(entry)
        } else {
            redact_credentials(entry)
        };
        stored["text_redacted"] = json!(redact);
        match self
            .diagnostics
            .record(&stored)
            .map_err(|error| error.to_string())?
        {
            RecordOutcome::Written { .. } | RecordOutcome::Disabled => Ok(()),
            RecordOutcome::Stopped { reason } => Err(reason),
            RecordOutcome::RecordTooLarge { bytes, limit } => Err(format!(
                "Diagnostic record is {bytes} bytes and exceeds the {limit}-byte limit; no text was saved."
            )),
        }
    }

    pub fn set_startup(
        &mut self,
        registry: &dyn crate::startup::Registry,
        command: &crate::startup::LaunchCommand,
        enabled: bool,
    ) -> Result<(), String> {
        let result = crate::startup::apply_and_save(registry, command, enabled, || {
            self.settings
                .set("general.startup_requested", json!(enabled))
        });
        self.startup = crate::startup::status_from_registry(
            registry,
            self.settings.boolean("general.startup_requested"),
            Ok(command),
        );
        if result.is_ok() {
            self.pending_notice = Some(
                if enabled {
                    STARTUP_REGISTERED_NOTICE
                } else {
                    STARTUP_DISABLED_NOTICE
                }
                .into(),
            );
        }
        result
    }

    pub fn replace_startup(
        &mut self,
        registry: &dyn crate::startup::Registry,
        command: &crate::startup::LaunchCommand,
        expected_existing: &str,
    ) -> Result<(), String> {
        let result = crate::startup::replace_and_save(registry, command, expected_existing, || {
            self.settings.set("general.startup_requested", json!(true))
        });
        self.startup = crate::startup::status_from_registry(
            registry,
            self.settings.boolean("general.startup_requested"),
            Ok(command),
        );
        if result.is_ok() {
            self.pending_notice = Some(STARTUP_REGISTERED_NOTICE.into());
        }
        result
    }

    /// Apply OS registrations before persisting a shortcut edit. A save failure
    /// restores the previous registrations and publishes any rollback failure.
    pub fn shortcut_update(
        &mut self,
        name: &str,
        args: &Value,
        mut reconfigure: impl FnMut(
            Vec<crate::hotkeys::BindingRequest>,
        ) -> Result<crate::hotkeys::BindingUpdate, String>,
    ) -> Result<(), String> {
        let previous = self.settings.bindings();
        // Adding picks the id here so no surface can invent one the build does not understand.
        let id = if name == "shortcut_add" {
            shortcuts::next_custom_id(&previous)?
        } else {
            args["id"].as_str().unwrap_or("review").to_owned()
        };
        let proposed = match name {
            "shortcut_set" | "shortcut_add" => shortcuts::apply(
                &previous,
                &id,
                args["binding"].as_str().ok_or("Missing binding")?,
                args["mode"].as_str().unwrap_or("panel"),
                args["taskId"].as_str().ok_or("Missing task")?,
                &self.settings,
            ),
            "shortcut_reset" => shortcuts::reset(&previous, &id),
            "shortcut_remove" => shortcuts::remove(&previous, &id),
            "settings_reset" if args["section"] == "shortcuts" => Ok(shortcuts::default_entries()),
            _ => Err("Unknown shortcut change".into()),
        }
        .inspect_err(|error| {
            self.shortcut_conflict = Some((id.clone(), error.clone()));
        })?;
        let requests = |entries: &[Value]| {
            shortcuts::from_entries(entries)
                .into_iter()
                .map(|entry| crate::hotkeys::BindingRequest {
                    id: entry.id,
                    binding: entry.binding,
                })
                .collect()
        };
        let update = reconfigure(requests(&proposed))?;
        self.note_shortcut_registration(&update);
        if !update.applied {
            let error = update.error.unwrap_or_else(|| {
                "Shortcut registration failed; saved bindings were kept.".into()
            });
            self.shortcut_conflict = Some((id.clone(), error.clone()));
            return Err(error);
        }
        if let Err(error) = self.settings.set_bindings(proposed) {
            let rollback = reconfigure(requests(&previous));
            let detail = match rollback {
                Ok(update) => {
                    self.note_shortcut_registration(&update);
                    update.error.unwrap_or_default()
                }
                Err(detail) => {
                    self.shortcut_status.clear();
                    detail
                }
            };
            let error = format!("Shortcut settings were not saved: {error}. {detail}");
            self.shortcut_conflict = Some((id.clone(), error.clone()));
            return Err(error);
        }
        self.shortcut_conflict = None;
        self.pending_notice = Some("Shortcut saved and active.".into());
        Ok(())
    }

    pub fn note_shortcut_registration(&mut self, update: &crate::hotkeys::BindingUpdate) {
        self.shortcut_status = update
            .statuses
            .iter()
            .map(|status| BindingStatus {
                id: status.id.clone(),
                binding: status.binding.clone(),
                conflict: status.conflict.clone(),
            })
            .collect();
    }

    pub fn open(root: PathBuf, startup_view: Option<String>) -> Host {
        let events = crate::runtime_events::RuntimeEvents::new(&root);
        let settings = SettingsDocument::open(&root);
        let mut warning = settings.warning().map(str::to_owned);
        // The journal owns consent. A legacy true preference may have been a shipped default.
        let history = HistoryUi::open(&root);
        if let Some(backend_path) = settings.backend_executable()
            && backend_path.contains("b12110")
            && warning.is_none()
        {
            warning = Some("Configured backend uses llama.cpp b12110, while b13368 is pinned in the catalog. You can switch to b13368 in Settings > Models.".into());
        }
        let update = UpdateState::open(&root);
        let mut diagnostics =
            ContentDiagnostics::with_document(root.join("logs"), "corrections.jsonl")
                .expect("the static diagnostics document is valid");
        // Recording is on for every session unless the owner turned it off. Captured text
        // stays redacted by default, so this keeps a local record of what is running
        // without keeping the text itself; the logs roll at a fixed size.
        if settings.boolean("diagnostics.content_recording") != Some(false) {
            diagnostics.enable();
        }
        let shortcuts_entries = settings.bindings();
        let shortcut_status = shortcuts::from_entries(&shortcuts_entries)
            .into_iter()
            .map(|binding| BindingStatus {
                id: binding.id,
                binding: binding.binding,
                conflict: None,
            })
            .collect();
        let view = startup_view
            .filter(|view| VIEWS.contains(&view.as_str()))
            .unwrap_or_else(|| {
                if settings.boolean("general.show_welcome") == Some(true) {
                    "welcome".into()
                } else {
                    "review".into()
                }
            });
        let mut chat = ChatState::default();
        chat.set_mode(settings.string("chat.session_mode") != Some("single"));
        Host {
            root,
            settings,
            history,
            chat,
            update,
            diagnostics,
            events,
            view,
            shortcut_status,
            shortcut_conflict: None,
            warning,
            pending_navigate: None,
            pending_notice: None,
            chat_cancel: CancellationToken::new(),
            tray_available: false,
            startup: json!({"effective":null,"status":"unchecked","reason":STARTUP_UNCHECKED_REASON}),
            writing_effective: None,
            chat_effective: None,
            writing_requests: None,
            chat_requests: None,
            chat_runtime: None,
            chat_loaded: false,
            hardware_launched: None,
            hardware_observed: None,
            hardware_cpu_degraded: false,
            hardware_error: None,
            writing_context: None,
            chat_context: None,
            download: crate::downloads::DownloadState::default(),
        }
    }

    /// The task/template/strength a capture or rerun will run. A hotkey binding's task id
    /// overrides the persisted selection for that one invocation (contract §14 G4/G11).
    pub fn run_selection(&self, task_override: Option<&str>) -> Result<RunSelection, String> {
        self.run_selection_with(task_override, None, None)
    }

    pub fn rerun_selection(&self, view: &Value, args: &Value) -> Result<RunSelection, String> {
        let task = args["taskId"].as_str();
        let template = args["templateId"].as_str();
        let strength = args["strengthId"].as_str();
        if task.is_some() || template.is_some() || strength.is_some() {
            return self.run_selection_with(task, template, strength);
        }
        if view["taskChanged"] == true && view["rerunSelection"].is_object() {
            return self.run_selection_with(
                None,
                view["rerunSelection"]["template"].as_str(),
                view["rerunSelection"]["strength"].as_str(),
            );
        }
        if let Some(template) = view["capturedTemplate"].as_str() {
            return self.run_selection_with(
                None,
                Some(template),
                view["capturedStrength"].as_str(),
            );
        }
        if let Some(task) = view["capturedTask"]
            .as_str()
            .filter(|task| *task != "custom")
        {
            return self.run_selection(Some(task));
        }
        self.run_selection_with(None, None, view["capturedStrength"].as_str())
    }

    /// Resolve a capture or rerun with transient overrides. Review chips and the correction
    /// control use this so applying a template/strength to the current proof never rewrites
    /// the persisted default; Settings owns defaults.
    pub fn run_selection_with(
        &self,
        task_override: Option<&str>,
        template_override: Option<&str>,
        strength_override: Option<&str>,
    ) -> Result<RunSelection, String> {
        let additional = self.settings.additional_instructions();
        let terms = self.settings.protected_terms();
        if let Some(id) = task_override {
            // A binding's taskId is resolved once, here, from the persisted profile. A
            // custom body is copied into the run selection so a later edit cannot change
            // the request this invocation captured.
            let target = models::shortcut_target(&self.settings, id);
            if let Some(task) = target.task {
                if let Some(reason) = target.reason {
                    return Err(reason);
                }
                return Ok(RunSelection {
                    task,
                    task_id: id.to_owned(),
                    strength_id: models::strength_task(id).unwrap_or("full").to_owned(),
                    template_id: None,
                    instructions: models::builtin_override(&self.settings, id),
                    additional,
                    terms,
                });
            }
            if !target.available {
                return Err(target.reason.unwrap_or_else(|| {
                    format!("The correction {id} is not available in this profile.")
                }));
            }
            let instructions = target.instructions.ok_or_else(|| {
                format!("The correction {id} has no instructions in this profile.")
            })?;
            // A custom strength stands in for the strength selection; a custom template
            // keeps the persisted strength identity and records the template override,
            // matching the normal capture path's captured metadata.
            let (strength_id, template_id) = if target.kind == "template" {
                (self.settings.default_strength(), Some(target.id))
            } else {
                (target.id, None)
            };
            return Ok(RunSelection {
                task: Task::FullCorrection,
                task_id: "custom".into(),
                strength_id,
                template_id,
                instructions: Some(instructions),
                additional,
                terms,
            });
        }
        let default_template = self.settings.default_template();
        let default_strength = self.settings.default_strength();
        let template = template_override.or_else(|| {
            if strength_override.is_none() {
                default_template.as_deref()
            } else {
                None
            }
        });
        let strength = strength_override.unwrap_or(default_strength.as_str());
        let (task_id, task, instructions) = if let Some(template_id) = template {
            match models::template_task(template_id) {
                Some(task_id) => {
                    if let Some(reason) = models::task_policy_reason(task_id) {
                        return Err(reason.to_owned());
                    }
                    let task = models::task_route(task_id).ok_or_else(|| {
                        format!("The {task_id} task is not available in this build.")
                    })?;
                    (
                        task_id.to_owned(),
                        task,
                        models::builtin_override(&self.settings, task_id),
                    )
                }
                None => {
                    // A custom template body runs verbatim through the same protection path.
                    let entry = self
                        .settings
                        .templates()
                        .into_iter()
                        .find(|entry| {
                            entry["id"].as_str() == Some(template_id)
                                && entry["builtin_class"].as_str() != Some("builtin")
                        })
                        .ok_or_else(|| {
                            format!(
                                "The template {template_id} is not available; choose another in Settings · Writing."
                            )
                        })?;
                    if let Some(reason) = models::entry_unavailable_reason(&entry) {
                        return Err(reason);
                    }
                    let text = entry["prompt"]
                        .as_str()
                        .or_else(|| entry["instructions"].as_str())
                        .unwrap_or_default()
                        .trim()
                        .to_owned();
                    if text.is_empty() {
                        return Err(format!(
                            "The custom template {template_id} has no instructions. Add instruction text in Settings · Writing before running."
                        ));
                    }
                    ("custom".to_owned(), Task::FullCorrection, Some(text))
                }
            }
        } else if let Some(strength_task) = models::strength_task(strength) {
            if let Some(reason) = models::task_policy_reason(strength_task) {
                return Err(reason.to_owned());
            }
            let task = models::task_route(strength_task).ok_or_else(|| {
                format!("The {strength_task} task is not available in this build.")
            })?;
            (
                strength_task.to_owned(),
                task,
                models::builtin_override(&self.settings, strength_task),
            )
        } else {
            // A custom strength body runs verbatim through the same protection path.
            let entry = self
                .settings
                .tasks()
                .into_iter()
                .find(|entry| {
                    entry["id"].as_str() == Some(strength)
                        && entry["builtin_class"].as_str() != Some("builtin")
                })
                .ok_or_else(|| {
                    format!(
                        "The strength {strength} is not available; choose another in Settings · Writing."
                    )
                })?;
            if let Some(reason) = models::entry_unavailable_reason(&entry) {
                return Err(reason);
            }
            let text = entry["prompt"]
                .as_str()
                .or_else(|| entry["instructions"].as_str())
                .unwrap_or_default()
                .trim()
                .to_owned();
            if text.is_empty() {
                return Err(format!(
                    "The custom strength {strength} has no instructions. Add instruction text in Settings · Writing before running."
                ));
            }
            ("custom".to_owned(), Task::FullCorrection, Some(text))
        };
        Ok(RunSelection {
            task,
            task_id,
            strength_id: strength.to_owned(),
            template_id: template.map(str::to_owned),
            instructions,
            additional,
            terms,
        })
    }

    fn chat_unavailable_reason(&self, view: &Value) -> Option<&'static str> {
        if view["busy"] == true {
            return Some("Wait for the current operation to finish before asking Stet.");
        }
        let model = self
            .settings
            .chat_path()
            .or_else(|| self.settings.correction_path());
        if self
            .settings
            .backend_executable()
            .is_none_or(|path| !Path::new(&path).is_file())
            || model.is_none_or(|path| !Path::new(&path).is_file())
        {
            return Some("Choose an existing local server and model before asking Stet.");
        }
        if view["original"].as_str().is_none_or(str::is_empty) {
            return Some("Capture a selection before asking about it.");
        }
        None
    }

    /// Write the additive contract block into the state document. Availability comes from
    /// the worker; modelState is derived from it here so the two can never disagree.
    pub fn sync(&self, view: &mut Value, availability: &str, reason: Option<&str>) {
        view["downloadCatalog"] = crate::downloads::catalog_view();
        view["download"] = self.download.view();
        view["downloadBlockedReason"] = self
            .settings
            .write_blocked_reason()
            .map(|reason| {
                format!("Settings are read-only; downloaded files cannot be selected: {reason}")
            })
            .map(Value::from)
            .unwrap_or(Value::Null);
        view["availability"] = json!(availability);
        view["availabilityReason"] = reason.map(Value::from).unwrap_or(Value::Null);
        view["modelState"] = json!(models::model_state_alias(availability));
        view["view"] = json!(self.view);
        view["settings"] = self.settings.view();
        view["settingsPaths"] = json!(self.settings.settings_paths());
        view["settingsReadonlyPaths"] = json!(self.settings.readonly_paths());
        view["surfaces"] = models::surfaces(&self.settings);
        view["shortcuts"] = shortcuts::inspect(
            &self.settings.bindings(),
            &self.shortcut_status,
            self.shortcut_conflict
                .as_ref()
                .map(|(id, message)| (id.as_str(), message.clone())),
            &self.settings,
        );
        view["history"] = self.history.view();
        view["server"] = self
            .settings
            .backend_executable()
            .map(Value::from)
            .unwrap_or(Value::Null);
        view["model"] = self
            .settings
            .correction_path()
            .map(Value::from)
            .unwrap_or(Value::Null);
        let chat_path = self.settings.chat_path();
        // Chat is not a view of the correction backend. A separate chat model reports its own
        // loaded state; an inherited one follows the shared process. Availability answers "can a
        // turn start": a turn loads its model when needed, so an unloaded but configured model is
        // still available. Only a missing selection or file disables the composer.
        let inherits = chat_path.is_none()
            || chat_path.as_deref() == self.settings.correction_path().as_deref();
        let chat_state = if !inherits {
            if self.chat_loaded {
                "Ready"
            } else {
                "Unloaded"
            }
        } else if availability == "Ready" {
            "Ready"
        } else {
            "Unloaded"
        };
        let chat_disabled = self.chat_unavailable_reason(view).map(str::to_owned);
        view["chat"] = self.chat.view(
            chat_disabled.is_none(),
            chat_disabled,
            chat_path.as_deref(),
            chat_state,
        );
        view["update"] = self.update.view();
        view["tray"] = json!({"available": self.tray_available});
        view["reviewBinding"] = self
            .settings
            .bindings()
            .iter()
            .find(|binding| binding["id"] == "review")
            .map(|binding| binding["binding"].clone())
            .unwrap_or_else(|| json!("your Review shortcut"));
        view["startup"] = self.startup.clone();
        view["startup"]["requested"] = json!(self.settings.boolean("general.startup_requested"));
        view["hostWarning"] = self
            .warning
            .as_deref()
            .or_else(|| self.settings.warning())
            .or_else(|| self.history.warning())
            .map(Value::from)
            .unwrap_or(Value::Null);
        // One sampling key (contract §14 G17): requested is stored, effective is what the
        // engine actually applied on the last measured run, never an implication.
        view["sampling"] = json!({
            "writing": {
                "requested": self.settings.body()["writing"]["sampling"].clone(),
                "effective": self.writing_effective,
                "source": "request-json",
                "note": "Last sent values come from the actual request JSON; backend effective sampler values are not reported."
            },
            "chat": {
                "requested": self.settings.body()["chat"]["sampling"].clone(),
                "effective": self.chat_effective,
                "source": "request-json",
                "note": "Last sent values come from the actual request JSON; backend effective sampler values are not reported."
            }
        });
        let requests = |trace: &Option<std::sync::Arc<std::sync::Mutex<Vec<Value>>>>| {
            trace
                .as_ref()
                .and_then(|trace| trace.lock().ok().map(|trace| json!(*trace)))
                .unwrap_or(Value::Null)
        };
        view["modelRequests"] = json!({"writing": requests(&self.writing_requests), "chat": requests(&self.chat_requests)});
        // Requested settings, resolved launch flags, and backend-reported startup facts stay
        // separate. No field here is synthesized from another.
        view["hardware"] = json!({
            "requested": {
                "device": self.settings.body()["backend"]["device"].clone(),
                "gpu_layers": self.settings.body()["models"]["shared_hardware"]["gpu_layers"].clone(),
                "flash_attention": self.settings.body()["models"]["shared_hardware"]["flash_attn"].clone(),
            },
            "launched": self.hardware_launched.clone(),
            "observed": self.hardware_observed.clone(),
            "cpu_degraded": self.hardware_cpu_degraded,
            "error": self.hardware_error.clone(),
            "chat": self.chat_runtime.clone(),
            // Measured by the engine from `/slots` before a run, not inferred from the request.
            // Null until a run has been measured on this launch.
            "context": {
                "writing": self.writing_context.clone(),
                "chat": self.chat_context.clone(),
            },
        });
    }

    pub fn note_hardware(&mut self, launched: Value, observed: Value) {
        self.note_hardware_state(launched, observed, false);
    }

    pub fn note_hardware_state(&mut self, launched: Value, observed: Value, cpu_degraded: bool) {
        // A measurement belongs to the process that reported it. `publish` calls this on every
        // refresh with the same report, so only a changed launch starts a new measurement.
        if self.hardware_launched.as_ref() != Some(&launched) {
            self.writing_context = None;
            self.chat_context = None;
        }
        self.hardware_launched = Some(launched);
        self.hardware_observed = Some(observed);
        self.hardware_cpu_degraded = cpu_degraded;
        self.hardware_error = None;
    }

    pub fn note_hardware_error(&mut self, reason: String) {
        self.hardware_launched = None;
        self.hardware_observed = None;
        self.hardware_cpu_degraded = false;
        self.hardware_error = Some(reason);
        self.writing_context = None;
        self.chat_context = None;
    }

    pub fn clear_context(&mut self) {
        self.writing_context = None;
        self.chat_context = None;
    }

    /// A correction process that stopped takes only its own measurement with it.
    pub fn clear_writing_context(&mut self) {
        self.writing_context = None;
    }

    /// Record the capacity the engine actually measured for this run and return it, so the
    /// caller can put it in the view without waiting for the next launch refresh. Only the
    /// measured fields are kept; the raw report holds model output and does not belong in the view.
    pub fn note_context(&mut self, scope: &str, report: &Value) -> Value {
        let measured = measured_context(report);
        if scope == "chat" {
            self.chat_context = Some(measured.clone());
        } else {
            self.writing_context = Some(measured.clone());
        }
        measured
    }

    /// Record what the engine actually applied for one scope.
    pub fn note_effective(&mut self, scope: &str, effective: Value) {
        if scope == "chat" {
            self.chat_effective = Some(effective);
        } else {
            self.writing_effective = Some(effective);
        }
    }

    /// Names handled by the surface action path, outside the correction busy gate.
    pub fn is_surface_action(name: &str) -> bool {
        matches!(
            name,
            "settings_set"
                | "settings_reset"
                | "shortcut_add"
                | "shortcut_set"
                | "shortcut_reset"
                | "shortcut_remove"
                | "strength_select"
                | "strength_upsert"
                | "template_select"
                | "template_upsert"
                | "chat_model_set"
                | "protected_term_add"
                | "protected_term_remove"
                | "additional_instructions_set"
                | "sampling_set"
                | "sampling_preset"
                | "paths_set"
                | "recents_use"
                | "hardware_set"
                | "model_unload"
                | "model_restart"
                | "chat_send"
                | "chat_cancel"
                | "chat_mode_set"
                | "chat_clear"
                | "history_enable"
                | "history_clear"
                | "history_open"
                | "history_close"
                | "update_check"
                | "update_stage"
                | "update_install"
                | "update_rollback"
                | "update_restart"
                | "update_recover"
                | "update_cancel"
                | "welcome_dismiss"
                | "open_view"
                | "open_help"
                | "startup_replace"
        )
    }

    /// Update publication is refused while any correction, proof, chat or
    /// download is active; the update worker and the model worker stay separate.
    /// On macOS the updater swaps the .app bundle and then quits/restarts, so a
    /// loaded (but idle) correction model does not block installation or the
    /// restart; the model process is torn down by the normal quit path.
    pub fn require_installed_update_idle(&self, view: &Value) -> Result<(), String> {
        let model_active = if cfg!(target_os = "macos") {
            false
        } else {
            self.chat_loaded
                || matches!(
                    view["availability"].as_str(),
                    Some("Ready" | "Loading" | "Stopping")
                )
        };
        if view["busy"].as_bool() == Some(true)
            || self.chat.busy
            || model_active
            || view["job"].as_u64().unwrap_or(0) != 0
            || self.download.view()["busy"].as_bool() == Some(true)
        {
            return Err(
                "Finish or discard the active correction, chat or download before installing an update."
                    .into(),
            );
        }
        Ok(())
    }

    /// Apply one surface action. Returns deferred work for the worker when there is any.
    pub fn action(
        &mut self,
        view: &mut Value,
        name: &str,
        args: &Value,
    ) -> Result<Option<Deferred>, String> {
        if self.chat.busy
            && matches!(
                name,
                "chat_send" | "chat_clear" | "chat_mode_set" | "chat_model_set"
            )
        {
            return Err("A chat reply is running. Cancel it or wait for it to finish.".into());
        }
        let device_change = name == "hardware_set" && args["key"] == "device";
        if device_change {
            if view["busy"] == true || self.chat.busy || models::has_admitted_review(view) {
                return Err(
                    "Wait for the current operation to finish before changing the backend device."
                        .into(),
                );
            }
            if matches!(view["availability"].as_str(), Some("Loading" | "Stopping")) {
                return Err("Wait for the model to finish loading or stopping.".into());
            }
        } else if matches!(name, "paths_set" | "recents_use")
            && (view["busy"] == true
                || self.chat.busy
                || matches!(
                    view["availability"].as_str(),
                    Some("Ready" | "Loading" | "Stopping")
                ))
        {
            // A selected path applies to the next launch without changing the retained review.
            return Err("Unload the model before changing the backend configuration.".into());
        } else if name == "hardware_set"
            && (view["busy"] == true
                || self.chat.busy
                || self.chat_loaded
                || models::has_admitted_review(view)
                || matches!(
                    view["availability"].as_str(),
                    Some("Ready" | "Loading" | "Stopping")
                ))
        {
            return Err("Discard the current proof and unload the model before changing the backend configuration.".into());
        }
        match name {
            "startup_replace" => Err(STARTUP_REPLACE_EXPLICIT.into()),
            "settings_set" => {
                let path = args["path"].as_str().ok_or("Missing settings path")?;
                if path == "general.startup_requested" {
                    return Err(STARTUP_TOGGLE_EXPLICIT.into());
                }
                if path == "diagnostics.content_recording" {
                    return Err("Use the dedicated diagnostics recording control.".into());
                }
                if path.starts_with("models.shared_hardware.") || path == "backend.device" {
                    return Err("Use the Models hardware controls; unload the model before changing its launch settings.".into());
                }
                // Lifecycle leaves are ordinary validated settings. Every other `models.*` leaf
                // has a dedicated action (paths, recents, hardware) and must keep using it.
                let lifecycle = matches!(
                    path,
                    "models.correction.autoload"
                        | "models.correction.keep_loaded"
                        | "models.correction.idle_seconds"
                        | "models.chat.keep_loaded"
                        | "models.chat.idle_seconds"
                );
                if !lifecycle && (path.starts_with("models.") || path.starts_with("backend.")) {
                    return Err("Use the dedicated model setting action.".into());
                }
                self.settings.set(path, args["value"].clone())?;
                if path == "writing.additional_instructions" {
                    self.after_selection_change(view, "Additional instructions");
                }
                Ok(None)
            }
            "settings_reset" => {
                let section = args["section"].as_str().ok_or("Missing section")?;
                self.settings.reset_section(section)?;
                if section == "shortcuts" {
                    self.shortcut_conflict = None;
                    self.refresh_shortcut_status();
                }
                self.pending_notice = Some(if section == "general" {
                    startup_reset_notice().into()
                } else {
                    format!("{section} settings were reset to their defaults.")
                });
                Ok(None)
            }
            "shortcut_add" | "shortcut_set" => {
                let entries = self.settings.bindings();
                let id = if name == "shortcut_add" {
                    shortcuts::next_custom_id(&entries)?
                } else {
                    args["id"].as_str().ok_or("Missing shortcut id")?.to_owned()
                };
                let binding = args["binding"].as_str().ok_or("Missing binding")?;
                let mode = args["mode"].as_str().unwrap_or("panel");
                let task_id = args["taskId"].as_str().ok_or("Missing task")?;
                match shortcuts::apply(&entries, &id, binding, mode, task_id, &self.settings) {
                    Ok(updated) => {
                        self.settings.set_bindings(updated)?;
                        self.shortcut_conflict = None;
                        self.refresh_shortcut_status();
                        self.pending_notice = Some(
                            "Shortcut saved. Global hotkeys are registered from the saved table at the next launch."
                                .into(),
                        );
                        Ok(None)
                    }
                    Err(message) => {
                        self.shortcut_conflict = Some((id.clone(), message.clone()));
                        Err(message)
                    }
                }
            }
            "shortcut_reset" => {
                let id = args["id"].as_str().ok_or("Missing shortcut id")?;
                let entries = self.settings.bindings();
                self.settings
                    .set_bindings(shortcuts::reset(&entries, id)?)?;
                self.shortcut_conflict = None;
                self.refresh_shortcut_status();
                Ok(None)
            }
            "shortcut_remove" => {
                let id = args["id"].as_str().ok_or("Missing shortcut id")?;
                let entries = self.settings.bindings();
                self.settings
                    .set_bindings(shortcuts::remove(&entries, id)?)?;
                self.shortcut_conflict = None;
                self.refresh_shortcut_status();
                self.pending_notice = Some("Shortcut removed.".into());
                Ok(None)
            }
            "strength_select" => {
                let id = args["id"].as_str().ok_or("Missing strength id")?;
                if let Some(task) = models::strength_task(id) {
                    if let Some(reason) = models::task_reason(task) {
                        return Err(reason);
                    }
                } else {
                    let entry = self
                        .settings
                        .tasks()
                        .into_iter()
                        .find(|entry| {
                            entry["id"].as_str() == Some(id)
                                && entry["builtin_class"].as_str() != Some("builtin")
                        })
                        .ok_or_else(|| format!("The {id} strength is not in this profile."))?;
                    if let Some(reason) = models::entry_unavailable_reason(&entry) {
                        return Err(reason);
                    }
                    let text = entry["prompt"]
                        .as_str()
                        .or_else(|| entry["instructions"].as_str())
                        .unwrap_or_default()
                        .trim();
                    if text.is_empty() {
                        return Err(format!(
                            "The custom strength {id} has no instructions. Add instruction text in Settings · Writing before selecting it."
                        ));
                    }
                }
                self.settings.set_strength(id)?;
                self.after_selection_change(view, "Strength");
                Ok(None)
            }
            "strength_upsert" => {
                let name = args["name"].as_str().unwrap_or_default().trim().to_owned();
                if name.is_empty() || name.chars().count() > 80 {
                    return Err(
                        "A strength name is required and is limited to 80 characters.".into(),
                    );
                }
                let instructions = args["instructions"].as_str().unwrap_or_default().to_owned();
                if instructions.chars().count() > 8_000 {
                    return Err("Strength instructions are limited to 8000 characters.".into());
                }
                let id = args["id"].as_str().map(str::to_owned);
                let mut tasks = self.settings.tasks();
                match id.as_deref() {
                    Some(builtin) if models::strength_task(builtin).is_some() => {
                        let task = models::strength_task(builtin).expect("checked");
                        if args["taskId"]
                            .as_str()
                            .is_some_and(|requested| requested != task)
                        {
                            return Err("A built-in strength keeps its base task.".into());
                        }
                        let default = models::task_route(task).expect("built-in task").body();
                        let instructions = if instructions.is_empty() {
                            default
                        } else {
                            &instructions
                        };
                        if instructions.trim().is_empty() {
                            return Err("Strength instructions must not be empty.".into());
                        }
                        tasks.retain(|entry| entry["id"].as_str() != Some(builtin));
                        let mut entry = json!({"id": builtin, "name": name,
                            "builtin_class": "builtin", "task": task});
                        if instructions != default {
                            entry["prompt"] = json!(instructions);
                        }
                        tasks.push(entry);
                    }
                    _ => {
                        if instructions.trim().is_empty() {
                            return Err("Custom strength instructions must not be empty.".into());
                        }
                        let task_id = args["taskId"].as_str().ok_or("Missing task id")?;
                        if !models::is_task_id(task_id) {
                            return Err(format!("{task_id} is not a task id."));
                        }
                        let creating = id.is_none();
                        let custom = id.unwrap_or_else(|| slug(&name));
                        if custom.is_empty() {
                            return Err("A custom strength needs a usable name.".into());
                        }
                        if models::strength_task(&custom).is_some()
                            || (creating && tasks.iter().any(|entry| entry["id"] == custom))
                        {
                            return Err(
                                "That strength name is already in use; choose another name.".into(),
                            );
                        }
                        let mut entry = tasks
                            .iter()
                            .find(|entry| entry["id"] == custom)
                            .cloned()
                            .unwrap_or_else(|| json!({}));
                        entry["id"] = json!(custom);
                        entry["name"] = json!(name);
                        entry["builtin_class"] = json!("custom");
                        entry["task"] = json!(task_id);
                        entry["prompt"] = json!(instructions);
                        tasks.retain(|entry| entry["id"].as_str() != Some(custom.as_str()));
                        tasks.push(entry);
                    }
                }
                self.settings.set_tasks(tasks)?;
                self.after_selection_change(view, "Strength instructions");
                Ok(None)
            }
            "template_select" => {
                let id = args["id"].as_str().ok_or("Missing template id")?;
                if models::template_task(id).is_none() {
                    let entry = self
                        .settings
                        .templates()
                        .into_iter()
                        .find(|entry| {
                            entry["id"].as_str() == Some(id)
                                && entry["builtin_class"].as_str() != Some("builtin")
                        })
                        .ok_or_else(|| format!("{id} is not a template."))?;
                    if let Some(reason) = models::entry_unavailable_reason(&entry) {
                        return Err(reason);
                    }
                    let text = entry["prompt"]
                        .as_str()
                        .or_else(|| entry["instructions"].as_str())
                        .unwrap_or_default()
                        .trim();
                    if text.is_empty() {
                        return Err(format!(
                            "The custom template {id} has no instructions. Add instruction text in Settings · Writing before selecting it."
                        ));
                    }
                }
                self.settings.set_template(Some(id))?;
                self.after_selection_change(view, "Template");
                Ok(None)
            }
            "template_upsert" => {
                let name = args["name"].as_str().unwrap_or_default().trim().to_owned();
                if name.is_empty() || name.chars().count() > 80 {
                    return Err(
                        "A template name is required and is limited to 80 characters.".into(),
                    );
                }
                let instructions = args["instructions"].as_str().unwrap_or_default().to_owned();
                if instructions.chars().count() > 8_000 {
                    return Err("Template instructions are limited to 8000 characters.".into());
                }
                let id = args["id"].as_str().map(str::to_owned);
                let creating = id.is_none();
                let custom = id.unwrap_or_else(|| slug(&name));
                if custom.is_empty() {
                    return Err("A custom template needs a usable name.".into());
                }
                let mut templates = self.settings.templates();
                let builtin = models::template_task(&custom);
                let instructions = if instructions.is_empty()
                    && let Some(default) = builtin.and_then(models::task_route)
                {
                    default.body().to_owned()
                } else {
                    instructions
                };
                if instructions.trim().is_empty() {
                    return Err("Custom template instructions must not be empty.".into());
                }
                if creating
                    && (builtin.is_some() || templates.iter().any(|entry| entry["id"] == custom))
                {
                    return Err("That template name is already in use; choose another name.".into());
                }
                let mut entry = templates
                    .iter()
                    .find(|entry| entry["id"] == custom)
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                entry["id"] = json!(custom);
                entry["name"] = json!(name);
                entry["builtin_class"] = json!(if builtin.is_some() {
                    "builtin"
                } else {
                    "custom"
                });
                if builtin
                    .and_then(models::task_route)
                    .is_some_and(|task| task.body() == instructions)
                {
                    entry
                        .as_object_mut()
                        .expect("instruction row")
                        .remove("prompt");
                } else {
                    entry["prompt"] = json!(instructions);
                }
                templates.retain(|entry| entry["id"].as_str() != Some(custom.as_str()));
                templates.push(entry);
                self.settings.set_templates(templates)?;
                self.after_selection_change(view, "Template instructions");
                Ok(None)
            }
            "chat_model_set" => {
                let path = args["path"].as_str().filter(|path| !path.is_empty());
                self.settings.set_chat_model(path.map(Path::new))?;
                self.pending_notice = Some(
                    "Chat model saved. It is used for the next chat turn; the correction model is unchanged."
                        .into(),
                );
                Ok(None)
            }
            "protected_term_add" => {
                let term = args["term"].as_str().unwrap_or_default().trim().to_owned();
                if term.is_empty() {
                    return Err("A protected term cannot be empty.".into());
                }
                if term.chars().count() > 60 {
                    return Err("A protected term is limited to 60 characters.".into());
                }
                let mut terms = self.settings.protected_terms();
                if terms.iter().any(|known| known == &term) {
                    return Err("That term is already protected.".into());
                }
                if terms.len() >= 200 {
                    return Err("The protected-term list is full (200 terms).".into());
                }
                terms.push(term);
                self.settings.set_protected_terms(terms)?;
                self.after_selection_change(view, "Protected terms");
                Ok(None)
            }
            "protected_term_remove" => {
                let term = args["term"].as_str().unwrap_or_default().trim();
                let mut terms = self.settings.protected_terms();
                terms.retain(|known| known != term);
                self.settings.set_protected_terms(terms)?;
                self.after_selection_change(view, "Protected terms");
                Ok(None)
            }
            "additional_instructions_set" => {
                let text = args["text"].as_str().unwrap_or_default();
                if text.chars().count() > 8_000 {
                    return Err("Additional instructions are limited to 8000 characters.".into());
                }
                self.settings
                    .set("writing.additional_instructions", json!(text))?;
                self.after_selection_change(view, "Additional instructions");
                self.pending_notice = Some(
                    "Additional instructions saved. They are appended to the next correction request."
                        .into(),
                );
                Ok(None)
            }
            "sampling_preset" => {
                let scope = args["scope"].as_str().ok_or("Missing sampling scope")?;
                let id = args["id"].as_str().ok_or("Missing catalog model ID")?;
                let (temperature, top_k, top_p, min_p) =
                    crate::artifact_catalog::sampling_preset(id).map_err(|_| {
                        "Choose an active catalog model for these settings.".to_owned()
                    })?;
                self.settings
                    .set_sampling(scope, temperature, top_k, top_p, min_p)?;
                self.pending_notice = Some(format!(
                    "Sampling starting point saved for {scope}. This does not select a model or establish correction quality."
                ));
                Ok(None)
            }
            "sampling_set" => {
                let scope = args["scope"].as_str().unwrap_or("writing");
                if !matches!(scope, "writing" | "chat") {
                    return Err("Sampling scope must be writing or chat.".into());
                }
                let key = args["key"].as_str().ok_or("Missing sampling key")?;
                if !matches!(key, "temperature" | "top_k" | "top_p" | "min_p") {
                    return Err("Unknown sampling key.".into());
                }
                if args["value"].is_null() {
                    self.settings
                        .set(&format!("{scope}.sampling.{key}"), Value::Null)?;
                    return Ok(None);
                }
                let value = args["value"]
                    .as_f64()
                    .ok_or("Sampling value must be a number")?;
                if !value.is_finite() || value < 0.0 {
                    return Err("Sampling values must be finite and non-negative.".into());
                }
                let value_for_key = match key {
                    "temperature" if value > 2.0 => {
                        return Err("Temperature is limited to 2.0.".into());
                    }
                    "top_k" => {
                        if value.fract() != 0.0 || !(1.0..=65_536.0).contains(&value) {
                            return Err("top_k must be an integer between 1 and 65536.".into());
                        }
                        json!(value as u64)
                    }
                    "top_p" | "min_p" if value > 1.0 => {
                        return Err("top_p and min_p are limited to 1.0.".into());
                    }
                    _ => json!(value),
                };
                self.settings
                    .set(&format!("{scope}.sampling.{key}"), value_for_key)?;
                Ok(None)
            }
            "paths_set" => {
                let server = args["server"].as_str().ok_or("Missing server path")?;
                let model = args["model"].as_str().ok_or("Missing model path")?;
                self.settings
                    .set_paths(Path::new(server), Path::new(model))?;
                self.pending_notice =
                    Some("Paths saved. Load the model to apply them; nothing was started.".into());
                Ok(None)
            }
            "recents_use" => {
                let path = args["path"].as_str().ok_or("Missing recent model path")?;
                let kind = args["kind"].as_str().unwrap_or("correction");
                self.settings.use_recent(path, kind)?;
                Ok(None)
            }
            "hardware_set" => {
                let key = args["key"].as_str().ok_or("Missing hardware key")?;
                let value = args.get("value").cloned().ok_or("Missing hardware value")?;
                if key == "device" {
                    let device = value
                        .as_str()
                        .ok_or("The backend device must be Auto, CPU or CUDA.")?;
                    if BackendDevice::from_setting(device).is_none() {
                        return Err("The backend device must be Auto, CPU or CUDA.".into());
                    }
                    if self.settings.backend_device().ok() == Some(device) {
                        return Ok(None);
                    }
                    self.settings.set("backend.device", value)?;
                    self.pending_notice = Some(
                        "Backend device saved. A loaded backend is stopped and reloaded with the new shared device; the saved request stays visible even if CUDA is unavailable."
                            .into(),
                    );
                    return if view["availability"] == "Ready" {
                        Ok(Some(Deferred::Restart))
                    } else {
                        // Stop any separate chat backend before it can keep running with the old device.
                        Ok(Some(Deferred::Unload))
                    };
                }
                let path = match key {
                    "gpu_layers" => {
                        if !value.is_null()
                            && value.as_u64().and_then(|n| u32::try_from(n).ok()).is_none()
                        {
                            return Err(
                                "gpu_layers must be Auto or a non-negative 32-bit integer.".into(),
                            );
                        }
                        "models.shared_hardware.gpu_layers"
                    }
                    "context_size" => {
                        let size = value.as_i64().unwrap_or(0);
                        if !(1024..=1_048_576).contains(&size) {
                            return Err(
                                "context_size must be between 1024 and 1048576 tokens.".into()
                            );
                        }
                        "models.shared_hardware.context_size"
                    }
                    "flash_attn" => {
                        if !value.is_boolean() && value != "auto" {
                            return Err("flash_attn must be Auto, On or Off.".into());
                        }
                        "models.shared_hardware.flash_attn"
                    }
                    _ => return Err(format!("{key} is not a settable hardware key.")),
                };
                self.settings.set(path, value)?;
                self.pending_notice = Some(
                    "Launch preference saved for the next model load. Requested GPU settings are not measured GPU usage."
                        .into(),
                );
                Ok(None)
            }
            "model_unload" => Ok(Some(Deferred::Unload)),
            "model_restart" => Ok(Some(Deferred::Restart)),
            "chat_mode_set" => {
                let conversation = args["conversation"]
                    .as_bool()
                    .ok_or("Missing conversation mode")?;
                self.settings.set_chat_session_mode(conversation)?;
                self.chat.set_mode(conversation);
                Ok(None)
            }
            "chat_clear" => {
                self.chat.clear();
                self.chat_requests = None;
                Ok(None)
            }
            "chat_send" => {
                let text = args["text"].as_str().ok_or("Missing chat text")?;
                if let Some(reason) = self.chat_unavailable_reason(view) {
                    return Err(reason.into());
                }
                let source = view["original"]
                    .as_str()
                    .filter(|text| !text.is_empty())
                    .ok_or("Capture a selection before asking about it.")?;
                // Refusing a draft must not clear the previous conversation when
                // a different capture is now displayed.
                ChatState::validate_message(text)?;
                self.chat.set_source(source);
                self.chat.push_user(text)?;
                self.chat.begin()?;
                self.chat_cancel = CancellationToken::new();
                Ok(Some(Deferred::ChatSend))
            }
            "chat_cancel" => Ok(Some(Deferred::ChatCancel)),
            "history_enable" => {
                let enabled = args["enabled"].as_bool().ok_or("Missing enabled flag")?;
                if enabled {
                    // Never grant recording consent if the settings write already failed.
                    let previous = self
                        .settings
                        .boolean("history.requested_enabled")
                        .unwrap_or(false);
                    self.settings.set_history_requested(true)?;
                    if let Err(error) = self.history.set_enabled(true) {
                        let rollback = self.settings.set_history_requested(previous);
                        return Err(match rollback {
                            Ok(()) => format!("History was not enabled: {error}"),
                            Err(rollback_error) => format!(
                                "History was not enabled: {error}. The settings request could not be restored: {rollback_error}"
                            ),
                        });
                    }
                } else {
                    // Stopping recording takes priority over saving the preference.
                    self.history.set_enabled(false)?;
                    self.settings.set_history_requested(false).map_err(|error| {
                        format!("History recording is off, but the settings preference could not be saved: {error}")
                    })?;
                }
                self.pending_notice = Some(if enabled {
                    "Local history is on: original and corrected text are stored in this profile. Turning it off keeps existing records."
                        .into()
                } else {
                    "Local history is off: nothing new is recorded and existing records stay visible."
                        .into()
                });
                Ok(None)
            }
            "history_clear" => {
                self.history.clear()?;
                view["undoAvailable"] = false.into();
                view["undoCopyOriginal"] = true.into();
                Ok(Some(Deferred::ClearUndo))
            }
            "history_open" => {
                let id = args["id"].as_str().ok_or("Missing history id")?;
                self.history.open_detail(id)?;
                Ok(None)
            }
            "history_close" => {
                self.history.close_detail();
                Ok(None)
            }
            "update_check" => {
                self.update.check()?;
                Ok(None)
            }
            "update_stage" => {
                let archive = args["archive"].as_str().ok_or("Missing archive path")?;
                let path = Path::new(archive).to_owned();
                self.update.stage(&path)?;
                self.pending_notice = Some(
                    "Update staged and verified. Install it when no correction is active.".into(),
                );
                Ok(None)
            }
            "update_install" => {
                self.require_installed_update_idle(view)?;
                self.update.install()?;
                self.pending_notice =
                    Some("Update published. Restart Stet to run the installed version.".into());
                Ok(None)
            }
            "update_rollback" => {
                self.require_installed_update_idle(view)?;
                self.update.rollback()?;
                self.pending_notice =
                    Some("Rollback published. Restart Stet to run the previous version.".into());
                Ok(None)
            }
            "update_restart" => {
                self.require_installed_update_idle(view)?;
                self.update.restart()?;
                self.pending_notice = Some("Restarting Stet into the selected version.".into());
                Ok(Some(Deferred::Quit))
            }
            "update_recover" => {
                self.update.recover()?;
                self.pending_notice =
                    Some("Recovery report refreshed; nothing was deleted.".into());
                Ok(None)
            }
            "update_cancel" => {
                // Staging is synchronous in this pass; cancellation is reported
                // honestly rather than pretending an in-flight write stopped.
                Err("No cancellable update operation is running.".into())
            }
            "welcome_dismiss" => {
                self.settings.set("general.show_welcome", json!(false))?;
                Ok(None)
            }
            "open_view" => {
                let target = args["view"].as_str().ok_or("Missing view")?;
                self.navigate(target)?;
                Ok(None)
            }
            "open_help" => {
                self.navigate("about")?;
                Ok(None)
            }
            _ => Err("Unknown action".into()),
        }
    }

    pub fn navigate(&mut self, target: &str) -> Result<(), String> {
        if !VIEWS.contains(&target) {
            return Err(format!("{target} is not a view."));
        }
        self.view = target.to_owned();
        self.pending_navigate = Some(target.to_owned());
        Ok(())
    }

    /// Rebuild the published shortcut table after a settings change. A binding that was not
    /// edited keeps the registration verdict it already had: an unresolved OS conflict is
    /// cleared by rebinding that shortcut or by the next launch, never by an unrelated edit.
    fn refresh_shortcut_status(&mut self) {
        let previous = std::mem::take(&mut self.shortcut_status);
        self.shortcut_status = shortcuts::from_entries(&self.settings.bindings())
            .into_iter()
            .map(|binding| {
                let conflict = previous
                    .iter()
                    .find(|status| status.id == binding.id && status.binding == binding.binding)
                    .and_then(|status| status.conflict.clone());
                BindingStatus {
                    id: binding.id,
                    binding: binding.binding,
                    conflict,
                }
            })
            .collect();
    }

    /// A task/template/strength/protected-term/instruction change invalidates the commit
    /// intent of a proof captured under the old selection. Display-only and sampling
    /// changes never reach this path (contract §14 G15).
    fn after_selection_change(&mut self, view: &mut Value, change: &str) {
        if view["job"].as_u64().unwrap_or(0) == 0 {
            return;
        }
        if matches!(change, "Strength" | "Template") {
            view["rerunSelection"] = json!({"strength":self.settings.default_strength(),"template":self.settings.default_template()});
        }
        let captured = view["capturedTask"]
            .as_str()
            .unwrap_or("the previous task")
            .to_owned();
        view["eligible"] = false.into();
        view["taskChanged"] = true.into();
        self.pending_notice = Some(format!(
            "{change} changed. The current proof was captured as {captured}; Replace stays disabled until you rerun from the captured original."
        ));
    }
}

fn slug(text: &str) -> String {
    text.chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect::<String>()
        .trim_matches('-')
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagnostic_recording_and_export_follow_the_persisted_text_setting() {
        let mut host = temporary_host("diagnostic-text-setting");
        host.diagnostics.enable();
        let safe = json!({"original":"Synthetic capture alpha", "evidence":{"raw_output":"Synthetic correction alpha","messages":[{"role":"user","content":"Synthetic prompt alpha"}]},"authorization":"credential-never-saved"});
        host.record_diagnostic(&safe).unwrap();
        let stored = std::fs::read_to_string(host.root.join("logs/corrections.jsonl")).unwrap();
        assert!(!stored.contains("Synthetic capture alpha"));
        assert!(!stored.contains("Synthetic correction alpha"));
        assert!(!stored.contains("Synthetic prompt alpha"));
        assert!(!stored.contains("credential-never-saved"));
        host.settings
            .set("diagnostics.redact_text", json!(false))
            .unwrap();
        let explicit = json!({"original":"Synthetic capture beta","evidence":{"raw_output":"Synthetic correction beta"},"api_key":"credential-never-saved"});
        host.record_diagnostic(&explicit).unwrap();
        let raw_export = host.diagnostics.export_with_redaction(false).unwrap();
        assert!(raw_export.contains("Synthetic capture beta"));
        assert!(raw_export.contains("Synthetic correction beta"));
        assert!(!raw_export.contains("credential-never-saved"));
        let redacted_export = host.diagnostics.export_redacted().unwrap();
        assert!(!redacted_export.contains("Synthetic capture beta"));
        assert!(!redacted_export.contains("Synthetic correction beta"));
        let reopened = Host::open(host.root.clone(), None);
        assert_eq!(
            reopened.settings.boolean("diagnostics.redact_text"),
            Some(false)
        );
        assert!(
            reopened.diagnostics.is_enabled(),
            "recording is on by default and survives a relaunch"
        );
    }

    fn temporary_host(name: &str) -> Host {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("stet-state-{name}-{stamp}"));
        std::fs::create_dir_all(&root).unwrap();
        Host::open(root, Some("review".into()))
    }

    #[test]
    fn failed_diagnostic_preference_save_leaves_recording_off_and_reports_failure() {
        let mut host = temporary_host("diagnostics-settings-readonly");
        assert!(host.diagnostics.is_enabled());
        let preserved = host.root.with_extension("preserved");
        std::fs::rename(&host.root, &preserved).unwrap();
        std::fs::write(&host.root, b"not a directory").unwrap();

        let error = host.set_diagnostic_recording(false).unwrap_err();
        assert!(error.contains("off for this session"));
        assert!(!host.diagnostics.is_enabled());
        assert_eq!(
            host.settings.boolean("diagnostics.content_recording"),
            Some(true)
        );

        assert!(host.set_diagnostic_recording(true).is_err());
        assert!(!host.diagnostics.is_enabled());
    }

    #[test]
    fn history_enable_failure_does_not_turn_on_recording() {
        let host = temporary_host("history-settings-readonly");
        let root = host.root.clone();
        drop(host);
        // A document this build cannot read at all: the profile holds no readable consent, so
        // nothing may start recording and the failed enable must not change that.
        let future = b"this is not a settings document";
        std::fs::write(root.join(crate::settings_store::DOCUMENT), future).unwrap();
        let mut host = Host::open(root.clone(), Some("history".into()));
        let mut view = json!({"busy":false,"job":0,"availability":"Unloaded"});
        assert!(
            host.action(&mut view, "history_enable", &json!({"enabled":true}))
                .is_err()
        );
        assert!(
            !host.history.enabled(),
            "a failed enable must not start recording"
        );
        assert!(!Host::open(root.clone(), None).history.enabled());
        assert_eq!(
            std::fs::read(root.join(crate::settings_store::DOCUMENT)).unwrap(),
            future
        );
    }

    #[test]
    fn history_requires_journal_consent_across_launches() {
        let mut host = temporary_host("history-consent");
        let root = host.root.clone();
        assert!(!host.history.enabled());
        assert!(!Host::open(root.clone(), None).history.enabled());
        host.settings.set_history_requested(true).unwrap();
        let mut host = Host::open(root.clone(), None);
        assert!(!host.history.enabled(), "legacy default is not consent");
        let mut view = json!({"busy":false,"job":0,"availability":"Unloaded"});
        host.action(&mut view, "history_enable", &json!({"enabled":true}))
            .unwrap();
        assert!(Host::open(root.clone(), None).history.enabled());
        host.history.set_enabled(false).unwrap();
        assert!(
            !Host::open(root, None).history.enabled(),
            "the journal's disable survives a stale request"
        );
    }

    #[test]
    fn diagnostics_recording_cannot_be_set_through_generic_settings() {
        let mut host = temporary_host("diagnostics-owner-action");
        let mut view = json!({"busy":false,"job":0,"availability":"Unloaded"});
        let result = host.action(
            &mut view,
            "settings_set",
            &json!({"path":"diagnostics.content_recording","value":false}),
        );
        assert!(result.is_err());
        assert!(host.diagnostics.is_enabled());
        assert!(
            !host
                .settings
                .settings_paths()
                .iter()
                .any(|path| path == "diagnostics.content_recording")
        );
    }

    #[test]
    fn history_disable_stops_recording_even_if_settings_are_read_only() {
        let mut host = temporary_host("history-disable-readonly");
        let root = host.root.clone();
        let mut view = json!({"busy":false,"job":0,"availability":"Unloaded"});
        host.action(&mut view, "history_enable", &json!({"enabled":true}))
            .unwrap();
        drop(host);
        let future = br#"{"schema":999,"future":"preserve"}"#;
        std::fs::write(root.join(crate::settings_store::DOCUMENT), future).unwrap();
        let mut host = Host::open(root.clone(), Some("history".into()));
        let error = host
            .action(&mut view, "history_enable", &json!({"enabled":false}))
            .unwrap_err();
        assert!(error.contains("recording is off"));
        assert!(!host.history.enabled());
        assert!(!Host::open(root.clone(), None).history.enabled());
        assert_eq!(
            std::fs::read(root.join(crate::settings_store::DOCUMENT)).unwrap(),
            future
        );
    }

    #[test]
    fn history_enable_rolls_back_the_request_if_history_cannot_be_written() {
        let host = temporary_host("history-future-journal");
        let root = host.root.clone();
        drop(host);
        let future = b"# stet-history {\"schema\":999,\"enabled\":true,\"consent\":true}\n";
        std::fs::write(root.join(stet_v2_store::history::HISTORY_DOCUMENT), future).unwrap();
        let mut host = Host::open(root.clone(), Some("history".into()));
        let mut view = json!({"busy":false,"job":0,"availability":"Unloaded"});
        assert!(
            host.action(&mut view, "history_enable", &json!({"enabled":true}))
                .is_err()
        );
        assert!(
            !host.history.enabled(),
            "a failed enable must not start recording"
        );
        // The rollback restores the disabled preference of a fresh profile.
        assert_eq!(
            host.settings.boolean("history.requested_enabled"),
            Some(false)
        );
        assert_eq!(
            Host::open(root.clone(), None)
                .settings
                .boolean("history.requested_enabled"),
            Some(false)
        );
        // An unreadable journal still never yields an open recording session.
        assert!(!Host::open(root.clone(), None).history.enabled());
        assert_eq!(
            std::fs::read(root.join(stet_v2_store::history::HISTORY_DOCUMENT)).unwrap(),
            future
        );
    }

    #[test]
    fn invalid_chat_drafts_preserve_the_conversation_from_a_previous_capture() {
        let mut host = temporary_host("invalid-chat");
        let server = host.root.join("llama-server.exe");
        let model = host.root.join("foundation.gguf");
        std::fs::write(&server, b"fixture").unwrap();
        std::fs::write(&model, b"fixture").unwrap();
        host.settings.set_backend_path(&server).unwrap();
        host.settings.set_correction_path(&model).unwrap();
        host.chat.set_source("first capture");
        host.chat
            .push_user("Question about the first capture")
            .unwrap();
        host.chat.push_assistant("The first answer");
        let previous = host.chat.turns("System");
        let mut view = json!({"busy":false,"availability":"Unloaded","original":"new capture"});
        host.sync(&mut view, "Unloaded", None);
        assert_eq!(view["chat"]["available"], true);
        for text in [
            " ".to_owned(),
            "x".repeat(crate::chat::MAX_MESSAGE_SCALARS + 1),
        ] {
            assert!(
                host.action(&mut view, "chat_send", &json!({"text":text}))
                    .is_err()
            );
            assert_eq!(host.chat.turns("System"), previous);
            assert!(!host.chat.busy);
        }
        assert_eq!(
            host.action(&mut view, "chat_send", &json!({"text":"New question"}))
                .unwrap(),
            Some(Deferred::ChatSend)
        );
        let turns = host.chat.turns("System");
        assert!(
            turns[1]["content"]
                .as_str()
                .unwrap()
                .contains("new capture")
        );
        assert_eq!(host.chat.messages.len(), 1);
    }

    #[test]
    fn measured_context_is_published_and_invalidated_by_a_new_launch() {
        let mut host = temporary_host("measured-context");
        let launch = json!({"status":"launched","arguments":["--ctx-size","8192"]});
        host.note_hardware(launch.clone(), json!({"flash_attention":"on"}));
        host.note_context("writing", &json!({"slot_capacity":8192,"input_tokens":120}));
        host.note_context("chat", &json!({"slot_capacity":4096,"input_tokens":30}));
        let mut view = json!({});
        host.sync(&mut view, "Ready", None);
        assert_eq!(
            view["hardware"]["context"]["writing"]["slot_capacity"],
            8192
        );
        assert_eq!(view["hardware"]["context"]["chat"]["slot_capacity"], 4096);

        // `publish` calls note_hardware on every refresh with the same report; a refresh must
        // not erase the measurement it already has.
        host.note_hardware(launch, json!({"flash_attention":"on"}));
        host.sync(&mut view, "Ready", None);
        assert_eq!(
            view["hardware"]["context"]["writing"]["slot_capacity"],
            8192
        );

        // A different launch is a different process; its capacity has not been measured yet.
        host.note_hardware(
            json!({"status":"launched","arguments":["--ctx-size","4096"]}),
            json!({}),
        );
        host.sync(&mut view, "Ready", None);
        assert!(view["hardware"]["context"]["writing"].is_null());
        assert!(view["hardware"]["context"]["chat"].is_null());
    }

    #[test]
    fn a_chunked_run_reports_the_capacity_of_its_last_attempt() {
        let report = json!({"completion_attempts":[{"slot_capacity":4096},{"slot_capacity":2048}]});
        assert_eq!(measured_context(&report)["slot_capacity"], 2048);
        let direct = json!({"slot_capacity":1024,"input_tokens":12});
        assert_eq!(measured_context(&direct)["input_tokens"], 12);
    }

    #[test]
    fn backend_device_is_dedicated_validated_and_schedules_a_real_backend_change() {
        let mut host = temporary_host("backend-device");
        let mut idle = json!({"busy":false,"job":0,"availability":"Unloaded"});
        assert_eq!(
            host.action(
                &mut idle,
                "settings_set",
                &json!({"path":"backend.device","value":"cpu"})
            ),
            Err("Use the Models hardware controls; unload the model before changing its launch settings.".into())
        );
        assert_eq!(
            host.action(
                &mut idle,
                "hardware_set",
                &json!({"key":"device","value":"vulkan"})
            ),
            Err("The backend device must be Auto, CPU or CUDA.".into())
        );
        assert_eq!(host.settings.backend_device().unwrap(), "auto");
        assert_eq!(
            host.action(
                &mut idle,
                "hardware_set",
                &json!({"key":"device","value":"cpu"})
            )
            .unwrap(),
            Some(Deferred::Unload),
            "an idle correction backend still stops any separate chat backend"
        );
        assert_eq!(host.settings.backend_device().unwrap(), "cpu");
        let mut view = json!({});
        host.sync(&mut view, "Unloaded", None);
        assert_eq!(view["hardware"]["requested"]["device"], "cpu");
        assert!(view["hardware"]["launched"].is_null());
        assert!(view["hardware"]["observed"].is_null());
        assert_eq!(
            host.action(
                &mut idle,
                "hardware_set",
                &json!({"key":"device","value":"cpu"})
            )
            .unwrap(),
            None
        );

        let mut ready = json!({"busy":false,"job":0,"availability":"Ready"});
        assert_eq!(
            host.action(
                &mut ready,
                "hardware_set",
                &json!({"key":"device","value":"cuda"})
            )
            .unwrap(),
            Some(Deferred::Restart),
            "a loaded backend is restarted so it cannot keep running with the old device"
        );
        assert_eq!(host.settings.backend_device().unwrap(), "cuda");

        let mut busy = json!({"busy":true,"job":0,"availability":"Ready"});
        assert!(
            host.action(
                &mut busy,
                "hardware_set",
                &json!({"key":"device","value":"auto"})
            )
            .is_err()
        );
        assert_eq!(host.settings.backend_device().unwrap(), "cuda");
    }

    #[test]
    fn refresh_shortcut_status_keeps_conflicts_for_unchanged_bindings() {
        let mut host = temporary_host("shortcut-refresh");
        let mut entries = host.settings.bindings();
        let review = entries
            .iter()
            .position(|entry| entry["id"] == "review")
            .unwrap();
        let silent = entries
            .iter()
            .position(|entry| entry["id"] == "silent")
            .unwrap();
        let review_binding = entries[review]["binding"].as_str().unwrap().to_owned();
        let silent_binding = entries[silent]["binding"].as_str().unwrap().to_owned();
        host.shortcut_status = vec![
            BindingStatus {
                id: "review".into(),
                binding: review_binding,
                conflict: Some("Windows already uses this shortcut.".into()),
            },
            BindingStatus {
                id: "silent".into(),
                binding: silent_binding.clone(),
                conflict: Some("Another application holds this shortcut.".into()),
            },
        ];
        entries[review]["binding"] = json!("Ctrl+Alt+Shift+F12");
        host.settings.set_bindings(entries).unwrap();

        host.refresh_shortcut_status();

        let status = |id: &str| {
            host.shortcut_status
                .iter()
                .find(|status| status.id == id)
                .unwrap_or_else(|| panic!("{id} is published"))
        };
        assert_eq!(status("review").binding, "Ctrl+Alt+Shift+F12");
        assert_eq!(
            status("review").conflict,
            None,
            "rebinding replaces the verdict for that shortcut"
        );
        assert_eq!(status("silent").binding, silent_binding);
        assert_eq!(
            status("silent").conflict.as_deref(),
            Some("Another application holds this shortcut."),
            "an unrelated edit must not hide an unresolved registration conflict"
        );
    }

    #[test]
    fn history_load_warnings_reach_the_host_surface() {
        let mut host = temporary_host("history-warning");
        std::fs::write(host.root.join("history.v2.jsonl"), br#"{"schema":999}"#).unwrap();
        host.history = HistoryUi::open(&host.root);
        let mut view = json!({});
        host.sync(&mut view, "Unloaded", None);
        assert_eq!(view["hostWarning"], host.history.warning().unwrap());
        assert!(
            view["hostWarning"]
                .as_str()
                .unwrap()
                .contains("History could not be read")
        );
    }

    #[test]
    fn stale_backend_warning_is_surfaced() {
        let host = temporary_host("stale-backend");
        let config_path = host.root.join("config.v2.json");
        let mut doc: Value = serde_json::from_slice(&std::fs::read(&config_path).unwrap()).unwrap();
        doc["backend"]["executable"]["path"] =
            json!("C:\\tools\\llama-b12110-bin-win-cuda-12.4-x64\\llama-server.exe");
        std::fs::write(&config_path, serde_json::to_vec_pretty(&doc).unwrap()).unwrap();
        let reopened = Host::open(host.root.clone(), None);
        let mut view = json!({});
        reopened.sync(&mut view, "Unloaded", None);
        assert!(
            view["hostWarning"]
                .as_str()
                .unwrap_or_default()
                .contains("b12110")
        );
    }
}
