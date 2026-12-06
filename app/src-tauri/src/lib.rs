//! FlowGet — the desktop shell.
//!
//! The shell owns the window and the commands; the rules are in the
//! `flowget-rules` crate, which has no Tauri types in it. That is what lets
//! `cargo test -p flowget-rules` run on a machine with no webview.

pub mod commands;
pub mod service;
pub mod tray;

use flowget_rules::store::Store;
use std::sync::Arc;

/// Everything the commands share. One `Arc`: the store already has its own
/// lock, and a second one here would only order the two wrongly.
pub struct App {
    pub store: Arc<Store>,
}

/// The public entry point of the shell. `tauri::Builder` is built here and not
/// in `main`, so a test can call `builder()` and inspect the command table
/// without starting a window.
pub fn builder() -> tauri::Builder<tauri::Wry> {
    let app = App { store: Arc::new(Store::new()) };

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .manage(app)
        .setup(|app| {
            tray::install(app.handle())?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::bootstrap,
            commands::get_downloads,
            commands::start_items,
            commands::pause_items,
            commands::resume_items,
            commands::cancel_items,
            commands::retry_items,
            commands::delete_items,
            commands::approve_items,
            commands::reject_items,
            commands::update_settings,
            commands::reveal_path,
        ])
}
