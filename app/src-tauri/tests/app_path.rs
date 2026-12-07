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
}

impl TestServer {
    fn start(body: Vec<u8>) -> Self {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let server = Server::http(("127.0.0.1", port)).expect("server");
        let stop = Arc::new(AtomicBool::new(false));
        let ranges = Arc::new(AtomicUsize::new(0));
        let (flag, counter) = (stop.clone(), ranges.clone());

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
                    serve(request, &body);
                }
                Ok(None) => continue,
                Err(_) => break,
            }
        });

        Self { port, ranges, stop, handle: Some(handle) }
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
