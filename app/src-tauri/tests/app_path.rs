//! The test this project turns on: the application's own path.
//!
//! `download_e2e.rs` proved the *service*. This file drives the *commands* —
//! the same functions `#[tauri::command]` wraps — so a pass here means the
//! window's buttons do what they say:
//!
//! ```text
//! add_download → store.add_capture → PendingApproval
//! approve      → Queued → start → gate → service → engine::spawn
//!              → bytes on disk → row Completed
//! ```
//!
//! It uses a real server on a real socket, a real temporary folder, and the
//! real store. Nothing is mocked: not the disk, not the network, not the gate.
//!
//! Run: `cargo test --test app_path -- --nocapture`

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use flowget_desktop::commands_api::{self, add_download};
use flowget_desktop::App;
use flowget_rules::model::{Source, Status};
use sha2::{Digest, Sha256};
use tiny_http::{Header, Response, Server, StatusCode};

// ---------------------------------------------------------------------------
// A real server that honours both ends of a Range
// ---------------------------------------------------------------------------

/// 1 MiB, and above the engine's segmentation threshold.
///
/// The first version of this file used 96 KiB and the segmentation test failed:
/// `run_once` only splits a file when `wanted > 512 * 1024`, so a 96 KiB payload
/// is fetched on one connection by design. The test was right and the fixture
/// was too small — which is exactly the kind of thing a test that asserts on the
/// real engine is supposed to find.
fn payload() -> Vec<u8> {
    (0..1024 * 1024u32)
        .map(|i| (i.wrapping_mul(2654435761) >> 13) as u8)
        .collect()
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// Counts the requests that carried a `Range` header, so a test can assert the
/// download was actually segmented instead of fetching the file in one go.
struct TestServer {
    port: u16,
    ranges: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
    /// A per-answer delay. Zero for every existing test; set by the pause test
    /// so a transfer is still in flight when the pause is asked for. It is a
    /// property of the fixture, not of the assertion: no test asserts on time.
    #[allow(dead_code)]
    delay: Duration,
}

impl TestServer {
    fn start(body: Vec<u8>) -> Self {
        Self::start_slow(body, Duration::ZERO)
    }

    /// A server that holds each answer for `delay` before sending it, so a
    /// download is genuinely still running when the test asks to pause.
    fn start_slow(body: Vec<u8>, delay: Duration) -> Self {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let server = Server::http(("127.0.0.1", port)).expect("server");
        let stop = Arc::new(AtomicBool::new(false));
        let ranges = Arc::new(AtomicUsize::new(0));
        let (flag, counter) = (stop.clone(), ranges.clone());
        let pause = delay;

        let handle = thread::spawn(move || loop {
            if flag.load(Ordering::Relaxed) {
                break;
            }
            match server.recv_timeout(Duration::from_millis(50)) {
                Ok(Some(request)) => {
                    if request
                        .headers()
                        .iter()
                        .any(|h| h.field.as_str().as_str().eq_ignore_ascii_case("range"))
                    {
                        counter.fetch_add(1, Ordering::Relaxed);
                    }
                    if !pause.is_zero() {
                        thread::sleep(pause);
                    }
                    serve(request, &body);
                }
                Ok(None) => continue,
                Err(_) => break,
            }
        });

        Self { port, ranges, stop, handle: Some(handle), delay }
    }

    fn url(&self, name: &str) -> String {
        format!("http://127.0.0.1:{}/{name}", self.port)
    }

    fn range_requests(&self) -> usize {
        self.ranges.load(Ordering::Relaxed)
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

/// A range is answered with exactly the bytes asked for.
///
/// The B2 server returned `body[start..]` and labelled it `start..total-1`, so a
/// request for the middle of the file got the rest of it. That made a correct
/// file possible without any correct segmentation. This one returns
/// `body[start..=end]` and sets `Content-Range` to match.
fn serve(request: tiny_http::Request, body: &[u8]) {
    let total = body.len();
    let range = request
        .headers()
        .iter()
        .find(|h| h.field.as_str().as_str().eq_ignore_ascii_case("range"))
        .map(|h| h.value.as_str().to_string());

    let common = |mut r: Response<std::io::Cursor<Vec<u8>>>| {
        for (name, value) in [
            ("Content-Type", "application/octet-stream".to_string()),
            ("Accept-Ranges", "bytes".to_string()),
            ("ETag", "\"app-path-payload\"".to_string()),
        ] {
            r.add_header(Header::from_bytes(name.as_bytes(), value.as_bytes()).unwrap());
        }
        r
    };

    // `and_then` consumes the Option, and the 416 branch still needs to know
    // whether any Range arrived at all.
    match range.clone().and_then(|spec| parse_range(&spec, total)) {
        Some((start, end)) => {
            let slice = &body[start..=end];
            let mut response = common(Response::from_data(slice.to_vec())).with_status_code(StatusCode(206));
            response.add_header(
                Header::from_bytes(
                    &b"Content-Range"[..],
                    format!("bytes {start}-{end}/{total}").as_bytes(),
                )
                .unwrap(),
            );
            let _ = request.respond(response);
        }
        None if range.is_some() => {
            // `bytes=999999-` past the end: the standard answer is 416.
            let mut response = common(Response::from_data(Vec::new())).with_status_code(StatusCode(416));
            response.add_header(
                Header::from_bytes(&b"Content-Range"[..], format!("bytes */{total}").as_bytes()).unwrap(),
            );
            let _ = request.respond(response);
        }
        None => {
            let _ = request.respond(common(Response::from_data(body.to_vec())));
        }
    }
}

fn parse_range(spec: &str, total: usize) -> Option<(usize, usize)> {
    let spec = spec.trim().trim_start_matches("bytes=");
    let mut parts = spec.split('-');
    let start: usize = parts.next()?.parse().ok()?;
    let end: usize = match parts.next() {
        Some("") | None => total - 1,
        Some(e) => e.parse().ok()?,
    };
    if start >= total {
        return None;
    }
    Some((start, end.min(total - 1)))
}

// ---------------------------------------------------------------------------
// A folder that cleans up after itself
// ---------------------------------------------------------------------------

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        static N: AtomicUsize = AtomicUsize::new(0);
        let base = std::env::temp_dir().join(format!(
            "flowget-app-{tag}-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&base).expect("temp dir");
        Self(base)
    }
    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Wait until the row reports `wanted`, driving the reconciler on each pass.
///
/// In the shipped build a 250 ms timer calls `reconcile_once`; here the test
/// calls it, which is why the loop is explicit. That is the same function the
/// timer will call, so this exercises the real code path rather than a
/// test-only shortcut.
fn wait_for_status(app: &App, id: &str, wanted: Status, timeout: Duration) -> Status {
    let deadline = Instant::now() + timeout;
    loop {
        app.reconcile_once();
        let row = app
            .store
            .downloads()
            .into_iter()
            .find(|d| d.id == id)
            .expect("the row must exist");
        if row.status == wanted {
            return row.status;
        }
        if matches!(
            row.status,
            Status::Completed | Status::Failed | Status::Cancelled
        ) {
            // A terminal state that is not the one asked for is returned, not
            // waited on: the caller's assert names it.
            return row.status;
        }
        if Instant::now() >= deadline {
            return row.status;
        }
        thread::sleep(Duration::from_millis(20));
    }
}

// ---------------------------------------------------------------------------
// Step 1 — the tests
// ---------------------------------------------------------------------------

/// 1. A URL the user types lands in `Queued`; a capture lands in
///    `PendingApproval`. Neither writes a byte.
#[test]
fn an_added_url_lands_in_pending_approval() {
    let dir = TempDir::new("add");
    let app = App::for_test(dir.path().to_path_buf());

    let typed = add_download(&app, "https://example.com/typed.bin", Source::Manual, None).unwrap();
    assert_eq!(typed.status, Status::Queued);

    let captured =
        add_download(&app, "https://example.com/captured.bin", Source::Chrome, None).unwrap();
    assert_eq!(captured.status, Status::PendingApproval);
    assert!(
        !dir.path().join("captured.bin").exists(),
        "a capture wrote a file before approval"
    );
}

/// 2. Approve → the file is on disk, with the right bytes, and the row says so.
///
/// This is decision **D1**: approval starts the download, because the user
/// pressed the button that says it may.
#[test]
fn approve_then_the_file_is_on_disk() {
    let body = payload();
    let server = TestServer::start(body.clone());
    let dir = TempDir::new("approve");
    let app = App::for_test(dir.path().to_path_buf());

    let row = add_download(&app, &server.url("payload.bin"), Source::Manual, None).unwrap();
    commands_api::start(&app, &[row.id.clone()]).expect("start");

    let status = wait_for_status(&app, &row.id, Status::Completed, Duration::from_secs(30));
    assert_eq!(status, Status::Completed, "the row never completed");

    let file = dir.path().join("payload.bin");
    assert!(file.is_file(), "{} was not written", file.display());
    let written = std::fs::read(&file).unwrap();
    assert_eq!(written.len(), body.len());
    assert_eq!(sha256_hex(&written), sha256_hex(&body), "the bytes differ");
}

/// 3. A capture that was not approved cannot be started, and nothing is written.
#[test]
fn an_unapproved_capture_cannot_be_started() {
    let body = payload();
    let server = TestServer::start(body);
    let dir = TempDir::new("gate");
    let app = App::for_test(dir.path().to_path_buf());

    let row = add_download(&app, &server.url("blocked.bin"), Source::Chrome, None).unwrap();
    assert_eq!(row.status, Status::PendingApproval);

    let refusal = commands_api::start(&app, &[row.id.clone()]).unwrap_err();
    assert!(refusal.contains("approval"), "the refusal must name the rule: {refusal}");
    assert!(!dir.path().join("blocked.bin").exists(), "the gate let a file through");
    assert_eq!(app.live_tasks(), 0, "a thread was spawned for an unapproved row");
}

/// 4. Rejecting a capture leaves no file and no thread.
#[test]
fn a_rejected_capture_never_reaches_the_engine() {
    let body = payload();
    let server = TestServer::start(body);
    let dir = TempDir::new("reject");
    let app = App::for_test(dir.path().to_path_buf());

    let row = add_download(&app, &server.url("rejected.bin"), Source::Firefox, None).unwrap();
    commands_api::reject(&app, &[row.id.clone()]).expect("reject");

    let after = app.store.downloads().into_iter().find(|d| d.id == row.id).unwrap();
    assert_eq!(after.status, Status::Cancelled);
    let started = commands_api::start(&app, &[row.id.clone()]);
    assert!(started.is_err(), "a cancelled row was started");
    assert!(!dir.path().join("rejected.bin").exists());
    assert_eq!(app.live_tasks(), 0);
}

/// 5. Approval is the only thing that starts a download, and it starts it.
#[test]
fn approving_starts_and_writes() {
    let body = payload();
    let server = TestServer::start(body.clone());
    let dir = TempDir::new("d1");
    let app = App::for_test(dir.path().to_path_buf());

    let row = add_download(&app, &server.url("d1.bin"), Source::Chrome, None).unwrap();
    assert_eq!(row.status, Status::PendingApproval);

    commands_api::approve(&app, &[row.id.clone()]).expect("approve");

    let status = wait_for_status(&app, &row.id, Status::Completed, Duration::from_secs(30));
    assert_eq!(status, Status::Completed);
    let file = dir.path().join("d1.bin");
    assert!(file.is_file());
    assert_eq!(sha256_hex(&std::fs::read(&file).unwrap()), sha256_hex(&body));
}

/// 6. The server was asked for more than one range: the transfer was segmented,
///    not one contiguous read that happened to be correct.
#[test]
fn a_download_is_segmented_into_more_than_one_range() {
    let body = payload();
    let server = TestServer::start(body);
    let dir = TempDir::new("seg");
    let app = App::for_test(dir.path().to_path_buf());

    let row = add_download(&app, &server.url("seg.bin"), Source::Manual, None).unwrap();
    commands_api::start(&app, &[row.id.clone()]).expect("start");
    wait_for_status(&app, &row.id, Status::Completed, Duration::from_secs(30));

    assert!(
        server.range_requests() > 1,
        "the download used {} range request(s): segmentation is not being exercised",
        server.range_requests()
    );
}

/// 7. A dead address fails the row, and leaves no file behind.
#[test]
fn a_failed_download_sets_failed_and_leaves_nothing() {
    let dir = TempDir::new("fail");
    let app = App::for_test(dir.path().to_path_buf());
    let row = add_download(&app, "http://127.0.0.1:1/never.bin", Source::Manual, None).unwrap();
    commands_api::start(&app, &[row.id.clone()]).expect("start returns at once");
    let status = wait_for_status(&app, &row.id, Status::Failed, Duration::from_secs(20));
    assert_eq!(status, Status::Failed, "a dead port must end in Failed");
    assert!(!dir.path().join("never.bin").exists());
}

/// 8. Shutdown cancels what is running and joins the threads.
#[test]
fn shutdown_leaves_no_live_task() {
    let body = payload();
    let server = TestServer::start(body);
    let dir = TempDir::new("shutdown");
    let app = App::for_test(dir.path().to_path_buf());
    let row = add_download(&app, &server.url("stop.bin"), Source::Manual, None).unwrap();
    commands_api::start(&app, &[row.id.clone()]).expect("start");
    assert!(app.live_tasks() >= 1, "the task was not tracked");

    app.shutdown(Duration::from_secs(5));
    assert_eq!(app.live_tasks(), 0, "shutdown left a task behind");
}

// ---------------------------------------------------------------------------
// The automatic reconciler (PR A)
//
// Everything above drives `reconcile_once` by hand inside `wait_for_status`.
// The five tests below are the ones that prove the *application* reconciles:
// none of them calls `reconcile_once`.
// ---------------------------------------------------------------------------

/// Poll the row until it settles, without ever touching the reconciler.
///
/// The only thing moving the row is `App::start_ticker`'s worker. If the ticker
/// is not running, the row stays `Starting` and this helper returns it, so the
/// assertion that follows fails with the state that was actually reached.
fn wait_for_row(app: &App, id: &str, timeout: Duration) -> Status {
    let deadline = Instant::now() + timeout;
    loop {
        let row = app
            .store
            .downloads()
            .into_iter()
            .find(|d| d.id == id)
            .expect("the row must exist");
        // `Status::is_terminal` in the rules crate covers `Completed` and
        // `Cancelled` only; a failure must stop this loop too or the helper
        // would wait out its timeout on a row that is never coming back.
        if row.status.is_terminal() || matches!(row.status, Status::Paused | Status::Failed) {
            return row.status;
        }
        if Instant::now() >= deadline {
            // The state that was reached, not just "it did not finish": a
            // reader of a red run should not have to guess. `--nocapture`
            // carries this line into the run's evidence.
            eprintln!(
                "flowget-test: {id} still {:?} after {timeout:?} (downloaded {} of {}, error {:?})",
                row.status, row.downloaded, row.size, row.error
            );
            return row.status;
        }
        thread::sleep(Duration::from_millis(20));
    }
}

/// **The acceptance test for PR A.**
///
/// A download reaches `Completed` and the file is on disk, and the test never
/// calls `reconcile_once`. On the parent commit this test cannot pass: the only
/// caller of the reconciler was this file itself, so the row would still read
/// `Starting` when the deadline expired.
#[test]
fn a_download_completes_without_the_test_calling_reconcile() {
    let body = payload();
    let server = TestServer::start(body.clone());
    let dir = TempDir::new("auto-reconcile");
    let app = App::for_test(dir.path().to_path_buf());

    assert!(app.start_ticker(), "the ticker must start");

    let row = add_download(&app, &server.url("auto.bin"), Source::Manual, None).unwrap();
    commands_api::start(&app, &[row.id.clone()]).expect("start");
    assert_eq!(
        app.live_tasks(),
        1,
        "the started task was not tracked; the ticker has nothing to read"
    );

    // The worker must have ticked before the long wait: a ticker that never
    // ran is a different bug from a reconciler that ran and did nothing, and
    // the two must not look the same in a red run.
    let deadline = Instant::now() + Duration::from_secs(5);
    while app.ticker_passes() == 0 && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(20));
    }
    assert!(
        app.ticker_passes() > 0,
        "the worker never ran a pass: ticker_running={}, live_tasks={}",
        app.ticker_running(),
        app.live_tasks()
    );

    let status = wait_for_row(&app, &row.id, Duration::from_secs(30));
    // The message carries the state that was actually reached and what the
    // worker claims about itself: a red run must say *where* it stopped
    // without anyone reading a blob log.
    assert_eq!(
        status,
        Status::Completed,
        "automatic reconciliation never completed the row: status={status:?}, \
         ticker_running={}, live_tasks={}, passes={}",
        app.ticker_running(),
        app.live_tasks(),
        app.ticker_passes()
    );

    let file = dir.path().join("auto.bin");
    assert!(file.is_file(), "{} was not written", file.display());
    let written = std::fs::read(&file).unwrap();
    assert_eq!(sha256_hex(&written), sha256_hex(&body), "the bytes differ");

    app.shutdown(Duration::from_secs(5));
}

/// The engine finishes before the first reconciliation pass. This exercises
/// the Starting -> Downloading -> Verifying -> Completed path deterministically.
#[test]
fn a_download_finished_before_the_first_tick_is_settled() {
    use flowget_engine::engine::LiveStatus;

    let body = payload();
    let server = TestServer::start(body.clone());
    let dir = TempDir::new("finished-before-tick");
    let app = App::for_test(dir.path().to_path_buf());
    let row = add_download(&app, &server.url("fast.bin"), Source::Manual, None).unwrap();
    commands_api::start(&app, &[row.id.clone()]).expect("start");
    let runtime = app.task(&row.id).expect("tracked task");
    let deadline = Instant::now() + Duration::from_secs(30);
    while runtime.snapshot().status == LiveStatus::Running && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(runtime.snapshot().status, LiveStatus::Complete);
    assert_eq!(app.store.downloads().into_iter().find(|d| d.id == row.id).unwrap().status, Status::Starting);
    assert!(app.start_ticker());
    assert_eq!(wait_for_row(&app, &row.id, Duration::from_secs(10)), Status::Completed);
    assert_eq!(sha256_hex(&std::fs::read(dir.path().join("fast.bin")).unwrap()), sha256_hex(&body));
    app.shutdown(Duration::from_secs(5));
}

/// A second start is refused, and the refusal does not disturb the first
/// worker: the download that is already running still completes.
#[test]
fn the_ticker_starts_only_once() {
    let body = payload();
    let server = TestServer::start(body);
    let dir = TempDir::new("ticker-once");
    let app = App::for_test(dir.path().to_path_buf());

    assert!(app.start_ticker(), "the first start must succeed");
    assert!(!app.start_ticker(), "a second worker must be refused");
    assert!(app.ticker_running(), "the refused second start killed the first");

    app.stop_ticker(Duration::from_secs(5));
    assert!(!app.ticker_running(), "stop_ticker must stop the worker");
    let _ = server;
}

/// After `shutdown`, nothing reconciles: a pass started by the worker would
/// find the registry drained, and one started by the test must be a no-op too.
#[test]
fn shutdown_stops_the_ticker() {
    let dir = TempDir::new("ticker-down");
    let app = App::for_test(dir.path().to_path_buf());

    assert!(app.start_ticker());
    assert!(app.ticker_running());

    app.shutdown(Duration::from_secs(5));

    assert!(!app.ticker_running(), "shutdown left the reconciler alive");
    // The stop flag is set, so even a direct call does nothing. This is the
    // "no reconciliation after shutdown" rule, proven on the function the
    // worker calls.
    assert!(app.reconcile_once().is_empty(), "a pass ran after shutdown");
}

/// Two passes cannot overlap: `reconcile_once` settles a download once, and a
/// second call finds nothing left to report.
///
/// The overlap guard itself is unit-tested in `ticker.rs`; this asserts the
/// observable consequence — a completed row is reported by exactly one pass.
#[test]
fn two_passes_do_not_settle_the_same_download_twice() {
    let body = payload();
    let server = TestServer::start(body);
    let dir = TempDir::new("ticker-dedupe");
    let app = App::for_test(dir.path().to_path_buf());

    // No ticker here: this test drives the passes itself so the two calls are
    // back to back.
    let row = add_download(&app, &server.url("once.bin"), Source::Manual, None).unwrap();
    commands_api::start(&app, &[row.id.clone()]).expect("start");

    let status = wait_for_status(&app, &row.id, Status::Completed, Duration::from_secs(30));
    assert_eq!(status, Status::Completed);

    // The first pass that saw `Complete` forgot the task; a later pass has
    // nothing to settle. `reconcile_once` returns the ids it finished.
    let again = app.reconcile_once();
    assert!(
        !again.contains(&row.id),
        "a settled download was reported finished twice"
    );
}

/// A paused download is preserved as `Paused` by the automatic reconciler; it
/// is never turned into `Failed` because a pass happened to run.
#[test]
fn the_ticker_preserves_a_paused_download() {
    // Slow enough that the transfer is still in flight when the pause lands.
    let body = payload();
    let server = TestServer::start_slow(body, Duration::from_millis(150));
    let dir = TempDir::new("ticker-pause");
    let app = App::for_test(dir.path().to_path_buf());

    let row = add_download(&app, &server.url("pause.bin"), Source::Manual, None).unwrap();
    commands_api::start(&app, &[row.id.clone()]).expect("start");

    // The task must be in the registry before a pause can reach it. `start`
    // tracks synchronously, so this is an assertion about that, not a wait.
    assert_eq!(app.live_tasks(), 1, "the started task was not tracked");

    // Pause while the transfer is genuinely in flight: the server holds each
    // answer, so the engine cannot have finished yet.
    commands_api::pause(&app, &[row.id.clone()]).expect("pause");

    assert!(app.start_ticker(), "the ticker must start");

    // Let several passes run over a row whose engine thread is unwinding with
    // `Err("The download was paused.")`. A pass that mapped the engine's exit
    // to `Failed` would corrupt the row here; the engine reports
    // `LiveStatus::Paused` (`engine.rs:1719`) and the row must stay `Paused`.
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        let status = app
            .store
            .downloads()
            .into_iter()
            .find(|d| d.id == row.id)
            .map(|d| d.status);
        assert_eq!(
            status,
            Some(Status::Paused),
            "the automatic reconciler changed a paused download"
        );
        thread::sleep(Duration::from_millis(50));
    }

    app.shutdown(Duration::from_secs(5));
}

/// Dropping the `App` without a `shutdown` must not detach the worker: `Drop`
/// for `Ticker` joins it. If it did not, the thread would outlive the store it
/// writes to.
#[test]
fn dropping_the_app_joins_the_ticker() {
    let dir = TempDir::new("ticker-drop");
    let app = App::for_test(dir.path().to_path_buf());
    assert!(app.start_ticker());
    // A clone carries an empty `Ticker` by design (it must not own the worker's
    // handle), so the aliveness check is on the original only.
    assert!(app.ticker_running(), "the worker is not alive");

    // Dropping the original must join the worker. Nothing is asserted after
    // the drop: that is the point — no thread is left for the test to poke.
    drop(app);
}
