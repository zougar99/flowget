//! A small HTTP API on the loopback interface.
//!
//! The desktop app already listens for the browser (a WebSocket on 1002 and a
//! local socket on 1003). This API is a third door: it lets anything on the
//! same machine — a script, a VPS with a tunnel, another program — drive the
//! app without a browser and without the window being open.
//!
//! It is the way to add a download from a command line on a server:
//!
//! ```text
//! curl -X POST http://127.0.0.1:1004/add -d "url=https://site.com/file.zip"
//! ```
//!
//! The server only listens on `127.0.0.1`, so it is not reachable from the
//! network by accident. The answers are JSON.

use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::mpsc::Sender;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// The port of the API (the extension uses 1002, the native host 1003).
pub const API_PORT: u16 = 1004;

/// The longest request the API accepts.
const MAX_REQUEST_BYTES: u64 = 256 * 1024;

/// True when the API is listening.
static LISTENING: AtomicBool = AtomicBool::new(false);

/// The port the API actually listens on (changed by `--api-port`).
static ACTIVE_PORT: std::sync::atomic::AtomicU16 = std::sync::atomic::AtomicU16::new(API_PORT);

/// A request the API received, with the channel used to answer it.
pub struct ApiRequest {
    pub method: String,
    pub path: String,
    pub body: String,
    pub reply: Sender<Value>,
}

impl ApiRequest {
    /// A field of the body, as text.
    pub fn field(&self, key: &str) -> Option<String> {
        self.body_field(key)
            .and_then(|value| value.as_str().map(|text| text.to_string()))
    }

    /// A field of the body, read as a JSON object first and as a plain
    /// "key=value" form after it (so `curl -d "url=..."` works).
    pub fn body_field(&self, key: &str) -> Option<Value> {
        if let Ok(value) = serde_json::from_str::<Value>(self.body.trim()) {
            if let Some(found) = value.get(key) {
                return Some(found.clone());
            }
            if let Some(found) = value.get(&key.replace('_', "")) {
                return Some(found.clone());
            }
        }
        // The plain form: "a=1&b=2".
        for part in self.body.split('&') {
            let Some((name, value)) = part.split_once('=') else {
                continue;
            };
            if name.trim() == key {
                return Some(Value::String(percent_decode(value)));
            }
        }
        None
    }
}

/// Decodes the "%20" and the "+" of a form body.
fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).unwrap_or("");
                match u8::from_str_radix(hex, 16) {
                    Ok(byte) => {
                        out.push(byte);
                        index += 3;
                    }
                    Err(_) => {
                        out.push(bytes[index]);
                        index += 1;
                    }
                }
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).to_string()
}

/// Starts the API server. Returns the port it listens on.
///
/// The port is fixed, like the other doors of the app, so the user does not
/// have to read it from a file.
pub fn start(tx: Sender<ApiRequest>) -> std::io::Result<u16> {
    start_on(tx, API_PORT)
}

/// Starts the API server on a chosen port (`--api-port`).
pub fn start_on(tx: Sender<ApiRequest>, port: u16) -> std::io::Result<u16> {
    if LISTENING.swap(true, Ordering::SeqCst) {
        return Ok(ACTIVE_PORT.load(Ordering::SeqCst));
    }
    let listener = TcpListener::bind(("127.0.0.1", port))?;
    let port = listener.local_addr()?.port();
    ACTIVE_PORT.store(port, Ordering::SeqCst);
    std::thread::Builder::new()
        .name("flowget-api".to_string())
        .spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { continue };
                let tx = tx.clone();
                std::thread::spawn(move || {
                    handle(stream, tx);
                });
            }
            LISTENING.store(false, Ordering::SeqCst);
        })?;
    Ok(port)
}

/// True when the API answers.
pub fn is_running() -> bool {
    let port = ACTIVE_PORT.load(Ordering::SeqCst);
    match std::net::TcpStream::connect_timeout(
        &format!("127.0.0.1:{port}")
            .parse()
            .expect("the address of the API is always valid"),
        Duration::from_millis(300),
    ) {
        Ok(stream) => {
            drop(stream);
            true
        }
        Err(_) => false,
    }
}

/// Reads one request and answers it.
fn handle(mut stream: std::net::TcpStream, tx: Sender<ApiRequest>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
    let Ok(peek) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(peek);

    // The first line: "GET /status HTTP/1.1".
    let mut line = String::new();
    if reader.read_line(&mut line).unwrap_or(0) == 0 {
        return;
    }
    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or("GET").to_string();
    let path = parts.next().unwrap_or("/").to_string();

    // The headers: the length of the body tells how much is read.
    let mut length = 0u64;
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header).unwrap_or(0) == 0 {
            break;
        }
        let trimmed = header.trim();
        if trimmed.is_empty() {
            break;
        }
        if let Some(value) = trimmed
            .strip_prefix("Content-Length:")
            .or_else(|| trimmed.strip_prefix("content-length:"))
        {
            length = value.trim().parse().unwrap_or(0);
        }
    }
    let length = length.min(MAX_REQUEST_BYTES);
    let mut body = vec![0u8; length as usize];
    if length > 0 {
        let _ = reader.read_exact(&mut body);
    }

    let (reply_tx, reply_rx) = std::sync::mpsc::channel();
    if tx
        .send(ApiRequest {
            method,
            path,
            body: String::from_utf8_lossy(&body).to_string(),
            reply: reply_tx,
        })
        .is_err()
    {
        write_answer(&mut stream, 503, &json!({ "ok": false, "error": "the app is closing" }));
        return;
    }
    let answer = reply_rx
        .recv_timeout(Duration::from_secs(15))
        .unwrap_or_else(|_| json!({ "ok": false, "error": "the app did not answer" }));
    let code = if answer.get("ok").and_then(|v| v.as_bool()) == Some(false) {
        400
    } else {
        200
    };
    write_answer(&mut stream, code, &answer);
}

/// Writes an HTTP answer with a JSON body.
fn write_answer(stream: &mut std::net::TcpStream, code: u16, value: &Value) {
    let body = serde_json::to_string(value).unwrap_or_else(|_| "{}".to_string());
    let text = format!(
        "HTTP/1.1 {code} OK\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(text.as_bytes());
    let _ = stream.flush();
}

/// The help of the API, as the answer of the root.
pub fn help() -> Value {
    json!({
        "ok": true,
        "name": "FlowGet API",
        "version": env!("CARGO_PKG_VERSION"),
        "commands": {
            "GET /status": "the state of the app",
            "GET /list": "the list of the downloads",
            "POST /add": "url=... &name=... &folder=... — adds a download",
            "POST /pause": "id=... — pauses a download",
            "POST /resume": "id=... — resumes a download",
            "POST /remove": "id=... — removes a download from the list",
            "POST /open": "id=... — opens the folder of a download"
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_body_is_read_in_both_forms() {
        let (tx, rx) = std::sync::mpsc::channel();
        let request = ApiRequest {
            method: "POST".to_string(),
            path: "/add".to_string(),
            body: r#"{"url":"https://a.test/f.zip","name":"f.zip"}"#.to_string(),
            reply: tx,
        };
        assert_eq!(request.field("url"), Some("https://a.test/f.zip".to_string()));
        assert_eq!(request.field("name"), Some("f.zip".to_string()));
        drop(rx);

        let (tx, rx) = std::sync::mpsc::channel();
        let request = ApiRequest {
            method: "POST".to_string(),
            path: "/add".to_string(),
            body: "url=https%3A%2F%2Fb.test%2Fg.zip&name=g.zip".to_string(),
            reply: tx,
        };
        assert_eq!(
            request.field("url"),
            Some("https://b.test/g.zip".to_string())
        );
        assert_eq!(request.field("name"), Some("g.zip".to_string()));
        drop(rx);
    }

    #[test]
    fn the_numbers_are_read_as_numbers() {
        let (tx, rx) = std::sync::mpsc::channel();
        let request = ApiRequest {
            method: "POST".to_string(),
            path: "/pause".to_string(),
            body: r#"{"id":12}"#.to_string(),
            reply: tx,
        };
        assert_eq!(request.body_field("id").and_then(|v| v.as_u64()), Some(12));
        drop(rx);
    }

    #[test]
    fn the_help_lists_the_commands() {
        let help = help();
        assert_eq!(help["ok"], true);
        assert!(help["commands"].get("POST /add").is_some());
    }
}
