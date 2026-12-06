//! A small WebSocket server, so the extension can talk to the app directly.
//!
//! The original browser integration module listens on `127.0.0.1:1001` and the
//! browser extension connects to it with a WebSocket; the native messaging
//! host is only the fallback. FlowGet does the same on port 1002 (1001
//! belongs to FlowGet itself when it is installed).
//!
//! The protocol is plain JSON: the extension sends `{"id": 1, "action": ...}`
//! and the app answers `{"id": 1, "result": {...}}`. The app can also push
//! messages (`{"type": "status", ...}`) without being asked.

use crate::ipc::IpcRequest;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The magic string of the WebSocket handshake (RFC 6455).
const GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
const MAX_FRAME: u64 = 8 * 1024 * 1024;

/// The connections of the running app.
#[derive(Clone, Default)]
pub struct Hub {
    clients: Arc<Mutex<Vec<Arc<Mutex<TcpStream>>>>>,
}

impl Hub {
    /// Sends a message to every connected extension.
    pub fn broadcast(&self, message: &Value) {
        let text = match serde_json::to_string(message) {
            Ok(text) => text,
            Err(_) => return,
        };
        let clients = match self.clients.lock() {
            Ok(clients) => clients.clone(),
            Err(_) => return,
        };
        // A connection that cannot be written to any more (the browser closed
        // the tab, the socket died) is dropped from the list.
        let mut dead: Vec<Arc<Mutex<TcpStream>>> = Vec::new();
        for client in &clients {
            let broken = match client.lock() {
                Ok(mut stream) => write_frame(&mut stream, 0x1, text.as_bytes()).is_err(),
                Err(_) => true,
            };
            if broken {
                dead.push(client.clone());
            }
        }
        if !dead.is_empty() {
            if let Ok(mut clients) = self.clients.lock() {
                clients.retain(|client| !dead.iter().any(|gone| Arc::ptr_eq(client, gone)));
            }
        }
    }

    fn add(&self, stream: Arc<Mutex<TcpStream>>) {
        if let Ok(mut clients) = self.clients.lock() {
            clients.push(stream);
        }
    }

    /// Forgets a connection when it goes away, so the list does not grow with
    /// the connections that are already closed.
    fn remove(&self, stream: &Arc<Mutex<TcpStream>>) {
        if let Ok(mut clients) = self.clients.lock() {
            clients.retain(|client| !Arc::ptr_eq(client, stream));
        }
    }
}

/// How many connections may be open at the same time.
const MAX_CONNECTIONS: usize = 16;

/// The connections that are open right now.
static OPEN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Starts the WebSocket server. Returns false when the port is taken (the
/// native messaging still works then).
pub fn start(port: u16, tx: Sender<IpcRequest>) -> std::io::Result<Hub> {
    let listener = crate::ipc::bind_with_retry(port)?;
    let hub = Hub::default();
    let hub_for_thread = hub.clone();
    std::thread::Builder::new()
        .name("flowget-ws".to_string())
        .spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { continue };
                if OPEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed) >= MAX_CONNECTIONS {
                    OPEN.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
                    let _ = stream.shutdown(std::net::Shutdown::Both);
                    continue;
                }
                let tx = tx.clone();
                let hub = hub_for_thread.clone();
                std::thread::spawn(move || {
                    let _ = handle_connection(stream, tx, hub);
                    OPEN.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
                });
            }
        })?;
    Ok(hub)
}

fn handle_connection(
    mut stream: TcpStream,
    tx: Sender<IpcRequest>,
    hub: Hub,
) -> std::io::Result<()> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(120)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
    let read_half = stream.try_clone()?;
    // The handshake and the frames are read with the same buffer: a buffer
    // that is dropped would lose the bytes it read ahead.
    let mut reader = BufReader::new(read_half);

    let (key, protocol, origin) = handshake(&mut reader)?;
    // A page of the browser always sends an Origin and is not the companion:
    // only the extension may talk here. A local tool (the tests, curl) sends
    // none and is allowed; the door itself is off unless `--ws` is given.
    if !origin_allowed(origin.as_deref()) {
        let _ = stream.write_all(b"HTTP/1.1 403 Forbidden\r\n\r\n");
        let _ = stream.flush();
        return Ok(());
    }
    let mut response = String::from(
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n",
    );
    if let Some(protocol) = protocol {
        response.push_str(&format!("Sec-WebSocket-Protocol: {protocol}\r\n"));
    }
    response.push_str(&format!(
        "Sec-WebSocket-Accept: {}\r\n\r\n",
        accept_key(&key)
    ));
    stream.write_all(response.as_bytes())?;
    stream.flush()?;

    let writer = Arc::new(Mutex::new(stream));
    hub.add(writer.clone());

    loop {
        let frame = match read_frame(&mut reader) {
            Ok(Some(frame)) => frame,
            Ok(None) => break,
            Err(_) => break,
        };
        let (opcode, payload) = frame;
        if opcode == 0x8 {
            break; // close
        }
        if opcode != 0x1 && opcode != 0x2 {
            continue; // only text and binary carry commands
        }
        let Ok(text) = String::from_utf8(payload) else {
            continue;
        };
        let Ok(command) = serde_json::from_str::<Value>(&text) else {
            continue;
        };
        // The id lets the extension match the answer.
        let id = command.get("id").cloned().unwrap_or(Value::Null);
        let mut payload = command;
        if let Some(object) = payload.as_object_mut() {
            object.remove("id");
        }

        let (reply_tx, reply_rx) = channel();
        if tx
            .send(IpcRequest {
                payload,
                reply: reply_tx,
            })
            .is_err()
        {
            break;
        }
        let response = match reply_rx.recv_timeout(Duration::from_secs(15)) {
            Ok(response) => response,
            Err(_) => json!({ "status": "error", "message": "the app did not answer" }),
        };
        let answer = json!({ "id": id, "result": response });
        let Ok(text) = serde_json::to_string(&answer) else {
            continue;
        };
        if let Ok(mut stream) = writer.lock() {
            if write_frame(&mut stream, 0x1, text.as_bytes()).is_err() {
                break;
            }
        }
    }
    // The connection is over: it must not stay in the list of the hub.
    hub.remove(&writer);
    Ok(())
}

/// True when a connection may talk to the app.
///
/// The companion says where it comes from in its `Origin`; a page of the
/// browser says `https://...` and is refused. A local tool (the tests, curl)
/// sends no `Origin` at all and is allowed, because the door only opens when
/// the app is started with `--ws`.
fn origin_allowed(origin: Option<&str>) -> bool {
    match origin {
        Some(origin) => {
            origin.starts_with("chrome-extension://") || origin.starts_with("moz-extension://")
        }
        None => true,
    }
}

/// Reads the handshake and returns the key and the requested sub protocol.
///
/// The header names are not case sensitive (RFC 6455): a browser sends them
/// in lower case.
fn handshake(
    reader: &mut BufReader<TcpStream>,
) -> std::io::Result<(String, Option<String>, Option<String>)> {
    let mut key = String::new();
    let mut protocol = None;
    let mut origin = None;
    loop {
        let mut line = String::new();
        let read = reader.read_line(&mut line)?;
        if read == 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "no handshake",
            ));
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim().to_string();
        match name.trim().to_ascii_lowercase().as_str() {
            "sec-websocket-key" => key = value,
            "sec-websocket-protocol" => protocol = Some(value),
            "origin" => origin = Some(value),
            _ => {}
        }
    }
    if key.is_empty() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "no websocket key",
        ));
    }
    Ok((key, protocol, origin))
}

/// Reads one frame: the opcode and the payload.
fn read_frame(reader: &mut BufReader<TcpStream>) -> std::io::Result<Option<(u8, Vec<u8>)>> {
    let mut header = [0u8; 2];
    if reader.read_exact(&mut header).is_err() {
        return Ok(None);
    }
    let opcode = header[0] & 0x0f;
    let masked = header[1] & 0x80 != 0;
    let mut length = (header[1] & 0x7f) as u64;
    if length == 126 {
        let mut extended = [0u8; 2];
        reader.read_exact(&mut extended)?;
        length = u16::from_be_bytes(extended) as u64;
    } else if length == 127 {
        let mut extended = [0u8; 8];
        reader.read_exact(&mut extended)?;
        length = u64::from_be_bytes(extended);
    }
    if length > MAX_FRAME {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "frame too large",
        ));
    }
    let mut mask = [0u8; 4];
    if masked {
        reader.read_exact(&mut mask)?;
    }
    let mut payload = vec![0u8; length as usize];
    reader.read_exact(&mut payload)?;
    if masked {
        for (index, byte) in payload.iter_mut().enumerate() {
            *byte ^= mask[index % 4];
        }
    }
    Ok(Some((opcode, payload)))
}

/// Writes one frame (the server does not mask).
fn write_frame(stream: &mut TcpStream, opcode: u8, payload: &[u8]) -> std::io::Result<()> {
    let mut frame = Vec::with_capacity(payload.len() + 10);
    frame.push(0x80 | opcode);
    if payload.len() < 126 {
        frame.push(payload.len() as u8);
    } else if payload.len() <= u16::MAX as usize {
        frame.push(126);
        frame.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    } else {
        frame.push(127);
        frame.extend_from_slice(&(payload.len() as u64).to_be_bytes());
    }
    frame.extend_from_slice(payload);
    stream.write_all(&frame)?;
    stream.flush()
}

/// The value of `Sec-WebSocket-Accept` for a key.
pub fn accept_key(key: &str) -> String {
    let mut input = key.as_bytes().to_vec();
    input.extend_from_slice(GUID.as_bytes());
    base64(&sha1(&input))
}

/// SHA-1 (the hash the WebSocket handshake uses).
fn sha1(data: &[u8]) -> [u8; 20] {
    let mut state: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let mut message = data.to_vec();
    let bit_length = (data.len() as u64) * 8;
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&bit_length.to_be_bytes());

    for block in message.chunks(64) {
        let mut words = [0u32; 80];
        for (index, word) in words.iter_mut().enumerate().take(16) {
            *word = u32::from_be_bytes([
                block[index * 4],
                block[index * 4 + 1],
                block[index * 4 + 2],
                block[index * 4 + 3],
            ]);
        }
        for index in 16..80 {
            words[index] =
                (words[index - 3] ^ words[index - 8] ^ words[index - 14] ^ words[index - 16])
                    .rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) =
            (state[0], state[1], state[2], state[3], state[4]);
        for (index, word) in words.iter().enumerate() {
            let (f, k) = match index {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
                _ => (b ^ c ^ d, 0xCA62C1D6),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(*word);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        state[0] = state[0].wrapping_add(a);
        state[1] = state[1].wrapping_add(b);
        state[2] = state[2].wrapping_add(c);
        state[3] = state[3].wrapping_add(d);
        state[4] = state[4].wrapping_add(e);
    }

    let mut digest = [0u8; 20];
    for (index, value) in state.iter().enumerate() {
        digest[index * 4..index * 4 + 4].copy_from_slice(&value.to_be_bytes());
    }
    digest
}

/// Base64 (the encoding of the handshake answer).
fn base64(data: &[u8]) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let bits = (b0 << 16) | (b1 << 8) | b2;
        out.push(ALPHABET[((bits >> 18) & 63) as usize] as char);
        out.push(ALPHABET[((bits >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(ALPHABET[((bits >> 6) & 63) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(ALPHABET[(bits & 63) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_companion_may_talk() {
        assert!(origin_allowed(Some(
            "chrome-extension://lipnnafdccpiiccngcfnmcadeapcolah"
        )));
        assert!(origin_allowed(Some("moz-extension://flowget@flowget.app")));
        assert!(!origin_allowed(Some("https://evil.test")));
        assert!(!origin_allowed(Some("http://127.0.0.1:8080")));
        // A local tool sends no origin; the door is opt-in already.
        assert!(origin_allowed(None));
    }

    #[test]
    fn the_handshake_answer_is_the_one_of_the_standard() {
        // The example of RFC 6455.
        assert_eq!(
            accept_key("dGhlIHNhbXBsZSBub25jZQ=="),
            "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
        );
    }

    #[test]
    fn sha1_agrees_with_the_known_values() {
        assert_eq!(
            sha1(b"abc")
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>(),
            "a9993e364706816aba3e25717850c26c9cd0d89d"
        );
        assert_eq!(
            sha1(b"")
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>(),
            "da39a3ee5e6b4b0d3255bfef95601890afd80709"
        );
    }
}
