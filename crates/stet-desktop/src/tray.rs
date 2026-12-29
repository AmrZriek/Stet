//! System tray: the approved contract section 7 menu, projected from the same inspect state
//! the UI renders. The tray never invents an independent settings surface.
//!
//! TrayModel is pure data so the mapping from the state document is unit-tested without a
//! running app; the native menu is created only from that model and rebuilt when a list changes.
use serde_json::Value;
use std::sync::Mutex;
use tauri::menu::{CheckMenuItem, Menu, MenuBuilder, MenuItem, SubmenuBuilder};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Wry};

pub const TRAY_ID: &str = "stet-tray";

/// Menu ids shared with main::tray_click.
pub mod id {
    pub const HEADER: &str = "status";
    pub const CORRECT: &str = "correct";
    pub const COPY_LAST: &str = "copy_last";
    pub const UNDO: &str = "undo";
    pub const OPEN: &str = "open";
    pub const HISTORY: &str = "history";
    pub const MODEL: &str = "models";
    pub const LOAD: &str = "models.load";
    pub const UNLOAD: &str = "models.unload";
    pub const BROWSE: &str = "models.browse";
    pub const RECENTS: &str = "models.recent";
    pub const RECENT_PREFIX: &str = "models.recent.";
    pub const NO_RECENTS: &str = "models.recent.none";
    pub const SETTINGS: &str = "settings";
    pub const HELP: &str = "help";
    pub const CHECK_UPDATES: &str = "update.check";
    pub const OPEN_LOGS: &str = "logs.open";
    pub const COPY_DEBUG: &str = "diagnostics.copy";
    pub const STAGE_UPDATE: &str = "update.stage";
    pub const ABOUT: &str = "about";
    pub const STARTUP: &str = "startup";
    pub const QUIT: &str = "quit";
}

const STRENGTH_PREFIX: &str = "correct.strength.";
const TEMPLATE_PREFIX: &str = "correct.template.";

const HEADER_NOT_LOADED: &str = "Stet \u{00b7} model not loaded";
const HEADER_LOADING: &str = "Stet \u{00b7} model loading\u{2026}";
const HEADER_READY: &str = "Stet \u{00b7} model ready";
const HEADER_READY_CPU: &str = "Stet \u{00b7} model ready (CPU)";
const HEADER_UNAVAILABLE: &str = "Stet \u{00b7} model unavailable";

const NO_RECENTS_LABEL: &str = "No recent models";

fn non_empty(value: Option<&str>) -> Option<&str> {
    value.filter(|text| !text.is_empty())
}

fn hardware_cpu_degraded(view: &Value) -> bool {
    let hardware = &view["hardware"];
    let observed = &hardware["observed"];
    if observed["status"].as_str() == Some("unknown") || observed.is_null() {
        return false;
    }
    let requested_device = hardware["requested"]["device"].as_str();
    if requested_device == Some("cpu") {
        return false;
    }
    if observed["fell_back_to_cpu"] == true
        || observed["live_gpu_active"] == false
        || hardware["cpu_degraded"] == true
    {
        return true;
    }
    let launched_device = hardware["launched"]["device"].as_str();
    observed["placement"].as_str() == Some("cpu")
        && (requested_device == Some("cuda")
            || launched_device.is_some_and(|device| device.starts_with("CUDA")))
}

/// The disabled header. availability is canonical (contract 14 G1); modelState is the
/// compatibility alias and is consulted only when availability is absent (partial state, G6).
/// The design's status line is "model not loaded", so Missing, Unloaded and Stopping all read
/// that way; only an attempted load that failed claims "unavailable".
fn header_label(availability: Option<&str>, model_state: Option<&str>) -> &'static str {
    match availability.or(model_state) {
        Some("Ready") => HEADER_READY,
        Some("Loading") => HEADER_LOADING,
        Some("Error") => HEADER_UNAVAILABLE,
        _ => HEADER_NOT_LOADED,
    }
}

fn header_label_for_view(view: &Value) -> &'static str {
    let base = header_label(
        non_empty(view["availability"].as_str()),
        non_empty(view["modelState"].as_str()),
    );
    if base == HEADER_READY && hardware_cpu_degraded(view) {
        HEADER_READY_CPU
    } else {
        base
    }
}

fn busy(view: &Value) -> bool {
    view["busy"] == true
}

fn chat_busy(view: &Value) -> bool {
    view["chat"]["busy"] == true
}

/// The availability word: canonical first, the compatibility alias only for a partial state.
fn availability(view: &Value) -> Option<&str> {
    non_empty(view["availability"].as_str()).or(non_empty(view["modelState"].as_str()))
}

/// Selecting a file only stores the path the next load will use, so it needs the model stopped
/// and the worker idle. A retained proof does not own that path: only the load does, and that
/// stays refused until the proof is discarded. The tray must publish this same gate or a click
/// turns into a refusal the owner never sees.
fn file_select_enabled(view: &Value) -> bool {
    !busy(view)
        && !chat_busy(view)
        && !matches!(availability(view), Some("Ready" | "Loading" | "Stopping"))
}

/// Copy mirrors the in-app Copy corrected control: a complete correction must exist, and no
/// operation may be running. A captured original is not a correction.
fn copy_last_enabled(view: &Value) -> bool {
    !busy(view) && non_empty(view["corrected"].as_str()).is_some()
}

fn undo_enabled(view: &Value) -> bool {
    !busy(view) && view["undoAvailable"].as_bool().unwrap_or(false)
}

fn load_enabled(view: &Value) -> bool {
    let blocked_availability = match availability(view) {
        Some("Ready") => !hardware_cpu_degraded(view),
        Some("Loading" | "Stopping" | "Missing") => true,
        _ => false,
    };
    non_empty(view["server"].as_str()).is_some()
        && non_empty(view["model"].as_str()).is_some()
        && !busy(view)
        && !chat_busy(view)
        && !crate::models::has_admitted_review(view)
        && !blocked_availability
}

/// Unload is meaningful only when the owned backend is actually loaded (Ready); a missing,
/// loading, stopping or errored backend has nothing this action can stop, and a running
/// operation would refuse the request anyway.
fn unload_enabled(view: &Value) -> bool {
    !busy(view) && !chat_busy(view) && availability(view) == Some("Ready")
}

fn startup_checked(view: &Value) -> bool {
    view["startup"]["effective"].as_bool().unwrap_or(false)
}

/// One strength or template row of the Correct Text submenu.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Entry {
    id: String,
    label: String,
    enabled: bool,
    checked: bool,
}

impl Entry {
    fn menu_id(&self, prefix: &str) -> String {
        format!("{prefix}{}", self.id)
    }
}

/// One row of the Recent models submenu; the label is the file name, as the design study shows.
/// `index` is the row's position in the persisted list, so a click adopts that exact path even
/// when an unrenderable entry before it was skipped.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Recent {
    index: usize,
    path: String,
    enabled: bool,
}

impl Recent {
    fn menu_id(&self) -> String {
        format!("{}{}", id::RECENT_PREFIX, self.index)
    }

    fn label(&self) -> String {
        file_name(&self.path)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TrayModel {
    header: &'static str,
    strengths: Vec<Entry>,
    templates: Vec<Entry>,
    recents: Vec<Recent>,
    copy_last_enabled: bool,
    undo_enabled: bool,
    load_enabled: bool,
    unload_enabled: bool,
    browse_enabled: bool,
    startup_checked: bool,
    startup_enabled: bool,
}

impl TrayModel {
    /// The rows the Recent models submenu renders, with an honest disabled placeholder when
    /// the document holds no recents yet.
    fn recent_rows(&self) -> Vec<(String, String, bool)> {
        if self.recents.is_empty() {
            return vec![(
                id::NO_RECENTS.to_owned(),
                NO_RECENTS_LABEL.to_owned(),
                false,
            )];
        }
        self.recents
            .iter()
            .map(|recent| (recent.menu_id(), recent.label(), recent.enabled))
            .collect()
    }
}

fn file_name(path: &str) -> String {
    std::path::Path::new(path)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| path.to_owned())
}

fn surface_entries(view: &Value, surface: &str) -> Vec<Entry> {
    let Some(entries) = view["surfaces"][surface].as_array() else {
        return Vec::new();
    };
    let selected = match surface {
        "strengths" => non_empty(view["settings"]["writing"]["strength"].as_str()),
        "templates" => non_empty(view["settings"]["writing"]["template"].as_str()),
        _ => None,
    };
    entries
        .iter()
        .filter_map(|entry| {
            let id = non_empty(entry["id"].as_str())?;
            let label = non_empty(entry["name"].as_str()).unwrap_or(id);
            Some(Entry {
                id: id.to_owned(),
                label: label.to_owned(),
                // A surface the UI reports as unable to run is disabled, never claimed here.
                enabled: entry["available"].as_bool().unwrap_or(false),
                checked: selected == Some(id),
            })
        })
        .collect()
}

fn recent_entries(view: &Value) -> Vec<Recent> {
    let selectable = file_select_enabled(view);
    view["settings"]["models"]["recents"]
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .enumerate()
                .filter_map(|(index, entry)| {
                    let path = non_empty(entry["path"].as_str())?;
                    Some(Recent {
                        index,
                        path: path.to_owned(),
                        // A recent whose file is gone stays visible but disabled (contract §7);
                        // so does one the host would refuse right now (loaded or busy).
                        enabled: selectable && !entry["unavailable"].as_bool().unwrap_or(true),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn model_from_view(view: &Value) -> TrayModel {
    TrayModel {
        header: header_label_for_view(view),
        strengths: surface_entries(view, "strengths"),
        templates: surface_entries(view, "templates"),
        recents: recent_entries(view),
        copy_last_enabled: copy_last_enabled(view),
        undo_enabled: undo_enabled(view),
        load_enabled: load_enabled(view),
        unload_enabled: unload_enabled(view),
        browse_enabled: file_select_enabled(view),
        startup_checked: startup_checked(view),
        startup_enabled: matches!(
            view["startup"]["status"].as_str(),
            Some("enabled" | "disabled" | "stale" | "windows_disabled")
        ),
    }
}

/// The native menu only has to be rebuilt when a projected list changes; the dynamic labels and
/// enabled states are refreshed in place on every sync. A recent row's enabled flag is applied in
/// place, so a load/unload transition never rebuilds the whole menu.
fn same_entry_rows(previous: &[Entry], next: &[Entry]) -> bool {
    previous.len() == next.len()
        && previous.iter().zip(next).all(|(before, after)| {
            before.id == after.id && before.label == after.label && before.enabled == after.enabled
        })
}

fn needs_rebuild(previous: &TrayModel, next: &TrayModel) -> bool {
    !same_entry_rows(&previous.strengths, &next.strengths)
        || !same_entry_rows(&previous.templates, &next.templates)
        || !same_recent_rows(&previous.recents, &next.recents)
}

fn same_recent_rows(previous: &[Recent], next: &[Recent]) -> bool {
    previous.len() == next.len()
        && previous
            .iter()
            .zip(next)
            .all(|(before, after)| before.index == after.index && before.path == after.path)
}

/// The contract view a navigation item requests. Every navigation item also brings the main
/// window forward (main::tray_click): a tray navigation that can silently do nothing is a lie,
/// because the window may be hidden after a verified Replace.
pub fn navigation_for_menu_id(menu_id: &str) -> Option<&'static str> {
    match menu_id {
        id::OPEN => Some("review"),
        id::HISTORY => Some("history"),
        id::SETTINGS => Some("settings"),
        id::ABOUT => Some("about"),
        _ => None,
    }
}

/// The Review action a Correct Text item runs, and the strength/template id it selects. Custom
/// entries use the same action as built-ins, so the tray never has a second selection path.
pub fn selection_for_menu_id(menu_id: &str) -> Option<(&'static str, &str)> {
    if let Some(id) = menu_id
        .strip_prefix(STRENGTH_PREFIX)
        .filter(|id| !id.is_empty())
    {
        return Some(("strength_select", id));
    }
    menu_id
        .strip_prefix(TEMPLATE_PREFIX)
        .filter(|id| !id.is_empty())
        .map(|id| ("template_select", id))
}

/// Handles the host refreshes from inspect. Interior mutability keeps one managed value while
/// the native menu is rebuilt when a list changes.
pub struct TrayHandles {
    state: Mutex<TrayState>,
}

struct TrayState {
    handles: Handles,
    model: TrayModel,
}

struct Handles {
    header: MenuItem<Wry>,
    strengths: Vec<CheckMenuItem<Wry>>,
    templates: Vec<CheckMenuItem<Wry>>,
    copy_last: MenuItem<Wry>,
    undo: MenuItem<Wry>,
    load: MenuItem<Wry>,
    unload: MenuItem<Wry>,
    browse: MenuItem<Wry>,
    recents: Vec<MenuItem<Wry>>,
    startup: CheckMenuItem<Wry>,
}

impl Handles {
    fn apply(&self, model: &TrayModel) {
        let _ = self.header.set_text(menu_text(model.header));
        for (item, entry) in self.strengths.iter().zip(&model.strengths) {
            let _ = item.set_checked(entry.checked);
        }
        for (item, entry) in self.templates.iter().zip(&model.templates) {
            let _ = item.set_checked(entry.checked);
        }
        let _ = self.copy_last.set_enabled(model.copy_last_enabled);
        let _ = self.undo.set_enabled(model.undo_enabled);
        let _ = self.load.set_enabled(model.load_enabled);
        let _ = self.unload.set_enabled(model.unload_enabled);
        let _ = self.browse.set_enabled(model.browse_enabled);
        for (item, recent) in self.recents.iter().zip(&model.recents) {
            let _ = item.set_enabled(recent.enabled);
        }
        let _ = self.startup.set_checked(model.startup_checked);
        let _ = self.startup.set_enabled(model.startup_enabled);
    }
}

/// Windows reads an ampersand in a menu label as a mnemonic marker; double it so labels such as
/// "Help & Diagnostics" display the ampersand the design shows.
fn menu_text(label: &str) -> String {
    #[cfg(windows)]
    {
        label.replace('&', "&&")
    }
    #[cfg(not(windows))]
    {
        label.to_owned()
    }
}

pub fn build(app: &AppHandle, view: &Value) -> tauri::Result<TrayHandles> {
    let model = model_from_view(view);
    let (menu, handles) = menu_for(app, &model)?;
    let icon = app
        .default_window_icon()
        .cloned()
        .ok_or_else(|| tauri::Error::AssetNotFound("tray icon".into()))?;
    TrayIconBuilder::with_id(TRAY_ID)
        .icon(icon)
        .tooltip(model.header)
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| super::tray_click(app, event.id().as_ref()))
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let app = tray.app_handle();
                super::tray_click(app, id::OPEN);
            }
        })
        .build(app)?;
    Ok(TrayHandles {
        state: Mutex::new(TrayState { handles, model }),
    })
}

/// Refresh the managed tray from the same state document the UI reads. Only the dynamic
/// labels plus the enabled/check states change in place; a changed strength, template or recents
/// list rebuilds the whole native menu so a removed row can never be clicked.
pub fn sync(app: &AppHandle, view: &Value) {
    let next = model_from_view(view);
    let Some(handles) = app.try_state::<TrayHandles>() else {
        return;
    };
    let mut state = handles
        .state
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let tooltip_changed = state.model.header != next.header;
    if needs_rebuild(&state.model, &next) {
        // Look the tray up first: a missing icon would otherwise rebuild a menu every poll.
        let Some(icon) = app.tray_by_id(TRAY_ID) else {
            return;
        };
        let Ok((menu, fresh)) = menu_for(app, &next) else {
            return;
        };
        if icon.set_menu(Some(menu)).is_err() {
            return;
        }
        if tooltip_changed {
            let _ = icon.set_tooltip(Some(next.header));
        }
        state.handles = fresh;
    } else {
        state.handles.apply(&next);
        if tooltip_changed && let Some(icon) = app.tray_by_id(TRAY_ID) {
            let _ = icon.set_tooltip(Some(next.header));
        }
    }
    state.model = next;
}

fn entry_items(
    app: &AppHandle,
    entries: &[Entry],
    prefix: &str,
) -> tauri::Result<Vec<CheckMenuItem<Wry>>> {
    entries
        .iter()
        .map(|entry| {
            CheckMenuItem::with_id(
                app,
                entry.menu_id(prefix),
                menu_text(&entry.label),
                entry.enabled,
                entry.checked,
                None::<&str>,
            )
        })
        .collect()
}

fn menu_for(app: &AppHandle, model: &TrayModel) -> tauri::Result<(Menu<Wry>, Handles)> {
    // Status header (disabled): the design tray-status line.
    let header = MenuItem::with_id(
        app,
        id::HEADER,
        menu_text(model.header),
        false,
        None::<&str>,
    )?;
    let copy_last = MenuItem::with_id(
        app,
        id::COPY_LAST,
        "Copy last correction",
        model.copy_last_enabled,
        None::<&str>,
    )?;
    let undo = MenuItem::with_id(
        app,
        id::UNDO,
        "Undo last replacement",
        model.undo_enabled,
        None::<&str>,
    )?;
    let open = MenuItem::with_id(app, id::OPEN, "Open Stet", true, None::<&str>)?;
    let history = MenuItem::with_id(app, id::HISTORY, "Correction History", true, None::<&str>)?;
    let settings = MenuItem::with_id(app, id::SETTINGS, "Settings", true, None::<&str>)?;
    let startup = CheckMenuItem::with_id(
        app,
        id::STARTUP,
        if cfg!(target_os = "macos") {
            "Start at Login"
        } else {
            "Run at Startup"
        },
        model.startup_enabled,
        model.startup_checked,
        None::<&str>,
    )?;
    let quit = MenuItem::with_id(app, id::QUIT, "Quit", true, None::<&str>)?;

    // Correct Text: strengths, a divider, then templates (contract §7).
    let strengths = entry_items(app, &model.strengths, STRENGTH_PREFIX)?;
    let templates = entry_items(app, &model.templates, TEMPLATE_PREFIX)?;
    let mut correct = SubmenuBuilder::with_id(app, id::CORRECT, "Correct Text");
    for item in &strengths {
        correct = correct.item(item);
    }
    if !strengths.is_empty() && !templates.is_empty() {
        correct = correct.separator();
    }
    for item in &templates {
        correct = correct.item(item);
    }
    let correct = correct.build()?;

    // Model: Load model / Unload model / Browse GGUF… / Recent models.
    let load = MenuItem::with_id(
        app,
        id::LOAD,
        "Load model",
        model.load_enabled,
        None::<&str>,
    )?;
    let unload = MenuItem::with_id(
        app,
        id::UNLOAD,
        "Unload model",
        model.unload_enabled,
        None::<&str>,
    )?;
    let browse = MenuItem::with_id(
        app,
        id::BROWSE,
        "Browse GGUF\u{2026}",
        model.browse_enabled,
        None::<&str>,
    )?;
    let mut recent = SubmenuBuilder::with_id(app, id::RECENTS, "Recent models");
    let mut recent_items = Vec::new();
    for (row_id, label, enabled) in model.recent_rows() {
        let item = MenuItem::with_id(app, row_id, menu_text(&label), enabled, None::<&str>)?;
        recent = recent.item(&item);
        recent_items.push(item);
    }
    let recent = recent.build()?;
    let model_menu = SubmenuBuilder::with_id(app, id::MODEL, "Model")
        .item(&load)
        .item(&unload)
        .item(&browse)
        .item(&recent)
        .build()?;

    // Help & Diagnostics.
    let check_updates = MenuItem::with_id(
        app,
        id::CHECK_UPDATES,
        "Check for updates",
        true,
        None::<&str>,
    )?;
    let open_logs = MenuItem::with_id(app, id::OPEN_LOGS, "Open log folder", true, None::<&str>)?;
    let copy_debug = MenuItem::with_id(app, id::COPY_DEBUG, "Copy debug info", true, None::<&str>)?;
    let stage_update = MenuItem::with_id(
        app,
        id::STAGE_UPDATE,
        "Stage update archive\u{2026}",
        true,
        None::<&str>,
    )?;
    let about = MenuItem::with_id(
        app,
        id::ABOUT,
        menu_text("About & Diagnostics"),
        true,
        None::<&str>,
    )?;
    let help = SubmenuBuilder::with_id(app, id::HELP, menu_text("Help & Diagnostics"))
        .item(&check_updates)
        .item(&open_logs)
        .item(&copy_debug)
        .item(&stage_update)
        .item(&about)
        .build()?;

    let menu = MenuBuilder::new(app)
        .item(&header)
        .item(&correct)
        .item(&copy_last)
        .item(&undo)
        .separator()
        .item(&open)
        .item(&history)
        .item(&model_menu)
        .item(&settings)
        .item(&help)
        .separator()
        .item(&startup)
        .item(&quit)
        .build()?;
    Ok((
        menu,
        Handles {
            header,
            strengths,
            templates,
            copy_last,
            undo,
            load,
            unload,
            browse,
            recents: recent_items,
            startup,
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn full_view() -> Value {
        json!({
            "availability": "Ready",
            "availabilityReason": null,
            "modelState": "Ready",
            "server": "C:/llama/llama-server.exe",
            "model": "C:/models/medium.gguf",
            "corrected": "The corrected text.",
            "original": "teh corrected text.",
            "undoAvailable": true,
            "settings": {
                "general": {"show_welcome": true, "startup_requested": true},
                "models": {"recents": [
                    {"path": "C:/models/small.gguf", "unavailable": false},
                    {"path": "C:/models/removed.gguf", "unavailable": true}
                ]}
            },
            "surfaces": {
                "tasks": [],
                "strengths": [
                    {"id":"spelling","name":"Spelling Only","builtin":true,"taskId":"spelling","available":true},
                    {"id":"full","name":"Full Correction","builtin":true,"taskId":"full","available":true},
                    {"id":"rewrite","name":"Rewrite & Polish","builtin":true,"taskId":"rewrite","available":true},
                    {"id":"my-voice","name":"My Voice","builtin":false,"taskId":"full","available":true}
                ],
                "templates": [
                    {"id":"dictation","name":"Dictation Cleanup","builtin":true,"taskId":"dictation","available":true},
                    {"id":"notes","name":"Notes from Prose","builtin":true,"taskId":"notes_prose","available":false,
                     "reason":"exact reconstruction admits in-place edits only"},
                    {"id":"notes_existing","name":"Edit Existing Notes","builtin":true,"taskId":"notes_existing","available":true},
                    {"id":"professional","name":"Professional Tone","builtin":true,"taskId":"professional","available":true}
                ]
            }
        })
    }

    fn patched(patch: Value) -> Value {
        let mut view = full_view();
        for (key, value) in patch.as_object().expect("patch is an object") {
            view[key] = value.clone();
        }
        view
    }

    #[test]
    fn the_header_names_every_state_honestly() {
        for (availability, expected) in [
            ("Ready", "Stet \u{00b7} model ready"),
            ("Loading", "Stet \u{00b7} model loading\u{2026}"),
            ("Missing", "Stet \u{00b7} model not loaded"),
            ("Error", "Stet \u{00b7} model unavailable"),
            ("Unloaded", "Stet \u{00b7} model not loaded"),
            ("Stopping", "Stet \u{00b7} model not loaded"),
        ] {
            let mut view = full_view();
            view["availability"] = json!(availability);
            assert_eq!(
                model_from_view(&view).header,
                expected,
                "availability {availability}"
            );
            assert_eq!(header_label(Some(availability), None), expected);
            // The compatibility alias is consulted only when the canonical field is absent.
            let mut alias = full_view();
            alias["availability"] = Value::Null;
            alias["modelState"] = json!(availability);
            assert_eq!(
                model_from_view(&alias).header,
                expected,
                "alias {availability}"
            );
        }
        // Empty, unknown and absent values degrade honestly instead of inventing a state.
        assert_eq!(
            model_from_view(&json!({"availability": "", "modelState": "Ready"})).header,
            "Stet \u{00b7} model ready"
        );
        assert_eq!(
            model_from_view(&json!({"availability": "SomethingElse"})).header,
            "Stet \u{00b7} model not loaded"
        );
        assert_eq!(
            model_from_view(&json!({})).header,
            "Stet \u{00b7} model not loaded"
        );
    }

    #[test]
    fn copy_and_undo_are_enabled_only_when_the_ui_could_act() {
        let model = model_from_view(&full_view());
        assert!(model.copy_last_enabled);
        assert!(model.undo_enabled);

        // Copy is the in-app Copy corrected path: only a complete, non-empty correction
        // qualifies, and an original alone is not a correction.
        for corrected in [Value::Null, json!("")] {
            let mut view = full_view();
            view["corrected"] = corrected;
            assert!(!model_from_view(&view).copy_last_enabled);
        }
        let mut view = full_view();
        view["corrected"] = Value::Null;
        assert!(!model_from_view(&view).copy_last_enabled);
        let mut view = full_view();
        view["busy"] = json!(true);
        assert!(!model_from_view(&view).copy_last_enabled);
        assert!(!model_from_view(&json!({})).copy_last_enabled);

        let mut view = full_view();
        view["undoAvailable"] = json!(false);
        assert!(!model_from_view(&view).undo_enabled);
        let mut view = full_view();
        view["busy"] = json!(true);
        assert!(!model_from_view(&view).undo_enabled);
        assert!(!model_from_view(&json!({})).undo_enabled);
    }

    #[test]
    fn load_requires_both_paths_and_unload_requires_a_loaded_model() {
        let mut unloaded = full_view();
        unloaded["availability"] = json!("Unloaded");
        assert!(model_from_view(&unloaded).load_enabled);
        assert!(!model_from_view(&full_view()).load_enabled);
        for key in ["server", "model"] {
            let mut view = unloaded.clone();
            view[key] = Value::Null;
            assert!(
                !model_from_view(&view).load_enabled,
                "a missing {key} disables Load"
            );
            let mut view = unloaded.clone();
            view[key] = json!("");
            assert!(
                !model_from_view(&view).load_enabled,
                "an empty {key} disables Load"
            );
        }
        assert!(!model_from_view(&json!({})).load_enabled);

        // An admitted proof blocks model changes. A failed review preserves its original.
        let mut failed = unloaded.clone();
        failed["job"] = json!(3);
        failed["corrected"] = Value::Null;
        failed["availability"] = json!("Error");
        assert!(model_from_view(&failed).load_enabled);
        for patch in [
            json!({"job": 3, "corrected": "An admitted correction"}),
            json!({"busy": true}),
            json!({"chat": {"busy": true}}),
            json!({"availability": "Loading", "modelState": "Loading"}),
            json!({"availability": "Stopping", "modelState": "Stopping"}),
        ] {
            let mut view = unloaded.clone();
            view.as_object_mut()
                .unwrap()
                .extend(patch.as_object().unwrap().clone());
            assert!(
                !model_from_view(&view).load_enabled,
                "Load must be disabled for {patch}"
            );
        }

        for (availability, expected) in [
            ("Ready", true),
            ("Loading", false),
            ("Stopping", false),
            ("Unloaded", false),
            ("Missing", false),
            ("Error", false),
        ] {
            let mut view = full_view();
            view["availability"] = json!(availability);
            assert_eq!(
                model_from_view(&view).unload_enabled,
                expected,
                "availability {availability}"
            );
        }
        let mut view = full_view();
        view["availability"] = Value::Null;
        view["modelState"] = json!("Ready");
        assert!(model_from_view(&view).unload_enabled);
        let mut view = full_view();
        view["availability"] = Value::Null;
        view["modelState"] = json!("Loading");
        assert!(!model_from_view(&view).unload_enabled);
        for patch in [json!({"busy": true}), json!({"chat": {"busy": true}})] {
            let view = patched(patch.clone());
            assert!(
                !model_from_view(&view).unload_enabled,
                "Unload must be disabled for {patch}"
            );
        }
        assert!(!model_from_view(&json!({})).unload_enabled);
    }

    #[test]
    fn choosing_a_model_file_follows_the_same_gate_as_the_surface() {
        // Unloaded and idle: the picker and every available recent work, even while a proof is
        // still open. That retained proof is exactly what the owner is trying to replace.
        let mut idle = full_view();
        idle["availability"] = json!("Unloaded");
        idle["modelState"] = json!("Unloaded");
        idle["job"] = json!(3);
        let model = model_from_view(&idle);
        assert!(model.browse_enabled);
        assert_eq!(
            model.recent_rows(),
            [
                ("models.recent.0".to_owned(), "small.gguf".to_owned(), true),
                (
                    "models.recent.1".to_owned(),
                    "removed.gguf".to_owned(),
                    false
                ),
            ]
        );

        // Anything that owns the process, or a running operation, refuses the same request the
        // surface refuses; the tray must not offer it.
        for patch in [
            json!({"availability": "Ready", "modelState": "Ready"}),
            json!({"availability": "Loading", "modelState": "Loading"}),
            json!({"availability": "Stopping", "modelState": "Stopping"}),
            json!({"busy": true}),
            json!({"chat": {"busy": true}}),
        ] {
            let mut view = full_view();
            view["availability"] = json!("Unloaded");
            view["modelState"] = json!("Unloaded");
            for (key, value) in patch.as_object().expect("patch is an object") {
                view[key] = value.clone();
            }
            let model = model_from_view(&view);
            assert!(!model.browse_enabled, "Browse must be disabled for {patch}");
            assert!(
                model.recent_rows().iter().all(|row| !row.2),
                "every recent must be disabled for {patch}"
            );
        }
    }

    #[test]
    fn startup_check_reflects_measured_registration_only() {
        assert!(!model_from_view(&full_view()).startup_checked);
        let mut view = full_view();
        view["startup"] = json!({"effective":true});
        assert!(model_from_view(&view).startup_checked);
        view["settings"]["general"]["startup_requested"] = json!(false);
        assert!(model_from_view(&view).startup_checked);
        let mut view = full_view();
        view["settings"] = json!({"general": {}});
        assert!(!model_from_view(&view).startup_checked);
        let mut view = full_view();
        view["settings"]["general"]["startup_requested"] = json!("yes");
        assert!(!model_from_view(&view).startup_checked);
        assert!(!model_from_view(&json!({})).startup_checked);
    }

    #[test]
    fn startup_toggle_is_available_only_after_a_usable_registration_check() {
        let mut view = full_view();
        for status in ["enabled", "disabled", "stale", "windows_disabled"] {
            view["startup"] = json!({"status":status});
            assert!(model_from_view(&view).startup_enabled);
        }
        view["startup"] = json!({"effective": false, "status": "windows_disabled"});
        let blocked = model_from_view(&view);
        assert!(blocked.startup_enabled);
        assert!(!blocked.startup_checked);
        for status in ["unreadable", "conflict", "unavailable", "unchecked"] {
            view["startup"] = json!({"status":status});
            assert!(!model_from_view(&view).startup_enabled);
        }
    }

    #[test]
    fn correct_text_rows_are_the_published_surfaces_with_their_real_ids() {
        let model = model_from_view(&full_view());
        let rows = |entries: &[Entry], prefix: &str| {
            entries
                .iter()
                .map(|entry| (entry.menu_id(prefix), entry.label.clone(), entry.enabled))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            rows(&model.strengths, STRENGTH_PREFIX),
            [
                (
                    "correct.strength.spelling".to_owned(),
                    "Spelling Only".to_owned(),
                    true
                ),
                (
                    "correct.strength.full".to_owned(),
                    "Full Correction".to_owned(),
                    true
                ),
                (
                    "correct.strength.rewrite".to_owned(),
                    "Rewrite & Polish".to_owned(),
                    true
                ),
                (
                    "correct.strength.my-voice".to_owned(),
                    "My Voice".to_owned(),
                    true
                ),
            ],
            "built-ins keep their order and custom strengths are included"
        );
        assert_eq!(
            rows(&model.templates, TEMPLATE_PREFIX),
            [
                (
                    "correct.template.dictation".to_owned(),
                    "Dictation Cleanup".to_owned(),
                    true
                ),
                (
                    "correct.template.notes".to_owned(),
                    "Notes from Prose".to_owned(),
                    false
                ),
                (
                    "correct.template.notes_existing".to_owned(),
                    "Edit Existing Notes".to_owned(),
                    true
                ),
                (
                    "correct.template.professional".to_owned(),
                    "Professional Tone".to_owned(),
                    true
                ),
            ],
            "an unavailable template is present but disabled"
        );

        // A surface the UI reports as unable to run is disabled here too, never claimed.
        let mut unavailable = full_view();
        unavailable["surfaces"]["strengths"][0]["available"] = json!(false);
        let model = model_from_view(&unavailable);
        assert!(!model.strengths[0].enabled);
        assert!(model.strengths[1].enabled);
        assert!(!model.templates[1].enabled);
    }

    #[test]
    fn partial_surface_state_never_invents_a_capability() {
        let view = json!({"surfaces": {"strengths": [{"id": "spelling", "name": "Spelling Only"}],
                                       "templates": []}});
        let model = model_from_view(&view);
        assert_eq!(model.strengths.len(), 1);
        assert_eq!(
            model.strengths[0].menu_id(STRENGTH_PREFIX),
            "correct.strength.spelling"
        );
        assert!(!model.strengths[0].enabled);

        let view =
            json!({"surfaces": {"strengths": [{"name": "No id"}], "templates": [{"id": "x"}]}});
        let model = model_from_view(&view);
        assert!(
            model.strengths.is_empty(),
            "an entry without an id is not rendered"
        );
        assert_eq!(
            model.templates[0].label, "x",
            "a missing name falls back to the id"
        );
        assert!(!model.templates[0].enabled);
    }

    #[test]
    fn recent_models_use_file_names_and_keep_their_persisted_index() {
        // A loaded model owns the process, so its rows are present but disabled until Unload.
        assert_eq!(
            model_from_view(&full_view()).recent_rows(),
            [
                ("models.recent.0".to_owned(), "small.gguf".to_owned(), false),
                (
                    "models.recent.1".to_owned(),
                    "removed.gguf".to_owned(),
                    false
                ),
            ]
        );
        let mut unloaded = full_view();
        unloaded["availability"] = json!("Unloaded");
        unloaded["modelState"] = json!("Unloaded");
        assert_eq!(
            model_from_view(&unloaded).recent_rows(),
            [
                ("models.recent.0".to_owned(), "small.gguf".to_owned(), true),
                (
                    "models.recent.1".to_owned(),
                    "removed.gguf".to_owned(),
                    false
                ),
            ]
        );

        // An unrenderable entry does not shift the ids: a click must adopt the path it shows.
        let mut view = unloaded;
        view["settings"]["models"]["recents"] = json!([
            {"path": "C:/first.gguf", "unavailable": false},
            {},
            {"path": "C:/third.gguf"}
        ]);
        assert_eq!(
            model_from_view(&view).recent_rows(),
            [
                ("models.recent.0".to_owned(), "first.gguf".to_owned(), true),
                ("models.recent.2".to_owned(), "third.gguf".to_owned(), false),
            ],
            "a path-less entry is skipped and the source index is kept"
        );

        // No recents, or no settings document yet, is one honest disabled placeholder.
        let mut view = full_view();
        view["settings"]["models"]["recents"] = json!([]);
        let empty = vec![(
            id::NO_RECENTS.to_owned(),
            "No recent models".to_owned(),
            false,
        )];
        assert_eq!(model_from_view(&view).recent_rows(), empty);
        assert_eq!(model_from_view(&json!({})).recent_rows(), empty);
    }

    #[test]
    fn correct_text_items_invoke_the_same_selection_action_as_review() {
        assert_eq!(
            selection_for_menu_id("correct.strength.my-voice"),
            Some(("strength_select", "my-voice"))
        );
        assert_eq!(
            selection_for_menu_id("correct.template.notes"),
            Some(("template_select", "notes"))
        );
        assert_eq!(selection_for_menu_id("correct.strength."), None);
        assert_eq!(selection_for_menu_id("correct.template"), None);
        assert_eq!(selection_for_menu_id("copy_last"), None);

        let model = model_from_view(&full_view());
        for entry in &model.strengths {
            let menu_id = entry.menu_id(STRENGTH_PREFIX);
            assert_eq!(
                selection_for_menu_id(&menu_id),
                Some(("strength_select", entry.id.as_str()))
            );
        }
        for entry in &model.templates {
            let menu_id = entry.menu_id(TEMPLATE_PREFIX);
            assert_eq!(
                selection_for_menu_id(&menu_id),
                Some(("template_select", entry.id.as_str()))
            );
        }
    }

    #[test]
    fn navigation_items_show_the_window_and_request_the_contract_view() {
        // Every navigation item must bring the window forward before asking for its view: the
        // window can be hidden, and a navigation that silently does nothing is a lie.
        for (menu_id, view) in [
            (id::OPEN, "review"),
            (id::HISTORY, "history"),
            (id::SETTINGS, "settings"),
            (id::ABOUT, "about"),
        ] {
            assert_eq!(navigation_for_menu_id(menu_id), Some(view), "{menu_id}");
            assert!(
                stet_v2_desktop::state::VIEWS.contains(&view),
                "{view} must be a contract view id"
            );
        }

        // Everything else is not a navigation item, so it never reaches the show+navigate path.
        for other in [
            id::COPY_LAST,
            id::UNDO,
            id::LOAD,
            id::UNLOAD,
            id::BROWSE,
            id::STARTUP,
            id::QUIT,
            id::CHECK_UPDATES,
            id::OPEN_LOGS,
            id::COPY_DEBUG,
            id::STAGE_UPDATE,
            "correct.strength.full",
            "correct.template.notes",
            "models.recent.0",
            id::NO_RECENTS,
        ] {
            assert_eq!(navigation_for_menu_id(other), None, "{other}");
        }
    }

    #[test]
    fn the_native_menu_is_rebuilt_only_when_a_projected_list_changes() {
        let base = model_from_view(&full_view());

        let mut dynamic = full_view();
        dynamic["availability"] = json!("Loading");
        dynamic["modelState"] = json!("Loading");
        dynamic["corrected"] = Value::Null;
        dynamic["original"] = Value::Null;
        dynamic["undoAvailable"] = json!(false);
        dynamic["server"] = Value::Null;
        dynamic["settings"]["general"]["startup_requested"] = json!(false);
        dynamic["busy"] = json!(true);
        assert!(!needs_rebuild(&base, &model_from_view(&dynamic)));

        // A load/unload transition changes the recent rows' enabled state only; that is
        // applied to the existing items in place, never by rebuilding the native menu.
        let mut unloaded = full_view();
        unloaded["availability"] = json!("Unloaded");
        unloaded["modelState"] = json!("Unloaded");
        let unloaded_model = model_from_view(&unloaded);
        assert!(!needs_rebuild(&base, &unloaded_model));
        assert_ne!(
            base.recents, unloaded_model.recents,
            "the enabled flag must actually change for the in-place apply to matter"
        );

        let mut renamed = full_view();
        renamed["surfaces"]["strengths"][3]["name"] = json!("My Other Voice");
        assert!(needs_rebuild(&base, &model_from_view(&renamed)));

        let mut available = full_view();
        available["surfaces"]["templates"][1]["available"] = json!(true);
        assert!(needs_rebuild(&base, &model_from_view(&available)));

        let mut added = full_view();
        added["surfaces"]["strengths"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id": "new", "name": "New Strength", "available": true}));
        assert!(needs_rebuild(&base, &model_from_view(&added)));

        // A missing file only disables its row; the row itself stays and is updated in place.
        let mut unavailable = unloaded.clone();
        unavailable["settings"]["models"]["recents"][0]["unavailable"] = json!(true);
        assert!(!needs_rebuild(
            &unloaded_model,
            &model_from_view(&unavailable)
        ));

        let mut removed = unloaded.clone();
        removed["settings"]["models"]["recents"]
            .as_array_mut()
            .unwrap()
            .remove(0);
        assert!(
            needs_rebuild(&unloaded_model, &model_from_view(&removed)),
            "a removed row cannot survive a merge; the menu is rebuilt"
        );

        let mut moved = full_view();
        moved["settings"]["models"]["recents"][0]["path"] = json!("C:/other-models/small.gguf");
        assert!(
            needs_rebuild(&base, &model_from_view(&moved)),
            "the signature includes the recent path, not only the file name"
        );
    }

    #[test]
    fn labels_that_contain_ampersands_keep_them_on_windows() {
        #[cfg(windows)]
        {
            assert_eq!(menu_text("Help & Diagnostics"), "Help && Diagnostics");
            assert_eq!(menu_text("About & Diagnostics"), "About && Diagnostics");
        }
        #[cfg(not(windows))]
        {
            assert_eq!(menu_text("Help & Diagnostics"), "Help & Diagnostics");
            assert_eq!(menu_text("About & Diagnostics"), "About & Diagnostics");
        }
        assert_eq!(menu_text("Copy last correction"), "Copy last correction");
    }

    #[test]
    fn cpu_degraded_ready_surfaces_cpu_header_and_enables_load_unlike_explicit_cpu() {
        let mut degraded = full_view();
        degraded["availability"] = json!("Ready");
        degraded["hardware"] = json!({
            "requested": { "device": "auto" },
            "observed": {
                "status": "observed",
                "placement": "cpu",
                "fell_back_to_cpu": true,
                "live_gpu_active": false,
            },
        });
        assert_eq!(model_from_view(&degraded).header, HEADER_READY_CPU);
        assert!(load_enabled(&degraded));

        let mut explicit_cpu = full_view();
        explicit_cpu["availability"] = json!("Ready");
        explicit_cpu["hardware"] = json!({
            "requested": { "device": "cpu" },
            "observed": {
                "status": "observed",
                "placement": "cpu",
                "fell_back_to_cpu": false,
                "live_gpu_active": null,
            },
        });
        assert_eq!(model_from_view(&explicit_cpu).header, HEADER_READY);
        assert!(!load_enabled(&explicit_cpu));
    }
}
