#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod hotkeys;
mod review;
mod settings;

use serde_json::{Value, json};
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};
use stet_v2_core::{
    correction::{CorrectionError, CorrectionJob, Identity},
    protection::{ProtectionError, full_correction},
};
use stet_v2_engine::{BackendConfig, BackendState, EngineError, OwnedBackend};
use stet_v2_native::{Cancellation, CapturedTarget, NativeSession};
use tauri::{Manager, State};
use tokio_util::sync::CancellationToken;

struct Shared {
    view: Value,
    cancel: CancellationToken,
    native_cancel: Cancellation,
    native_epochs: Option<Arc<stet_v2_native::NativeEpochs>>,
}

struct Request {
    name: String,
    job: u64,
    args: Value,
}
struct Controller {
    shared: Arc<Mutex<Shared>>,
    sender: mpsc::Sender<Request>,
}

fn set(shared: &Arc<Mutex<Shared>>, apply: impl FnOnce(&mut Value)) {
    if let Ok(mut state) = shared.lock() {
        apply(&mut state.view);
    }
}

fn engine_reason(error: &EngineError) -> String {
    match error {
        EngineError::TemplateMismatch => "The server's chat template differs from the selected GGUF. Choose a matching server and model; capture remains disabled.".into(),
        EngineError::UnsupportedTemplate => "This model has no usable chat template for Stet's task messages. Choose a compatible GGUF.".into(),
        EngineError::ModelMetadata => "The selected GGUF metadata could not be read. Check the file and choose a valid model.".into(),
        EngineError::Admission(error) => {
            let detail = match error {
                CorrectionError::Protection(ProtectionError::MarkerMismatch) => "The model changed protected markers or document structure",
                CorrectionError::Protection(ProtectionError::EmptyOutput) => "The model returned empty text",
                CorrectionError::IncompleteOutput => "The model did not finish a complete correction",
                CorrectionError::ProtocolFailure => "The model returned an unsupported output envelope or echoed content boundaries",
                CorrectionError::StaleResult => "The result belongs to an outdated request",
                CorrectionError::Cancelled => "The correction was cancelled",
                CorrectionError::AlreadyAttempted => "This correction has already had a replacement attempt",
                CorrectionError::NotComplete => "No complete correction is available",
                CorrectionError::Protection(_) => "The result failed protected-text validation",
            };
            format!("{detail} ({error:?}). Rerun from original, or copy the original for recovery.")
        },
        EngineError::ContextOverflow => "The selection and task exceed this model's context capacity. Copy the original if needed, then discard this review and select less text; nothing was truncated.".into(),
        EngineError::Protocol => "The server returned an incomplete or unsupported response. Reload the model before trying again.".into(),
        EngineError::ResponseTooLarge => "The server response exceeded the supported transport size. No result will be applied.".into(),
        EngineError::LoadingDeadline => "The model did not become ready within the loading deadline. Check the selected server and model, then retry loading.".into(),
        EngineError::Configuration => "The local backend is not ready with a valid configuration. Check the server and GGUF paths, then load the model.".into(),
        EngineError::Spawn => "The selected local server could not be started. Check its executable and required files.".into(),
        EngineError::Exited(code) => format!("The owned server exited with code {code}. Reload the model before trying again."),
        EngineError::Http => "The owned local server request failed or timed out. Reload the model before trying again.".into(),
        EngineError::Cancelled => "The operation was cancelled; no new correction was accepted.".into(),
    }
}

fn capture_reason(error: String) -> String {
    if error.starts_with("refused(unsupported)") {
        format!(
            "Stet could not read a selection from the focused control. Click inside the editor and select text before pressing F9. {error}"
        )
    } else {
        error
    }
}

fn delivery_reason(outcome: &str) -> &'static str {
    if outcome.starts_with("refused(target_mismatch)") {
        "Stet could not verify the original text control. Nothing was replaced. Choose Retry replacement, then reselect the original in your editor and press F9."
    } else if outcome.starts_with("refused(unsupported)") {
        "The editor's selection could not be read again. Nothing was replaced. Copy corrected remains available."
    } else if outcome.starts_with("refused(") {
        "Replacement was refused before any paste. Copy corrected remains available for recovery."
    } else if outcome == "verified" {
        "Replacement verified."
    } else {
        "Check the result in your editor before starting another replacement. Copy corrected remains available for recovery."
    }
}

fn enqueue(controller: &Controller, mut request: Request) -> Result<(), String> {
    let mut shared = controller
        .shared
        .lock()
        .map_err(|_| "Application state unavailable")?;
    if request.name == "cancel" {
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
        shared.view["cancelled"] = true.into();
        shared.view["status"] =
            "Cancellation requested; waiting for the owned operation to settle.".into();
        shared.view["eligible"] = false.into();
        return Ok(());
    }
    if shared.view["busy"].as_bool() == Some(true) {
        return Err("Busy. The next selection is not queued.".into());
    }
    if request.job != shared.view["job"].as_u64().unwrap_or(0) {
        return Err("This review is stale. Refresh the current job.".into());
    }
    if matches!(request.name.as_str(), "edit" | "replace")
        && request.args["revision"] != shared.view["revision"]
    {
        return Err("The proof changed. Review the current result before acting.".into());
    }
    if matches!(request.name.as_str(), "edit" | "replace") && shared.view["eligible"] != true {
        return Err("No eligible correction. Rerun from the original to recover.".into());
    }
    if matches!(
        request.name.as_str(),
        "capture" | "load" | "choose_server" | "choose_model"
    ) && shared.view["job"].as_u64().unwrap_or(0) != 0
        && !(request.name == "capture" && shared.view["delivery"]["outcome"] == "verified")
    {
        return Err("Discard the current review before capturing or changing the model.".into());
    }
    if request.name == "capture" && shared.view["modelState"] == "Unloaded" {
        // A cold trigger loads only: no target or selection survives startup.
        request.name = "load_on_capture".into();
        request.args = json!({"server":shared.view["server"], "model":shared.view["model"]});
    }
    shared.cancel = CancellationToken::new();
    shared.native_cancel = Cancellation::default();
    if matches!(
        request.name.as_str(),
        "rerun" | "capture" | "retry_capture" | "discard" | "load_on_capture"
    ) {
        shared.view["cancelled"] = false.into();
    }
    shared.view["busy"] = true.into();
    shared.view["operation"] = (shared.view["operation"].as_u64().unwrap_or(0) + 1).into();
    shared.view["eligible"] = false.into();
    if controller.sender.send(request).is_err() {
        shared.view["busy"] = false.into();
        return Err("Operation worker stopped".into());
    }
    Ok(())
}

#[tauri::command]
fn inspect(state: State<Controller>) -> Result<Value, String> {
    Ok(state
        .shared
        .lock()
        .map_err(|_| "Application state unavailable")?
        .view
        .clone())
}

#[tauri::command]
fn action(state: State<Controller>, name: String, job: u64, args: Value) -> Result<(), String> {
    if !matches!(
        name.as_str(),
        "choose_server"
            | "choose_model"
            | "load"
            | "capture"
            | "rerun"
            | "edit"
            | "replace"
            | "retry"
            | "retry_capture"
            | "discard"
            | "cancel"
    ) {
        return Err("Unknown action".into());
    }
    enqueue(&state, Request { name, job, args })
}

#[tauri::command]
fn clipboard_copy(
    app: tauri::AppHandle,
    state: State<Controller>,
    job: u64,
    revision: u64,
    source: String,
    selection: Option<String>,
) -> Result<usize, String> {
    let shared = state
        .shared
        .lock()
        .map_err(|_| "Application state unavailable")?;
    if shared.view["job"].as_u64() != Some(job)
        || shared.view["revision"].as_u64() != Some(revision)
        || shared.view["busy"] == true
    {
        return Err("Review is stale or still running".into());
    }
    let admitted = match source.as_str() {
        "corrected" => shared.view["corrected"]
            .as_str()
            .ok_or("No complete correction to copy")?,
        "original" => shared.view["original"]
            .as_str()
            .ok_or("No captured original to copy")?,
        _ => return Err("Unknown copy source".into()),
    };
    let text = selection.as_deref().unwrap_or(admitted);
    // Copy has no native replacement authority. Review-only selection is bounded.
    if text.is_empty() {
        return Ok(0);
    }
    if text.contains('\0') || text.chars().count() > 100_000 {
        return Err("Clipboard text is unsupported".into());
    }
    let privacy_formats = [
        "ExcludeClipboardContentFromMonitorProcessing",
        "CanIncludeInClipboardHistory",
        "CanUploadToCloudClipboard",
    ]
    .map(|name| {
        clipboard_win::raw::register_format(name)
            .ok_or_else(|| format!("Clipboard privacy format unavailable: {name}"))
    })
    .into_iter()
    .collect::<Result<Vec<_>, _>>()?;
    let owner = app
        .get_webview_window("main")
        .ok_or("Copy window unavailable")?
        .hwnd()
        .map_err(|error| format!("Copy window unavailable: {error}"))?;
    if owner.0.is_null() {
        return Err("Copy window unavailable".into());
    }
    let _clipboard = clipboard_win::Clipboard::new_for(owner.0)
        .map_err(|error| format!("Clipboard unavailable: {error}"))?;
    // Establish privacy before any text is published under this clipboard lock.
    clipboard_win::empty().map_err(|error| format!("Copy preparation failed: {error}"))?;
    for format in privacy_formats {
        clipboard_win::raw::set_without_clear(format.get(), &[0_u8; 4])
            .map_err(|error| format!("Copy privacy publication failed: {error}"))?;
    }
    clipboard_win::raw::set_string_with(text, clipboard_win::options::NoClear)
        .map_err(|error| format!("Copy failed: {error}"))?;
    let observed: String = clipboard_win::get(clipboard_win::formats::Unicode)
        .map_err(|error| format!("Copied, but verification failed: {error}"))?;
    if observed != text {
        return Err("Copied, but clipboard contents differ".into());
    }
    Ok(text.chars().count())
}

fn show(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.set_focus();
    }
}

fn show_status_without_focus(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = app.run_on_main_thread(move || {
            if let Ok(hwnd) = window.hwnd() {
                // ShowWindow returns prior visibility, not success/failure.
                unsafe {
                    windows_sys::Win32::UI::WindowsAndMessaging::ShowWindow(
                        hwnd.0 as _,
                        windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNOACTIVATE,
                    );
                }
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
        view["job"] = job.identity().job.into();
        view["original"] = job.original().into();
        view["corrected"] = job.corrected().map(Value::from).unwrap_or(Value::Null);
        view["segments"] = review
            .as_ref()
            .map(|review| review.snapshot())
            .unwrap_or_else(|| json!([]));
        view["eligible"] = (eligible && view["cancelled"] != true).into();
        view["revision"] = (view["revision"].as_u64().unwrap_or(0) + 1).into();
    });
}

fn worker(
    app: tauri::AppHandle,
    shared: Arc<Mutex<Shared>>,
    receiver: mpsc::Receiver<Request>,
    mut config: settings::Settings,
) {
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
    let sidecar = std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(|path| path.join("stet-v2-uia.exe")));
    let native_result = sidecar
        .ok_or_else(|| "Cannot locate the native helper beside this executable".to_owned())
        .and_then(NativeSession::start);
    let (mut native, native_error) = match native_result {
        Ok(session) => (Some(session), None),
        Err(error) => (None, Some(error)),
    };
    if let Ok(mut state) = shared.lock() {
        state.native_epochs = native.as_ref().map(NativeSession::epoch_recorder);
    }
    set(&shared, |view| {
        view["nativeReady"] = native.is_some().into();
        view["nativeError"] = native_error.clone().map(Value::from).unwrap_or(Value::Null);
    });
    let mut backend: Option<OwnedBackend> = None;
    let mut job: Option<CorrectionJob> = None;
    let mut captured: Option<CapturedTarget> = None;
    let mut review: Option<review::Review> = None;
    let mut next_job = 0_u64;
    let mut model_epoch = 0_u64;
    let mut attempted = false;
    while let Ok(request) = receiver.recv() {
        if request.name == "shutdown" {
            break;
        }
        let (cancel, native_cancel) = match shared.lock() {
            Ok(state) => (state.cancel.clone(), state.native_cancel.clone()),
            Err(_) => break,
        };
        let result: Result<(), String> = (|| {
            match request.name.as_str() {
                "choose_server" | "choose_model" => {
                    let server = request.name == "choose_server";
                    let selected = rfd::FileDialog::new()
                        .set_title(if server {
                            "Choose llama-server.exe"
                        } else {
                            "Choose local GGUF model"
                        })
                        .add_filter(
                            if server { "Server" } else { "GGUF model" },
                            &[if server { "exe" } else { "gguf" }],
                        )
                        .pick_file();
                    if let Some(path) = selected {
                        if let Some(mut previous) = backend.take() {
                            previous.stop();
                        }
                        if server {
                            config.server = path;
                        } else {
                            config.model = path;
                        }
                        set(&shared, |view| {
                            view["server"] = json!(config.server);
                            view["model"] = json!(config.model);
                            view["pathsRevision"] =
                                (view["pathsRevision"].as_u64().unwrap_or(0) + 1).into();
                        });
                    }
                }
                "load" | "load_on_capture" => {
                    if job.is_some() {
                        return Err("Discard the current proof before changing the model".into());
                    }
                    config.server = PathBuf::from(
                        request.args["server"]
                            .as_str()
                            .ok_or("Select a server executable")?,
                    );
                    config.model = PathBuf::from(
                        request.args["model"]
                            .as_str()
                            .ok_or("Select a GGUF model")?,
                    );
                    if !config.server.is_file() || !config.model.is_file() {
                        return Err(
                            "Selected server or model is missing. Choose existing files.".into(),
                        );
                    }
                    settings::save(&config)?;
                    if let Some(mut old) = backend.take() {
                        old.stop();
                    }
                    model_epoch += 1;
                    set(&shared, |view| {
                        view["modelState"] = "Loading".into();
                        view["status"] =
                            "Loading the selected local model… Cancel is available.".into();
                    });
                    if request.name == "load_on_capture" {
                        show_status_without_focus(&app);
                    }
                    let loaded = runtime
                        .block_on(OwnedBackend::start_cancelable(
                            BackendConfig {
                                executable: config.server.clone(),
                                model: config.model.clone(),
                                context: 8192,
                                loading_budget: Duration::from_secs(120),
                                request_budget: Duration::from_secs(120),
                            },
                            cancel.clone(),
                        ))
                        .map_err(|error| format!("Model load failed: {}", engine_reason(&error)))?;
                    backend = Some(loaded);
                    set(&shared, |view| {
                        view["modelState"] = "Ready".into();
                        view["status"] =
                            "Model ready. Select text in your editor and press F9.".into();
                    });
                }
                "capture" => {
                    if job.is_some()
                        && shared
                            .lock()
                            .map_err(|_| "Application state unavailable")?
                            .view["delivery"]["outcome"]
                            != "verified"
                    {
                        return Err(
                            "Discard the current review before capturing another selection".into(),
                        );
                    }
                    if backend
                        .as_ref()
                        .is_none_or(|backend| backend.state() != BackendState::Ready)
                    {
                        return Err("Load a compatible local model before capturing text".into());
                    }
                    let session = native.as_mut().ok_or(
                        "Native helper unavailable. Build the complete workspace before launching.",
                    )?;
                    next_job += 1;
                    let trigger = request.args["trigger"].as_u64().unwrap_or(0x78) as u32;
                    let target = session.capture(next_job, trigger).map_err(capture_reason)?;
                    if cancel.is_cancelled() {
                        return Err("Capture cancelled; no replacement attempted".into());
                    }
                    let document = full_correction(target.original(), &[]).map_err(|error| {
                        format!("Selection cannot be safely protected: {error:?}")
                    })?;
                    job = Some(CorrectionJob::new(
                        Identity {
                            job: next_job,
                            model: model_epoch,
                            config: model_epoch,
                        },
                        document,
                    ));
                    captured = Some(target);
                    review = None;
                    attempted = false;
                    set(&shared, |view| {
                        view["job"] = next_job.into();
                        view["delivery"] = Value::Null;
                        view["retryArmed"] = false.into();
                        view["stream"] = "".into();
                        view["status"] =
                            "Correcting captured text… Partial output is display only.".into();
                    });
                    show(&app);
                    correct(
                        &runtime,
                        &shared,
                        backend.as_mut().ok_or("Model unavailable")?,
                        job.as_mut().ok_or("Capture unavailable")?,
                        &mut review,
                        cancel.clone(),
                    )?;
                }
                "rerun" => {
                    if attempted {
                        return Err("Replacement already attempted. Capture a fresh selection for another operation.".into());
                    }
                    let original = job
                        .as_ref()
                        .ok_or("No captured selection")?
                        .original()
                        .to_owned();
                    let mut identity = job.as_ref().ok_or("No captured selection")?.identity();
                    if backend
                        .as_ref()
                        .is_none_or(|backend| backend.state() != BackendState::Ready)
                    {
                        if let Some(mut old) = backend.take() {
                            old.stop();
                        }
                        set(&shared, |view| {
                            view["modelState"] = "Loading".into();
                            view["status"] = "Reloading the same model before rerunning…".into();
                        });
                        backend = Some(
                            runtime
                                .block_on(OwnedBackend::start_cancelable(
                                    BackendConfig {
                                        executable: config.server.clone(),
                                        model: config.model.clone(),
                                        context: 8192,
                                        loading_budget: Duration::from_secs(120),
                                        request_budget: Duration::from_secs(120),
                                    },
                                    cancel.clone(),
                                ))
                                .map_err(|error| {
                                    format!("Reload failed: {}", engine_reason(&error))
                                })?,
                        );
                        model_epoch += 1;
                        identity.model = model_epoch;
                        identity.config = model_epoch;
                        set(&shared, |view| view["modelState"] = "Ready".into());
                    }
                    job = Some(CorrectionJob::new(
                        identity,
                        full_correction(&original, &[])
                            .map_err(|error| format!("Protection failed: {error:?}"))?,
                    ));
                    review = None;
                    correct(
                        &runtime,
                        &shared,
                        backend
                            .as_mut()
                            .ok_or("Reload the model before rerunning")?,
                        job.as_mut().ok_or("No captured selection")?,
                        &mut review,
                        cancel.clone(),
                    )?;
                }
                "edit" => {
                    if attempted {
                        return Err(
                            "Replacement already attempted; the recovery text is read-only".into(),
                        );
                    }
                    let proof = job.as_mut().ok_or("No completed correction")?;
                    let id = request.args["id"].as_u64().ok_or("Missing change")? as usize;
                    let replacement = if request.args["restore"] == true {
                        None
                    } else {
                        Some(
                            request.args["text"]
                                .as_str()
                                .ok_or("Missing replacement")?
                                .to_owned(),
                        )
                    };
                    review
                        .as_mut()
                        .ok_or("No complete review")?
                        .change(id, replacement)?;
                    let text = review.as_ref().ok_or("No review")?.text();
                    proof.edit_proof(proof.identity(), &text).map_err(|error| format!("Edit cannot be admitted: {error:?}. Rerun from the original to recover."))?;
                    proof_view(&shared, proof, &review, true);
                    set(&shared, |view| {
                        view["status"] = "Review updated. Protected text remains exact.".into()
                    });
                }
                "replace" => {
                    if attempted {
                        return Err("Replacement already attempted".into());
                    }
                    let proof = job.as_mut().ok_or("No completed correction")?;
                    let text = proof
                        .take_replacement(proof.identity())
                        .map_err(|error| format!("Result is not eligible: {error:?}"))?;
                    attempted = true;
                    let session = native.as_mut().ok_or("Native helper unavailable")?;
                    let target = captured.as_mut().ok_or("No native target authority")?;
                    let delivery =
                        session.replace(target, proof.identity().job, &text, &native_cancel);
                    set(&shared, |view| {
                        view["delivery"] = json!({"outcome":delivery.outcome, "clipboard":delivery.clipboard, "events":delivery.inserted_events, "receipt":delivery.receipt});
                        view["status"] = delivery_reason(&delivery.outcome).into();
                    });
                    proof_view(&shared, proof, &review, false);
                }
                "retry" => {
                    if !attempted || job.as_ref().is_none_or(|job| job.corrected().is_none()) {
                        return Err("No attempted replacement to retry".into());
                    }
                    set(&shared, |view| {
                        view["retryArmed"] = true.into();
                        view["status"] = "Reselect the saved original in your editor and press F9. Stet will compare it before enabling a new replacement.".into();
                    });
                }
                "retry_capture" => {
                    if !attempted {
                        return Err("No attempted replacement to retry".into());
                    }
                    let proof = job.as_mut().ok_or("No saved review")?;
                    let session = native.as_mut().ok_or("Native helper unavailable")?;
                    next_job += 1;
                    let target = session
                        .capture(
                            next_job,
                            request.args["trigger"].as_u64().unwrap_or(0x78) as u32,
                        )
                        .map_err(capture_reason)?;
                    if cancel.is_cancelled() || target.original() != proof.original() {
                        return Err("Fresh selection does not match the saved original, or capture was cancelled. No replacement attempted.".into());
                    }
                    let identity = Identity {
                        job: next_job,
                        ..proof.identity()
                    };
                    proof
                        .rebind_retry(identity)
                        .map_err(|error| format!("Cannot retry this review: {error:?}"))?;
                    captured = Some(target);
                    attempted = false;
                    proof_view(&shared, proof, &review, true);
                    set(&shared, |view| {
                        view["retryArmed"] = false.into();
                        view["delivery"] = Value::Null;
                        view["status"] = "Original selection matched. Review the saved correction and choose Replace selection.".into();
                    });
                }
                "discard" => {
                    set(&shared, |view| view["retryArmed"] = false.into());
                    job = None;
                    captured = None;
                    review = None;
                    attempted = false;
                    set(&shared, |view| {
                        view["job"] = 0.into();
                        view["original"] = "".into();
                        view["corrected"] = Value::Null;
                        view["segments"] = json!([]);
                        view["stream"] = "".into();
                        view["delivery"] = Value::Null;
                        view["revision"] = (view["revision"].as_u64().unwrap_or(0) + 1).into();
                        view["status"] =
                            "Review discarded. Select a fresh target and press F9.".into();
                    });
                }
                _ => return Err("Unknown operation".into()),
            }
            Ok(())
        })();
        let success = result.is_ok();
        if let Err(error) = result {
            if let Some(proof) = &job {
                proof_view(&shared, proof, &review, false);
            }
            set(&shared, |view| {
                view["status"] = error.into();
                view["eligible"] = false.into();
            });
        }
        set(&shared, |view| {
            view["busy"] = false.into();
            if success {
                view["eligible"] = (job.as_ref().is_some_and(|job| job.corrected().is_some())
                    && !attempted
                    && !cancel.is_cancelled())
                .into();
            }
            view["modelState"] = backend
                .as_ref()
                .map(|backend| format!("{:?}", backend.state()))
                .unwrap_or_else(|| "Unloaded".into())
                .into();
        });
        let replacement_verified = success
            && request.name == "replace"
            && shared
                .lock()
                .is_ok_and(|state| state.view["delivery"]["outcome"] == "verified");
        if replacement_verified {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.hide();
            }
        } else if status_without_focus(&request.name, success) {
            show_status_without_focus(&app);
        } else {
            show(&app);
        }
    }
    if let Some(mut backend) = backend {
        backend.stop();
    }
}

fn status_without_focus(operation: &str, success: bool) -> bool {
    operation == "load_on_capture" || (!success && matches!(operation, "capture" | "retry_capture"))
}

fn correct(
    runtime: &tokio::runtime::Runtime,
    shared: &Arc<Mutex<Shared>>,
    backend: &mut OwnedBackend,
    job: &mut CorrectionJob,
    review: &mut Option<review::Review>,
    cancel: CancellationToken,
) -> Result<(), String> {
    let identity = job.identity();
    set(shared, |view| {
        view["stream"] = "".into();
        view["corrected"] = Value::Null;
        view["segments"] = json!([]);
        view["revision"] = (view["revision"].as_u64().unwrap_or(0) + 1).into();
        view["status"] = "Correcting… Streaming text cannot be copied or replaced.".into();
    });
    runtime
        .block_on(
            backend.correct_cancelable(job, identity, cancel.clone(), |chunk| {
                if cancel.is_cancelled() {
                    return false;
                }
                set(shared, |view| {
                    let mut text = view["stream"].as_str().unwrap_or("").to_owned();
                    text.push_str(chunk);
                    view["stream"] = text.into();
                });
                true
            }),
        )
        .map_err(|error| {
            format!(
                "Correction stopped: {} Original retained; no replacement attempted.",
                engine_reason(&error)
            )
        })?;
    if cancel.is_cancelled() {
        job.cancel();
        return Err("Correction cancelled. Original retained; no replacement attempted.".into());
    }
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

fn main() {
    let (settings, warning) = settings::load();
    let shared = Arc::new(Mutex::new(Shared {
        view: json!({"server":settings.server, "model":settings.model, "modelState":"Unloaded", "nativeReady":false,
            "job":0, "revision":0, "operation":0, "retryArmed":false, "pathsRevision":0, "segments":[], "original":"", "corrected":null, "stream":"", "delivery":null,
            "eligible":false, "busy":false, "cancelled":false, "status":warning.unwrap_or_else(|| "Choose a local server and model, then Load model.".into()), "hotkey":"Starting…"}),
        cancel: CancellationToken::new(),
        native_cancel: Cancellation::default(),
        native_epochs: None,
    }));
    let (sender, receiver) = mpsc::channel();
    let running = Arc::new(AtomicBool::new(true));
    let shutdown_shared = shared.clone();
    let shutdown_sender = sender.clone();
    let shutdown_running = running.clone();
    let controller = Controller {
        shared: shared.clone(),
        sender: sender.clone(),
    };
    let app = tauri::Builder::default()
        .manage(controller)
        .invoke_handler(tauri::generate_handler![inspect, action, clipboard_copy])
        .setup(move |app| {
            let handle = app.handle().clone();
            let worker_shared = shared.clone();
            std::thread::spawn(move || worker(handle, worker_shared, receiver, settings));
            std::thread::spawn(move || {
                let pump = hotkeys::start();
                set(&shared, |view| view["hotkey"] = pump.status.clone().into());
                let controller = Controller {
                    shared: shared.clone(),
                    sender,
                };
                while running.load(Ordering::Relaxed) {
                    if let Ok(event) = pump.receiver.recv_timeout(Duration::from_millis(100)) {
                        if let Some(epochs) = shared
                            .lock()
                            .ok()
                            .and_then(|state| state.native_epochs.clone())
                        {
                            epochs.activation();
                        }
                        let _received_at = event.received_at;
                        if event.binding == "F10" {
                            let current = shared.lock().ok().map(|state| {
                                (
                                    state.view["job"].as_u64().unwrap_or(0),
                                    state.view["operation"].clone(),
                                )
                            });
                            let Some((job, operation)) = current else {
                                continue;
                            };
                            let _ = enqueue(
                                &controller,
                                Request {
                                    name: "cancel".into(),
                                    job,
                                    args: json!({"operation":operation}),
                                },
                            );
                            continue;
                        }
                        let (job, retry) = shared
                            .lock()
                            .ok()
                            .map(|state| {
                                (
                                    state.view["job"].as_u64().unwrap_or(0),
                                    state.view["retryArmed"] == true,
                                )
                            })
                            .unwrap_or((0, false));
                        let trigger = if event.binding == "F9" { 0x78 } else { 0x77 };
                        if let Err(error) = enqueue(
                            &controller,
                            Request {
                                name: if retry { "retry_capture" } else { "capture" }.into(),
                                job,
                                args: json!({"trigger":trigger}),
                            },
                        ) {
                            set(&shared, |view| view["status"] = error.into());
                        }
                    }
                }
            });
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("build Stet V2 desktop");
    app.run(move |_app, event| {
        if matches!(
            event,
            tauri::RunEvent::ExitRequested { .. } | tauri::RunEvent::Exit
        ) {
            shutdown_running.store(false, Ordering::Relaxed);
            if let Ok(state) = shutdown_shared.lock() {
                state.cancel.cancel();
                state.native_cancel.cancel();
            }
            let _ = shutdown_sender.send(Request {
                name: "shutdown".into(),
                job: 0,
                args: Value::Null,
            });
        }
    });
}

#[cfg(test)]
mod operation_tests {
    use super::*;

    #[test]
    fn failed_capture_status_never_requests_foreground() {
        for operation in ["capture", "retry_capture"] {
            assert!(status_without_focus(operation, false));
            assert!(!status_without_focus(operation, true));
        }
        assert!(status_without_focus("load_on_capture", false));
        assert!(status_without_focus("load_on_capture", true));
        for operation in ["replace", "edit", "load"] {
            assert!(!status_without_focus(operation, false));
            assert!(!status_without_focus(operation, true));
        }
    }

    fn fixture(view: Value) -> (Controller, mpsc::Receiver<Request>) {
        let (sender, receiver) = mpsc::channel();
        (
            Controller {
                shared: Arc::new(Mutex::new(Shared {
                    view,
                    cancel: CancellationToken::new(),
                    native_cancel: Cancellation::default(),
                    native_epochs: None,
                })),
                sender,
            },
            receiver,
        )
    }

    #[test]
    fn cold_trigger_loads_without_retaining_a_selection() {
        for state in ["Unloaded", "Ready"] {
            let (controller, receiver) = fixture(json!({
                "job":0,"operation":0,"busy":false,"modelState":state,
                "server":"server.exe","model":"model.gguf","cancelled":true
            }));
            enqueue(
                &controller,
                Request {
                    name: "capture".into(),
                    job: 0,
                    args: json!({"trigger":0x78}),
                },
            )
            .unwrap();
            let queued = receiver.try_recv().unwrap();
            if state == "Unloaded" {
                assert_eq!(queued.name, "load_on_capture");
                assert_eq!(
                    queued.args,
                    json!({"server":"server.exe","model":"model.gguf"})
                );
            } else {
                assert_eq!(queued.name, "capture");
                assert_eq!(queued.args, json!({"trigger":0x78}));
            }
            let shared = controller.shared.lock().unwrap();
            assert_eq!(shared.view["job"], 0);
            assert_eq!(shared.view["cancelled"], false);
            drop(shared);
            // A second trigger while loading cannot queue a stale selection.
            assert!(
                enqueue(
                    &controller,
                    Request {
                        name: "capture".into(),
                        job: 0,
                        args: json!({"trigger":0x78})
                    }
                )
                .is_err()
            );
            assert!(receiver.try_recv().is_err());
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
            assert!(!shared.cancel.is_cancelled());
            assert!(!shared.native_cancel.is_cancelled());
        }
    }

    #[test]
    fn retained_review_blocks_new_capture_and_model_changes() {
        for name in ["capture", "load", "choose_server", "choose_model"] {
            let (controller, receiver) = fixture(json!({
                "job":7,"revision":9,"operation":3,"busy":false,"eligible":true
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
                .is_err()
            );
            assert!(matches!(
                receiver.try_recv(),
                Err(mpsc::TryRecvError::Empty)
            ));
            let shared = controller.shared.lock().unwrap();
            assert_eq!(shared.view["job"], 7);
            assert_eq!(shared.view["eligible"], true);
            assert_eq!(shared.view["operation"], 3);
        }
    }

    #[test]
    fn only_verified_delivery_allows_a_fresh_capture_without_discard() {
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
            assert_eq!(result.is_ok(), outcome == "verified");
            if outcome == "verified" {
                assert_eq!(receiver.try_recv().unwrap().name, "capture");
                // Recovery text is retained until the worker accepts a fresh capture.
                assert_eq!(controller.shared.lock().unwrap().view["job"], 7);
            } else {
                assert!(receiver.try_recv().is_err());
            }
        }
    }

    #[test]
    fn current_review_dispatches_one_operation_and_disables_mutation() {
        let (controller, receiver) = fixture(json!({
            "job":7,"revision":9,"operation":3,"busy":false,"eligible":true
        }));
        controller.shared.lock().unwrap().cancel.cancel();
        let request = || Request {
            name: "replace".into(),
            job: 7,
            args: json!({"revision":9}),
        };
        enqueue(&controller, request()).unwrap();
        let dispatched = receiver.try_recv().unwrap();
        assert_eq!(dispatched.name, "replace");
        assert_eq!(dispatched.job, 7);
        assert_eq!(dispatched.args["revision"], 9);
        assert!(enqueue(&controller, request()).is_err());
        assert!(matches!(
            receiver.try_recv(),
            Err(mpsc::TryRecvError::Empty)
        ));
        let shared = controller.shared.lock().unwrap();
        assert_eq!(shared.view["busy"], true);
        assert_eq!(shared.view["eligible"], false);
        assert_eq!(shared.view["operation"], 4);
        assert!(!shared.cancel.is_cancelled());
    }

    #[test]
    fn delayed_cancel_cannot_cancel_the_next_operation() {
        let (sender, _receiver) = mpsc::channel();
        let controller = Controller {
            shared: Arc::new(Mutex::new(Shared {
                view: json!({"job":7,"operation":3,"busy":true,"eligible":false}),
                cancel: CancellationToken::new(),
                native_cancel: Cancellation::default(),
                native_epochs: None,
            })),
            sender,
        };
        let cancel = |job, operation| Request {
            name: "cancel".into(),
            job,
            args: json!({"operation":operation}),
        };
        assert!(enqueue(&controller, cancel(7, 2)).is_err());
        assert!(enqueue(&controller, cancel(6, 3)).is_err());
        assert!(!controller.shared.lock().unwrap().cancel.is_cancelled());
        assert!(enqueue(&controller, cancel(7, 3)).is_ok());
        let shared = controller.shared.lock().unwrap();
        assert!(shared.cancel.is_cancelled());
        assert!(shared.native_cancel.is_cancelled());
        assert_eq!(shared.view["cancelled"], true);
        drop(shared);
        let mut shared = controller.shared.lock().unwrap();
        shared.view["busy"] = false.into();
        shared.cancel = CancellationToken::new();
        shared.native_cancel = Cancellation::default();
        drop(shared);
        assert!(enqueue(&controller, cancel(7, 3)).is_err());
        assert!(!controller.shared.lock().unwrap().cancel.is_cancelled());
    }
}
