//! Native messaging host for the FlowGet browser extension.
//!
//! The browser starts this program for every message it sends. It speaks the
//! native messaging protocol on stdin/stdout and forwards every command to the
//! running desktop application over the local IPC channel. When the desktop
//! app is not running, a download is written to the state file and starts as
//! soon as the app is launched.

fn main() {
    // Chrome starts the host with the calling origin as first argument and
    // (on Windows) `--parent-window=<handle>`. Both are ignored here.
    let args: Vec<String> = std::env::args().skip(1).collect();
    for arg in &args {
        if arg == "--version" || arg == "-v" {
            println!("flowget-host {}", env!("CARGO_PKG_VERSION"));
            return;
        }
    }

    if let Err(err) = flowget::native_host::run_native_host() {
        eprintln!("flowget native messaging host error: {err}");
        std::process::exit(1);
    }
}
