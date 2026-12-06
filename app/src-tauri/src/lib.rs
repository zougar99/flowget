//! FlowGet — the desktop shell.
//!
//! The shell owns the window and the commands; the engine and the store are
//! reached through [`model`] and [`store`], which have no Tauri types in them.
//! That is what lets `cargo test -p flowget-desktop` (and the backend CI job)
//! run the rules with no webview on the machine.

pub mod commands;
pub mod model;
pub mod store;
pub mod tray;

use store::Store;
use std::sync::Arc;

/// Everything the commands share. One `Arc`: the store already has its own
/// lock, and a second one here would only order the two wrongly.
pub struct App {
    pub store: Arc<Store>,
}

/// The public entry point of the shell. `tauri::Builder` is built here and not
/// in `main`, so a future test can call `builder()` and inspect the command
/// table without starting a window.
pub fn builder() -> tauri::Builder<tauri::Wry> {
    let store = Arc::new(Store::new());
    let app = App { store };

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
