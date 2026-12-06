//! Native messaging host for the FlowGet browser extension.
//!
//! The browser starts this program for every message it sends. It speaks the
//! native messaging protocol on stdin/stdout and forwards every command to the
//! running desktop application over the local IPC channel. When the desktop
//! app is not running, a download is written to the state file and starts as
//! soon as the app is launched.
//!
//! It is also the program that owns the bridge on a machine:
//!
//!     flowget-host --install [--dir <folder>] [--no-autostart]
//!     flowget-host --uninstall
//!     flowget-host --update [--release <tag>]
//!
//! Those three are what `install.ps1`, its `-Uninstall`, and `update.ps1`
//! were: the same registry keys and the same manifests, written by the
//! program the browser already trusts, in the language the project is
//! written in.

fn main() {
    // Chrome starts the host with the calling origin as first argument and
    // (on Windows) `--parent-window=<handle>`. Both are ignored here.
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut dir: Option<std::path::PathBuf> = None;
    let mut autostart = true;
    let mut release: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--version" | "-v" => {
                println!("flowget-host {}", env!("CARGO_PKG_VERSION"));
                return;
            }
            "--install" | "--install-host" => {
                if let Err(err) = flowget::setup::install(dir.take(), autostart) {
                    fail(&err);
                }
                println!("\nnext: load extension-v2/chrome in Chrome (Developer mode)");
                println!("      or extension-v2/firefox in about:debugging");
                return;
            }
            "--uninstall" => {
                if let Err(err) = flowget::setup::uninstall() {
                    fail(&err);
                }
                return;
            }
            "--update" => {
                if let Err(err) = flowget::setup::update(release.take()) {
                    fail(&err);
                }
                return;
            }
            "--no-autostart" => autostart = false,
            "--dir" => {
                i += 1;
                dir = args.get(i).map(std::path::PathBuf::from);
            }
            "--release" => {
                i += 1;
                release = args.get(i).cloned();
            }
            _ => {}
        }
        i += 1;
    }

    if let Err(err) = flowget::native_host::run_native_host() {
        eprintln!("flowget native messaging host error: {err}");
        std::process::exit(1);
    }
}

fn fail(message: &str) -> ! {
    eprintln!("error: {message}");
    std::process::exit(1);
}
