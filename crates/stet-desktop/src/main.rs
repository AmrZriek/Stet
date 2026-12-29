#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
// The state document is one nested object literal; raise the macro expansion limit.
#![recursion_limit = "512"]

mod osd;
mod tray;

use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};
use stet_v2_core::{
    correction::{CorrectionError, CorrectionJob, Identity},
    protection::{ProtectedDocument, ProtectionError, full_correction},
};
use stet_v2_desktop::runtime_events::{RuntimeEvents, engine_code, protection_code};
use stet_v2_desktop::{
    downloads, hardware, history_ui, hotkeys, lifecycle, models,
    profile_lease::{LeaseError, ProfileLease},
    review, settings_store, shortcuts, startup,
    state::{Deferred, Host},
};
use stet_v2_engine::{
    BackendConfig, BackendState, EngineError, LaunchRequest, OwnedBackend, ResetReason, Sampling,
    SamplingError,
};
use stet_v2_native::{Cancellation, CapturedTarget, NativeSession};
use stet_v2_store::diagnostics::RoutineOutcome;
use stet_v2_store::history::DeliveryState;
use tauri::{Emitter, LogicalSize, Manager, PhysicalPosition, State, WindowEvent};
use tauri_utils::config::WindowConfig;
use tokio_util::sync::CancellationToken;

const MAIN_WINDOW: &str = "main";

fn startup_command() -> Result<startup::LaunchCommand, String> {
    let executable = std::env::current_exe().map_err(|e| e.to_string())?;
    startup::resolve_command(&executable)
}

fn startup_status(host: &Host) -> Value {
    let command = startup_command();
    startup::status_from_registry(
        &startup::SystemRegistry,
        host.settings.boolean("general.startup_requested"),
        command.as_ref().map_err(String::as_str),
    )
}

fn apply_startup(host: &mut Host, enabled: bool) -> Result<(), String> {
    host.set_startup(&startup::SystemRegistry, &startup_command()?, enabled)
}

fn apply_startup_replace(host: &mut Host, expected: &str) -> Result<(), String> {
    host.replace_startup(&startup::SystemRegistry, &startup_command()?, expected)
}

fn dispatch_surface_action(
    host: &mut Host,
    view: &mut Value,
    name: &str,
    args: &Value,
    startup: impl FnOnce(&mut Host, bool) -> Result<(), String>,
    startup_replace: impl FnOnce(&mut Host, &str) -> Result<(), String>,
) -> Result<Option<Deferred>, String> {
    if name == "settings_set" && args["path"] == "general.startup_requested" {
        let enabled = args["value"]
            .as_bool()
            .ok_or("Startup must be true or false.")?;
        startup(host, enabled)?;
        Ok(None)
    } else if name == "startup_replace" {
        let expected = args["expected"]
            .as_str()
            .filter(|value| !value.is_empty())
            .ok_or("Missing registered startup command.")?;
        startup_replace(host, expected)?;
        Ok(None)
    } else {
        host.action(view, name, args)
    }
}
const CHAT_SYSTEM: &str = "You are Stet's local chat assistant. Answer the user's question in the same language. This is conversation only: you cannot edit the user's document, and nothing you write is pasted or copied automatically.";

fn fit_to_work_area(desired: (f64, f64), min: (f64, f64), work: (f64, f64)) -> (f64, f64) {
    fn axis(desired: f64, min: f64, work: f64) -> f64 {
        if !work.is_finite() || work <= 0.0 {
            return min;
        }
        desired.min(work).max(min.min(work))
    }
    (
        axis(desired.0, min.0, work.0),
        axis(desired.1, min.1, work.1),
    )
}

fn usable_work_area(work: (f64, f64), frame: (f64, f64)) -> (f64, f64) {
    ((work.0 - frame.0).max(1.0), (work.1 - frame.1).max(1.0))
}

fn center_position_in_work_area(
    work_origin: (i32, i32),
    work_size: (u32, u32),
    scale_factor: f64,
    logical_size: (f64, f64),
) -> (i32, i32) {
    let scale = if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    };
    let work_w = i32::try_from(work_size.0).unwrap_or(i32::MAX);
    let work_h = i32::try_from(work_size.1).unwrap_or(i32::MAX);
    let win_w =
        i32::try_from(((logical_size.0 * scale).round().max(1.0) as u32).min(work_size.0.max(1)))
            .unwrap_or(work_w);
    let win_h =
        i32::try_from(((logical_size.1 * scale).round().max(1.0) as u32).min(work_size.1.max(1)))
            .unwrap_or(work_h);
    let min_x = work_origin.0;
    let max_x = min_x
        .saturating_add(work_w)
        .saturating_sub(win_w)
        .max(min_x);
    let min_y = work_origin.1;
    let max_y = min_y
        .saturating_add(work_h)
        .saturating_sub(win_h)
        .max(min_y);
    let x = min_x
        .saturating_add(work_w.saturating_sub(win_w) / 2)
        .clamp(min_x, max_x);
    let y = min_y
        .saturating_add(work_h.saturating_sub(win_h) / 2)
        .clamp(min_y, max_y);
    (x, y)
}

fn same_monitor(a: &tauri::Monitor, b: &tauri::Monitor) -> bool {
    a.position() == b.position() && a.size() == b.size()
}

fn target_monitor_for_cursor(
    app: &tauri::AppHandle,
    window: &tauri::WebviewWindow,
) -> Option<tauri::Monitor> {
    if let Ok(cursor) = app.cursor_position()
        && let Ok(Some(monitor)) = app.monitor_from_point(cursor.x, cursor.y)
    {
        return Some(monitor);
    }
    if let Ok(Some(monitor)) = window.current_monitor() {
        return Some(monitor);
    }
    if let Ok(Some(monitor)) = app.primary_monitor() {
        return Some(monitor);
    }
    app.available_monitors()
        .ok()
        .and_then(|monitors| monitors.into_iter().next())
}

fn fit_window_on_monitor(
    window: &tauri::WebviewWindow,
    config: &WindowConfig,
    monitor: &tauri::Monitor,
) {
    let scale = monitor.scale_factor();
    let frame = window
        .outer_size()
        .ok()
        .zip(window.inner_size().ok())
        .map_or((0.0, 0.0), |(outer, inner)| {
            (
                f64::from(outer.width.saturating_sub(inner.width)) / scale,
                f64::from(outer.height.saturating_sub(inner.height)) / scale,
            )
        });
    let work = *monitor.work_area();
    let (width, height) = fit_to_work_area(
        (config.width, config.height),
        (
            config.min_width.unwrap_or(config.width),
            config.min_height.unwrap_or(config.height),
        ),
        usable_work_area(
            (
                f64::from(work.size.width) / scale,
                f64::from(work.size.height) / scale,
            ),
            frame,
        ),
    );
    let (x, y) = center_position_in_work_area(
        (work.position.x, work.position.y),
        (work.size.width, work.size.height),
        scale,
        (width + frame.0, height + frame.1),
    );
    // Position first so cross-DPI moves trigger WM_DPICHANGED before applying
    // the logical size, then re-assert the centered physical coordinates.
    let _ = window.set_position(PhysicalPosition::new(x, y));
    let _ = window.set_min_size(Some(LogicalSize::new(
        width.min(config.min_width.unwrap_or(0.0)),
        height.min(config.min_height.unwrap_or(0.0)),
    )));
    let _ = window.set_size(LogicalSize::new(width, height));
    let _ = window.set_position(PhysicalPosition::new(x, y));
}

fn fit_window(window: &tauri::WebviewWindow, config: &WindowConfig) {
    let monitor = window
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| window.primary_monitor().ok().flatten());
    let Some(monitor) = monitor else {
        return;
    };
    fit_window_on_monitor(window, config, &monitor);
}

fn place_window_on_cursor_monitor(app: &tauri::AppHandle, window: &tauri::WebviewWindow) {
    let Some(target) = target_monitor_for_cursor(app, window) else {
        return;
    };
    let visible = window.is_visible().unwrap_or(false);
    let minimized = window.is_minimized().unwrap_or(false);
    let on_target = window
        .current_monitor()
        .ok()
        .flatten()
        .is_some_and(|current| same_monitor(&current, &target));
    if visible && !minimized && on_target {
        return;
    }
    if let Some(config) = app
        .config()
        .app
        .windows
        .iter()
        .find(|config| config.label == MAIN_WINDOW)
    {
        fit_window_on_monitor(window, config, &target);
    } else {
        let scale = target.scale_factor();
        let size = window
            .outer_size()
            .ok()
            .map(|outer| {
                (
                    f64::from(outer.width) / scale,
                    f64::from(outer.height) / scale,
                )
            })
            .unwrap_or((760.0, 560.0));
        let work = *target.work_area();
        let (x, y) = center_position_in_work_area(
            (work.position.x, work.position.y),
            (work.size.width, work.size.height),
            scale,
            size,
        );
        let _ = window.set_position(PhysicalPosition::new(x, y));
    }
}

struct Shared {
    view: Value,
    cancel: CancellationToken,
    native_cancel: Cancellation,
    native_epochs: Option<Arc<stet_v2_native::NativeEpochs>>,
    host: Option<Host>,
    undo_clear_requested: bool,
    cancelled_by_close: bool,
    pending_capture: Option<Request>,
    pending_rerun: Option<Request>,
    capture_notify: Arc<tokio::sync::Notify>,
    edit_completion: Option<EditCompletion>,
    /// Set by window hide/close so the worker restarts the idle clocks once it settles.
    idle_touch_requested: bool,
}

type EditCompletion = tokio::sync::oneshot::Sender<Result<(), String>>;

/// Marks the operation worker as dead when its thread ends, including by panic. Without this a
/// worker that ended leaves "busy" latched forever, and every later trigger is either refused or
/// turned into a cancellation of an operation that no longer exists.
struct WorkerGuard(Option<Arc<Mutex<Shared>>>);

impl WorkerGuard {
    /// A planned shutdown is not a crash: leave the published state alone.
    fn disarm(&mut self) {
        self.0 = None;
    }
}

impl Drop for WorkerGuard {
    fn drop(&mut self) {
        let Some(shared) = self.0.take() else {
            return;
        };
        let mut state = match shared.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        state.edit_completion = None;
        if let Some(host) = state.host.as_mut() {
            let _ = host.events.record(
                "worker_stopped",
                RoutineOutcome::Stopped,
                Some(if std::thread::panicking() {
                    "panic"
                } else {
                    "worker_exit"
                }),
                Duration::ZERO,
            );
            host.clear_context();
            if host.chat.busy {
                host.chat.settle(Err(
                    "The operation worker stopped; the partial reply was discarded.".into(),
                ));
            }
            if matches!(
                host.download.status,
                "starting" | "downloading" | "extracting" | "verified"
            ) {
                host.download.status = "error";
                host.download.error = Some(
                    "The operation worker stopped. Files were kept; check the selected file before retrying."
                        .into(),
                );
            }
        }
        state.view["workerAlive"] = false.into();
        state.view["workerStopped"] = true.into();
        state.view["busy"] = false.into();
        clear_active_operation_fields(&mut state.view);
        state.view["eligible"] = false.into();
        let message = WORKER_STOPPED;
        state.view["availability"] = "Error".into();
        state.view["modelState"] = "Error".into();
        state.view["availabilityReason"] = message.into();
        state.view["modelStatus"] = message.into();
        state.view["status"] = message.into();
        state.view["hardware"] = Value::Null;
        let Shared { view, host, .. } = &mut *state;
        if let Some(host) = host.as_mut() {
            host.sync(view, "Error", Some(message));
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Request {
    name: String,
    job: u64,
    args: Value,
}

/// Starts a replacement worker on the receiver the controller just created. Production attaches
/// the Tauri worker; tests attach a recorder so the restart path is exercised without an app.
type WorkerSpawn = Arc<dyn Fn(mpsc::Receiver<Request>) + Send + Sync>;

/// One worker channel plus the spawn point a replacement needs. Cloned controllers share this,
/// so the hotkey pump and the Tauri commands always queue on the current worker, not a dead one.
struct WorkerLink {
    sender: Mutex<mpsc::Sender<Request>>,
    spawn: Mutex<Option<WorkerSpawn>>,
}

#[derive(Clone)]
struct Controller {
    shared: Arc<Mutex<Shared>>,
    worker: Arc<WorkerLink>,
}

/// The sentence every surface shows while the worker is gone. Recovery is one action away, not a
/// restart of the whole application.
const WORKER_STOPPED: &str = "The operation worker stopped. The captured text stays on screen; your next action starts a fresh worker.";
const WORKER_ACTION_INTERRUPTED: &str = "The operation worker stopped while the action was queued. A fresh worker was started; check the current state before trying again.";

impl Controller {
    fn new(shared: Arc<Mutex<Shared>>, sender: mpsc::Sender<Request>) -> Controller {
        Controller {
            shared,
            worker: Arc::new(WorkerLink {
                sender: Mutex::new(sender),
                spawn: Mutex::new(None),
            }),
        }
    }

    /// Called once from Tauri setup. Tests leave the spawn point unset, so a dead test worker is
    /// still reported instead of silently starting a thread no test controls.
    fn attach(&self, app: tauri::AppHandle) {
        let shared = self.shared.clone();
        self.attach_spawner(Arc::new(move |receiver| {
            let app = app.clone();
            let shared = shared.clone();
            std::thread::spawn(move || worker(app, shared, receiver));
        }));
    }

    fn attach_spawner(&self, spawn: WorkerSpawn) {
        if let Ok(mut slot) = self.worker.spawn.lock() {
            *slot = Some(spawn);
        }
    }

    /// Start a replacement worker. The caller holds the shared state lock, so two actions cannot
    /// race into two workers; the state reset and the new channel are one decision.
    fn restart_locked(&self, shared: &mut Shared) -> Result<(), String> {
        let spawn = self
            .worker
            .spawn
            .lock()
            .map_err(|_| "Operation worker unavailable")?
            .clone();
        let Some(spawn) = spawn else {
            return Err(WORKER_STOPPED.into());
        };
        let (sender, receiver) = mpsc::channel();
        shared.edit_completion = None;
        *self
            .worker
            .sender
            .lock()
            .map_err(|_| "Operation worker unavailable")? = sender;
        shared.view["workerAlive"] = true.into();
        shared.view["workerStopped"] = false.into();
        shared.view["busy"] = false.into();
        clear_active_operation_fields(&mut shared.view);
        shared.view["eligible"] = false.into();
        shared.view["cancelled"] = false.into();
        shared.view["availability"] = "Unloaded".into();
        shared.view["availabilityReason"] = Value::Null;
        shared.view["modelState"] = "Unloaded".into();
        shared.view["modelStatus"] = "Model unloaded. Load the model to continue.".into();
        shared.view["hardware"] = Value::Null;
        if let Some(host) = shared.host.as_mut() {
            host.clear_context();
        }
        shared.view["nativeReady"] = false.into();
        shared.view["nativeError"] = Value::Null;
        // The old worker owned the capture and proof authority. Keep the original text so it can
        // still be copied, but no stale review admits an edit or replacement.
        shared.view["job"] = 0.into();
        shared.view["corrected"] = Value::Null;
        shared.view["segments"] = json!([]);
        shared.view["stream"] = "".into();
        shared.view["rejected"] = Value::Null;
        shared.view["delivery"] = Value::Null;
        shared.view["retryArmed"] = false.into();
        shared.view["undoAvailable"] = false.into();
        shared.view["undoCopyOriginal"] = false.into();
        shared.view["undoExpiresAt"] = Value::Null;
        shared.view["taskChanged"] = false.into();
        shared.view["capturedTask"] = Value::Null;
        shared.view["rerunSelection"] = Value::Null;
        shared.view["capturedStrength"] = Value::Null;
        shared.view["capturedTemplate"] = Value::Null;
        shared.view["captureInfo"] = Value::Null;
        shared.view["revision"] = (shared.view["revision"].as_u64().unwrap_or(0) + 1).into();
        shared.view["status"] =
            "A fresh operation worker started. The previous review cannot be replaced; capture again to continue."
                .into();
        if let Some(host) = shared.host.as_mut() {
            host.writing_requests = None;
        }
        spawn(receiver);
        Ok(())
    }

    /// Queue on the live worker. If the channel closes after admission, restart but refuse the
    /// old action: it must be admitted again against the replacement worker's fresh state.
    fn send_locked(&self, shared: &mut Shared, request: Request) -> Result<(), String> {
        if shared.view["workerAlive"] == false {
            self.restart_locked(shared)?;
            return Err(WORKER_ACTION_INTERRUPTED.into());
        }
        let sender = self
            .worker
            .sender
            .lock()
            .map_err(|_| "Operation worker unavailable")?
            .clone();
        match sender.send(request) {
            Ok(()) => Ok(()),
            Err(mpsc::SendError(_request)) => {
                self.restart_locked(shared)?;
                Err(WORKER_ACTION_INTERRUPTED.into())
            }
        }
    }

    fn send_shutdown(&self) {
        if let Ok(sender) = self.worker.sender.lock() {
            let _ = sender.send(Request {
                name: "shutdown".into(),
                job: 0,
                args: Value::Null,
            });
        }
    }
}

fn record_event(
    shared: &Arc<Mutex<Shared>>,
    event: &str,
    outcome: RoutineOutcome,
    reason: Option<&str>,
    elapsed: Duration,
) {
    let events: Option<RuntimeEvents> = shared
        .lock()
        .ok()
        .and_then(|state| state.host.as_ref().map(|host| host.events.clone()));
    if let Some(events) = events
        && let Err(error) = events.record(event, outcome, reason, elapsed)
    {
        set(shared, |view| view["routineLogError"] = json!(error));
    }
}

fn record_action_refusal(shared: &Arc<Mutex<Shared>>, event: &str, action: &str, error: &str) {
    let snapshot = shared.lock().ok().and_then(|state| {
        state.host.as_ref().map(|host| {
            (
                host.events.clone(),
                state.view["job"].as_u64().unwrap_or(0),
                state.view["revision"].as_u64().unwrap_or(0),
                state.view["operation"].as_u64().unwrap_or(0),
            )
        })
    });
    let code = match error {
        "No eligible correction. Rerun from the original to recover." => "no_eligible_correction",
        "Busy. The next selection is not queued." => "busy",
        "This review is stale. Refresh the current job." => "stale_job",
        "The proof changed. Review the current result before acting." => "stale_revision",
        "Replacement already attempted" => "already_attempted",
        "No completed correction" | "No complete review" => "no_completed_correction",
        "Native helper unavailable" => "native_unavailable",
        "No native target authority" => "missing_capture",
        WORKER_STOPPED | WORKER_ACTION_INTERRUPTED => "worker_stopped",
        value if value.starts_with("The task selection changed after this capture.") => {
            "task_changed"
        }
        value if value.starts_with("This correction cannot be replaced") => "correction_ineligible",
        _ => "operation_refused",
    };
    if let Some((events, job, revision, operation)) = snapshot
        && let Err(error) =
            events.record_action_refusal(event, action, code, job, revision, operation)
    {
        set(shared, |view| view["routineLogError"] = json!(error));
    }
}

fn operation_code(name: &str) -> &'static str {
    match name {
        "load" | "load_on_capture" => "model_load",
        "model_restart" => "model_restart",
        "model_unload" => "model_unload",
        "capture" | "retry_capture" => "capture",
        "rerun" => "rerun",
        "correct_each_line" => "correct_each_line",
        "replace" => "replace",
        "undo" => "undo",
        "retry" => "retry_arm",
        "cancel" => "cancel",
        "choose_model" | "choose_server" => "file_picker",
        "download_start" => "download",
        "chat_send" => "chat",
        "edit" | "save_edit" | "keep_all" => "review_edit",
        "discard" => "discard",
        _ => "other_operation",
    }
}

/// The plain-language phase of the operation actually running. The webview and the tray
/// both read this one string, so the surface never has to guess what "busy" means.
fn operation_phase(name: &str) -> &'static str {
    match name {
        "load" | "load_on_capture" => "Loading model",
        "model_restart" => "Restarting model",
        "model_unload" => "Unloading model",
        "capture" => "Capturing selection",
        "retry_capture" => "Rechecking selection",
        "rerun" => "Correcting",
        "correct_each_line" => "Correcting each line",
        "replace" => "Replacing selection",
        "undo" => "Undoing replacement",
        "discard" => "Closing review",
        "download_start" => "Downloading",
        "choose_server" | "choose_model" => "Choosing a file",
        "chat_send" => "Asking the model",
        "edit" | "save_edit" | "keep_all" => "Updating review",
        "clipboard_restore" => "Restoring clipboard",
        "clipboard_keep" => "Keeping clipboard",
        "shutdown" => "Closing Stet",
        _ => "Working",
    }
}

/// One short line for the on-screen status card: the first sentence of the real reason, so a
/// refused capture says what happened instead of repeating "capture failed".
fn panel_failure_notice(error: &str) -> &str {
    error.split_once(". ").map_or(error, |(lead, _)| lead)
}

/// Operations whose failure can reach the Review banner, which exists only for a job with no
/// accepted output. Their status line names the outcome in a few words; the banner carries the
/// full reason once.
fn correction_operation(code: &str) -> bool {
    matches!(code, "capture" | "rerun" | "correct_each_line")
}

/// Publish a failed operation so every surface can explain it: the status line, the reusable
/// failure record for Models/Welcome, and a factual model sentence instead of a stale action.
fn settle_failure(shared: &Arc<Mutex<Shared>>, operation: &str, error: String, cancelled: bool) {
    let failure_operation = operation_code(operation);
    let closed = shared
        .lock()
        .ok()
        .is_some_and(|mut state| std::mem::take(&mut state.cancelled_by_close));
    if !cancelled {
        record_action_refusal(shared, "operation_failed", failure_operation, &error);
    }
    set(shared, |view| {
        view["eligible"] = false.into();
        if operation == "retry_capture" {
            view["retryArmed"] = false.into();
            view["retryArmedAtMs"] = Value::Null;
        }
        if cancelled {
            view["lastFailure"] = Value::Null;
            if closed {
                view["status"] =
                    "Window closed; the running operation was cancelled. Nothing was applied."
                        .into();
                if matches!(failure_operation, "model_load" | "model_restart") {
                    view["modelStatus"] =
                        "Model loading cancelled. Load the model to try again.".into();
                }
                return;
            }
            if matches!(failure_operation, "model_load" | "model_restart") {
                let reason = "Model loading cancelled. Load the model to try again.";
                view["status"] = reason.into();
                view["modelStatus"] = reason.into();
                return;
            }
            if failure_operation == "download" {
                view["status"] =
                    "Download cancelled. Files were kept; the selection was not changed.".into();
                return;
            }
            if correction_operation(failure_operation)
                && view["job"].as_u64().unwrap_or(0) != 0
                && view["corrected"].is_null()
            {
                view["status"] = "Correction cancelled \u{2014} nothing was applied.".into();
                return;
            }
            view["status"] = error.clone().into();
            return;
        }
        // The Review banner quotes the full reason only while a refused correction still has no
        // accepted output. A failed Replace or manual edit keeps its correction on screen, so
        // its status line must keep the real cause.
        let banner_carries_reason =
            view["job"].as_u64().unwrap_or(0) != 0 && view["corrected"].is_null();
        view["status"] = if banner_carries_reason && correction_operation(failure_operation) {
            match failure_operation {
                "capture" => "Capture failed \u{2014} nothing was corrected.",
                "replace" => "Replacement failed \u{2014} your original is unchanged.",
                _ => "Correction refused \u{2014} nothing was applied.",
            }
            .into()
        } else {
            error.clone().into()
        };
        view["lastFailure"] = json!({
            "operation": failure_operation,
            "reason": error,
        });
        if view["availability"] == "Ready" {
            view["modelStatus"] = "Model ready.".into();
        }
    });
}

/// When a failed or cancelled follow-up operation (such as a refused capture or a failed
/// `load_on_capture`) left an already-completed, unattempted proof untouched, keep that
/// preserved proof eligible for Replace and clear any transient cancelled flag.
fn restore_preserved_proof_eligibility(shared: &Arc<Mutex<Shared>>, preserved_eligible: bool) {
    if !preserved_eligible {
        return;
    }
    set(shared, |view| {
        if view["corrected"].is_string() {
            view["cancelled"] = false.into();
            view["eligible"] = (view["taskChanged"] != true).into();
        }
    });
}

fn reported_engine_reason(shared: &Arc<Mutex<Shared>>, event: &str, error: &EngineError) -> String {
    reported_engine_reason_with_recovery(shared, event, error, false)
}

fn reported_engine_reason_with_recovery(
    shared: &Arc<Mutex<Shared>>,
    event: &str,
    error: &EngineError,
    recovered: bool,
) -> String {
    record_event(
        shared,
        event,
        if matches!(error, EngineError::Cancelled) {
            RoutineOutcome::Stopped
        } else {
            RoutineOutcome::Failed
        },
        Some(engine_code(error)),
        Duration::ZERO,
    );
    if recovered {
        match error {
            EngineError::Http => {
                "The local model timed out or reset this request, but stayed loaded and ready. Try again.".into()
            }
            EngineError::BackendStatus {
                status: status @ 500..=599,
                ..
            } => format!(
                "The local server hit a temporary error (HTTP {status}), but stayed loaded and ready. Try again."
            ),
            EngineError::Protocol => {
                "The local server returned an incomplete response, but stayed loaded and ready. Try again.".into()
            }
            _ => engine_reason(error),
        }
    } else {
        engine_reason(error)
    }
}

fn observe_backend_state(shared: &Arc<Mutex<Shared>>, observed: BackendState) {
    match observed {
        BackendState::Ready => {
            if shared
                .lock()
                .is_ok_and(|state| state.view["availability"] == "Error")
            {
                model_phase(shared, "Ready", "Model ready.");
            }
        }
        BackendState::Error(error)
            if shared
                .lock()
                .is_ok_and(|state| state.view["availability"] != "Error") =>
        {
            model_phase(shared, "Error", &engine_reason(&error));
            record_event(
                shared,
                "backend_failed",
                RoutineOutcome::Failed,
                Some(engine_code(&error)),
                Duration::ZERO,
            );
        }
        _ => {}
    }
}

fn set(shared: &Arc<Mutex<Shared>>, apply: impl FnOnce(&mut Value)) {
    if let Ok(mut state) = shared.lock() {
        apply(&mut state.view);
    }
}

/// How many times longer the model's answer is than the selection, when it is at least twice
/// as long and long enough to read as an answer rather than a correction.
///
/// A correction stays close to the length of what it corrects. A refusal that follows an
/// answer at least twice the selected length is not the model reflowing a paragraph: it did
/// what the text asked instead of editing it, which is what a model does with content that is
/// itself a request. Whitespace is ignored so a layout change cannot hide it.
fn answer_multiple(original: &str, answer: &str) -> Option<usize> {
    let selected = original.chars().filter(|c| !c.is_whitespace()).count();
    let written = answer.chars().filter(|c| !c.is_whitespace()).count();
    if selected < 200 || written < selected.saturating_mul(2) {
        return None;
    }
    Some((written + selected / 2) / selected)
}

fn protocol_or_reasoning_leak(original: &str, answer: &str) -> bool {
    if !original.contains("STET_CONTENT_") && answer.contains("STET_CONTENT_") {
        return true;
    }
    if !original.contains("<think>")
        && !original.contains("</think>")
        && (answer.contains("<think>") || answer.contains("</think>"))
    {
        return true;
    }
    [
        "\nWait,",
        "\nEdits:",
        "\n(Note:",
        "\nNote:",
        "\nPolished version:",
    ]
    .iter()
    .any(|marker| !original.contains(marker) && answer.contains(marker))
}

/// Name the one refusal cause the model's own gate cannot see: it answered the text or leaked
/// wrapper/reasoning tokens.
///
/// The gate refuses what it can measure; it cannot tell a correction from a reply or a
/// reasoning spill. The cause leads, so the reason's own closing advice ("choose a different
/// model…") stays the only next action in the sentence.
fn name_answer_instead_of_correction(
    reason: String,
    error: &EngineError,
    original: &str,
    answer: &str,
) -> String {
    if !matches!(error, EngineError::Admission(_)) {
        return reason;
    }
    if protocol_or_reasoning_leak(original, answer) {
        return format!(
            "The model leaked internal prompt markers or reasoning notes into its reply instead of returning only the edited text (common with hybrid-reasoning models). {reason}"
        );
    }
    match answer_multiple(original, answer) {
        Some(times) => format!(
            "The model wrote about {times} times as much text as you selected, which usually means it answered the text instead of correcting it. {reason}"
        ),
        None => reason,
    }
}

fn engine_reason(error: &EngineError) -> String {
    match error {
        EngineError::TemplateMismatch => "The server's chat template differs from the selected GGUF. Choose a matching server and model; capture remains disabled.".into(),
        EngineError::UnsupportedTemplate => "This model has no usable chat template for Stet's task messages. Choose a compatible GGUF.".into(),
        EngineError::ModelMetadata => "The selected GGUF metadata could not be read. Check the file and choose a valid model.".into(),
        // A stored sampler value outside its accepted range is refused before any request
        // is sent: it is never clamped and never silently replaced.
        EngineError::Sampling(error) => match error {
            SamplingError::Temperature => "The stored sampling temperature is outside 0.0–2.0. Set a valid value in Settings · Writing or Chat; the correction was refused before anything was sent.".into(),
            SamplingError::TopK => "The stored sampling top_k is outside 1–65536. Set a valid value in Settings · Writing or Chat; the correction was refused before anything was sent.".into(),
            SamplingError::TopP => "The stored sampling top_p is outside 0.0–1.0. Set a valid value in Settings · Writing or Chat; the correction was refused before anything was sent.".into(),
            SamplingError::MinP => "The stored sampling min_p is outside 0.0–1.0. Set a valid value in Settings · Writing or Chat; the correction was refused before anything was sent.".into(),
        },
        EngineError::Admission(CorrectionError::Protection(ProtectionError::LayoutMismatch)) => {
            "The model changed the document's line breaks or layout. Nothing was replaced and your original is retained. Choose a different model or strength, or correct a smaller selection.".into()
        }
        EngineError::Admission(error) => format!(
            "The model's output was rejected: {}. Nothing was replaced and your original is retained. Rerun from the original, or choose a different strength or model.",
            admission_phrase(error)
        ),
        EngineError::ContextOverflow => "The selection and task exceed this model's context capacity. Copy the original if needed, then discard this review and select less text; nothing was truncated.".into(),
        EngineError::Protocol => "The local server returned an incomplete or unsupported response. Load the model again before retrying.".into(),
        EngineError::ResponseTooLarge => "The local server's response exceeded the supported transport size. No result will be applied.".into(),
        EngineError::LoadingDeadline => "The model did not become ready within the loading deadline. Check the selected local server and model, then load again.".into(),
        EngineError::Configuration => "Stet has no usable local server and model configuration. Choose the local server file and the GGUF model, then load the model.".into(),
        EngineError::Spawn => "The selected local server could not be started. Check its executable and the files beside it.".into(),
        EngineError::Exited(code) => format!("The local server exited with code {code}. Load the model again before retrying."),
        EngineError::UnsupportedArchitecture { exit_code } => format!("The selected server does not support this model's architecture (exit code {exit_code}). Choose a newer llama.cpp server that supports the selected model; loading the same server again will not fix it."),
        EngineError::Http => "The request to the local server failed or timed out. Load the model again before retrying.".into(),
        EngineError::BackendStatus {
            endpoint,
            status: status @ 500..=599,
        } => format!("The local server returned a temporary error on {endpoint} (HTTP {status}). Load the model again before retrying."),
        EngineError::BackendStatus { endpoint, status } => format!("The local server rejected {endpoint} (HTTP {status}). This server build may not support that request."),
        EngineError::UnsupportedHardware => "The selected local server does not report the launch options Stet needs. Choose a server build that supports them.".into(),
        EngineError::DeviceUnavailable => "The local server has no usable CUDA device. Load again when the device is available, or choose Auto or CPU in Models.".into(),
        EngineError::HardwareConflict => "CUDA cannot be combined with 0 GPU layers, so this saved combination cannot be launched.".into(),
        EngineError::Cancelled => "The operation was cancelled before any replacement. Your original is retained; rerun from the original if you still want the correction.".into(),
    }
}

/// One lowercase clause for an admission refusal; the routine log carries the code, the
/// status line carries this sentence, and no Rust enum ever reaches the owner.
fn admission_phrase(error: &CorrectionError) -> &'static str {
    match error {
        CorrectionError::Protection(ProtectionError::MarkerMismatch) => {
            "it changed or dropped text that must stay exactly as written (a protected term, link, code span or marker)"
        }
        CorrectionError::Protection(ProtectionError::LayoutMismatch) => {
            "it changed the document's line breaks or layout"
        }
        CorrectionError::Protection(ProtectionError::SyntaxMismatch) => {
            "it changed the document's formatted syntax or markup"
        }
        CorrectionError::Protection(ProtectionError::EmptyOutput) => "it returned no text",
        CorrectionError::Protection(ProtectionError::EmptySelection) => {
            "there was no editable selection"
        }
        CorrectionError::Protection(ProtectionError::TooLarge) => "the selection is too large",
        CorrectionError::Protection(ProtectionError::InvalidSpan) => {
            "the selection bounds were not valid"
        }
        CorrectionError::Protection(ProtectionError::InvalidTerms) => {
            "a protected term was not valid"
        }
        CorrectionError::Protection(ProtectionError::AmbiguousEdit) => "the edit was ambiguous",
        CorrectionError::Protection(ProtectionError::UnsupportedSyntax) => {
            "the protected syntax is not supported"
        }
        CorrectionError::IncompleteOutput => "it stopped before finishing a complete correction",
        CorrectionError::ProtocolFailure => {
            "its reply was not a usable correction (it may have echoed the boundaries instead of correcting)"
        }
        CorrectionError::StaleResult => "the result belonged to an earlier request",
        CorrectionError::Cancelled => "the correction was cancelled",
        CorrectionError::AlreadyAttempted => {
            "this correction already had its one replacement attempt"
        }
        CorrectionError::NotComplete => "no complete correction was available",
        CorrectionError::OutputLengthAnomaly => {
            "it dropped too much text or added unrelated text instead of editing"
        }
    }
}

fn protection_phrase(error: ProtectionError) -> &'static str {
    match error {
        ProtectionError::EmptySelection => "no editable selection",
        ProtectionError::TooLarge => "the selection is too large",
        ProtectionError::InvalidSpan => "the selection bounds are not valid",
        ProtectionError::InvalidTerms => "a protected term is not valid",
        ProtectionError::MarkerMismatch => "the protected structure changed",
        ProtectionError::LayoutMismatch => "the line breaks changed",
        ProtectionError::SyntaxMismatch => "the formatted syntax changed",
        ProtectionError::EmptyOutput => "the text is empty",
        ProtectionError::AmbiguousEdit => "the edit is ambiguous",
        ProtectionError::UnsupportedSyntax => "the protected syntax is not supported",
    }
}

use stet_v2_desktop::runtime_events::{Refusal, parse_refusal};

const PANIC_REDACTED_NOTICE: &str = "panic recorded (payload redacted)";

fn format_emergency_panic(file: &str, line: u32, ts: u64) -> (String, String) {
    let location = stet_v2_desktop::runtime_events::sanitize_panic_location(file, line);
    (
        format!("stet panic at {location}: {PANIC_REDACTED_NOTICE}"),
        format!("[{ts}] {location} - {PANIC_REDACTED_NOTICE}"),
    )
}

/// One actionable sentence for a capture refusal. Every branch says what Stet saw and what
/// the owner can do next; the raw code and its diagnostics never reach the panel.
fn capture_reason(refusal: &Refusal<'_>) -> String {
    let (lead, recovery) = match refusal.code {
        "own_window" => (
            "Stet cannot capture from its own window",
            "Click into your editor, select the text, and press F9 there.",
        ),
        "target_lost" => (
            "Stet could not verify the focused editor window",
            "Click into your editor, reselect the text, and press F9 there.",
        ),
        "timeout" => (
            "The editor did not answer Stet in time",
            "Try again, or reselect the text if the editor stays busy.",
        ),
        "unsupported" => (
            "Stet could not read a selection from this control",
            "Select the text and press F9 there; if it keeps failing, try another editor control.",
        ),
        "unsupported_clipboard_format" => (
            "The clipboard holds a format Stet cannot safely restore",
            "Copy ordinary text to the clipboard before retrying, or use an editor that exposes the selection directly.",
        ),
        "clipboard_changed" => (
            "The clipboard changed before Stet could copy the selection",
            "Reselect the text and press F9 again.",
        ),
        "known_empty" | "empty" => (
            "No text is selected",
            "Select the passage you want corrected, then press F9.",
        ),
        "protected" => (
            "That is a password field",
            "Select ordinary text; Stet never reads password fields.",
        ),
        "multiple_ranges" => (
            "The selection has more than one separate range",
            "Select one continuous passage and press F9 again.",
        ),
        "ambiguous" => (
            "Stet could not confirm which text is selected",
            "Reselect the passage and press F9 again.",
        ),
        "denied" => (
            "The application refused to share its selection",
            "Try reselecting, or copy the text into an editor that Stet can read.",
        ),
        "elevated" => (
            "That window runs elevated, so Stet cannot read it",
            "Run Stet at the same level, or use an editor that is not elevated.",
        ),
        "terminal" => (
            "Terminal windows do not expose a verifiable selection",
            "Copy the text into an editor and correct it there.",
        ),
        "truncated" => (
            "The selection is larger than Stet can read at once",
            "Select less text and press F9 again.",
        ),
        "keys_held" => (
            "A key was still held when capture started",
            "Release the keys, then press F9 again.",
        ),
        "shortcut_target_changed" => (
            "Focus moved after the shortcut was pressed",
            "Reselect the passage in your editor and press F9 again.",
        ),
        "focus_lost" => (
            "Focus left the editor before Stet could read it",
            "Click back into the editor and press F9 again.",
        ),
        "target_mismatch" => (
            "The text control changed since the selection was read",
            "Reselect the original text and press F9 again.",
        ),
        "stale_original" => (
            "The selected text changed since it was read",
            "Reselect the original text and press F9 again.",
        ),
        "hung_broker" => (
            "Stet's selection helper stopped responding",
            "Try again; if it repeats, restart Stet.",
        ),
        "sidecar_timeout" => (
            "Stet's selection helper timed out",
            "Try again; if it repeats, restart Stet.",
        ),
        "sidecar_spawn_failed"
        | "not_running"
        | "protocol"
        | "io"
        | "remote_error"
        | "unknown_outcome"
        | "helper_unavailable" => (
            "Stet's selection helper is unavailable",
            "Restart Stet, then press F9 again.",
        ),
        _ => (
            "Stet could not read the selection",
            "Select the text in your editor and press F9 there.",
        ),
    };
    format!("{lead}. {recovery}")
}

fn record_routine_event(
    shared: &Arc<Mutex<Shared>>,
    write: impl FnOnce(&RuntimeEvents) -> Result<(), String>,
) {
    let events: Option<RuntimeEvents> = shared
        .lock()
        .ok()
        .and_then(|state| state.host.as_ref().map(|host| host.events.clone()));
    if let Some(events) = events
        && let Err(error) = write(&events)
    {
        set(shared, |view| view["routineLogError"] = json!(error));
    }
}

/// Capture selection via native session and log either the method (`uia`/`clipboard_capture`)
/// or the exact content-free refusal code into `events.jsonl`.
fn capture_target_with_log(
    session: &mut NativeSession,
    shared: &Arc<Mutex<Shared>>,
    job: u64,
    args: &Value,
) -> Result<CapturedTarget, String> {
    let trigger = args["trigger"].as_u64().unwrap_or(0x78) as u32;
    let origin = args.get("captureOrigin").map(|focus| {
        (
            focus["window"].as_u64().unwrap_or(0),
            focus["pid"].as_u64().unwrap_or(0) as u32,
            focus["control"].as_u64().unwrap_or(0),
        )
    });
    let target = session
        .capture_from(job, trigger, origin)
        .map_err(|error| explain_capture_failure(shared, error))?;
    record_routine_event(shared, |events| {
        events.record_capture_completed_with_details(
            target.capture_method().code(),
            job,
            target.selection_proven(),
            target.selection_units(),
            target.control_type(),
        )
    });
    Ok(target)
}

/// Protect captured text and record content-free protection refusals before failing.
fn protect_capture_selection(
    shared: &Arc<Mutex<Shared>>,
    original: &str,
    terms: &[String],
) -> Result<ProtectedDocument, String> {
    full_correction(original, terms).map_err(|error| {
        record_routine_event(shared, |events| {
            events.record(
                "capture_protection_refused",
                RoutineOutcome::Failed,
                Some(protection_code(&error)),
                Duration::ZERO,
            )
        });
        format!(
            "This selection cannot be protected safely ({}). Nothing was replaced; copy the original or select less text.",
            protection_phrase(error)
        )
    })
}

/// Report a native capture refusal, then return the sentence the owner reads.
fn explain_capture_failure(shared: &Arc<Mutex<Shared>>, error: String) -> String {
    let refusal = if let Some(prefix) = error.strip_prefix("sidecar ") {
        Refusal {
            code: if prefix.starts_with('`') && prefix.contains(" exceeded its ") {
                "sidecar_timeout"
            } else if prefix.starts_with("unresponsive") {
                "hung_broker"
            } else {
                "helper_unavailable"
            },
            phase: None,
            control_type: None,
            hresult: None,
            stage: None,
        }
    } else if let Some(refusal) = parse_refusal(&error) {
        refusal
    } else {
        return error;
    };
    record_routine_event(shared, |events| {
        events.record_capture_refusal(
            refusal.code,
            refusal.control_type,
            refusal.hresult,
            refusal.stage,
        )
    });
    let reason = capture_reason(&refusal);
    shared
        .lock()
        .map(|state| binding_instruction(&state.view, &reason))
        .unwrap_or(reason)
}

fn capture_origin_pid(args: &Value) -> Option<u32> {
    args.get("captureOrigin")
        .and_then(|focus| focus.get("pid"))
        .and_then(Value::as_u64)
        .and_then(|pid| u32::try_from(pid).ok())
}

fn capture_origin_is_own_window(args: &Value) -> bool {
    capture_origin_pid(args) == Some(std::process::id())
}

fn capture_and_protect(
    session: &mut NativeSession,
    shared: &Arc<Mutex<Shared>>,
    next_job: u64,
    args: &Value,
    selection: &stet_v2_desktop::state::RunSelection,
    cancel: &CancellationToken,
) -> Result<
    (
        CapturedTarget,
        ProtectedDocument,
        stet_v2_core::correction::Options,
    ),
    String,
> {
    let target = capture_target_with_log(session, shared, next_job, args)?;
    if cancel.is_cancelled() {
        return Err("Capture cancelled; no replacement attempted".into());
    }
    let document = protect_capture_selection(shared, target.original(), &selection.terms)?;
    let options = selection.options()?;
    Ok((target, document, options))
}

/// Captures the review-surface fields of `Shared::view` so a speculative view update
/// (such as showing a newly frozen selection while `load_on_capture` starts the model)
/// can be rolled back cleanly if the model load fails or is cancelled.
struct ReviewViewSnapshot {
    fields: Vec<(&'static str, Value)>,
}

impl ReviewViewSnapshot {
    const KEYS: &'static [&'static str] = &[
        "job",
        "original",
        "corrected",
        "segments",
        "rejected",
        "eligible",
        "delivery",
        "retryArmed",
        "undoAvailable",
        "undoCopyOriginal",
        "stream",
        "taskChanged",
        "rerunSelection",
        "captureInfo",
        "capturedTask",
        "capturedStrength",
        "capturedTemplate",
        "revision",
    ];

    fn capture(view: &Value) -> Self {
        let fields = Self::KEYS
            .iter()
            .map(|&key| (key, view[key].clone()))
            .collect();
        Self { fields }
    }

    fn restore(self, view: &mut Value) {
        for (key, value) in self.fields {
            view[key] = value;
        }
    }
}

fn binding_instruction(view: &Value, text: &str) -> String {
    text.replace(
        "F9",
        view["reviewBinding"]
            .as_str()
            .unwrap_or("your Review shortcut"),
    )
}

/// The one wire shape for a `Delivery` verdict, shared by replace and undo.
/// `proofConsumed` is always present: the webview must never infer proof
/// consumption from `events == 0` when a pasted copy-paste of this JSON at a
/// second site omits it again.
fn delivery_view(delivery: &stet_v2_native::Delivery) -> Value {
    json!({
        "outcome": delivery.outcome,
        "clipboard": delivery.clipboard,
        "events": delivery.inserted_events,
        "proofConsumed": delivery.proof_consumed,
        "receipt": delivery.receipt,
        "undoAvailable": delivery.undo_available,
        "undoCopyOriginal": delivery.undo_copy_original,
        "partialClipboardRestore": delivery.partial_clipboard_restore,
    })
}

/// True when a native delivery completed cleanly (`verified` by readback or
/// `applied` after a confirmed paste chord + clipboard receipt on a target
/// without full UIA readback).
fn delivery_settled(outcome: &str) -> bool {
    matches!(outcome, "verified" | "applied")
}

fn delivery_reason(outcome: &str) -> &'static str {
    if outcome.starts_with("refused(stale_job)") {
        "Nothing was replaced because the saved editor target is no longer valid. Choose Retry replacement or Discard."
    } else if outcome.starts_with("refused(shortcut_target_changed)") {
        "Nothing was replaced because focus moved away from the editor before pasting. Copy corrected remains available."
    } else if outcome.starts_with("refused(unsupported_clipboard_format)") {
        "The clipboard holds a private format Stet cannot preserve. Copy plain text first and try Replace selection again, or choose Copy corrected."
    } else if outcome.starts_with("refused(clipboard_recovery_pending)") {
        "Replacement was refused before any paste. An earlier clipboard is still held for recovery: resolve the recovery notice in Review, then try again."
    } else if outcome.starts_with("refused(target_mismatch)") {
        "Stet could not verify the original text control. Nothing was replaced. Choose Retry replacement, then reselect the original in your editor and press F9."
    } else if outcome.starts_with("refused(unsupported)") {
        "The editor's selection could not be read again. Nothing was replaced. Copy corrected remains available."
    } else if outcome.starts_with("refused(helper_protocol)") {
        "Replacement was refused before any paste because the editor helper stopped responding. The helper restarts on the next capture. Copy corrected remains available for recovery."
    } else if outcome.starts_with("refused(") || outcome.starts_with("sidecar ") {
        "Replacement was refused before any paste. Copy corrected remains available for recovery."
    } else if outcome == "verified" {
        "Replacement verified."
    } else if outcome == "applied" {
        "Replacement applied."
    } else if outcome == "cancelled" {
        "Replacement cancelled before pasting. Your original is unchanged."
    } else {
        "Check the result in your editor before starting another replacement. Copy corrected remains available for recovery."
    }
}

fn undo_reason(outcome: &str) -> &'static str {
    if outcome == "verified" {
        "Undo verified. The original text is back."
    } else if outcome == "applied" {
        "Undo applied. The original text is back."
    } else if outcome.starts_with("refused(undo_stale_original)") {
        "The original range changed since the replacement. Copy original to recover it."
    } else if outcome.starts_with("refused(undo_not_minted)") {
        "No live undo token. Copy original to recover the text."
    } else if outcome.starts_with("refused(") {
        "Undo was refused. Copy original remains available for recovery."
    } else {
        "Check the result in your editor. Copy original remains available for recovery."
    }
}

/// The explicit clipboard path shared by the Copy command and silent mode: the whole admitted
/// text or a refusal. Text is never truncated or silently coerced.
fn clipboard_text(text: &str) -> Result<&str, String> {
    if text.is_empty() {
        return Ok(text);
    }
    if text.contains('\0') || text.chars().count() > 100_000 {
        return Err("Clipboard text is unsupported".into());
    }
    Ok(text)
}

fn publish_clipboard_text(text: &str) -> Result<usize, String> {
    let text = clipboard_text(text)?;
    if text.is_empty() {
        return Ok(0);
    }
    stet_v2_native::copy_to_clipboard(text).map_err(|error| format!("Copy failed: {error}"))?;
    Ok(text.chars().count())
}

/// Silent mode's verification gate. It delivers only the same complete, eligible, uncancelled
/// proof that Review would let the owner replace or copy; `Ok(None)` means the admitted text is
/// unchanged and nothing needs delivering.
fn silent_admitted_text(view: &Value) -> Result<Option<String>, String> {
    if view["cancelled"] == true {
        return Err("the capture was cancelled".into());
    }
    if view["taskChanged"] == true {
        return Err(
            "the task, template or strength selection changed after the capture, so this result was not verified for copying"
                .into(),
        );
    }
    if view["eligible"] != true {
        return Err("the correction did not pass the result gates".into());
    }
    match view["corrected"].as_str() {
        Some("") => Err("the admitted correction is empty".into()),
        Some(text) if view["original"].as_str() == Some(text) => Ok(None),
        Some(text) => Ok(Some(text.to_owned())),
        None => Err("no complete correction is available".into()),
    }
}

const SILENT_NO_CHANGES: &str = "No changes found.";

/// How silent mode delivered an admitted change.
#[derive(Debug, PartialEq, Eq)]
enum SilentDelivery {
    /// Replaced in the source editor (`verified` by read-back or `applied` via
    /// confirmed paste chord + clipboard receipt on a non-UIA-readback editor).
    Applied(usize, &'static str),
    /// The replacement was refused before any paste, so the text was copied instead.
    Copied(usize, String),
    /// A paste was attempted but could not be verified; the editor must be checked.
    Unverified(String),
}

fn silent_applied_notice(characters: usize) -> String {
    format!(
        "Silent mode applied the correction ({characters} characters) in place. Silent mode is not semantic screening: it can still reword text, so check the result in your editor."
    )
}

fn silent_copied_notice(characters: usize, reason: &str) -> String {
    format!(
        "Silent mode could not apply the correction ({reason}); it copied {characters} characters to the clipboard instead. Nothing was replaced or pasted."
    )
}

fn silent_unverified_notice(outcome: &str) -> String {
    format!(
        "Silent mode pasted the correction but could not verify it ({outcome}). Check your editor before continuing."
    )
}

fn silent_copy_failed_notice(reason: &str) -> String {
    format!(
        "Silent mode could not deliver the corrected text: {reason}. Nothing was replaced or pasted; the correction stays in Review so Copy corrected can be retried."
    )
}

fn silent_nothing_notice(reason: &str) -> String {
    format!("Silent mode applied nothing: {reason}. Nothing was replaced or pasted.")
}

fn silent_osd_summary(notice: &str) -> &str {
    if notice.starts_with("Silent mode applied nothing") {
        "Nothing applied. Open Stet for details."
    } else if notice.starts_with("Silent mode applied ") {
        "Correction applied."
    } else if notice.starts_with("Silent mode could not apply") {
        "Could not apply. Copied corrected text instead."
    } else if notice.starts_with("Silent mode pasted") {
        "Applied but unverified. Check your editor."
    } else if notice.starts_with("Silent mode could not deliver") {
        "Could not apply corrected text. Open Stet for details."
    } else {
        notice
    }
}

/// Whether a settled silent notice is a clean success rather than a fallback or warning.
fn silent_notice_is_success(notice: &str) -> bool {
    notice.starts_with("Silent mode applied the correction")
}

fn show_silent_status(app: &tauri::AppHandle, notice: &str, kind: osd::OsdKind) {
    let fallback_app = app.clone();
    let fallback_notice = notice.to_owned();
    if osd::show(app, silent_osd_summary(notice), kind, move || {
        show_status_without_focus(&fallback_app);
        let _ = fallback_app.emit("stet://notice", json!({"text": fallback_notice}));
    })
    .is_err()
    {
        show_status_without_focus(app);
        let _ = app.emit("stet://notice", json!({"text": notice}));
    }
}

/// Capture guidance in the native refusal names the review key. A silent invocation names its
/// own configured binding instead, so the reason it shows is truthful for the key the owner
/// pressed.
fn silent_reason(error: String, binding: &str) -> String {
    let error = error
        .replace("press F9", &format!("press {binding}"))
        .replace("pressing F9", &format!("pressing {binding}"));
    format!("Silent mode: {error}")
}

/// A delivered or unchanged silent proof is finished: release it like Discard so the retained-proof
/// gate does not block the next silent press. It never minted undo authority (the capture
/// cleared any previous grant and silent mode never calls replace), and this does not consume
/// one either.
fn release_silent_proof(view: &mut Value, status: &str) {
    view["job"] = 0.into();
    view["original"] = "".into();
    view["corrected"] = Value::Null;
    view["segments"] = json!([]);
    view["stream"] = "".into();
    view["delivery"] = Value::Null;
    view["undoAvailable"] = false.into();
    view["undoCopyOriginal"] = false.into();
    view["undoExpiresAt"] = Value::Null;
    view["taskChanged"] = false.into();
    view["capturedTask"] = Value::Null;
    view["eligible"] = false.into();
    view["revision"] = (view["revision"].as_u64().unwrap_or(0) + 1).into();
    view["status"] = status.into();
}

/// A silent copy is a clipboard delivery, not a replaced document: history labels it "copied"
/// and never "verified" (the record cannot become undo authority).
fn mark_history_copied(shared: &Arc<Mutex<Shared>>, id: &Option<String>) {
    let (Some(id), Ok(mut state)) = (id, shared.lock()) else {
        return;
    };
    if let Some(host) = state.host.as_mut() {
        host.history.transition(id, DeliveryState::Copied);
    }
}

/// Silent mode's entire behaviour once its capture settled. Returns the notice to surface.
/// A verified change is applied in place through the same guarded native replacement as
/// Review's Replace. A verified no-op settles without touching the document or clipboard.
/// A replacement refused before any paste falls back to one clipboard copy. A failed
/// correction or delivery keeps its recovery state.
fn silent_finish(
    shared: &Arc<Mutex<Shared>>,
    success: bool,
    job: &mut Option<CorrectionJob>,
    captured: &mut Option<CapturedTarget>,
    review: &mut Option<review::Review>,
    last_history: &Option<String>,
    native: (&mut Option<NativeSession>, &Cancellation),
) -> String {
    let (native, native_cancel) = native;
    let job_id = job.as_ref().map(|job| job.identity().job);
    silent_finish_with(
        shared,
        success,
        job,
        captured,
        review,
        last_history,
        |text, target| {
            let job_id = job_id.ok_or("no completed correction")?;
            let session = native.as_mut().ok_or("native helper unavailable")?;
            let target = target.as_mut().ok_or("no native target authority")?;
            let delivery = session.replace(target, job_id, text, native_cancel);
            // Silent mode never offers undo, so any grant the paste minted is released.
            session.clear_undo();
            let mut checks = session.replacement_check();
            if !checks.is_object() {
                checks = json!({});
            }
            checks["silent"] = json!(true);
            checks["job"] = json!(job_id);
            checks["proof_consumed"] = json!(delivery.proof_consumed);
            let settled = delivery_settled(&delivery.outcome);
            let fallback_copied = !settled && !delivery.proof_consumed;
            if fallback_copied {
                checks["fallback_copied"] = json!(true);
            }
            let events = shared
                .lock()
                .ok()
                .and_then(|state| state.host.as_ref().map(|host| host.events.clone()));
            if let Some(events) = events {
                let _ = events.record_delivery(&delivery.outcome, &checks);
            }
            if delivery.outcome == "verified" {
                Ok(SilentDelivery::Applied(text.chars().count(), "verified"))
            } else if delivery.outcome == "applied" {
                Ok(SilentDelivery::Applied(text.chars().count(), "applied"))
            } else if !delivery.proof_consumed {
                let characters = publish_clipboard_text(text)?;
                Ok(SilentDelivery::Copied(characters, delivery.outcome))
            } else {
                Ok(SilentDelivery::Unverified(delivery.outcome))
            }
        },
    )
}

fn silent_finish_with(
    shared: &Arc<Mutex<Shared>>,
    success: bool,
    job: &mut Option<CorrectionJob>,
    captured: &mut Option<CapturedTarget>,
    review: &mut Option<review::Review>,
    last_history: &Option<String>,
    deliver: impl FnOnce(&str, &mut Option<CapturedTarget>) -> Result<SilentDelivery, String>,
) -> String {
    if !success {
        return shared
            .lock()
            .ok()
            .and_then(|state| state.view["status"].as_str().map(str::to_owned))
            .unwrap_or_else(|| {
                "Silent mode: the correction did not complete. Nothing was copied or replaced."
                    .into()
            });
    }
    let admitted = shared
        .lock()
        .ok()
        .map(|state| silent_admitted_text(&state.view))
        .unwrap_or_else(|| Err("the review state is unavailable".into()));
    let text = match admitted {
        Ok(text) => text,
        Err(reason) => {
            let notice = silent_nothing_notice(&reason);
            set(shared, |view| view["status"] = notice.clone().into());
            return notice;
        }
    };
    let delivered = text
        .as_deref()
        .map(|text| deliver(text, captured))
        .transpose();
    match delivered {
        Ok(delivery) => {
            *job = None;
            *captured = None;
            *review = None;
            let notice = match delivery {
                Some(SilentDelivery::Applied(characters, outcome)) => {
                    transition_history(shared, last_history, outcome);
                    silent_applied_notice(characters)
                }
                Some(SilentDelivery::Copied(characters, reason)) => {
                    mark_history_copied(shared, last_history);
                    silent_copied_notice(characters, &reason)
                }
                Some(SilentDelivery::Unverified(outcome)) => {
                    transition_history(shared, last_history, &outcome);
                    silent_unverified_notice(&outcome)
                }
                None => SILENT_NO_CHANGES.to_owned(),
            };
            set(shared, |view| release_silent_proof(view, &notice));
            notice
        }
        Err(reason) => {
            let notice = silent_copy_failed_notice(&reason);
            set(shared, |view| view["status"] = notice.clone().into());
            notice
        }
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis().min(u64::MAX as u128) as u64)
        .unwrap_or(0)
}

fn expire_undo(view: &mut Value) {
    let now = stet_v2_native::monotonic_ms();
    if view["undoAvailable"] == true
        && view["undoExpiresAt"]
            .as_u64()
            .is_some_and(|expires| now > expires)
    {
        view["undoAvailable"] = false.into();
        view["undoCopyOriginal"] = true.into();
    }
}

/// Publish a review mutation only after the core accepts its complete text.
/// A refused edit still revokes engine eligibility, as required by the core.
fn revise_review(
    proof: &mut CorrectionJob,
    current: &mut review::Review,
    id: Option<usize>,
    replacement: Option<String>,
) -> Result<(), String> {
    let mut candidate = current.clone();
    let restore_all = id.is_none() && replacement.is_none();
    if let Some(id) = id {
        candidate.change(id, replacement)?;
    } else if let Some(text) = replacement {
        candidate = current.edited(proof.original(), &text);
    } else {
        candidate.keep_all_original();
    }
    let admitted = if restore_all {
        proof.restore_original_proof(proof.identity())
    } else {
        proof.edit_proof(proof.identity(), &candidate.text())
    };
    admitted.map_err(|error| {
        format!(
            "This edit cannot be accepted: {}. The reviewed correction is unchanged; rerun from the original to recover.",
            admission_phrase(&error)
        )
    })?;
    *current = candidate;
    Ok(())
}

fn enqueue(controller: &Controller, request: Request) -> Result<(), String> {
    enqueue_request(controller, request, None)
}

/// Enqueue the startup model autoload without clearing the tray state a login
/// launch starts in; the model load completing is not an owner action.
fn enqueue_startup_load(controller: &Controller, request: Request) -> Result<(), String> {
    let action = operation_code(&request.name);
    let result = enqueue_checked(controller, request, None, true);
    if let Err(error) = &result {
        record_action_refusal(&controller.shared, "request_refused", action, error);
    }
    result
}

fn enqueue_request(
    controller: &Controller,
    request: Request,
    edit_completion: Option<EditCompletion>,
) -> Result<(), String> {
    let action = operation_code(&request.name);
    let result = enqueue_checked(controller, request, edit_completion, false);
    if let Err(error) = &result {
        record_action_refusal(&controller.shared, "request_refused", action, error);
    }
    result
}

fn enqueue_cancel_and_queue_capture(
    controller: &Controller,
    request: Request,
    pending_capture: Option<Request>,
) -> Result<Option<Arc<tokio::sync::Notify>>, String> {
    let result = {
        let mut shared = controller
            .shared
            .lock()
            .map_err(|_| "Application state unavailable")?;
        expire_undo(&mut shared.view);
        if shared.view["workerAlive"] == false {
            shared.view["busy"] = false.into();
            shared.view["eligible"] = false.into();
            shared.view["cancelled"] = false.into();
        }
        cancel_locked(&mut shared, &request, pending_capture)
    };
    if let Err(error) = &result {
        record_action_refusal(&controller.shared, "request_refused", "cancel", error);
    }
    result
}

fn cancel_locked(
    shared: &mut Shared,
    request: &Request,
    pending_capture: Option<Request>,
) -> Result<Option<Arc<tokio::sync::Notify>>, String> {
    if matches!(
        shared.view["operationName"].as_str(),
        Some("choose_model" | "choose_server")
    ) {
        return Err("Close or cancel the file picker to continue.".into());
    }
    if shared.view["busy"] != true {
        return Err("The operation has already settled.".into());
    }
    if request.job != shared.view["job"].as_u64().unwrap_or(0)
        || request.args["operation"] != shared.view["operation"]
    {
        return Err("This cancellation belongs to an older operation.".into());
    }
    shared.cancel.cancel();
    shared.native_cancel.cancel();
    shared.pending_capture = pending_capture;
    shared.pending_rerun = None;
    let notify = shared
        .pending_capture
        .as_ref()
        .map(|_| shared.capture_notify.clone());
    shared.view["cancelled"] = true.into();
    shared.view["status"] =
        "Cancellation requested; waiting for the owned operation to settle.".into();
    shared.view["modelStatus"] =
        "Cancellation requested; waiting for the owned operation to settle.".into();
    if let Some(host) = shared.host.as_ref() {
        let _ = host.events.record(
            "cancel_requested",
            RoutineOutcome::Stopped,
            None,
            Duration::ZERO,
        );
    }
    shared.view["eligible"] = false.into();
    Ok(notify)
}

fn enqueue_checked(
    controller: &Controller,
    mut request: Request,
    edit_completion: Option<EditCompletion>,
    keep_dismissed: bool,
) -> Result<(), String> {
    let mut shared = controller
        .shared
        .lock()
        .map_err(|_| "Application state unavailable")?;
    expire_undo(&mut shared.view);
    // A dead worker cannot own an operation. Clear the latched surfaces first so a cancellation
    // is refused as already settled, while a fresh capture can still revive the worker below.
    if shared.view["workerAlive"] == false {
        shared.view["busy"] = false.into();
        shared.view["eligible"] = false.into();
        shared.view["cancelled"] = false.into();
    }
    if request.name == "cancel" {
        cancel_locked(&mut shared, &request, None)?;
        return Ok(());
    }
    if shared.view["workerAlive"] == false {
        controller.restart_locked(&mut shared)?;
        // The request was built against the review the dead worker owned. The replacement has
        // no job, so compare the action against that reset state instead of the stale job id.
        request.job = shared.view["job"].as_u64().unwrap_or(0);
    }
    if shared.view["busy"].as_bool() == Some(true) {
        if request.name == "rerun" {
            return try_queue_rerun_while_busy(&mut shared, request);
        }
        // A Load press while a model load is already running is coalesced, not
        // refused as generic busy: the running load uses the current settings,
        // and a genuinely different configuration can be loaded once it settles
        // (the worker's already-ready path makes a same-config press a no-op).
        if request.name == "load"
            && shared.view["availability"] == "Loading"
            && matches!(
                shared.view["operationName"].as_str(),
                Some("load" | "load_on_capture" | "model_restart")
            )
        {
            shared.view["status"] = "Model is already loading. No new load was started.".into();
            return Ok(());
        }
        return Err("Busy. The next selection is not queued.".into());
    }
    if edit_completion.is_some() && shared.edit_completion.is_some() {
        return Err("An edit is still waiting for the worker.".into());
    }
    if shared.host.as_ref().is_some_and(|host| host.chat.busy) {
        return Err("Chat is running. Wait for it to finish or cancel it before starting another operation.".into());
    }
    if request.job != shared.view["job"].as_u64().unwrap_or(0) {
        return Err("This review is stale. Refresh the current job.".into());
    }
    if request.name == "rerun" && shared.view["availability"] != "Ready" {
        return Err("Load the model in Settings, then rerun the retained selection.".into());
    }
    if request.name == "correct_each_line"
        && (shared.view["rejected"]["code"] != "admission_layout_mismatch"
            || shared.view["rejected"]["job"] != shared.view["job"]
            || !shared.view["original"]
                .as_str()
                .is_some_and(|text| text.contains(['\r', '\n']))
            || shared.view["availability"] != "Ready")
    {
        return Err("Correct each line is available only after a line-layout refusal on the current selection with the model ready.".into());
    }
    if matches!(
        request.name.as_str(),
        "edit" | "save_edit" | "keep_all" | "replace" | "undo"
    ) && request.args["revision"] != shared.view["revision"]
    {
        return Err("The proof changed. Review the current result before acting.".into());
    }
    if request.name == "replace" && shared.view["captureInfo"]["replaceable"] == false {
        return Err("Stet cannot verify the live selection. Copy the correction and paste it in your editor.".into());
    }
    if (request.name == "replace" && shared.view["eligible"] != true)
        || (matches!(request.name.as_str(), "edit" | "save_edit" | "keep_all")
            && (!shared.view["corrected"].is_string()
                || shared.view["delivery"]["outcome"]
                    .as_str()
                    .is_some_and(delivery_settled)))
    {
        return Err("No eligible correction. Rerun from the original to recover.".into());
    }
    if matches!(
        request.name.as_str(),
        "edit" | "save_edit" | "keep_all" | "replace"
    ) && shared.view["taskChanged"] == true
    {
        return Err(
            "The task selection changed after this capture. Rerun from the captured original before replacing text."
                .into(),
        );
    }
    if request.name == "undo" && shared.view["undoAvailable"] != true {
        return Err("No live undo. Copy original remains available for recovery.".into());
    }
    // Model recovery can keep an incomplete review. An admitted proof still guards model changes.
    if (matches!(request.name.as_str(), "load" | "model_restart")
        && models::has_admitted_review(&shared.view))
        || (request.name == "download_start" && shared.view["job"].as_u64().unwrap_or(0) != 0)
    {
        return Err("Discard the current review before changing the model.".into());
    }
    if matches!(
        request.name.as_str(),
        "download_start" | "choose_server" | "choose_model"
    ) && matches!(
        shared.view["availability"].as_str(),
        Some("Ready" | "Loading" | "Stopping")
    ) {
        return Err("Unload the model before selecting another file.".into());
    }
    if request.name == "download_start" {
        if let Some(reason) = shared
            .host
            .as_ref()
            .and_then(|host| host.settings.write_blocked_reason())
        {
            return Err(format!(
                "Settings are read-only; a download cannot be selected: {reason}"
            ));
        }
        downloads::DownloadChoice::from_id(
            request.args["kind"].as_str().unwrap_or(""),
            request.args["id"].as_str().unwrap_or(""),
        )?;
    }
    if request.name == "capture"
        && matches!(
            shared.view["modelState"].as_str(),
            Some("Unloaded" | "Error")
        )
        && shared.view["availability"] != "Missing"
    {
        rewrite_capture_for_load(&shared, &mut request);
    }
    let silent = request.args["mode"].as_str() == Some("silent");
    begin_operation_state(&mut shared, &request);
    if let Err(error) = controller.send_locked(&mut shared, request) {
        shared.view["busy"] = false.into();
        clear_active_operation_fields(&mut shared.view);
        return Err(error);
    }
    if edit_completion.is_some() {
        shared.edit_completion = edit_completion;
    }
    if !silent && !keep_dismissed {
        shared.view["windowDismissed"] = false.into();
    }
    Ok(())
}

fn rewrite_capture_for_load(shared: &Shared, request: &mut Request) {
    let (server, model) = shared
        .host
        .as_ref()
        .map(|host| {
            (
                host.settings.backend_executable(),
                host.settings.correction_path(),
            )
        })
        .unwrap_or((None, None));
    request.name = "load_on_capture".into();
    // Retain the original foreground target and shortcut mode while loading.
    if !request.args.is_object() {
        request.args = json!({});
    }
    request.args["server"] = json!(server);
    request.args["model"] = json!(model);
}

fn clear_active_operation_fields(view: &mut Value) {
    view["operationName"] = Value::Null;
    view["operationPhase"] = Value::Null;
    view["operationStartedAt"] = Value::Null;
}

fn begin_operation_state(shared: &mut Shared, request: &Request) {
    shared.cancel = CancellationToken::new();
    shared.native_cancel = Cancellation::default();
    shared.cancelled_by_close = false;
    if matches!(
        request.name.as_str(),
        "rerun"
            | "correct_each_line"
            | "capture"
            | "retry_capture"
            | "discard"
            | "load_on_capture"
            | "load"
            | "model_restart"
            | "download_start"
    ) {
        shared.view["cancelled"] = false.into();
    }
    shared.view["busy"] = true.into();
    shared.view["operationName"] = request.name.clone().into();
    // The phase and its start instant are what let every surface say what is happening and
    // for how long, using measured elapsed time instead of a guessed percentage.
    shared.view["operationPhase"] = operation_phase(&request.name).into();
    shared.view["operationStartedAt"] = now_ms().into();
    if matches!(
        request.name.as_str(),
        "capture" | "load_on_capture" | "retry_capture"
    ) && !shared.view["lastFailure"].is_null()
    {
        shared.view["previousFailure"] = shared.view["lastFailure"].take();
    }
    shared.view["lastFailure"] = Value::Null;
    shared.view["operation"] = (shared.view["operation"].as_u64().unwrap_or(0) + 1).into();
    shared.view["eligible"] = false.into();
}

fn prepare_pending_capture(shared: &mut Shared, request: &mut Request, backend_ready: bool) {
    if request.name == "capture" && !backend_ready {
        rewrite_capture_for_load(shared, request);
    }
    begin_operation_state(shared, request);
    if request.args["mode"].as_str() != Some("silent") {
        shared.view["windowDismissed"] = false.into();
    }
}

fn take_pending_or_clear_carried_busy(
    state: &mut Shared,
    ready: bool,
    carried_pending_busy: &mut bool,
) -> (Option<Request>, bool) {
    if let Some(mut req) = state.pending_capture.take() {
        *carried_pending_busy = false;
        state.pending_rerun = None;
        prepare_pending_capture(state, &mut req, ready);
        (Some(req), false)
    } else if let Some(mut req) = state.pending_rerun.take() {
        *carried_pending_busy = false;
        prepare_pending_rerun(state, &mut req);
        (Some(req), false)
    } else if *carried_pending_busy {
        // The previous operation left `busy = true` specifically for a queued transition
        // (`pending_capture` / `pending_rerun`), which was cancelled or cleared before this
        // iteration could consume it. Release `busy` now so the idle worker never deadlocks.
        *carried_pending_busy = false;
        state.view["busy"] = false.into();
        clear_active_operation_fields(&mut state.view);
        (None, true)
    } else {
        (None, false)
    }
}

fn prepare_pending_rerun(shared: &mut Shared, request: &mut Request) {
    shared.view["rejected"] = Value::Null;
    shared.view["stream"] = "".into();
    begin_operation_state(shared, request);
}

fn try_queue_rerun_while_busy(shared: &mut Shared, request: Request) -> Result<(), String> {
    if shared.host.as_ref().is_some_and(|host| host.chat.busy) {
        return Err("Chat is running. Wait for it to finish or cancel it before starting another operation.".into());
    }
    let current_job = shared.view["job"].as_u64().unwrap_or(0);
    if current_job == 0 || request.job != current_job {
        return Err("This review is stale. Refresh the current job.".into());
    }
    if !shared.view["delivery"].is_null() {
        return Err(
            "Replacement already attempted. Capture a fresh selection for another operation."
                .into(),
        );
    }
    if !matches!(
        shared.view["operationName"].as_str(),
        Some(
            "capture"
                | "retry_capture"
                | "rerun"
                | "correct_each_line"
                | "load_on_capture"
                | "load"
        )
    ) || shared.view["operationPhase"].as_str() != Some("Correcting")
    {
        return Err("Busy. Wait for the current operation to finish before rerunning.".into());
    }
    if shared.view["availability"] != "Ready" {
        return Err("Load the model in Settings, then rerun the retained selection.".into());
    }
    {
        let host = shared.host.as_ref().ok_or("Settings unavailable")?;
        host.rerun_selection(&shared.view, &request.args)?;
    }
    let switching_template = request.args["templateId"].as_str().is_some();
    shared.cancel.cancel();
    shared.native_cancel.cancel();
    shared.pending_capture = None;
    shared.pending_rerun = Some(request);
    if let Some(host) = shared.host.as_ref() {
        let _ = host.events.record(
            "cancel_requested",
            RoutineOutcome::Stopped,
            None,
            Duration::ZERO,
        );
    }
    shared.view["eligible"] = false.into();
    shared.view["status"] = if switching_template {
        "Stopping current correction to apply the selected template…"
    } else {
        "Stopping current correction to rerun from original…"
    }
    .into();
    Ok(())
}

fn model_phase(shared: &Arc<Mutex<Shared>>, phase: &str, message: &str) {
    model_phase_with_observation(shared, phase, message, None);
}

fn model_phase_with_observation(
    shared: &Arc<Mutex<Shared>>,
    phase: &str,
    message: &str,
    observation: Option<&Value>,
) {
    if let Ok(mut state) = shared.lock() {
        let Shared { view, host, .. } = &mut *state;
        let reason = (phase == "Error").then_some(message);
        if let Some(host) = host.as_mut() {
            let event = match phase {
                "Loading" => "model_loading",
                "Ready" => "model_ready",
                "Error" => "model_error",
                "Stopping" => "model_stopping",
                _ => "model_unloaded",
            };
            let log_result = if phase == "Ready"
                && let Some(observation) = observation
            {
                host.events
                    .record_model_hardware(event, RoutineOutcome::Completed, observation)
            } else {
                host.events.record(
                    event,
                    if phase == "Error" {
                        RoutineOutcome::Failed
                    } else {
                        RoutineOutcome::Completed
                    },
                    None,
                    Duration::ZERO,
                )
            };
            if let Err(error) = log_result {
                view["routineLogError"] = json!(error);
            }
            if matches!(phase, "Error" | "Unloaded") {
                host.hardware_launched = None;
                host.hardware_observed = None;
                host.hardware_cpu_degraded = false;
            }
            host.sync(view, phase, reason);
        } else {
            view["availability"] = phase.into();
            view["availabilityReason"] = reason.map(Value::from).unwrap_or(Value::Null);
            view["modelState"] = models::model_state_alias(phase).into();
        }
        view["modelStatus"] = message.into();
        view["status"] = message.into();
    }
}

/// The stored lifecycle policy for one scope, if settings are readable.
fn idle_policy(shared: &Arc<Mutex<Shared>>, scope: &str) -> Option<lifecycle::Policy> {
    shared.lock().ok().and_then(|state| {
        state.host.as_ref().map(|host| {
            lifecycle::Policy::new(
                host.settings.keep_loaded(scope),
                host.settings.idle_seconds(scope),
            )
        })
    })
}

/// Restart an idle clock from now under the current policy.
fn arm_clock(clock: &mut Option<lifecycle::IdleClock>, policy: Option<lifecycle::Policy>) {
    arm_clock_at(clock, policy, std::time::Instant::now());
}

fn arm_clock_at(
    clock: &mut Option<lifecycle::IdleClock>,
    policy: Option<lifecycle::Policy>,
    now: std::time::Instant,
) {
    if let Some(policy) = policy {
        *clock = Some(lifecycle::IdleClock::new(policy, now));
    }
}

/// Ask the worker to restart the idle clocks after the review window is dismissed or hidden.
fn request_idle_touch(shared: &Arc<Mutex<Shared>>) {
    if let Ok(mut state) = shared.lock() {
        state.idle_touch_requested = true;
    }
}

/// Correction operations that count as a use of the correction model and restart its idle
/// period. `replace` delivers the review's result and dismisses the window, so it restarts the
/// period just like capture/rerun/load.
fn correction_use_restarts_idle(operation: &str) -> bool {
    matches!(
        operation,
        "capture"
            | "retry_capture"
            | "rerun"
            | "correct_each_line"
            | "replace"
            | "load"
            | "load_on_capture"
            | "model_restart"
    )
}

/// Whether the configured Chat model is a process of its own rather than the correction one.
fn chat_is_separate(shared: &Arc<Mutex<Shared>>) -> bool {
    shared
        .lock()
        .ok()
        .and_then(|state| {
            state.host.as_ref().map(|host| {
                let chat = host.settings.chat_path();
                let correction = host.settings.correction_path();
                chat.is_some_and(|path| Some(path.as_str()) != correction.as_deref())
            })
        })
        .unwrap_or(false)
}

/// Publish whether a separate Chat backend is loaded. An inherited Chat is never "loaded" on
/// its own: the correction backend's state is the truth for the shared process.
fn note_chat_ready(
    shared: &Arc<Mutex<Shared>>,
    chat_backend: Option<&(ChatBackendKey, OwnedBackend)>,
) {
    let ready = chat_backend.is_some_and(|(_, backend)| backend.state() == BackendState::Ready);
    if let Ok(mut state) = shared.lock()
        && let Some(host) = state.host.as_mut()
    {
        host.chat_loaded = ready;
    }
}

/// Whether an admitted review is actively open on screen and should defer idle model release.
///
/// An applied review (`attempted == true`) has already spent its one-shot replacement authority,
/// and a hidden or dismissed window is no longer being actively reviewed on screen — neither
/// should pin the model in VRAM past its idle timeout.
fn review_defers_idle_release(
    has_review: bool,
    attempted: bool,
    window_visible: bool,
    window_dismissed: bool,
) -> bool {
    has_review && !attempted && window_visible && !window_dismissed
}

/// Release backends that have been idle past their stored policy. This runs only from the
/// worker's receive timeout, so no operation is in flight; an actively open, unapplied review
/// on screen still defers the correction release while its clock keeps running.
fn idle_tick(
    shared: &Arc<Mutex<Shared>>,
    backend: &mut Option<OwnedBackend>,
    chat_backend: &mut Option<(ChatBackendKey, OwnedBackend)>,
    correction_clock: &mut Option<lifecycle::IdleClock>,
    chat_clock: &mut Option<lifecycle::IdleClock>,
    proof_open: bool,
) -> bool {
    let released_correction =
        release_idle_correction(shared, backend, correction_clock, proof_open);
    let released_chat = release_idle_chat(shared, backend.as_ref(), chat_backend, chat_clock);
    released_correction || released_chat
}

fn recheck_backend_devices(
    shared: &Arc<Mutex<Shared>>,
    runtime: &tokio::runtime::Runtime,
    mut backend: Option<&mut OwnedBackend>,
    chat_backend: &mut Option<(ChatBackendKey, OwnedBackend)>,
    chat_idle: &mut Option<lifecycle::IdleClock>,
) {
    if !hardware::take_device_change() {
        return;
    }
    if let Some(backend) = backend.as_deref_mut() {
        let changed = runtime.block_on(backend.recheck_cuda_device());
        let observation = backend.hardware_observation();
        if changed {
            model_phase(shared, "Error", stet_v2_engine::GPU_LOST_MESSAGE);
            record_event(
                shared,
                "backend_failed",
                RoutineOutcome::Failed,
                Some("device_unavailable"),
                Duration::ZERO,
            );
            record_routine_event(shared, |events| {
                events.record_model_hardware("cuda_recheck", RoutineOutcome::Failed, &observation)
            });
        } else {
            observe_backend_state(shared, backend.state());
            record_routine_event(shared, |events| {
                events.record_model_hardware(
                    "cuda_recheck",
                    RoutineOutcome::Completed,
                    &observation,
                )
            });
        }
        publish(shared, Some(backend));
    }
    let chat_lost = chat_backend
        .as_mut()
        .is_some_and(|(_, chat_process)| runtime.block_on(chat_process.recheck_cuda_device()));
    if chat_lost {
        if let Some((_, mut old)) = chat_backend.take() {
            old.stop();
        }
        *chat_idle = None;
        note_chat_ready(shared, None);
        publish(shared, backend.as_deref());
        record_event(
            shared,
            "chat_backend_failed",
            RoutineOutcome::Failed,
            Some("device_unavailable"),
            Duration::ZERO,
        );
    }
}

fn release_idle_correction(
    shared: &Arc<Mutex<Shared>>,
    backend: &mut Option<OwnedBackend>,
    clock: &mut Option<lifecycle::IdleClock>,
    proof_open: bool,
) -> bool {
    let Some(running) = backend.as_ref() else {
        *clock = None;
        return false;
    };
    if running.state() != BackendState::Ready {
        *clock = None;
        return false;
    }
    let Some(policy) = idle_policy(shared, "correction") else {
        return false;
    };
    let now = std::time::Instant::now();
    if clock.is_none() {
        *clock = Some(lifecycle::IdleClock::new(policy, now));
    }
    let Some(running_clock) = clock.as_mut() else {
        return false;
    };
    running_clock.retune(policy, now);
    if !lifecycle::release_due(running_clock, now, false, proof_open) {
        return false;
    }
    let idle = running_clock.policy().idle;
    *clock = None;
    if let Some(mut old) = backend.take() {
        old.stop();
    }
    // A Chat that inherited this process stopped with it; a separate chat keeps its own.
    if !chat_is_separate(shared) {
        note_chat_ready(shared, None);
    }
    model_phase(
        shared,
        "Unloaded",
        &format!(
            "Model released after {} idle. Load the model or press your review shortcut to start it again.",
            lifecycle::idle_phrase(idle.as_secs())
        ),
    );
    publish(shared, None);
    true
}

fn release_idle_chat(
    shared: &Arc<Mutex<Shared>>,
    correction: Option<&OwnedBackend>,
    chat_backend: &mut Option<(ChatBackendKey, OwnedBackend)>,
    clock: &mut Option<lifecycle::IdleClock>,
) -> bool {
    let Some((_, running)) = chat_backend.as_ref() else {
        *clock = None;
        return false;
    };
    if running.state() != BackendState::Ready {
        *clock = None;
        return false;
    }
    let Some(policy) = idle_policy(shared, "chat") else {
        return false;
    };
    let now = std::time::Instant::now();
    if clock.is_none() {
        *clock = Some(lifecycle::IdleClock::new(policy, now));
    }
    let Some(running_clock) = clock.as_mut() else {
        return false;
    };
    running_clock.retune(policy, now);
    if !lifecycle::release_due(running_clock, now, false, false) {
        return false;
    }
    let idle = running_clock.policy().idle;
    *clock = None;
    if let Some((_, mut old)) = chat_backend.take() {
        old.stop();
    }
    note_chat_ready(shared, None);
    let message = format!(
        "Chat model released after {} idle. It loads again on your next message.",
        lifecycle::idle_phrase(idle.as_secs())
    );
    set(shared, |view| view["status"] = message.into());
    publish(shared, correction);
    true
}

/// Put one measured capacity into the view immediately. `publish` carries the same value on the
/// next refresh; this only closes the gap between a finished run and that refresh.
fn set_measured_context(view: &mut Value, scope: &str, measured: Value) {
    if !view["hardware"].is_object() {
        view["hardware"] = json!({});
    }
    if !view["hardware"]["context"].is_object() {
        view["hardware"]["context"] = json!({});
    }
    view["hardware"]["context"][scope] = measured;
}

fn publish(shared: &Arc<Mutex<Shared>>, backend: Option<&OwnedBackend>) {
    // A failed start has no OwnedBackend to carry its error. Keep the explicit
    // failure until a new load, file selection or unload changes the phase.
    if backend.is_none()
        && shared
            .lock()
            .is_ok_and(|state| state.view["availability"] == "Error")
    {
        return;
    }
    let (server, model, chat_inherits) = match shared.lock() {
        Ok(state) => state
            .host
            .as_ref()
            .map(|host| {
                let chat = host.settings.chat_path();
                (
                    host.settings.backend_executable(),
                    host.settings.correction_path(),
                    chat.is_none() || chat.as_deref() == host.settings.correction_path().as_deref(),
                )
            })
            .unwrap_or((None, None, true)),
        Err(_) => return,
    };
    let observed = backend.map(OwnedBackend::state);
    if let Some(state) = &observed {
        observe_backend_state(shared, state.clone());
    }
    let (name, error) = match observed {
        None => ("Unloaded", None),
        Some(BackendState::Ready) => ("Ready", None),
        Some(BackendState::Loading) => ("Loading", None),
        Some(BackendState::Stopping) => ("Stopping", None),
        Some(BackendState::Unloaded) => ("Unloaded", None),
        Some(BackendState::Missing) => {
            ("Missing", Some("the selected files are absent".to_owned()))
        }
        Some(BackendState::Error(ref error)) => ("Error", Some(engine_reason(error))),
    };
    let gpu_lost_retained = matches!(
        observed,
        Some(BackendState::Error(EngineError::DeviceUnavailable))
    ) && shared.lock().is_ok_and(|state| {
        state.view["availability"] == "Error"
            && state.view["availabilityReason"].as_str() == Some(stet_v2_engine::GPU_LOST_MESSAGE)
    });
    let (availability, reason) =
        models::derive_availability(server.as_deref(), model.as_deref(), Some(name));
    let reason = if gpu_lost_retained && availability == "Error" {
        Some(stet_v2_engine::GPU_LOST_MESSAGE.to_owned())
    } else {
        reason.or(error)
    };
    if let Ok(mut state) = shared.lock() {
        let Shared { view, host, .. } = &mut *state;
        if let Some(host) = host.as_mut() {
            if view["availability"] != availability {
                view["modelStatus"] =
                    json!(reason.as_deref().unwrap_or(match availability.as_str() {
                        "Ready" => "Model ready.",
                        "Unloaded" => "Model unloaded. Load the model to continue.",
                        "Loading" => "Loading the selected local model…",
                        "Stopping" => "Stopping the local model…",
                        _ => "Choose an existing local server and GGUF model.",
                    }));
            }
            match backend {
                Some(backend) if availability == "Ready" => {
                    host.note_hardware_state(
                        backend.launch_report(),
                        backend.hardware_observation(),
                        backend.is_cpu_degraded(),
                    );
                }
                _ => {
                    host.hardware_launched = None;
                    host.hardware_observed = None;
                    host.hardware_cpu_degraded = false;
                    // Releasing the correction process invalidates its own measurement. A
                    // separate Chat process keeps the capacity it measured for itself.
                    host.clear_writing_context();
                    if chat_inherits {
                        host.chat_context = None;
                    }
                }
            }
            host.sync(view, &availability, reason.as_deref());
        }
    }
}

fn note_hardware_error(shared: &Arc<Mutex<Shared>>, error: &EngineError) {
    if matches!(
        error,
        EngineError::UnsupportedHardware
            | EngineError::DeviceUnavailable
            | EngineError::HardwareConflict
    ) && let Ok(mut state) = shared.lock()
        && let Some(host) = state.host.as_mut()
    {
        host.note_hardware_error(engine_reason(error));
    }
}

/// The sampling the settings document asks for, mapped to only the non-default leaves.
fn host_sampling(shared: &Arc<Mutex<Shared>>, scope: &str) -> Sampling {
    shared
        .lock()
        .ok()
        .and_then(|state| {
            state
                .host
                .as_ref()
                .map(|host| stet_v2_desktop::state::sampling_for(&host.settings, scope))
        })
        .unwrap_or_default()
}

/// The stream poll is much faster than any tray change; keep native menu writes bounded while
/// still reflecting a transition within a fifth of a second.
static LAST_TRAY_SYNC: Mutex<Option<std::time::Instant>> = Mutex::new(None);

fn tray_sync_due() -> bool {
    const MIN_INTERVAL: Duration = Duration::from_millis(200);
    let Ok(mut last) = LAST_TRAY_SYNC.lock() else {
        return true;
    };
    let now = std::time::Instant::now();
    if last.is_some_and(|previous| now.duration_since(previous) < MIN_INTERVAL) {
        return false;
    }
    *last = Some(now);
    true
}

fn take_pending(shared: &Arc<Mutex<Shared>>) -> (Option<String>, Option<String>) {
    if let Ok(mut state) = shared.lock()
        && let Some(host) = state.host.as_mut()
    {
        return (host.pending_navigate.take(), host.pending_notice.take());
    }
    (None, None)
}

#[tauri::command]
async fn inspect(app: tauri::AppHandle, state: State<'_, Controller>) -> Result<Value, String> {
    let shared = state.shared.clone();
    tauri::async_runtime::spawn_blocking(move || inspect_snapshot(app, &shared))
        .await
        .map_err(|_| "Application inspection stopped unexpectedly".to_owned())?
}

fn is_streaming_view(view: &Value) -> bool {
    view["busy"] == true
        && view["corrected"].is_null()
        && view["job"].as_u64().is_some_and(|id| id != 0)
        && !matches!(
            view["operationPhase"].as_str(),
            Some(
                "Loading model"
                    | "Restarting model"
                    | "Unloading model"
                    | "Downloading"
                    | "Closing Stet"
            )
        )
}

fn inspect_snapshot(app: tauri::AppHandle, state: &Arc<Mutex<Shared>>) -> Result<Value, String> {
    use startup::Registry;
    let streaming = state
        .lock()
        .map_err(|_| "Application state unavailable")
        .map(|shared| is_streaming_view(&shared.view))?;
    let os_checks = if streaming {
        None
    } else {
        Some((
            startup_command(),
            startup::SystemRegistry.read(),
            startup::SystemRegistry.read_approval(),
            stet_v2_native::clipboard_recovery_state(),
        ))
    };
    let mut shared = state.lock().map_err(|_| "Application state unavailable")?;
    expire_undo(&mut shared.view);
    if let Some((command, registration, approval, (clipboard_recovery, clipboard_restorable))) =
        os_checks
    {
        if let Some(host) = shared.host.as_mut() {
            host.startup = startup::status_with_approval(
                host.settings.boolean("general.startup_requested"),
                command.as_ref().map_err(String::as_str),
                registration,
                approval,
            );
            let startup = host.startup.clone();
            let download = host.download.view();
            shared.view["startup"] = startup;
            shared.view["download"] = download;
        }
        shared.view["clipboardRecovery"] = clipboard_recovery.into();
        shared.view["clipboardRecoveryRestorable"] = clipboard_restorable.into();
    } else if let Some(host) = shared.host.as_mut() {
        shared.view["download"] = host.download.view();
    }
    // The pump retries a binding that failed at launch, so its outcome has to be read back
    // instead of frozen at startup; otherwise Settings keeps reporting a conflict that a later
    // retry already cleared and the shortcut stays listed as unusable.
    if let Some(controller) = app.try_state::<hotkeys::HotkeyController>() {
        let (status, reported) = controller.registration();
        let statuses: Vec<shortcuts::BindingStatus> = reported
            .iter()
            .map(|status| shortcuts::BindingStatus {
                id: status.id.clone(),
                binding: status.binding.clone(),
                conflict: status.conflict.clone(),
            })
            .collect();
        let stale = shared.view["hotkey"].as_str() != Some(status.as_str())
            || shared
                .host
                .as_ref()
                .is_none_or(|host| host.shortcut_status != statuses);
        if stale {
            shared.view["hotkey"] = status.into();
            let log_result = if let Some(host) = shared.host.as_mut() {
                host.shortcut_status = statuses;
                Some(
                    host.events
                        .record_hotkey_status("hotkey_status_changed", &host.shortcut_status),
                )
            } else {
                None
            };
            if let Some(Err(error)) = log_result {
                shared.view["routineLogError"] = json!(error);
            }
        }
    }
    let mut snapshot = shared.view.clone();
    drop(shared);
    if is_streaming_view(&snapshot) {
        snapshot["streamSegments"] = review::streaming_snapshot(
            snapshot["original"].as_str().unwrap_or(""),
            snapshot["stream"].as_str().unwrap_or(""),
        );
    }
    // The tray is a projection of this same state document (contract §7): refresh it only after
    // the shared lock is released so the menu code never runs under the application mutex.
    // The stream poll runs at ~20 Hz while text arrives, but the tray only changes on a state
    // transition, so writing every menu item on every frame is pure waste (and native calls).
    if tray_sync_due() {
        tray::sync(&app, &snapshot);
    }
    Ok(snapshot)
}

#[tauri::command]
fn set_diagnostics(state: State<Controller>, enabled: bool) -> Result<(), String> {
    let mut shared = state
        .shared
        .lock()
        .map_err(|_| "Application state unavailable")?;
    let host = shared.host.as_mut().ok_or("Diagnostics are unavailable")?;
    let result = host.set_diagnostic_recording(enabled);
    shared.view["diagnostics"] = host.diagnostics.is_enabled().into();
    shared.view["diagnosticError"] = json!(result.as_ref().err());
    result
}

#[tauri::command]
fn shortcut_recording(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    session: u64,
    active: bool,
) -> Result<(), String> {
    if window.label() != MAIN_WINDOW || (active && !window.is_focused().unwrap_or(false)) {
        return Err("Focus the Stet window before recording a shortcut.".into());
    }
    #[cfg(windows)]
    let hwnd = window.hwnd().map_err(|error| error.to_string())?.0 as usize;
    #[cfg(not(windows))]
    let hwnd = 0;
    app.try_state::<hotkeys::HotkeyController>()
        .ok_or("Global shortcut registration is not ready")?
        .set_recording(session, active, hwnd)
}

/// Actions forwarded to the single worker queue after the surface path declines them.
///
/// This is a literal allowlist, not a prefix rule: a name missing here is rejected as
/// `Unknown action` before admission runs, so the control looks present but does nothing.
/// `download_start` was absent from both this list and [`Host::is_surface_action`], which
/// made both Settings download buttons fail that way. Every action the page sends must be
/// routed by one of the two lists; `every_action_the_page_sends_reaches_a_route` enforces it.
fn is_queued_action(name: &str) -> bool {
    matches!(
        name,
        "choose_server"
            | "choose_model"
            | "load"
            | "capture"
            | "rerun"
            | "correct_each_line"
            | "edit"
            | "keep_all"
            | "replace"
            | "retry"
            | "retry_capture"
            | "discard"
            | "cancel"
            | "undo"
            | "clipboard_restore"
            | "clipboard_keep"
            | "download_start"
    )
}

/// Refresh the update view after an update transition without touching model or
/// native state. Returns the synchronized snapshot for the tray.
#[cfg(target_os = "macos")]
fn sync_update_transition(controller: &Controller) -> Result<Value, String> {
    let mut shared = controller
        .shared
        .lock()
        .map_err(|_| "Application state unavailable")?;
    let Shared { view, host, .. } = &mut *shared;
    let host = host.as_mut().ok_or("Host surfaces are unavailable")?;
    let availability = view["availability"]
        .as_str()
        .unwrap_or("Unloaded")
        .to_owned();
    let reason = view["availabilityReason"].as_str().map(str::to_owned);
    host.sync(view, &availability, reason.as_deref());
    Ok(view.clone())
}

#[cfg(target_os = "macos")]
async fn macos_update_check(app: tauri::AppHandle, controller: Controller) -> Result<(), String> {
    let job = {
        let mut shared = controller
            .shared
            .lock()
            .map_err(|_| "Application state unavailable")?;
        let host = shared
            .host
            .as_mut()
            .ok_or("Host surfaces are unavailable")?;
        if host.update.view()["busy"] == true {
            return Err("An update operation is already in progress.".into());
        }
        host.update.begin_check()
    };
    let synced = sync_update_transition(&controller)?;
    tray::sync(&app, &synced);
    let result =
        tokio::task::spawn_blocking(move || stet_v2_desktop::update_ui::check_latest(&job))
            .await
            .unwrap_or_else(|_| Err("The update check worker stopped unexpectedly.".into()));
    {
        let mut shared = controller
            .shared
            .lock()
            .map_err(|_| "Application state unavailable")?;
        let host = shared
            .host
            .as_mut()
            .ok_or("Host surfaces are unavailable")?;
        host.update.finish_check(result);
    }
    let synced = sync_update_transition(&controller)?;
    tray::sync(&app, &synced);
    let (navigate, notice) = take_pending(&controller.shared);
    if let Some(view) = navigate {
        let _ = app.emit("stet://navigate", json!({"view": view}));
    }
    if let Some(text) = notice {
        let _ = app.emit("stet://notice", json!({"text": text}));
    }
    Ok(())
}

#[cfg(target_os = "macos")]
async fn macos_update_install(app: tauri::AppHandle, controller: Controller) -> Result<(), String> {
    let job = {
        let mut shared = controller
            .shared
            .lock()
            .map_err(|_| "Application state unavailable")?;
        let Shared { view, host, .. } = &mut *shared;
        let host = host.as_mut().ok_or("Host surfaces are unavailable")?;
        host.require_installed_update_idle(view)?;
        host.update.begin_install()?
    };
    let synced = sync_update_transition(&controller)?;
    tray::sync(&app, &synced);
    let worker_job = job.clone();
    let outcome = tokio::task::spawn_blocking(move || {
        stet_v2_desktop::update_ui::run_install_job(worker_job)
    })
    .await
    .unwrap_or_else(|_| {
        Err(stet_v2_desktop::update_ui::InstallFailure::worker_failed(
            "The update worker stopped unexpectedly before installing.",
        ))
    });
    let succeeded = outcome.is_ok();
    {
        let mut shared = controller
            .shared
            .lock()
            .map_err(|_| "Application state unavailable")?;
        let host = shared
            .host
            .as_mut()
            .ok_or("Host surfaces are unavailable")?;
        host.update.finish_install(job, outcome);
        let update_view = host.update.view();
        if succeeded {
            host.pending_notice = Some(
                "Update verified and installed. Restart Stet to run the installed version.".into(),
            );
        } else if let Some(error) = update_view["error"].as_str() {
            host.pending_notice = Some(error.to_owned());
        }
    }
    let synced = sync_update_transition(&controller)?;
    tray::sync(&app, &synced);
    let (navigate, notice) = take_pending(&controller.shared);
    if let Some(view) = navigate {
        let _ = app.emit("stet://navigate", json!({"view": view}));
    }
    if let Some(text) = notice {
        let _ = app.emit("stet://notice", json!({"text": text}));
    }
    Ok(())
}

#[tauri::command]
async fn action(
    app: tauri::AppHandle,
    state: State<'_, Controller>,
    name: String,
    job: u64,
    args: Value,
) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    if matches!(name.as_str(), "update_check" | "update_install") {
        let controller = state.inner().clone();
        return if name == "update_check" {
            macos_update_check(app, controller).await
        } else {
            macos_update_install(app, controller).await
        };
    }
    let controller = state.inner().clone();
    action_sync(app, controller, name, job, args)
}

fn action_sync(
    app: tauri::AppHandle,
    state: Controller,
    name: String,
    job: u64,
    args: Value,
) -> Result<(), String> {
    if name == "chat_cancel" {
        let mut shared = state
            .shared
            .lock()
            .map_err(|_| "Application state unavailable")?;
        if let Some(host) = shared.host.as_mut() {
            host.chat_cancel.cancel();
        }
        return Ok(());
    }
    if Host::is_surface_action(&name) {
        let deferred = {
            let mut shared = state
                .shared
                .lock()
                .map_err(|_| "Application state unavailable")?;
            let Shared { view, host, .. } = &mut *shared;
            let host = host.as_mut().ok_or("Host surfaces are unavailable")?;
            let rebinding = matches!(
                name.as_str(),
                "shortcut_add" | "shortcut_set" | "shortcut_reset" | "shortcut_remove"
            ) || (name == "settings_reset" && args["section"] == "shortcuts");
            let result = if rebinding {
                let pump = app.try_state::<hotkeys::HotkeyController>();
                let updated = host.shortcut_update(&name, &args, |requests| {
                    pump.as_ref()
                        .ok_or("Global shortcut registration is not ready")?
                        .reconfigure(requests)
                });
                let log_result = match &updated {
                    Ok(()) => host
                        .events
                        .record_hotkey_status("hotkey_reconfigure", &host.shortcut_status),
                    Err(_) => host.events.record(
                        "hotkey_reconfigure",
                        RoutineOutcome::Failed,
                        Some("reconfigure_failed"),
                        Duration::ZERO,
                    ),
                };
                if let Err(error) = log_result {
                    view["routineLogError"] = json!(error);
                }
                updated.map(|_| None)
            } else {
                dispatch_surface_action(
                    host,
                    view,
                    &name,
                    &args,
                    apply_startup,
                    apply_startup_replace,
                )
            };
            let availability = view["availability"]
                .as_str()
                .unwrap_or("Unloaded")
                .to_owned();
            let reason = view["availabilityReason"].as_str().map(str::to_owned);
            host.sync(view, &availability, reason.as_deref());
            (result, view.clone())
        };
        let (deferred, synced_view) = deferred;
        tray::sync(&app, &synced_view);
        let deferred = deferred?;
        let (navigate, notice) = take_pending(&state.shared);
        if let Some(view) = navigate {
            let _ = app.emit("stet://navigate", json!({"view": view}));
        }
        if let Some(text) = notice {
            let _ = app.emit("stet://notice", json!({"text": text}));
            set(&state.shared, |view| view["status"] = text.into());
        }
        return match deferred {
            Some(Deferred::Rerun) => enqueue(
                &state,
                Request {
                    name: "rerun".into(),
                    job,
                    args: Value::Null,
                },
            ),
            Some(Deferred::Load) => {
                let (server, model) = {
                    let shared = state
                        .shared
                        .lock()
                        .map_err(|_| "Application state unavailable")?;
                    let host = shared.host.as_ref().ok_or("Settings unavailable")?;
                    (
                        host.settings.backend_executable(),
                        host.settings.correction_path(),
                    )
                };
                enqueue(
                    &state,
                    Request {
                        name: "load".into(),
                        job,
                        args: json!({"server": server, "model": model}),
                    },
                )
            }
            Some(Deferred::Unload) => enqueue(
                &state,
                Request {
                    name: "model_unload".into(),
                    job,
                    args: Value::Null,
                },
            ),
            Some(Deferred::Restart) => enqueue(
                &state,
                Request {
                    name: "model_restart".into(),
                    job,
                    args: Value::Null,
                },
            ),
            Some(Deferred::Quit) => {
                app.exit(0);
                Ok(())
            }
            Some(Deferred::ChatSend) => {
                let mut shared = state
                    .shared
                    .lock()
                    .map_err(|_| "Application state unavailable")?;
                let queued = state.send_locked(
                    &mut shared,
                    Request {
                        name: "chat_send".into(),
                        job: 0,
                        args: Value::Null,
                    },
                );
                drop(shared);
                if let Err(error) = queued {
                    finish_chat(&state.shared, Err(error.clone()));
                    return Err(error);
                }
                Ok(())
            }
            Some(Deferred::ClearUndo) => {
                if let Ok(mut shared) = state.shared.lock() {
                    shared.undo_clear_requested = true;
                }
                Ok(())
            }
            Some(Deferred::ChatCancel) | None => Ok(()),
        };
    }
    if !is_queued_action(&name) {
        return Err("Unknown action".into());
    }
    enqueue(&state, Request { name, job, args })
}

#[tauri::command]
async fn save_edit(state: State<'_, Controller>, job: u64, args: Value) -> Result<(), String> {
    let (completion, settled) = tokio::sync::oneshot::channel();
    enqueue_request(
        &state,
        Request {
            name: "save_edit".into(),
            job,
            args,
        },
        Some(completion),
    )?;
    settled.await.map_err(|_| WORKER_STOPPED.to_owned())?
}

#[tauri::command]
fn clipboard_copy(
    state: State<Controller>,
    job: u64,
    revision: u64,
    source: String,
    selection: Option<String>,
    history_id: Option<String>,
    message_index: Option<usize>,
) -> Result<usize, String> {
    let shared = state
        .shared
        .lock()
        .map_err(|_| "Application state unavailable")?;
    // Chat answers and stored history entries are immutable snapshots independent of the
    // active Review job, so copying them never needs the correction surface to be idle.
    let job_independent = matches!(
        source.as_str(),
        "chat" | "history-original" | "history-corrected"
    );
    if !job_independent && shared.view["busy"] == true {
        return Err("An operation is running. Wait before copying text.".into());
    }
    if !job_independent
        && (shared.view["job"].as_u64() != Some(job)
            || shared.view["revision"].as_u64() != Some(revision))
    {
        return Err("Application state changed. Refresh before copying text.".into());
    }
    if matches!(source.as_str(), "history-original" | "history-corrected") {
        let id = history_id
            .as_deref()
            .ok_or("Missing history record identity")?;
        let text = shared
            .host
            .as_ref()
            .ok_or("History is unavailable")?
            .history
            .copy_text(id, &source)?;
        return publish_clipboard_text(&text);
    }
    let admitted = match source.as_str() {
        "corrected" => shared.view["corrected"]
            .as_str()
            .ok_or("No complete correction to copy")?,
        "original" => shared.view["original"]
            .as_str()
            .ok_or("No captured original to copy")?,
        "chat" => shared
            .host
            .as_ref()
            .and_then(|host| {
                message_index
                    .and_then(|index| host.chat.answer_at(index))
                    .or_else(|| host.chat.last_answer())
            })
            .ok_or("No chat answer to copy")?,
        "provisional" => shared.view["rejected"]["text"]
            .as_str()
            .filter(|text| !text.is_empty())
            .ok_or("No provisional model output to copy")?,
        _ => return Err("Unknown copy source".into()),
    };
    let text = resolve_clipboard_selection(admitted, selection.as_deref())?;
    publish_clipboard_text(text)
}

fn resolve_clipboard_selection<'a>(
    admitted: &'a str,
    selection: Option<&'a str>,
) -> Result<&'a str, String> {
    match selection {
        None => Ok(admitted),
        Some(sel) if admitted.contains(sel) => Ok(sel),
        Some(_) => Err("Selected text does not match the current output.".into()),
    }
}

fn pick_update_archive_sync() -> Option<String> {
    rfd::FileDialog::new()
        .set_title("Choose a Stet update archive")
        .add_filter("Update archive", &["zip"])
        .pick_file()
        .map(|path| path.to_string_lossy().into_owned())
}

#[tauri::command]
async fn choose_update_archive() -> Option<String> {
    tokio::task::spawn_blocking(pick_update_archive_sync)
        .await
        .ok()
        .flatten()
}

#[tauri::command]
async fn choose_chat_model() -> Option<String> {
    tokio::task::spawn_blocking(|| {
        rfd::FileDialog::new()
            .set_title("Choose local GGUF model for Chat")
            .add_filter("GGUF model", &["gguf"])
            .pick_file()
            .map(|path| path.to_string_lossy().into_owned())
    })
    .await
    .ok()
    .flatten()
}

fn export_diagnostics_with_redaction(
    shared: &Arc<Mutex<Shared>>,
    redact: bool,
) -> Result<String, String> {
    let shared = shared.lock().map_err(|_| "Application state unavailable")?;
    let host = shared.host.as_ref().ok_or("Diagnostics are unavailable")?;
    let mut report = host
        .diagnostics
        .export_with_redaction(redact)
        .map_err(|error| error.to_string())?;
    report.push_str(&host.events.export_redacted()?);
    Ok(report)
}

/// About exports follow the persisted text-redaction policy. Routine events
/// remain content-free and credential-labelled fields remain redacted in both modes.
fn configured_diagnostics(shared: &Arc<Mutex<Shared>>) -> Result<(String, bool), String> {
    let redact = shared
        .lock()
        .map_err(|_| "Application state unavailable")?
        .host
        .as_ref()
        .ok_or("Diagnostics are unavailable")?
        .settings
        .boolean("diagnostics.redact_text")
        != Some(false);
    let report = export_diagnostics_with_redaction(shared, redact)?;
    Ok((report, redact))
}

#[tauri::command]
async fn export_diagnostics(state: State<'_, Controller>) -> Result<String, String> {
    let (text, redact) = configured_diagnostics(&state.shared)?;
    tokio::task::spawn_blocking(move || {
        let Some(path) = rfd::FileDialog::new()
            .set_title(if redact {
                "Save redacted diagnostics"
            } else {
                "Save diagnostics including captured text and model output"
            })
            .set_file_name(if redact {
                "stet-diagnostics-redacted.txt"
            } else {
                "stet-diagnostics-with-text.txt"
            })
            .add_filter("Text", &["txt"])
            .save_file()
        else {
            return Ok(String::new());
        };
        std::fs::write(&path, text).map_err(|error| error.to_string())?;
        Ok(path.to_string_lossy().into_owned())
    })
    .await
    .map_err(|error| error.to_string())?
}

/// Open the logs directory in the platform file manager, creating it first. Shared by the
/// inspector command and the tray's "Open log folder" item so both have exactly the same behaviour.
fn open_log_folder(shared: &Arc<Mutex<Shared>>) -> Result<(), String> {
    let root = {
        let shared = shared.lock().map_err(|_| "Application state unavailable")?;
        shared
            .host
            .as_ref()
            .map(|host| host.root.join("logs"))
            .ok_or("Logs are unavailable")?
    };
    std::fs::create_dir_all(&root).map_err(|error| error.to_string())?;
    #[cfg(windows)]
    let mut command = {
        let mut command = std::process::Command::new("explorer.exe");
        command.arg(&root);
        command
    };
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut command = std::process::Command::new("/usr/bin/open");
        command.arg(&root);
        command
    };
    #[cfg(not(any(windows, target_os = "macos")))]
    let mut command = {
        let mut command = std::process::Command::new("xdg-open");
        command.arg(&root);
        command
    };
    command
        .spawn()
        .map(|_| ())
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn open_logs(state: State<Controller>) -> Result<(), String> {
    open_log_folder(&state.shared)
}

fn project_link(target: &str) -> Result<&'static str, String> {
    match target {
        "support" => Ok("https://ko-fi.com/amrzriek"),
        "releases" => Ok("https://github.com/AmrZriek/Stet/releases/latest"),
        _ => Err("Unknown project link; no page was opened.".into()),
    }
}

/// Window controls that must keep working even when the JavaScript window API is not
/// available in the webview. Closing means hide-to-tray, the same meaning the title bar's ×
/// has; when no tray exists nothing could reopen the window, so closing means quitting.
/// What a title-bar control means once the process state is known.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WindowAction {
    Minimize,
    /// Hide to the tray; the app keeps running and the tray can reopen it.
    Hide,
    /// Quit: with no tray, a hidden window could never be reopened.
    Exit,
}

fn window_action(command: &str, tray_available: bool) -> Result<WindowAction, String> {
    match command {
        "minimize" => Ok(WindowAction::Minimize),
        "close" if tray_available => Ok(WindowAction::Hide),
        "close" => Ok(WindowAction::Exit),
        other => Err(format!("{other} is not a window command.")),
    }
}

// Run on the window thread. A nonactivating status reveal uses Win32 directly,
// so Tao can still have its cached visibility flag set to hidden.
#[cfg(windows)]
fn hide_main_window(window: &tauri::WebviewWindow) -> Result<(), String> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{IsWindowVisible, SW_HIDE, ShowWindow};
    window.hide().map_err(|error| error.to_string())?;
    let hwnd = window.hwnd().map_err(|error| error.to_string())?.0 as _;
    unsafe {
        if IsWindowVisible(hwnd) != 0 {
            ShowWindow(hwnd, SW_HIDE);
        }
    }
    Ok(())
}

#[cfg(not(windows))]
fn hide_main_window(window: &tauri::WebviewWindow) -> Result<(), String> {
    window.hide().map_err(|error| error.to_string())
}

/// Closing Stet while a correction or model load is running cancels that work. Before this the
/// hidden window kept correcting, burned the GPU to completion and surfaced a failure nobody
/// asked to see. The window stays dismissed; a later explicit hotkey/tray action reopens it.
fn cancel_running_work_on_close(shared: &Arc<Mutex<Shared>>) {
    let Ok(mut state) = shared.lock() else {
        return;
    };
    let mut cancelled_any = false;
    if let Some(host) = state.host.as_ref()
        && host.chat.busy
    {
        host.chat_cancel.cancel();
        cancelled_any = true;
    }
    if state.view["busy"] == true {
        let operation = state.view["operationName"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        if matches!(
            operation.as_str(),
            "capture"
                | "retry_capture"
                | "rerun"
                | "correct_each_line"
                | "load_on_capture"
                | "load"
                | "model_restart"
        ) {
            state.cancel.cancel();
            state.native_cancel.cancel();
            state.cancelled_by_close = true;
            state.view["cancelled"] = true.into();
            state.view["eligible"] = false.into();
            state.view["status"] =
                "Window closed; the running operation was cancelled. Nothing was applied.".into();
            cancelled_any = true;
        }
    }
    if cancelled_any {
        // A queued press must not revive the hidden window after the close request.
        state.pending_capture = None;
        state.pending_rerun = None;
    }
    if cancelled_any && let Some(host) = state.host.as_ref() {
        let _ = host.events.record(
            "cancel_requested",
            RoutineOutcome::Stopped,
            Some("window_closed"),
            Duration::ZERO,
        );
    }
}

#[tauri::command]
fn window_command(
    app: tauri::AppHandle,
    state: State<Controller>,
    command: String,
) -> Result<(), String> {
    let window = app
        .get_webview_window(MAIN_WINDOW)
        .ok_or("The main window is not available.")?;
    match window_action(&command, app.try_state::<tray::TrayHandles>().is_some())? {
        WindowAction::Minimize => window.minimize().map_err(|error| error.to_string()),
        WindowAction::Hide => {
            set(&state.shared, |view| view["windowDismissed"] = true.into());
            request_idle_touch(&state.shared);
            cancel_running_work_on_close(&state.shared);
            hide_main_window(&window)
        }
        WindowAction::Exit => {
            app.exit(0);
            Ok(())
        }
    }
}

#[tauri::command]
fn open_project_link(target: String) -> Result<(), String> {
    let url = project_link(&target)?;
    #[cfg(windows)]
    let mut command = {
        let mut command = std::process::Command::new("rundll32.exe");
        command.args(["url.dll,FileProtocolHandler", url]);
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
        command
    };
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut command = std::process::Command::new("/usr/bin/open");
        command.arg(url);
        command
    };
    #[cfg(not(any(windows, target_os = "macos")))]
    let mut command = {
        let mut command = std::process::Command::new("xdg-open");
        command.arg(url);
        command
    };
    command
        .spawn()
        .map(|_| ())
        .map_err(|error| error.to_string())
}

/// Copy redacted diagnostics to the clipboard without a file dialog or network access
/// (contract §7). Tray copy never emits unredacted captured text or model output.
fn copy_debug_info(app: &tauri::AppHandle, controller: &Controller) {
    let result = export_diagnostics_with_redaction(&controller.shared, true)
        .and_then(|text| stet_v2_native::copy_to_clipboard(&text));
    match result {
        Ok(()) => tray_notice_kind(
            app,
            controller,
            osd::OsdKind::Success,
            "Redacted diagnostics copied to clipboard.".into(),
        ),
        Err(error) => tray_notice_kind(app, controller, osd::OsdKind::Warning, error),
    }
}

#[cfg(windows)]
fn activate_window(window: &tauri::WebviewWindow) {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        BringWindowToTop, GetForegroundWindow, GetWindowThreadProcessId, HWND_TOP, IsIconic,
        SW_RESTORE, SW_SHOW, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SetForegroundWindow,
        SetWindowPos, ShowWindow,
    };

    struct ThreadInputGuard {
        current: u32,
        foreground: u32,
        attached: bool,
    }

    impl ThreadInputGuard {
        fn attach_to(hwnd: HWND) -> Self {
            let current = unsafe { GetCurrentThreadId() };
            let fg_hwnd = unsafe { GetForegroundWindow() };
            if fg_hwnd.is_null() || fg_hwnd == hwnd {
                return Self {
                    current,
                    foreground: 0,
                    attached: false,
                };
            }
            let foreground = unsafe { GetWindowThreadProcessId(fg_hwnd, std::ptr::null_mut()) };
            if foreground == 0 || foreground == current {
                return Self {
                    current,
                    foreground,
                    attached: false,
                };
            }
            let attached = unsafe { AttachThreadInput(current, foreground, 1) } != 0;
            Self {
                current,
                foreground,
                attached,
            }
        }
    }

    impl Drop for ThreadInputGuard {
        fn drop(&mut self) {
            if self.attached {
                unsafe {
                    AttachThreadInput(self.current, self.foreground, 0);
                }
            }
        }
    }

    if let Ok(raw_hwnd) = window.hwnd() {
        let hwnd: HWND = raw_hwnd.0 as _;
        unsafe {
            if IsIconic(hwnd) != 0 {
                ShowWindow(hwnd, SW_RESTORE);
            }
            ShowWindow(hwnd, SW_SHOW);
            SetWindowPos(
                hwnd,
                HWND_TOP as _,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
            );
            let _guard = ThreadInputGuard::attach_to(hwnd);
            BringWindowToTop(hwnd);
            SetForegroundWindow(hwnd);
            SetFocus(hwnd);
        }
    }
    // show() is a no-op on a minimized window; tray navigation must bring it back
    // without unmaximizing a window that is simply hidden/behind.
    if window.is_minimized().unwrap_or(false) {
        let _ = window.unminimize();
    }
    let _ = window.show();
    let _ = window.set_focus();
}

#[cfg(not(windows))]
fn activate_window(window: &tauri::WebviewWindow) {
    // show() is a no-op on a minimized window; tray navigation must bring it back
    // without unmaximizing a window that is simply hidden/behind.
    if window.is_minimized().unwrap_or(false) {
        let _ = window.unminimize();
    }
    let _ = window.show();
    let _ = window.set_focus();
}

fn show(app: &tauri::AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        if window_dismissed(&handle) {
            return;
        }
        if let Some(window) = handle.get_webview_window("main") {
            // Unminimize BEFORE placing on the cursor monitor so SW_RESTORE
            // does not snap an iconic window back to its old monitor's normal rect.
            let was_minimized = window.is_minimized().unwrap_or(false);
            if was_minimized {
                let _ = window.unminimize();
            }
            place_window_on_cursor_monitor(&handle, &window);
            activate_window(&window);
            if was_minimized {
                place_window_on_cursor_monitor(&handle, &window);
            }
        }
    });
}

fn notify_setup_required(app: &tauri::AppHandle, shared: &Arc<Mutex<Shared>>) {
    set(shared, |view| {
        let next = view["setupPromptNonce"]
            .as_u64()
            .unwrap_or(0)
            .saturating_add(1);
        view["setupPromptNonce"] = next.into();
        view["windowDismissed"] = false.into();
    });
    show(app);
    let _ = app.emit("stet://setup-required", json!({}));
}

struct PreparedLoadCapture {
    target: CapturedTarget,
    document: ProtectedDocument,
    options: stet_v2_core::correction::Options,
    job_id: u64,
    task_id: String,
    strength_id: String,
    template_id: Option<String>,
    capture_info: Value,
    silent: bool,
    binding: String,
}

struct LoadCaptureOutcome {
    native: Option<NativeSession>,
    result: Result<PreparedLoadCapture, String>,
    silent: bool,
    binding: String,
}

fn run_load_capture_blocking(
    mut native: Option<NativeSession>,
    shared: Arc<Mutex<Shared>>,
    cancel: CancellationToken,
    req: Request,
    capture_job: u64,
    prep_silent: bool,
    binding: String,
) -> LoadCaptureOutcome {
    if native.is_none() && !cancel.is_cancelled() {
        native = start_native_session(&shared);
    }
    let result = (|| {
        let selection = {
            let state = shared.lock().map_err(|_| "Application state unavailable")?;
            let host = state.host.as_ref().ok_or("Settings unavailable")?;
            host.run_selection(req.args["taskId"].as_str())?
        };
        let session = native
            .as_mut()
            .ok_or("Native helper unavailable. Press the shortcut again to retry.")?;
        let (target, document, options) = capture_and_protect(
            session,
            &shared,
            capture_job,
            &req.args,
            &selection,
            &cancel,
        )?;
        Ok::<_, String>(PreparedLoadCapture {
            capture_info: target.provenance_summary(),
            target,
            document,
            options,
            job_id: capture_job,
            task_id: selection.task_id,
            strength_id: selection.strength_id,
            template_id: selection.template_id,
            silent: prep_silent,
            binding: binding.clone(),
        })
    })();
    LoadCaptureOutcome {
        native,
        result,
        silent: prep_silent,
        binding,
    }
}

fn reset_capture_delivery_view(view: &mut Value) {
    view["delivery"] = Value::Null;
    view["retryArmed"] = false.into();
    view["undoAvailable"] = false.into();
    view["undoCopyOriginal"] = false.into();
    view["stream"] = "".into();
    view["taskChanged"] = false.into();
    view["rerunSelection"] = Value::Null;
    view["status"] = "Correcting captured text… Partial output is display only.".into();
}

#[allow(clippy::too_many_arguments)]
fn apply_prepared_load_capture_view(
    view: &mut Value,
    job_id: u64,
    original: &str,
    capture_info: Value,
    task_id: &str,
    strength_id: &str,
    template_id: Option<&str>,
) {
    view["job"] = job_id.into();
    view["original"] = original.into();
    view["corrected"] = Value::Null;
    view["segments"] = json!([]);
    view["rejected"] = Value::Null;
    view["eligible"] = false.into();
    view["captureInfo"] = capture_info;
    view["capturedTask"] = json!(task_id);
    view["capturedStrength"] = json!(strength_id);
    view["capturedTemplate"] = json!(template_id);
    view["revision"] = (view["revision"].as_u64().unwrap_or(0) + 1).into();
    reset_capture_delivery_view(view);
}

fn window_dismissed(app: &tauri::AppHandle) -> bool {
    app.try_state::<Controller>().is_some_and(|state| {
        state
            .shared
            .lock()
            .is_ok_and(|state| state.view["windowDismissed"] == true)
    })
}

/// A login launch must stay in the tray: the startup model load finishes through
/// the same completion path as an interactive operation, so the initial view is
/// marked dismissed until the owner opens Stet or presses a shortcut.
fn mark_start_in_tray(view: &mut Value, start_in_tray: bool) {
    if start_in_tray {
        view["windowDismissed"] = true.into();
    }
}

fn capture_view(shared: &Arc<Mutex<Shared>>, silent: bool) -> Option<&'static str> {
    if silent {
        return None;
    }
    if let Ok(mut state) = shared.lock() {
        if let Some(host) = state.host.as_mut() {
            host.view = "review".into();
        }
        state.view["view"] = json!("review");
    }
    Some("review")
}

/// Operations that capture the owner's selection: a panel press of one of these is a request to
/// see Review, whatever the outcome is.
fn capture_operation(name: &str) -> bool {
    matches!(name, "capture" | "retry_capture" | "load_on_capture")
}

/// Select Review for a panel capture press and tell the open surface to follow.
///
/// This happens when the press is accepted, not when the work settles: a capture that starts by
/// loading a model, a retry or a refusal must all answer on the review surface, and selecting it
/// up front never overrides a navigation the owner makes afterwards.
fn select_review_for_capture(app: &tauri::AppHandle, shared: &Arc<Mutex<Shared>>, name: &str) {
    if !capture_operation(name) {
        return;
    }
    if let Some(view) = capture_view(shared, false) {
        let _ = app.emit("stet://navigate", json!({"view": view}));
    }
}

fn show_status_without_focus(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || {
            if window_dismissed(&handle) {
                return;
            }
            place_window_on_cursor_monitor(&handle, &window);
            #[cfg(windows)]
            if let Ok(hwnd) = window.hwnd() {
                unsafe {
                    use windows_sys::Win32::UI::WindowsAndMessaging::{
                        HWND_TOP, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
                        SWP_SHOWWINDOW, SetWindowPos, ShowWindow,
                    };
                    ShowWindow(hwnd.0 as _, SW_SHOWNOACTIVATE);
                    // ShowWindow alone does nothing to an already-visible window, so a status
                    // that must be seen while the editor keeps focus has to be raised explicitly.
                    // Without this the window can stay behind the editor and the press reads as
                    // "the shortcut did nothing" even though a status was published.
                    SetWindowPos(
                        hwnd.0 as _,
                        HWND_TOP as _,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                }
            }
            #[cfg(not(windows))]
            {
                let _ = window.show();
            }
        });
    }
}

fn proof_view(
    shared: &Arc<Mutex<Shared>>,
    job: &CorrectionJob,
    review: &Option<review::Review>,
    eligible: bool,
) {
    set(shared, |view| {
        let corrected = job.corrected().map(Value::from).unwrap_or(Value::Null);
        let segments = review
            .as_ref()
            .map(|review| review.snapshot())
            .unwrap_or_else(|| json!([]));
        let changed = view["job"] != job.identity().job
            || view["original"] != job.original()
            || view["corrected"] != corrected
            || view["segments"] != segments;
        view["job"] = job.identity().job.into();
        view["original"] = job.original().into();
        view["corrected"] = corrected;
        view["segments"] = segments;
        view["eligible"] = (eligible && view["cancelled"] != true).into();
        if changed {
            view["revision"] = (view["revision"].as_u64().unwrap_or(0) + 1).into();
        }
    });
}

/// The provisional text a refused correction produced. Display state only: no admission,
/// no eligibility, no clipboard authority. It exists so the refusal can be explained instead
/// of looking like the app reset itself after streaming output.
fn record_rejected(shared: &Arc<Mutex<Shared>>, job: u64, code: &str, reason: &str, text: &str) {
    set(shared, |view| {
        view["rejected"] = json!({
            "job": job,
            "code": code,
            "reason": reason,
            "text": text,
        });
        // A rejected output can never leave the proof eligible, whatever the caller does next.
        view["eligible"] = false.into();
        view["revision"] = (view["revision"].as_u64().unwrap_or(0) + 1).into();
    });
}

fn clear_rejected(shared: &Arc<Mutex<Shared>>) {
    set(shared, |view| {
        view["rejected"] = Value::Null;
        view["eligible"] = false.into();
    });
}

fn tray_click(app: &tauri::AppHandle, id: &str) {
    let Some(controller) = app.try_state::<Controller>() else {
        return;
    };
    let (job, revision, undo_available, corrected) = {
        let Ok(shared) = controller.shared.lock() else {
            return;
        };
        (
            shared.view["job"].as_u64().unwrap_or(0),
            shared.view["revision"].as_u64().unwrap_or(0),
            shared.view["undoAvailable"] == true,
            shared.view["corrected"].as_str().map(str::to_owned),
        )
    };
    let navigate = |view: &str| {
        // inspect.view is the host's last-requested view (contract §3), so keep it in step with
        // the tray request; otherwise a later host.sync would publish the previous surface.
        if let Ok(mut shared) = controller.shared.lock()
            && let Some(host) = shared.host.as_mut()
        {
            host.view = view.to_owned();
        }
        let _ = app.emit("stet://navigate", json!({"view": view}));
        set(&controller.shared, |state| state["view"] = json!(view));
    };
    // A Correct Text item selects through the same surface action Review uses, then captures
    // without a task override so custom strengths and templates behave exactly as in Review.
    if let Some((action, selection)) = tray::selection_for_menu_id(id) {
        match surface_result(app, &controller, action, json!({"id": selection})) {
            Ok(()) => capture_from_tray(app, &controller, job),
            Err(error) => tray_notice(app, &controller, error),
        }
        return;
    }
    // Every navigation item shows and focuses the main window before asking for its view. The
    // window can be hidden (e.g. after a verified Replace), and a navigation that changes an
    // unobserved view is a lie; the design's tray is the quick control point.
    if let Some(view) = tray::navigation_for_menu_id(id) {
        set(&controller.shared, |state| {
            state["windowDismissed"] = false.into()
        });
        show(app);
        navigate(view);
        return;
    }
    match id {
        tray::id::BROWSE => enqueue_from_tray(
            app,
            &controller,
            Request {
                name: "choose_model".into(),
                job,
                args: Value::Null,
            },
        ),
        tray::id::LOAD => {
            let (server, model) = {
                let Ok(shared) = controller.shared.lock() else {
                    return;
                };
                let Some(host) = shared.host.as_ref() else {
                    return;
                };
                (
                    host.settings.backend_executable(),
                    host.settings.correction_path(),
                )
            };
            enqueue_from_tray(
                app,
                &controller,
                Request {
                    name: "load".into(),
                    job,
                    args: json!({"server": server, "model": model}),
                },
            );
        }
        tray::id::UNLOAD => enqueue_from_tray(
            app,
            &controller,
            Request {
                name: "model_unload".into(),
                job,
                args: Value::Null,
            },
        ),
        tray::id::COPY_LAST => {
            // The menu item is the in-app Copy corrected path: a captured original is not a
            // correction and the item is disabled without one.
            match corrected {
                Some(text) => match stet_v2_native::copy_to_clipboard(&text) {
                    Ok(()) => tray_notice_kind(
                        app,
                        &controller,
                        osd::OsdKind::Success,
                        "Copied last correction to clipboard.".into(),
                    ),
                    Err(error) => tray_notice_kind(
                        app,
                        &controller,
                        osd::OsdKind::Warning,
                        format!("Could not copy last correction: {error}"),
                    ),
                },
                None => tray_notice_kind(
                    app,
                    &controller,
                    osd::OsdKind::Warning,
                    "No completed correction to copy.".into(),
                ),
            }
        }
        id if id.starts_with(tray::id::RECENT_PREFIX) => {
            // Selecting a recent row adopts that path through the same action the UI uses.
            let Ok(index) = id
                .trim_start_matches(tray::id::RECENT_PREFIX)
                .parse::<usize>()
            else {
                return;
            };
            let (path, unavailable) = {
                let Ok(shared) = controller.shared.lock() else {
                    return;
                };
                let Some(host) = shared.host.as_ref() else {
                    return;
                };
                let Some(entry) = host.settings.recents().get(index).cloned() else {
                    return;
                };
                (
                    entry["path"].as_str().map(str::to_owned),
                    entry["unavailable"].as_bool().unwrap_or(true),
                )
            };
            match path {
                Some(path) if !unavailable => surface(
                    app,
                    &controller,
                    "recents_use",
                    json!({"path": path, "kind": "correction"}),
                ),
                _ => tray_notice(
                    app,
                    &controller,
                    "That recent model file is no longer present.".into(),
                ),
            }
        }
        tray::id::UNDO => {
            if undo_available {
                enqueue_from_tray(
                    app,
                    &controller,
                    Request {
                        name: "undo".into(),
                        job,
                        args: json!({"revision": revision}),
                    },
                );
            } else {
                tray_notice(
                    app,
                    &controller,
                    "No live undo. Copy original remains available for recovery.".into(),
                );
            }
        }
        tray::id::OPEN_LOGS => {
            if let Err(error) = open_log_folder(&controller.shared) {
                tray_notice(app, &controller, error);
            }
        }
        tray::id::COPY_DEBUG => copy_debug_info(app, &controller),
        tray::id::CHECK_UPDATES => {
            #[cfg(target_os = "macos")]
            {
                let check_app = app.clone();
                let check_controller = controller.inner().clone();
                tauri::async_runtime::spawn(async move {
                    let _ = macos_update_check(check_app, check_controller).await;
                });
            }
            #[cfg(not(target_os = "macos"))]
            surface(app, &controller, "update_check", json!({}));
            set(&controller.shared, |state| {
                state["windowDismissed"] = false.into()
            });
            show(app);
            navigate("settings.about");
        }
        tray::id::STAGE_UPDATE => {
            let app_clone = app.clone();
            std::thread::spawn(move || {
                let Some(path) = pick_update_archive_sync() else {
                    return;
                };
                let Some(controller) = app_clone.try_state::<Controller>() else {
                    return;
                };
                surface(
                    &app_clone,
                    &controller,
                    "update_stage",
                    json!({"archive": path}),
                );
                set(&controller.shared, |state| {
                    state["windowDismissed"] = false.into()
                });
                show(&app_clone);
                if let Ok(mut shared) = controller.shared.lock()
                    && let Some(host) = shared.host.as_mut()
                {
                    host.view = "settings.about".to_owned();
                }
                let _ = app_clone.emit("stet://navigate", json!({"view": "settings.about"}));
                set(&controller.shared, |state| {
                    state["view"] = json!("settings.about")
                });
            });
        }
        tray::id::STARTUP => {
            let enabled = {
                let Ok(shared) = controller.shared.lock() else {
                    return;
                };
                shared
                    .host
                    .as_ref()
                    .and_then(|host| startup_status(host)["effective"].as_bool())
                    .unwrap_or(false)
            };
            surface(
                app,
                &controller,
                "settings_set",
                json!({"path": "general.startup_requested", "value": !enabled}),
            );
        }
        tray::id::QUIT => app.exit(0),
        _ => {}
    }
}

fn main_window_is_visible(app: &tauri::AppHandle) -> bool {
    app.get_webview_window(MAIN_WINDOW)
        .and_then(|window| window.is_visible().ok())
        .unwrap_or(false)
}

/// Tell the user what a tray item did, or why it refused, in the persistent status line, as
/// a notice in the window, and via the OSD when the main window is hidden so tray clicks
/// never vanish into silence.
fn tray_notice_kind(
    app: &tauri::AppHandle,
    controller: &Controller,
    kind: osd::OsdKind,
    text: String,
) {
    set(&controller.shared, |view| {
        view["status"] = text.clone().into()
    });
    let notice_kind = match kind {
        osd::OsdKind::Warning => "error",
        osd::OsdKind::Success => "success",
        _ => "info",
    };
    let _ = app.emit("stet://notice", json!({"text": text, "kind": notice_kind}));
    if !main_window_is_visible(app) {
        let osd_app = app.clone();
        let osd_text = text;
        std::thread::spawn(move || {
            let _ = osd::show(&osd_app, &osd_text, kind, || {});
        });
    }
}

fn tray_notice(app: &tauri::AppHandle, controller: &Controller, text: String) {
    tray_notice_kind(app, controller, osd::OsdKind::Info, text);
}

/// Queue one tray request and report a refusal instead of clicking into silence.
fn enqueue_from_tray(app: &tauri::AppHandle, controller: &Controller, request: Request) {
    if let Err(error) = enqueue(controller, request) {
        tray_notice_kind(app, controller, osd::OsdKind::Warning, error);
    }
}

fn capture_from_tray(app: &tauri::AppHandle, controller: &Controller, job: u64) {
    enqueue_from_tray(
        app,
        controller,
        Request {
            name: "capture".into(),
            job,
            args: capture_args(),
        },
    );
}

/// The tray always captures with the selection the previous action just persisted: taskId null
/// makes the worker resolve the current strength/template exactly as Review does.
fn capture_args() -> Value {
    json!({"trigger": 0x78, "taskId": Value::Null})
}

fn surface_result(
    app: &tauri::AppHandle,
    controller: &Controller,
    name: &str,
    args: Value,
) -> Result<(), String> {
    let result = (|| -> Result<Value, String> {
        let mut shared = controller
            .shared
            .lock()
            .map_err(|_| "Application state unavailable")?;
        let Shared { view, host, .. } = &mut *shared;
        let host = host.as_mut().ok_or("Host surfaces are unavailable")?;
        let result = dispatch_surface_action(
            host,
            view,
            name,
            &args,
            apply_startup,
            apply_startup_replace,
        );
        let availability = view["availability"]
            .as_str()
            .unwrap_or("Unloaded")
            .to_owned();
        let reason = view["availabilityReason"].as_str().map(str::to_owned);
        host.sync(view, &availability, reason.as_deref());
        result.map(|_| view.clone())
    })();
    if let Ok(view) = &result {
        tray::sync(app, view);
    }
    let (navigate, notice) = take_pending(&controller.shared);
    if let Some(view) = navigate {
        let _ = app.emit("stet://navigate", json!({"view": view}));
    }
    if let Some(text) = notice {
        let _ = app.emit("stet://notice", json!({"text": text}));
    }
    result.map(|_| ())
}

fn surface(app: &tauri::AppHandle, controller: &Controller, name: &str, args: Value) {
    if let Err(error) = surface_result(app, controller, name, args) {
        tray_notice_kind(app, controller, osd::OsdKind::Warning, error);
    }
}

fn download_from_catalog(
    shared: &Arc<Mutex<Shared>>,
    runtime: &tokio::runtime::Runtime,
    args: &Value,
) -> Result<(), String> {
    let choice = downloads::DownloadChoice::from_id(
        args["kind"].as_str().unwrap_or(""),
        args["id"].as_str().unwrap_or(""),
    )?;
    let (root, cancel) = {
        let mut state = shared.lock().map_err(|_| "Application state unavailable")?;
        state.host.as_mut().ok_or("Settings unavailable")?.download = downloads::DownloadState {
            status: "starting",
            name: args["id"].as_str().unwrap_or("").into(),
            ..Default::default()
        };
        (
            state
                .host
                .as_ref()
                .ok_or("Settings unavailable")?
                .root
                .clone(),
            state.cancel.clone(),
        )
    };
    let selected = runtime.block_on(downloads::download(
        &root,
        choice,
        cancel.clone(),
        |progress| {
            if let Ok(mut state) = shared.lock()
                && let Some(host) = state.host.as_mut()
            {
                host.download = progress;
            }
        },
    ));
    let mut state = shared.lock().map_err(|_| "Application state unavailable")?;
    let host = state.host.as_mut().ok_or("Settings unavailable")?;
    // Cancellation and selection share the same lock as the cancel command.
    let result = selected.and_then(|path| save_download_selection(host, choice, &path, &cancel));
    host.download.status = if result.is_ok() {
        "complete"
    } else if cancel.is_cancelled() {
        "cancelled"
    } else {
        "error"
    };
    host.download.error = result.as_ref().err().cloned();
    if result.is_ok() {
        state.view["pathsRevision"] =
            (state.view["pathsRevision"].as_u64().unwrap_or(0) + 1).into();
    }
    result
}

fn save_download_selection(
    host: &mut Host,
    choice: downloads::DownloadChoice,
    path: &Path,
    cancel: &CancellationToken,
) -> Result<(), String> {
    if cancel.is_cancelled() {
        return Err("Setup cancelled. Files were retained but not selected.".into());
    }
    if choice.is_model() {
        host.settings.set_correction_path(path)
    } else {
        host.settings.set_backend_path(path)
    }
    .map_err(|error| {
        format!("Files were verified, but their selection could not be saved: {error}")
    })
}

fn discard_review(
    shared: &Arc<Mutex<Shared>>,
    native: &mut Option<NativeSession>,
    job: &mut Option<CorrectionJob>,
    captured: &mut Option<CapturedTarget>,
    review: &mut Option<review::Review>,
    attempted: &mut bool,
    last_history: &mut Option<String>,
) {
    if let Some(session) = native.as_mut() {
        session.clear_undo();
    }
    *job = None;
    *captured = None;
    *review = None;
    *attempted = false;
    *last_history = None;
    if let Ok(mut state) = shared.lock()
        && let Some(host) = state.host.as_mut()
    {
        host.writing_requests = None;
    }
    set(shared, |view| {
        view["job"] = 0.into();
        view["original"] = "".into();
        view["corrected"] = Value::Null;
        view["segments"] = json!([]);
        view["stream"] = "".into();
        view["rejected"] = Value::Null;
        view["delivery"] = Value::Null;
        view["retryArmed"] = false.into();
        view["undoAvailable"] = false.into();
        view["undoCopyOriginal"] = false.into();
        view["undoExpiresAt"] = Value::Null;
        view["eligible"] = false.into();
        view["taskChanged"] = false.into();
        view["capturedTask"] = Value::Null;
        view["rerunSelection"] = Value::Null;
        view["capturedStrength"] = Value::Null;
        view["capturedTemplate"] = Value::Null;
        view["captureInfo"] = Value::Null;
        view["revision"] = (view["revision"].as_u64().unwrap_or(0) + 1).into();
    });
}

/// A capture that actually succeeded is what supersedes the previous review. Doing this before
/// the capture let any refusal (focus moved, target lost, keys held, empty selection) erase the
/// model's previous output together with the only copy the owner could read. The old proof stays
/// intact and display-only until the new target and protected document exist.
fn supersede_review_after_capture(
    shared: &Arc<Mutex<Shared>>,
    native: &mut Option<NativeSession>,
    attempted: &mut bool,
    last_history: &mut Option<String>,
) {
    if let Some(session) = native.as_mut() {
        session.clear_undo();
    }
    *attempted = false;
    *last_history = None;
    if let Ok(mut state) = shared.lock()
        && let Some(host) = state.host.as_mut()
    {
        host.writing_requests = None;
    }
}

fn start_native_session(shared: &Arc<Mutex<Shared>>) -> Option<NativeSession> {
    let session = std::env::current_exe()
        .map_err(|_| "Cannot locate the native helper beside this executable".to_owned())
        .and_then(|executable| NativeSession::start(executable.with_file_name("stet-v2-uia.exe")));
    if let Ok(mut state) = shared.lock() {
        state.native_epochs = session.as_ref().ok().map(NativeSession::epoch_recorder);
        state.view["nativeReady"] = session.is_ok().into();
        state.view["nativeError"] = session
            .as_ref()
            .err()
            .map_or(Value::Null, |error| json!(error));
    }
    session.ok()
}

fn show_load_capture_refusal(
    app: &tauri::AppHandle,
    shared: &Arc<Mutex<Shared>>,
    error: &str,
    silent: bool,
    binding: &str,
) {
    let notice = if silent {
        silent_reason(error.to_owned(), binding)
    } else {
        set(shared, |view| {
            view["lastFailure"] = json!({"operation": "capture", "reason": error});
            view["status"] = json!(error);
        });
        show_status_without_focus(app);
        panel_failure_notice(error).to_owned()
    };
    show_silent_status(app, &notice, osd::OsdKind::Warning);
}

fn worker(app: tauri::AppHandle, shared: Arc<Mutex<Shared>>, receiver: mpsc::Receiver<Request>) {
    // Held for the whole thread: if any operation panics, the guard clears the latched busy
    // state so the next trigger can recover instead of being refused forever.
    if let Ok(mut state) = shared.lock() {
        state.view["workerAlive"] = true.into();
    }
    let mut guard = WorkerGuard(Some(shared.clone()));
    let runtime = match tokio::runtime::Runtime::new() {
        Ok(runtime) => runtime,
        Err(error) => {
            set(&shared, |view| {
                view["status"] = format!("Runtime unavailable: {error}").into();
                view["busy"] = false.into();
            });
            return;
        }
    };
    let mut native = start_native_session(&shared);
    let mut backend: Option<OwnedBackend> = None;
    let mut backend_key: Option<ChatBackendKey> = None;
    let mut chat_backend: Option<(ChatBackendKey, OwnedBackend)> = None;
    let mut job: Option<CorrectionJob> = None;
    let mut captured: Option<CapturedTarget> = None;
    let mut review: Option<review::Review> = None;
    let mut next_job = 0_u64;
    let mut model_epoch = 0_u64;
    let mut attempted = false;
    let mut last_history: Option<String> = None;
    // One idle clock per loaded process. They start when a backend becomes `Ready`, refresh on
    // use, and disappear with the process they describe.
    let mut correction_idle: Option<lifecycle::IdleClock> = None;
    let mut chat_idle: Option<lifecycle::IdleClock> = None;
    let mut carried_pending_busy = false;
    publish(&shared, backend.as_ref());
    loop {
        let idle_touch = shared
            .lock()
            .ok()
            .is_some_and(|mut state| std::mem::take(&mut state.idle_touch_requested));
        if idle_touch {
            if backend
                .as_ref()
                .is_some_and(|b| b.state() == BackendState::Ready)
            {
                arm_clock(&mut correction_idle, idle_policy(&shared, "correction"));
            }
            if chat_backend
                .as_ref()
                .is_some_and(|(_, b)| b.state() == BackendState::Ready)
            {
                arm_clock(&mut chat_idle, idle_policy(&shared, "chat"));
            }
        }
        let ready = backend
            .as_ref()
            .is_some_and(|b| b.state() == BackendState::Ready);
        let (pending, cleared_carried_busy) = shared
            .lock()
            .ok()
            .map(|mut state| {
                take_pending_or_clear_carried_busy(&mut state, ready, &mut carried_pending_busy)
            })
            .unwrap_or((None, false));
        if cleared_carried_busy {
            publish(&shared, backend.as_ref());
        }
        let mut request = if let Some(req) = pending {
            req
        } else {
            match receiver.recv_timeout(Duration::from_millis(250)) {
                Ok(request) => request,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if let Some(backend) = backend.as_ref() {
                        observe_backend_state(&shared, backend.state());
                    }
                    recheck_backend_devices(
                        &shared,
                        &runtime,
                        backend.as_mut(),
                        &mut chat_backend,
                        &mut chat_idle,
                    );
                    let window_dismissed = shared
                        .lock()
                        .is_ok_and(|state| state.view["windowDismissed"] == true);
                    let proof_open = review_defers_idle_release(
                        review.is_some(),
                        attempted,
                        main_window_is_visible(&app),
                        window_dismissed,
                    );
                    let released = idle_tick(
                        &shared,
                        &mut backend,
                        &mut chat_backend,
                        &mut correction_idle,
                        &mut chat_idle,
                        proof_open,
                    );
                    if backend.is_none() {
                        backend_key = None;
                    }
                    if released
                        && let Some(snapshot) = shared.lock().ok().map(|state| state.view.clone())
                    {
                        tray::sync(&app, &snapshot);
                    }
                    continue;
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        };
        if request.name == "shutdown" {
            guard.disarm();
            break;
        }
        recheck_backend_devices(
            &shared,
            &runtime,
            backend.as_mut(),
            &mut chat_backend,
            &mut chat_idle,
        );
        let edit_completion = if request.name == "save_edit" {
            shared
                .lock()
                .ok()
                .and_then(|mut state| state.edit_completion.take())
        } else {
            None
        };
        if request.name == "capture"
            && !backend
                .as_ref()
                .is_some_and(|backend| backend.state() == BackendState::Ready)
            && let Ok(mut state) = shared.lock()
            && state.view["availability"] != "Missing"
        {
            rewrite_capture_for_load(&state, &mut request);
            state.view["operationName"] = json!(request.name);
            state.view["operationPhase"] = operation_phase(&request.name).into();
        }
        let operation_started = std::time::Instant::now();
        record_event(
            &shared,
            "operation_started",
            RoutineOutcome::Completed,
            Some(operation_code(&request.name)),
            Duration::ZERO,
        );
        let (cancel, native_cancel) = match shared.lock() {
            Ok(state) => (state.cancel.clone(), state.native_cancel.clone()),
            Err(_) => break,
        };
        if shared.lock().is_ok_and(|state| state.undo_clear_requested) {
            if let Some(session) = native.as_mut() {
                session.clear_undo();
            }
            if let Ok(mut state) = shared.lock() {
                state.undo_clear_requested = false;
            }
        }
        if request.name == "download_start" {
            backend_key = None;
            if let Some(mut old) = backend.take() {
                old.stop();
            }
            if let Some((_, mut old)) = chat_backend.take() {
                old.stop();
            }
            correction_idle = None;
            chat_idle = None;
            note_chat_ready(&shared, None);
            let result = download_from_catalog(&shared, &runtime, &request.args);
            record_event(
                &shared,
                "operation_finished",
                if result.is_ok() {
                    RoutineOutcome::Completed
                } else {
                    RoutineOutcome::Failed
                },
                Some("download"),
                operation_started.elapsed(),
            );
            set(&shared, |view| {
                view["busy"] = false.into();
                clear_active_operation_fields(view);
                view["status"] = match &result {
                    Ok(()) => {
                        "Download verified and selected. Load the model to check compatibility."
                            .into()
                    }
                    Err(error) => error.clone().into(),
                };
            });
            publish(&shared, None);
            continue;
        }
        if request.name == "chat_send" {
            chat_turn(
                &shared,
                &runtime,
                &mut backend,
                &mut backend_key,
                &mut chat_backend,
                &mut model_epoch,
            );
            // The turn either started a separate chat backend or used the shared process.
            // Both cases refresh the clock that owns that process.
            note_chat_ready(&shared, chat_backend.as_ref());
            if chat_is_separate(&shared) {
                if chat_backend
                    .as_ref()
                    .is_some_and(|(_, b)| b.state() == BackendState::Ready)
                {
                    arm_clock(&mut chat_idle, idle_policy(&shared, "chat"));
                }
            } else if backend
                .as_ref()
                .is_some_and(|b| b.state() == BackendState::Ready)
            {
                arm_clock(&mut correction_idle, idle_policy(&shared, "correction"));
            }
            let failed = shared.lock().is_ok_and(|state| {
                state
                    .host
                    .as_ref()
                    .is_some_and(|host| host.chat.error.is_some())
            });
            record_event(
                &shared,
                "operation_finished",
                if failed {
                    RoutineOutcome::Failed
                } else {
                    RoutineOutcome::Completed
                },
                Some("chat"),
                operation_started.elapsed(),
            );
            publish(&shared, backend.as_ref());
            continue;
        }
        let mut silent = request.args["mode"].as_str() == Some("silent");
        // A panel press captures text so that the owner can see its result on Review. Selecting
        // that surface here, before any loading or selection work, is what makes a refusal, a
        // retry or a capture against an unloaded model answer on Review instead of leaving the
        // settings page the owner last opened on screen when the window comes forward.
        if !silent {
            select_review_for_capture(&app, &shared, &request.name);
        }
        if capture_operation(&request.name) && native.is_none() && !cancel.is_cancelled() {
            // A new press can retry readiness, without replaying any previous input.
            native = start_native_session(&shared);
        }
        let mut silent_label = request.args["binding"]
            .as_str()
            .unwrap_or("the silent shortcut")
            .to_owned();
        if silent {
            let message = if request.name == "load_on_capture" {
                "Loading model…"
            } else {
                "Correcting…"
            };
            show_silent_status(&app, message, osd::OsdKind::Loading);
        }
        let mut model_load_attempted = false;
        let mut loaded_capture_prepared = false;
        let mut panel_capture_refusal_shown = false;
        let mut pass = |operation: &str| -> Result<(), String> {
            match operation {
                "clipboard_restore" => {
                    let decision = stet_v2_native::restore_clipboard_recovery()?;
                    set(&shared, |view| {
                        view["status"] = match decision {
                        stet_v2_native::RestoreDecision::Restore => "Prior clipboard restored.".into(),
                        stet_v2_native::RestoreDecision::SkipNewerCopy => "A newer clipboard was preserved; the prior snapshot was released.".into(),
                        stet_v2_native::RestoreDecision::DeferUnobserved => "Clipboard ownership could not be verified; the prior snapshot is still retained.".into(),
                    }
                    });
                }
                "clipboard_keep" => {
                    stet_v2_native::keep_current_clipboard();
                    set(&shared, |view| {
                        view["status"] =
                            "Current clipboard kept; prior recovery snapshot released.".into()
                    });
                }
                "choose_server" | "choose_model" => {
                    let server = operation == "choose_server";
                    // The dialog is unowned and this thread holds busy: if it ends up behind the
                    // editor every later trigger is refused as busy, which reads as a dead app.
                    // Bring the window forward first so the dialog has a visible parent surface.
                    if !silent {
                        show(&app);
                    }
                    set(&shared, |view| {
                        view["status"] =
                            "Choose a file in the open picker; close or cancel it to continue."
                                .into()
                    });
                    let mut dialog = rfd::FileDialog::new().set_title(if server {
                        #[cfg(windows)]
                        {
                            "Choose llama-server.exe"
                        }
                        #[cfg(not(windows))]
                        {
                            "Choose llama-server"
                        }
                    } else {
                        "Choose local GGUF model"
                    });
                    if server {
                        #[cfg(windows)]
                        {
                            dialog = dialog.add_filter("Server", &["exe"]);
                        }
                    } else {
                        dialog = dialog.add_filter("GGUF model", &["gguf"]);
                    }
                    let selected = if let Some(parent) = app.get_webview_window(MAIN_WINDOW) {
                        dialog.set_parent(&parent).pick_file()
                    } else {
                        dialog.pick_file()
                    };
                    if let Some(path) = selected {
                        backend_key = None;
                        correction_idle = None;
                        if let Some(mut old) = backend.take() {
                            old.stop();
                        }
                        if !chat_is_separate(&shared) {
                            note_chat_ready(&shared, None);
                        }
                        // The path leaves are dedicated-action leaves (contract §14 G3), so the
                        // picker writes them through their own setters, never settings_set.
                        if let Ok(mut state) = shared.lock()
                            && let Some(host) = state.host.as_mut()
                        {
                            if server {
                                host.settings.set_backend_path(&path)?;
                            } else {
                                host.settings.set_correction_path(&path)?;
                            }
                        }
                        set(&shared, |view| {
                            view["pathsRevision"] =
                                (view["pathsRevision"].as_u64().unwrap_or(0) + 1).into();
                        });
                        model_phase(
                            &shared,
                            "Unloaded",
                            "File selected. Load the model to check compatibility.",
                        );
                    } else {
                        set(&shared, |view| {
                            view["status"] = "File selection cancelled.".into()
                        });
                    }
                }
                "load" => {
                    let (server, model) = {
                        let state = shared.lock().map_err(|_| "Application state unavailable")?;
                        let host = state.host.as_ref().ok_or("Settings unavailable")?;
                        (
                            PathBuf::from(host.settings.backend_executable().unwrap_or_default()),
                            PathBuf::from(host.settings.correction_path().unwrap_or_default()),
                        )
                    };
                    if !server.is_file() || !model.is_file() {
                        return Err(
                            "Selected server or model is missing. Choose existing files.".into(),
                        );
                    }
                    let context = settings_context(&shared)?;
                    let hardware = settings_hardware(&shared, false)?;
                    let key = ChatBackendKey {
                        server: server.clone(),
                        model: model.clone(),
                        context,
                        request: hardware,
                    };
                    if let Some(existing) = backend.as_mut() {
                        if matches!(existing.state(), BackendState::Error(_))
                            && backend_matches(Some(existing), backend_key.as_ref(), &key)
                            && runtime.block_on(existing.recover_if_healthy())
                            && !existing.is_cpu_degraded()
                        {
                            let observation = existing.hardware_observation();
                            observe_backend_state(&shared, existing.state());
                            model_phase_with_observation(
                                &shared,
                                "Ready",
                                "Model ready.",
                                Some(&observation),
                            );
                            return Ok(());
                        }
                        if existing.state() == BackendState::Ready {
                            if !backend_matches(Some(existing), backend_key.as_ref(), &key)
                                && !existing.is_cpu_degraded()
                            {
                                return Err("The model is already loaded. Unload it before loading a different configuration.".into());
                            }
                            if !existing.is_cpu_degraded() {
                                return Ok(());
                            }
                        }
                    }
                    if !attempted
                        && job
                            .as_ref()
                            .is_some_and(|proof| proof.corrected().is_some())
                    {
                        return Err("Discard the current proof before changing the model".into());
                    }
                    model_load_attempted = true;
                    backend_key = None;
                    if let Some(mut old) = backend.take() {
                        old.stop();
                    }
                    model_epoch += 1;
                    model_phase(
                        &shared,
                        "Loading",
                        "Loading the selected local model… Cancel is available.",
                    );
                    let notify = match shared.lock() {
                        Ok(s) => s.capture_notify.clone(),
                        Err(_) => return Err("Application state unavailable".into()),
                    };
                    let mut preparation: Option<PreparedLoadCapture> = None;
                    let mut load_future = std::pin::pin!(OwnedBackend::start_cancelable_request(
                        BackendConfig {
                            executable: server,
                            model,
                            context,
                            loading_budget: Duration::from_secs(120),
                            request_budget: Duration::from_secs(120),
                        },
                        hardware,
                        cancel.clone(),
                    ));
                    let mut superseded_prepared = false;
                    let mut capture_task: Option<tokio::task::JoinHandle<LoadCaptureOutcome>> =
                        None;
                    let mut capture_debounce: Option<tokio::time::Instant> = None;
                    let mut capture_debounce_cap: Option<tokio::time::Instant> = None;
                    let load_res = runtime.block_on(async {
                        loop {
                            if capture_task.is_none()
                                && shared.lock().is_ok_and(|s| s.pending_capture.is_some())
                            {
                                let now = tokio::time::Instant::now();
                                let cap = *capture_debounce_cap
                                    .get_or_insert(now + Duration::from_millis(400));
                                let deadline = *capture_debounce
                                    .get_or_insert((now + Duration::from_millis(150)).min(cap));
                                if now >= deadline {
                                    capture_debounce = None;
                                    capture_debounce_cap = None;
                                    if let Some(req) = shared
                                        .lock()
                                        .ok()
                                        .and_then(|mut s| s.pending_capture.take())
                                    {
                                        // The latest press owns the preparation, even if it refuses.
                                        if preparation.take().is_some() {
                                            superseded_prepared = true;
                                        }
                                        panel_capture_refusal_shown = false;
                                        let prep_silent =
                                            req.args["mode"].as_str() == Some("silent");
                                        let binding = req.args["binding"]
                                            .as_str()
                                            .unwrap_or("the silent shortcut")
                                            .to_owned();
                                        if !prep_silent {
                                            set(&shared, |view| {
                                                view["windowDismissed"] = false.into();
                                                view["lastFailure"] = Value::Null;
                                            });
                                            select_review_for_capture(&app, &shared, &req.name);
                                        }
                                        next_job += 1;
                                        let capture_job = next_job;
                                        let task_native = native.take();
                                        let task_shared = Arc::clone(&shared);
                                        let task_cancel = cancel.clone();
                                        capture_task = Some(tokio::task::spawn_blocking(move || {
                                            run_load_capture_blocking(
                                                task_native,
                                                task_shared,
                                                task_cancel,
                                                req,
                                                capture_job,
                                                prep_silent,
                                                binding,
                                            )
                                        }));
                                    }
                                }
                            } else {
                                capture_debounce = None;
                                capture_debounce_cap = None;
                            }
                            let delay_future = async {
                                match capture_debounce {
                                    Some(deadline) => tokio::time::sleep_until(deadline).await,
                                    None => std::future::pending::<()>().await,
                                }
                            };
                            tokio::select! {
                                res = &mut load_future => {
                                    if let Some(task) = capture_task.take() {
                                        match task.await {
                                            Ok(outcome) => {
                                                native = outcome.native;
                                                let superseded = shared
                                                    .lock()
                                                    .is_ok_and(|s| s.pending_capture.is_some());
                                                match outcome.result {
                                                    Ok(prepared) => {
                                                        if res.is_err() || !superseded {
                                                            preparation = Some(prepared);
                                                            superseded_prepared = false;
                                                        } else {
                                                            superseded_prepared = true;
                                                        }
                                                    }
                                                    Err(error)
                                                        if res.is_ok()
                                                            && !superseded
                                                            && !cancel.is_cancelled() =>
                                                    {
                                                        panel_capture_refusal_shown = !outcome.silent;
                                                        show_load_capture_refusal(
                                                            &app,
                                                            &shared,
                                                            &error,
                                                            outcome.silent,
                                                            &outcome.binding,
                                                        );
                                                    }
                                                    Err(_) => {}
                                                }
                                            }
                                            Err(_) if res.is_ok() && !cancel.is_cancelled() => {
                                                let error = "Capture failed unexpectedly. Press the shortcut again to retry.";
                                                panel_capture_refusal_shown = true;
                                                show_load_capture_refusal(
                                                    &app,
                                                    &shared,
                                                    error,
                                                    false,
                                                    "the silent shortcut",
                                                );
                                            }
                                            Err(_) => {}
                                        }
                                    }
                                    return res;
                                }
                                joined = async {
                                    capture_task
                                        .as_mut()
                                        .expect("capture_task guarded by is_some")
                                        .await
                                }, if capture_task.is_some() => {
                                    capture_task = None;
                                    match joined {
                                        Ok(outcome) => {
                                            native = outcome.native;
                                            let superseded = shared
                                                .lock()
                                                .is_ok_and(|s| s.pending_capture.is_some());
                                            if !superseded {
                                                match outcome.result {
                                                    Ok(prepared) => {
                                                        if outcome.silent {
                                                            show_silent_status(
                                                                &app,
                                                                "Loading model…",
                                                                osd::OsdKind::Loading,
                                                            );
                                                        }
                                                        preparation = Some(prepared);
                                                        superseded_prepared = false;
                                                    }
                                                    Err(error) if !cancel.is_cancelled() => {
                                                        panel_capture_refusal_shown = !outcome.silent;
                                                        show_load_capture_refusal(
                                                            &app,
                                                            &shared,
                                                            &error,
                                                            outcome.silent,
                                                            &outcome.binding,
                                                        );
                                                    }
                                                    Err(_) => {}
                                                }
                                            } else if outcome.result.is_ok() {
                                                superseded_prepared = true;
                                            }
                                        }
                                        Err(_) if !cancel.is_cancelled() => {
                                            let error = "Capture failed unexpectedly. Press the shortcut again to retry.";
                                            panel_capture_refusal_shown = true;
                                            show_load_capture_refusal(
                                                &app,
                                                &shared,
                                                error,
                                                false,
                                                "the silent shortcut",
                                            );
                                        }
                                        Err(_) => {}
                                    }
                                }
                                _ = delay_future, if capture_task.is_none() && capture_debounce.is_some() => {}
                                _ = notify.notified(), if capture_task.is_none() => {
                                    if shared.lock().is_ok_and(|s| s.pending_capture.is_some()) {
                                        let now = tokio::time::Instant::now();
                                        let cap = *capture_debounce_cap
                                            .get_or_insert(now + Duration::from_millis(400));
                                        capture_debounce = Some(
                                            (now + Duration::from_millis(150)).min(cap),
                                        );
                                    }
                                }
                            }
                        }
                    });
                    if let Some(ref prep) = preparation {
                        loaded_capture_prepared = true;
                        silent = prep.silent;
                        silent_label = prep.binding.clone();
                    }
                    let loaded = match load_res {
                        Ok(loaded) => loaded,
                        Err(error) => {
                            if preparation.is_some() || superseded_prepared {
                                discard_review(
                                    &shared,
                                    &mut native,
                                    &mut job,
                                    &mut captured,
                                    &mut review,
                                    &mut attempted,
                                    &mut last_history,
                                );
                            }
                            record_event(
                                &shared,
                                "model_load_failed",
                                RoutineOutcome::Failed,
                                Some(engine_code(&error)),
                                operation_started.elapsed(),
                            );
                            note_hardware_error(&shared, &error);
                            return Err(format!("Model load failed: {}", engine_reason(&error)));
                        }
                    };
                    if preparation.is_none() && superseded_prepared {
                        discard_review(
                            &shared,
                            &mut native,
                            &mut job,
                            &mut captured,
                            &mut review,
                            &mut attempted,
                            &mut last_history,
                        );
                    }
                    let observation = loaded.hardware_observation();
                    let cpu_degraded = loaded.is_cpu_degraded();
                    backend = Some(loaded);
                    backend_key = Some(key);
                    model_load_attempted = false;
                    model_phase_with_observation(
                        &shared,
                        "Ready",
                        match (cpu_degraded, job.is_some()) {
                            (true, true) => {
                                "Model ready on CPU instead of your GPU. Rerun the selection or reload to retry GPU acceleration."
                            }
                            (true, false) => {
                                "Model ready on CPU instead of your GPU. Load again to retry GPU acceleration."
                            }
                            (false, true) => {
                                "Model ready. Rerun to correct the retained selection."
                            }
                            (false, false) => {
                                "Model ready. Select text in your editor and press your review shortcut."
                            }
                        },
                        Some(&observation),
                    );
                    publish(&shared, backend.as_ref());
                    if panel_capture_refusal_shown {
                        set(&shared, restore_panel_capture_refusal_status);
                    }
                    if let Some(prep) = preparation {
                        supersede_review_after_capture(
                            &shared,
                            &mut native,
                            &mut attempted,
                            &mut last_history,
                        );
                        let original = prep.target.original().to_owned();
                        let capture_info = prep.capture_info;
                        let prep_job = prep.job_id;
                        let task_id = prep.task_id;
                        let strength_id = prep.strength_id;
                        let template_id = prep.template_id;
                        let prep_silent = prep.silent;
                        job = Some(CorrectionJob::with_options(
                            Identity {
                                job: prep_job,
                                model: model_epoch,
                                config: model_epoch,
                            },
                            prep.document,
                            prep.options,
                        ));
                        captured = Some(prep.target);
                        review = None;
                        attempted = false;
                        set(&shared, |view| {
                            apply_prepared_load_capture_view(
                                view,
                                prep_job,
                                &original,
                                capture_info,
                                &task_id,
                                &strength_id,
                                template_id.as_deref(),
                            );
                        });
                        // Review was selected when this press was accepted; a panel press now
                        // brings the window forward to show the captured text.
                        if !prep_silent {
                            show(&app);
                        }
                        correct(
                            &runtime,
                            &app,
                            &shared,
                            backend.as_mut().ok_or("Model unavailable")?,
                            job.as_mut().ok_or("Capture unavailable")?,
                            &mut review,
                            host_sampling(&shared, "writing"),
                            cancel.clone(),
                        )?;
                        remember_history(&shared, &job, &task_id, prep_job, &mut last_history);
                    }
                }
                "load_on_capture" => {
                    if capture_origin_is_own_window(&request.args) {
                        return Err(explain_capture_failure(
                            &shared,
                            "refused(own_window)".into(),
                        ));
                    }
                    let (server, model, selection) = {
                        let state = shared.lock().map_err(|_| "Application state unavailable")?;
                        let host = state.host.as_ref().ok_or("Settings unavailable")?;
                        (
                            PathBuf::from(host.settings.backend_executable().unwrap_or_default()),
                            PathBuf::from(host.settings.correction_path().unwrap_or_default()),
                            host.run_selection(request.args["taskId"].as_str())?,
                        )
                    };
                    if !server.is_file() || !model.is_file() {
                        model_load_attempted = true;
                        notify_setup_required(&app, &shared);
                        panel_capture_refusal_shown = true;
                        return Err(
                            "Selected server or model is missing. Choose existing files.".into(),
                        );
                    }
                    // Freeze the selection before loading or showing a window. Keep capture
                    // failure separate: the shortcut must still make the model ready.
                    next_job += 1;
                    let preparation = native
                        .as_mut()
                        .ok_or_else(|| {
                            "Native helper unavailable. Build the complete workspace before launching."
                                .to_owned()
                        })
                        .and_then(|session| {
                            capture_and_protect(session, &shared, next_job, &request.args, &selection, &cancel)
                        });
                    if cancel.is_cancelled() {
                        return Err("Capture cancelled; no replacement attempted".into());
                    }
                    let had_capture = preparation.is_ok();
                    let capture_error = preparation.as_ref().err().cloned();
                    let previous_review = if let Ok((ref target, _, _)) = preparation {
                        let snapshot = shared
                            .lock()
                            .ok()
                            .map(|state| ReviewViewSnapshot::capture(&state.view));
                        let captured_original = target.original().to_owned();
                        let provenance = target.provenance_summary();
                        set(&shared, |view| {
                            apply_prepared_load_capture_view(
                                view,
                                next_job,
                                &captured_original,
                                provenance,
                                &selection.task_id,
                                &selection.strength_id,
                                selection.template_id.as_deref(),
                            );
                            view["status"] = "Selection captured. Loading the selected local model\u{2026} Cancel is available.".into();
                        });
                        snapshot
                    } else {
                        None
                    };
                    // The selection is already frozen, so a panel press can now bring Review
                    // forward and show the real load progress. Waiting until the model finished
                    // left the owner staring at an OSD-only "model loading" with no window for the
                    // whole load. Silent mode must keep the editor focused.
                    if !silent && had_capture {
                        show(&app);
                    }
                    let context = settings_context(&shared)?;
                    let hardware = settings_hardware(&shared, false)?;
                    let key = ChatBackendKey {
                        server: server.clone(),
                        model: model.clone(),
                        context,
                        request: hardware,
                    };
                    let load_result = load_for_capture(preparation, || {
                        if backend_matches(backend.as_ref(), backend_key.as_ref(), &key)
                            && backend.as_mut().is_some_and(|existing| {
                                runtime.block_on(existing.recover_if_healthy())
                                    && !existing.is_cpu_degraded()
                            })
                        {
                            let observation =
                                backend.as_ref().map(OwnedBackend::hardware_observation);
                            observe_backend_state(&shared, BackendState::Ready);
                            model_phase_with_observation(
                                &shared,
                                "Ready",
                                "Model ready.",
                                observation.as_ref(),
                            );
                            publish(&shared, backend.as_ref());
                            return Ok(());
                        }
                        model_load_attempted = true;
                        backend_key = None;
                        if let Some(mut old) = backend.take() {
                            old.stop();
                        }
                        model_epoch += 1;
                        model_phase(
                            &shared,
                            "Loading",
                            if had_capture {
                                "Selection captured. Loading the selected local model… Cancel is available."
                            } else {
                                "Loading the selected local model… Cancel is available."
                            },
                        );
                        if let Some(error) = capture_error.as_deref()
                            && !silent
                        {
                            panel_capture_refusal_shown = true;
                            show_load_capture_refusal(&app, &shared, error, false, &silent_label);
                        }
                        let loaded = runtime
                            .block_on(OwnedBackend::start_cancelable_request(
                                BackendConfig {
                                    executable: server,
                                    model,
                                    context,
                                    loading_budget: Duration::from_secs(120),
                                    request_budget: Duration::from_secs(120),
                                },
                                hardware,
                                cancel.clone(),
                            ))
                            .map_err(|error| {
                                record_event(
                                    &shared,
                                    "model_load_failed",
                                    RoutineOutcome::Failed,
                                    Some(engine_code(&error)),
                                    operation_started.elapsed(),
                                );
                                note_hardware_error(&shared, &error);
                                format!("Model load failed: {}", engine_reason(&error))
                            })?;
                        let observation = loaded.hardware_observation();
                        let cpu_degraded = loaded.is_cpu_degraded();
                        backend = Some(loaded);
                        backend_key = Some(key);
                        model_phase_with_observation(
                            &shared,
                            "Ready",
                            if cpu_degraded {
                                "Model ready on CPU instead of your GPU. Load again to retry GPU acceleration."
                            } else {
                                "Model ready."
                            },
                            Some(&observation),
                        );
                        publish(&shared, backend.as_ref());
                        Ok(())
                    });
                    let (target, document, options) = match load_result {
                        Ok(prepared) => prepared,
                        Err(error) => {
                            if let Some(snapshot) = previous_review {
                                set(&shared, |view| snapshot.restore(view));
                            }
                            return Err(error);
                        }
                    };
                    supersede_review_after_capture(
                        &shared,
                        &mut native,
                        &mut attempted,
                        &mut last_history,
                    );
                    job = Some(CorrectionJob::with_options(
                        Identity {
                            job: next_job,
                            model: model_epoch,
                            config: model_epoch,
                        },
                        document,
                        options,
                    ));
                    captured = Some(target);
                    review = None;
                    attempted = false;
                    set(&shared, reset_capture_delivery_view);
                    if !silent {
                        show(&app);
                    }
                    correct(
                        &runtime,
                        &app,
                        &shared,
                        backend.as_mut().ok_or("Model unavailable")?,
                        job.as_mut().ok_or("Capture unavailable")?,
                        &mut review,
                        host_sampling(&shared, "writing"),
                        cancel.clone(),
                    )?;
                    remember_history(
                        &shared,
                        &job,
                        &selection.task_id,
                        next_job,
                        &mut last_history,
                    );
                }
                "model_unload" => {
                    backend_key = None;
                    if let Some(mut old) = backend.take() {
                        old.stop();
                    }
                    if let Some((_, mut old)) = chat_backend.take() {
                        old.stop();
                    }
                    correction_idle = None;
                    chat_idle = None;
                    note_chat_ready(&shared, None);
                    model_phase(
                        &shared,
                        "Unloaded",
                        "Model unloaded. Loading is available again.",
                    );
                }
                "model_restart" => {
                    if !attempted
                        && job
                            .as_ref()
                            .is_some_and(|proof| proof.corrected().is_some())
                    {
                        return Err("Discard the current proof before changing the model".into());
                    }
                    let (server, model) = {
                        let state = shared.lock().map_err(|_| "Application state unavailable")?;
                        let host = state.host.as_ref().ok_or("Settings unavailable")?;
                        (
                            PathBuf::from(host.settings.backend_executable().unwrap_or_default()),
                            PathBuf::from(host.settings.correction_path().unwrap_or_default()),
                        )
                    };
                    if !server.is_file() || !model.is_file() {
                        return Err("Choose a server and model before restarting.".into());
                    }
                    backend_key = None;
                    if let Some(mut old) = backend.take() {
                        old.stop();
                    }
                    if let Some((_, mut old)) = chat_backend.take() {
                        old.stop();
                    }
                    correction_idle = None;
                    chat_idle = None;
                    note_chat_ready(&shared, None);
                    model_epoch += 1;
                    model_phase(
                        &shared,
                        "Loading",
                        "Restarting the local model… Cancel is available.",
                    );
                    let context = settings_context(&shared)?;
                    let hardware = settings_hardware(&shared, false)?;
                    let key = ChatBackendKey {
                        server: server.clone(),
                        model: model.clone(),
                        context,
                        request: hardware,
                    };
                    backend = Some(
                        runtime
                            .block_on(OwnedBackend::start_cancelable_request(
                                BackendConfig {
                                    executable: server,
                                    model,
                                    context,
                                    loading_budget: Duration::from_secs(120),
                                    request_budget: Duration::from_secs(120),
                                },
                                hardware,
                                cancel.clone(),
                            ))
                            .map_err(|error| {
                                record_event(
                                    &shared,
                                    "model_load_failed",
                                    RoutineOutcome::Failed,
                                    Some(engine_code(&error)),
                                    operation_started.elapsed(),
                                );
                                note_hardware_error(&shared, &error);
                                format!("Model restart failed: {}", engine_reason(&error))
                            })?,
                    );
                    backend_key = Some(key);
                    let observation = backend.as_ref().map(OwnedBackend::hardware_observation);
                    let cpu_degraded = backend.as_ref().is_some_and(OwnedBackend::is_cpu_degraded);
                    model_phase_with_observation(
                        &shared,
                        "Ready",
                        match (cpu_degraded, job.is_some()) {
                            (true, true) => {
                                "Model ready on CPU instead of your GPU. Rerun the selection or reload to retry GPU acceleration."
                            }
                            (true, false) => {
                                "Model ready on CPU instead of your GPU. Load again to retry GPU acceleration."
                            }
                            (false, true) => {
                                "Model ready. Rerun to correct the retained selection."
                            }
                            (false, false) => {
                                "Model ready. Select text and press your review shortcut."
                            }
                        },
                        observation.as_ref(),
                    );
                    publish(&shared, backend.as_ref());
                }
                "capture" => {
                    if backend
                        .as_ref()
                        .is_none_or(|backend| backend.state() != BackendState::Ready)
                    {
                        let missing = shared
                            .lock()
                            .is_ok_and(|state| state.view["availability"] == "Missing");
                        if missing {
                            notify_setup_required(&app, &shared);
                            panel_capture_refusal_shown = true;
                            return Err(
                                "Local server or model is missing. Set up Stet to start correcting text."
                                    .into(),
                            );
                        }
                        return Err("Load a compatible local model before capturing text".into());
                    }
                    let selection = {
                        let state = shared.lock().map_err(|_| "Application state unavailable")?;
                        let host = state.host.as_ref().ok_or("Settings unavailable")?;
                        host.run_selection(request.args["taskId"].as_str())?
                    };
                    let session = native.as_mut().ok_or(
                        "Native helper unavailable. Build the complete workspace before launching.",
                    )?;
                    next_job += 1;
                    let target =
                        capture_target_with_log(session, &shared, next_job, &request.args)?;
                    if cancel.is_cancelled() {
                        return Err("Capture cancelled; no replacement attempted".into());
                    }
                    let document =
                        protect_capture_selection(&shared, target.original(), &selection.terms)?;
                    let options = selection.options()?;
                    let provenance = target.provenance_summary();
                    let captured_original = target.original().to_owned();
                    supersede_review_after_capture(
                        &shared,
                        &mut native,
                        &mut attempted,
                        &mut last_history,
                    );
                    job = Some(CorrectionJob::with_options(
                        Identity {
                            job: next_job,
                            model: model_epoch,
                            config: model_epoch,
                        },
                        document,
                        options,
                    ));
                    captured = Some(target);
                    review = None;
                    attempted = false;
                    set(&shared, |view| {
                        view["job"] = next_job.into();
                        view["original"] = captured_original.into();
                        view["corrected"] = Value::Null;
                        view["segments"] = json!([]);
                        view["rejected"] = Value::Null;
                        view["eligible"] = false.into();
                        view["captureInfo"] = provenance;
                        view["capturedTask"] = json!(selection.task_id);
                        view["capturedStrength"] = json!(selection.strength_id);
                        view["capturedTemplate"] = json!(selection.template_id);
                        view["revision"] = (view["revision"].as_u64().unwrap_or(0) + 1).into();
                        reset_capture_delivery_view(view);
                    });
                    // Review was selected when this press was accepted; the panel flow now
                    // brings the window forward before correcting. Silent mode must leave the
                    // editor focused; its notice appears after the copy.
                    if !silent {
                        show(&app);
                    }
                    correct(
                        &runtime,
                        &app,
                        &shared,
                        backend.as_mut().ok_or("Model unavailable")?,
                        job.as_mut().ok_or("Capture unavailable")?,
                        &mut review,
                        host_sampling(&shared, "writing"),
                        cancel.clone(),
                    )?;
                    remember_history(
                        &shared,
                        &job,
                        &selection.task_id,
                        next_job,
                        &mut last_history,
                    );
                }
                "rerun" | "correct_each_line" => {
                    if attempted {
                        return Err("Replacement already attempted. Capture a fresh selection for another operation.".into());
                    }
                    let selection = {
                        let state = shared.lock().map_err(|_| "Application state unavailable")?;
                        let host = state.host.as_ref().ok_or("Settings unavailable")?;
                        host.rerun_selection(&state.view, &request.args)?
                    };
                    if backend
                        .as_ref()
                        .is_none_or(|backend| backend.state() != BackendState::Ready)
                    {
                        return Err(if review.is_some() {
                            "Copy the original if needed, then discard this review and load the model before capturing again."
                        } else {
                            "Load the model in Settings, then rerun the retained selection."
                        }.into());
                    }
                    next_job += 1;
                    job =
                        Some(selection.prepare_rerun(
                            job.as_ref().ok_or("No captured selection")?,
                            next_job,
                        )?);
                    review = None;
                    attempted = false;
                    set(&shared, |view| {
                        view["job"] = next_job.into();
                        view["corrected"] = Value::Null;
                        view["segments"] = json!([]);
                        view["rejected"] = Value::Null;
                        view["eligible"] = false.into();
                        view["delivery"] = Value::Null;
                        view["retryArmed"] = false.into();
                        view["undoAvailable"] = false.into();
                        view["undoCopyOriginal"] = false.into();
                        view["stream"] = "".into();
                        view["capturedTask"] = json!(selection.task_id);
                        view["capturedStrength"] = json!(selection.strength_id);
                        view["capturedTemplate"] = json!(selection.template_id);
                        view["taskChanged"] = false.into();
                        view["rerunSelection"] = Value::Null;
                        view["revision"] = (view["revision"].as_u64().unwrap_or(0) + 1).into();
                    });
                    correct(
                        &runtime,
                        &app,
                        &shared,
                        backend
                            .as_mut()
                            .ok_or("Reload the model before rerunning")?,
                        job.as_mut().ok_or("No captured selection")?,
                        &mut review,
                        host_sampling(&shared, "writing"),
                        cancel.clone(),
                    )?;
                    remember_history(
                        &shared,
                        &job,
                        &selection.task_id,
                        next_job,
                        &mut last_history,
                    );
                }
                "edit" | "save_edit" | "keep_all" => {
                    let proof = job.as_mut().ok_or("No completed correction")?;
                    if request.job != proof.identity().job
                        || !shared
                            .lock()
                            .is_ok_and(|state| request.args["revision"] == state.view["revision"])
                    {
                        return Err(
                            "The proof changed. Review the current result before acting.".into(),
                        );
                    }
                    let id = if operation == "keep_all" || request.args["whole"] == true {
                        None
                    } else {
                        Some(request.args["id"].as_u64().ok_or("Missing change")? as usize)
                    };
                    let replacement = if operation == "keep_all" || request.args["restore"] == true
                    {
                        None
                    } else {
                        Some(
                            request.args["text"]
                                .as_str()
                                .ok_or("Missing replacement")?
                                .to_owned(),
                        )
                    };
                    revise_review(
                        proof,
                        review.as_mut().ok_or("No complete review")?,
                        id,
                        replacement,
                    )?;
                    proof_view(&shared, proof, &review, !attempted);
                    if !attempted
                        && let Some(id) = &last_history
                        && let Some(corrected) = proof.corrected()
                        && let Ok(mut state) = shared.lock()
                        && let Some(host) = state.host.as_mut()
                    {
                        host.history.revise(id, corrected);
                    }
                    set(&shared, |view| {
                        view["status"] = if attempted { "Recovery text updated. Copy it, or reselect the original and Retry replacement for fresh target validation." } else { "Review updated. Protected text remains exact." }.into()
                    });
                }
                "replace" => {
                    if attempted {
                        return Err("Replacement already attempted".into());
                    }
                    let proof = job.as_mut().ok_or("No completed correction")?;
                    let identity = proof.identity();
                    let text = proof
                        .replacement_text(identity)
                        .map_err(|error| {
                            format!(
                                "This correction cannot be replaced ({}). Copy the original if you need it, then capture again.",
                                admission_phrase(&error)
                            )
                        })?;
                    let session = native.as_mut().ok_or("Native helper unavailable")?;
                    let target = captured.as_mut().ok_or("No native target authority")?;
                    let delivery = session.replace(target, identity.job, text, &native_cancel);
                    // Only a delivery whose native layer says replacement authority was spent
                    // consumes the one-shot proof; untouched/pre-paste refusals leave it live.
                    attempted = delivery.proof_consumed;
                    if attempted {
                        proof
                            .take_replacement(identity)
                            .map_err(|error| admission_phrase(&error).to_owned())?;
                    }
                    let checks = session.replacement_check();
                    let events = shared
                        .lock()
                        .ok()
                        .and_then(|state| state.host.as_ref().map(|host| host.events.clone()));
                    if let Some(events) = events
                        && let Err(error) = events.record_delivery(&delivery.outcome, &checks)
                    {
                        set(&shared, |view| view["routineLogError"] = error.into());
                    }
                    set(&shared, |view| {
                        let mut verdict = delivery_view(&delivery);
                        verdict["checks"] = checks;
                        view["delivery"] = verdict;
                        view["undoAvailable"] = delivery.undo_available.into();
                        view["undoCopyOriginal"] = delivery.undo_copy_original.into();
                        view["status"] =
                            binding_instruction(view, delivery_reason(&delivery.outcome)).into();
                    });
                    set(&shared, |view| {
                        view["undoExpiresAt"] = session
                            .undo_expires_at_ms()
                            .map(Value::from)
                            .unwrap_or(Value::Null)
                    });
                    // A helper-protocol refusal means the native session is
                    // desynced: drop it so the next capture starts a fresh
                    // helper instead of retrying every replace against the
                    // same dead session.
                    if delivery.outcome.starts_with("refused(helper_protocol)") {
                        native = None;
                    }
                    proof_view(&shared, proof, &review, !attempted);
                    transition_history(&shared, &last_history, &delivery.outcome);
                }
                "undo" => {
                    if !attempted {
                        return Err("No attempted replacement to undo".into());
                    }
                    let proof = job.as_mut().ok_or("No completed correction")?;
                    let session = native.as_mut().ok_or("Native helper unavailable")?;
                    let target = captured.as_mut().ok_or("No native target authority")?;
                    let delivery = session.undo(target, &native_cancel);
                    set(&shared, |view| {
                        view["delivery"] = delivery_view(&delivery);
                        view["undoAvailable"] = delivery.undo_available.into();
                        view["undoCopyOriginal"] = delivery.undo_copy_original.into();
                        view["status"] = undo_reason(&delivery.outcome).into();
                    });
                    if delivery.outcome.starts_with("refused(helper_protocol)") {
                        native = None;
                    }
                    proof_view(&shared, proof, &review, false);
                    if delivery_settled(&delivery.outcome)
                        && let Some(id) = &last_history
                        && let Ok(mut state) = shared.lock()
                        && let Some(host) = state.host.as_mut()
                    {
                        host.history.mark_undone(id);
                    }
                }
                "retry" => {
                    if !attempted || job.as_ref().is_none_or(|job| job.corrected().is_none()) {
                        return Err("No attempted replacement to retry".into());
                    }
                    set(&shared, |view| {
                        view["retryArmed"] = true.into();
                        view["retryArmedAtMs"] = now_unix_ms().into();
                        view["status"] = binding_instruction(view, "Reselect the saved original in your editor and press F9 within 60 seconds. Stet will compare it before enabling a new replacement.").into();
                    });
                }
                "retry_capture" => {
                    if !attempted {
                        return Err("No attempted replacement to retry".into());
                    }
                    let proof = job.as_mut().ok_or("No saved review")?;
                    let session = native.as_mut().ok_or("Native helper unavailable")?;
                    next_job += 1;
                    let target =
                        capture_target_with_log(session, &shared, next_job, &request.args)?;
                    if cancel.is_cancelled() {
                        return Err("Capture cancelled; no replacement attempted".into());
                    }
                    if target.original() != proof.original() {
                        record_routine_event(&shared, |events| {
                            events.record_retry_mismatch(
                                next_job,
                                proof.original().chars().count() as u64,
                                target.original().chars().count() as u64,
                                target.capture_method().code(),
                                target.selection_proven(),
                            )
                        });
                        // The owner selected different text while retry was armed:
                        // automatically reset the window and run it as a fresh capture
                        // instead of refusing and making them press the shortcut again.
                        if backend
                            .as_ref()
                            .is_none_or(|backend| backend.state() != BackendState::Ready)
                        {
                            return Err(
                                "Load a compatible local model before capturing text".into()
                            );
                        }
                        let selection = {
                            let state =
                                shared.lock().map_err(|_| "Application state unavailable")?;
                            let host = state.host.as_ref().ok_or("Settings unavailable")?;
                            host.run_selection(request.args["taskId"].as_str())?
                        };
                        let document = protect_capture_selection(
                            &shared,
                            target.original(),
                            &selection.terms,
                        )?;
                        let options = selection.options()?;
                        let provenance = target.provenance_summary();
                        let captured_original = target.original().to_owned();
                        supersede_review_after_capture(
                            &shared,
                            &mut native,
                            &mut attempted,
                            &mut last_history,
                        );
                        job = Some(CorrectionJob::with_options(
                            Identity {
                                job: next_job,
                                model: model_epoch,
                                config: model_epoch,
                            },
                            document,
                            options,
                        ));
                        captured = Some(target);
                        review = None;
                        attempted = false;
                        set(&shared, |view| {
                            view["job"] = next_job.into();
                            view["original"] = captured_original.into();
                            view["corrected"] = Value::Null;
                            view["segments"] = json!([]);
                            view["rejected"] = Value::Null;
                            view["eligible"] = false.into();
                            view["captureInfo"] = provenance;
                            view["capturedTask"] = json!(selection.task_id);
                            view["capturedStrength"] = json!(selection.strength_id);
                            view["capturedTemplate"] = json!(selection.template_id);
                            view["revision"] = (view["revision"].as_u64().unwrap_or(0) + 1).into();
                            reset_capture_delivery_view(view);
                        });
                        if !silent {
                            show(&app);
                        }
                        correct(
                            &runtime,
                            &app,
                            &shared,
                            backend.as_mut().ok_or("Model unavailable")?,
                            job.as_mut().ok_or("Capture unavailable")?,
                            &mut review,
                            host_sampling(&shared, "writing"),
                            cancel.clone(),
                        )?;
                        remember_history(
                            &shared,
                            &job,
                            &selection.task_id,
                            next_job,
                            &mut last_history,
                        );
                    } else {
                        let identity = Identity {
                            job: next_job,
                            ..proof.identity()
                        };
                        proof
                            .rebind_retry(identity)
                            .map_err(|error| {
                                format!(
                                    "This review cannot be retried ({}). Copy the original, then capture the selection again.",
                                    admission_phrase(&error)
                                )
                            })?;
                        let provenance = target.provenance_summary();
                        captured = Some(target);
                        attempted = false;
                        proof_view(&shared, proof, &review, true);
                        set(&shared, |view| {
                            view["captureInfo"] = provenance;
                            view["retryArmed"] = false.into();
                            view["retryArmedAtMs"] = Value::Null;
                            view["delivery"] = Value::Null;
                            view["status"] = "Original selection matched. Review the saved correction and choose Replace selection.".into();
                        });
                        if !silent {
                            show(&app);
                        }
                        let task_id = shared
                            .lock()
                            .ok()
                            .and_then(|state| {
                                state.view["capturedTask"].as_str().map(str::to_owned)
                            })
                            .unwrap_or_else(|| "full".into());
                        remember_history(&shared, &job, &task_id, next_job, &mut last_history);
                    }
                }
                "discard" => {
                    discard_review(
                        &shared,
                        &mut native,
                        &mut job,
                        &mut captured,
                        &mut review,
                        &mut attempted,
                        &mut last_history,
                    );
                    set(&shared, |view| {
                        let status = binding_instruction(
                            view,
                            "Review discarded. Select a fresh target and press F9.",
                        );
                        view["status"] = status.into();
                    });
                }
                "cancel" => {
                    set(&shared, |view| {
                        view["status"] = "Cancellation settled. Nothing is in flight.".into();
                    });
                }
                _ => return Err("Unknown operation".into()),
            }
            Ok(())
        };
        let mut operation = request.name.clone();
        let result = pass(&operation);
        if operation == "load_on_capture" && !model_load_attempted {
            operation = "capture".to_owned();
        } else if operation == "load" && loaded_capture_prepared {
            operation = "load_on_capture".to_owned();
        }
        let success = result.is_ok();
        record_event(
            &shared,
            "operation_finished",
            if success {
                RoutineOutcome::Completed
            } else {
                RoutineOutcome::Failed
            },
            Some(operation_code(&operation)),
            operation_started.elapsed(),
        );
        if let Err(error) = &result {
            let model_operation = matches!(
                operation.as_str(),
                "load" | "load_on_capture" | "model_restart"
            );
            // Freeze settlement before publishing the phase: a late Cancel must not erase
            // an engine error that has already been reported as terminal.
            let cancelled = cancel.is_cancelled();
            let cancelled_model_load = model_operation && cancelled;
            if model_operation
                && !(matches!(operation.as_str(), "load" | "load_on_capture")
                    && backend
                        .as_ref()
                        .is_some_and(|b| b.state() == BackendState::Ready))
            {
                if cancelled_model_load {
                    model_phase(
                        &shared,
                        "Unloaded",
                        "Model loading cancelled. Load the model to try again.",
                    );
                } else {
                    model_phase(&shared, "Error", error);
                }
            }
            let error = if silent {
                silent_reason(error.clone(), &silent_label)
            } else {
                error.clone()
            };
            let preserved_eligible = job
                .as_ref()
                .is_some_and(|proof| proof.corrected().is_some())
                && !attempted;
            if let Some(proof) = &job {
                proof_view(&shared, proof, &review, preserved_eligible);
            }
            // A refused panel capture keeps the editor focused by design, so the reason has to
            // reach the owner some other way; otherwise the press looks like it did nothing.
            // The card gets the first sentence only: the full reason appears on the review
            // surface, and a paragraph of diagnostics is unreadable there.
            if !silent
                && !cancelled
                && !panel_capture_refusal_shown
                && matches!(operation.as_str(), "capture" | "retry_capture")
            {
                show_silent_status(&app, panel_failure_notice(&error), osd::OsdKind::Warning);
            }
            settle_failure(&shared, &operation, error, cancelled);
            restore_preserved_proof_eligibility(&shared, preserved_eligible);
        }
        let complete = job.as_ref().is_some_and(|job| job.corrected().is_some());
        let pending_transition = if let Ok(mut state) = shared.lock() {
            let pending = state.pending_rerun.is_some() || state.pending_capture.is_some();
            if success {
                settle_success(
                    &mut state.view,
                    complete,
                    attempted,
                    panel_capture_refusal_shown,
                );
                if pending {
                    state.view["busy"] = true.into();
                }
            } else if pending {
                state.view["rejected"] = Value::Null;
                state.view["cancelled"] = false.into();
                state.view["busy"] = true.into();
            } else {
                state.view["busy"] = false.into();
            }
            if !pending {
                state.view["operationPhase"] = Value::Null;
                state.view["operationStartedAt"] = Value::Null;
            }
            pending
        } else {
            false
        };
        carried_pending_busy = pending_transition;
        // Anything that used or replaced the correction model restarts its idle period. A
        // settings change or an unrelated surface action does not, so browsing does not keep a
        // model alive past the owner's chosen period.
        if correction_use_restarts_idle(&operation) {
            arm_clock(&mut correction_idle, idle_policy(&shared, "correction"));
        }
        publish(&shared, backend.as_ref());
        // Record what the correction request actually applied, including optional keys.
        if let Some(report) = backend
            .as_ref()
            .and_then(|backend| backend.last_run.as_ref())
            && let Ok(mut state) = shared.lock()
            && let Some(host) = state.host.as_mut()
            && !report["chat"].as_bool().unwrap_or(false)
        {
            let requested = &report["requested"];
            let mut effective = json!({
                "temperature": requested["temperature"].clone(),
                "top_k": requested["top_k"].clone()
            });
            for optional in ["top_p", "min_p"] {
                if !requested[optional].is_null() {
                    effective[optional] = requested[optional].clone();
                }
            }
            host.note_effective("writing", effective);
            let measured = host.note_context("writing", report);
            set_measured_context(&mut state.view, "writing", measured);
        }
        set(&shared, |view| {
            view["chunks"] = match backend
                .as_ref()
                .and_then(|backend| backend.last_run.as_ref())
            {
                Some(report) => models::chunks(Some(report)),
                None => json!({"count": 0, "reason": null}),
            };
        });
        // Silent mode's whole delivery: apply only a verified (admitted, still-eligible)
        // correction through the same guarded native replacement as Review's Replace, fall back
        // to one clipboard copy when that replacement is refused before any paste, release the
        // proof, and surface an honest notice. It never mints undo authority; any other outcome
        // changes nothing and says why.
        let silent_notice = if silent && matches!(operation.as_str(), "capture" | "load_on_capture")
        {
            Some(silent_finish(
                &shared,
                success,
                &mut job,
                &mut captured,
                &mut review,
                &last_history,
                (&mut native, &native_cancel),
            ))
        } else {
            None
        };
        let replacement_settled = success
            && operation == "replace"
            && shared.lock().is_ok_and(|state| {
                state.view["delivery"]["outcome"]
                    .as_str()
                    .is_some_and(delivery_settled)
            });
        if replacement_settled {
            set(&shared, |view| view["windowDismissed"] = true.into());
            request_idle_touch(&shared);
            if let Some(window) = app.get_webview_window("main") {
                let _ = app.run_on_main_thread(move || {
                    let _ = hide_main_window(&window);
                });
            }
        } else if let Some(notice) = &silent_notice {
            let kind = if cancel.is_cancelled() || notice == SILENT_NO_CHANGES {
                osd::OsdKind::Info
            } else if success && job.is_none() && silent_notice_is_success(notice) {
                osd::OsdKind::Success
            } else {
                osd::OsdKind::Warning
            };
            show_silent_status(&app, notice, kind);
        } else if pending_transition {
        } else if panel_capture_refusal_shown || status_without_focus(&operation, success) {
            show_status_without_focus(&app);
        } else {
            show(&app);
        }
        // The operation that owned a loading card has settled, so whatever that card was
        // still saying is no longer true. Only a status with no dismissal of its own is
        // cleared here: a notice shown above keeps its own timer, which is what made a
        // delivered silent copy readable instead of vanishing with the worker's tidy-up.
        let _ = osd::hide_transient(&app);
        if let Some(completion) = edit_completion {
            let _ = completion.send(result);
        }
    }
    if let Some(mut backend) = backend {
        backend.stop();
    }
    if let Some((_, mut backend)) = chat_backend {
        backend.stop();
    }
}

fn settings_context(shared: &Arc<Mutex<Shared>>) -> Result<usize, String> {
    let state = shared.lock().map_err(|_| "Application state unavailable")?;
    state
        .host
        .as_ref()
        .ok_or("Settings unavailable")?
        .settings
        .context_size()
}

fn settings_hardware(
    shared: &Arc<Mutex<Shared>>,
    separate_chat: bool,
) -> Result<LaunchRequest, String> {
    let state = shared.lock().map_err(|_| "Application state unavailable")?;
    hardware::requested(
        &state.host.as_ref().ok_or("Settings unavailable")?.settings,
        separate_chat,
    )
}

fn start_chat_backend(
    shared: &Arc<Mutex<Shared>>,
    runtime: &tokio::runtime::Runtime,
    server: &Path,
    model: &Path,
    context: usize,
    request: LaunchRequest,
    cancel: CancellationToken,
) -> Result<OwnedBackend, String> {
    runtime
        .block_on(OwnedBackend::start_cancelable_request(
            BackendConfig {
                executable: server.to_owned(),
                model: model.to_owned(),
                context,
                loading_budget: Duration::from_secs(120),
                request_budget: Duration::from_secs(180),
            },
            request,
            cancel,
        ))
        .map_err(|error| {
            format!(
                "Chat model load failed: {}",
                reported_engine_reason(shared, "chat_load_failed", &error)
            )
        })
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ChatBackendKey {
    server: PathBuf,
    model: PathBuf,
    context: usize,
    request: LaunchRequest,
}

fn backend_matches(
    backend: Option<&OwnedBackend>,
    loaded_key: Option<&ChatBackendKey>,
    active: &ChatBackendKey,
) -> bool {
    let Some(existing) = backend else {
        return false;
    };
    let config = existing.config();
    config.executable == active.server
        && config.model == active.model
        && config.context == active.context
        && loaded_key.is_some_and(|key| key == active)
}

fn chat_turn(
    shared: &Arc<Mutex<Shared>>,
    runtime: &tokio::runtime::Runtime,
    backend: &mut Option<OwnedBackend>,
    backend_key: &mut Option<ChatBackendKey>,
    chat_backend: &mut Option<(ChatBackendKey, OwnedBackend)>,
    model_epoch: &mut u64,
) {
    let (turns, sampling, server, correction_path, chat_path, cancel) = match shared.lock() {
        Ok(state) => {
            let Some(host) = state.host.as_ref() else {
                return;
            };
            (
                host.chat.turns(CHAT_SYSTEM),
                stet_v2_desktop::state::sampling_for(&host.settings, "chat"),
                host.settings.backend_executable(),
                host.settings.correction_path(),
                host.settings.chat_path(),
                host.chat_cancel.clone(),
            )
        }
        Err(_) => return,
    };
    let Some(server) = server else {
        finish_chat(shared, Err("Choose a server before chatting.".into()));
        return;
    };
    let context = match settings_context(shared) {
        Ok(context) => context,
        Err(error) => {
            finish_chat(shared, Err(error));
            return;
        }
    };
    let separate = chat_path
        .as_deref()
        .is_some_and(|path| Some(path) != correction_path.as_deref());
    let request = match settings_hardware(shared, separate) {
        Ok(request) => request,
        Err(error) => {
            finish_chat(shared, Err(error));
            return;
        }
    };
    let result = if separate {
        let path = chat_path.clone().unwrap_or_default();
        let key = ChatBackendKey {
            server: server.clone().into(),
            model: path.clone().into(),
            context,
            request,
        };
        if let Some((loaded, existing)) = chat_backend.as_mut()
            && loaded == &key
            && matches!(existing.state(), BackendState::Error(_))
        {
            let _ = runtime.block_on(existing.recover_if_healthy());
        }
        if chat_backend.as_ref().is_some_and(|(loaded, backend)| {
            loaded != &key || backend.state() != BackendState::Ready || backend.is_cpu_degraded()
        }) && let Some((_, mut old)) = chat_backend.take()
        {
            old.stop();
        }
        if chat_backend.is_none() {
            match start_chat_backend(
                shared,
                runtime,
                Path::new(&server),
                Path::new(&path),
                key.context,
                key.request,
                cancel.clone(),
            ) {
                Ok(loaded) => *chat_backend = Some((key, loaded)),
                Err(error) => {
                    finish_chat(shared, Err(error));
                    return;
                }
            }
        }
        converse(
            shared,
            runtime,
            chat_backend.as_mut().map(|(_, backend)| backend),
            &turns,
            sampling,
            cancel,
        )
    } else {
        if let Some(existing) = backend.as_mut() {
            if matches!(existing.state(), BackendState::Error(_))
                && runtime.block_on(existing.recover_if_healthy())
                && !existing.is_cpu_degraded()
            {
                let observation = existing.hardware_observation();
                observe_backend_state(shared, existing.state());
                model_phase_with_observation(shared, "Ready", "Model ready.", Some(&observation));
                publish(shared, Some(existing));
            }
            if existing.state() != BackendState::Ready || existing.is_cpu_degraded() {
                if let Some(mut old) = backend.take() {
                    old.stop();
                }
                *backend_key = None;
                model_phase(shared, "Unloaded", "Reloading local model for Chat…");
            }
        }
        if backend.is_none() {
            let Some(model) = correction_path else {
                finish_chat(shared, Err("Load the correction model first.".into()));
                return;
            };
            match start_chat_backend(
                shared,
                runtime,
                Path::new(&server),
                Path::new(&model),
                context,
                request,
                cancel.clone(),
            ) {
                Ok(loaded) => {
                    let observation = loaded.hardware_observation();
                    let cpu_degraded = loaded.is_cpu_degraded();
                    *backend = Some(loaded);
                    *backend_key = Some(ChatBackendKey {
                        server: server.into(),
                        model: model.into(),
                        context,
                        request,
                    });
                    *model_epoch += 1;
                    model_phase_with_observation(
                        shared,
                        "Ready",
                        if cpu_degraded {
                            "Model ready on CPU instead of your GPU. Load again to retry GPU acceleration."
                        } else {
                            "Model ready."
                        },
                        Some(&observation),
                    );
                    publish(shared, backend.as_ref());
                }
                Err(error) => {
                    finish_chat(shared, Err(error));
                    return;
                }
            }
        }
        converse(shared, runtime, backend.as_mut(), &turns, sampling, cancel)
    };
    finish_chat(shared, result);
}

fn converse(
    shared: &Arc<Mutex<Shared>>,
    runtime: &tokio::runtime::Runtime,
    backend: Option<&mut OwnedBackend>,
    turns: &Value,
    sampling: Sampling,
    cancel: CancellationToken,
) -> Result<String, String> {
    let backend = backend.ok_or("The chat model is unavailable.")?;
    backend.requests = Arc::new(Mutex::new(Vec::new()));
    if let Ok(mut state) = shared.lock()
        && let Some(host) = state.host.as_mut()
    {
        host.chat_requests = Some(backend.requests.clone());
        host.chat_runtime = Some(
            json!({"launched": backend.launch_report(), "observed": backend.hardware_observation()}),
        );
    }
    let result = runtime.block_on(backend.converse_cancelable_sampled(
        turns,
        sampling,
        cancel.clone(),
        |chunk| {
            if cancel.is_cancelled() {
                return false;
            }
            if let Ok(mut state) = shared.lock()
                && let Some(host) = state.host.as_mut()
            {
                host.chat.stream.push_str(chunk);
                state.view["chat"]["stream"] = json!(host.chat.stream);
            }
            true
        },
    ));
    match result {
        Ok(report) => {
            if let Ok(mut state) = shared.lock()
                && let Some(host) = state.host.as_mut()
            {
                host.note_effective("chat", report["effective"].clone());
                let measured = host.note_context("chat", &report);
                set_measured_context(&mut state.view, "chat", measured);
            }
            Ok(report["raw_output"].as_str().unwrap_or_default().to_owned())
        }
        Err(error @ EngineError::Cancelled) => {
            reported_engine_reason(shared, "chat_failed", &error);
            Err("Chat cancelled; the partial reply was discarded.".into())
        }
        Err(error) => {
            let recovered = matches!(backend.state(), BackendState::Error(_))
                && runtime.block_on(backend.recover_if_healthy());
            if recovered {
                observe_backend_state(shared, backend.state());
            }
            let reason =
                reported_engine_reason_with_recovery(shared, "chat_failed", &error, recovered);
            Err(format!("Chat stopped: {reason}"))
        }
    }
}

fn finish_chat(shared: &Arc<Mutex<Shared>>, result: Result<String, String>) {
    if let Ok(mut state) = shared.lock() {
        let Shared { view, host, .. } = &mut *state;
        if let Some(host) = host.as_mut() {
            host.chat.settle(result);
            let availability = view["availability"]
                .as_str()
                .unwrap_or("Unloaded")
                .to_owned();
            let reason = view["availabilityReason"].as_str().map(str::to_owned);
            host.sync(view, &availability, reason.as_deref());
            view["chat"]["stream"] = "".into();
        }
    }
}

fn remember_history(
    shared: &Arc<Mutex<Shared>>,
    job: &Option<CorrectionJob>,
    task_id: &str,
    job_number: u64,
    last_history: &mut Option<String>,
) {
    // A failed/disabled recording must never leave the previous job's identity
    // available to later edits or delivery transitions.
    *last_history = None;
    let Some(proof) = job.as_ref() else {
        return;
    };
    let Some(corrected) = proof.corrected() else {
        return;
    };
    let id = format!("{job_number}-{}", now_ms());
    if let Ok(mut state) = shared.lock()
        && let Some(host) = state.host.as_mut()
        && host
            .history
            .record(&id, task_id, proof.original(), corrected)
            .is_ok()
    {
        *last_history = Some(id);
    }
}

fn transition_history(shared: &Arc<Mutex<Shared>>, id: &Option<String>, outcome: &str) {
    let (Some(id), Ok(mut state)) = (id, shared.lock()) else {
        return;
    };
    if let Some(host) = state.host.as_mut() {
        host.history
            .transition(id, history_ui::delivery_from_outcome(outcome));
    }
}

fn status_without_focus(operation: &str, success: bool) -> bool {
    operation == "load_on_capture" || (!success && matches!(operation, "capture" | "retry_capture"))
}

/// Capturing must precede model startup so focus cannot change the source. A failed
/// capture must still honour the shortcut's request to make the model ready.
fn load_for_capture<T>(
    capture: Result<T, String>,
    load: impl FnOnce() -> Result<(), String>,
) -> Result<T, String> {
    load()?;
    capture
}

/// What one settled operation publishes about the proof it leaves behind.
///
/// A correction is complete when the job holds an admitted output. A cancellation requested after
/// that point cannot have stopped it, so it must not brand a whole proof unusable: that late-cancel
/// race is what made "Replace unavailable" appear at random on proofs that were plainly complete.
fn settle_proof(view: &mut Value, complete: bool, attempted: bool) {
    view["busy"] = false.into();
    if complete && view["cancelled"] == true {
        view["cancelled"] = false.into();
    }
    view["eligible"] = (complete && !attempted && view["taskChanged"] != true).into();
}

fn restore_panel_capture_refusal_status(view: &mut Value) {
    view["status"] = view["lastFailure"]["reason"].clone();
}

/// Settles a successful worker operation while preserving a panel capture refusal
/// recorded during a `"load"` so the Review refusal banner and status stay visible.
fn settle_success(
    view: &mut Value,
    complete: bool,
    attempted: bool,
    panel_capture_refusal_shown: bool,
) {
    settle_proof(view, complete, attempted);
    if !panel_capture_refusal_shown {
        view["lastFailure"] = Value::Null;
    }
}

/// What one global-hotkey press becomes. The silent binding keeps its cancellation gesture
/// while the worker is busy; a panel press while busy brings the review window forward instead
/// of being swallowed, so every press produces a visible result. Silent mode never sends the
/// replacement-recovery `retry_capture` operation, and a capture request is never a replace.
#[derive(Debug, PartialEq, Eq)]
enum HotkeyAction {
    Cancel {
        job: u64,
        operation: Value,
    },
    CancelAndCapture {
        job: u64,
        operation: Value,
        request: Request,
    },
    QueueCapture(Request),
    ShowBusy,
    Capture(Request),
}

fn busy_notice() -> (&'static str, osd::OsdKind) {
    (
        "Stet is busy. Wait for the current operation to finish.",
        osd::OsdKind::Info,
    )
}

const RETRY_ARMED_TTL_MS: u64 = 60_000;

fn now_unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(u64::MAX as u128) as u64
}

/// Whether an armed replacement retry is still fresh enough to intercept the next
/// panel capture hotkey. Stale armed retries (e.g. >60s old) fall through to a
/// normal fresh capture instead of swallowing an unrelated F9 press.
fn retry_armed_active(view: &Value, now_ms: u64) -> bool {
    if view["retryArmed"] != true {
        return false;
    }
    match view["retryArmedAtMs"].as_u64() {
        Some(armed_at) => now_ms.saturating_sub(armed_at) <= RETRY_ARMED_TTL_MS,
        None => true,
    }
}

fn take_retry_armed(view: &mut Value, now_ms: u64) -> bool {
    let active = retry_armed_active(view, now_ms);
    if !active && view["retryArmed"] == true {
        view["retryArmed"] = false.into();
        view["retryArmedAtMs"] = Value::Null;
    }
    active
}

fn silent_binding(binding: Option<&shortcuts::Binding>, event_id: &str) -> bool {
    match binding {
        Some(binding) => binding.mode == "silent",
        None => event_id == "silent",
    }
}

fn capture_request(
    job: u64,
    retry: bool,
    binding: Option<&shortcuts::Binding>,
    event_id: &str,
) -> Request {
    let silent = silent_binding(binding, event_id);
    let trigger = binding
        .and_then(|binding| shortcuts::parse(&binding.binding).ok())
        .map(|key| key.virtual_key)
        .unwrap_or(0x78);
    Request {
        name: if retry && !silent {
            "retry_capture"
        } else {
            "capture"
        }
        .into(),
        job,
        args: json!({
            "trigger": trigger,
            "taskId": binding.map(|binding| binding.task_id.clone()),
            "mode": if silent { "silent" } else { "panel" },
            "binding": binding.map(|binding| binding.binding.clone()),
        }),
    }
}

/// Once `load` or `load_on_capture` finishes loading and enters the `Correcting` phase, a fresh
/// hotkey press should cancel or recapture rather than queueing behind a finished load.
fn effective_hotkey_operation_name<'a>(
    operation_name: Option<&'a str>,
    operation_phase: Option<&'a str>,
) -> Option<&'a str> {
    if matches!(operation_name, Some("load" | "load_on_capture"))
        && operation_phase == Some("Correcting")
    {
        Some("capture")
    } else {
        operation_name
    }
}

fn hotkey_action(
    job: u64,
    busy: bool,
    operation: Value,
    operation_name: Option<&str>,
    retry: bool,
    binding: Option<&shortcuts::Binding>,
    event_id: &str,
) -> HotkeyAction {
    if busy {
        let request = capture_request(job, retry, binding, event_id);
        if matches!(
            operation_name,
            Some("load" | "load_on_capture" | "model_restart" | "model_unload")
        ) {
            // A press during any model load (including silent F10) queues the capture
            // instead of cancelling the load: cancel-and-restart discards a ~19s load
            // on every press. The queued capture runs once the load settles.
            return HotkeyAction::QueueCapture(request);
        }
        if silent_binding(binding, event_id) {
            return HotkeyAction::Cancel { job, operation };
        }
        return match operation_name {
            Some("capture" | "retry_capture" | "rerun" | "correct_each_line") => {
                HotkeyAction::CancelAndCapture {
                    job,
                    operation,
                    request,
                }
            }
            _ => HotkeyAction::ShowBusy,
        };
    }
    HotkeyAction::Capture(capture_request(job, retry, binding, event_id))
}

fn generic_chunk_body(user: &str) -> &str {
    if let Some((first, rest)) = user.split_once('\n')
        && first.trim_end_matches('\r').starts_with("STET_CONTENT_")
        && first.trim_end_matches('\r').ends_with("_BEGIN")
        && let Some((body, last)) = rest.rsplit_once('\n')
        && last.trim_end_matches('\r').starts_with("STET_CONTENT_")
        && last.trim_end_matches('\r').ends_with("_END")
    {
        return body;
    }
    user
}

fn is_chunk_noop(chunk: &Value) -> bool {
    if chunk["discarded"].as_bool() == Some(true) {
        return false;
    }
    let user = chunk["messages"]
        .as_array()
        .and_then(|messages| messages.iter().rev().find(|m| m["role"] == "user"))
        .and_then(|m| m["content"].as_str())
        .unwrap_or_default();
    let raw = chunk["raw_output"].as_str().unwrap_or_default();
    if user.is_empty() || raw.is_empty() {
        return false;
    }
    if let (Ok(u), Ok(r)) = (
        serde_json::from_str::<Value>(user),
        serde_json::from_str::<Value>(raw),
    ) && u.is_object()
        && r.is_object()
    {
        let input = u
            .get("draft")
            .or_else(|| u.get("source_prose"))
            .or_else(|| u.get("text"))
            .and_then(Value::as_str);
        let output = r
            .get("corrected")
            .or_else(|| r.get("notes"))
            .or_else(|| r.get("text"))
            .and_then(Value::as_str);
        return match (input, output) {
            (Some(i), Some(o)) => !i.trim().is_empty() && i.trim() == o.trim(),
            _ => false,
        };
    }
    let body = generic_chunk_body(user).trim();
    !body.is_empty() && raw.trim() == body
}

/// Holds the previous streaming preview across internal retries so a length or layout
/// retry does not blank the pane on token #1, while still letting `PreviewReconciled`
/// replace the preview immediately with the finalized text.
#[derive(Default)]
struct StreamPreviewHold {
    raw: String,
    held: String,
}

impl StreamPreviewHold {
    fn push(&mut self, chunk: &str, render: impl FnOnce(&str) -> String) -> String {
        self.raw.push_str(chunk);
        let current = render(&self.raw);
        if !self.held.is_empty() && current.len() >= self.held.len() {
            self.held.clear();
        }
        if self.held.is_empty() {
            current
        } else {
            self.held.clone()
        }
    }

    fn reset(
        &mut self,
        prefix: &str,
        reason: ResetReason,
        render: impl Fn(&str) -> String,
    ) -> String {
        if matches!(reason, ResetReason::PreviewReconciled) {
            self.held.clear();
            self.raw = prefix.to_owned();
            return render(&self.raw);
        }
        let previous = if self.held.is_empty() {
            render(&self.raw)
        } else {
            self.held.clone()
        };
        self.raw = prefix.to_owned();
        if !previous.trim().is_empty() {
            self.held = previous;
        }
        self.displayed(render)
    }

    fn displayed(&self, render: impl FnOnce(&str) -> String) -> String {
        if self.held.is_empty() {
            render(&self.raw)
        } else {
            self.held.clone()
        }
    }

    fn finish(&self, succeeded: bool, render: impl FnOnce(&str) -> String) -> String {
        let current = render(&self.raw);
        if !succeeded && self.held.len() > current.len() {
            self.held.clone()
        } else {
            current
        }
    }
}

// This is the one place that owns the whole correction pass: engine runtime, the event sink and
// the shared state are all genuinely needed together, and bundling them into a synthetic struct
// would only hide which of them the streaming emit touches.
#[allow(clippy::too_many_arguments)]
fn correct(
    runtime: &tokio::runtime::Runtime,
    app: &tauri::AppHandle,
    shared: &Arc<Mutex<Shared>>,
    backend: &mut OwnedBackend,
    job: &mut CorrectionJob,
    review: &mut Option<review::Review>,
    sampling: Sampling,
    cancel: CancellationToken,
) -> Result<(), String> {
    let explicit_each_line = shared
        .lock()
        .is_ok_and(|state| state.view["operationName"] == "correct_each_line");
    // Only explicit line-by-line recovery forces `each_line` (never for structured notes).
    // Whole/paragraph routing lets the unified structured pipeline keep multiline coherence
    // and automatically fall back to `each_line` only when a layout mismatch actually occurs.
    let each_line = explicit_each_line && !job.structured_notes();
    let identity = job.identity();
    let preview = job.stream_preview();
    let start_instant = std::time::Instant::now();
    let first_display_ms = std::cell::Cell::new(None::<u64>);
    let display_frames = std::cell::Cell::new(0_u64);
    let reset_count = std::cell::Cell::new(0_u64);
    // The previous attempt stays on screen while a regeneration runs, until the new attempt
    // catches up in length or a PreviewReconciled reset replaces it with the final text.
    let stream_hold = std::cell::RefCell::new(StreamPreviewHold::default());
    // Push each preview frame to the webview instead of waiting for its poll. Coalesced so a fast
    // CPU/GPU model cannot flood the IPC channel or re-render the preview on every token.
    let last_push = std::cell::Cell::new(None::<std::time::Instant>);
    let flush_stream = |force: bool| {
        let due = force
            || last_push
                .get()
                .is_none_or(|last| last.elapsed() >= Duration::from_millis(32));
        if !due {
            return;
        }
        last_push.set(Some(std::time::Instant::now()));
        let text = stream_hold.borrow().displayed(|raw| preview.render(raw));
        let mut emitted = (0, 0, 0, String::new());
        set(shared, |view| {
            let sequence = view["streamSequence"].as_u64().unwrap_or(0) + 1;
            view["stream"] = text.as_str().into();
            view["streamSequence"] = sequence.into();
            emitted = (
                view["job"].as_u64().unwrap_or(0),
                view["revision"].as_u64().unwrap_or(0),
                sequence,
                view["original"].as_str().unwrap_or("").to_owned(),
            );
        });
        let segments = review::streaming_snapshot(&emitted.3, &text);
        let _ = app.emit(
            "stet://stream",
            json!({
                "job": emitted.0,
                "revision": emitted.1,
                "streamSequence": emitted.2,
                "stream": text,
                "streamSegments": segments,
            }),
        );
    };
    set(shared, |view| {
        view["stream"] = "".into();
        view["corrected"] = Value::Null;
        view["segments"] = json!([]);
        view["rejected"] = Value::Null;
        // A load_on_capture press becomes a correction inside one operation; the phase has to
        // move with it so the surface never says "loading" while text is arriving.
        view["operationPhase"] = "Correcting".into();
        view["revision"] = (view["revision"].as_u64().unwrap_or(0) + 1).into();
        view["status"] =
            "Correcting… The text arriving now is provisional: it cannot be copied or replaced."
                .into();
    });
    backend.requests = Arc::new(Mutex::new(Vec::new()));
    if let Ok(mut state) = shared.lock()
        && let Some(host) = state.host.as_mut()
    {
        host.writing_requests = Some(backend.requests.clone());
    }
    let mut display = |chunk: &str| {
        if cancel.is_cancelled() {
            return false;
        }
        display_frames.set(display_frames.get() + 1);
        if first_display_ms.get().is_none() {
            first_display_ms.set(Some(start_instant.elapsed().as_millis() as u64));
        }
        let _ = stream_hold
            .borrow_mut()
            .push(chunk, |raw| preview.render(raw));
        flush_stream(false);
        true
    };
    let mut reset = |prefix: &str, reason: ResetReason| {
        if cancel.is_cancelled() {
            return false;
        }
        reset_count.set(reset_count.get() + 1);
        let _ = stream_hold
            .borrow_mut()
            .reset(prefix, reason, |raw| preview.render(raw));
        let status = match reason {
            ResetReason::OutputBudget => {
                "Output limit reached. Regenerating once with a larger budget; the current output stays visible."
            }
            ResetReason::ChunkLayout => {
                "Rechecking this paragraph line by line; earlier correct text is kept."
            }
            ResetReason::WholeLayout => {
                "Rechecking line layout; the current output stays visible while it is regenerated."
            }
            ResetReason::PreviewReconciled => "Finalizing the corrected text…",
        };
        set(shared, |view| {
            view["status"] = status.into();
        });
        flush_stream(true);
        true
    };
    let result = runtime.block_on(async {
        if each_line {
            backend
                .correct_each_line_cancelable_sampled_with_reset_reason(
                    job,
                    identity,
                    sampling,
                    cancel.clone(),
                    &mut display,
                    &mut reset,
                )
                .await
        } else {
            backend
                .correct_cancelable_sampled_with_reset_reason(
                    job,
                    identity,
                    sampling,
                    cancel.clone(),
                    &mut display,
                    &mut reset,
                )
                .await
        }
    });
    if display_frames.get() > 0 || reset_count.get() > 0 {
        flush_stream(true);
    }
    let rendered_stream = stream_hold
        .borrow()
        .finish(result.is_ok(), |raw| preview.render(raw));
    let ttff_ms = first_display_ms.get().unwrap_or(0);
    let mut recovered = false;
    let result = result.map_err(|error| {
        if matches!(error, EngineError::Cancelled)
            && !matches!(backend.state(), BackendState::Error(_))
        {
            recovered = runtime.block_on(backend.recover_if_healthy());
            observe_backend_state(shared, backend.state());
            return error;
        }
        if !matches!(backend.state(), BackendState::Error(_)) {
            return error;
        }
        recovered = runtime.block_on(backend.recover_if_healthy());
        let observed = backend.state();
        let error = match (error, &observed) {
            (
                EngineError::Http | EngineError::Protocol | EngineError::BackendStatus { .. },
                BackendState::Error(EngineError::Exited(code)),
            ) => EngineError::Exited(*code),
            (error, _) => error,
        };
        observe_backend_state(shared, observed);
        error
    });
    let preview_frames = display_frames.get();
    let fallback_resets = reset_count.get();
    let noop_chunks = backend
        .last_run
        .as_ref()
        .and_then(|run| run.get("chunk_reports"))
        .and_then(Value::as_array)
        .map(|chunks| chunks.iter().filter(|c| is_chunk_noop(c)).count() as u64)
        .unwrap_or(0);
    record_routine_event(shared, |events| {
        events.record_correction_telemetry(
            ttff_ms,
            preview_frames,
            noop_chunks,
            fallback_resets,
            start_instant.elapsed(),
        )
    });
    log_run(
        shared,
        backend,
        job,
        &rendered_stream,
        result.as_ref().map_err(engine_reason),
    );
    result.map_err(|error| {
        let reason =
            reported_engine_reason_with_recovery(shared, "correction_failed", &error, recovered);
        // A refusal the owner cannot explain reads as the app failing. The length of the
        // model's answer is the one cause the gate cannot name by itself.
        let reason =
            name_answer_instead_of_correction(reason, &error, job.original(), &rendered_stream);
        // Keep the provisional text beside the refusal so a rejected correction reads as a
        // refusal with a cause and a next action instead of the surfaced text vanishing.
        // This is display state only: it is never admitted, never eligible and never reaches
        // the clipboard through a proof action.
        record_rejected(
            shared,
            job.identity().job,
            engine_code(&error),
            &reason,
            &rendered_stream,
        );
        if matches!(error, EngineError::Admission(_)) {
            reason
        } else {
            format!("Correction refused. {reason}")
        }
    })?;
    clear_rejected(shared);
    *review = Some(review::Review::new(
        job.original(),
        job.corrected().ok_or("No admitted complete output")?,
    ));
    proof_view(shared, job, review, true);
    set(shared, |view| {
        view["status"] =
            "Correction complete. Review, copy or replace the captured selection once.".into()
    });
    Ok(())
}

fn log_run(
    shared: &Arc<Mutex<Shared>>,
    backend: &OwnedBackend,
    job: &CorrectionJob,
    provisional_output: &str,
    outcome: Result<&Value, String>,
) {
    let entry = json!({
        "ts": std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_secs())
            .unwrap_or(0),
        "build": build_identity(),
        "original": job.original(),
        "provisional_output": provisional_output,
        "job": job.identity().job,
        "outcome": if outcome.is_ok() { "admitted" } else { "rejected" },
        "reason": match outcome {
            Ok(_) => Value::Null,
            Err(reason) => Value::from(reason),
        },
        "hardware": backend.hardware_observation(),
        "evidence": backend.last_run.clone().unwrap_or(Value::Null),
    });
    let failure = shared.lock().ok().and_then(|mut state| {
        let host = state.host.as_mut()?;
        if !host.diagnostics.is_enabled() {
            return None;
        }
        host.record_diagnostic(&entry).err()
    });
    if let Some(error) = failure
        && let Ok(mut state) = shared.lock()
    {
        state.view["diagnostics"] = false.into();
        state.view["diagnosticError"] = json!(error.to_string());
        if let Some(host) = state.host.as_mut() {
            host.diagnostics.disable();
        }
    }
}

fn build_identity() -> Value {
    let metadata = std::env::current_exe()
        .ok()
        .and_then(|path| std::fs::metadata(path).ok());
    json!({
        "exe_bytes": metadata.as_ref().map(std::fs::Metadata::len),
        "exe_modified": metadata
            .as_ref()
            .and_then(|meta| meta.modified().ok())
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|age| age.as_secs()),
    })
}

fn platform_name() -> &'static str {
    if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(windows) {
        "windows"
    } else {
        "other"
    }
}

fn initial_view(startup_view: &str) -> Value {
    json!({
        "server": null, "model": null, "modelState": "Unloaded", "modelStatus": "", "nativeReady": false, "nativeError": null,
        "job": 0, "revision": 0, "operation": 0, "operationName": null,
        "operationPhase": null, "operationStartedAt": null, "lastFailure": null, "previousFailure": null, "captureInfo": null,
        "retryArmed": false, "pathsRevision": 0, "workerStopped": false,
        "segments": [], "original": "", "corrected": null, "stream": "", "streamSequence": 0, "rejected": null,
        "delivery": null, "undoAvailable": false, "undoCopyOriginal": false, "undoExpiresAt": null,
        "diagnostics": false, "diagnosticError": null, "routineLogError": null, "eligible": false, "busy": false,
        "cancelled": false, "status": "Choose a local server and model, then Load model.",
        "hotkey": "Starting…",
        "availability": "Unloaded", "availabilityReason": null, "view": startup_view,
        "settings": {}, "settingsPaths": [], "settingsReadonlyPaths": [],
        "surfaces": {"tasks": [], "strengths": [], "templates": []},
        "shortcuts": [],
        "history": {"enabled": false, "count": 0, "cap": 200, "entries": [], "detail": null},
        "chat": {"available": false, "disabledReason": "Choose a local server and model before asking Stet.",
                 "conversationMode": true, "modelPath": null, "messages": [], "busy": false,
                 "modelState": "Unloaded", "stream": ""},
        "update": {"currentVersion": env!("CARGO_PKG_VERSION"), "availableVersion": null,
                   "stagedVersion": null, "signatureStatus": "unsigned", "error": null, "busy": false},
        "platform": platform_name(),
        "tray": {"available": false}, "windowDismissed": false, "chunks": {"count": 0, "reason": null},
        "sampling": {"writing": {"requested": null, "effective": null, "note": "No correction run measured yet."},
                     "chat": {"requested": null, "effective": null, "note": "No chat turn measured yet."}},
        "capturedTask": null, "capturedStrength": null, "capturedTemplate": null,
        "taskChanged": false, "hostWarning": null
    })
}

fn main() {
    let verify = std::env::var("STET_VERIFY").ok().as_deref() == Some("1");
    let startup_view = std::env::var("STET_VERIFY_VIEW").ok();
    if verify {
        eprintln!(
            "verification mode active: STET_VERIFY=1 STET_DATA_ROOT={} STET_VERIFY_VIEW={}",
            std::env::var("STET_DATA_ROOT").unwrap_or_else(|_| "(default)".into()),
            startup_view.clone().unwrap_or_else(|| "review".into())
        );
    }
    let root = settings_store::data_root();
    // Tauri's run exits the process directly. Keep ownership on this thread until
    // then, including cancellation/teardown; no worker may outlive this lease.
    let _profile_lease = match ProfileLease::acquire(&root) {
        Ok(lease) => lease,
        Err(error) => {
            if matches!(error, LeaseError::Busy) {
                let _ = stet_v2_desktop::profile_lease::signal_existing_instance(&root);
                std::process::exit(0);
            }
            eprintln!("{error}");
            rfd::MessageDialog::new()
                .set_title("Stet could not open this profile")
                .set_description(error.to_string())
                .set_level(rfd::MessageLevel::Error)
                .show();
            std::process::exit(1);
        }
    };
    let mut activation_token = _profile_lease.activation_token();
    let mut host = Host::open(root.clone(), startup_view.clone());
    let events = host.events.clone();
    if let Err(error) = events.record_build().and_then(|_| {
        events.record(
            "process_started",
            RoutineOutcome::Completed,
            None,
            Duration::ZERO,
        )
    }) {
        host.warning = Some(format!("Routine diagnostics could not start: {error}"));
    }
    let emergency_root = root.clone();
    std::panic::set_hook(Box::new(move |info| {
        let file = info
            .location()
            .map_or("unknown", |location| location.file());
        let line = info.location().map_or(0, |location| location.line());
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let (stderr_line, log_line) = format_emergency_panic(file, line, ts);
        eprintln!("{stderr_line}");
        let panic_log_path = emergency_root.join("logs").join("panic.log");
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&panic_log_path)
        {
            use std::io::Write;
            let _ = writeln!(f, "{log_line}");
        }
        events.record_panic(file, line);
    }));
    host.startup = startup_status(&host);
    let start_in_tray = std::env::args_os()
        .skip(1)
        .any(|arg| arg == startup::START_IN_TRAY_ARG);
    let startup = host.view.clone();
    let mut view = initial_view(&startup);
    mark_start_in_tray(&mut view, start_in_tray);
    // The About surface and the first paint both read this, so the checkbox starts in the
    // state the profile actually has instead of always reading "off".
    view["diagnostics"] = json!(host.diagnostics.is_enabled());
    if let Some(warning) = host.warning.clone() {
        view["hostWarning"] = json!(warning);
    }
    {
        let (server, model) = (
            host.settings.backend_executable(),
            host.settings.correction_path(),
        );
        let (availability, reason) =
            models::derive_availability(server.as_deref(), model.as_deref(), None);
        host.sync(&mut view, &availability, reason.as_deref());
    }
    let shared = Arc::new(Mutex::new(Shared {
        view,
        cancel: CancellationToken::new(),
        native_cancel: Cancellation::default(),
        native_epochs: None,
        host: Some(host),
        undo_clear_requested: false,
        cancelled_by_close: false,
        pending_capture: None,
        pending_rerun: None,
        capture_notify: Arc::new(tokio::sync::Notify::new()),
        edit_completion: None,
        idle_touch_requested: false,
    }));
    let (sender, receiver) = mpsc::channel();
    let running = Arc::new(AtomicBool::new(true));
    let shutdown_shared = shared.clone();
    let controller = Controller::new(shared.clone(), sender);
    let shutdown_controller = controller.clone();
    let shutdown_running = running.clone();
    let verify_run = verify;
    let mut context = tauri::generate_context!();
    if start_in_tray {
        for window in &mut context.config_mut().app.windows {
            if window.label == MAIN_WINDOW {
                window.visible = false;
            }
        }
    }
    let app = tauri::Builder::default()
        .manage(controller.clone())
        .invoke_handler(tauri::generate_handler![
            inspect,
            action,
            save_edit,
            shortcut_recording,
            clipboard_copy,
            set_diagnostics,
            choose_update_archive,
            choose_chat_model,
            export_diagnostics,
            open_logs,
            open_project_link,
            window_command
        ])
        .setup(move |app| {
            let main = app.get_webview_window(MAIN_WINDOW).zip(
                app.config()
                    .app
                    .windows
                    .iter()
                    .find(|config| config.label == MAIN_WINDOW),
            );
            if let Some((window, config)) = main {
                fit_window(&window, config);
            }
            // Closing the window is "keep running in the tray", not "destroy the only window".
            // Without this, a tray Open finds no `main` webview and silently does nothing.
            if let Some(window) = app.get_webview_window(MAIN_WINDOW) {
                if hardware::watch_device_changes(&window).is_err() {
                    record_event(
                        &app.state::<Controller>().shared,
                        "startup_warning",
                        RoutineOutcome::Failed,
                        Some("device_notifications_unavailable"),
                        Duration::ZERO,
                    );
                }
                let window_for_event = window.clone();
                window.on_window_event(move |event| {
                    if matches!(
                        event,
                        WindowEvent::Focused(false) | WindowEvent::CloseRequested { .. }
                    ) && let Some(hotkeys) = window_for_event
                        .app_handle()
                        .try_state::<hotkeys::HotkeyController>()
                    {
                        hotkeys.clear_recording();
                    }
                    if let WindowEvent::CloseRequested { api, .. } = event
                        && window_for_event
                            .app_handle()
                            .try_state::<tray::TrayHandles>()
                            .is_some()
                    {
                        #[cfg(windows)]
                        let shutting_down = unsafe {
                            windows_sys::Win32::UI::WindowsAndMessaging::GetSystemMetrics(
                                windows_sys::Win32::UI::WindowsAndMessaging::SM_SHUTTINGDOWN,
                            ) != 0
                        };
                        #[cfg(not(windows))]
                        let shutting_down = false;
                        if !shutting_down {
                            api.prevent_close();
                            if let Some(state) =
                                window_for_event.app_handle().try_state::<Controller>()
                            {
                                set(&state.shared, |view| view["windowDismissed"] = true.into());
                                request_idle_touch(&state.shared);
                                cancel_running_work_on_close(&state.shared);
                            }
                            let _ = hide_main_window(&window_for_event);
                        }
                    }
                });
            }
            // Build the tray from the same already-synced state document the first paint uses;
            // the first inspect only refreshes it in place. A tray that cannot be created is a
            // visible degradation (About & Diagnostics), never a silently missing capability.
            let tray_view = shared
                .lock()
                .ok()
                .map(|state| state.view.clone())
                .unwrap_or(Value::Null);
            let tray_error = match tray::build(app.handle(), &tray_view) {
                Ok(handles) => {
                    app.manage(handles);
                    None
                }
                Err(error) => Some(error.to_string()),
            };
            if start_in_tray
                && tray_error.is_some()
                && let Some(window) = app.get_webview_window(MAIN_WINDOW)
            {
                // Without a tray the hidden window is the only way back in.
                if let Ok(mut state) = shared.lock() {
                    state.view["windowDismissed"] = false.into();
                }
                let _ = window.show();
            }
            if let Ok(mut state) = shared.lock() {
                let Shared { view, host, .. } = &mut *state;
                if let Some(host) = host.as_mut() {
                    host.tray_available = tray_error.is_none();
                    if let Some(error) = &tray_error {
                        let notice = format!("The system tray could not be created: {error}.");
                        host.warning = Some(match host.warning.take() {
                            Some(warning) => format!("{warning} {notice}"),
                            None => notice,
                        });
                    }
                    if tray_error.is_some() || host.warning.is_some() {
                        let code = if tray_error.is_some() {
                            "tray_unavailable"
                        } else {
                            "host_warning"
                        };
                        if let Err(error) = host.events.record(
                            "startup_warning",
                            RoutineOutcome::Failed,
                            Some(code),
                            Duration::ZERO,
                        ) {
                            view["routineLogError"] = json!(error);
                        }
                    }
                    view["hostWarning"] =
                        host.warning.clone().map(Value::from).unwrap_or(Value::Null);
                }
                view["tray"] = json!({"available": tray_error.is_none()});
            }
            let handle = app.handle().clone();
            controller.attach(handle.clone());
            if let Some(token) = activation_token.take() {
                let activate_handle = handle.clone();
                let activate_shared = shared.clone();
                if let Some(listener) = token.start_listener(move || {
                    set(&activate_shared, |view| {
                        view["windowDismissed"] = false.into()
                    });
                    record_routine_event(&activate_shared, |events| {
                        events.record(
                            "single_instance_activated",
                            RoutineOutcome::Completed,
                            Some("activated"),
                            Duration::ZERO,
                        )
                    });
                    show(&activate_handle);
                }) {
                    app.manage(listener);
                }
            }
            let worker_shared = shared.clone();
            std::thread::spawn(move || worker(handle, worker_shared, receiver));
            // Load the correction model at startup unless the owner chose to wait for the
            // first shortcut. A verification run never launches a model on its own.
            let autoload = shared
                .lock()
                .ok()
                .and_then(|state| {
                    state.host.as_ref().map(|host| {
                        lifecycle::autoload_on_startup(
                            host.settings.backend_executable().is_some()
                                && host.settings.correction_path().is_some(),
                            host.settings.correction_autoload(),
                            verify_run,
                        )
                    })
                })
                .unwrap_or(false);
            if autoload
                && let Err(error) = enqueue_startup_load(
                    &controller,
                    Request {
                        name: "load".into(),
                        job: 0,
                        args: json!({}),
                    },
                )
            {
                eprintln!("Startup model load was not started: {error}");
            }
            let bindings = shared
                .lock()
                .ok()
                .and_then(|state| {
                    state.host.as_ref().map(|host| {
                        stet_v2_desktop::shortcuts::from_entries(&host.settings.bindings())
                    })
                })
                .unwrap_or_default();
            let requests: Vec<hotkeys::BindingRequest> = bindings
                .iter()
                .map(|binding| hotkeys::BindingRequest {
                    id: binding.id.clone(),
                    binding: binding.binding.clone(),
                })
                .collect();
            let hotkey_handle = app.handle().clone();
            let hotkey_controller = controller.clone();
            std::thread::spawn(move || {
                let pump = hotkeys::start(requests);
                let statuses: Vec<stet_v2_desktop::shortcuts::BindingStatus> = pump
                    .statuses
                    .iter()
                    .map(|status| stet_v2_desktop::shortcuts::BindingStatus {
                        id: status.id.clone(),
                        binding: status.binding.clone(),
                        conflict: status.conflict.clone(),
                    })
                    .collect();
                if let Ok(mut state) = shared.lock() {
                    let Shared { view, host, .. } = &mut *state;
                    view["hotkey"] = pump.status.clone().into();
                    if let Some(host) = host.as_mut() {
                        host.shortcut_status = statuses;
                        if let Err(error) = host
                            .events
                            .record_hotkey_status("hotkey_startup", &host.shortcut_status)
                        {
                            view["routineLogError"] = json!(error);
                        }
                    }
                }
                hotkey_handle.manage(pump.controller());
                let controller = hotkey_controller;
                while running.load(Ordering::Relaxed) {
                    if let Ok(event) = pump.receiver.recv_timeout(Duration::from_millis(100)) {
                        // Recorder presses never reach activation/cancel, even when queued
                        // before Save or focus loss. The pump checks the actual foreground HWND.
                        if let Some(session) = event.recording {
                            if hotkey_handle
                                .get_webview_window(MAIN_WINDOW)
                                .is_some_and(|window| window.is_focused().unwrap_or(false))
                            {
                                let _ = hotkey_handle.emit(
                                    "stet://shortcut-recorded",
                                    json!({
                                        "session": session, "binding": event.binding,
                                    }),
                                );
                            }
                            continue;
                        }
                        if let Some(epochs) = shared
                            .lock()
                            .ok()
                            .and_then(|state| state.native_epochs.clone())
                        {
                            epochs.activation();
                        }
                        let origin = event
                            .origin
                            .as_ref()
                            .map(|focus| {
                                json!({
                                    "window": focus.foreground_hwnd,
                                    "pid": focus.foreground_pid,
                                    "control": focus.focus_hwnd,
                                })
                            })
                            .unwrap_or(Value::Null);
                        let origin_is_own_window = origin
                            .get("pid")
                            .and_then(Value::as_u64)
                            .and_then(|pid| u32::try_from(pid).ok())
                            == Some(std::process::id());
                        let stamp = |mut request: Request| {
                            request.args["captureOrigin"] = origin.clone();
                            request
                        };
                        // One consistent snapshot: reading job, busy, operation and the binding
                        // table under separate locks let an operation settle in between, which is
                        // how a press could be classified as a cancellation of an operation that
                        // had already ended.
                        let snapshot = shared.lock().ok().map(|mut state| {
                            let retry = take_retry_armed(&mut state.view, now_unix_ms());
                            (
                                state.view["job"].as_u64().unwrap_or(0),
                                state.view["busy"] == true,
                                retry,
                                state.view["operation"].clone(),
                                state.view["operationName"].as_str().map(str::to_owned),
                                state.view["operationPhase"].as_str().map(str::to_owned),
                                state
                                    .host
                                    .as_ref()
                                    .map(|host| shortcuts::from_entries(&host.settings.bindings()))
                                    .unwrap_or_default(),
                            )
                        });
                        let Some((
                            job,
                            busy,
                            retry,
                            operation,
                            op_name,
                            op_phase,
                            current_bindings,
                        )) = snapshot
                        else {
                            continue;
                        };
                        let binding = current_bindings.iter().find(|binding| {
                            binding.id == event.id && binding.binding == event.binding
                        });
                        if binding.is_none() {
                            continue;
                        }
                        // A press is never discarded silently: it either reaches the worker or
                        // publishes why it could not, and a panel press always brings the window
                        // forward so its result is actually visible.
                        let capture = |request: Request| {
                            let request = stamp(request);
                            let silent = request.args["mode"].as_str() == Some("silent");
                            let label = binding
                                .map(|binding| binding.binding.as_str())
                                .unwrap_or("the silent shortcut");
                            if let Err(error) = enqueue(&controller, request) {
                                let error = if silent {
                                    silent_reason(error, label)
                                } else {
                                    error
                                };
                                set(&shared, |view| view["status"] = error.clone().into());
                                if silent {
                                    show_silent_status(
                                        &hotkey_handle,
                                        &error,
                                        osd::OsdKind::Warning,
                                    );
                                } else {
                                    show_status_without_focus(&hotkey_handle);
                                }
                            }
                        };
                        match hotkey_action(
                            job,
                            busy,
                            operation,
                            effective_hotkey_operation_name(op_name.as_deref(), op_phase.as_deref()),
                            retry,
                            binding,
                            &event.id,
                        ) {
                            HotkeyAction::Cancel { job, operation } => {
                                let cancel = Request {
                                    name: "cancel".into(),
                                    job,
                                    args: json!({"operation": operation}),
                                };
                                if enqueue(&controller, cancel).is_err() {
                                    // The operation settled between the state read and the
                                    // enqueue. That race used to swallow the press entirely;
                                    // treat it as a fresh capture instead. The job must be
                                    // re-read: the settled operation may have produced one, and
                                    // a stale zero would be refused as "This review is stale".
                                    let (fresh_job, fresh_retry) = shared
                                        .lock()
                                        .map(|mut state| {
                                            let retry =
                                                take_retry_armed(&mut state.view, now_unix_ms());
                                            (state.view["job"].as_u64().unwrap_or(0), retry)
                                        })
                                        .unwrap_or((0, retry));
                                    if let HotkeyAction::Capture(request) = hotkey_action(
                                        fresh_job,
                                        false,
                                        Value::Null,
                                        None,
                                        fresh_retry,
                                        binding,
                                        &event.id,
                                    ) {
                                        capture(request);
                                    }
                                }
                            }
                            HotkeyAction::CancelAndCapture {
                                job,
                                operation,
                                request,
                            } => {
                                let cancel = Request {
                                    name: "cancel".into(),
                                    job,
                                    args: json!({"operation": operation}),
                                };
                                let pending = (!origin_is_own_window).then(|| stamp(request));
                                match enqueue_cancel_and_queue_capture(
                                    &controller,
                                    cancel,
                                    pending,
                                ) {
                                    Err(_) => {
                                        // The previous operation already settled before cancel
                                        // could attach; re-read settled job/retry state and run
                                        // a fresh capture directly.
                                        if !origin_is_own_window {
                                            let (fresh_job, fresh_retry) = shared
                                                .lock()
                                                .map(|mut state| {
                                                    let retry = take_retry_armed(
                                                        &mut state.view,
                                                        now_unix_ms(),
                                                    );
                                                    (
                                                        state.view["job"].as_u64().unwrap_or(0),
                                                        retry,
                                                    )
                                                })
                                                .unwrap_or((job, retry));
                                            if let HotkeyAction::Capture(fresh_request) =
                                                hotkey_action(
                                                    fresh_job,
                                                    false,
                                                    Value::Null,
                                                    None,
                                                    fresh_retry,
                                                    binding,
                                                    &event.id,
                                                )
                                            {
                                                capture(fresh_request);
                                            }
                                        }
                                    }
                                    Ok(_) if origin_is_own_window => {
                                        show_silent_status(
                                            &hotkey_handle,
                                            "Cancelling current operation.",
                                            osd::OsdKind::Info,
                                        );
                                    }
                                    Ok(capture_notify) => {
                                        if let Some(notify) = capture_notify {
                                            notify.notify_one();
                                        }
                                        show_silent_status(
                                            &hotkey_handle,
                                            "Finishing previous correction. Keep your selection active.",
                                            osd::OsdKind::Info,
                                        );
                                    }
                                }
                            }
                            HotkeyAction::QueueCapture(request) => {
                                if origin_is_own_window {
                                    let error = explain_capture_failure(
                                        &shared,
                                        "refused(own_window)".into(),
                                    );
                                    let silent = request.args["mode"].as_str() == Some("silent");
                                    let label = binding
                                        .map(|binding| binding.binding.as_str())
                                        .unwrap_or("the silent shortcut");
                                    let error = if silent {
                                        silent_reason(error, label)
                                    } else {
                                        error
                                    };
                                    set(&shared, |view| view["status"] = error.clone().into());
                                    if silent {
                                        show_silent_status(
                                            &hotkey_handle,
                                            &error,
                                            osd::OsdKind::Warning,
                                        );
                                    } else {
                                        show_status_without_focus(&hotkey_handle);
                                    }
                                } else {
                                    let capture_notify = if let Ok(mut state) = shared.lock() {
                                        state.pending_rerun = None;
                                        state.pending_capture = Some(stamp(request));
                                        Some(state.capture_notify.clone())
                                    } else {
                                        None
                                    };
                                    if let Some(notify) = capture_notify {
                                        notify.notify_one();
                                    }
                                    show_silent_status(
                                        &hotkey_handle,
                                        "Model loading. Keep your selection active.",
                                        osd::OsdKind::Info,
                                    );
                                }
                            }
                            HotkeyAction::ShowBusy => {
                                let (notice, kind) = busy_notice();
                                show_silent_status(&hotkey_handle, notice, kind);
                            }
                            HotkeyAction::Capture(request) => capture(request),
                        }
                    }
                }
            });
            if verify_run {
                let _ = app.emit("stet://navigate", json!({"view": startup_view}));
            }
            Ok(())
        })
        .build(context)
        .expect("build Stet V2 desktop");
    app.run(move |_app, event| {
        // Clicking the Dock icon or reopening the app from Finder while it is hidden
        // in the menu bar must bring the main window back.
        #[cfg(target_os = "macos")]
        if let tauri::RunEvent::Reopen { .. } = event {
            if let Some(controller) = _app.try_state::<Controller>() {
                set(&controller.shared, |view| {
                    view["windowDismissed"] = false.into()
                });
            }
            show(_app);
        }
        if matches!(
            event,
            tauri::RunEvent::ExitRequested { .. } | tauri::RunEvent::Exit
        ) {
            shutdown_running.store(false, Ordering::Relaxed);
            if let Ok(state) = shutdown_shared.lock() {
                state.cancel.cancel();
                state.native_cancel.cancel();
                if let Some(host) = state.host.as_ref() {
                    host.chat_cancel.cancel();
                }
            }
            shutdown_controller.send_shutdown();
        }
    });
}

#[cfg(test)]
mod download_tests {
    use super::*;

    fn controller() -> (Controller, mpsc::Receiver<Request>) {
        let root = std::env::temp_dir().join(format!(
            "stet-download-host-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let host = Host::open(root, None);
        let (sender, receiver) = mpsc::channel();
        (
            Controller::new(
                Arc::new(Mutex::new(Shared {
                    view: initial_view("review"),
                    host: Some(host),
                    cancel: CancellationToken::new(),
                    native_cancel: Cancellation::default(),
                    native_epochs: None,
                    undo_clear_requested: false,
                    cancelled_by_close: false,
                    pending_capture: None,
                    pending_rerun: None,
                    capture_notify: Arc::new(tokio::sync::Notify::new()),
                    edit_completion: None,
                    idle_touch_requested: false,
                })),
                sender,
            ),
            receiver,
        )
    }

    fn request() -> Request {
        let backend_id = if cfg!(target_os = "macos") {
            stet_v2_desktop::artifact_catalog::BACKEND_MACOS_METAL_ID
        } else {
            stet_v2_desktop::artifact_catalog::BACKEND_CPU_ID
        };
        Request {
            name: "download_start".into(),
            job: 0,
            args: json!({"kind":"backend","id":backend_id}),
        }
    }

    #[test]
    fn download_admission_refuses_busy_loaded_stale_and_unknown_requests_before_queueing() {
        for mode in [
            "busy",
            "loaded",
            "proof",
            "chat",
            "unknown",
            "future-schema",
        ] {
            let (controller, receiver) = controller();
            let mut request = request();
            {
                let mut shared = controller.shared.lock().unwrap();
                match mode {
                    "busy" => shared.view["busy"] = true.into(),
                    "loaded" => shared.view["availability"] = "Ready".into(),
                    "proof" => {
                        shared.view["job"] = 1.into();
                        request.job = 1;
                    }
                    "chat" => shared.host.as_mut().unwrap().chat.busy = true,
                    "future-schema" => {
                        let root = shared.host.as_ref().unwrap().root.clone();
                        std::fs::write(
                            root.join(settings_store::DOCUMENT),
                            b"{\"schema\":999,\"future\":true}",
                        )
                        .unwrap();
                        shared.host = Some(Host::open(root, None));
                    }
                    _ => request.args["id"] = "not-in-catalog".into(),
                }
            }
            assert!(enqueue(&controller, request).is_err(), "{mode}");
            assert!(receiver.try_recv().is_err());
            assert!(
                !controller
                    .shared
                    .lock()
                    .unwrap()
                    .host
                    .as_ref()
                    .unwrap()
                    .root
                    .join("downloads")
                    .exists()
            );
        }
    }

    #[test]
    fn download_uses_the_current_operation_for_cancellation() {
        let (controller, receiver) = controller();
        enqueue(&controller, request()).unwrap();
        assert_eq!(receiver.try_recv().unwrap().name, "download_start");
        assert!(
            enqueue(
                &controller,
                Request {
                    name: "cancel".into(),
                    job: 0,
                    args: json!({"operation":0})
                }
            )
            .is_err()
        );
        assert!(!controller.shared.lock().unwrap().cancel.is_cancelled());
        enqueue(
            &controller,
            Request {
                name: "cancel".into(),
                job: 0,
                args: json!({"operation":1}),
            },
        )
        .unwrap();
        assert!(controller.shared.lock().unwrap().cancel.is_cancelled());
    }

    #[test]
    fn cancellation_preserves_the_old_model_and_successful_selection_survives_restart() {
        let (controller, _) = controller();
        let mut shared = controller.shared.lock().unwrap();
        let host = shared.host.as_mut().unwrap();
        let old = host.root.join("old.gguf");
        let new = host.root.join("new.gguf");
        std::fs::create_dir_all(&host.root).unwrap();
        std::fs::write(&old, b"old-local-file").unwrap();
        std::fs::write(&new, b"verified-file-fixture").unwrap();
        host.settings.set_correction_path(&old).unwrap();
        let choice = downloads::DownloadChoice::from_id(
            "model",
            stet_v2_desktop::artifact_catalog::STETLM_Q4_MODEL_ID,
        )
        .unwrap();
        let cancel = CancellationToken::new();
        cancel.cancel();
        assert!(save_download_selection(host, choice, &new, &cancel).is_err());
        assert_eq!(host.settings.correction_path().as_deref(), old.to_str());
        save_download_selection(host, choice, &new, &CancellationToken::new()).unwrap();
        let reopened = Host::open(host.root.clone(), None);
        assert_eq!(reopened.settings.correction_path().as_deref(), new.to_str());
        assert_eq!(std::fs::read(old).unwrap(), b"old-local-file");
    }
}

#[cfg(test)]
mod routing_tests {
    use super::*;

    /// Literal action names the page passes to `send(...)`. Dynamic call sites are not
    /// included, so this is a floor on coverage, not a proof of every path.
    fn actions_the_page_sends() -> Vec<&'static str> {
        const APP: &str = include_str!("../web/app.js");
        let mut names = Vec::new();
        let mut rest = APP;
        while let Some(index) = rest.find("send(\"") {
            let after = &rest[index + "send(\"".len()..];
            match after.find('"') {
                Some(end) => names.push(&after[..end]),
                None => break,
            }
            rest = after;
        }
        names.sort_unstable();
        names.dedup();
        names
    }

    #[test]
    fn download_start_reaches_the_worker_queue() {
        assert!(is_queued_action("download_start"));
        assert!(!is_queued_action("download"));
        assert!(
            !is_queued_action("settings_set"),
            "surface actions take their own path"
        );
    }

    #[test]
    fn every_action_the_page_sends_reaches_a_route() {
        let names = actions_the_page_sends();
        assert!(
            names.len() >= 40,
            "the parser found only {} actions, so it is no longer reading the page",
            names.len()
        );
        let unrouted = names
            .into_iter()
            .filter(|name| !is_queued_action(name) && !Host::is_surface_action(name))
            .collect::<Vec<_>>();
        assert!(
            unrouted.is_empty(),
            "the page sends actions with no native route: {unrouted:?}"
        );
    }
}

#[cfg(test)]
mod startup_dispatch_tests {
    use super::*;

    #[test]
    fn settings_and_tray_dispatch_startup_through_the_verified_path() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let mut host = Host::open(
            std::env::temp_dir().join(format!("stet-startup-dispatch-{stamp}")),
            None,
        );
        let mut view = json!({});
        for enabled in [true, false] {
            let calls = std::cell::Cell::new(0);
            dispatch_surface_action(
                &mut host,
                &mut view,
                "settings_set",
                &json!({"path":"general.startup_requested","value":enabled}),
                |_, value| {
                    assert_eq!(value, enabled);
                    calls.set(calls.get() + 1);
                    Ok(())
                },
                |_, _| panic!("replace handler should not run for toggle"),
            )
            .unwrap();
            assert_eq!(calls.get(), 1);
        }
        let replace_calls = std::cell::Cell::new(0);
        dispatch_surface_action(
            &mut host,
            &mut view,
            "startup_replace",
            &json!({"expected":"foreign command"}),
            |_, _| panic!("toggle handler should not run for replace"),
            |_, expected| {
                assert_eq!(expected, "foreign command");
                replace_calls.set(replace_calls.get() + 1);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(replace_calls.get(), 1);
        assert!(
            dispatch_surface_action(
                &mut host,
                &mut view,
                "startup_replace",
                &json!({"expected":""}),
                |_, _| panic!("toggle handler should not run"),
                |_, _| panic!("empty expected must be rejected"),
            )
            .is_err()
        );
        assert!(
            dispatch_surface_action(
                &mut host,
                &mut view,
                "settings_set",
                &json!({"path":"general.startup_requested","value":"true"}),
                |_, _| panic!("invalid value reached registry"),
                |_, _| panic!("replace handler should not run"),
            )
            .is_err()
        );
        dispatch_surface_action(
            &mut host,
            &mut view,
            "settings_set",
            &json!({"path":"general.show_welcome","value":false}),
            |_, _| panic!("ordinary setting reached registry"),
            |_, _| panic!("replace handler should not run"),
        )
        .unwrap();
        assert_eq!(host.settings.boolean("general.show_welcome"), Some(false));
    }
}

#[cfg(test)]
mod window_tests {
    use super::{
        center_position_in_work_area, fit_to_work_area, mark_start_in_tray, usable_work_area,
    };

    #[test]
    fn a_login_launch_starts_dismissed_so_model_autoload_cannot_raise_the_window() {
        let mut view = serde_json::json!({"windowDismissed": false});
        mark_start_in_tray(&mut view, true);
        assert_eq!(view["windowDismissed"], true);
        let mut interactive = serde_json::json!({"windowDismissed": false});
        mark_start_in_tray(&mut interactive, false);
        assert_eq!(interactive["windowDismissed"], false);
    }

    const DESIRED: (f64, f64) = (760.0, 560.0);
    const MIN: (f64, f64) = (620.0, 480.0);

    #[test]
    fn a_work_area_that_fits_keeps_the_configured_window_size() {
        assert_eq!(
            fit_to_work_area(DESIRED, MIN, (2560.0, 1392.0)),
            (760.0, 560.0)
        );
        assert_eq!(
            fit_to_work_area(DESIRED, MIN, (1706.0, 912.0)),
            (760.0, 560.0)
        );
    }

    #[test]
    fn a_shorter_work_area_shrinks_the_window_but_not_below_the_minimum() {
        assert_eq!(
            fit_to_work_area(DESIRED, MIN, (911.0, 480.0)),
            (760.0, 480.0)
        );
    }

    #[test]
    fn a_work_area_below_the_minimum_wins_over_the_minimum() {
        assert_eq!(
            fit_to_work_area(DESIRED, MIN, (640.0, 400.0)),
            (640.0, 400.0)
        );
    }

    #[test]
    fn an_unusable_work_area_reading_keeps_the_minimum_window() {
        assert_eq!(fit_to_work_area(DESIRED, MIN, (0.0, f64::NAN)), MIN);
    }

    #[test]
    fn the_decorated_frame_never_pushes_the_window_past_the_work_area() {
        for work in [(911.0, 485.0), (1024.0, 560.0), (2560.0, 1392.0)] {
            for frame in [(16.0, 39.0), (0.0, 0.0), (32.0, 78.0)] {
                let (width, height) = fit_to_work_area(DESIRED, MIN, usable_work_area(work, frame));
                assert!(width + frame.0 <= work.0 + f64::EPSILON);
                assert!(height + frame.1 <= work.1 + f64::EPSILON);
            }
        }
    }

    #[test]
    fn center_position_handles_secondary_monitors_and_dpi_scaling() {
        // Secondary monitor to the left (negative origin) at 100% scale.
        assert_eq!(
            center_position_in_work_area((-1920, 0), (1920, 1040), 1.0, DESIRED),
            (-1920 + (1920 - 760) / 2, (1040 - 560) / 2)
        );
        // Secondary monitor to the right at 150% scale (760x560 logical -> 1140x840 physical).
        assert_eq!(
            center_position_in_work_area((2560, 0), (3840, 2100), 1.5, DESIRED),
            (2560 + (3840 - 1140) / 2, (2100 - 840) / 2)
        );
        // Small work area clamps cleanly to origin instead of overflowing negative.
        assert_eq!(
            center_position_in_work_area((1920, 100), (600, 400), 1.0, DESIRED),
            (1920, 100)
        );
    }
}

#[cfg(test)]
mod operation_tests {
    use super::*;

    #[test]
    fn each_line_recovery_is_only_admitted_for_a_current_ready_layout_refusal() {
        for mode in [
            "ready",
            "wrong-code",
            "stale-refusal",
            "single-line",
            "not-ready",
        ] {
            let (controller, receiver) = fixture(initial_view("review"));
            set(&controller.shared, |view| {
                view["job"] = json!(17);
                view["availability"] = json!(if mode == "not-ready" {
                    "Error"
                } else {
                    "Ready"
                });
                view["original"] = json!(if mode == "single-line" {
                    "I recieved."
                } else {
                    "I recieved.\nIt arived."
                });
                view["rejected"] = json!({"job":if mode == "stale-refusal" { 16 } else { 17 },
                    "code":if mode == "wrong-code" { "admission_marker_mismatch" } else { "admission_layout_mismatch" }});
            });
            let result = enqueue(
                &controller,
                Request {
                    name: "correct_each_line".into(),
                    job: 17,
                    args: json!({}),
                },
            );
            assert_eq!(result.is_ok(), mode == "ready", "{mode}");
            assert_eq!(receiver.try_recv().is_ok(), mode == "ready", "{mode}");
        }
    }

    #[test]
    fn project_links_are_fixed_targets_and_reject_arbitrary_urls() {
        assert_eq!(
            project_link("support").unwrap(),
            "https://ko-fi.com/amrzriek"
        );
        assert_eq!(
            project_link("releases").unwrap(),
            "https://github.com/AmrZriek/Stet/releases/latest"
        );
        for target in [
            "https://example.test",
            "file:///C:/Windows",
            "support --flag",
            "",
        ] {
            assert!(project_link(target).is_err());
        }
    }

    #[test]
    fn an_unsupported_architecture_reports_a_different_recovery_than_retrying_a_crash() {
        let error = EngineError::UnsupportedArchitecture { exit_code: 1 };
        assert_eq!(engine_code(&error), "unsupported_model_architecture");
        let reason = engine_reason(&error);
        assert!(reason.contains("newer llama.cpp"));
        assert!(reason.contains("will not fix it"));
        assert_ne!(engine_code(&error), engine_code(&EngineError::Exited(1)));
    }
    use stet_v2_engine::BackendDevice;

    #[test]
    fn undo_enqueue_uses_the_native_monotonic_expiry_clock() {
        for expired in [false, true] {
            let (controller, receiver) = fixture(initial_view("review"));
            let now = stet_v2_native::monotonic_ms();
            set(&controller.shared, |view| {
                view["job"] = json!(17);
                view["revision"] = json!(2);
                view["undoAvailable"] = json!(true);
                view["undoExpiresAt"] = json!(if expired {
                    now.saturating_sub(1)
                } else {
                    now.saturating_add(5 * 60 * 1000)
                });
            });
            let result = enqueue(
                &controller,
                Request {
                    name: "undo".into(),
                    job: 17,
                    args: json!({"revision":2}),
                },
            );
            if expired {
                assert!(result.unwrap_err().contains("No live undo"));
                assert_eq!(
                    controller.shared.lock().unwrap().view["undoCopyOriginal"],
                    true
                );
            } else {
                result.expect("a newly verified native undo grant must remain live");
                assert_eq!(receiver.try_recv().unwrap().name, "undo");
                assert_eq!(
                    controller.shared.lock().unwrap().view["undoAvailable"],
                    true
                );
            }
        }
    }

    #[test]
    fn panel_capture_selects_review_but_silent_capture_keeps_the_current_view() {
        for previous in ["settings.models", "welcome", "chat", "history", "about"] {
            for silent in [false, true] {
                let (controller, _) = fixture(initial_view(previous));
                let root = std::env::temp_dir().join(format!(
                    "stet-capture-view-{}-{}-{}",
                    std::process::id(),
                    previous,
                    silent
                ));
                let mut host = Host::open(root, Some(previous.into()));
                host.view = previous.into();
                controller.shared.lock().unwrap().host = Some(host);
                set(&controller.shared, |view| {
                    view["job"] = json!(17);
                    view["original"] = json!("The captured original.");
                });
                let target = capture_view(&controller.shared, silent);
                assert_eq!(target, if silent { None } else { Some("review") });
                let state = controller.shared.lock().unwrap();
                let expected = if silent { previous } else { "review" };
                assert_eq!(state.view["view"], expected);
                assert_eq!(state.host.as_ref().unwrap().view, expected);
                assert_eq!(state.view["job"], 17);
                assert_eq!(state.view["original"], "The captured original.");
            }
        }
    }

    #[test]
    fn every_panel_capture_press_answers_on_review() {
        // A press that retries a replacement or one that must load the model first is still a
        // capture press: it selects Review, so a refusal or a slow load cannot leave the window
        // showing the settings page the owner last opened.
        for name in ["capture", "retry_capture", "load_on_capture"] {
            assert!(capture_operation(name), "{name} captures text");
            for previous in ["settings.models", "chat", "history", "about"] {
                let (controller, _) = fixture(initial_view(previous));
                let root = std::env::temp_dir().join(format!(
                    "stet-capture-press-{}-{}-{}",
                    std::process::id(),
                    name,
                    previous
                ));
                let mut host = Host::open(root, Some(previous.into()));
                host.view = previous.into();
                controller.shared.lock().unwrap().host = Some(host);
                // What the worker does when it accepts the press, minus the app handle that
                // emits the navigation.
                assert_eq!(capture_view(&controller.shared, false), Some("review"));
                let state = controller.shared.lock().unwrap();
                assert_eq!(state.view["view"], "review", "{name} from {previous}");
                assert_eq!(state.host.as_ref().unwrap().view, "review");
            }
        }
        for name in ["load", "model_restart", "rerun", "edit", "shutdown"] {
            assert!(!capture_operation(name), "{name} is not a capture press");
        }
    }

    #[test]
    fn a_fresh_load_after_cancel_has_a_fresh_cancellation_latch() {
        for name in ["load", "model_restart"] {
            let (controller, receiver) = fixture(initial_view("settings.models"));
            let request = || Request {
                name: name.into(),
                job: 0,
                args: json!({}),
            };
            enqueue(&controller, request()).unwrap();
            receiver.recv().unwrap();
            enqueue(
                &controller,
                Request {
                    name: "cancel".into(),
                    job: 0,
                    args: json!({"operation": 1}),
                },
            )
            .unwrap();
            set(&controller.shared, |view| view["busy"] = false.into());
            model_phase(&controller.shared, "Unloaded", "Cancelled");
            enqueue(&controller, request()).unwrap();
            model_phase(
                &controller.shared,
                "Loading",
                "Loading; Cancel is available",
            );
            let state = controller.shared.lock().unwrap();
            assert_eq!(state.view["cancelled"], false, "{name}");
            assert!(!state.cancel.is_cancelled());
        }
    }

    #[test]
    fn worker_stop_during_load_settles_the_model_surfaces() {
        let (controller, _) = fixture(initial_view("settings.models"));
        model_phase(
            &controller.shared,
            "Loading",
            "Loading; Cancel is available",
        );
        set(&controller.shared, |view| view["busy"] = true.into());
        drop(WorkerGuard(Some(controller.shared.clone())));
        publish(&controller.shared, None);
        let state = controller.shared.lock().unwrap();
        assert_eq!(state.view["workerAlive"], false);
        assert_eq!(state.view["workerStopped"], true);
        assert_eq!(state.view["busy"], false);
        assert_eq!(state.view["availability"], "Error");
        assert!(
            state.view["modelStatus"]
                .as_str()
                .unwrap()
                .contains("next action starts a fresh worker")
        );
    }

    #[test]
    fn worker_stop_during_chat_releases_chat_and_allows_a_new_operation() {
        let (controller, _) = fixture(initial_view("chat"));
        let root = std::env::temp_dir().join(format!(
            "stet-worker-chat-stop-{}-{}",
            std::process::id(),
            now_ms()
        ));
        let mut host = Host::open(root, None);
        host.chat.push_user("Keep this question").unwrap();
        host.chat.begin().unwrap();
        host.chat.stream = "partial response".into();
        controller.shared.lock().unwrap().host = Some(host);
        drop(WorkerGuard(Some(controller.shared.clone())));
        {
            let state = controller.shared.lock().unwrap();
            let chat = &state.host.as_ref().unwrap().chat;
            assert!(!chat.busy, "a stopped worker cannot still be answering");
            assert!(chat.stream.is_empty());
            assert_eq!(chat.messages[0]["text"], "Keep this question");
            assert_eq!(state.view["chat"]["busy"], false);
            assert_eq!(state.view["chat"]["stream"], "");
            assert!(
                chat.error
                    .as_deref()
                    .is_some_and(|error| error.contains("stopped"))
            );
        }
        let (spawned_tx, spawned_rx) = mpsc::channel();
        controller.attach_spawner(Arc::new(move |receiver| {
            spawned_tx.send(receiver).unwrap();
        }));
        enqueue(
            &controller,
            Request {
                name: "load".into(),
                job: 0,
                args: Value::Null,
            },
        )
        .expect("a new operation can start after the interrupted chat");
        assert_eq!(spawned_rx.recv().unwrap().recv().unwrap().name, "load");
    }

    #[test]
    fn worker_stop_during_download_reports_interruption() {
        for (previous, expected) in [
            ("starting", "error"),
            ("downloading", "error"),
            ("extracting", "error"),
            ("verified", "error"),
            ("complete", "complete"),
        ] {
            let (controller, _) = fixture(initial_view("settings.models"));
            let root = std::env::temp_dir().join(format!(
                "stet-worker-download-stop-{}-{}-{previous}",
                std::process::id(),
                now_ms()
            ));
            let mut host = Host::open(root, None);
            host.download.status = previous;
            host.download.name = "server.zip".into();
            {
                let mut state = controller.shared.lock().unwrap();
                state.host = Some(host);
                state.view["busy"] = true.into();
                state.view["operationName"] = "download_start".into();
            }
            drop(WorkerGuard(Some(controller.shared.clone())));
            let state = controller.shared.lock().unwrap();
            assert_eq!(state.view["busy"], false);
            assert_eq!(state.view["download"]["status"], expected);
            if expected == "error" {
                assert!(
                    state.view["download"]["error"]
                        .as_str()
                        .unwrap()
                        .contains("stopped")
                );
            }
        }
    }

    struct TempDirGuard(PathBuf);
    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            if self.0.exists() {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
    }

    #[test]
    fn active_engine_failures_retain_typed_reasons_without_content_logging() {
        let (controller, _) = fixture(initial_view("review"));
        let root = std::env::temp_dir().join(format!(
            "stet-active-errors-{}-{}",
            std::process::id(),
            now_ms()
        ));
        let _guard = TempDirGuard(root.clone());
        controller.shared.lock().unwrap().host = Some(Host::open(root.clone(), None));
        for (event, error) in [
            ("correction_failed", EngineError::Protocol),
            ("chat_failed", EngineError::Http),
            ("chat_load_failed", EngineError::Exited(23)),
        ] {
            let reason = reported_engine_reason(&controller.shared, event, &error);
            assert!(!reason.is_empty());
        }
        // Content logging is on by default now, so this turns it off explicitly: the point is
        // that a typed failure still reaches the routine event log without it.
        if let Some(host) = controller.shared.lock().unwrap().host.as_mut() {
            host.set_diagnostic_recording(false).unwrap();
        }
        drop(controller);
        let reopened = Host::open(root.clone(), None);
        assert!(!reopened.diagnostics.is_enabled());
        let log = std::fs::read_to_string(root.join("logs/events.jsonl"))
            .expect("typed active failures must persist");
        let events: Vec<Value> = log
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        for (event, reason) in [
            ("correction_failed", "protocol"),
            ("chat_failed", "http"),
            ("chat_load_failed", "server_exited"),
        ] {
            assert!(
                events
                    .iter()
                    .any(|entry| entry["event"] == event && entry["reason"] == reason)
            );
        }
    }

    #[test]
    fn refused_replace_is_logged_by_default_before_it_reaches_the_worker() {
        let (controller, receiver) = fixture(initial_view("review"));
        let root = std::env::temp_dir().join(format!(
            "stet-request-refusal-{}-{}",
            std::process::id(),
            now_ms()
        ));
        let mut host = Host::open(root.clone(), None);
        host.set_diagnostic_recording(false).unwrap();
        controller.shared.lock().unwrap().host = Some(host);
        set(&controller.shared, |view| {
            view["job"] = 7.into();
            view["revision"] = 9.into();
        });
        assert!(
            enqueue(
                &controller,
                Request {
                    name: "replace".into(),
                    job: 7,
                    args: json!({"revision":9})
                }
            )
            .is_err()
        );
        assert!(receiver.try_recv().is_err());
        drop(controller);
        let reopened = Host::open(root.clone(), None);
        assert!(!reopened.diagnostics.is_enabled());
        let log = std::fs::read_to_string(root.join("logs/events.jsonl"))
            .expect("refusal must survive closing the app without content logging");
        let events: Vec<Value> = log
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let event = events
            .iter()
            .find(|e| e["event"] == "request_refused")
            .expect("request refusal event");
        assert_eq!(event["reason"], "no_eligible_correction");
        assert_eq!(event["counts"]["job"], 7);
        assert_eq!(event["counts"]["revision"], 9);
    }

    #[test]
    fn an_admission_refusal_persists_its_typed_subtype() {
        let (controller, _) = fixture(initial_view("review"));
        let root = std::env::temp_dir().join(format!(
            "stet-admission-code-{}-{}",
            std::process::id(),
            now_ms()
        ));
        controller.shared.lock().unwrap().host = Some(Host::open(root.clone(), None));
        let cases = [
            (ProtectionError::MarkerMismatch, "admission_marker_mismatch"),
            (ProtectionError::LayoutMismatch, "admission_layout_mismatch"),
            (ProtectionError::SyntaxMismatch, "admission_syntax_mismatch"),
        ];
        for (subtype, code) in &cases {
            let error = EngineError::Admission(CorrectionError::Protection(subtype.clone()));
            let reason = reported_engine_reason(&controller.shared, "correction_failed", &error);
            assert!(!reason.is_empty());
            assert!(reason.contains("original is retained"), "{reason}");
            if matches!(subtype, ProtectionError::LayoutMismatch) {
                assert!(reason.contains("line breaks"), "{reason}");
            }
            assert!(
                !reason.contains(code),
                "the code stays in the log, not the prose"
            );
        }
        drop(controller);
        let log = std::fs::read_to_string(root.join("logs/events.jsonl"))
            .expect("an admission refusal must persist a typed reason");
        let events: Vec<Value> = log
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        for (_, code) in &cases {
            assert!(
                events
                    .iter()
                    .any(|entry| entry["event"] == "correction_failed" && entry["reason"] == *code),
                "the routine log must persist {code}"
            );
        }
    }

    #[test]
    fn a_rejected_output_is_explained_but_never_eligible() {
        let (controller, _) = fixture(initial_view("review"));
        set(&controller.shared, |view| {
            view["job"] = 7.into();
            view["original"] = "Text the owner captured.".into();
            view["eligible"] = true.into();
        });
        record_rejected(
            &controller.shared,
            7,
            "admission_marker_mismatch",
            "The model's output was rejected: it changed protected text.",
            "Provisional text the model produced.",
        );
        {
            let state = controller.shared.lock().unwrap();
            let rejected = &state.view["rejected"];
            assert_eq!(rejected["job"], 7);
            assert_eq!(rejected["code"], "admission_marker_mismatch");
            assert!(rejected["reason"].as_str().unwrap().contains("rejected"));
            assert!(rejected["text"].as_str().unwrap().contains("Provisional"));
            // Display only: the refusal restores the original state, not an admitted proof.
            assert_eq!(state.view["corrected"], Value::Null);
            assert_eq!(state.view["eligible"], false);
        }
        clear_rejected(&controller.shared);
        let state = controller.shared.lock().unwrap();
        assert_eq!(state.view["rejected"], Value::Null);
        assert_eq!(state.view["eligible"], false);
    }

    #[test]
    fn a_refusal_names_an_answer_written_instead_of_a_correction() {
        let original = "i need you loading the impeccable and taste skill to come up with drafts for new designs that fit the design language ".repeat(6);
        let layout =
            EngineError::Admission(CorrectionError::Protection(ProtectionError::LayoutMismatch));
        // A correction of the same length never gains the sentence, even when the layout is
        // refused: that is a reflow, not an answer.
        let correction = original.to_uppercase();
        let reason = name_answer_instead_of_correction(
            engine_reason(&layout),
            &layout,
            &original,
            &correction,
        );
        assert!(!reason.contains("answered the text"), "{reason}");
        // An answer of about three times the selection does.
        let answer = format!("Here is the corrected version:\n\n{}", original.repeat(3));
        let reason =
            name_answer_instead_of_correction(engine_reason(&layout), &layout, &original, &answer);
        assert!(reason.contains("about 3 times as much"), "{reason}");
        assert!(
            reason.contains("answered the text instead of correcting it"),
            "{reason}"
        );
        // The cause leads and the reason's own advice stays last, so the sentence offers one
        // next action instead of two competing ones.
        assert!(
            reason.starts_with("The model wrote about 3 times as much text"),
            "{reason}"
        );
        assert!(reason.ends_with("correct a smaller selection."), "{reason}");
        // Transport failures are not admission refusals and never carry the sentence.
        let cancelled = EngineError::Cancelled;
        let reason = name_answer_instead_of_correction(
            engine_reason(&cancelled),
            &cancelled,
            &original,
            &answer,
        );
        assert!(!reason.contains("answered the text"), "{reason}");
    }

    #[test]
    fn a_refusal_names_leaked_prompt_markers_or_reasoning_notes() {
        let original = "I think there is an issue with the shortcut refusing to work.";
        let layout =
            EngineError::Admission(CorrectionError::Protection(ProtectionError::LayoutMismatch));
        for leaked in [
            "I think there is an issue.\nSTET_CONTENT_0_BEGIN\nI think there is an issue.",
            "<think>\nLet me check the grammar.\n</think>\nI think there is an issue.",
            "I think there is an issue.\nWait, the content is:\nI think there is an issue.",
            "I think there is an issue.\n(Note: I fixed the punctuation.)",
        ] {
            let reason = name_answer_instead_of_correction(
                engine_reason(&layout),
                &layout,
                original,
                leaked,
            );
            assert!(
                reason.contains("leaked internal prompt markers or reasoning notes"),
                "{reason}"
            );
            assert!(reason.contains("hybrid-reasoning models"), "{reason}");
        }
    }

    #[test]
    fn silent_hotkey_queues_during_model_load_instead_of_cancelling() {
        let action = hotkey_action(
            7,
            true,
            json!("Loading model"),
            Some("load_on_capture"),
            false,
            None,
            "silent",
        );
        assert!(matches!(action, HotkeyAction::QueueCapture(_)));
        let active_capture = hotkey_action(
            7,
            true,
            json!("Correcting"),
            Some("capture"),
            false,
            None,
            "silent",
        );
        assert!(matches!(active_capture, HotkeyAction::Cancel { .. }));
    }

    #[test]
    fn is_chunk_noop_handles_few_shot_and_notes_chunks() {
        let few_shot = json!({
            "messages": [
                {"role": "system", "content": "sys"},
                {"role": "user", "content": "{\"draft\": \"example typo\"}"},
                {"role": "assistant", "content": "{\"corrected\": \"example fixed\"}"},
                {"role": "user", "content": "{\"draft\": \"Already clean.\"}"}
            ],
            "raw_output": "{\"corrected\":\"Already clean.\"}"
        });
        assert!(is_chunk_noop(&few_shot));
        let notes_same = json!({
            "messages": [
                {"role": "system", "content": "sys"},
                {"role": "user", "content": "{\"source_prose\": \"- Item one\"}"}
            ],
            "raw_output": "{\"notes\":\"- Item one\"}"
        });
        assert!(is_chunk_noop(&notes_same));
        let discarded = json!({
            "discarded": true,
            "messages": [
                {"role": "system", "content": "sys"},
                {"role": "user", "content": "{\"draft\": \"Already clean.\"}"}
            ],
            "raw_output": "{\"corrected\":\"Already clean.\"}"
        });
        assert!(!is_chunk_noop(&discarded));
    }

    #[test]
    fn review_defers_idle_release_only_while_unapplied_and_visible() {
        assert!(review_defers_idle_release(true, false, true, false));
        assert!(!review_defers_idle_release(false, false, true, false));
        // Applied review (after Replace) must not pin the model in VRAM.
        assert!(!review_defers_idle_release(true, true, true, false));
        assert!(!review_defers_idle_release(true, true, false, true));
        // Hidden or dismissed window must not pin the model in VRAM.
        assert!(!review_defers_idle_release(true, false, false, false));
        assert!(!review_defers_idle_release(true, false, true, true));
        assert!(!review_defers_idle_release(true, false, false, true));
    }

    #[test]
    fn correction_uses_restart_the_idle_period_including_replace() {
        let now = std::time::Instant::now();
        let policy = lifecycle::Policy::new(false, 30);
        for operation in [
            "capture",
            "retry_capture",
            "rerun",
            "correct_each_line",
            "replace",
            "load",
            "load_on_capture",
            "model_restart",
        ] {
            assert!(
                correction_use_restarts_idle(operation),
                "{operation} must restart the correction idle period"
            );
        }
        assert!(!correction_use_restarts_idle("settings_set"));
        assert!(!correction_use_restarts_idle("discard"));

        // A Replace after a long review restarts the full 30-second period, not the
        // remainder of the capture's clock.
        let mut clock = None;
        arm_clock_at(&mut clock, Some(policy), now);
        let replaced = now + std::time::Duration::from_secs(25);
        arm_clock_at(&mut clock, Some(policy), replaced);
        let clock = clock.expect("clock armed");
        assert!(!lifecycle::release_due(
            &clock,
            replaced + std::time::Duration::from_secs(29),
            false,
            false
        ));
        assert!(lifecycle::release_due(
            &clock,
            replaced + std::time::Duration::from_secs(30),
            false,
            false
        ));
    }

    #[test]
    fn a_short_selection_never_gains_the_answer_sentence() {
        // Below 200 non-whitespace characters the ratio is noise: a one-word notice has no
        // room to be an answer.
        assert_eq!(
            answer_multiple(
                "teh package arrived",
                "Here is the corrected version: the package arrived"
            ),
            None
        );
        assert_eq!(
            answer_multiple(&"word ".repeat(100), &"note ".repeat(250)),
            Some(3)
        );
    }

    #[test]
    fn admission_reasons_are_owner_readable_and_never_expose_internal_enums() {
        let subtypes = [
            CorrectionError::Protection(ProtectionError::MarkerMismatch),
            CorrectionError::Protection(ProtectionError::LayoutMismatch),
            CorrectionError::Protection(ProtectionError::SyntaxMismatch),
            CorrectionError::Protection(ProtectionError::EmptyOutput),
            CorrectionError::Protection(ProtectionError::UnsupportedSyntax),
            CorrectionError::IncompleteOutput,
            CorrectionError::ProtocolFailure,
            CorrectionError::StaleResult,
            CorrectionError::Cancelled,
            CorrectionError::AlreadyAttempted,
            CorrectionError::NotComplete,
            CorrectionError::OutputLengthAnomaly,
        ];
        for subtype in subtypes {
            let reason = engine_reason(&EngineError::Admission(subtype.clone()));
            assert!(!reason.contains("Admission("), "{reason}");
            assert!(!reason.contains("Protection("), "{reason}");
            assert!(reason.contains("original is retained"), "{reason}");
            if matches!(
                subtype,
                CorrectionError::Protection(ProtectionError::LayoutMismatch)
            ) {
                assert!(reason.contains("line breaks"), "{reason}");
                assert!(reason.contains("different model"), "{reason}");
            } else {
                assert!(reason.contains("Rerun"), "{reason}");
            }
        }
    }

    #[test]
    fn cancelled_model_operations_publish_recovery_without_a_false_correction_failure() {
        for operation in ["load", "load_on_capture", "model_restart"] {
            let (controller, _) = fixture(initial_view("settings.models"));
            set(&controller.shared, |view| {
                view["cancelled"] = true.into();
                view["availability"] = "Unloaded".into();
                view["lastFailure"] = json!({"operation": "earlier", "reason": "stale"});
            });
            settle_failure(
                &controller.shared,
                operation,
                "Model load failed: cancellation before replacement; rerun the original.".into(),
                true,
            );
            let state = controller.shared.lock().unwrap();
            assert_eq!(
                state.view["status"], "Model loading cancelled. Load the model to try again.",
                "{operation}"
            );
            assert_eq!(state.view["lastFailure"], Value::Null, "{operation}");
            assert_eq!(state.view["modelStatus"], state.view["status"]);
            assert_eq!(state.view["eligible"], false);
        }
    }

    #[test]
    fn a_real_load_error_survives_a_late_cancel_request() {
        for cancelled in [false, true] {
            let (controller, _) = fixture(initial_view("settings.models"));
            set(&controller.shared, |view| {
                view["availability"] = "Error".into();
                view["modelState"] = "Error".into();
                view["cancelled"] = cancelled.into();
            });
            settle_failure(
                &controller.shared,
                "load",
                "The local server did not start.".into(),
                false,
            );
            let state = controller.shared.lock().unwrap();
            assert_eq!(
                state.view["lastFailure"]["reason"], "The local server did not start.",
                "cancelled={cancelled}"
            );
            assert_eq!(state.view["lastFailure"]["operation"], "model_load");
        }
    }

    #[test]
    fn a_failed_operation_publishes_one_explainable_record_for_every_surface() {
        let (controller, _) = fixture(initial_view("review"));
        set(&controller.shared, |view| {
            view["job"] = 7.into();
            view["availability"] = "Ready".into();
            view["modelStatus"] =
                "Model ready. Select text in your editor and press your review shortcut.".into();
            view["busy"] = true.into();
            view["operationPhase"] = "Correcting".into();
        });
        settle_failure(
            &controller.shared,
            "capture",
            "The model's output was rejected: it changed protected text.".into(),
            false,
        );
        let state = controller.shared.lock().unwrap();
        assert_eq!(state.view["lastFailure"]["operation"], "capture");
        assert!(
            state.view["lastFailure"]["reason"]
                .as_str()
                .unwrap()
                .contains("rejected")
        );
        assert_eq!(
            state.view["status"],
            "Capture failed \u{2014} nothing was corrected."
        );
        assert_eq!(state.view["eligible"], false);
        // A model fact must not keep instructing the owner after the failure.
        assert_eq!(state.view["modelStatus"], "Model ready.");
    }

    #[test]
    fn a_failed_replace_keeps_its_real_reason_in_the_status_line() {
        // A failed Replace still has its correction on screen, so the Review banner is absent
        // and the status line is the only place the cause can appear.
        let (controller, _) = fixture(initial_view("review"));
        set(&controller.shared, |view| {
            view["job"] = 9.into();
            view["corrected"] = "The corrected text.".into();
            view["busy"] = true.into();
        });
        settle_failure(
            &controller.shared,
            "replace",
            "The editor text changed since the capture, so nothing was replaced.".into(),
            false,
        );
        let state = controller.shared.lock().unwrap();
        assert_eq!(
            state.view["status"],
            "The editor text changed since the capture, so nothing was replaced."
        );
        assert_eq!(state.view["lastFailure"]["operation"], "replace");
    }

    #[test]
    fn every_capture_refusal_becomes_actionable_prose_and_a_short_card_line() {
        let cases = [
            ("own_window", Some(50033), Some(0x8000_4002)),
            ("target_lost", None, None),
            ("timeout", Some(50000), None),
            ("unsupported", Some(50033), Some(0x8000_4002)),
            ("unsupported_clipboard_format", None, None),
            ("known_empty", None, None),
            ("protected", None, None),
            ("multiple_ranges", Some(50034), None),
            ("ambiguous", None, None),
            ("denied", None, Some(0x8007_0005)),
            ("elevated", None, None),
            ("terminal", None, None),
            ("truncated", None, None),
            ("keys_held", None, None),
            ("focus_lost", None, None),
            ("target_mismatch", None, None),
            ("stale_original", None, None),
            ("hung_broker", None, None),
            ("sidecar_timeout", None, None),
            ("helper_unavailable", None, None),
            ("future_code", None, None),
        ];
        let mut leads = std::collections::BTreeSet::new();
        for (code, control_type, hresult) in cases {
            let mut raw = format!("refused({code}) during capture");
            if let Some(control_type) = control_type {
                raw.push_str(&format!("; UIA control type {control_type}"));
            }
            if let Some(hresult) = hresult {
                raw.push_str(&format!("; HRESULT {hresult:#010x}"));
            }
            let refusal = parse_refusal(&raw).expect(code);
            assert_eq!(refusal.code, code);
            assert_eq!(refusal.control_type, control_type, "{code}");
            assert_eq!(refusal.hresult, hresult, "{code}");
            let reason = capture_reason(&refusal);
            assert!(!reason.contains("refused("), "{reason}");
            assert!(!reason.contains("UIA"), "{reason}");
            assert!(!reason.contains("HRESULT"), "{reason}");
            assert!(reason.ends_with('.'), "{reason}");
            let notice = panel_failure_notice(&reason);
            assert!(!notice.contains('('), "{notice}");
            if code != "future_code" {
                assert!(notice.chars().count() <= 60, "{notice}");
                assert!(
                    leads.insert(notice.to_owned()),
                    "{code} repeats another refusal's line"
                );
            }
        }
        assert_eq!(
            capture_reason(&parse_refusal("refused(empty) during capture").unwrap()),
            capture_reason(&parse_refusal("refused(known_empty) during capture").unwrap())
        );
        assert!(parse_refusal("Application state unavailable").is_none());
    }

    #[test]
    fn every_operation_has_a_plain_language_phase() {
        for (name, expected) in [
            ("load_on_capture", "Loading model"),
            ("capture", "Capturing selection"),
            ("rerun", "Correcting"),
            ("replace", "Replacing selection"),
            ("discard", "Closing review"),
            ("future-operation", "Working"),
        ] {
            assert_eq!(operation_phase(name), expected);
        }
    }

    #[test]
    fn enqueue_publishes_the_phase_and_clears_the_previous_failure() {
        let (controller, receiver) = fixture(initial_view("review"));
        set(&controller.shared, |view| {
            view["lastFailure"] = json!({"operation": "capture", "reason": "older failure"});
        });
        enqueue(
            &controller,
            Request {
                name: "load_on_capture".into(),
                job: 0,
                args: Value::Null,
            },
        )
        .unwrap();
        let _queued = receiver.recv().unwrap();
        let state = controller.shared.lock().unwrap();
        assert_eq!(state.view["operationPhase"], "Loading model");
        assert!(state.view["operationStartedAt"].as_u64().unwrap_or(0) > 0);
        assert_eq!(state.view["lastFailure"], Value::Null);
        assert_eq!(state.view["previousFailure"]["reason"], "older failure");
        assert_eq!(state.view["busy"], true);
    }

    #[test]
    fn capture_when_model_state_is_error_rewrites_to_load_on_capture() {
        let mut view = initial_view("review");
        view["modelState"] = "Error".into();
        view["availability"] = "Error".into();
        let (controller, receiver) = fixture(view);
        enqueue(
            &controller,
            Request {
                name: "capture".into(),
                job: 0,
                args: json!({"trigger": 0x78, "mode": "panel", "binding": "F9"}),
            },
        )
        .expect("capture in Error state should retry model load");
        let queued = receiver.recv().unwrap();
        assert_eq!(queued.name, "load_on_capture");
        assert_eq!(queued.args["mode"], "panel");
        assert_eq!(queued.args["binding"], "F9");
    }

    #[test]
    fn the_worker_stop_flag_is_published_for_the_banner() {
        let (controller, _) = fixture(initial_view("review"));
        set(&controller.shared, |view| view["busy"] = true.into());
        drop(WorkerGuard(Some(controller.shared.clone())));
        let state = controller.shared.lock().unwrap();
        assert_eq!(state.view["workerStopped"], true);
        assert_eq!(state.view["availability"], "Error");
        assert_eq!(state.view["busy"], false);
    }

    #[test]
    fn loading_is_canonical_before_the_blocking_engine_start() {
        let (controller, _) = fixture(initial_view("settings.models"));
        model_phase(&controller.shared, "Loading", "Loading selected model");
        let state = controller.shared.lock().unwrap();
        assert_eq!(state.view["availability"], "Loading");
        assert_eq!(state.view["modelState"], "Loading");
        assert_eq!(state.view["modelStatus"], "Loading selected model");
    }

    #[test]
    fn a_failed_model_start_stays_visible_without_an_owned_backend() {
        let (controller, _) = fixture(initial_view("settings.models"));
        let root = std::env::temp_dir().join(format!(
            "stet-load-error-{}-{}",
            std::process::id(),
            now_ms()
        ));
        let mut host = Host::open(root, None);
        let file = std::env::current_exe().unwrap();
        host.settings.set_paths(&file, &file).unwrap();
        controller.shared.lock().unwrap().host = Some(host);
        model_phase(
            &controller.shared,
            "Error",
            "Model load failed: selected server exited.",
        );
        publish(&controller.shared, None);
        let state = controller.shared.lock().unwrap();
        assert_eq!(state.view["availability"], "Error");
        assert_eq!(state.view["modelState"], "Error");
        assert_eq!(
            state.view["availabilityReason"],
            "Model load failed: selected server exited."
        );
    }

    #[test]
    fn a_model_failure_survives_restart_without_content_diagnostics() {
        let (controller, _) = fixture(initial_view("settings.models"));
        let root = std::env::temp_dir().join(format!(
            "stet-routine-error-{}-{}",
            std::process::id(),
            now_ms()
        ));
        controller.shared.lock().unwrap().host = Some(Host::open(root.clone(), None));
        model_phase(
            &controller.shared,
            "Error",
            "private selected text and C:/private/model.gguf must not be logged",
        );
        let log = root.join("logs/events.jsonl");
        assert!(
            log.is_file(),
            "a model failure needs a content-free persistent event"
        );
        let text = std::fs::read_to_string(&log).unwrap();
        assert!(!text.contains("private"));
        let event: Value = serde_json::from_str(text.lines().last().unwrap()).unwrap();
        assert_eq!(event["event"], "model_error");
        assert_eq!(event["outcome"], "failed");
        // The routine record is content-free whatever the content-logging default is.
        if let Some(host) = controller.shared.lock().unwrap().host.as_mut() {
            host.set_diagnostic_recording(false).unwrap();
        }
        drop(controller);
        let reopened = Host::open(root, None);
        assert!(!reopened.diagnostics.is_enabled());
        assert_eq!(std::fs::read_to_string(log).unwrap(), text);
    }

    #[test]
    fn an_idle_backend_exit_revokes_readiness_and_survives_a_later_inspect() {
        let (controller, _) = fixture(initial_view("settings.models"));
        model_phase(&controller.shared, "Ready", "Model ready");
        observe_backend_state(
            &controller.shared,
            BackendState::Error(EngineError::Exited(1)),
        );
        publish(&controller.shared, None);
        let state = controller.shared.lock().unwrap();
        assert_eq!(state.view["availability"], "Error");
        assert!(
            state.view["availabilityReason"]
                .as_str()
                .unwrap()
                .contains("exited")
        );
    }

    #[test]
    fn closing_the_window_cancels_a_running_correction_and_keeps_the_window_dismissed() {
        for operation in [
            "capture",
            "load_on_capture",
            "rerun",
            "correct_each_line",
            "load",
        ] {
            let (controller, _) = fixture(json!({
                "job": 7, "revision": 9, "operation": 3, "busy": true,
                "operationName": operation, "cancelled": false, "eligible": true,
                "windowDismissed": true
            }));
            {
                let mut state = controller.shared.lock().unwrap();
                state.pending_capture = Some(Request {
                    name: "capture".into(),
                    job: 7,
                    args: json!({}),
                });
                state.pending_rerun = Some(Request {
                    name: "rerun".into(),
                    job: 7,
                    args: json!({}),
                });
            }
            cancel_running_work_on_close(&controller.shared);
            let state = controller.shared.lock().unwrap();
            assert!(state.cancel.is_cancelled(), "{operation} must stop");
            assert!(
                state.pending_capture.is_none(),
                "{operation}: queued press cleared"
            );
            assert!(
                state.pending_rerun.is_none(),
                "{operation}: queued rerun cleared"
            );
            assert_eq!(state.view["cancelled"], true, "{operation}");
            assert_eq!(state.view["eligible"], false, "{operation}");
            assert_eq!(state.view["windowDismissed"], true, "{operation}");
            assert!(
                state.view["status"].as_str().unwrap().contains("cancelled"),
                "{operation}: {}",
                state.view["status"]
            );
        }
        // A download is not a correction and keeps running when the window is hidden.
        let (controller, _) = fixture(json!({
            "busy": true, "operationName": "download_start", "windowDismissed": true
        }));
        cancel_running_work_on_close(&controller.shared);
        assert!(!controller.shared.lock().unwrap().cancel.is_cancelled());
    }

    fn fixture(view: Value) -> (Controller, mpsc::Receiver<Request>) {
        let (sender, receiver) = mpsc::channel();
        (
            Controller::new(
                Arc::new(Mutex::new(Shared {
                    view,
                    cancel: CancellationToken::new(),
                    native_cancel: Cancellation::default(),
                    native_epochs: None,
                    host: None,
                    undo_clear_requested: false,
                    cancelled_by_close: false,
                    pending_capture: None,
                    pending_rerun: None,
                    capture_notify: Arc::new(tokio::sync::Notify::new()),
                    edit_completion: None,
                    idle_touch_requested: false,
                })),
                sender,
            ),
            receiver,
        )
    }

    #[test]
    fn chat_backend_key_changes_with_the_shared_device() {
        let key = |device| ChatBackendKey {
            server: PathBuf::from("llama-server.exe"),
            model: PathBuf::from("chat.gguf"),
            context: 8192,
            request: LaunchRequest {
                hardware: Default::default(),
                device,
            },
        };
        assert_eq!(key(BackendDevice::Auto), key(BackendDevice::Auto));
        assert_ne!(key(BackendDevice::Auto), key(BackendDevice::Cpu));
        assert_ne!(key(BackendDevice::Cpu), key(BackendDevice::Cuda));
    }

    #[test]
    fn failed_capture_status_never_requests_foreground() {
        for operation in ["capture", "retry_capture"] {
            assert!(status_without_focus(operation, false));
            assert!(!status_without_focus(operation, true));
        }
        assert!(status_without_focus("load_on_capture", false));
        for operation in ["replace", "edit", "load"] {
            assert!(!status_without_focus(operation, false));
            assert!(!status_without_focus(operation, true));
        }
    }

    #[test]
    fn busy_stale_and_ineligible_actions_never_reach_the_worker() {
        let current = json!({"job":7,"revision":9,"operation":3,"busy":false,"eligible":true});
        for (name, job, revision, busy, eligible) in [
            ("replace", 7, 9, true, true),
            ("edit", 6, 9, false, true),
            ("replace", 7, 8, false, true),
            ("edit", 7, 8, false, true),
            ("replace", 7, 9, false, false),
            ("edit", 7, 9, false, false),
            ("keep_all", 6, 9, false, true),
            ("keep_all", 7, 8, false, true),
            ("keep_all", 7, 9, true, true),
            ("keep_all", 7, 9, false, false),
        ] {
            let mut view = current.clone();
            view["busy"] = busy.into();
            view["eligible"] = eligible.into();
            let expected = view.clone();
            let (controller, receiver) = fixture(view);
            assert!(
                enqueue(
                    &controller,
                    Request {
                        name: name.into(),
                        job,
                        args: json!({"revision":revision})
                    }
                )
                .is_err()
            );
            assert!(matches!(
                receiver.try_recv(),
                Err(mpsc::TryRecvError::Empty)
            ));
            let shared = controller.shared.lock().unwrap();
            assert_eq!(shared.view, expected);
        }
    }

    #[test]
    fn a_retained_review_blocks_loading_but_not_choosing_a_file() {
        // Loading, restarting or downloading starts or replaces the correction process; that
        // still needs the proof settled.
        for name in ["load", "model_restart", "download_start"] {
            let (controller, receiver) = fixture(json!({
                "job":7,"revision":9,"operation":3,"busy":false,"eligible":true,
                "corrected":"An admitted correction"
            }));
            assert!(
                enqueue(
                    &controller,
                    Request {
                        name: name.into(),
                        job: 7,
                        args: Value::Null
                    }
                )
                .is_err(),
                "{name} must keep the retained-review refusal"
            );
            assert!(matches!(
                receiver.try_recv(),
                Err(mpsc::TryRecvError::Empty)
            ));
        }
        // A refused correction is exactly when the owner needs another model. Choosing a file
        // only stores the next path, so the retained proof must not freeze the picker.
        for name in ["choose_server", "choose_model"] {
            let (controller, receiver) = fixture(json!({
                "job":7,"revision":9,"operation":3,"busy":false,"eligible":true,
                "availability":"Unloaded","modelState":"Unloaded"
            }));
            assert!(
                enqueue(
                    &controller,
                    Request {
                        name: name.into(),
                        job: 7,
                        args: Value::Null
                    }
                )
                .is_ok(),
                "{name} must work after unload with a retained review"
            );
            assert_eq!(receiver.try_recv().unwrap().name, name);
        }
    }

    #[test]
    fn a_failed_review_allows_loading_without_discarding_the_original() {
        let (controller, receiver) = fixture(json!({
            "job":7,"revision":9,"operation":3,"busy":false,"eligible":false,
            "availability":"Error","modelState":"Error","original":"Retained selection",
            "corrected":null
        }));
        enqueue(
            &controller,
            Request {
                name: "load".into(),
                job: 7,
                args: Value::Null,
            },
        )
        .unwrap();
        assert_eq!(receiver.try_recv().unwrap().name, "load");
        assert_eq!(
            controller.shared.lock().unwrap().view["original"],
            "Retained selection"
        );
    }

    #[test]
    fn a_queued_editor_save_reports_worker_loss_without_acknowledging_success() {
        let (controller, receiver) = fixture(json!({
            "job":7, "revision":9, "operation":3, "busy":false, "corrected":"Prior correction"
        }));
        let (completion, mut settled) = tokio::sync::oneshot::channel();
        let request = Request {
            name: "save_edit".into(),
            job: 7,
            args: json!({"revision":9,"whole":true,"text":"Draft"}),
        };
        enqueue_request(&controller, request, Some(completion)).unwrap();
        assert_eq!(receiver.try_recv().unwrap().name, "save_edit");
        assert!(matches!(
            settled.try_recv(),
            Err(tokio::sync::oneshot::error::TryRecvError::Empty)
        ));
        drop(WorkerGuard(Some(controller.shared.clone())));
        assert!(matches!(
            settled.try_recv(),
            Err(tokio::sync::oneshot::error::TryRecvError::Closed)
        ));
    }

    #[test]
    fn choosing_a_file_is_refused_while_the_model_is_loaded() {
        for name in ["choose_server", "choose_model"] {
            let (controller, receiver) = fixture(json!({
                "job":7,"revision":9,"operation":3,"busy":false,"eligible":true,
                "availability":"Ready","modelState":"Ready"
            }));
            assert!(
                enqueue(
                    &controller,
                    Request {
                        name: name.into(),
                        job: 7,
                        args: Value::Null
                    }
                )
                .is_err(),
                "{name} must wait for Unload"
            );
            assert!(matches!(
                receiver.try_recv(),
                Err(mpsc::TryRecvError::Empty)
            ));
        }
    }

    #[test]
    fn a_fresh_idle_capture_supersedes_any_previous_delivery_outcome() {
        for outcome in ["verified", "refused(stale_original)", "unverified", ""] {
            let (controller, receiver) = fixture(json!({
                "job":7,"revision":9,"operation":3,"busy":false,"eligible":false,
                "modelState":"Ready","delivery":{"outcome":outcome}
            }));
            let result = enqueue(
                &controller,
                Request {
                    name: "capture".into(),
                    job: 7,
                    args: json!({"trigger":0x78}),
                },
            );
            assert!(result.is_ok(), "fresh capture refused after {outcome}");
            assert_eq!(receiver.try_recv().unwrap().name, "capture");
        }
    }

    #[test]
    fn fresh_hotkeys_keep_current_identity_busy_and_stale_request_gates() {
        for id in ["review", "silent"] {
            let binding = shortcuts::Binding {
                id: id.into(),
                binding: if id == "silent" { "F10" } else { "F9" }.into(),
                mode: if id == "silent" { "silent" } else { "panel" }.into(),
                task_id: "full".into(),
            };
            for (busy, supplied_job, accepted) in
                [(false, 7, true), (true, 7, false), (false, 6, false)]
            {
                let (controller, receiver) = fixture(json!({
                    "job":7,"revision":9,"operation":3,"busy":busy,"eligible":true,
                    "modelState":"Ready","original":"old review","corrected":"old correction"
                }));
                let HotkeyAction::Capture(request) = hotkey_action(
                    supplied_job,
                    false,
                    json!(3),
                    None,
                    false,
                    Some(&binding),
                    id,
                ) else {
                    panic!("idle hotkey must request a fresh capture")
                };
                assert_eq!(enqueue(&controller, request).is_ok(), accepted);
                assert_eq!(receiver.try_recv().is_ok(), accepted);
            }
        }
    }

    #[test]
    fn fresh_capture_can_load_the_model_while_superseding_a_retained_review() {
        let (controller, receiver) = fixture(json!({
            "job":7,"revision":9,"operation":3,"busy":false,"eligible":false,
            "modelState":"Unloaded","original":"old original","corrected":"old correction"
        }));
        enqueue(
            &controller,
            Request {
                name: "capture".into(),
                job: 7,
                args: json!({"trigger":0x79,"mode":"silent","binding":"F10","taskId":"spelling"}),
            },
        )
        .unwrap();
        let request = receiver.try_recv().unwrap();
        assert_eq!(request.name, "load_on_capture");
        assert_eq!(request.args["mode"], "silent");
        assert_eq!(request.args["taskId"], "spelling");
        assert_eq!(request.args["trigger"], 0x79);
    }

    #[test]
    fn supersession_releases_old_proof_recovery_and_history_before_a_failed_capture() {
        let (controller, receiver) = fixture(json!({
            "job":7,"revision":9,"operation":3,"busy":true,"eligible":true,
            "original":"old original","corrected":"old correction","segments":[{"id":0}],
            "stream":"old stream","rejected":{"text":"old rejected text"},
            "delivery":{"outcome":"unverified"},"retryArmed":true,
            "undoAvailable":true,"undoCopyOriginal":true,"undoExpiresAt":u64::MAX,
            "taskChanged":true,"capturedTask":"full","capturedStrength":"full","capturedTemplate":"old"
        }));
        let mut job = Some(CorrectionJob::new(
            Identity {
                job: 7,
                model: 1,
                config: 1,
            },
            full_correction("old original", &[]).unwrap(),
        ));
        let mut review = Some(review::Review::new("old original", "old correction"));
        let (mut native, mut captured, mut attempted, mut last_history) =
            (None, None, true, Some("old-history-id".into()));
        discard_review(
            &controller.shared,
            &mut native,
            &mut job,
            &mut captured,
            &mut review,
            &mut attempted,
            &mut last_history,
        );
        assert!(job.is_none() && captured.is_none() && review.is_none() && last_history.is_none());
        assert!(!attempted);
        // Exercise the ordinary failure settlement after the old authority was released.
        settle_failure(
            &controller.shared,
            "capture",
            "No selection in the new editor.".into(),
            false,
        );
        set(&controller.shared, |view| view["busy"] = false.into());
        let state = controller.shared.lock().unwrap();
        assert_eq!(state.view["job"], 0);
        assert_eq!(state.view["original"], "");
        for field in [
            "corrected",
            "rejected",
            "delivery",
            "undoExpiresAt",
            "capturedTask",
            "capturedStrength",
            "capturedTemplate",
        ] {
            assert!(
                state.view[field].is_null(),
                "old {field} survived supersession"
            );
        }
        for field in [
            "eligible",
            "retryArmed",
            "undoAvailable",
            "undoCopyOriginal",
            "taskChanged",
        ] {
            assert_eq!(
                state.view[field], false,
                "old {field} survived supersession"
            );
        }
        assert_eq!(state.view["segments"], json!([]));
        assert_eq!(state.view["stream"], "");
        assert!(state.view["revision"].as_u64().unwrap() > 9);
        drop(state);
        assert!(
            enqueue(
                &controller,
                Request {
                    name: "replace".into(),
                    job: 7,
                    args: json!({"revision":9})
                }
            )
            .is_err()
        );
        assert!(receiver.try_recv().is_err(), "old replacement was replayed");
    }

    #[test]
    fn undo_requires_a_live_token_and_a_current_revision() {
        let (controller, receiver) = fixture(json!({
            "job":7,"revision":9,"operation":3,"busy":false,"eligible":false,
            "undoAvailable":false
        }));
        assert!(
            enqueue(
                &controller,
                Request {
                    name: "undo".into(),
                    job: 7,
                    args: json!({"revision":9}),
                }
            )
            .is_err()
        );
        assert!(matches!(
            receiver.try_recv(),
            Err(mpsc::TryRecvError::Empty)
        ));
    }

    #[test]
    fn a_late_cancel_never_marks_a_complete_proof_unusable() {
        // The owner pressed cancel after the model had already finished. The proof is whole, so
        // Replace must stay available instead of flipping to "Replace unavailable" at random.
        let mut view = json!({
            "job": 7, "revision": 9, "busy": true, "eligible": false,
            "cancelled": true, "taskChanged": false
        });
        settle_proof(&mut view, true, false);
        assert_eq!(view["busy"], false);
        assert_eq!(view["cancelled"], false);
        assert_eq!(view["eligible"], true);
    }

    #[test]
    fn a_settled_proof_closes_replace_when_it_is_incomplete_attempted_or_stale() {
        let mut incomplete = json!({"busy": true, "eligible": false, "cancelled": false});
        settle_proof(&mut incomplete, false, false);
        assert_eq!(incomplete["busy"], false);
        assert_eq!(incomplete["eligible"], false);

        let mut attempted = json!({"busy": true, "eligible": false, "cancelled": false});
        settle_proof(&mut attempted, true, true);
        assert_eq!(attempted["eligible"], false);

        let mut changed = json!({
            "busy": true, "eligible": false, "cancelled": false, "taskChanged": true
        });
        settle_proof(&mut changed, true, false);
        assert_eq!(changed["eligible"], false);

        // An already-cancelled proof that was never shown to be complete stays cancelled.
        let mut cancelled = json!({"busy": true, "eligible": false, "cancelled": true});
        settle_proof(&mut cancelled, false, false);
        assert_eq!(cancelled["cancelled"], true);
        assert_eq!(cancelled["eligible"], false);
    }

    #[test]
    fn load_success_preserves_panel_capture_refusal_banner_and_status() {
        let refusal = "No text selected. Highlight text in your editor and press F9 again.";
        let mut view = json!({
            "job": 0,
            "busy": true,
            "eligible": false,
            "cancelled": false,
            "availability": "Ready",
            "status": "Model ready. Select text in your editor and press your review shortcut.",
            "lastFailure": {"operation": "capture", "reason": refusal}
        });
        restore_panel_capture_refusal_status(&mut view);
        settle_success(&mut view, false, false, true);
        assert_eq!(view["busy"], false);
        assert_eq!(view["eligible"], false);
        assert_eq!(view["lastFailure"]["operation"], "capture");
        assert_eq!(view["lastFailure"]["reason"], refusal);
        assert_eq!(view["status"], refusal);

        let mut ordinary = json!({
            "job": 0,
            "busy": true,
            "eligible": false,
            "cancelled": false,
            "status": "Model ready.",
            "lastFailure": {"operation": "load", "reason": "older error"}
        });
        settle_success(&mut ordinary, false, false, false);
        assert_eq!(ordinary["busy"], false);
        assert_eq!(ordinary["lastFailure"], Value::Null);
    }

    #[test]
    fn replace_allows_bounded_window_only_fallback_and_still_blocks_non_replaceable_targets() {
        let (window_only, receiver) = fixture(json!({
            "job": 4,
            "revision": 2,
            "operation": 1,
            "busy": false,
            "eligible": true,
            "corrected": "Fixed.",
            "captureInfo": {
                "method": "clipboard_capture",
                "replaceable": true,
                "selectionVerified": false,
                "verificationMode": "window_only"
            }
        }));
        enqueue(
            &window_only,
            Request {
                name: "replace".into(),
                job: 4,
                args: json!({"revision": 2}),
            },
        )
        .expect("bounded WindowOnly capture must permit replace");
        assert_eq!(receiver.try_recv().unwrap().name, "replace");

        let (blocked, _) = fixture(json!({
            "job": 4,
            "revision": 2,
            "operation": 1,
            "busy": false,
            "eligible": true,
            "corrected": "Fixed.",
            "captureInfo": {
                "method": "clipboard_capture",
                "replaceable": false
            }
        }));
        let error = enqueue(
            &blocked,
            Request {
                name: "replace".into(),
                job: 4,
                args: json!({"revision": 2}),
            },
        )
        .unwrap_err();
        assert!(error.contains("Copy the correction"));
    }

    #[test]
    fn a_dead_worker_cannot_latch_busy_forever() {
        // A worker that ended (panic or early return) must not make every later trigger look
        // busy. A real controller restarts from the next action; this fixture has no app handle,
        // so the honest result is a refusal rather than a thread no test controls.
        let (controller, receiver) = fixture(json!({
            "job":0,"revision":1,"operation":0,"busy":true,"eligible":false,
            "workerAlive":false
        }));
        let cancel = enqueue(
            &controller,
            Request {
                name: "cancel".into(),
                job: 0,
                args: json!({"operation": 0}),
            },
        );
        assert!(cancel.is_err());
        let view = controller.shared.lock().unwrap().view.clone();
        assert_eq!(view["busy"], false);
        assert_eq!(view["cancelled"], false);

        let admitted = enqueue(
            &controller,
            Request {
                name: "capture".into(),
                job: 0,
                args: json!({"mode": "panel"}),
            },
        );
        assert!(
            admitted.unwrap_err().contains("operation worker stopped"),
            "the stopped worker is named, not hidden behind a generic admission error"
        );
        assert_eq!(controller.shared.lock().unwrap().view["busy"], false);
        assert!(matches!(
            receiver.try_recv(),
            Err(mpsc::TryRecvError::Empty)
        ));
    }

    #[test]
    fn the_next_request_replaces_a_dead_worker_and_reaches_the_new_channel() {
        let (controller, old_receiver) = fixture(json!({
            "job":3,"revision":4,"operation":1,"busy":true,"eligible":true,
            "workerAlive":false,"workerStopped":true,
            "original":"Keep this text","corrected":{"text":"stale"},
            "segments":[{"text":"stale"}],"delivery":{"state":"verified"},
            "availability":"Error","availabilityReason":"worker gone","modelState":"Error",
            "undoAvailable":true,"capturedTask":"full","hardware":{"device":"cuda"},
            "nativeReady":true,"status":"The operation worker stopped."
        }));
        let (spawned_tx, spawned_rx) = mpsc::channel();
        controller.attach_spawner(Arc::new(move |receiver| {
            let _ = spawned_tx.send(receiver);
        }));

        let load = |job| Request {
            name: "load".into(),
            job,
            args: Value::Null,
        };
        // Built against the review the dead worker owned: the replacement has no job, so the
        // request must be rebased instead of being refused as stale.
        enqueue(&controller, load(3)).expect("a load is admitted after the worker is replaced");
        {
            let shared = controller.shared.lock().unwrap();
            assert_eq!(shared.view["workerAlive"], true);
            assert_eq!(shared.view["workerStopped"], false);
            assert_eq!(shared.view["busy"], true);
            assert_eq!(shared.view["eligible"], false);
            assert_eq!(shared.view["availability"], "Unloaded");
            assert_eq!(shared.view["modelState"], "Unloaded");
            assert_eq!(shared.view["original"], "Keep this text");
            assert_eq!(shared.view["corrected"], Value::Null);
            assert_eq!(shared.view["job"], 0);
            assert_eq!(shared.view["revision"], 5);
            assert_eq!(shared.view["undoAvailable"], false);
            assert!(
                shared.view["status"]
                    .as_str()
                    .unwrap()
                    .contains("fresh operation worker"),
                "the owner is told a worker was replaced"
            );
        }

        let replacement = spawned_rx
            .recv_timeout(Duration::from_secs(1))
            .expect("the replacement worker was started");
        let first = replacement
            .recv_timeout(Duration::from_secs(1))
            .expect("the request reached the replacement");
        assert_eq!(first.name, "load");
        assert_eq!(
            first.job, 0,
            "the request is compared against the fresh worker's job"
        );
        assert!(
            old_receiver.try_recv().is_err(),
            "the replacement channel is used, not the dead one"
        );

        // A live replacement is reused: a second request does not start another worker.
        controller.shared.lock().unwrap().view["busy"] = false.into();
        enqueue(&controller, load(0)).expect("the replacement is already alive");
        assert_eq!(
            replacement
                .recv_timeout(Duration::from_secs(1))
                .expect("the second request used the same worker")
                .name,
            "load"
        );
        assert!(matches!(
            spawned_rx.try_recv(),
            Err(mpsc::TryRecvError::Empty)
        ));
    }

    #[test]
    fn disconnected_worker_refuses_the_stale_action_and_accepts_a_fresh_one() {
        let (controller, old_receiver) = fixture(initial_view("settings.models"));
        drop(old_receiver);
        let (spawned_tx, spawned_rx) = mpsc::channel();
        controller.attach_spawner(Arc::new(move |receiver| {
            spawned_tx.send(receiver).unwrap();
        }));
        let result = enqueue(
            &controller,
            Request {
                name: "load".into(),
                job: 0,
                args: Value::Null,
            },
        );
        assert!(result.unwrap_err().contains("before trying again"));
        let state = controller.shared.lock().unwrap();
        assert_eq!(state.view["busy"], false);
        drop(state);
        let replacement = spawned_rx.recv().unwrap();
        assert!(matches!(
            replacement.try_recv(),
            Err(mpsc::TryRecvError::Empty)
        ));
        enqueue(
            &controller,
            Request {
                name: "load".into(),
                job: 0,
                args: Value::Null,
            },
        )
        .expect("a fresh action is admitted");
        assert_eq!(controller.shared.lock().unwrap().view["busy"], true);
        assert_eq!(replacement.recv().unwrap().name, "load");
    }

    #[test]
    fn disconnected_worker_never_replays_replace_on_a_fresh_worker() {
        let (controller, old_receiver) = fixture(initial_view("review"));
        drop(old_receiver);
        {
            let mut state = controller.shared.lock().unwrap();
            state.view["job"] = 7.into();
            state.view["revision"] = 9.into();
            state.view["eligible"] = true.into();
        }
        let (spawned_tx, spawned_rx) = mpsc::channel();
        controller.attach_spawner(Arc::new(move |receiver| {
            spawned_tx.send(receiver).unwrap();
        }));
        let result = enqueue(
            &controller,
            Request {
                name: "replace".into(),
                job: 7,
                args: json!({"revision": 9}),
            },
        );
        assert!(result.unwrap_err().contains("before trying again"));
        let replacement = spawned_rx.recv().unwrap();
        assert!(matches!(
            replacement.try_recv(),
            Err(mpsc::TryRecvError::Empty)
        ));
        let state = controller.shared.lock().unwrap();
        assert_eq!(state.view["eligible"], false);
        assert_eq!(state.view["job"], 0);
    }

    #[test]
    fn chat_prepared_before_worker_stop_is_not_sent_after_restart() {
        let (controller, _old_receiver) = fixture(initial_view("chat"));
        let (spawned_tx, spawned_rx) = mpsc::channel();
        controller.attach_spawner(Arc::new(move |receiver| {
            spawned_tx.send(receiver).unwrap();
        }));
        let mut shared = controller.shared.lock().unwrap();
        shared.view["workerAlive"] = false.into();
        let result = controller.send_locked(
            &mut shared,
            Request {
                name: "chat_send".into(),
                job: 0,
                args: Value::Null,
            },
        );
        assert!(
            result.is_err(),
            "a prepared chat turn must be admitted again"
        );
        drop(shared);
        let replacement = spawned_rx.recv().unwrap();
        assert!(matches!(
            replacement.try_recv(),
            Err(mpsc::TryRecvError::Empty)
        ));
    }

    #[test]
    fn a_measured_context_reaches_the_view_immediately() {
        let mut view = json!({"hardware":null});
        set_measured_context(&mut view, "chat", json!({"slot_capacity":2048}));
        assert_eq!(view["hardware"]["context"]["chat"]["slot_capacity"], 2048);
        set_measured_context(&mut view, "writing", json!({"slot_capacity":8192}));
        assert_eq!(
            view["hardware"]["context"]["writing"]["slot_capacity"],
            8192
        );
        assert_eq!(view["hardware"]["context"]["chat"]["slot_capacity"], 2048);
    }

    #[test]
    fn proof_view_bumps_the_revision_only_when_the_proof_changed() {
        let (controller, _receiver) = fixture(json!({
            "job":7,"revision":9,"operation":3,"busy":false,"eligible":false,
            "original":"","corrected":null,"segments":[],"cancelled":false
        }));
        let job = CorrectionJob::new(
            Identity {
                job: 7,
                model: 1,
                config: 1,
            },
            full_correction("alpha beta", &[]).unwrap(),
        );
        let review: Option<review::Review> = None;
        proof_view(&controller.shared, &job, &review, false);
        let settled = controller.shared.lock().unwrap().view["revision"]
            .as_u64()
            .unwrap();
        proof_view(&controller.shared, &job, &review, false);
        assert_eq!(controller.shared.lock().unwrap().view["revision"], settled);
        assert!(settled > 9);
    }

    #[test]
    fn review_edits_publish_only_after_admission_and_keep_all_restores_the_original() {
        let identity = Identity {
            job: 7,
            model: 1,
            config: 1,
        };
        let original = "Helo `one` and teh rest";
        let document = full_correction(original, &[]).unwrap();
        let response = document
            .masked()
            .replace("Helo", "Hello")
            .replace("teh", "the");
        let mut proof = CorrectionJob::new(identity, document);
        proof.complete(identity, &response, "stop", false).unwrap();
        let mut current = review::Review::new(original, proof.corrected().unwrap());
        let before = current.snapshot();
        let id = before
            .as_array()
            .unwrap()
            .iter()
            .find_map(|segment| segment["id"].as_u64())
            .unwrap() as usize;
        assert!(
            revise_review(
                &mut proof,
                &mut current,
                Some(id),
                Some("Bad `changed`".into())
            )
            .is_err()
        );
        assert_eq!(
            current.snapshot(),
            before,
            "failed edit must not publish any review mutation"
        );
        assert!(
            proof.corrected().is_none(),
            "core refusal still revokes eligibility"
        );
        proof.begin_generation(identity).unwrap();
        proof.complete(identity, &response, "stop", false).unwrap();
        revise_review(&mut proof, &mut current, None, None).unwrap();
        assert_eq!(proof.corrected(), Some(original));
        assert_eq!(current.text(), original);
        proof.take_replacement(identity).unwrap();
        revise_review(
            &mut proof,
            &mut current,
            None,
            Some("Hello `one` and the parcel".into()),
        )
        .unwrap();
        assert_eq!(proof.corrected(), Some("Hello `one` and the parcel"));
        assert!(
            current
                .snapshot()
                .as_array()
                .unwrap()
                .iter()
                .any(|row| row["edited"] == true)
        );
        assert!(
            proof.take_replacement(identity).is_err(),
            "editing a recovery draft must never renew replacement authority"
        );
    }

    #[test]
    fn a_failed_history_record_cannot_reuse_the_previous_jobs_record_id() {
        let root = std::env::temp_dir().join(format!("stet-history-worker-{}", now_ms()));
        std::fs::create_dir_all(&root).unwrap();
        let mut host = Host::open(root.clone(), Some("review".into()));
        host.history.set_enabled(true).unwrap();
        host.history
            .record("previous", "full", "old", "Old")
            .unwrap();
        // Preserve the journal and force a real write/read failure using a
        // directory at its path, entirely within this synthetic profile.
        std::fs::rename(
            root.join("history.v2.jsonl"),
            root.join("history-kept.jsonl"),
        )
        .unwrap();
        std::fs::create_dir(root.join("history.v2.jsonl")).unwrap();
        let (controller, _receiver) = fixture(initial_view("review"));
        controller.shared.lock().unwrap().host = Some(host);
        let identity = Identity {
            job: 8,
            model: 1,
            config: 1,
        };
        let mut proof = CorrectionJob::new(identity, full_correction("new", &[]).unwrap());
        proof.complete(identity, "New", "stop", false).unwrap();
        let mut last_history = Some("previous".to_owned());
        remember_history(
            &controller.shared,
            &Some(proof),
            "full",
            8,
            &mut last_history,
        );
        assert!(last_history.is_none());
        let state = controller.shared.lock().unwrap();
        let host = state.host.as_ref().unwrap();
        assert!(host.history.warning().is_some());
        assert_eq!(host.history.view()["entries"][0]["preview"], "Old");
    }

    #[test]
    fn the_title_bar_close_control_always_has_an_effect() {
        // The reported defect was a button that did nothing at all: the old handler was a
        // no-op whenever the webview window API was unavailable. Every path now resolves to
        // an action, and a window with no tray quits instead of leaving a stray process.
        assert_eq!(window_action("close", true).unwrap(), WindowAction::Hide);
        assert_eq!(window_action("close", false).unwrap(), WindowAction::Exit);
        assert_eq!(
            window_action("minimize", false).unwrap(),
            WindowAction::Minimize
        );
        assert!(window_action("explode", true).is_err());
    }

    #[test]
    fn a_new_capture_reopens_a_dismissed_window() {
        let mut view = initial_view("review");
        view["windowDismissed"] = true.into();
        let (controller, receiver) = fixture(view);
        enqueue(
            &controller,
            Request {
                name: "capture".into(),
                job: 0,
                args: json!({}),
            },
        )
        .unwrap();
        assert!(receiver.try_recv().is_ok());
        assert_eq!(
            controller.shared.lock().unwrap().view["windowDismissed"],
            false
        );
    }

    #[test]
    fn a_rejected_request_does_not_reopen_a_dismissed_window() {
        let mut view = initial_view("review");
        view["windowDismissed"] = true.into();
        view["busy"] = true.into();
        let (controller, _) = fixture(view);
        assert!(
            enqueue(
                &controller,
                Request {
                    name: "capture".into(),
                    job: 0,
                    args: json!({})
                }
            )
            .is_err()
        );
        assert_eq!(
            controller.shared.lock().unwrap().view["windowDismissed"],
            true
        );
    }

    #[test]
    fn capture_failure_still_loads_the_model_and_keeps_its_own_reason() {
        let mut loaded = false;
        let capture: Result<(), String> = Err("No selected text".into());
        let result = load_for_capture(capture, || {
            loaded = true;
            Ok(())
        });
        assert!(loaded);
        assert_eq!(result, Err("No selected text".into()));
    }

    #[test]
    fn a_failed_load_is_reported_even_when_capture_succeeded() {
        assert_eq!(
            load_for_capture(Ok("selection"), || Err("Model failed to load".into())),
            Err("Model failed to load".into())
        );
    }

    #[test]
    fn the_initial_view_publishes_every_contract_key() {
        let initial = initial_view("review");
        assert_eq!(initial["diagnostics"], false);
        assert!(initial["diagnosticError"].is_null());
        assert_eq!(initial["availability"], "Unloaded");
        assert_eq!(initial["modelState"], "Unloaded");
        for key in [
            "availability",
            "availabilityReason",
            "view",
            "settings",
            "surfaces",
            "shortcuts",
            "history",
            "chat",
            "update",
            "tray",
            "chunks",
            "settingsPaths",
            "settingsReadonlyPaths",
        ] {
            assert!(initial.get(key).is_some(), "{key} must exist by contract");
        }
    }

    #[test]
    fn a_tray_capture_never_overrides_the_persisted_selection() {
        // The preceding Correct Text action has already persisted the choice, so the capture the
        // tray queues must carry no task override; the worker resolves the selection as Review
        // does, which is what makes custom strengths and templates behave identically.
        let args = capture_args();
        assert_eq!(args["trigger"].as_u64(), Some(0x78));
        assert!(
            args["taskId"].is_null(),
            "a tray capture must serialize taskId as null"
        );
    }
}

#[cfg(test)]
mod silent_tests {
    use super::*;

    fn fixture(view: Value) -> (Controller, mpsc::Receiver<Request>) {
        let (sender, receiver) = mpsc::channel();
        (
            Controller::new(
                Arc::new(Mutex::new(Shared {
                    view,
                    cancel: CancellationToken::new(),
                    native_cancel: Cancellation::default(),
                    native_epochs: None,
                    host: None,
                    undo_clear_requested: false,
                    cancelled_by_close: false,
                    pending_capture: None,
                    pending_rerun: None,
                    capture_notify: Arc::new(tokio::sync::Notify::new()),
                    edit_completion: None,
                    idle_touch_requested: false,
                })),
                sender,
            ),
            receiver,
        )
    }

    fn binding(id: &str) -> shortcuts::Binding {
        shortcuts::from_entries(&shortcuts::default_entries())
            .into_iter()
            .find(|binding| binding.id == id)
            .unwrap_or_else(|| panic!("{id} is a built-in binding"))
    }

    fn shared(view: Value) -> Arc<Mutex<Shared>> {
        Arc::new(Mutex::new(Shared {
            view,
            cancel: CancellationToken::new(),
            native_cancel: Cancellation::default(),
            native_epochs: None,
            host: None,
            undo_clear_requested: false,
            cancelled_by_close: false,
            pending_capture: None,
            pending_rerun: None,
            capture_notify: Arc::new(tokio::sync::Notify::new()),
            edit_completion: None,
            idle_touch_requested: false,
        }))
    }

    fn verified_view() -> Value {
        json!({
            "job": 7, "revision": 9, "operation": 3, "busy": false, "eligible": true,
            "cancelled": false, "taskChanged": false,
            "original": "teh corrected text.", "corrected": "The corrected text.",
            "segments": [], "stream": "", "delivery": null,
            "undoAvailable": false, "undoCopyOriginal": false, "undoExpiresAt": null,
            "capturedTask": "spelling", "status": "Correction complete."
        })
    }

    #[test]
    fn a_silent_binding_dispatches_a_capture_never_a_replacement_retry() {
        let silent = binding("silent");
        let request =
            match hotkey_action(4, false, Value::Null, None, true, Some(&silent), "silent") {
                HotkeyAction::Capture(request) => request,
                _ => panic!("an idle press is a capture, not a cancellation"),
            };
        assert_eq!(request.name, "capture");
        assert_eq!(request.job, 4);
        assert_eq!(request.args["mode"].as_str(), Some("silent"));
        assert_eq!(request.args["taskId"].as_str(), Some("spelling"));
        assert_eq!(request.args["binding"].as_str(), Some("F10"));
        assert_eq!(request.args["trigger"].as_u64(), Some(0x79));

        let review = binding("review");
        let panel = match hotkey_action(0, false, Value::Null, None, true, Some(&review), "review")
        {
            HotkeyAction::Capture(request) => request,
            _ => panic!("an idle panel press is a capture"),
        };
        assert_eq!(panel.name, "retry_capture");
        assert_eq!(panel.args["mode"].as_str(), Some("panel"));
        assert_eq!(panel.args["trigger"].as_u64(), Some(0x78));
    }

    #[test]
    fn a_bound_custom_target_id_is_dispatched_verbatim() {
        let custom = shortcuts::Binding {
            id: "silent".into(),
            binding: "F10".into(),
            mode: "silent".into(),
            task_id: "typos".into(),
        };
        let request =
            match hotkey_action(0, false, Value::Null, None, true, Some(&custom), "silent") {
                HotkeyAction::Capture(request) => request,
                _ => panic!("an idle press is a capture"),
            };
        assert_eq!(request.name, "capture");
        assert_eq!(request.args["taskId"].as_str(), Some("typos"));
        assert_eq!(request.args["mode"].as_str(), Some("silent"));
    }

    #[test]
    fn a_hotkey_press_while_busy_cancels_on_silent_and_cancels_or_queues_on_panel() {
        // The silent binding is the documented cancel gesture while an operation runs.
        let silent = binding("silent");
        match hotkey_action(
            9,
            true,
            json!(3),
            Some("capture"),
            false,
            Some(&silent),
            "silent",
        ) {
            HotkeyAction::Cancel { job, operation } => {
                assert_eq!(job, 9);
                assert_eq!(operation, json!(3));
            }
            _ => panic!("a busy silent press cancels instead of queueing"),
        }
        let review = binding("review");
        // During correction, F9 panel press returns CancelAndCapture (newest selection wins).
        assert!(matches!(
            hotkey_action(
                9,
                true,
                json!(3),
                Some("capture"),
                false,
                Some(&review),
                "review"
            ),
            HotkeyAction::CancelAndCapture { .. }
        ));
        // During model load, F9 panel press returns QueueCapture (captures immediately without window raise).
        assert!(matches!(
            hotkey_action(
                9,
                true,
                json!(3),
                Some("load"),
                false,
                Some(&review),
                "review"
            ),
            HotkeyAction::QueueCapture(_)
        ));
        // Regression: during load_on_capture (the F9 path), a panel press queues
        // the capture instead of cancelling the in-flight load and restarting
        // it from zero on every press.
        assert!(matches!(
            hotkey_action(
                9,
                true,
                json!(3),
                Some("load_on_capture"),
                false,
                Some(&review),
                "review"
            ),
            HotkeyAction::QueueCapture(_)
        ));
        // During download or other non-correction operations, F9 returns ShowBusy.
        assert!(matches!(
            hotkey_action(
                9,
                true,
                json!(3),
                Some("download_start"),
                false,
                Some(&review),
                "review"
            ),
            HotkeyAction::ShowBusy
        ));
        assert!(matches!(
            hotkey_action(9, true, json!(3), None, false, None, "review"),
            HotkeyAction::ShowBusy
        ));
        assert!(matches!(
            hotkey_action(9, true, json!(3), None, false, None, "silent"),
            HotkeyAction::Cancel { .. }
        ));
    }

    #[test]
    fn hotkey_during_load_queues_capture_and_never_shows_window() {
        let review = binding("review");
        let action = hotkey_action(
            0,
            true,
            json!(1),
            Some("load"),
            false,
            Some(&review),
            "review",
        );
        match action {
            HotkeyAction::QueueCapture(request) => {
                assert_eq!(request.name, "capture");
                assert_eq!(request.args["mode"], "panel");
            }
            other => panic!("expected QueueCapture, got {other:?}"),
        }
    }

    #[test]
    fn pending_capture_latest_press_wins() {
        let controller = fixture(initial_view("review")).0;
        let req1 = Request {
            name: "capture".into(),
            job: 1,
            args: json!({"trigger": 0x78, "mode": "panel"}),
        };
        let req2 = Request {
            name: "capture".into(),
            job: 2,
            args: json!({"trigger": 0x78, "mode": "panel"}),
        };
        {
            let mut state = controller.shared.lock().unwrap();
            state.pending_capture = Some(req1);
            assert_eq!(state.pending_capture.as_ref().unwrap().job, 1);
            state.pending_capture = Some(req2);
            assert_eq!(state.pending_capture.as_ref().unwrap().job, 2);
        }
    }

    #[test]
    fn queued_capture_runs_after_unload_settles() {
        let review = binding("review");
        let action = hotkey_action(
            0,
            true,
            json!(1),
            Some("model_unload"),
            false,
            Some(&review),
            "review",
        );
        assert!(matches!(action, HotkeyAction::QueueCapture(_)));
    }

    #[test]
    fn startup_autoload_keeps_a_login_launch_dismissed_but_a_user_load_does_not() {
        let view = json!({
            "job": 0, "busy": false, "workerAlive": true, "eligible": false,
            "cancelled": false, "availability": "Unloaded", "modelState": "Unloaded",
            "operation": 0, "windowDismissed": true, "status": "Idle", "view": "review"
        });
        let request = || Request {
            name: "load".into(),
            job: 0,
            args: json!({}),
        };
        let (controller, receiver) = fixture(view.clone());
        enqueue_startup_load(&controller, request()).unwrap();
        assert!(receiver.try_recv().is_ok());
        assert_eq!(
            controller.shared.lock().unwrap().view["windowDismissed"],
            true
        );
        let (controller, receiver) = fixture(view);
        enqueue(&controller, request()).unwrap();
        assert!(receiver.try_recv().is_ok());
        assert_eq!(
            controller.shared.lock().unwrap().view["windowDismissed"],
            false
        );
    }

    #[test]
    fn load_press_during_load_is_coalesced_not_refused_as_busy() {
        // Regression: pressing Load in Settings while a capture-triggered load
        // is still running used to fail with the generic busy refusal even
        // though the requested load was already in flight.
        let (controller, receiver) = fixture(json!({
            "job": 0, "busy": true, "workerAlive": true, "eligible": false,
            "cancelled": false, "availability": "Loading",
            "operationName": "load_on_capture", "modelState": "Loading",
            "status": "Loading model."
        }));
        let result = enqueue_checked(
            &controller,
            Request {
                name: "load".into(),
                job: 0,
                args: json!({}),
            },
            None,
            false,
        );
        assert_eq!(result, Ok(()));
        assert!(
            receiver.try_recv().is_err(),
            "a coalesced load must not enqueue a second operation"
        );
        let state = controller.shared.lock().unwrap();
        assert_eq!(
            state.view["status"],
            "Model is already loading. No new load was started."
        );

        // A Load press during a non-load operation is still refused as busy.
        let (controller, _receiver) = fixture(json!({
            "job": 1, "busy": true, "workerAlive": true, "eligible": true,
            "cancelled": false, "availability": "Ready",
            "operationName": "capture", "modelState": "Ready",
            "status": "Correcting."
        }));
        let result = enqueue_checked(
            &controller,
            Request {
                name: "load".into(),
                job: 1,
                args: json!({}),
            },
            None,
            false,
        );
        assert_eq!(
            result,
            Err("Busy. The next selection is not queued.".to_string())
        );
    }

    #[test]
    fn busy_notice_does_not_raise_window() {
        let (notice, kind) = busy_notice();
        assert!(!notice.is_empty());
        assert_eq!(kind, osd::OsdKind::Info);
    }

    #[test]
    fn a_verified_silent_result_is_applied_exactly_once_and_never_copied() {
        let shared = shared(verified_view());
        let (mut job, mut captured, mut review) = (None, None, None);
        let applies = std::cell::Cell::new(0);
        let notice = silent_finish_with(
            &shared,
            true,
            &mut job,
            &mut captured,
            &mut review,
            &None,
            |text, _| {
                applies.set(applies.get() + 1);
                assert_eq!(text, "The corrected text.");
                Ok(SilentDelivery::Applied(text.chars().count(), "verified"))
            },
        );
        assert_eq!(applies.get(), 1, "silent delivery applies exactly once");
        assert_eq!(notice, silent_applied_notice(19));
        assert!(silent_notice_is_success(&notice));
        assert_eq!(silent_osd_summary(&notice), "Correction applied.");
        assert!(notice.contains("not semantic screening"));
        let view = shared.lock().unwrap().view.clone();
        assert_eq!(
            view["job"].as_u64(),
            Some(0),
            "the applied proof is released"
        );
        assert_eq!(view["revision"].as_u64(), Some(10));
        assert!(view["corrected"].is_null());
        assert!(view["delivery"].is_null());
        assert!(view["undoExpiresAt"].is_null());
        assert_eq!(view["undoAvailable"], false);
        assert_eq!(view["undoCopyOriginal"], false);
        assert_eq!(view["eligible"], false);
        assert_eq!(view["status"].as_str(), Some(notice.as_str()));
        assert!(job.is_none() && captured.is_none() && review.is_none());
    }

    #[test]
    fn a_silent_replacement_refused_before_paste_reports_the_clipboard_fallback() {
        let shared = shared(verified_view());
        let (mut job, mut captured, mut review) = (None, None, None);
        let notice = silent_finish_with(
            &shared,
            true,
            &mut job,
            &mut captured,
            &mut review,
            &None,
            |_, _| {
                Ok(SilentDelivery::Copied(
                    19,
                    "refused(target_mismatch)".into(),
                ))
            },
        );
        assert!(notice.contains("could not apply the correction"));
        assert!(notice.contains("refused(target_mismatch)"));
        assert!(notice.contains("copied 19 characters to the clipboard instead"));
        assert!(!silent_notice_is_success(&notice));
        assert_eq!(
            silent_osd_summary(&notice),
            "Could not apply. Copied corrected text instead."
        );
        assert_eq!(shared.lock().unwrap().view["job"].as_u64(), Some(0));
    }

    #[test]
    fn an_unverified_silent_paste_asks_the_owner_to_check_the_editor() {
        let shared = shared(verified_view());
        let (mut job, mut captured, mut review) = (None, None, None);
        let notice = silent_finish_with(
            &shared,
            true,
            &mut job,
            &mut captured,
            &mut review,
            &None,
            |_, _| {
                Ok(SilentDelivery::Unverified(
                    "uncertain(readback_mismatch)".into(),
                ))
            },
        );
        assert!(notice.contains("pasted the correction but could not verify it"));
        assert!(!silent_notice_is_success(&notice));
        assert_eq!(
            silent_osd_summary(&notice),
            "Applied but unverified. Check your editor."
        );
    }

    #[test]
    fn an_unchanged_silent_result_leaves_the_document_alone_and_releases_the_proof() {
        let mut view = verified_view();
        view["corrected"] = view["original"].clone();
        let shared = shared(view);
        let (mut job, mut captured, mut review) = (None, None, None);
        let notice = silent_finish_with(
            &shared,
            true,
            &mut job,
            &mut captured,
            &mut review,
            &None,
            |_, _| panic!("unchanged text must not be applied or copied"),
        );
        assert_eq!(silent_osd_summary(&notice), SILENT_NO_CHANGES);
        let view = &shared.lock().unwrap().view;
        assert_eq!(view["job"], 0);
        assert_eq!(view["eligible"], false);
        assert_eq!(view["status"], SILENT_NO_CHANGES);
    }

    #[test]
    fn a_non_verified_silent_outcome_applies_nothing_and_reports_the_reason() {
        let cases = [
            ("result gates", {
                let mut view = verified_view();
                view["eligible"] = false.into();
                view
            }),
            ("cancelled", {
                let mut view = verified_view();
                view["cancelled"] = true.into();
                view
            }),
            ("selection changed", {
                let mut view = verified_view();
                view["taskChanged"] = true.into();
                view
            }),
            ("no complete correction", {
                let mut view = verified_view();
                view["corrected"] = Value::Null;
                view
            }),
        ];
        for (reason, view) in cases {
            let shared = shared(view);
            let (mut job, mut captured, mut review) = (None, None, None);
            let applies = std::cell::Cell::new(0);
            let notice = silent_finish_with(
                &shared,
                true,
                &mut job,
                &mut captured,
                &mut review,
                &None,
                |_, _| -> Result<SilentDelivery, String> {
                    applies.set(applies.get() + 1);
                    Ok(SilentDelivery::Applied(0, "verified"))
                },
            );
            assert_eq!(applies.get(), 0, "nothing is applied on {reason}");
            assert!(
                notice.contains(reason),
                "the notice names the real reason: {notice}"
            );
            assert!(notice.contains("Nothing was replaced or pasted"));
            let state = shared.lock().unwrap();
            assert_eq!(
                state.view["job"].as_u64(),
                Some(7),
                "the review state is unchanged"
            );
            assert_eq!(state.view["status"].as_str(), Some(notice.as_str()));
        }
    }

    #[test]
    fn a_failed_silent_delivery_reports_the_reason_and_keeps_the_proof_for_recovery() {
        let shared = shared(verified_view());
        let (mut job, mut captured, mut review) = (None, None, None);
        let notice = silent_finish_with(
            &shared,
            true,
            &mut job,
            &mut captured,
            &mut review,
            &None,
            |_, _| Err("clipboard unavailable".into()),
        );
        assert!(notice.contains("could not deliver the corrected text"));
        assert!(notice.contains("clipboard unavailable"));
        assert!(notice.contains("Nothing was replaced or pasted"));
        let view = shared.lock().unwrap().view.clone();
        assert_eq!(
            view["job"].as_u64(),
            Some(7),
            "the proof stays for an explicit Copy"
        );
        assert_eq!(view["corrected"].as_str(), Some("The corrected text."));
    }

    #[test]
    fn the_explicit_copy_path_takes_the_whole_text_or_refuses_it() {
        assert_eq!(clipboard_text("hello").unwrap(), "hello");
        assert_eq!(clipboard_text("").unwrap(), "");
        assert!(
            clipboard_text("a\0b").is_err(),
            "NUL text is refused, never stripped"
        );
        assert!(clipboard_text(&"é".repeat(100_000)).is_ok());
        assert!(
            clipboard_text(&"é".repeat(100_001)).is_err(),
            "clipboard text is never truncated"
        );
    }

    #[test]
    fn user_recovery_text_uses_the_configured_review_binding() {
        let view = json!({"reviewBinding": "Ctrl+Alt+K"});
        let text = binding_instruction(
            &view,
            "Review discarded. Select a fresh target and press F9.",
        );
        assert!(text.contains("press Ctrl+Alt+K"));
        assert!(!text.contains("F9"));
    }

    #[test]
    fn a_silent_failure_names_the_configured_binding_not_the_review_key() {
        let unsupported = silent_reason(
            capture_reason(&parse_refusal("refused(unsupported) during capture").unwrap()),
            "F10",
        );
        assert!(unsupported.starts_with("Silent mode: "));
        assert!(unsupported.contains("press F10 there"));
        assert!(!unsupported.contains("press F9"));
        let own_window = silent_reason(
            capture_reason(&parse_refusal("refused(own_window) during capture").unwrap()),
            "Ctrl+Alt+F8",
        );
        assert!(own_window.contains("press Ctrl+Alt+F8 there"));
        assert!(!own_window.contains("press F9"));
    }

    #[test]
    fn a_silent_capture_supersedes_a_retained_review_and_still_obeys_busy() {
        let request = || Request {
            name: "capture".into(),
            job: 7,
            args: json!({"trigger": 0x79, "taskId": "spelling", "mode": "silent", "binding": "F10"}),
        };
        let retained = json!({"job":7,"revision":9,"operation":3,"busy":false,
            "eligible":false,"modelState":"Ready",
            "delivery":{"outcome":"refused(stale_original)"}});
        let (controller, receiver) = fixture(retained);
        assert!(enqueue(&controller, request()).is_ok());
        let queued = receiver.try_recv().unwrap();
        assert_eq!(queued.name, "capture");
        assert_eq!(queued.args["mode"], "silent");

        let verified = json!({"job":7,"revision":9,"operation":3,"busy":false,
            "eligible":false,"modelState":"Ready","delivery":{"outcome":"verified"}});
        let (controller, receiver) = fixture(verified);
        assert!(enqueue(&controller, request()).is_ok());
        let queued = receiver.try_recv().unwrap();
        assert_eq!(queued.name, "capture");
        assert_eq!(queued.args["mode"].as_str(), Some("silent"));

        let busy = json!({"job":0,"revision":0,"operation":0,"busy":true,"modelState":"Ready"});
        let (controller, receiver) = fixture(busy);
        let mut idle = request();
        idle.job = 0;
        assert!(enqueue(&controller, idle).is_err());
        assert!(matches!(
            receiver.try_recv(),
            Err(mpsc::TryRecvError::Empty)
        ));
    }

    #[test]
    fn silent_mode_survives_the_load_on_capture_rewrite() {
        let (controller, receiver) = fixture(json!({
            "job":0,"revision":0,"operation":0,"busy":false,"modelState":"Unloaded"
        }));
        enqueue(
            &controller,
            Request {
                name: "capture".into(),
                job: 0,
                args: json!({"trigger":0x79,"taskId":"spelling","mode":"silent","binding":"F10",
                    "captureOrigin":{"window":123,"pid":456,"control":789}}),
            },
        )
        .unwrap();
        let queued = receiver.try_recv().unwrap();
        assert_eq!(queued.name, "load_on_capture");
        assert_eq!(queued.args["mode"].as_str(), Some("silent"));
        assert_eq!(queued.args["binding"].as_str(), Some("F10"));
        assert_eq!(queued.args["trigger"].as_u64(), Some(0x79));
        assert_eq!(queued.args["taskId"].as_str(), Some("spelling"));
        assert_eq!(
            queued.args["captureOrigin"],
            json!({"window":123,"pid":456,"control":789})
        );
    }

    #[test]
    fn a_silent_copy_is_recorded_as_copied_never_verified() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("stet-silent-history-{stamp}"));
        std::fs::create_dir_all(&root).unwrap();
        let mut host = Host::open(root, None);
        host.history.set_enabled(true).unwrap();
        host.history
            .record("job-1", "spelling", "teh text", "the text")
            .unwrap();
        let shared = Arc::new(Mutex::new(Shared {
            view: json!({}),
            cancel: CancellationToken::new(),
            native_cancel: Cancellation::default(),
            native_epochs: None,
            host: Some(host),
            undo_clear_requested: false,
            cancelled_by_close: false,
            pending_capture: None,
            pending_rerun: None,
            capture_notify: Arc::new(tokio::sync::Notify::new()),
            edit_completion: None,
            idle_touch_requested: false,
        }));
        mark_history_copied(&shared, &Some("job-1".to_owned()));
        let state = shared.lock().unwrap();
        let entry = &state.host.as_ref().unwrap().history.view()["entries"][0];
        assert_eq!(entry["delivery"], "copied");
        assert_eq!(entry["undoAuthority"], false);
    }

    #[test]
    fn emergency_panic_formatting_redacts_payload_and_user_paths() {
        let (stderr_line, log_line) =
            format_emergency_panic(r"C:\Users\SecretAccount\src\main.rs", 42, 1_700_000_000);
        assert_eq!(
            stderr_line,
            "stet panic at src.main.rs_42: panic recorded (payload redacted)"
        );
        assert_eq!(
            log_line,
            "[1700000000] src.main.rs_42 - panic recorded (payload redacted)"
        );
        assert!(!stderr_line.to_ascii_lowercase().contains("secretaccount"));
        assert!(!log_line.to_ascii_lowercase().contains("secretaccount"));
    }

    #[test]
    fn parse_refusal_bounds_code_length_to_64() {
        let max_code = "a".repeat(64);
        assert_eq!(
            parse_refusal(&format!("refused({max_code}) during capture"))
                .expect("64-char code is allowed")
                .code,
            max_code
        );
        let over_limit = "a".repeat(65);
        assert!(parse_refusal(&format!("refused({over_limit}) during capture")).is_none());
    }

    #[test]
    fn parse_refusal_extracts_safe_stage_without_exposing_it_in_ui_prose() {
        let parsed = parse_refusal(
            "refused(ambiguous) during capture; UIA control type 50004; HRESULT 0x80004002; stage text_pattern_ambiguous_repeated",
        )
        .expect("refusal with stage must parse");
        assert_eq!(parsed.code, "ambiguous");
        assert_eq!(parsed.control_type, Some(50004));
        assert_eq!(parsed.hresult, Some(0x8000_4002));
        assert_eq!(parsed.stage, Some("text_pattern_ambiguous_repeated"));
        let prose = capture_reason(&parsed);
        assert!(
            !prose.contains("text_pattern_ambiguous_repeated"),
            "{prose}"
        );
        assert!(!prose.contains("50004"), "{prose}");

        for bad_stage in ["Invalid Stage", "too-long-dash", &"s".repeat(49), ""] {
            let raw = format!("refused(ambiguous) during capture; stage {bad_stage}");
            let parsed = parse_refusal(&raw).expect("base refusal still parses");
            assert_eq!(
                parsed.stage, None,
                "bad stage {bad_stage:?} must be ignored"
            );
        }
    }

    #[test]
    fn pending_capture_prepare_resets_cancellation_and_reopens_panel_window() {
        let cancel = CancellationToken::new();
        cancel.cancel();
        let native_cancel = Cancellation::default();
        native_cancel.cancel();
        let mut shared = Shared {
            view: json!({
                "windowDismissed": true,
                "cancelled": true,
                "busy": false,
                "eligible": true,
                "operation": 5,
                "lastFailure": {"operation": "capture", "reason": "older error"},
                "previousFailure": null
            }),
            cancel,
            native_cancel,
            native_epochs: None,
            host: None,
            undo_clear_requested: false,
            cancelled_by_close: false,
            pending_capture: None,
            pending_rerun: None,
            capture_notify: Arc::new(tokio::sync::Notify::new()),
            edit_completion: None,
            idle_touch_requested: false,
        };
        let mut req = Request {
            name: "capture".into(),
            job: 0,
            args: json!({"trigger": 0x78, "mode": "panel", "binding": "F9", "taskId": "spelling"}),
        };
        prepare_pending_capture(&mut shared, &mut req, false);
        assert_eq!(req.name, "load_on_capture");
        assert_eq!(req.args["mode"], "panel");
        assert_eq!(req.args["binding"], "F9");
        assert_eq!(req.args["taskId"], "spelling");
        assert!(!shared.cancel.is_cancelled());
        assert!(!shared.native_cancel.is_cancelled());
        assert_eq!(shared.view["cancelled"], false);
        assert_eq!(shared.view["busy"], true);
        assert_eq!(shared.view["operationName"], "load_on_capture");
        assert_eq!(shared.view["operationPhase"], "Loading model");
        assert_eq!(shared.view["operation"], 6);
        assert_eq!(shared.view["eligible"], false);
        assert_eq!(shared.view["previousFailure"]["reason"], "older error");
        assert_eq!(shared.view["lastFailure"], Value::Null);
        assert_eq!(shared.view["windowDismissed"], false);
    }

    #[test]
    fn pending_capture_silent_preserves_dismissed_window_and_ready_capture_name() {
        let cancel = CancellationToken::new();
        cancel.cancel();
        let native_cancel = Cancellation::default();
        native_cancel.cancel();
        let mut shared = Shared {
            view: json!({
                "windowDismissed": true,
                "cancelled": true,
                "busy": false,
                "eligible": true,
                "operation": 2,
                "lastFailure": null,
                "previousFailure": null
            }),
            cancel,
            native_cancel,
            native_epochs: None,
            host: None,
            undo_clear_requested: false,
            cancelled_by_close: false,
            pending_capture: None,
            pending_rerun: None,
            capture_notify: Arc::new(tokio::sync::Notify::new()),
            edit_completion: None,
            idle_touch_requested: false,
        };
        let mut req = Request {
            name: "capture".into(),
            job: 0,
            args: json!({"trigger": 0x79, "mode": "silent", "binding": "F10", "taskId": "full"}),
        };
        prepare_pending_capture(&mut shared, &mut req, true);
        assert_eq!(req.name, "capture");
        assert!(!shared.cancel.is_cancelled());
        assert!(!shared.native_cancel.is_cancelled());
        assert_eq!(shared.view["busy"], true);
        assert_eq!(shared.view["operationName"], "capture");
        assert_eq!(shared.view["operationPhase"], "Capturing selection");
        assert_eq!(shared.view["operation"], 3);
        assert_eq!(shared.view["eligible"], false);
        assert_eq!(shared.view["windowDismissed"], true);
    }

    #[test]
    fn prepared_load_capture_preserves_selection_and_silent_view_isolation() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("stet-load-capture-{stamp}"));
        std::fs::create_dir_all(&root).unwrap();
        let mut host = Host::open(root, None);
        host.view = "settings".into();
        let shared = Arc::new(Mutex::new(Shared {
            view: json!({"view": "settings", "windowDismissed": true}),
            cancel: CancellationToken::new(),
            native_cancel: Cancellation::default(),
            native_epochs: None,
            host: Some(host),
            undo_clear_requested: false,
            cancelled_by_close: false,
            pending_capture: None,
            pending_rerun: None,
            capture_notify: Arc::new(tokio::sync::Notify::new()),
            edit_completion: None,
            idle_touch_requested: false,
        }));
        {
            let mut state = shared.lock().unwrap();
            apply_prepared_load_capture_view(
                &mut state.view,
                14,
                "raw input",
                json!({"method": "uia"}),
                "full",
                "gentle",
                Some("formal"),
            );
            assert_eq!(state.view["job"], 14);
            assert_eq!(state.view["original"], "raw input");
            assert_eq!(state.view["captureInfo"]["method"], "uia");
            assert_eq!(state.view["capturedTask"], "full");
            assert_eq!(state.view["capturedStrength"], "gentle");
            assert_eq!(state.view["capturedTemplate"], "formal");
            assert_eq!(state.view["windowDismissed"], true);
        }
        assert_eq!(capture_view(&shared, true), None);
        assert_eq!(
            shared.lock().unwrap().host.as_ref().unwrap().view,
            "settings"
        );
        {
            let mut state = shared.lock().unwrap();
            apply_prepared_load_capture_view(
                &mut state.view,
                15,
                "panel input",
                json!(null),
                "spelling",
                "medium",
                None,
            );
            assert_eq!(state.view["windowDismissed"], true);
        }
        assert_eq!(capture_view(&shared, false), Some("review"));
        assert_eq!(shared.lock().unwrap().host.as_ref().unwrap().view, "review");
    }

    #[test]
    fn is_chunk_noop_detects_lfm3_legacy_and_generic_noop_chunks() {
        let lfm3_noop = json!({
            "messages": [
                {"role": "system", "content": "sys"},
                {"role": "user", "content": r#"{"draft":"hello"}"#}
            ],
            "raw_output": r#"{"corrected": "hello"}"#
        });
        assert!(is_chunk_noop(&lfm3_noop));

        let lfm3_changed = json!({
            "messages": [
                {"role": "system", "content": "sys"},
                {"role": "user", "content": r#"{"draft":"hello"}"#}
            ],
            "raw_output": r#"{"corrected":"Hello."}"#
        });
        assert!(!is_chunk_noop(&lfm3_changed));

        let legacy_noop = json!({
            "messages": [
                {"role": "system", "content": "sys"},
                {"role": "user", "content": r#"{"text":"hello"}"#}
            ],
            "raw_output": r#"{"errors":[],"text":"hello"}"#
        });
        assert!(is_chunk_noop(&legacy_noop));

        let generic_noop = json!({
            "messages": [
                {"role": "system", "content": "sys"},
                {"role": "user", "content": "STET_CONTENT_0_BEGIN\nhello\nSTET_CONTENT_0_END"}
            ],
            "raw_output": "hello"
        });
        assert!(is_chunk_noop(&generic_noop));

        let generic_changed = json!({
            "messages": [
                {"role": "system", "content": "sys"},
                {"role": "user", "content": "STET_CONTENT_0_BEGIN\nhello\nSTET_CONTENT_0_END"}
            ],
            "raw_output": "Hello."
        });
        assert!(!is_chunk_noop(&generic_changed));

        let whitespace_only = json!({
            "messages": [
                {"role": "system", "content": "sys"},
                {"role": "user", "content": r#"{"draft":"   "}"#}
            ],
            "raw_output": r#"{"corrected":"   "}"#
        });
        assert!(!is_chunk_noop(&whitespace_only));

        let spelling_map = json!({
            "messages": [
                {"role": "system", "content": "sys"},
                {"role": "user", "content": r#"{"hello":null}"#}
            ],
            "raw_output": r#"{"hello":"hello"}"#
        });
        assert!(!is_chunk_noop(&spelling_map));
    }

    #[test]
    fn rc1_delivery_reason_handles_stale_job_shortcut_target_and_sidecar() {
        assert_eq!(delivery_reason("verified"), "Replacement verified.");
        assert_eq!(delivery_reason("applied"), "Replacement applied.");
        assert!(delivery_settled("verified"));
        assert!(delivery_settled("applied"));
        assert!(!delivery_settled("uncertain(no_receipt)"));
        assert_eq!(
            undo_reason("applied"),
            "Undo applied. The original text is back."
        );
        assert!(delivery_reason("refused(stale_job)").contains("Retry replacement or Discard"));
        assert!(
            delivery_reason("refused(stale_job) during replace")
                .contains("Retry replacement or Discard")
        );
        assert!(
            delivery_reason("refused(shortcut_target_changed) during replace")
                .contains("focus moved away from the editor")
        );
        assert!(
            delivery_reason("refused(clipboard_recovery_pending) during replace")
                .contains("earlier clipboard is still held for recovery")
        );
        assert!(
            delivery_reason("sidecar unresponsive")
                .contains("Replacement was refused before any paste")
        );
        assert!(
            delivery_reason("refused(helper_protocol) during replace")
                .contains("editor helper stopped responding")
        );
    }

    #[test]
    fn delivery_view_always_carries_proof_consumed() {
        // Regression: the undo site's hand-copied delivery JSON omitted
        // proofConsumed, forcing the webview to infer it from events == 0.
        // Both sites now build the verdict through delivery_view.
        let delivery = stet_v2_native::Delivery {
            outcome: "refused(helper_protocol)".into(),
            clipboard: "untouched".into(),
            inserted_events: 0,
            receipt: false,
            proof_consumed: false,
            undo_available: false,
            undo_copy_original: false,
            partial_clipboard_restore: false,
        };
        let verdict = delivery_view(&delivery);
        assert_eq!(verdict["proofConsumed"], false);
        assert_eq!(verdict["outcome"], "refused(helper_protocol)");
        assert_eq!(verdict["events"], 0);
    }

    #[test]
    fn rc2_is_streaming_view_and_record_rejected_and_apply_load_capture_preserve_revisions() {
        assert!(!is_streaming_view(&json!({
            "busy": true,
            "corrected": Value::Null,
            "job": 5,
            "operationPhase": "Loading model"
        })));
        assert!(!is_streaming_view(&json!({
            "busy": true,
            "corrected": Value::Null,
            "job": 5,
            "operationPhase": "Restarting model"
        })));
        assert!(is_streaming_view(&json!({
            "busy": true,
            "corrected": Value::Null,
            "job": 5,
            "operationPhase": "Correcting"
        })));

        let shared = shared(json!({
            "job": 5,
            "revision": 3,
            "eligible": true,
            "corrected": "Old",
            "segments": [{"id": 1, "text": "Old"}],
            "delivery": {"outcome": "failed"},
            "retryArmed": true
        }));
        record_rejected(
            &shared,
            5,
            "admission_layout_mismatch",
            "Layout changed",
            "Draft",
        );
        {
            let state = shared.lock().unwrap();
            assert_eq!(state.view["revision"], 4);
            assert_eq!(state.view["eligible"], false);
            assert_eq!(state.view["rejected"]["text"], "Draft");
        }
        {
            let mut state = shared.lock().unwrap();
            apply_prepared_load_capture_view(
                &mut state.view,
                6,
                "Fresh input",
                Value::Null,
                "full",
                "full",
                None,
            );
            assert_eq!(state.view["job"], 6);
            assert_eq!(state.view["revision"], 5);
            assert!(state.view["corrected"].is_null());
            assert_eq!(state.view["segments"], json!([]));
            assert!(state.view["rejected"].is_null());
            assert!(state.view["delivery"].is_null());
            assert_eq!(state.view["retryArmed"], false);
            assert_eq!(state.view["eligible"], false);
        }
    }

    #[test]
    fn h2_settle_failure_cancelled_skips_last_failure_and_retry_failure_clears_retry_armed() {
        let shared = shared(json!({
            "job": 4,
            "corrected": Value::Null,
            "lastFailure": { "operation": "capture", "reason": "stale" },
            "retryArmed": true,
            "eligible": true,
            "status": "Prior status"
        }));
        settle_failure(&shared, "capture", "Capture cancelled".into(), true);
        {
            let state = shared.lock().unwrap();
            assert!(state.view["lastFailure"].is_null());
            assert_eq!(state.view["eligible"], false);
            assert_eq!(
                state.view["status"],
                "Correction cancelled \u{2014} nothing was applied."
            );
        }

        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("stet-h2-retry-{stamp}"));
        std::fs::create_dir_all(&root).unwrap();
        let host = Host::open(root, None);
        let shared_retry = Arc::new(Mutex::new(Shared {
            view: json!({
                "job": 8,
                "corrected": "Done",
                "retryArmed": true,
                "eligible": true,
                "lastFailure": Value::Null
            }),
            cancel: CancellationToken::new(),
            native_cancel: Cancellation::default(),
            native_epochs: None,
            host: Some(host),
            undo_clear_requested: false,
            cancelled_by_close: false,
            pending_capture: None,
            pending_rerun: None,
            capture_notify: Arc::new(tokio::sync::Notify::new()),
            edit_completion: None,
            idle_touch_requested: false,
        }));
        settle_failure(
            &shared_retry,
            "retry_capture",
            "Selection lost.".into(),
            false,
        );
        let state = shared_retry.lock().unwrap();
        assert_eq!(state.view["retryArmed"], false);
        assert_eq!(state.view["lastFailure"]["operation"], "capture");
        assert_eq!(state.view["lastFailure"]["reason"], "Selection lost.");
    }

    #[test]
    fn capture_origin_is_own_window_matches_current_pid_only() {
        let own = json!({"captureOrigin": {"window": 1, "pid": std::process::id(), "control": 2}});
        let foreign = json!({"captureOrigin": {"window": 1, "pid": std::process::id().wrapping_add(1), "control": 2}});
        assert!(capture_origin_is_own_window(&own));
        assert!(!capture_origin_is_own_window(&foreign));
        assert!(!capture_origin_is_own_window(&json!({})));
    }

    #[test]
    fn retry_armed_expires_after_ttl_and_clears_itself() {
        let mut fresh = json!({"retryArmed": true, "retryArmedAtMs": 1_000});
        assert!(take_retry_armed(&mut fresh, 1_000 + RETRY_ARMED_TTL_MS));
        assert_eq!(fresh["retryArmed"], true);

        assert!(!take_retry_armed(
            &mut fresh,
            1_000 + RETRY_ARMED_TTL_MS + 1
        ));
        assert_eq!(fresh["retryArmed"], false);
        assert!(fresh["retryArmedAtMs"].is_null());

        let mut legacy = json!({"retryArmed": true});
        assert!(take_retry_armed(&mut legacy, 999_999));
        assert_eq!(legacy["retryArmed"], true);
    }

    #[test]
    fn s6_forced_redaction_redacts_tray_export_even_when_diagnostics_redact_text_is_false() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("stet-s6-redact-{stamp}"));
        std::fs::create_dir_all(&root).unwrap();
        let mut host = Host::open(root, None);
        host.set_diagnostic_recording(true).unwrap();
        host.settings
            .set("diagnostics.redact_text", json!(false))
            .unwrap();
        host.record_diagnostic(&json!({
            "original": "SECRET_ORIGINAL_TEXT",
            "provisional_output": "SECRET_MODEL_OUTPUT",
        }))
        .unwrap();
        let shared = Arc::new(Mutex::new(Shared {
            view: json!({}),
            cancel: CancellationToken::new(),
            native_cancel: Cancellation::default(),
            native_epochs: None,
            host: Some(host),
            undo_clear_requested: false,
            cancelled_by_close: false,
            pending_capture: None,
            pending_rerun: None,
            capture_notify: Arc::new(tokio::sync::Notify::new()),
            edit_completion: None,
            idle_touch_requested: false,
        }));

        let (about_report, redact) = configured_diagnostics(&shared).unwrap();
        assert!(!redact);
        assert!(about_report.contains("SECRET_ORIGINAL_TEXT"));

        let tray_report = export_diagnostics_with_redaction(&shared, true).unwrap();
        assert!(!tray_report.contains("SECRET_ORIGINAL_TEXT"));
        assert!(!tray_report.contains("SECRET_MODEL_OUTPUT"));
    }

    #[test]
    fn rerun_while_correcting_cancels_current_run_and_queues_pending_rerun() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("stet-rerun-busy-{stamp}"));
        std::fs::create_dir_all(&root).unwrap();
        let mut view = initial_view("review");
        view["availability"] = "Ready".into();
        view["modelState"] = "Ready".into();
        view["busy"] = true.into();
        view["job"] = 7.into();
        view["operation"] = 4.into();
        view["operationName"] = "capture".into();
        view["operationPhase"] = "Correcting".into();
        view["original"] = "captured original".into();
        let (controller, _receiver) = fixture(view);
        {
            let mut state = controller.shared.lock().unwrap();
            state.host = Some(Host::open(root, None));
            state.pending_capture = Some(Request {
                name: "capture".into(),
                job: 0,
                args: json!({}),
            });
        }
        enqueue(
            &controller,
            Request {
                name: "rerun".into(),
                job: 7,
                args: json!({"templateId": "professional"}),
            },
        )
        .expect("template rerun while correcting should cancel and queue cleanly");

        let mut state = controller.shared.lock().unwrap();
        assert!(state.cancel.is_cancelled());
        assert!(state.native_cancel.is_cancelled());
        assert!(state.pending_capture.is_none());
        let mut queued = state
            .pending_rerun
            .take()
            .expect("pending_rerun must be queued");
        assert_eq!(queued.args["templateId"], "professional");

        prepare_pending_rerun(&mut state, &mut queued);
        assert!(!state.cancel.is_cancelled());
        assert!(!state.native_cancel.is_cancelled());
        assert_eq!(state.view["busy"], true);
        assert_eq!(state.view["cancelled"], false);
        assert_eq!(state.view["operationName"], "rerun");
        assert_eq!(state.view["operationPhase"], "Correcting");
        assert_eq!(state.view["operation"], 5);
    }

    #[test]
    fn rerun_while_busy_refuses_loading_phase_invalid_template_or_unready_idle_rerun() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("stet-rerun-refuse-{stamp}"));
        std::fs::create_dir_all(&root).unwrap();
        let mut loading_view = initial_view("review");
        loading_view["availability"] = "Loading".into();
        loading_view["busy"] = true.into();
        loading_view["job"] = 3.into();
        loading_view["operationName"] = "load_on_capture".into();
        loading_view["operationPhase"] = "Loading model".into();
        let (loading_ctrl, _) = fixture(loading_view);
        loading_ctrl.shared.lock().unwrap().host = Some(Host::open(root.join("load"), None));
        assert!(
            enqueue(
                &loading_ctrl,
                Request {
                    name: "rerun".into(),
                    job: 3,
                    args: json!({"templateId": "professional"}),
                }
            )
            .is_err()
        );
        assert!(!loading_ctrl.shared.lock().unwrap().cancel.is_cancelled());

        let mut correcting_view = initial_view("review");
        correcting_view["availability"] = "Ready".into();
        correcting_view["busy"] = true.into();
        correcting_view["job"] = 3.into();
        correcting_view["operationName"] = "capture".into();
        correcting_view["operationPhase"] = "Correcting".into();
        let (corr_ctrl, _) = fixture(correcting_view);
        corr_ctrl.shared.lock().unwrap().host = Some(Host::open(root.join("corr"), None));
        let invalid_err = enqueue(
            &corr_ctrl,
            Request {
                name: "rerun".into(),
                job: 3,
                args: json!({"templateId": "nonexistent-template"}),
            },
        )
        .expect_err("unknown template must be refused");
        assert!(
            !invalid_err.contains("Settings unavailable"),
            "unexpected error: {invalid_err}"
        );
        let state = corr_ctrl.shared.lock().unwrap();
        assert!(
            !state.cancel.is_cancelled(),
            "invalid template must not cancel active run"
        );
        assert!(state.pending_rerun.is_none());

        let mut unloaded_view = initial_view("review");
        unloaded_view["availability"] = "Unloaded".into();
        unloaded_view["job"] = 3.into();
        let (unloaded_ctrl, _) = fixture(unloaded_view);
        let err = enqueue(
            &unloaded_ctrl,
            Request {
                name: "rerun".into(),
                job: 3,
                args: json!({"templateId": "professional"}),
            },
        )
        .expect_err("idle rerun without ready model should refuse upfront");
        assert!(err.contains("Load the model"));
    }

    #[test]
    fn stream_preview_hold_handles_retry_catchup_failure_and_reconciled_reset() {
        let render = |raw: &str| raw.to_owned();
        let mut hold = StreamPreviewHold::default();
        assert_eq!(
            hold.push("The quick brown fox", render),
            "The quick brown fox"
        );

        // Retry reset keeps the previous attempt visible until the new attempt catches up.
        assert_eq!(
            hold.reset("", ResetReason::OutputBudget, render),
            "The quick brown fox"
        );
        assert_eq!(hold.push("The", render), "The quick brown fox");
        assert_eq!(hold.displayed(render), "The quick brown fox");
        // If attempt 2 fails mid-stream, finish() preserves the longer held output.
        assert_eq!(hold.finish(false, render), "The quick brown fox");

        // Once attempt 2 reaches or exceeds the held length, the live text takes over.
        assert_eq!(
            hold.push(" quick brown fox jumps", render),
            "The quick brown fox jumps"
        );
        assert_eq!(hold.displayed(render), "The quick brown fox jumps");

        // PreviewReconciled must replace immediately even when shorter than prior output.
        assert_eq!(
            hold.reset("Final text.", ResetReason::PreviewReconciled, render),
            "Final text."
        );
        assert_eq!(hold.displayed(render), "Final text.");
        assert_eq!(hold.finish(true, render), "Final text.");
    }

    #[test]
    fn review_view_snapshot_restores_previous_review_on_load_rollback() {
        let mut view = verified_view();
        let snapshot = ReviewViewSnapshot::capture(&view);
        apply_prepared_load_capture_view(
            &mut view,
            99,
            "New captured text",
            json!({"method": "uia"}),
            "full",
            "light",
            None,
        );
        assert_eq!(view["job"], 99);
        assert_eq!(view["corrected"], Value::Null);

        snapshot.restore(&mut view);
        assert_eq!(view["job"], 7);
        assert_eq!(view["corrected"], "The corrected text.");
        assert_eq!(view["eligible"], true);
        assert_eq!(view["revision"], 9);
    }

    #[test]
    fn cancel_running_work_on_close_cancels_chat_and_preserves_close_status_while_sparing_downloads()
     {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("stet-close-cancel-{stamp}"));
        std::fs::create_dir_all(&root).unwrap();
        let mut host = Host::open(root, None);
        host.chat.busy = true;
        let mut view = initial_view("review");
        view["busy"] = true.into();
        view["job"] = 5.into();
        view["operationName"] = "capture".into();
        view["corrected"] = Value::Null;
        let closed_shared = shared(view);
        {
            let mut state = closed_shared.lock().unwrap();
            state.host = Some(host);
            state.pending_capture = Some(Request {
                name: "capture".into(),
                job: 0,
                args: json!({}),
            });
            state.pending_rerun = Some(Request {
                name: "rerun".into(),
                job: 5,
                args: json!({}),
            });
        }

        cancel_running_work_on_close(&closed_shared);
        {
            let state = closed_shared.lock().unwrap();
            assert!(state.cancel.is_cancelled());
            assert!(state.native_cancel.is_cancelled());
            assert!(state.host.as_ref().unwrap().chat_cancel.is_cancelled());
            assert!(state.pending_capture.is_none());
            assert!(state.pending_rerun.is_none());
            assert!(state.cancelled_by_close);
        }

        settle_failure(&closed_shared, "capture", "Cancelled".into(), true);
        {
            let state = closed_shared.lock().unwrap();
            assert_eq!(
                state.view["status"],
                "Window closed; the running operation was cancelled. Nothing was applied."
            );
            assert!(!state.cancelled_by_close);
        }

        // Downloads must stay exempt from close cancellation.
        let mut dl_view = initial_view("settings");
        dl_view["busy"] = true.into();
        dl_view["operationName"] = "download_start".into();
        let dl_shared = shared(dl_view);
        cancel_running_work_on_close(&dl_shared);
        assert!(!dl_shared.lock().unwrap().cancel.is_cancelled());
    }

    #[test]
    fn explicit_cancel_clears_queued_capture_and_rerun() {
        let mut view = initial_view("review");
        view["busy"] = true.into();
        view["job"] = 4.into();
        view["operation"] = 2.into();
        view["operationName"] = "capture".into();
        let (controller, _receiver) = fixture(view);
        {
            let mut state = controller.shared.lock().unwrap();
            state.pending_capture = Some(Request {
                name: "capture".into(),
                job: 0,
                args: json!({}),
            });
            state.pending_rerun = Some(Request {
                name: "rerun".into(),
                job: 4,
                args: json!({}),
            });
        }
        enqueue(
            &controller,
            Request {
                name: "cancel".into(),
                job: 4,
                args: json!({"operation": 2}),
            },
        )
        .expect("cancel should succeed for active job");
        let state = controller.shared.lock().unwrap();
        assert!(state.cancel.is_cancelled());
        assert!(state.pending_capture.is_none());
        assert!(state.pending_rerun.is_none());
    }

    #[test]
    fn resolve_clipboard_selection_allows_substrings_and_rejects_mismatched_text() {
        assert_eq!(
            resolve_clipboard_selection("Hello world", None).unwrap(),
            "Hello world"
        );
        assert_eq!(
            resolve_clipboard_selection("Hello world", Some("world")).unwrap(),
            "world"
        );
        assert!(resolve_clipboard_selection("Hello world", Some("injected text")).is_err());
    }

    #[test]
    fn restore_preserved_proof_eligibility_keeps_untouched_review_replaceable_after_failed_capture()
    {
        let shared = shared(verified_view());
        set(&shared, |view| view["cancelled"] = true.into());
        settle_failure(&shared, "capture", "No text selected.".into(), false);
        assert_eq!(shared.lock().unwrap().view["eligible"], false);

        restore_preserved_proof_eligibility(&shared, true);
        {
            let state = shared.lock().unwrap();
            assert_eq!(state.view["eligible"], true);
            assert_eq!(state.view["cancelled"], false);
        }

        set(&shared, |view| view["taskChanged"] = true.into());
        restore_preserved_proof_eligibility(&shared, true);
        assert_eq!(shared.lock().unwrap().view["eligible"], false);
    }

    #[test]
    fn load_on_capture_routes_to_cancel_and_capture_once_in_correcting_phase() {
        let review_binding = binding("review");
        let loading_op =
            effective_hotkey_operation_name(Some("load_on_capture"), Some("Loading model"));
        assert!(matches!(
            hotkey_action(
                3,
                true,
                json!(4),
                loading_op,
                false,
                Some(&review_binding),
                "review"
            ),
            HotkeyAction::QueueCapture(_)
        ));

        let correcting_op =
            effective_hotkey_operation_name(Some("load_on_capture"), Some("Correcting"));
        assert!(matches!(
            hotkey_action(
                3,
                true,
                json!(4),
                correcting_op,
                false,
                Some(&review_binding),
                "review"
            ),
            HotkeyAction::CancelAndCapture { .. }
        ));

        let load_correcting_op = effective_hotkey_operation_name(Some("load"), Some("Correcting"));
        assert!(matches!(
            hotkey_action(
                3,
                true,
                json!(4),
                load_correcting_op,
                false,
                Some(&review_binding),
                "review"
            ),
            HotkeyAction::CancelAndCapture { .. }
        ));
    }

    #[test]
    fn cancel_and_queue_capture_preserves_pending_capture_atomically() {
        let mut view = initial_view("review");
        view["busy"] = true.into();
        view["job"] = 4.into();
        view["operation"] = 7.into();
        view["operationName"] = "capture".into();
        let (controller, _receiver) = fixture(view);
        let next = Request {
            name: "capture".into(),
            job: 4,
            args: json!({"mode": "panel"}),
        };
        let notify = enqueue_cancel_and_queue_capture(
            &controller,
            Request {
                name: "cancel".into(),
                job: 4,
                args: json!({"operation": 7}),
            },
            Some(next),
        )
        .expect("cancel-and-capture must attach to active operation");
        assert!(notify.is_some());
        let state = controller.shared.lock().unwrap();
        assert!(state.cancel.is_cancelled());
        assert_eq!(
            state.pending_capture.as_ref().map(|req| req.name.as_str()),
            Some("capture")
        );
        assert!(state.pending_rerun.is_none());
    }

    #[test]
    fn worker_clears_carried_pending_busy_when_queued_capture_was_cancelled() {
        let mut view = initial_view("review");
        view["busy"] = true.into();
        view["job"] = 0.into();
        view["operation"] = 7.into();
        view["operationName"] = "load_on_capture".into();
        view["operationPhase"] = "Correcting".into();
        view["operationStartedAt"] = 12345.into();
        let (controller, _receiver) = fixture(view);
        let mut carried_pending_busy = true;
        let (pending, cleared) = {
            let mut state = controller.shared.lock().unwrap();
            // Simulate a cancel clearing pending_capture during silent_finish before the loop
            // returned to take it.
            state.pending_capture = None;
            take_pending_or_clear_carried_busy(&mut state, true, &mut carried_pending_busy)
        };
        assert!(pending.is_none());
        assert!(cleared);
        assert!(!carried_pending_busy);
        let state = controller.shared.lock().unwrap();
        assert_eq!(state.view["busy"], false);
        assert_eq!(state.view["operationName"], Value::Null);
        assert_eq!(state.view["operationPhase"], Value::Null);
        assert_eq!(state.view["operationStartedAt"], Value::Null);
    }
}
