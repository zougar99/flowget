//! What a machine needs for the browser bridge to answer, written by the
//! program itself.
//!
//! `install.ps1` did this: copy nothing (it built first), write the two
//! native-messaging manifests next to the host, register the host for Chrome,
//! Edge and Firefox, put the app in `Run`, create the shortcuts, keep a
//! `version.txt`. `uninstall.ps1` was the same list backwards. The setup
//! program (`installer/`) did it too, from inside its own wizard, with its own
//! copy of the extension id and the host name - two copies of one protocol.
//!
//! This module is that protocol once, in the program the browser talks to.
//! The three commands, as `flowget-host` reads them:
//!
//! ```text
//! flowget-host --install [--dir <folder>] [--no-autostart]
//! flowget-host --uninstall
//! flowget-host --update [--release <tag>]
//! ```
//!
//! The PowerShell that preceded it is gone. Everything here is the same
//! registry keys and the same JSON, so an install made by the old script and
//! an uninstall made by this one agree.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The name of the host, in the manifests and in the registry.
pub const HOST_NAME: &str = "com.flowget.host";
/// The pinned id of the Chrome extension (the `key` in its manifest).
pub const EXTENSION_ID: &str = "lipnnafdccpiiccngcfnmcadeapcolah";
/// The id of the Firefox add-on (`browser_specific_settings.gecko.id`).
pub const FIREFOX_ADDON: &str = "flowget@flowget.app";
/// Where a normal install lives, when the folder is not given.
fn default_dir() -> PathBuf {
    std::env::var("LOCALAPPDATA")
        .map(PathBuf::from)
        .map(|p| p.join("FlowGet"))
        .unwrap_or_else(|_| PathBuf::from("FlowGet"))
}

/// The folder this program is in: the install folder of a copy that is
/// already installed, and where a portable copy lives.
fn own_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
        .unwrap_or_else(default_dir)
}

fn chrome_key() -> String {
    format!("HKCU\\Software\\Google\\Chrome\\NativeMessagingHosts\\{HOST_NAME}")
}
fn edge_key() -> String {
    format!("HKCU\\Software\\Microsoft\\Edge\\NativeMessagingHosts\\{HOST_NAME}")
}
fn firefox_key() -> String {
    format!("HKCU\\Software\\Mozilla\\NativeMessagingHosts\\{HOST_NAME}")
}
const RUN_KEY: &str = "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const ARP_KEY: &str = "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\FlowGet";

/// The two manifests, as text. One function, so the installer and this agree.
pub fn chrome_manifest(host: &Path) -> String {
    format!(
        "{{\n  \"name\": \"{HOST_NAME}\",\n  \"description\": \"FlowGet browser bridge\",\n  \"path\": \"{path}\",\n  \"type\": \"stdio\",\n  \"allowed_origins\": [\"chrome-extension://{EXTENSION_ID}/\"]\n}}",
        path = escape_json(&host.to_string_lossy())
    )
}

pub fn firefox_manifest(host: &Path) -> String {
    format!(
        "{{\n  \"name\": \"{HOST_NAME}\",\n  \"description\": \"FlowGet browser bridge\",\n  \"path\": \"{path}\",\n  \"type\": \"stdio\",\n  \"allowed_extensions\": [\"{FIREFOX_ADDON}\"]\n}}",
        path = escape_json(&host.to_string_lossy())
    )
}

fn escape_json(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}

/// `flowget-host --install [--dir D] [--no-autostart]`
pub fn install(folder: Option<PathBuf>, autostart: bool) -> Result<(), String> {
    let dir = folder.unwrap_or_else(default_dir);
    fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let host = own_dir().join("flowget-host.exe");
    if !host.is_file() {
        return Err(format!(
            "{} is not there: run this from the folder of the program",
            host.display()
        ));
    }

    // The manifests next to the host, then the browsers are told where they are.
    let chrome_manifest = dir.join("flowget-host-manifest.json");
    let firefox_manifest = dir.join("flowget-host-manifest-firefox.json");
    fs::write(&chrome_manifest, chrome_manifest_text(&host))
        .map_err(|e| format!("{}: {e}", chrome_manifest.display()))?;
    fs::write(&firefox_manifest, firefox_manifest_text(&host))
        .map_err(|e| format!("{}: {e}", firefox_manifest.display()))?;
    println!("manifests: {}", chrome_manifest.display());
    println!("manifests: {}", firefox_manifest.display());

    reg_add(&chrome_key(), &chrome_manifest.to_string_lossy())?;
    reg_add(&edge_key(), &chrome_manifest.to_string_lossy())?;
    reg_add(&firefox_key(), &firefox_manifest.to_string_lossy())?;
    println!("registered: Chrome, Edge, Firefox");

    // Firefox also reads a copy from its own folder.
    if let Ok(appdata) = std::env::var("APPDATA") {
        let folder = Path::new(&appdata).join("Mozilla\\NativeMessagingHosts");
        fs::create_dir_all(&folder).ok();
        let copy = folder.join(format!("{HOST_NAME}.json"));
        fs::copy(&firefox_manifest, &copy).ok();
        println!("registered: {}", copy.display());
    }

    // Start with Windows, in the tray.
    if autostart {
        let exe = dir.join("flowget.exe");
        reg_set(
            RUN_KEY,
            "FlowGet",
            &format!("\"{}\" --minimized", exe.display()),
        )?;
        println!("start with Windows: on");
    } else {
        reg_delete_value(RUN_KEY, "FlowGet");
    }

    // The version, read by the app and by the installer.
    let version = env!("CARGO_PKG_VERSION");
    fs::write(dir.join("version.txt"), version).map_err(|e| format!("version.txt: {e}"))?;
    println!("version: {version}");

    // Shortcuts (best effort: a machine can refuse a link and install anyway).
    let exe = dir.join("flowget.exe").to_string_lossy().to_string();
    if let Ok(appdata) = std::env::var("APPDATA") {
        let link =
            Path::new(&appdata).join("Microsoft\\Windows\\Start Menu\\Programs\\FlowGet.lnk");
        make_shortcut(&link, &exe, &dir);
    }
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let link = Path::new(&profile).join("Desktop\\FlowGet.lnk");
        make_shortcut(&link, &exe, &dir);
    }
    Ok(())
}

/// `flowget-host --uninstall`
pub fn uninstall() -> Result<(), String> {
    for key in [chrome_key(), edge_key(), firefox_key()] {
        reg_delete(&key);
    }
    if let Ok(appdata) = std::env::var("APPDATA") {
        let copy = Path::new(&appdata)
            .join("Mozilla\\NativeMessagingHosts")
            .join(format!("{HOST_NAME}.json"));
        let _ = fs::remove_file(copy);
        let _ = fs::remove_file(
            Path::new(&appdata).join("Microsoft\\Windows\\Start Menu\\Programs\\FlowGet.lnk"),
        );
    }
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let _ = fs::remove_file(Path::new(&profile).join("Desktop\\FlowGet.lnk"));
    }
    reg_delete_value(RUN_KEY, "FlowGet");
    reg_delete(ARP_KEY);
    println!("unregistered the browser bridge and the shortcuts");
    println!("the download list and the settings were kept (they live in %APPDATA%\\FlowGet)");
    Ok(())
}

fn chrome_manifest_text(host: &Path) -> String {
    chrome_manifest(host)
}

fn firefox_manifest_text(host: &Path) -> String {
    firefox_manifest(host)
}

/// What the release page serves, and how to read it without `gh`.
pub struct Update {
    pub version: String,
    pub zip_url: String,
}

/// `flowget-host --update [--release <tag>]`
///
/// The GitHub release is read with the API (a token is used when the app has
/// one, because the repository is private today), the portable zip is
/// downloaded, and the two exes and the extension go over this copy. The list
/// and the settings are not touched: they live in `%APPDATA%\FlowGet`.
pub fn update(tag: Option<String>) -> Result<(), String> {
    let token = crate::update::resolve_token("");
    let (download, version) = fetch(&token, tag.as_deref())?;
    println!("downloading {}", version);
    let bytes = download_bytes(&download)?;
    let dir = own_dir();
    let current = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes))
        .map_err(|e| format!("the release zip: {e}"))?;
    let temp = std::env::temp_dir().join("flowget-update");
    let _ = fs::remove_dir_all(&temp);
    for i in 0..archive.len() {
        let mut file = archive
            .by_index(i)
            .map_err(|e| format!("the release zip: {e}"))?;
        let Some(relative) = file.enclosed_name() else {
            continue;
        };
        let out = temp.join(&relative);
        if file.is_dir() {
            fs::create_dir_all(&out).ok();
        } else {
            if let Some(parent) = out.parent() {
                fs::create_dir_all(parent).ok();
            }
            let mut buffer = Vec::new();
            std::io::Read::read_to_end(&mut file, &mut buffer).map_err(|e| e.to_string())?;
            fs::write(&out, buffer).map_err(|e| format!("{}: {e}", out.display()))?;
        }
    }
    // The zip holds one folder; the files are inside it.
    let base = fs::read_dir(&temp)
        .map_err(|e| e.to_string())?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .find(|p| p.is_dir())
        .unwrap_or(temp.clone());
    for name in ["flowget.exe", "flowget-host.exe"] {
        let source = base.join(name);
        if !source.is_file() {
            return Err(format!("{name} is not in the release"));
        }
        let destination = dir.join(name);
        // A running copy holds its own exe; the host can replace the app, and
        // the app restarts itself on the next launch. The host cannot replace
        // itself while it runs: the file is moved to `.old` and removed then.
        if destination.exists() {
            let _ = Command::new("taskkill").args(["/F", "/IM", name]).status();
            std::thread::sleep(std::time::Duration::from_millis(300));
            let old = dir.join(format!("{name}.old"));
            let _ = fs::remove_file(&old);
            let _ = fs::rename(&destination, &old);
        }
        fs::copy(&source, &destination).map_err(|e| format!("{}: {e}", destination.display()))?;
        println!("replaced: {}", destination.display());
    }
    let extension = base.join("extension");
    if extension.is_dir() {
        for browser in ["chrome", "firefox"] {
            copy_dir(
                &extension.join(browser),
                &dir.join("extension").join(browser),
            )?;
        }
        println!("replaced: extension/");
    }
    fs::write(dir.join("version.txt"), &version).map_err(|e| e.to_string())?;
    println!("\n=== updated to {version} ===");
    println!("your download list and settings were kept");
    println!("start the app from the shortcut ({})", current.display());
    Ok(())
}

/// The release page, read the way the app reads it (`update::parse_release`
/// needs a token for a private repository).
fn fetch(token: &str, tag: Option<&str>) -> Result<(String, String), String> {
    let url = match tag {
        Some(tag) => format!("https://api.github.com/repos/zougar99/flowget/releases/tags/{tag}"),
        None => "https://api.github.com/repos/zougar99/flowget/releases/latest".to_string(),
    };
    let request = ureq::get(&url).set("User-Agent", "FlowGet");
    let request = if token.is_empty() {
        request
    } else {
        request.set("Authorization", &format!("Bearer {token}"))
    };
    let response = request.call().map_err(|e| format!("GitHub: {e}"))?;
    let body = response.into_string().map_err(|e| format!("GitHub: {e}"))?;
    let value: serde_json::Value =
        serde_json::from_str(&body).map_err(|e| format!("GitHub answer: {e}"))?;
    let version = value
        .get("tag_name")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .trim_start_matches('v')
        .to_string();
    let zip_url = value
        .get("assets")
        .and_then(|v| v.as_array())
        .and_then(|assets| {
            assets.iter().find_map(|asset| {
                let name = asset
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default();
                if name.starts_with("flowget-portable-") && name.ends_with(".zip") {
                    asset
                        .get("browser_download_url")
                        .and_then(|v| v.as_str())
                        .map(str::to_string)
                } else {
                    None
                }
            })
        })
        .ok_or("the release has no portable zip")?;
    Ok((zip_url, version))
}

fn download_bytes(url: &str) -> Result<Vec<u8>, String> {
    let response = ureq::get(url)
        .set("User-Agent", "FlowGet")
        .call()
        .map_err(|e| format!("download: {e}"))?;
    let mut buffer = Vec::new();
    std::io::Read::read_to_end(&mut response.into_reader(), &mut buffer)
        .map_err(|e| e.to_string())?;
    Ok(buffer)
}

fn copy_dir(from: &Path, to: &Path) -> Result<(), String> {
    if !from.is_dir() {
        return Ok(());
    }
    fs::create_dir_all(to).map_err(|e| format!("{}: {e}", to.display()))?;
    for entry in fs::read_dir(from).map_err(|e| e.to_string())? {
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

/// The registry calls, the way `installer/` already made them.
fn reg_add(key: &str, value: &str) -> Result<(), String> {
    let status = Command::new("reg")
        .args(["add", key, "/ve", "/t", "REG_SZ", "/d", value, "/f"])
        .status()
        .map_err(|e| format!("reg add: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("reg add {key} failed"))
    }
}

fn reg_set(key: &str, name: &str, value: &str) -> Result<(), String> {
    let status = Command::new("reg")
        .args(["add", key, "/v", name, "/t", "REG_SZ", "/d", value, "/f"])
        .status()
        .map_err(|e| format!("reg add: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("reg add {key}\\{name} failed"))
    }
}

fn reg_delete(key: &str) {
    let _ = Command::new("reg").args(["delete", key, "/f"]).status();
}

fn reg_delete_value(key: &str, name: &str) {
    let _ = Command::new("reg")
        .args(["delete", key, "/v", name, "/f"])
        .status();
}

/// A `.lnk`, made by the Windows Script Host the same way `installer/` does.
fn make_shortcut(link: &Path, exe: &str, dir: &Path) {
    let script = format!(
        "$s=(New-Object -ComObject WScript.Shell).CreateShortcut('{}');$s.TargetPath='{}';$s.WorkingDirectory='{}';$s.Description='FlowGet Download Manager';$s.Save()",
        ps_quote(&link.to_string_lossy()),
        ps_quote(exe),
        ps_quote(&dir.to_string_lossy())
    );
    let _ = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .status();
}

fn ps_quote(text: &str) -> String {
    text.replace('\'', "''")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_chrome_manifest_names_the_pinned_extension() {
        let text = chrome_manifest(Path::new("C:\\Apps\\FlowGet\\flowget-host.exe"));
        assert!(text.contains("\"name\": \"com.flowget.host\""));
        assert!(text.contains("chrome-extension://lipnnafdccpiiccngcfnmcadeapcolah/"));
        assert!(text.contains("\"type\": \"stdio\""));
        // The path is a JSON string: one backslash in it would break the file.
        assert!(text.contains("C:\\\\Apps\\\\FlowGet\\\\flowget-host.exe"));
    }

    #[test]
    fn the_firefox_manifest_names_the_addon() {
        let text = firefox_manifest(Path::new("flowget-host.exe"));
        assert!(text.contains("\"allowed_extensions\": [\"flowget@flowget.app\"]"));
    }

    #[test]
    fn the_two_manifests_are_valid_json() {
        for text in [
            chrome_manifest(Path::new("/tmp/flowget-host.exe")),
            firefox_manifest(Path::new("/tmp/flowget-host.exe")),
        ] {
            let value: serde_json::Value = serde_json::from_str(&text).expect(&text);
            assert!(value.get("name").is_some());
            assert!(value.get("path").is_some());
        }
    }

    #[test]
    fn a_window_path_survives_the_json_round_trip() {
        let text = chrome_manifest(Path::new("C:\\Program Files\\FlowGet\\host.exe"));
        let value: serde_json::Value = serde_json::from_str(&text).expect(&text);
        assert_eq!(
            value.get("path").and_then(|v| v.as_str()),
            Some("C:\\Program Files\\FlowGet\\host.exe")
        );
    }
}
