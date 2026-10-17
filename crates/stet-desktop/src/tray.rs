//! System tray: the approved action list, never an independent settings surface.
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Wry};

pub const TRAY_ID: &str = "stet-tray";

/// Handles the host updates from inspect so Undo is only enabled while available.
pub struct TrayHandles {
    pub undo: MenuItem<Wry>,
}

pub fn build(app: &AppHandle, recents: &[(String, bool)]) -> tauri::Result<TrayHandles> {
    let open = MenuItem::with_id(app, "open", "Open", true, None::<&str>)?;
    let full = MenuItem::with_id(app, "correct.full", "Full Correction", true, None::<&str>)?;
    let spelling = MenuItem::with_id(app, "correct.spelling", "Spelling Only", true, None::<&str>)?;
    let rewrite = MenuItem::with_id(
        app,
        "correct.rewrite",
        "Rewrite & Polish",
        true,
        None::<&str>,
    )?;
    let correct = Submenu::with_items(
        app,
        "Correct",
        true,
        &[
            &full as &dyn tauri::menu::IsMenuItem<Wry>,
            &spelling,
            &rewrite,
        ],
    )?;
    let history = MenuItem::with_id(app, "history", "History", true, None::<&str>)?;
    let copy_last =
        MenuItem::with_id(app, "copy_last", "Copy last correction", true, None::<&str>)?;
    let undo = MenuItem::with_id(app, "undo", "Undo replacement", false, None::<&str>)?;
    let load = MenuItem::with_id(app, "models.load", "Load", true, None::<&str>)?;
    let unload = MenuItem::with_id(app, "models.unload", "Unload", true, None::<&str>)?;
    let browse = MenuItem::with_id(app, "models.browse", "Browse…", true, None::<&str>)?;
    // Recents are read from the settings document at tray build; an unavailable file is
    // shown disabled instead of lying about being loadable.
    let mut recent_items: Vec<MenuItem<Wry>> = Vec::new();
    if recents.is_empty() {
        recent_items.push(MenuItem::with_id(
            app,
            "models.recent.none",
            "No recent models",
            false,
            None::<&str>,
        )?);
    } else {
        for (index, (path, unavailable)) in recents.iter().enumerate() {
            let label = std::path::Path::new(path)
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.clone());
            recent_items.push(MenuItem::with_id(
                app,
                format!("models.recent.{index}"),
                label,
                !unavailable,
                None::<&str>,
            )?);
        }
    }
    let recent_refs: Vec<&dyn tauri::menu::IsMenuItem<Wry>> = recent_items
        .iter()
        .map(|item| item as &dyn tauri::menu::IsMenuItem<Wry>)
        .collect();
    let recents_menu = Submenu::with_items(app, "Recents", true, &recent_refs)?;
    let models = Submenu::with_items(
        app,
        "Models",
        true,
        &[
            &load as &dyn tauri::menu::IsMenuItem<Wry>,
            &unload,
            &browse,
            &recents_menu,
        ],
    )?;
    let settings = MenuItem::with_id(app, "settings", "Settings", true, None::<&str>)?;
    let check = MenuItem::with_id(app, "update.check", "Check for update", true, None::<&str>)?;
    let stage = MenuItem::with_id(app, "update.stage", "Stage archive…", true, None::<&str>)?;
    let update = Submenu::with_items(
        app,
        "Update",
        true,
        &[&check as &dyn tauri::menu::IsMenuItem<Wry>, &stage],
    )?;
    let about = MenuItem::with_id(app, "about", "About & Diagnostics", true, None::<&str>)?;
    let startup = MenuItem::with_id(
        app,
        "startup",
        "Startup at login (preference only)",
        true,
        None::<&str>,
    )?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(
        app,
        &[
            &open as &dyn tauri::menu::IsMenuItem<Wry>,
            &correct,
            &history,
            &copy_last,
            &undo,
            &models,
            &settings,
            &update,
            &about,
            &startup,
            &separator,
            &quit,
        ],
    )?;
    let icon = app
        .default_window_icon()
        .cloned()
        .ok_or_else(|| tauri::Error::AssetNotFound("tray icon".into()))?;
    TrayIconBuilder::with_id(TRAY_ID)
        .icon(icon)
        .tooltip("Stet V2")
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
                super::tray_click(app, "open");
            }
        })
        .build(app)?;
    Ok(TrayHandles { undo })
}
