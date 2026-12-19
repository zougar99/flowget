//! The end-to-end download test — the one test the whole project turns on.
//!
//! It does not stub the network, the disk, or the engine. A real HTTP server
//! listens on a real socket and serves a known payload; a `Download` goes
//! through the shell's command path; the file is read back from disk and its
//! SHA-256 is compared with the payload's.
//!
//! Before B2 this file could not compile against the shell: `app/` did not
//! depend on `flowget-engine` at all, so there was no download path to test.
//! The first run of this test is therefore RED for a reason that is visible in
//! `Cargo.toml`, not hidden behind an assertion.
//!
//! Run: `cargo test --test download_e2e -- --nocapture`

use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use flowget_desktop::service::{DownloadService, Outcome};
use sha2::{Digest, Sha256};
use tiny_http::{Header, Response, Server, StatusCode};

// ---------------------------------------------------------------------------
// The payload and the server
// ---------------------------------------------------------------------------

/// 64 KiB of bytes that are not constant, so a truncated or misplaced write
/// cannot hash to the right value by luck.
fn payload() -> Vec<u8> {
    (0..64 * 1024u32).map(|i| (i.wrapping_mul(2654435761) >> 13) as u8).collect()
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// A server that advertises `Accept-Ranges` and honours `Range`, because the
/// engine only segments a file when the server says it can. Serving without
/// ranges would test the single-connection path only.
struct TestServer {
    port: u16,
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl TestServer {
    fn start(body: Vec<u8>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().unwrap().port();
        drop(listener); // tiny_http binds its own socket on the same port below
        let server = Server::http(("127.0.0.1", port)).expect("server");
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();

        let handle = thread::spawn(move || {
            let body = body.clone();
            loop {
                if flag.load(Ordering::Relaxed) {
                    break;
                }
                match server.recv_timeout(Duration::from_millis(100)) {
                    Ok(Some(request)) => serve(request, &body),
                    Ok(None) => continue,
                    Err(_) => break,
                }
            }
        });

        Self { port, stop, handle: Some(handle) }
    }

    fn url(&self, name: &str) -> String {
        format!("http://127.0.0.1:{}/{name}", self.port)
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn serve(request: tiny_http::Request, body: &[u8]) {
    let total = body.len() as u64;
    let range = request
        .headers()
        .iter()
        .find(|h| h.field.as_str().as_str().eq_ignore_ascii_case("range"))
        .map(|h| h.value.as_str().to_string());

    let mut headers = vec![
        Header::from_bytes(&b"Content-Type"[..], &b"application/octet-stream"[..]).unwrap(),
        Header::from_bytes(&b"Accept-Ranges"[..], &b"bytes"[..]).unwrap(),
        // A stable validator: the engine refuses to resume across a changed
        // ETag, and a test server must not change it between requests.
        Header::from_bytes(&b"ETag"[..], &b"\"b2-test-payload\""[..]).unwrap(),
    ];

    if let Some(spec) = range {
        let start: usize = spec
            .trim_start_matches("bytes=")
            .split('-')
            .next()
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        let slice = &body[start.min(body.len())..];
        headers.push(
            Header::from_bytes(
                &b"Content-Range"[..],
                format!("bytes {start}-{}/{total}", total - 1).as_bytes(),
            )
            .unwrap(),
        );
        let _ = request.respond(
            Response::from_data(slice.to_vec())
                .with_status_code(StatusCode(206))
                .with_header(headers.remove(0))
                .with_header(headers.remove(0))
                .with_header(headers.remove(0))
                .with_header(headers.remove(0)),
        );
    } else {
        let _ = request.respond(
            Response::from_data(body.to_vec())
                .with_header(headers.remove(0))
                .with_header(headers.remove(0))
                .with_header(headers.remove(0)),
        );
    }
}

// ---------------------------------------------------------------------------
// Temporary directory
// ---------------------------------------------------------------------------

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let base = std::env::temp_dir().join(format!(
            "flowget-b2-{tag}-{}-{}",
            std::process::id(),
            Instant::now().elapsed().as_nanos()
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

// ---------------------------------------------------------------------------
// The tests
// ---------------------------------------------------------------------------

/// The test the project is named after.
///
/// One download, started through the same service the native backend commands call,
/// against a real server, landing on a real disk. Every assertion is about a
/// byte that actually exists.
#[test]
fn start_download_writes_a_file() {
    let body = payload();
    let server = TestServer::start(body.clone());
    let dir = TempDir::new("write");

    let service = DownloadService::new();
    let outcome = service
        .download_blocking(
            &server.url("payload.bin"),
            dir.path(),
            "payload.bin",
            Duration::from_secs(30),
        )
        .expect("the download must finish");

    // 1. the outcome says it completed, and it is the engine saying so
    assert!(outcome.is_completed(), "the service must report Completed, got {outcome:?}");

    // 2. the file exists
    let file = dir.path().join("payload.bin");
    assert!(file.is_file(), "{} was not created", file.display());

    // 3. the bytes are exactly the payload
    let written = std::fs::read(&file).expect("read back");
    assert_eq!(written.len(), body.len(), "written size differs from the payload");
    assert_eq!(written, body, "the bytes on disk are not the payload");

    // 4. the SHA-256 agrees, both with the payload and with the engine
    let expected = sha256_hex(&body);
    assert_eq!(sha256_hex(&written), expected, "the file's SHA-256 does not match");
    assert_eq!(
        outcome.sha256().map(str::to_string),
        Some(expected.clone()),
        "the engine's own SHA-256 must match the file on disk"
    );

    // 5. there are no leftovers: a finished segmented download cleans its parts
    let leftovers: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n.contains(".flowget-"))
        .collect();
    assert!(leftovers.is_empty(), "parts were left behind: {leftovers:?}");
}

/// The Approval Gate, proven at the entrance to the engine.
///
/// A row that is still `PendingApproval` must be refused **before** a thread is
/// spawned, so no byte of the file can exist afterwards. This is the test the
/// audit said was missing: the gate was in the store, but nothing downstream of
/// it could have written a file, so "the gate protects the download" was never
/// demonstrated.
#[test]
fn an_unapproved_download_writes_nothing() {
    let body = payload();
    let server = TestServer::start(body.clone());
    let dir = TempDir::new("gate");

    let service = DownloadService::new();
    let refusal = service
        .download_blocking_unapproved(&server.url("payload.bin"), dir.path(), "payload.bin")
        .expect_err("an unapproved download must be refused");

    assert!(
        refusal.contains("approval"),
        "the refusal must name the rule, got: {refusal}"
    );
    let file = dir.path().join("payload.bin");
    assert!(!file.exists(), "an unapproved download wrote {}", file.display());
}

/// A failed request must report the failure, not a Completed state with an
/// empty file. The server answers 404 for everything.
#[test]
fn a_failed_download_reports_an_error() {
    let dir = TempDir::new("error");
    let service = DownloadService::new();
    let outcome = service
        .download_blocking(
            "http://127.0.0.1:1/never.bin",
            dir.path(),
            "never.bin",
            Duration::from_secs(10),
        )
        .expect("the service must finish, even with an error");

    match outcome {
        Outcome::Failed(message) => assert!(!message.is_empty(), "the error must say something"),
        other => panic!("a dead port must fail, got {other:?}"),
    }
    assert!(!dir.path().join("never.bin").exists(), "a failed download must not leave a file");
}

/// An existing file is never overwritten: the service picks a free name.
#[test]
fn an_existing_file_is_not_overwritten() {
    let body = payload();
    let server = TestServer::start(body.clone());
    let dir = TempDir::new("exists");
    let existing = dir.path().join("payload.bin");
    std::fs::write(&existing, b"the user's own file").expect("seed");

    let service = DownloadService::new();
    let outcome = service
        .download_blocking(
            &server.url("payload.bin"),
            dir.path(),
            "payload.bin",
            Duration::from_secs(30),
        )
        .expect("the download must finish");

    assert!(outcome.is_completed(), "{outcome:?}");
    assert_eq!(
        std::fs::read(&existing).expect("original"),
        b"the user's own file",
        "the existing file was overwritten"
    );
    let second = dir.path().join("payload (1).bin");
    assert!(second.is_file(), "the download did not take a free name: {second:?}");
    assert_eq!(std::fs::read(&second).unwrap(), body);
}
