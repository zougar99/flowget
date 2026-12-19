//! Local command channel between the browser extension and the running app.
//!
//! The browser talks to `flowget-host.exe` over stdin/stdout (the native
//! messaging protocol). That host process is short lived and has no access to
//! the window, so it forwards every command to the running desktop instance
//! over a loopback TCP socket.
//!
//! The running instance listens on a fixed port of the loopback interface
//! (like the browser integration module does on 1001), so the native messaging host
//! finds it without reading a file: the browser starts the host in a sandbox
//! where the files of the user are not visible.

use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Mutex;
use std::time::Duration;

const HOST: &str = "127.0.0.1";
const CONNECT_TIMEOUT: Duration = Duration::from_millis(700);
const IO_TIMEOUT: Duration = Duration::from_secs(10);
/// Longest command line the app accepts (a command is a small JSON object).
const MAX_COMMAND_BYTES: u64 = 64 * 1024;
/// The port the app listens on for the native messaging host (the original
/// browser integration module uses 1001; 1001 belongs to FlowGet itself when
/// it is installed). The WebSocket on 1002 went with `ws.rs`: the v2 companion
/// talks through this port, and nothing listens on the loopback interface that
/// does not have to.
pub const IPC_PORT: u16 = 1003;

/// How many host processes may talk to the app at the same time.
const MAX_CONNECTIONS: usize = 16;

static CONNECTIONS: AtomicUsize = AtomicUsize::new(0);

/// True when the local listener is running.
static LISTENING: AtomicBool = AtomicBool::new(false);

/// The last problem with the connection to the app.
static LAST_ERROR: Mutex<String> = Mutex::new(String::new());

/// A command that arrived from the browser, plus the channel used to answer it.
pub struct IpcRequest {
    pub payload: Value,
    pub reply: Sender<Value>,
}

impl IpcRequest {
    pub fn action(&self) -> &str {
        self.payload
            .get("action")
            .and_then(|v| v.as_str())
            .unwrap_or("")
    }

    pub fn str_field(&self, key: &str) -> Option<&str> {
        self.payload.get(key).and_then(|v| v.as_str())
    }

    /// A field that is true or false. A missing field is `false`.
    pub fn bool_field(&self, key: &str) -> Option<bool> {
        match self.payload.get(key) {
            Some(serde_json::Value::Bool(value)) => Some(*value),
            Some(serde_json::Value::String(text)) => match text.as_str() {
                "true" | "1" | "yes" => Some(true),
                "false" | "0" | "no" | "" => Some(false),
                _ => None,
            },
            Some(serde_json::Value::Number(number)) => number.as_i64().map(|v| v != 0),
            _ => None,
        }
    }
}

pub fn ipc_port_path() -> PathBuf {
    crate::model::app_folder().join("ipc.port")
}

/// Lock file that marks the owner of the app (the window and the state file).
pub fn instance_lock_path() -> PathBuf {
    crate::model::app_folder().join("instance.lock")
}

/// Path of the desktop application (the window), next to the host binary.
pub fn gui_exe_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?.to_path_buf();
    let candidate = dir.join("flowget.exe");
    if candidate.is_file() {
        Some(candidate)
    } else {
        None
    }
}

/// Starts the local listener. Returns the bound port.
///
/// The port is published separately (see [`publish_port`]), so the caller can
/// claim the instance lock first: the lock decides who owns the app, the port
/// only tells the others where to find it.
pub fn start_server(tx: Sender<IpcRequest>) -> std::io::Result<u16> {
    // Only one listener may run: a second one would take the port from the
    // first.
    if LISTENING.swap(true, Ordering::SeqCst) {
        return Ok(IPC_PORT);
    }
    match spawn_listener(tx) {
        Ok(port) => Ok(port),
        Err(err) => {
            LISTENING.store(false, Ordering::SeqCst);
            Err(err)
        }
    }
}

/// True when something is listening on the port.
///
/// Only the connection is tried: the port may be busy while the app answers
/// slowly, and a second listener must not be opened then.
pub fn port_is_open(port: u16) -> bool {
    let address =
        std::net::SocketAddr::new(std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST), port);
    match TcpStream::connect_timeout(&address, CONNECT_TIMEOUT) {
        Ok(stream) => {
            drop(stream);
            true
        }
        Err(_) => false,
    }
}

/// Publishes the port so the native messaging host can find the app.
pub fn publish_port(port: u16) {
    let path = ipc_port_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    // Port and pid, written atomically so a reader never sees half of it.
    let tmp = path.with_extension(format!("port.tmp{}", std::process::id()));
    let _ = std::fs::write(&tmp, format!("{port} {}", std::process::id()));
    if std::fs::rename(&tmp, &path).is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
}

/// Claims the single instance lock. Returns false when another live instance
/// already owns the app.
///
/// The lock file holds the pid and the port of its owner. A lock whose owner
/// cannot be reached is left over from a crash and is taken over.
///
/// The lock must be claimed **before** the ports are opened: on Windows a
/// second socket may take a port that is already in use (when `SO_REUSEADDR`
/// is set), so a second copy of the app would steal the port of the running
/// one and the browser would no longer find it.
pub fn claim_instance_lock() -> bool {
    let path = instance_lock_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if create_lock(&path) {
        return true;
    }
    // Somebody holds the lock. Is it still alive?
    if let Ok(text) = std::fs::read_to_string(&path) {
        let mut parts = text.split_whitespace();
        let pid = parts.next().unwrap_or("").parse::<u32>().unwrap_or(0);
        let port = parts.next().unwrap_or("").parse::<u16>().unwrap_or(0);
        if pid != 0 && pid != std::process::id() && owner_is_alive(pid, port) {
            return false;
        }
    }
    // A lock left over by a crash must not block the app.
    let _ = std::fs::remove_file(&path);
    create_lock(&path)
}

/// The native application's lock follows its state into the writable user
/// profile (or the portable data directory), not the installed program folder.
pub fn native_instance_lock_path() -> PathBuf {
    crate::model::state_path().with_file_name("instance.lock")
}

fn lock_pid(path: &std::path::Path) -> u32 {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| text.split_whitespace().next()?.parse::<u32>().ok())
        .unwrap_or(0)
}

fn native_lock_owner_alive(pid: u32) -> bool {
    #[cfg(target_os = "linux")]
    {
        pid != 0 && std::path::Path::new(&format!("/proc/{pid}")).exists()
    }
    #[cfg(target_os = "windows")]
    {
        pid != 0 && native_owner_is_alive(pid)
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        pid != 0 && process_is_alive(pid)
    }
}

/// Claim the native UI lock without probing the legacy localhost bridge.
/// Permission and filesystem errors are reported rather than misidentified as
/// a running instance. Respect a live owner of the older install-folder lock.
pub fn claim_native_instance_lock() -> std::io::Result<bool> {
    let path = native_instance_lock_path();
    let legacy = instance_lock_path();
    if legacy != path && native_lock_owner_alive(lock_pid(&legacy)) {
        return Ok(false);
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let create = || -> std::io::Result<()> {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)?;
        write!(file, "{} {}", std::process::id(), IPC_PORT)
    };
    match create() {
        Ok(()) => return Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error),
    }
    if native_lock_owner_alive(lock_pid(&path)) {
        return Ok(false);
    }
    std::fs::remove_file(&path)?;
    match create() {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
        Err(error) => Err(error),
    }
}

/// Release only the lock belonging to this native process.
pub fn release_native_instance_lock() {
    let path = native_instance_lock_path();
    if lock_pid(&path) == std::process::id() {
        let _ = std::fs::remove_file(path);
    }
}

/// A PID from an old lock can be reused by an unrelated process after a crash.
/// When Windows permits it, check the executable name before respecting it.
#[cfg(target_os = "windows")]
fn native_owner_is_alive(pid: u32) -> bool {
    use std::ffi::c_void;
    #[link(name = "kernel32")]
    extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
        fn QueryFullProcessImageNameW(
            process: *mut c_void,
            flags: u32,
            name: *mut u16,
            size: *mut u32,
        ) -> i32;
        fn CloseHandle(handle: *mut c_void) -> i32;
    }
    if !process_is_alive(pid) {
        return false;
    }
    unsafe {
        let handle = OpenProcess(0x1000, 0, pid);
        if handle.is_null() {
            return true; // Do not steal a lock from an inaccessible process.
        }
        let mut name = vec![0u16; 32768];
        let mut size = name.len() as u32;
        let ok = QueryFullProcessImageNameW(handle, 0, name.as_mut_ptr(), &mut size);
        CloseHandle(handle);
        if ok == 0 {
            return true;
        }
        let path = String::from_utf16_lossy(&name[..size as usize]);
        let owner = std::path::Path::new(&path).file_name();
        let ours = std::env::current_exe().ok();
        match (owner, ours.as_deref().and_then(std::path::Path::file_name)) {
            (Some(owner), Some(ours)) => owner
                .to_string_lossy()
                .eq_ignore_ascii_case(&ours.to_string_lossy()),
            _ => true,
        }
    }
}

/// Restore the existing native window without opening a network listener.
/// Restrict the search to the lock owner and the desktop's exact window title.
#[cfg(target_os = "windows")]
pub fn restore_native_instance_window() -> bool {
    use std::ffi::c_void;
    type Window = *mut c_void;
    #[link(name = "user32")]
    extern "system" {
        fn EnumWindows(
            callback: unsafe extern "system" fn(Window, isize) -> i32,
            data: isize,
        ) -> i32;
        fn GetWindowThreadProcessId(window: Window, pid: *mut u32) -> u32;
        fn GetWindowTextW(window: Window, text: *mut u16, max: i32) -> i32;
        fn ShowWindowAsync(window: Window, command: i32) -> i32;
        fn SetForegroundWindow(window: Window) -> i32;
    }
    struct Search {
        pid: u32,
        found: bool,
    }
    unsafe extern "system" fn visit(window: Window, data: isize) -> i32 {
        let search = &mut *(data as *mut Search);
        let mut pid = 0;
        GetWindowThreadProcessId(window, &mut pid);
        if pid != search.pid {
            return 1;
        }
        let mut title = [0u16; 128];
        let len = GetWindowTextW(window, title.as_mut_ptr(), title.len() as i32);
        if len <= 0
            || String::from_utf16_lossy(&title[..len as usize]) != "FlowGet - Download Manager"
        {
            return 1;
        }
        // SW_RESTORE shows a hidden or minimized window without blocking on
        // its UI thread; Windows may still decline the foreground request.
        ShowWindowAsync(window, 9);
        SetForegroundWindow(window);
        search.found = true;
        0
    }
    let native_pid = lock_pid(&native_instance_lock_path());
    let legacy_pid = lock_pid(&instance_lock_path());
    let pid = if native_pid != 0 && native_owner_is_alive(native_pid) {
        native_pid
    } else {
        legacy_pid
    };
    if pid == 0 || !native_owner_is_alive(pid) {
        return false;
    }
    let mut search = Search { pid, found: false };
    unsafe {
        EnumWindows(visit, &mut search as *mut Search as isize);
    }
    search.found
}

#[cfg(not(target_os = "windows"))]
pub fn restore_native_instance_window() -> bool {
    false
}

/// True when the process that owns the lock is still running.
///
/// The pid is checked first (it is the cheapest and the most certain sign);
/// the port is only asked when the pid was reused by another program.
fn owner_is_alive(pid: u32, port: u16) -> bool {
    if !process_is_alive(pid) {
        return false;
    }
    // The owner answers on its port, or the port file still names it.
    if port_answers(port) {
        return true;
    }
    published_pid() == pid
}

/// True when the program with this id is still running.
pub fn process_is_alive(pid: u32) -> bool {
    #[cfg(target_os = "windows")]
    {
        use std::ffi::c_void;
        extern "system" {
            fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
            fn WaitForSingleObject(handle: *mut c_void, milliseconds: u32) -> u32;
            fn CloseHandle(handle: *mut c_void) -> i32;
            fn GetLastError() -> u32;
        }
        const SYNCHRONIZE: u32 = 0x0010_0000;
        const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
        const WAIT_TIMEOUT: u32 = 0x102;
        const ERROR_ACCESS_DENIED: u32 = 5;
        unsafe {
            let handle = OpenProcess(SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if handle.is_null() {
                // The process does not exist — or we may not look at it, which
                // means it is there.
                return GetLastError() == ERROR_ACCESS_DENIED;
            }
            let result = WaitForSingleObject(handle, 0);
            CloseHandle(handle);
            // The handle is only signalled when the process ended.
            result == WAIT_TIMEOUT
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = pid;
        false
    }
}

/// True when the app answers on the port.
pub fn port_answers(port: u16) -> bool {
    matches!(
        send_to_port(port, &json!({ "action": "ping" })),
        Ok(Some(answer)) if answer.get("action").and_then(|v| v.as_str()) == Some("pong")
    )
}

/// The pid that published the port, if any.
pub fn published_pid() -> u32 {
    let text = std::fs::read_to_string(ipc_port_path()).unwrap_or_default();
    text.split_whitespace()
        .nth(1)
        .and_then(|p| p.parse().ok())
        .unwrap_or(0)
}

/// Writes the lock file. Only one process can create it.
fn create_lock(path: &std::path::Path) -> bool {
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
    {
        Ok(mut file) => {
            let _ = write!(file, "{} {}", std::process::id(), IPC_PORT);
            true
        }
        Err(_) => false,
    }
}

/// Releases the lock, but only when it still belongs to this process.
pub fn release_instance_lock() {
    let path = instance_lock_path();
    if let Ok(text) = std::fs::read_to_string(&path) {
        if text.split_whitespace().next() == Some(std::process::id().to_string().as_str()) {
            let _ = std::fs::remove_file(&path);
        }
    }
}

pub fn remove_port_file() {
    let path = ipc_port_path();
    if let Ok(text) = std::fs::read_to_string(&path) {
        let owner = text.split_whitespace().nth(1).unwrap_or("");
        if owner.is_empty() || owner == std::process::id().to_string() {
            let _ = std::fs::remove_file(&path);
        }
    }
}

/// Binds a listener on the loopback interface.
///
/// No socket option is set on purpose. `SO_REUSEADDR` would let a second copy
/// of the app take the port of the running one (on Windows the new socket
/// simply wins), and the browser would then no longer find the app. Without it
/// the port belongs to the one that opened it — and it can still be opened
/// again right away when the app is closed (the sockets that are still in
/// TIME_WAIT do not block it).
pub fn bind_listener(port: u16) -> std::io::Result<std::net::TcpListener> {
    std::net::TcpListener::bind((HOST, port))
}

/// Binds the listener of the app. It tries a few times, because the port can
/// still be busy for a moment after the app was closed.
pub fn bind_with_retry(port: u16) -> std::io::Result<std::net::TcpListener> {
    let mut last = std::io::Error::other("the port could not be opened");
    for attempt in 0..4 {
        match bind_listener(port) {
            Ok(listener) => return Ok(listener),
            Err(err) => {
                last = err;
                std::thread::sleep(Duration::from_millis(150 * (attempt + 1)));
            }
        }
    }
    Err(last)
}

/// Binds the listener and starts accepting connections, without touching the
/// published port file.
fn spawn_listener(tx: Sender<IpcRequest>) -> std::io::Result<u16> {
    spawn_listener_on(IPC_PORT, tx)
}

/// The same, on a port of its own (the tests use it).
fn spawn_listener_on(port: u16, tx: Sender<IpcRequest>) -> std::io::Result<u16> {
    let listener = bind_with_retry(port)?;
    let port = listener.local_addr()?.port();
    std::thread::Builder::new()
        .name("flowget-ipc".to_string())
        .spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { continue };
                if CONNECTIONS.fetch_add(1, Ordering::Relaxed) >= MAX_CONNECTIONS {
                    CONNECTIONS.fetch_sub(1, Ordering::Relaxed);
                    let _ = stream.shutdown(std::net::Shutdown::Both);
                    continue;
                }
                let tx = tx.clone();
                std::thread::spawn(move || {
                    handle_connection(stream, tx);
                    CONNECTIONS.fetch_sub(1, Ordering::Relaxed);
                });
            }
            // The listener is gone: another one may be opened.
            LISTENING.store(false, Ordering::SeqCst);
        })?;
    Ok(port)
}

/// Reads the port published by the running instance, if any.
pub fn published_port() -> Option<u16> {
    let text = std::fs::read_to_string(ipc_port_path()).ok()?;
    text.split_whitespace().next()?.parse::<u16>().ok()
}

fn handle_connection(mut stream: TcpStream, tx: Sender<IpcRequest>) {
    let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(IO_TIMEOUT));
    let Ok(reader) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(reader);
    let mut line = String::new();
    // Read one line, but never more than the limit.
    let read = reader
        .by_ref()
        .take(MAX_COMMAND_BYTES)
        .read_line(&mut line)
        .unwrap_or(0);
    if read == 0 || line.trim().is_empty() {
        let _ = writeln!(
            stream,
            "{}",
            json!({ "status": "error", "message": "empty command" })
        );
        let _ = stream.flush();
        return;
    }
    if read as u64 > MAX_COMMAND_BYTES {
        let _ = writeln!(
            stream,
            "{}",
            json!({ "status": "error", "message": "command too long" })
        );
        let _ = stream.flush();
        return;
    }
    let Ok(payload) = serde_json::from_str::<Value>(line.trim()) else {
        let _ = writeln!(
            stream,
            "{}",
            json!({ "status": "error", "message": "bad json" })
        );
        let _ = stream.flush();
        return;
    };

    let (reply_tx, reply_rx) = std::sync::mpsc::channel();
    if tx
        .send(IpcRequest {
            payload,
            reply: reply_tx,
        })
        .is_err()
    {
        let _ = writeln!(
            stream,
            "{}",
            json!({ "status": "error", "message": "app is closing" })
        );
        let _ = stream.flush();
        return;
    }

    // The app answers on its own thread (the UI loop), so wait for that answer.
    let response = reply_rx
        .recv_timeout(IO_TIMEOUT)
        .unwrap_or_else(|_| json!({ "status": "error", "message": "app did not answer" }));
    let _ = writeln!(stream, "{}", response);
    let _ = stream.flush();
}

/// Sends a command to the running instance. `Ok(None)` means nothing is running.
pub fn send_to_app(command: &Value) -> std::io::Result<Option<Value>> {
    // The app listens on a fixed port, like the browser integration module: nothing
    // has to be found on the disk (the browser starts the host in a sandbox
    // where the files of the user are not visible).
    // The app may still be starting up, so the connection is tried again.
    for attempt in 0..3 {
        match send_to_port(IPC_PORT, command) {
            Ok(Some(answer)) => return Ok(Some(answer)),
            Ok(None) if attempt < 2 => {
                std::thread::sleep(Duration::from_millis(250));
            }
            other => return other,
        }
    }
    Ok(None)
}

/// Waits for the app to answer. It may still be starting up, and a browser
/// that asks too early would think the app is closed.
pub fn wait_for_app(timeout: Duration) -> bool {
    let start = std::time::Instant::now();
    while start.elapsed() < timeout {
        if port_answers(IPC_PORT) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    false
}

/// The last problem of the connection to the app (for the log).
pub fn last_error() -> String {
    LAST_ERROR.lock().map(|e| e.clone()).unwrap_or_default()
}

/// Sends a command to a FlowGet instance listening on `port`.
pub fn send_to_port(port: u16, command: &Value) -> std::io::Result<Option<Value>> {
    let address = format!("{HOST}:{port}");
    let mut stream = match TcpStream::connect_timeout(
        &address.parse().map_err(|_| {
            std::io::Error::new(std::io::ErrorKind::InvalidInput, "bad ipc address")
        })?,
        CONNECT_TIMEOUT,
    ) {
        Ok(stream) => stream,
        Err(e) => {
            let message = format!("{e}");
            if let Ok(mut slot) = LAST_ERROR.lock() {
                *slot = message.clone();
            }
            // Nobody is listening: the app is closed.
            if e.kind() == std::io::ErrorKind::ConnectionRefused {
                return Ok(None);
            }
            if e.kind() == std::io::ErrorKind::TimedOut {
                return Ok(None);
            }
            return Err(e);
        }
    };
    let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(IO_TIMEOUT));
    let payload = serde_json::to_string(command)?;
    stream.write_all(payload.as_bytes())?;
    stream.write_all(b"\n")?;
    stream.flush()?;

    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let answer = serde_json::from_str::<Value>(line.trim()).unwrap_or(Value::Null);
    Ok(Some(answer))
}

/// True when another FlowGet instance is already running.
pub fn instance_running() -> bool {
    match send_to_app(&json!({ "action": "ping" })) {
        Ok(Some(answer)) => answer.get("action").and_then(|v| v.as_str()) == Some("pong"),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_port_can_be_opened_again_right_away() {
        // The app is closed and opened again in a moment: the port must be
        // free at once. (A port of its own, so the tests do not fight.)
        let first = bind_listener(19877).expect("the port must be free");
        drop(first);
        let second = bind_listener(19877).expect("the port must be free again");
        drop(second);
    }

    #[test]
    fn no_other_program_can_take_the_port() {
        // While the app listens, nobody else may use the port: on Windows a
        // second socket would simply take it from the first one.
        let _listener = bind_listener(19878).expect("the port must be free");
        assert!(
            bind_listener(19878).is_err(),
            "another program must not be able to take the port of the app"
        );
    }

    #[test]
    fn the_process_of_this_program_is_alive() {
        assert!(process_is_alive(std::process::id()));
    }

    #[test]
    fn a_program_that_does_not_exist_is_not_alive() {
        // A pid that is very unlikely to be in use.
        assert!(!process_is_alive(0x7fff_fffe));
    }

    #[test]
    fn the_commands_reach_the_app_and_come_back() {
        let (tx, rx) = std::sync::mpsc::channel();
        // A port of its own, so the running app cannot answer instead.
        let port = spawn_listener_on(19876, tx).expect("the listener must start");
        let worker = std::thread::spawn(move || {
            let request = rx.recv().expect("a command must arrive");
            let action = request.action().to_string();
            let _ = request
                .reply
                .send(json!({ "status": "ok", "action": action }));
        });

        let answer = send_to_port(port, &json!({ "action": "ping" }))
            .expect("the connection must succeed")
            .expect("the app must answer");
        assert_eq!(answer["status"], "ok");
        assert_eq!(answer["action"], "ping");
        worker.join().unwrap();
    }
}
