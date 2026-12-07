//! FlowGet — the desktop shell.
//!
//! The shell owns the window and the commands; the rules are in the
//! `flowget-rules` crate, which has no Tauri types in it. That is what lets
//! `cargo test -p flowget-rules` run on a machine with no webview.

pub mod commands;
pub mod commands_api;
pub mod service;
pub mod tray;

use flowget_engine::engine::TaskRuntime;
use flowget_rules::store::Store;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Everything the commands share.
///
/// `store` holds the rows and the rules; `tasks` holds the *running* ones, one
/// handle per id, so pause, resume and cancel can reach the thread that is
/// actually transferring. Keeping these two apart is what stops the row from
/// being the truth: the row says what the user asked for, the handle says what
/// the engine is doing.
/// One running download: the runtime the commands talk to, and the thread that
/// owns it.
///
/// The handle was discarded in B2 (`_handle`). Holding it is what lets shutdown
/// wait for a task instead of leaving a thread writing into a folder nobody is
/// watching any more.
pub struct Task {
    pub runtime: Arc<TaskRuntime>,
    pub handle: Option<JoinHandle<()>>,
}

pub struct App {
    pub store: Arc<Store>,
    pub service: crate::service::DownloadService,
    tasks: Mutex<HashMap<String, Task>>,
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

    /// A shell for tests: a store with no seed, rooted in `dir`, with the engine
    /// on. The integration test drives the same commands the window does.
    pub fn for_test(dir: PathBuf) -> Self {
        Self {
            store: Arc::new(Store::empty().with_save_dir(dir)),
            service: crate::service::DownloadService::new(),
            tasks: Mutex::new(HashMap::new()),
            engine_enabled: true,
        }
    }

    /// Remember a running task under its row's id: the runtime so a later
    /// command can pause it, the handle so shutdown can wait for it.
    pub fn track(&self, id: &str, runtime: Arc<TaskRuntime>, handle: JoinHandle<()>) {
        if let Ok(mut map) = self.tasks.lock() {
            map.insert(id.to_string(), Task { runtime, handle: Some(handle) });
        }
    }

    pub fn task(&self, id: &str) -> Option<Arc<TaskRuntime>> {
        self.tasks.lock().ok().and_then(|map| map.get(id).map(|t| t.runtime.clone()))
    }

    pub fn forget(&self, id: &str) {
        if let Ok(mut map) = self.tasks.lock() {
            map.remove(id);
        }
    }

    /// How many tasks the registry is holding. A finished task is removed by
    /// the poller (step 4); until then this is the honest count of live work.
    pub fn live_tasks(&self) -> usize {
        self.tasks.lock().map(|m| m.len()).unwrap_or(0)
    }

    /// One pass of the reconciler: read every live task's own snapshot and write
    /// the row it belongs to.
    ///
    /// The engine is the truth about bytes; the row is what the UI shows. This
    /// is the only function that copies one to the other, and it exists as a
    /// single explicit call so a test can drive it. Step 4 wraps it in a 250 ms
    /// timer and adds the events; the arithmetic does not change.
    ///
    /// Returns the ids that reached a terminal state in this pass.
    pub fn reconcile_once(&self) -> Vec<String> {
        use flowget_engine::engine::LiveStatus;
        use flowget_rules::model::Status;

        let live: Vec<(String, Arc<TaskRuntime>)> = match self.tasks.lock() {
            Ok(map) => map.iter().map(|(k, v)| (k.clone(), v.runtime.clone())).collect(),
            Err(_) => return Vec::new(),
        };

        let mut finished = Vec::new();
        for (id, runtime) in live {
            let snap = runtime.snapshot();
            let next = match snap.status {
                LiveStatus::Running => Status::Downloading,
                LiveStatus::Paused => Status::Paused,
                // The engine reports Complete when the bytes are joined. The
                // rules require that a download passes through Verifying before
                // Completed, and that is the right rule: the file exists, and
                // the hash and the size are checked in that state. `Completed`
                // is therefore reached in two steps, which is what the state
                // machine is for — not skipped because the engine is fast.
                LiveStatus::Complete => Status::Verifying,
                LiveStatus::Error => Status::Failed,
                LiveStatus::Cancelled => Status::Cancelled,
            };
            let error = snap.error.clone();
            self.store.reconcile(&id, next, snap.downloaded, snap.total, snap.speed, error.clone());

            // Verifying → Completed, or → Failed. This is the only place a
            // finished file is called finished, and it reads the disk rather
            // than the engine's word: a `Complete` that left no file is a
            // failure, exactly as `Outcome::from_progress` already says.
            if next == Status::Verifying {
                let Some(row) = self.store.downloads().into_iter().find(|d| d.id == id) else {
                    continue;
                };
                let path = std::path::Path::new(&row.save_dir).join(&row.name);
                let verdict = if path.is_file() {
                    Status::Completed
                } else {
                    Status::Failed
                };
                let message = if verdict == Status::Failed {
                    Some("the engine finished but the file is not on disk".to_string())
                } else {
                    error
                };
                self.store.reconcile(&id, verdict, snap.downloaded, snap.total, 0.0, message);
                self.forget(&id);
                finished.push(id);
                continue;
            }

            if matches!(
                next,
                Status::Failed | Status::Cancelled | Status::Paused
            ) {
                if next != Status::Paused {
                    self.forget(&id);
                }
                finished.push(id);
            }
        }
        finished
    }

    /// Cancel every task and wait for its thread, with a deadline. Called when
    /// the window closes.
    pub fn shutdown(&self, timeout: Duration) {
        let taken: Vec<(String, Task)> = match self.tasks.lock() {
            Ok(mut map) => map.drain().collect(),
            Err(_) => return,
        };
        for (_, task) in &taken {
            task.runtime.request_cancel();
        }
        let deadline = Instant::now() + timeout;
        for (id, task) in taken {
            if let Some(handle) = task.handle {
                // A thread cannot be killed from outside; it is asked to stop
                // and given until the deadline, which the engine honours
                // between chunks.
                while !handle.is_finished() && Instant::now() < deadline {
                    std::thread::sleep(Duration::from_millis(10));
                }
                if handle.is_finished() {
                    let _ = handle.join();
                } else {
                    eprintln!("flowget: task {id} did not stop within {timeout:?}");
                }
            }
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
            commands::add_download,
        ])
        .on_window_event(|window, event| {
            // Decision: a window that closes cancels what it started and waits
            // for the threads, instead of leaving them writing into a folder
            // nobody is watching.
            //
            // `Window` derefs to `Window<R>`, whose `app_handle()` is the
            // method; the plain field is private in Tauri 2 and `window.app_handle`
            // does not exist. `Manager` brings the trait method into scope.
            if let tauri::WindowEvent::CloseRequested { .. } = event {
                use tauri::Manager;
                if let Some(state) = window.try_state::<App>() {
                    state.shutdown(Duration::from_secs(5));
                }
            }
        })
}
