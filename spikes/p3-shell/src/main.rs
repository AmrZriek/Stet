#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

// Reuse the accepted fixture's pure change semantics and bounded hotkey pump.
// Explicit Copy uses Windows Unicode clipboard; no native replacement exists.
#[path = "../../p0-ui-hotkey/src/hotkeys.rs"]
mod hotkeys;
#[path = "../../p0-ui-hotkey/src/proof.rs"]
#[allow(dead_code)] // Shared fixture also exposes the Iced-only review renderer.
mod proof;

use serde_json::{Value, json};
use std::sync::Mutex;
use tauri::State;

struct FixtureState {
    proof: proof::Proof,
    pump: hotkeys::HotkeyPump,
    activations: u64,
}

fn snapshot(state: &FixtureState) -> Value {
    let mut segments = Vec::new();
    let mut offset = 0;
    for change in state.proof.changes() {
        segments.push(json!({"text": &state.proof.original()[offset..change.start]}));
        segments.push(json!({
            "id": change.id,
            "original": state.proof.original_change(change.id),
            "text": state.proof.copy_change(change.id),
            "restored": change.restored
        }));
        offset = change.end;
    }
    segments.push(json!({"text": &state.proof.original()[offset..]}));
    json!({"segments": segments, "original": state.proof.original(),
        "corrected": state.proof.copy_all(),
        "scalars": state.proof.original().chars().count(), "hotkey": state.pump.status,
        "activations": state.activations})
}

#[tauri::command]
fn fixture(state: State<Mutex<FixtureState>>, large: bool) -> Result<Value, String> {
    let mut state = state.lock().map_err(|_| "Fixture unavailable")?;
    state.proof = proof::Proof::new(if large {
        proof::Fixture::large()
    } else {
        proof::Fixture::small()
    });
    Ok(snapshot(&state))
}

#[tauri::command]
fn change(
    state: State<Mutex<FixtureState>>,
    id: usize,
    replacement: Option<String>,
) -> Result<Value, String> {
    let mut state = state.lock().map_err(|_| "Fixture unavailable")?;
    let result = match replacement {
        Some(text) => state.proof.edit(id, &text),
        None => state.proof.restore(id),
    };
    result.ok_or("Unknown change")?;
    Ok(snapshot(&state))
}

#[tauri::command]
fn clipboard_copy(text: String) -> Result<usize, String> {
    if text.is_empty() {
        return Ok(0);
    }
    if text.contains('\0') || text.chars().count() > 100_000 {
        return Err("Text cannot be represented on the clipboard".into());
    }
    // The library owns the Windows allocation and releases the clipboard guard.
    let privacy_formats = [
        "ExcludeClipboardContentFromMonitorProcessing",
        "CanIncludeInClipboardHistory",
        "CanUploadToCloudClipboard",
    ].map(|name| clipboard_win::raw::register_format(name)
        .ok_or_else(|| format!("Clipboard privacy format unavailable: {name}")))
        .into_iter().collect::<Result<Vec<_>, _>>()?;
    let _clipboard = clipboard_win::Clipboard::new()
        .map_err(|error| format!("Clipboard unavailable: {error}"))?;
    // Establish privacy before any text is published under this clipboard lock.
    clipboard_win::empty().map_err(|error| format!("Copy preparation failed: {error}"))?;
    for format in privacy_formats {
        clipboard_win::raw::set_without_clear(format.get(), &[0_u8; 4])
            .map_err(|error| format!("Copy privacy publication failed: {error}"))?;
    }
    clipboard_win::raw::set_string_with(&text, clipboard_win::options::NoClear)
        .map_err(|error| format!("Copy failed: {error}"))?;
    let observed: String = clipboard_win::get(clipboard_win::formats::Unicode)
        .map_err(|error| format!("Copied, but verification failed: {error}"))?;
    if observed != text {
        return Err("Copied, but clipboard contents did not match".into());
    }
    Ok(text.chars().count())
}

#[tauri::command]
fn poll(state: State<Mutex<FixtureState>>) -> Result<Value, String> {
    let mut state = state.lock().map_err(|_| "Fixture unavailable")?;
    let mut elapsed_ms = None;
    while let Ok(event) = state.pump.receiver.try_recv() {
        state.activations += 1;
        elapsed_ms = Some(event.received_at.elapsed().as_secs_f64() * 1000.0);
        let _binding = event.binding;
    }
    Ok(json!({"activations": state.activations, "elapsedMs": elapsed_ms}))
}

fn main() {
    tauri::Builder::default()
        .manage(Mutex::new(FixtureState {
            proof: proof::Proof::new(proof::Fixture::small()),
            pump: hotkeys::start(),
            activations: 0,
        }))
        .invoke_handler(tauri::generate_handler![
            fixture,
            change,
            clipboard_copy,
            poll
        ])
        .run(tauri::generate_context!())
        .expect("run owned shell fixture");
}
