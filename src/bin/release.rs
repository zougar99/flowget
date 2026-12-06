//! Builds the two files a release publishes: the portable zip and the setup
//! program.
//!
//!     cargo run --release --bin release -- --package        # the zip
//!     cargo run --release --bin release -- --setup          # FlowGet-Setup.exe
//!     cargo run --release --bin release -- --all
//!     cargo run --release --bin release -- --version 0.7.3  # the number, for both
//!
//! It is the PowerShell that used to do this (`package.ps1`,
//! `build-setup.ps1`) written in the language the project is written in: one
//! allocator, one error path, and a failure that says `error:` instead of a
//! red line in a stream the caller has to parse.
//!
//! What it does, in order:
//!
//! 1. `make-icons` and `make-extension` (the drawings and the two browser
//!    folders), because a package with a stale copy of either is a package
//!    that lies about what it is.
//! 2. the release build of `flowget` and `flowget-host`.
//! 3. the portable folder: the two exes, `extension/`, a `README.txt` and a
//!    `version.txt`, then one zip of it.
//! 4. the setup program: the same folder as `installer/payload.zip`, then the
//!    installer crate's release build, copied to `FlowGet-Setup.exe`.
//!
//! A build made on Windows is the only build that can produce the exes; the
//! tool refuses nothing on another system for the parts that are only files,
//! but says which step cannot work there rather than writing a zip with
//! nothing in it.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let want_package = args.iter().any(|a| a == "--package" || a == "-p");
    let want_setup = args.iter().any(|a| a == "--setup" || a == "-s");
    let all = args.iter().any(|a| a == "--all" || a == "-a") || (!want_package && !want_setup);
    let version = args
        .iter()
        .position(|a| a == "--version" || a == "-v")
        .and_then(|i| args.get(i + 1).cloned())
        .unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string());

    let root = Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf();
    match run(&root, &version, all || want_package, all || want_setup) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run(root: &Path, version: &str, package: bool, setup: bool) -> Result<(), String> {
    println!("=== FlowGet {version} ===");

    // 1. The drawings and the browser folders, from the sources.
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
    for tool in ["make-icons", "make-extension"] {
        run_command(
            Command::new(&cargo)
                .current_dir(root)
                .args(["run", "--release", "--bin", tool]),
            tool,
        )?;
    }

    // 2. The app and the native host.
    run_command(
        Command::new(&cargo)
            .current_dir(root)
            .args(["build", "--release", "--bins"]),
        "cargo build --release",
    )?;

    let release = root.join("target").join("release");
    let package_root = root.join("target").join("package");
    let package_dir = package_root.join(format!("flowget-portable-{version}"));
    let zip_path = package_root.join(format!("flowget-portable-{version}.zip"));

    if package || setup {
        if package_dir.exists() {
            fs::remove_dir_all(&package_dir)
                .map_err(|e| format!("{}: {e}", package_dir.display()))?;
        }
        fs::create_dir_all(&package_dir).map_err(|e| format!("{}: {e}", package_dir.display()))?;

        // 3a. The two exes.
        for exe in ["flowget.exe", "flowget-host.exe"] {
            let source = release.join(exe);
            if !source.is_file() {
                return Err(format!(
                    "{} is not there: the release build did not produce it (this tool builds the exes on Windows)",
                    source.display()
                ));
            }
            let destination = package_dir.join(exe);
            fs::copy(&source, &destination)
                .map_err(|e| format!("{}: {e}", destination.display()))?;
            println!("  {}", exe);
        }

        // 3b. The browser companion, built from shared/ above.
        let extension = root.join("extension-v2");
        let extension_out = package_dir.join("extension");
        fs::create_dir_all(&extension_out)
            .map_err(|e| format!("{}: {e}", extension_out.display()))?;
        for browser in ["chrome", "firefox"] {
            copy_dir(&extension.join(browser), &extension_out.join(browser))?;
            println!("  extension/{browser}");
        }
        let readme = extension.join("README.md");
        if readme.is_file() {
            fs::copy(&readme, extension_out.join("README.md")).ok();
        }

        // 3c. The mark, so a shortcut has an icon to point at.
        let icon = root.join("assets").join("flowget.ico");
        if icon.is_file() {
            fs::copy(&icon, package_dir.join("flowget.ico")).ok();
        }

        // 3d. The version, read by the app and by the installer.
        fs::write(package_dir.join("version.txt"), version)
            .map_err(|e| format!("version.txt: {e}"))?;

        // 3e. The note that goes with a portable copy.
        fs::write(package_dir.join("README.txt"), note(version))
            .map_err(|e| format!("README.txt: {e}"))?;

        if package {
            make_zip(&package_dir, &zip_path)?;
            println!("Package ready: {}", zip_path.display());
        }
    }

    if setup {
        // 4. The setup program: the same folder, embedded, then the wizard.
        build_setup(root, &package_dir, version)?;
    }
    Ok(())
}

/// The usage note of a portable copy. One text, one place: it is the file a
/// user opens when the app starts from a key and nothing else is around.
fn note(version: &str) -> String {
    format!(
        "FlowGet portable {version}
=========================

Run:   flowget.exe --portable
       (all runtime data - state, settings, inbox, logs - stays in this folder)

Browser bridge:
  * load extension\\chrome as an unpacked extension in Chrome / Edge
    (Developer mode -> Load unpacked). The id is pinned and never changes.
  * in Firefox use about:debugging -> Load Temporary Add-on ->
    extension\\firefox\\manifest.json.

  The browser companion talks to the app through the native messaging host
  (flowget-host.exe), so no local port is opened. The setup program registers
  the host for a normal install; a portable copy does the same with
  `flowget-host --install` from this folder.

Local control (app must be running):
  flowget.exe status | list | add <url> [--name N] [--folder D] [--mirror URL]
  flowget.exe token              (the value of X-FlowGet-Token)
  GET  http://127.0.0.1:1004/status | /list   (needs X-FlowGet-Token)
  GET  http://127.0.0.1:1004/help
  POST http://127.0.0.1:1004/add   (JSON or url=...&name=...; needs the token)

  Use --api-port <port> if 1004 is taken (e.g. on a shared VPS).

Ports (loopback only): 1003 native IPC, 1004 HTTP API (token).
"
    )
}

fn build_setup(root: &Path, package_dir: &Path, version: &str) -> Result<(), String> {
    let installer = root.join("installer");
    let payload = installer.join("payload");
    let zip = installer.join("payload.zip");
    if payload.exists() {
        fs::remove_dir_all(&payload).map_err(|e| format!("{}: {e}", payload.display()))?;
    }
    copy_dir(package_dir, &payload)?;
    let icon = root.join("assets").join("flowget.ico");
    if icon.is_file() {
        fs::copy(&icon, installer.join("icon.ico")).ok();
    }
    make_zip(&payload, &zip)?;
    println!(
        "Embedded payload: {} bytes",
        fs::metadata(&zip).map_err(|e| e.to_string())?.len()
    );

    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
    run_command(
        Command::new(&cargo)
            .current_dir(&installer)
            .args(["build", "--release"]),
        "cargo build (installer)",
    )?;
    let setup = installer
        .join("target")
        .join("release")
        .join("flowget-setup.exe");
    let out = root.join("FlowGet-Setup.exe");
    if !setup.is_file() {
        return Err(format!(
            "{} was not built (the wizard is a Windows program)",
            setup.display()
        ));
    }
    fs::copy(&setup, &out).map_err(|e| format!("{}: {e}", out.display()))?;
    println!(
        "Setup ready: {} ({} bytes, version {version})",
        out.display(),
        fs::metadata(&out).map(|m| m.len()).unwrap_or(0)
    );
    Ok(())
}

/// One zip of a folder's contents (no wrapper folder: the installer extracts
/// the files into the chosen directory).
fn make_zip(folder: &Path, zip_path: &Path) -> Result<(), String> {
    if zip_path.exists() {
        fs::remove_file(zip_path).map_err(|e| format!("{}: {e}", zip_path.display()))?;
    }
    let file = fs::File::create(zip_path).map_err(|e| format!("{}: {e}", zip_path.display()))?;
    let mut writer = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    add_to_zip(&mut writer, folder, folder, options)?;
    writer.finish().map_err(|e| format!("zip: {e}"))?;
    Ok(())
}

fn add_to_zip(
    writer: &mut zip::ZipWriter<fs::File>,
    base: &Path,
    folder: &Path,
    options: zip::write::SimpleFileOptions,
) -> Result<(), String> {
    let mut entries: Vec<PathBuf> = fs::read_dir(folder)
        .map_err(|e| format!("{}: {e}", folder.display()))?
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            add_to_zip(writer, base, &path, options)?;
        } else {
            let name = path
                .strip_prefix(base)
                .map_err(|e| e.to_string())?
                .to_string_lossy()
                .replace('\\', "/");
            writer
                .start_file(name, options)
                .map_err(|e| format!("zip entry: {e}"))?;
            let bytes = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            std::io::Write::write_all(writer, &bytes).map_err(|e| format!("zip write: {e}"))?;
        }
    }
    Ok(())
}

fn copy_dir(from: &Path, to: &Path) -> Result<(), String> {
    fs::create_dir_all(to).map_err(|e| format!("{}: {e}", to.display()))?;
    let entries = fs::read_dir(from).map_err(|e| format!("{}: {e}", from.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        let destination = to.join(entry.file_name());
        if path.is_dir() {
            copy_dir(&path, &destination)?;
        } else {
            fs::copy(&path, &destination).map_err(|e| format!("{}: {e}", destination.display()))?;
        }
    }
    Ok(())
}

fn run_command(command: &mut Command, what: &str) -> Result<(), String> {
    let status = command
        .status()
        .map_err(|e| format!("{what}: could not start: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{what} failed ({status})"))
    }
}
