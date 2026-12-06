use crate::inbox;
use crate::ipc;
use crate::model;
use serde_json::{json, Value};
#[cfg(test)]
use std::io::Cursor;
use std::io::{self, BufReader, BufWriter, Read, Write};

/// Largest message the host accepts (Chrome allows 64 MiB, a request is tiny).
const MAX_MESSAGE_BYTES: u32 = 8 * 1024 * 1024;

/// The name the browser uses to reach the host.
pub const HOST_NAME: &str = "com.flowget.host";

/// The id of the extension. It is pinned by the key in its manifest, so it
/// never changes and the host manifest can list it exactly.
pub const EXTENSION_ID: &str = "lipnnafdccpiiccngcfnmcadeapcolah";

/// Native messaging protocol (Chrome / Edge / Firefox): a 4-byte little-endian
/// unsigned length prefix followed by a UTF-8 JSON string. Responses use the same
/// framing, and must be flushed before the host exits.
fn read_message<R: Read>(r: &mut R) -> io::Result<Option<Value>> {
    let mut len_buf = [0u8; 4];
    let got = read_full(r, &mut len_buf)?;
    if got == 0 {
        // EOF
        return Ok(None);
    }
    let len = u32::from_le_bytes([len_buf[0], len_buf[1], len_buf[2], len_buf[3]]);
    if len > MAX_MESSAGE_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "native host: message too large",
        ));
    }
    let mut buf = vec![0u8; len as usize];
    let mut read = 0usize;
    while read < buf.len() {
        let r = r.read(&mut buf[read..])?;
        if r == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "native host: truncated message",
            ));
        }
        read += r;
    }
    let text = String::from_utf8(buf)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
    let v: Value = serde_json::from_str(&text).map_err(|e| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("native host: bad json: {e}"),
        )
    })?;
    if v.is_null() {
        return Ok(None);
    }
    Ok(Some(v))
}

fn read_full<R: Read>(r: &mut R, buf: &mut [u8]) -> io::Result<usize> {
    let mut total = 0usize;
    while total < buf.len() {
        let n = r.read(&mut buf[total..])?;
        if n == 0 {
            break;
        }
        total += n;
    }
    Ok(total)
}

fn write_message<W: Write>(w: &mut W, v: &Value) -> io::Result<()> {
    let text = serde_json::to_string(v)?;
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(4 + bytes.len());
    out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(bytes);
    w.write_all(&out)?;
    w.flush()?;
    Ok(())
}

/// Leaves the download in the inbox and starts the desktop app, so the app
/// picks it up (it owns the download list and decides what starts).
/// Writes the capture to the inbox without starting the app.
///
/// It is the write-ahead copy: it exists before the app is asked, so a crash of
/// the app between its answer and its next save cannot lose the link. The whole
/// command is kept (cookies, user agent, size), so a capture that waits here is
/// downloaded exactly like one that arrived with the app running.
fn write_inbox(capture_id: &str, command: &Value) -> Result<(), String> {
    let url = command
        .get("url")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    if url.is_empty() {
        return Err("missing url".to_string());
    }
    inbox::write_capture(capture_id, command)
        .map(|_path| ())
        .map_err(|err| format!("could not queue the download: {err}"))
}

/// Starts the desktop application. The standard streams are detached so the
/// child can never write into the browser's native messaging pipe.
fn start_gui(args: &[&str]) {
    let Some(exe) = ipc::gui_exe_path() else {
        return;
    };
    use std::process::{Command, Stdio};
    let _ = Command::new(exe)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

/// Hands the command to the running desktop app. Falls back to the inbox when
/// nothing is running or the app did not answer, so a capture is never lost.
fn handle_download(msg: &Value) -> Value {
    let url = msg.get("url").and_then(|v| v.as_str()).unwrap_or("");
    if url.trim().is_empty() {
        return json!({ "status": "error", "message": "missing url" });
    }

    // The id travels with the capture: if the command has to be queued as
    // well, the app recognises it and does not add it twice. The id of the
    // extension is kept when there is one (a capture retried over another
    // transport must keep the same id, or the dedupe never matches).
    let capture_id = msg
        .get("capture_id")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(str::to_string)
        .unwrap_or_else(inbox::new_capture_id);
    let mut command = msg.clone();
    if let Some(object) = command.as_object_mut() {
        object.insert("capture_id".to_string(), json!(capture_id.clone()));
    }

    // Write-ahead: the link is on disk before the app is asked. The app removes
    // the copy when it takes the link, so an app that dies right after its
    // "ok" answer still finds the capture on the next start.
    let stored = write_inbox(&capture_id, &command).is_ok();

    // The app may still be starting up: it is waited for a moment before the
    // capture is left in the inbox.
    let mut answer = ipc::send_to_app(&command).ok().flatten();
    if answer.is_none() && ipc::wait_for_app(std::time::Duration::from_secs(3)) {
        answer = ipc::send_to_app(&command).ok().flatten();
    }

    match answer {
        Some(mut response) => {
            // The app saw the link (it added it or refused it): the copy on
            // disk is not needed any more.
            if stored {
                crate::inbox::remove_entry(&capture_id);
            }
            if response.get("status").and_then(|v| v.as_str()) == Some("ok") {
                if let Some(obj) = response.as_object_mut() {
                    obj.insert("delivered".to_string(), json!("app"));
                    obj.insert("capture_id".to_string(), json!(capture_id));
                }
            }
            response
        }
        None => {
            // Nobody answered: the copy on disk keeps the link and starts the
            // app (a second one is opened only when none runs).
            if stored {
                start_gui(&["--show"]);
                json!({
                    "status": "ok",
                    "action": "download",
                    "queued": capture_id,
                    "delivered": "queue",
                })
            } else {
                json!({
                    "status": "error",
                    "message": "the app did not answer and the link could not be queued"
                })
            }
        }
    }
}

/// Sends the command to the app. It is tried a few times: the app may still
/// be starting up, and a browser that asks too early would think the app is
/// closed.
fn send_to_app_waiting(msg: &Value) -> Option<Value> {
    for attempt in 0..3 {
        if let Ok(Some(response)) = ipc::send_to_app(msg) {
            if response.get("status").and_then(|v| v.as_str()) == Some("ok") {
                return Some(response);
            }
        }
        if attempt < 2 {
            std::thread::sleep(std::time::Duration::from_millis(700));
        }
    }
    None
}

fn handle_sniff_media(msg: &Value) -> Value {
    let url = msg.get("url").and_then(|v| v.as_str()).unwrap_or("");
    if url.trim().is_empty() {
        return json!({ "status": "error", "message": "missing url" });
    }
    // Prefer the running instance: it already owns the window and the state.
    if let Some(response) = send_to_app_waiting(msg) {
        return response;
    }
    // Nothing running: start the app with the page to scan.
    start_gui(&["--sniff-media", url]);
    json!({
        "status": "ok",
        "action": "sniff_media",
        "message": "Media sniffing started",
        "delivered": "app"
    })
}

fn handle_show(msg: &Value) -> Value {
    // Ask the running instance to show its window instead of opening a second
    // copy of the app (two copies would fight over the state file).
    if let Some(response) = send_to_app_waiting(msg) {
        return response;
    }
    start_gui(&["--show"]);
    json!({ "status": "ok", "action": "show" })
}

fn handle_ping(msg: &Value) -> Value {
    if let Some(response) = send_to_app_waiting(msg) {
        return response;
    }
    // The app did not answer: it is closed (or it is still starting up).
    let path = ipc::ipc_port_path();
    log_command(&format!(
        "the app did not answer (port file {} exists: {})",
        path.display(),
        path.exists()
    ));
    json!({
        "status": "ok",
        "action": "pong",
        "version": env!("CARGO_PKG_VERSION"),
        "running": false
    })
}

fn handle_status(msg: &Value) -> Value {
    if let Some(response) = send_to_app_waiting(msg) {
        return response;
    }
    let state = model::load_state_raw().unwrap_or_default();
    let active = state
        .downloads
        .iter()
        .filter(|d| d.status == model::Status::Downloading)
        .count();
    let queued = state
        .downloads
        .iter()
        .filter(|d| d.status == model::Status::Queued)
        .count();
    json!({
        "status": "ok",
        "action": "status",
        "downloads_total": state.downloads.len(),
        "downloads_active": active,
        "downloads_queued": queued,
        "running": false
    })
}

fn handle_about(_msg: &Value) -> Value {
    json!({
        "status": "ok",
        "action": "about",
        "name": "FlowGet",
        "version": env!("CARGO_PKG_VERSION"),
        "description": "FlowGet native messaging host"
    })
}

/// The settings of the browser bridge live in the app. When the app is
/// closed they are read from the state file, so the extension always shows
/// the same values.
fn handle_get_settings(msg: &Value) -> Value {
    if let Ok(Some(response)) = ipc::send_to_app(msg) {
        if response.get("status").and_then(|v| v.as_str()) == Some("ok") {
            return response;
        }
    }
    let settings = model::load_browser_settings().unwrap_or_default();
    json!({
        "status": "ok",
        "action": "get_settings",
        "settings": settings,
        "host_name": HOST_NAME,
        "running": false
    })
}

/// Only the running app may change the settings: it owns them.
fn handle_set_settings(msg: &Value) -> Value {
    match ipc::send_to_app(msg) {
        Ok(Some(response)) => response,
        _ => json!({
            "status": "error",
            "message": "The FlowGet app is not running."
        }),
    }
}

/// One line of the audit trail: what the browser asked for, and **what the
/// app decided about it**.
///
/// Before this, every capture wrote `download -> ok`, which says nothing a
/// user could act on: not the site, not the size, not whether the file was
/// taken or is still waiting for a yes. The line is the only record of a
/// capture that never became a row (a refusal, an app that was closed), so it
/// has to stand on its own.
///
/// `url` carries a query string that may hold a session token: the line keeps
/// only the host, the path and the file name. A cookie or an authorization
/// header is never logged.
fn describe_command(action: &str, msg: &Value, response: &Value) -> String {
    let status = response
        .get("status")
        .and_then(|v| v.as_str())
        .unwrap_or("?");
    if action != "download" {
        return format!("{action} -> {status}");
    }
    let url = msg.get("url").and_then(|v| v.as_str()).unwrap_or("");
    let host = url
        .split("://")
        .nth(1)
        .and_then(|rest| rest.split('/').next())
        .unwrap_or("?");
    // The path is where the file name lives; the query is not kept.
    let path = url
        .split("://")
        .nth(1)
        .map(|rest| {
            let mut parts = rest.split('/');
            // The first part is the host, which has its own line above.
            parts.next();
            parts.collect::<Vec<_>>().join("/")
        })
        .unwrap_or_default();
    let path: String = path
        .split('?')
        .next()
        .unwrap_or("")
        .chars()
        .take(80)
        .collect();
    let name = response
        .get("filename")
        .and_then(|v| v.as_str())
        .filter(|name| !name.is_empty())
        .unwrap_or("(no name)");
    let decision = match response.get("pending").and_then(|v| v.as_bool()) {
        Some(true) => "waiting for approval",
        Some(false) => "started",
        None => status,
    };
    let via = msg.get("via").and_then(|v| v.as_str()).unwrap_or("browser");
    format!("download via {via}: {host}/{path} -> {name} [{decision}]")
}

/// Writes one line to the browser log, so the user can see what the browser
/// asked for and what the answer was.
fn log_command(line: &str) {
    let path = model::browser_log_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    // Rotate by renaming, so a concurrent writer never loses a line.
    if let Ok(meta) = std::fs::metadata(&path) {
        if meta.len() > 64 * 1024 {
            let _ = std::fs::rename(&path, path.with_extension("log.old"));
        }
    }
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        use std::io::Write;
        let stamp = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
        let _ = writeln!(file, "[{stamp}] {line}");
    }
}

/// Reads one message from the browser, answers it, and ends.
///
/// The browser starts a **new host process for every message** and keeps the
/// pipe of the input open while it waits for the answer. A host that waits
/// for a second message therefore never ends, and the browser never gets its
/// answer: the extension waits forever and nothing happens. So the host
/// reads exactly one message, writes the answer, flushes it and exits.
pub fn run_native_host() -> io::Result<()> {
    let stdin = std::io::stdin();
    let handle = stdin.lock();
    let mut reader = BufReader::new(handle);
    let stdout = std::io::stdout();
    let mut writer = BufWriter::new(stdout.lock());

    let Some(msg) = read_message(&mut reader)? else {
        return Ok(());
    };
    let action = msg.get("action").and_then(|v| v.as_str()).unwrap_or("?");
    let response = match action {
        "download" => handle_download(&msg),
        "sniff_media" => handle_sniff_media(&msg),
        "show" => handle_show(&msg),
        "ping" => handle_ping(&msg),
        "status" => handle_status(&msg),
        "about" => handle_about(&msg),
        "get_settings" => handle_get_settings(&msg),
        "set_settings" => handle_set_settings(&msg),
        // Every other command of the extension (list, get_categories,
        // grab_page, open_browser_settings, pause/resume/remove/open,
        // browser_history, ...) belongs to the app. Forward it instead of
        // answering "unknown action" — the host is a bridge, not a gate.
        _ => match ipc::send_to_app(&msg) {
            Ok(Some(response)) => response,
            Ok(None) => json!({
                "status": "error",
                "message": "the FlowGet app is not running",
                "action": action
            }),
            Err(error) => json!({
                "status": "error",
                "message": format!("the app did not answer: {error}"),
                "action": action
            }),
        },
    };
    log_command(&describe_command(action, &msg, &response));
    write_message(&mut writer, &response)?;
    writer.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_audit_line_names_the_site_and_the_decision() {
        let msg = json!({
            "action": "download",
            "url": "https://cdn.site.test/files/movie.mkv?token=SECRET",
            "via": "downloads"
        });
        let waiting = json!({ "status": "ok", "pending": true, "filename": "movie.mkv" });
        let line = describe_command("download", &msg, &waiting);
        assert!(
            line.contains("cdn.site.test"),
            "the site is in the line: {line}"
        );
        assert!(
            line.contains("movie.mkv"),
            "the file is in the line: {line}"
        );
        assert!(
            line.contains("waiting for approval"),
            "the decision is in the line: {line}"
        );
        // A query string can carry a session token: it must not be written.
        assert!(!line.contains("SECRET"), "a token is never logged: {line}");
        assert!(!line.contains('?'), "the query is dropped: {line}");

        let started = json!({ "status": "ok", "pending": false, "filename": "movie.mkv" });
        assert!(describe_command("download", &msg, &started).contains("started"));

        // A command the app does not know is still worth a line: the host is
        // where a broken extension shows itself.
        let other = describe_command("grab_page", &json!({}), &json!({ "status": "error" }));
        assert_eq!(other, "grab_page -> error");
    }

    #[test]
    fn native_messaging_framing_roundtrip() {
        let mut buf = Vec::new();
        let v = json!({ "action": "download", "url": "https://example.com/movie.zip" });
        write_message(&mut buf, &v).unwrap();
        let mut cur = Cursor::new(buf.clone());
        let got = read_message(&mut cur).unwrap().unwrap();
        assert_eq!(got["action"].as_str().unwrap(), "download");
        assert_eq!(
            got["url"].as_str().unwrap(),
            "https://example.com/movie.zip"
        );
        // EOF now (empty cursor => EOF).
        let mut cur2 = Cursor::new(Vec::<u8>::new());
        assert!(read_message(&mut cur2).unwrap().is_none());
    }
}
