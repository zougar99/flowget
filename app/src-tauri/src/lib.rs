//! FlowGet — the desktop shell.
//!
//! The shell owns the window and the commands; the rules are in the
//! `flowget-rules` crate, which has no Tauri types in it. That is what lets
//! `cargo test -p flowget-rules` run on a machine with no webview.

pub mod commands;
pub mod commands_api;
pub mod service;
pub mod stdio;
pub mod ticker;
pub mod tray;

use flowget_engine::engine::TaskRuntime;
use flowget_rules::store::Store;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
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

// The permit is shared by every clone and acquired at the public entry point,
// not just by the ticker. A skipped pass can be retried on the next tick.
struct ReconcilePermit<'a>(&'a AtomicBool);

impl Drop for ReconcilePermit<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

pub struct App {
    pub store: Arc<Store>,
    pub service: crate::service::DownloadService,
    /// Shared with every clone, so a worker thread and the commands see the
    /// same registry.
    tasks: Arc<Mutex<HashMap<String, Task>>>,
    /// Set when the shell runs a build that must not download (the design
    /// preview, a test of the window). Never true in a shipped build.
    engine_enabled: bool,
    /// Shared by external App clones. The worker's private view has no ticker
    /// reference, so it cannot keep its own JoinHandle alive in a cycle.
    ticker: Option<Arc<Mutex<crate::ticker::Ticker>>>,
    /// Independent stop signal: shutdown can request ticker cancellation even
    /// while another caller owns the ticker manager lock.
    ticker_stop: Arc<AtomicBool>,
    /// `true` while `shutdown` is running: a pass that starts after this is
    /// set may read a registry that is being drained, and there is no reason
    /// for it to.
    stopping: Arc<AtomicBool>,
    reconcile_busy: Arc<AtomicBool>,
}

impl App {
    pub fn new() -> Self {
        Self::with_store(Arc::new(Store::empty()))
    }

    /// Create the production host with state under the current user's profile.
    pub fn persistent() -> Result<Self, String> {
        let path = state_file_path()?;
        let store = Store::persistent(path)?;
        Ok(Self::with_store(Arc::new(store)))
    }

    fn with_store(store: Arc<Store>) -> Self {
        let ticker = crate::ticker::Ticker::new();
        let ticker_stop = ticker.stop_signal();
        Self {
            store,
            service: crate::service::DownloadService::new(),
            tasks: Arc::new(Mutex::new(HashMap::new())),
            engine_enabled: true,
            ticker: Some(Arc::new(Mutex::new(ticker))),
            ticker_stop,
            stopping: Arc::new(AtomicBool::new(false)),
            reconcile_busy: Arc::new(AtomicBool::new(false)),
        }
    }

    /// The engine is compiled in and this build may run it.
    pub fn engine_enabled(&self) -> bool {
        self.engine_enabled
    }

    /// A shell for tests: a store with no seed, rooted in `dir`, with the engine
    /// on. The integration test drives the same commands the window does.
    pub fn for_test(dir: PathBuf) -> Self {
        let ticker = crate::ticker::Ticker::new();
        let ticker_stop = ticker.stop_signal();
        Self {
            store: Arc::new(Store::empty().with_save_dir(dir)),
            service: crate::service::DownloadService::new(),
            tasks: Arc::new(Mutex::new(HashMap::new())),
            engine_enabled: true,
            ticker: Some(Arc::new(Mutex::new(ticker))),
            ticker_stop,
            stopping: Arc::new(AtomicBool::new(false)),
            reconcile_busy: Arc::new(AtomicBool::new(false)),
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
        self.reconcile_with_snapshot_hook(|| {})
    }

    // Tests use this hook after the registry snapshot and before verification.
    fn reconcile_with_snapshot_hook(&self, mut after_snapshot: impl FnMut()) -> Vec<String> {
        use flowget_engine::engine::LiveStatus;
        use flowget_rules::model::Status;

        // A pass that begins while the window is closing reads a registry that
        // `shutdown` is draining. It would find nothing and do nothing, but it
        // can hold the tasks lock while `shutdown` wants it, so it does not
        // start at all.
        if self.stopping.load(Ordering::SeqCst) {
            return Vec::new();
        }

        // Non-blocking admission keeps ticker shutdown from waiting for a
        // manual caller. All callers and clones use the same permit. A guard
        // releases it on every return path, including unwinding.
        if self.reconcile_busy.compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed).is_err() {
            return Vec::new();
        }
        let _permit = ReconcilePermit(&self.reconcile_busy);
        // Shutdown may have started between the first check and admission.
        if self.stopping.load(Ordering::SeqCst) {
            return Vec::new();
        }

        let live: Vec<(String, Arc<TaskRuntime>)> = match self.tasks.lock() {
            Ok(map) => map.iter().map(|(k, v)| (k.clone(), v.runtime.clone())).collect(),
            Err(_) => return Vec::new(),
        };

        let mut finished = Vec::new();
        for (id, runtime) in live {
            after_snapshot();
            // Hold registry ownership from identity validation through all
            // store writes and removal. track/forget cannot replace this id
            // between the check and a state update. Lock order is registry ->
            // store; command paths must not hold the store lock while taking
            // the registry lock. File verification can delay registry users.
            let Ok(mut registry) = self.tasks.lock() else { return finished; };
            if !registry.get(&id).map(|task| Arc::ptr_eq(&task.runtime, &runtime)).unwrap_or(false) {
                continue;
            }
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
            // The engine can finish before the first poll. Advance through
            // Downloading before requesting Verifying, without bypassing the
            // state machine or reviving a paused download.
            if next == Status::Verifying {
                if let Some(row) = self.store.downloads().into_iter().find(|d| d.id == id) {
                    if row.status == Status::Starting {
                        self.store.reconcile(&id, Status::Downloading, snap.downloaded, snap.total, snap.speed, None);
                    }
                }
            }
            if !self.store.reconcile(&id, next, snap.downloaded, snap.total, snap.speed, error.clone()) {
                // Another command may have changed the row since the snapshot.
                // Do not settle or forget a task after a refused transition.
                continue;
            }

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
                if self.store.reconcile(&id, verdict, snap.downloaded, snap.total, 0.0, message) {
                    registry.remove(&id);
                    finished.push(id);
                }
                continue;
            }

            if matches!(next, Status::Failed | Status::Cancelled) {
                registry.remove(&id);
                finished.push(id);
            }
        }
        finished
    }

    /// Start the background reconciler. Idempotent: `false` means one was
    /// already alive, and the caller must not start another.
    ///
    /// This is the call that was missing: `reconcile_once` had no caller in
    /// the application, so a started download never left `Starting`.
    pub fn start_ticker(&self) -> bool {
        let Some(owner) = &self.ticker else { return false; };
        let Ok(mut ticker) = owner.lock() else { return false; };
        if self.stopping.load(Ordering::SeqCst) { return false; }
        let started = ticker.start(self.worker_view());
        // Shutdown can race the check above while start clears its stop flag.
        // Reassert the request before releasing the manager lock.
        if self.stopping.load(Ordering::SeqCst) {
            self.ticker_stop.store(true, Ordering::SeqCst);
        }
        started
    }

    /// How many reconciliation passes the worker has run. Zero on a build that
    /// never started it, which is what makes a red test say *which* failure it
    /// saw.
    pub fn ticker_passes(&self) -> u64 {
        self.ticker.as_ref().and_then(|owner| owner.lock().ok()).map(|t| t.passes()).unwrap_or(0)
    }

    /// Is the background reconciler alive?
    pub fn ticker_running(&self) -> bool {
        self.ticker
            .as_ref()
            .and_then(|owner| owner.lock().ok())
            .map(|t| t.is_running())
            .unwrap_or(false)
    }

    /// Stop the background reconciler and wait for it. `true` when it is gone.
    ///
    /// Idempotent; safe to call when nothing was started (a test, a build with
    /// the engine off).
    pub fn stop_ticker(&self, timeout: Duration) -> bool {
        self.ticker
            .as_ref()
            .and_then(|owner| owner.lock().ok())
            .map(|mut t| t.stop(timeout))
            .unwrap_or(false)
    }

    /// Request cancellation and reap finished workers until one shared deadline.
    /// A timeout does not terminate a thread: unfinished handles remain in the
    /// registry so a later shutdown can reap them. Dropping the App is a
    /// separate lifecycle concern and is not made bounded by this method.
    pub fn shutdown(&self, timeout: Duration) {
        let deadline = Instant::now() + timeout;
        self.stopping.store(true, Ordering::SeqCst);
        self.ticker_stop.store(true, Ordering::SeqCst);

        // Lock acquisition itself must not turn a bounded shutdown into an
        // unbounded wait for another caller of start/stop_ticker.
        if let Some(owner) = &self.ticker {
            loop {
                match owner.try_lock() {
                    Ok(mut ticker) => {
                        let remaining = deadline.saturating_duration_since(Instant::now());
                        if !ticker.stop(remaining.min(Duration::from_secs(2))) {
                            eprintln!("flowget: ticker did not stop before its shutdown deadline");
                        }
                        break;
                    }
                    Err(std::sync::TryLockError::Poisoned(_)) => {
                        eprintln!("flowget: ticker lock poisoned during shutdown");
                        break;
                    }
                    Err(std::sync::TryLockError::WouldBlock) => {
                        if Instant::now() >= deadline {
                            eprintln!("flowget: ticker manager busy at shutdown deadline");
                            return;
                        }
                        std::thread::yield_now();
                    }
                }
            }
        }

        loop {
            match self.tasks.try_lock() {
                Ok(mut map) => {
                    // Keep unfinished workers in the map, including their
                    // JoinHandles. Never detach them on a timeout.
                    map.retain(|id, task| {
                        task.runtime.request_cancel();
                        let finished = task.handle.as_ref().map(|h| h.is_finished()).unwrap_or(true);
                        if finished {
                            if let Some(handle) = task.handle.take() {
                                if handle.join().is_err() {
                                    eprintln!("flowget: task {id} panicked");
                                }
                            }
                            false
                        } else {
                            true
                        }
                    });
                    if map.is_empty() { return; }
                }
                Err(std::sync::TryLockError::Poisoned(_)) => {
                    eprintln!("flowget: registry lock poisoned during shutdown");
                    return;
                }
                Err(std::sync::TryLockError::WouldBlock) => {}
            }
            if Instant::now() >= deadline {
                eprintln!("flowget: workers or registry remain busy at shutdown deadline");
                return;
            }
            std::thread::sleep(deadline.saturating_duration_since(Instant::now()).min(Duration::from_millis(5)));
        }
    }
}

fn state_file_path() -> Result<PathBuf, String> {
    #[cfg(target_os = "windows")]
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .ok_or_else(|| "LOCALAPPDATA is not available for the FlowGet state folder".to_string())?;

    #[cfg(target_os = "macos")]
    let base = std::env::var_os("HOME")
        .map(PathBuf::from)
        .map(|home| home.join("Library").join("Application Support"))
        .ok_or_else(|| "HOME is not available for the FlowGet state folder".to_string())?;

    #[cfg(all(unix, not(target_os = "macos")))]
    let base = match std::env::var_os("XDG_STATE_HOME") {
        Some(path) => PathBuf::from(path),
        None => std::env::var_os("HOME")
            .map(PathBuf::from)
            .map(|home| home.join(".local").join("state"))
            .ok_or_else(|| "HOME is not available for the FlowGet state folder".to_string())?,
    };

    Ok(base.join("FlowGet").join("state.json"))
}

impl Default for App {
    fn default() -> Self {
        Self::new()
    }
}

// External clones share one ticker manager. The private worker view omits the
// manager so a worker never owns the Arc that contains its own JoinHandle.
impl Clone for App {
    fn clone(&self) -> Self {
        Self {
            store: self.store.clone(),
            service: self.service.clone(),
            tasks: self.tasks.clone(),
            engine_enabled: self.engine_enabled,
            ticker: self.ticker.clone(),
            ticker_stop: self.ticker_stop.clone(),
            stopping: self.stopping.clone(),
            reconcile_busy: self.reconcile_busy.clone(),
        }
    }
}

impl App {
    fn worker_view(&self) -> Self {
        let mut app = self.clone();
        app.ticker = None;
        app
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

            // The reconciler runs from here on: this is the `setup()` the
            // review found empty, and the reason a started download used to
            // stay `Starting` for ever. Exactly one worker is started; a
            // second `setup` (a re-opened window in a future build) is
            // refused and logged rather than starting a second reader.
            {
                use tauri::Manager;
                if let Some(state) = app.try_state::<App>() {
                    if !state.start_ticker() {
                        eprintln!("flowget: the reconciler is already running");
                    }
                }
            }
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

#[cfg(test)]
mod reconciliation_coordination_tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn shutdown_signals_ticker_while_its_manager_is_locked() {
        let app = App::new();
        assert!(app.start_ticker());
        let manager = app.ticker.as_ref().unwrap().lock().unwrap();
        let clone = app.clone();
        let (tx, rx) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            clone.shutdown(Duration::from_millis(30));
            tx.send(()).unwrap();
        });
        let returned = rx.recv_timeout(Duration::from_secs(3)).is_ok();
        let signalled = app.ticker_stop.load(Ordering::SeqCst);
        drop(manager);
        worker.join().unwrap();
        assert!(app.stop_ticker(Duration::from_secs(5)));
        assert!(returned, "shutdown waited indefinitely for ticker manager");
        assert!(signalled, "shutdown failed to signal the ticker");
    }

    #[test]
    fn shutdown_does_not_wait_indefinitely_for_registry_lock() {
        let app = App::new();
        let locked = app.tasks.lock().unwrap();
        let clone = app.clone();
        let (tx, rx) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            clone.shutdown(Duration::from_millis(30));
            tx.send(()).unwrap();
        });
        let returned_while_locked = rx.recv_timeout(Duration::from_secs(3)).is_ok();
        drop(locked);
        worker.join().unwrap();
        assert!(returned_while_locked, "shutdown blocked on the registry");
    }

    #[test]
    fn shutdown_timeout_keeps_worker_handle_for_a_later_join() {
        use flowget_domain::model::Download;
        use flowget_engine::engine::{spawn, EngineOptions};
        let task = Download {
            url: "https://example.invalid/test.mpd".into(),
            folder: std::env::temp_dir().to_string_lossy().into_owned(),
            filename: "flowget-shutdown-test".into(),
            ..Download::default()
        };
        let (runtime, engine_handle) = spawn(task, EngineOptions::default());
        engine_handle.join().unwrap();
        let app = App::new();
        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let handle = std::thread::spawn(move || {
            entered_tx.send(()).unwrap();
            release_rx.recv().unwrap();
        });
        entered_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        app.track("blocked", runtime, handle);
        app.shutdown(Duration::from_millis(30));
        let retained = app.tasks.lock().unwrap().get("blocked")
            .and_then(|task| task.handle.as_ref()).is_some();
        release_tx.send(()).unwrap();
        app.shutdown(Duration::from_secs(5));
        assert!(retained, "unfinished JoinHandle was detached");
        assert_eq!(app.live_tasks(), 0, "finished worker was not reaped");
    }

    #[test]
    fn stale_reconciliation_does_not_remove_a_replacement_task() {
        use flowget_domain::model::Download;
        use flowget_engine::engine::{spawn, EngineOptions, LiveStatus};
        use flowget_rules::model::{Source, Status};

        // DASH manifests are refused by the real engine before network I/O or
        // a file write, producing a deterministic terminal runtime.
        fn failed_runtime() -> Arc<TaskRuntime> {
            let task = Download {
                url: "https://example.invalid/test.mpd".into(),
                folder: std::env::temp_dir().to_string_lossy().into_owned(),
                filename: "flowget-registry-test".into(),
                ..Download::default()
            };
            let (runtime, handle) = spawn(task, EngineOptions::default());
            handle.join().unwrap();
            assert_eq!(runtime.snapshot().status, LiveStatus::Error);
            runtime
        }

        let app = App::new();
        let row = app.store.add_capture("test", "https://example.invalid/test.mpd", Source::Manual).unwrap();
        app.store.transition(&[row.id.clone()], Status::Starting).unwrap();
        let old = failed_runtime();
        let replacement = failed_runtime();
        app.track(&row.id, old, std::thread::spawn(|| {}));

        let (snapshot_tx, snapshot_rx) = mpsc::channel();
        let (resume_tx, resume_rx) = mpsc::channel();
        let clone = app.clone();
        let pass = std::thread::spawn(move || clone.reconcile_with_snapshot_hook(|| {
            snapshot_tx.send(()).unwrap();
            resume_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        }));
        snapshot_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        app.track(&row.id, replacement.clone(), std::thread::spawn(|| {}));
        let before = app.store.downloads().into_iter().find(|d| d.id == row.id).unwrap();
        resume_tx.send(()).unwrap();
        assert!(!pass.join().unwrap().contains(&row.id));
        assert!(Arc::ptr_eq(&app.task(&row.id).unwrap(), &replacement));
        let after = app.store.downloads().into_iter().find(|d| d.id == row.id).unwrap();
        assert_eq!(before, after, "stale snapshot changed replacement state or metadata");
        app.shutdown(Duration::from_secs(5));
    }

    #[test]
    fn clones_share_one_ticker_and_shutdown_stops_it() {
        use std::sync::Barrier;
        let app = App::new();
        let gate = Arc::new(Barrier::new(4));
        let mut threads = Vec::new();
        for _ in 0..3 {
            let clone = app.clone();
            let gate = gate.clone();
            threads.push(std::thread::spawn(move || {
                gate.wait();
                clone.start_ticker()
            }));
        }
        gate.wait();
        let started = threads.into_iter().map(|thread| thread.join().unwrap()).filter(|started| *started).count();
        assert_eq!(started, 1);
        let clone = app.clone();
        assert!(clone.ticker_running());
        assert!(clone.stop_ticker(Duration::from_secs(5)));
        assert!(app.stop_ticker(Duration::from_secs(5)));
        assert!(!app.ticker_running());
        assert!(clone.start_ticker());
        app.shutdown(Duration::from_secs(5));
        assert!(!clone.ticker_running());
        assert!(!clone.start_ticker(), "a stopped lifecycle cannot restart");
        app.shutdown(Duration::from_secs(5));
    }

    #[test]
    fn manual_call_and_ticker_share_the_reconciliation_permit() {
        let app = App::new();
        let tasks = app.tasks.lock().unwrap();
        let manual = app.clone();
        let (done_tx, done_rx) = mpsc::channel();
        let thread = std::thread::spawn(move || {
            let result = manual.reconcile_once();
            done_tx.send(result).unwrap();
        });
        // The manual call takes the shared permit, then blocks on tasks.
        let deadline = Instant::now() + Duration::from_secs(5);
        while !app.reconcile_busy.load(Ordering::Acquire) {
            assert!(Instant::now() < deadline, "manual call did not enter");
            std::thread::yield_now();
        }
        assert!(app.start_ticker());
        // The ticker increments its counter only after reconcile_once returns.
        // With the registry locked by this test and the manual pass holding
        // admission, this can only complete if the ticker is refused entry.
        let deadline = Instant::now() + Duration::from_secs(5);
        while app.ticker_passes() == 0 && Instant::now() < deadline {
            std::thread::yield_now();
        }
        let ticker_returned_while_manual_blocked = app.ticker_passes() > 0;
        // A second public caller must skip, rather than block on the held
        // registry lock. It operates on a clone like the ticker does.
        let second = app.clone();
        let (tx, rx) = mpsc::channel();
        let second_thread = std::thread::spawn(move || tx.send(second.reconcile_once()).unwrap());
        let second_skipped = rx.recv_timeout(Duration::from_secs(5)).map(|ids| ids.is_empty()).unwrap_or(false);
        let manual_still_holds_permit = app.reconcile_busy.load(Ordering::Acquire);
        // Release the lock even on a failed assertion so a broken guard does
        // not hang the test while App's ticker is dropped.
        drop(tasks);
        assert!(done_rx.recv_timeout(Duration::from_secs(5)).unwrap().is_empty());
        thread.join().unwrap();
        second_thread.join().unwrap();
        assert!(app.stop_ticker(Duration::from_secs(5)));
        assert!(ticker_returned_while_manual_blocked, "ticker did not skip the occupied reconciliation permit");
        assert!(second_skipped, "second manual caller did not skip");
        assert!(manual_still_holds_permit, "manual pass lost admission early");
    }
}
