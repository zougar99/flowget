//! FlowGet — the desktop shell.
//!
//! The shell owns the window and the commands; the rules are in the
//! `flowget-rules` crate, which has no Tauri types in it. That is what lets
//! `cargo test -p flowget-rules` run on a machine with no webview.

pub mod commands;
pub mod service;
pub mod tray;

use flowget_engine::engine::TaskRuntime;
use flowget_rules::store::Store;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// Everything the commands share.
///
/// `store` holds the rows and the rules; `tasks` holds the *running* ones, one
/// handle per id, so pause, resume and cancel can reach the thread that is
/// actually transferring. Keeping these two apart is what stops the row from
/// being the truth: the row says what the user asked for, the handle says what
/// the engine is doing.
pub struct App {
    pub store: Arc<Store>,
    pub service: crate::service::DownloadService,
    tasks: Mutex<HashMap<String, Arc<TaskRuntime>>>,
    /// Set when the shell runs a build that must not download (the design
    /// preview, a test of the window). Never true in a shipped build.
    engine_enabled: bool,
}

impl App {
    pub fn new() -> Self {
        Self {
            // The shipped shell starts empty. A seeded store is a preview
            // fixture, asked for by name.
            store: Arc::new(Store::empty()),
            service: crate::service::DownloadService::new(),
            tasks: Mutex::new(HashMap::new()),
            engine_enabled: true,
        }
    }

    /// The engine is compiled in and this build may run it.
    pub fn engine_enabled(&self) -> bool {
        self.engine_enabled
    }

    /// Remember a running task under its row's id, so a later command can
    /// reach the same thread.
    pub fn track(&self, id: &str, runtime: Arc<TaskRuntime>) {
        if let Ok(mut map) = self.tasks.lock() {
            map.insert(id.to_string(), runtime);
        }
    }

    pub fn task(&self, id: &str) -> Option<Arc<TaskRuntime>> {
        self.tasks.lock().ok().and_then(|map| map.get(id).cloned())
    }

    pub fn forget(&self, id: &str) {
        if let Ok(mut map) = self.tasks.lock() {
            map.remove(id);
        }
    }
}

impl Default for App {
    fn default() -> Self {
        Self::new()
    }
}

/// The public entry point of the shell. `tauri::Builder` is built here and not
/// in `main`, so a test can call `builder()` and inspect the command table
/// without starting a window.
pub fn builder() -> tauri::Builder<tauri::Wry> {
    let app = App::new();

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
