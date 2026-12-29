//! Stet V2 desktop host: pure state, persistence, decision and surface modules.
//!
//! The Tauri application in main.rs composes these; every module here is free of Tauri,
//! window and native-input dependencies so the contract's state document and decisions can
//! be tested without a window. Nothing in this crate holds native edit authority for Chat,
//! History or Settings — only the Review path in main.rs reaches the native adapter.
pub mod acquisition;
pub mod artifact_catalog;
pub mod chat;
pub mod diagnostics;
pub mod downloads;
pub mod hardware;
pub mod history_ui;
pub mod hotkeys;
pub mod lifecycle;
pub mod models;
pub mod profile_lease;
pub mod review;
pub mod runtime_events;
pub mod settings;
pub mod settings_store;
pub mod shortcuts;
pub mod startup;
pub mod state;
pub mod update_ui;
