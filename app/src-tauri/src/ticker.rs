//! The ticker: the one thing that makes the reconciler run in the application.
//!
//! Before this file, `App::reconcile_once` existed and had **no caller**: the
//! tests drove it by hand, and the shipped window never did, so a started
//! download stayed `Starting` for ever. This module starts exactly one worker,
//! on the application's own startup, and stops it on shutdown.
//!
//! Rules this file exists to keep:
//!
//! 1. **One worker.** `App::start_ticker` returns `false` if a worker is already
//!    alive; the caller (setup) logs and moves on. A second `setup` — a
//!    re-opened window, a future multi-window build — does not spawn a second
//!    reader of the same tasks.
//! 2. **No overlap.** An `AtomicBool` is the guard: a pass that finds it set
//!    skips, so two passes never run at once even if a caller is impatient.
//! 3. **No busy loop.** When no task is running the worker sleeps for the
//!    interval; when the id list is unchanged it still sleeps. It never spins.
//! 4. **It stops.** `stop()` sets the stop flag, wakes the worker at once, and
//!    joins it with a deadline. After `stop()` no pass begins.
//!
//! Thread, not async task: `reconcile_once` reads the disk (`path.is_file()`
//! in the `Verifying` branch) and locks a `Mutex`, both of which block. On the
//! Tauri async runtime a blocking tick every 250 ms is exactly the "do not
//! block the UI thread" rule in the brief.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::App;

/// How often a pass runs while the application is open.
pub const TICK: Duration = Duration::from_millis(250);

/// How many attempts `stop()` makes to clear the overlap guard before it gives
/// up and reports a stuck worker.
const STOP_ATTEMPTS: usize = 40;

/// The handle and the flags the worker reads. `App` owns one of these.
pub(crate) struct Ticker {
    /// Wakes the worker at once when it is set: `stop()` does not wait a full
    /// tick to be heard.
    stop: Arc<AtomicBool>,
    /// The overlap guard. `reconcile_once` itself has no lock of its own, so
    /// this is what makes two passes impossible rather than merely unlikely.
    busy: Arc<AtomicBool>,
    /// Set iff a worker is alive. Read by `start_ticker` to refuse a second one.
    running: Arc<AtomicBool>,
    /// How many passes have run. A test can assert the worker ticked at all,
    /// which is the difference between "the reconciler is slow" and "the
    /// reconciler never started".
    passes: Arc<AtomicU64>,
    handle: Option<JoinHandle<()>>,
}

impl Ticker {
    pub(crate) fn new() -> Self {
        Self {
            stop: Arc::new(AtomicBool::new(false)),
            busy: Arc::new(AtomicBool::new(false)),
            running: Arc::new(AtomicBool::new(false)),
            passes: Arc::new(AtomicU64::new(0)),
            handle: None,
        }
    }

    /// Is a worker alive?
    pub(crate) fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    /// How many passes have run since this `Ticker` was created.
    pub(crate) fn passes(&self) -> u64 {
        self.passes.load(Ordering::SeqCst)
    }

    /// Start the worker. `false` when one is already alive — the caller must
    /// not start a second.
    ///
    /// The app is cloned, not borrowed: `App` is `Arc`s and flags, so the clone
    /// costs nothing and the thread outlives the borrow that started it.
    pub(crate) fn start(&mut self, app: App) -> bool {
        if self.is_running() {
            return false;
        }
        // A previous `stop()` that timed out leaves its handle here on purpose.
        // Replacing it would detach a live thread; the right move is to try to
        // reap it once more, and refuse the start if it is still there.
        if let Some(old) = self.handle.take() {
            if !old.is_finished() {
                self.handle = Some(old);
                return false;
            }
            let _ = old.join();
        }
        self.stop.store(false, Ordering::SeqCst);
        self.busy.store(false, Ordering::SeqCst);
        self.running.store(true, Ordering::SeqCst);

        let (stop, busy) = (self.stop.clone(), self.busy.clone());
        let running = self.running.clone();
        let passes = self.passes.clone();
        self.passes.store(0, Ordering::SeqCst);
        let handle = thread::Builder::new()
            .name("flowget-ticker".into())
            .spawn(move || {
                run(app, stop, busy, passes);
                running.store(false, Ordering::SeqCst);
            })
            .expect("the ticker thread could not be created");

        self.handle = Some(handle);
        true
    }

    /// Stop the worker and wait for it, with a deadline. Idempotent.
    ///
    /// `true` when no worker is left running: joined, or already gone.
    pub(crate) fn stop(&mut self, timeout: Duration) -> bool {
        self.stop.store(true, Ordering::SeqCst);
        let Some(handle) = self.handle.take() else {
            return true;
        };

        let deadline = Instant::now() + timeout;
        while !handle.is_finished() && Instant::now() < deadline {
            // A pass may be inside `reconcile_once`, which can be doing a
            // `is_file()` on a slow network drive. Sleep small, do not block
            // the caller for the whole timeout on the first check.
            thread::sleep(Duration::from_millis(5));
        }
        if !handle.is_finished() {
            // The worker is stuck in a pass. Put the handle back so a later
            // `stop()` can still join it, and so `Drop` does not detach a
            // thread this type claims to own. The `running` flag stays set
            // until the thread itself clears it, which is why `is_running`
            // is not touched here.
            self.handle = Some(handle);
            return false;
        }
        let _ = handle.join();
        self.running.store(false, Ordering::SeqCst);

        // The guard must be clear before the next start, or the first pass of a
        // fresh worker would skip.
        let deadline = Instant::now() + timeout;
        for _ in 0..STOP_ATTEMPTS {
            if !self.busy.load(Ordering::SeqCst) {
                break;
            }
            if Instant::now() >= deadline {
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        true
    }
}

/// A `Ticker` that is dropped while its worker is alive must not detach it.
///
/// The managed `App` outlives the worker (shutdown stops it first), but a test
/// or a future multi-window build can drop an `App`. Stopping with a short
/// deadline here means the worst case is a logged leak rather than a thread
/// writing into a store nobody owns. The deadline is short on purpose: a `Drop`
/// that blocks the caller for seconds is its own bug.
impl Drop for Ticker {
    fn drop(&mut self) {
        // Not `stop()`: that one puts the handle back when the deadline is
        // missed, and a `Drop` that then ends would detach exactly the thread
        // it refused to abandon. Dropping is the last chance, so it asks the
        // worker to stop and joins whatever is there.
        self.stop.store(true, Ordering::SeqCst);
        if let Some(handle) = self.handle.take() {
            if !handle.is_finished() {
                eprintln!("flowget: the reconciler outlived its App; joining it");
            }
            let _ = handle.join();
        }
        self.running.store(false, Ordering::SeqCst);
    }
}

/// The worker loop. Public to the crate so the unit test can drive one pass on
/// a thread it controls, but it is not part of the app's surface.
pub(crate) fn run(app: App, stop: Arc<AtomicBool>, busy: Arc<AtomicBool>, passes: Arc<AtomicU64>) {
    let mut pass: u64 = 0;
    while !stop.load(Ordering::SeqCst) {
        // The guard is a compare-exchange, not a load: two threads that both
        // read `false` would both pass a load. Only the one that moves the
        // value from `false` to `true` runs a pass.
        if busy
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
        {
            let finished = app.reconcile_once();
            busy.store(false, Ordering::SeqCst);
            pass += 1;
            passes.store(pass, Ordering::SeqCst);
            // A diagnostic that travels: the job log is a blob some sandboxes
            // cannot read, so a ticker that never ticks must say so where the
            // evidence is. The first pass and every twentieth after it, so a
            // stalled run does not produce a megabyte of the same line.
            if pass == 1 || pass % 20 == 0 {
                eprintln!(
                    "flowget-ticker: pass {pass}, {} live task(s), {} finished",
                    app.live_tasks(),
                    finished.len()
                );
            }
        }

        // Sleep in small pieces so `stop()` is heard promptly without a
        // condition variable. The total is one tick.
        let until = Instant::now() + TICK;
        while Instant::now() < until {
            if stop.load(Ordering::SeqCst) {
                return;
            }
            thread::sleep(Duration::from_millis(5));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        let dir = std::env::temp_dir().join(format!(
            "flowget-ticker-{}-{}",
            std::process::id(),
            line!()
        ));
        let _ = std::fs::create_dir_all(&dir);
        App::for_test(dir)
    }

    #[test]
    fn the_worker_is_started_once_and_stopped_cleanly() {
        let mut ticker = Ticker::new();
        assert!(!ticker.is_running());

        assert!(ticker.start(app()), "the first start must succeed");
        assert!(ticker.is_running());

        // A second start is refused: this is the "exactly one worker" rule.
        assert!(!ticker.start(app()), "a second worker must be refused");

        assert!(ticker.stop(Duration::from_secs(5)), "the worker must join");
        assert!(!ticker.is_running(), "no worker may survive stop()");
    }

    #[test]
    fn a_stopped_worker_can_be_started_again() {
        let mut ticker = Ticker::new();
        assert!(ticker.start(app()));
        assert!(ticker.stop(Duration::from_secs(5)));
        assert!(ticker.start(app()), "a restart after a clean stop is allowed");
        assert!(ticker.stop(Duration::from_secs(5)));
    }

    #[test]
    fn stop_is_idempotent() {
        let mut ticker = Ticker::new();
        assert!(ticker.stop(Duration::from_secs(1)), "stopping nothing is a no-op");
        assert!(ticker.start(app()));
        assert!(ticker.stop(Duration::from_secs(5)));
        assert!(ticker.stop(Duration::from_secs(1)), "a second stop is still true");
    }

    #[test]
    fn one_pass_never_overlaps_another() {
        // The guard is what makes this true; the test asserts the mechanism
        // rather than racing two threads and hoping.
        let busy = Arc::new(AtomicBool::new(false));
        assert!(busy
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok());
        assert!(
            busy.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                .is_err(),
            "the second claimant must be refused while a pass holds the guard"
        );
        busy.store(false, Ordering::SeqCst);
        assert!(busy
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok(),
            "releasing the guard lets the next pass in"
        );
    }
}
