#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! FlowGet Setup — a single self-contained installer with a normal wizard.
//!
//! The app binaries and the browser extension are embedded in this exe at
//! build time (see build-setup.ps1), so the user only needs this one file.
//! Running it with `--uninstall` shows the removal wizard.

use eframe::egui::{self, Align, Align2, Color32, FontId, Layout, RichText, Vec2, Widget};
use std::io::Read;
use std::path::{Path, PathBuf};

/// The payload zip written by build-setup.ps1 (binaries + extension).
const PAYLOAD: &[u8] = include_bytes!("../payload.zip");

/// The mark of the app, copied from `assets/flowget.ico` before the build
/// (the workflow copies it; `build.rs` leaves an empty file when a checkout
/// has no copy, and then the wizard draws its two letters instead).
const ICON: &[u8] = include_bytes!("../icon.ico");

const HOST_NAME: &str = "com.flowget.host";
const EXTENSION_ID: &str = "lipnnafdccpiiccngcfnmcadeapcolah";
const FIREFOX_ADDON: &str = "flowget@flowget.app";
/// The version of FlowGet itself, read from the root `Cargo.toml` by
/// `build.rs`. The wizard has a version of its own (0.1.0, in its manifest);
/// that one is not the number to show someone who just installed 0.5.0.
const APP_VERSION: &str = env!("FLOWGET_VERSION");
const BLUE: Color32 = Color32::from_rgb(0x1F, 0x6F, 0xD0);
const INK: Color32 = Color32::from_rgb(0x1F, 0x2A, 0x3A);
const MUTED: Color32 = Color32::from_rgb(0x6B, 0x77, 0x88);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Welcome,
    Folder,
    Options,
    Installing,
    Done,
    Uninstall,
}

struct Setup {
    page: Page,
    /// The mark, when the build carried one (`build-setup.ps1` copies it).
    logo: Option<egui::TextureHandle>,
    dir: String,
    desktop: bool,
    start_menu: bool,
    launch: bool,
    /// Start with Windows, in the tray, so the browser bridge is reachable
    /// without opening the app. The user can say no: an installer that hides
    /// itself in the startup list without asking is the kind of thing people
    /// uninstall.
    autostart: bool,
    uninstall_mode: bool,
    message: String,
    busy: bool,
}

impl Setup {
    fn new() -> Self {
        let default_dir = std::env::var("LOCALAPPDATA")
            .map(|p| Path::new(&p).join("FlowGet").to_string_lossy().to_string())
            .unwrap_or_else(|_| "C:\\FlowGet".to_string());
        let uninstall_mode = std::env::args().any(|a| a == "--uninstall");
        let page = if uninstall_mode {
            Page::Uninstall
        } else {
            Page::Welcome
        };
        Self {
            page,
            logo: None,
            dir: default_dir,
            desktop: true,
            start_menu: true,
            launch: true,
            autostart: !std::env::args().any(|a| a == "--no-autostart"),
            uninstall_mode,
            message: String::new(),
            busy: false,
        }
    }

    // --- the actual work ---------------------------------------------------

    fn install(&mut self) -> Result<(), String> {
        let dir = PathBuf::from(self.dir.trim());
        if dir.as_os_str().is_empty() {
            return Err("Choose an install folder.".to_string());
        }
        std::fs::create_dir_all(&dir).map_err(|e| format!("Cannot create folder: {e}"))?;

        // 0. An install over a running copy: the two exes are in use and
        //    Windows refuses to replace a file that is open. The app is asked
        //    to close first (a reinstall, an update).
        run_hidden("taskkill", &["/F", "/IM", "flowget.exe"]);
        std::thread::sleep(std::time::Duration::from_millis(400));

        // 1. Extract the embedded payload.
        let cursor = std::io::Cursor::new(PAYLOAD);
        let mut archive = zip::ZipArchive::new(cursor)
            .map_err(|_| "The installer payload is missing. Rebuild with build-setup.ps1.".to_string())?;
        for i in 0..archive.len() {
            let mut file = archive
                .by_index(i)
                .map_err(|e| format!("Cannot read payload: {e}"))?;
            let relative = match file.enclosed_name() {
                Some(p) => p.to_path_buf(),
                None => continue,
            };
            let out = dir.join(relative);
            if file.is_dir() {
                std::fs::create_dir_all(&out).ok();
            } else {
                if let Some(parent) = out.parent() {
                    std::fs::create_dir_all(parent).ok();
                }
                let mut buffer = Vec::new();
                file.read_to_end(&mut buffer)
                    .map_err(|e| format!("Cannot read payload file: {e}"))?;
                std::fs::write(&out, buffer)
                    .map_err(|e| format!("Cannot write {}: {e}", out.display()))?;
            }
        }

        let host = dir.join("flowget-host.exe");
        let chrome_manifest = dir.join("flowget-host-manifest.json");
        let firefox_manifest = dir.join("flowget-host-manifest-firefox.json");

        // 2. Native messaging manifests (the path is the chosen folder).
        let chrome = format!(
            "{{\n  \"name\": \"{host_name}\",\n  \"description\": \"FlowGet browser bridge\",\n  \"path\": \"{path}\",\n  \"type\": \"stdio\",\n  \"allowed_origins\": [\"chrome-extension://{id}/\"]\n}}",
            host_name = HOST_NAME,
            path = escape_json(&host.to_string_lossy()),
            id = EXTENSION_ID
        );
        let firefox = format!(
            "{{\n  \"name\": \"{host_name}\",\n  \"description\": \"FlowGet browser bridge\",\n  \"path\": \"{path}\",\n  \"type\": \"stdio\",\n  \"allowed_extensions\": [\"{addon}\"]\n}}",
            host_name = HOST_NAME,
            path = escape_json(&host.to_string_lossy()),
            addon = FIREFOX_ADDON
        );
        std::fs::write(&chrome_manifest, chrome).map_err(|e| e.to_string())?;
        std::fs::write(&firefox_manifest, firefox).map_err(|e| e.to_string())?;

        // 3. Registry: browsers find the host, Windows lists the app.
        reg_add(
            &format!("HKCU\\Software\\Google\\Chrome\\NativeMessagingHosts\\{HOST_NAME}"),
            &chrome_manifest.to_string_lossy(),
        )?;
        reg_add(
            &format!("HKCU\\Software\\Microsoft\\Edge\\NativeMessagingHosts\\{HOST_NAME}"),
            &chrome_manifest.to_string_lossy(),
        )?;
        reg_add(
            &format!("HKCU\\Software\\Mozilla\\NativeMessagingHosts\\{HOST_NAME}"),
            &firefox_manifest.to_string_lossy(),
        )?;
        let arp = "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\FlowGet";
        let app_version = std::fs::read_to_string(dir.join("version.txt"))
            .map(|v| v.trim().to_string())
            .unwrap_or_else(|_| APP_VERSION.to_string());
        reg_set(arp, "DisplayName", "FlowGet Download Manager")?;
        reg_set(arp, "DisplayVersion", &app_version)?;
        reg_set(arp, "Publisher", "FlowGet")?;
        let uninstaller = dir.join("flowget-uninstall.exe");
        reg_set(
            arp,
            "UninstallString",
            &format!("\"{}\" --uninstall", uninstaller.display()),
        )?;
        reg_set(arp, "InstallLocation", &dir.to_string_lossy())?;
        // The icon of "Apps & features": the exe, so the entry is not a blank
        // square in that list.
        reg_set(
            arp,
            "DisplayIcon",
            &dir.join("flowget.exe").to_string_lossy(),
        )?;

        // Start with Windows, hidden in the tray, so the browser bridge is
        // always reachable -- only when the user kept the box ticked.
        let run_key = "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run";
        if self.autostart {
            reg_set(
                run_key,
                "FlowGet",
                &format!("\"{}\" --minimized", dir.join("flowget.exe").display()),
            )?;
        } else {
            // A reinstall with the box cleared must remove what an earlier
            // install wrote: otherwise the choice cannot be undone here.
            reg_delete_value(run_key, "FlowGet");
        }

        // Firefox also reads the manifest from its own folder.
        if let Ok(appdata) = std::env::var("APPDATA") {
            let ff_dir = Path::new(&appdata).join("Mozilla\\NativeMessagingHosts");
            std::fs::create_dir_all(&ff_dir).ok();
            std::fs::copy(
                &firefox_manifest,
                ff_dir.join(format!("{HOST_NAME}.json")),
            )
            .ok();
        }

        // 4. Updates. The repository is private today, so the update check
        //    needs a token -- but the token of the user's GitHub CLI is the
        //    user's credential, and an installer that quietly copies it into a
        //    text file is not the way to get one. The app says so in
        //    Preferences > Updates when the check fails, and the token is
        //    typed there (or set in FLOWGET_UPDATE_TOKEN).

        // 5. Shortcuts.
        if self.desktop || self.start_menu {
            let exe = dir.join("flowget.exe").to_string_lossy().to_string();
            if self.desktop {
                let link = Path::new(&std::env::var("USERPROFILE").unwrap_or_default())
                    .join("Desktop\\FlowGet.lnk");
                make_shortcut(&link, &exe, &dir);
            }
            if self.start_menu {
                if let Ok(appdata) = std::env::var("APPDATA") {
                    let link = Path::new(&appdata)
                        .join("Microsoft\\Windows\\Start Menu\\Programs\\FlowGet.lnk");
                    make_shortcut(&link, &exe, &dir);
                }
            }
        }

        // 6. Keep a copy of this exe as the uninstaller.
        if let Ok(current) = std::env::current_exe() {
            if current != uninstaller {
                std::fs::copy(current, &uninstaller).ok();
            }
        }

        Ok(())
    }

    fn uninstall(&mut self) -> Result<(), String> {
        let dir = PathBuf::from(self.dir.trim());
        // Stop the app if it is running.
        run_hidden("taskkill", &["/F", "/IM", "flowget.exe"]);
        std::thread::sleep(std::time::Duration::from_millis(500));

        reg_delete(&format!(
            "HKCU\\Software\\Google\\Chrome\\NativeMessagingHosts\\{HOST_NAME}"
        ));
        reg_delete(&format!(
            "HKCU\\Software\\Microsoft\\Edge\\NativeMessagingHosts\\{HOST_NAME}"
        ));
        reg_delete(&format!(
            "HKCU\\Software\\Mozilla\\NativeMessagingHosts\\{HOST_NAME}"
        ));
        reg_delete("HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\FlowGet");
        // Remove the "Run at logon" command (reg delete with /v).
        let _ = hidden_command(
            "reg",
            &[
                "delete",
                "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run",
                "/v",
                "FlowGet",
                "/f",
            ],
        )
        .status();

        if let Ok(appdata) = std::env::var("APPDATA") {
            let ff = Path::new(&appdata)
                .join("Mozilla\\NativeMessagingHosts")
                .join(format!("{HOST_NAME}.json"));
            std::fs::remove_file(ff).ok();
            std::fs::remove_file(Path::new(&appdata).join("FlowGet\\update-token.txt")).ok();
            let links = [
                Path::new(&appdata).join("Microsoft\\Windows\\Start Menu\\Programs\\FlowGet.lnk"),
                Path::new(&std::env::var("USERPROFILE").unwrap_or_default()).join("Desktop\\FlowGet.lnk"),
            ];
            for link in links {
                std::fs::remove_file(link).ok();
            }
        }

        // Remove files; a detached command removes the folder (incl. this exe).
        if dir.exists() {
            if let Ok(entries) = std::fs::read_dir(&dir) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    if p.is_file() {
                        std::fs::remove_file(&p).ok();
                    } else if p.is_dir() {
                        std::fs::remove_dir_all(&p).ok();
                    }
                }
            }
            let path = dir.to_string_lossy().to_string();
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                let _ = std::process::Command::new("cmd")
                    .args(["/C", "rmdir", "/S", "/Q", &path])
                    .creation_flags(0x0800_0000)
                    .spawn();
            }
        }
        Ok(())
    }
}

// --- small Windows helpers --------------------------------------------------

fn hidden_command(program: &str, args: &[&str]) -> std::process::Command {
    let mut command = std::process::Command::new(program);
    command.args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    command
}

fn run_hidden(program: &str, args: &[&str]) {
    // `output` waits and captures stdout/stderr, so helper tools (reg, taskkill)
    // never print into the installer's console.
    let _ = hidden_command(program, args).output();
}

fn reg_add(key: &str, value: &str) -> Result<(), String> {
    let status = hidden_command("reg", &["add", key, "/ve", "/t", "REG_SZ", "/d", value, "/f"]).status();
    match status {
        Ok(s) if s.success() => Ok(()),
        Ok(_) => Err(format!("Cannot register {key}. Try running as administrator.")),
        Err(e) => Err(e.to_string()),
    }
}

fn reg_set(key: &str, name: &str, value: &str) -> Result<(), String> {
    let status =
        hidden_command("reg", &["add", key, "/v", name, "/t", "REG_SZ", "/d", value, "/f"]).status();
    match status {
        Ok(s) if s.success() => Ok(()),
        Ok(_) => Err(format!("Cannot write {key}.")),
        Err(e) => Err(e.to_string()),
    }
}

fn reg_delete(key: &str) {
    let _ = hidden_command("reg", &["delete", key, "/f"]).status();
}

/// Removes one value, and leaves the key itself alone: the `Run` key belongs
/// to Windows and to every other program that starts with the session.
fn reg_delete_value(key: &str, name: &str) {
    let _ = hidden_command("reg", &["delete", key, "/v", name, "/f"]).status();
}

fn ps_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

fn make_shortcut(link: &Path, exe: &str, dir: &Path) {
    // The icon of the shortcut is the file in the install folder when the
    // wizard shipped one (`build-setup.ps1` copies `assets/flowget.ico`);
    // Windows falls back to the icon of the exe when it is not there.
    let icon = dir.join("flowget.ico");
    let icon = if icon.exists() {
        format!("; $s.IconLocation={},0", ps_quote(&icon.to_string_lossy()))
    } else {
        String::new()
    };
    let script = format!(
        "$w=New-Object -ComObject WScript.Shell; $s=$w.CreateShortcut({l}); $s.TargetPath={e}; $s.WorkingDirectory={d}{i}; $s.Description='FlowGet Download Manager'; $s.Save()",
        l = ps_quote(&link.to_string_lossy()),
        e = ps_quote(exe),
        d = ps_quote(&dir.to_string_lossy()),
        i = icon
    );
    let _ = hidden_command("powershell", &["-NoProfile", "-Command", &script]).status();
}

fn escape_json(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}

fn label(ui: &mut egui::Ui, text: &str, size: f32, color: Color32) {
    ui.label(RichText::new(text).size(size).color(color));
}

fn button(ui: &mut egui::Ui, text: &str, primary: bool) -> bool {
    let (fill, ink) = if primary {
        (BLUE, Color32::WHITE)
    } else {
        (Color32::from_rgb(0xEE, 0xF2, 0xF8), INK)
    };
    egui::Button::new(RichText::new(text).size(13.0).strong().color(ink))
        .min_size(Vec2::new(96.0, 30.0))
        .fill(fill)
        .ui(ui)
        .clicked()
}

/// Reads the 256×256 PNG that Windows icons of this kind carry (the `.ico`
/// of `assets/` is a PNG in a 22-byte header; the small sizes are not needed
/// for the 42 px of the header).
fn icon_pixels(bytes: &[u8]) -> Option<(usize, usize, Vec<u8>)> {
    // An ICONDIR: reserved(2) type(2) count(2), then one ICONDIRENTRY (16
    // bytes) per image: width, height, colours, reserved, planes, bits, bytes,
    // offset. The largest entry is the one to draw.
    if bytes.len() < 22 || bytes[0] != 0 || bytes[1] != 0 || bytes[2] != 1 || bytes[3] != 0 {
        return None;
    }
    let count = u16::from_le_bytes([bytes[4], bytes[5]]) as usize;
    let mut best: Option<(usize, usize, usize, usize)> = None;
    for index in 0..count {
        let at = 6 + index * 16;
        if at + 16 > bytes.len() {
            break;
        }
        let width = if bytes[at] == 0 { 256 } else { bytes[at] as usize };
        let height = if bytes[at + 1] == 0 { 256 } else { bytes[at + 1] as usize };
        let size = u32::from_le_bytes([bytes[at + 8], bytes[at + 9], bytes[at + 10], bytes[at + 11]])
            as usize;
        let offset = u32::from_le_bytes([
            bytes[at + 12],
            bytes[at + 13],
            bytes[at + 14],
            bytes[at + 15],
        ]) as usize;
        if width * height > best.map(|b| b.0 * b.1).unwrap_or(0) {
            best = Some((width, height, size, offset));
        }
    }
    let (width, height, size, offset) = best?;
    let image = bytes.get(offset..offset.checked_add(size)?)?;
    // APNG: the signature, then IHDR, then the zlib of the scanlines.
    if image.len() < 26 || &image[..8] != b"\x89PNG\r\n\x1a\n" || &image[12..16] != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes([image[16], image[17], image[18], image[19]]) as usize;
    let height = u32::from_be_bytes([image[20], image[21], image[22], image[23]]) as usize;
    if width == 0 || height == 0 || width > 512 || height > 512 {
        return None;
    }
    let depth = image[24];
    let colour = image[25];
    if depth != 8 || !(colour == 2 || colour == 6) {
        return None;
    }
    let channels = if colour == 6 { 4 } else { 3 };
    // The IDAT chunks, concatenated, then zlib: a small inflater for the case
    // this file uses (one dynamic block, no stored blocks).
    let mut at = 8;
    let mut zlib: Vec<u8> = Vec::new();
    while at + 8 <= image.len() {
        let length =
            u32::from_be_bytes([image[at], image[at + 1], image[at + 2], image[at + 3]]) as usize;
        let kind = &image[at + 4..at + 8];
        let start = at + 8;
        let end = start.checked_add(length)?;
        if end > image.len() {
            return None;
        }
        if kind == b"IDAT" {
            zlib.extend_from_slice(&image[start..end]);
        }
        at = end + 4;
    }
    let raw = inflate(&zlib)?;
    // The scanlines: each row starts with its filter byte.
    let stride = width * channels;
    if raw.len() < (stride + 1) * height {
        return None;
    }
    let mut out = Vec::with_capacity(width * height * 4);
    let mut previous = vec![0u8; stride];
    let mut row = vec![0u8; stride];
    for y in 0..height {
        let at = y * (stride + 1);
        let filter = raw[at];
        row.copy_from_slice(&raw[at + 1..at + 1 + stride]);
        unfilter(filter, &mut row, &previous, channels);
        for x in 0..width {
            let px = &row[x * channels..];
            out.extend_from_slice(&[px[0], px[1], px[2], if channels == 4 { px[3] } else { 255 }]);
        }
        std::mem::swap(&mut previous, &mut row);
    }
    Some((width, height, out))
}

/// The five filters of a PNG scanline (the spec, §9.2).
fn unfilter(filter: u8, row: &mut [u8], previous: &[u8], bpp: usize) {
    match filter {
        0 => {}
        1 => {
            for x in bpp..row.len() {
                row[x] = row[x].wrapping_add(row[x - bpp]);
            }
        }
        2 => {
            for x in 0..row.len() {
                row[x] = row[x].wrapping_add(previous[x]);
            }
        }
        3 => {
            for x in 0..row.len() {
                let left = if x >= bpp { row[x - bpp] as u16 } else { 0 };
                row[x] = row[x].wrapping_add(((left + previous[x] as u16) / 2) as u8);
            }
        }
        4 => {
            for x in 0..row.len() {
                let a = if x >= bpp { row[x - bpp] as i16 } else { 0 };
                let b = previous[x] as i16;
                let c = if x >= bpp { previous[x - bpp] as i16 } else { 0 };
                let p = a + b - c;
                let pa = (p - a).abs();
                let pb = (p - b).abs();
                let pc = (p - c).abs();
                let pred = if pa <= pb && pa <= pc {
                    a
                } else if pb <= pc {
                    b
                } else {
                    c
                };
                row[x] = row[x].wrapping_add(pred as u8);
            }
        }
        _ => {}
    }
}

/// A zlib stream (RFC 1950) with one deflate block: the Huffman tables are
/// read from the stream itself, which is what every encoder writes.
fn inflate(zlib: &[u8]) -> Option<Vec<u8>> {
    if zlib.len() < 6 {
        return None;
    }
    // The two header bytes, then the deflate stream, then the Adler-32.
    inflate_raw(&zlib[2..zlib.len().saturating_sub(4)])
}

fn inflate_raw(data: &[u8]) -> Option<Vec<u8>> {
    let mut bits = BitReader::new(data);
    let mut out: Vec<u8> = Vec::with_capacity(1 << 16);
    loop {
        let last = bits.take(1)?;
        let kind = bits.take(2)?;
        match kind {
            0 => {
                // Stored: align to a byte, a length and its complement, then
                // the bytes themselves.
                bits.align();
                let len = bits.take(16)? as usize;
                let _nlen = bits.take(16)?;
                for _ in 0..len {
                    out.push(bits.take(8)? as u8);
                }
            }
            1 => {
                // The fixed Huffman code (RFC 1951, §3.2.6).
                let mut lit = Huffman::fixed_literal();
                let mut dist = Huffman::fixed_distance();
                inflate_block(&mut bits, &mut out, &mut lit, &mut dist)?;
            }
            2 => {
                let (mut lit, mut dist) = read_tables(&mut bits)?;
                inflate_block(&mut bits, &mut out, &mut lit, &mut dist)?;
            }
            _ => return None,
        }
        if last == 1 {
            break;
        }
    }
    Some(out)
}

fn inflate_block(
    bits: &mut BitReader,
    out: &mut Vec<u8>,
    lit: &mut Huffman,
    dist: &mut Huffman,
) -> Option<()> {
    loop {
        let symbol = lit.decode_simple(bits)?;
        match symbol {
            0..=255 => out.push(symbol as u8),
            256 => return Some(()),
            257..=285 => {
                const LEN_BASE: [u16; 29] = [
                    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67,
                    83, 99, 115, 131, 163, 195, 227, 258,
                ];
                const LEN_EXTRA: [u8; 29] = [
                    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5,
                    5, 5, 0,
                ];
                const DIST_BASE: [u16; 30] = [
                    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769,
                    1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
                ];
                const DIST_EXTRA: [u8; 30] = [
                    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11,
                    11, 12, 12, 13, 13,
                ];
                let index = (symbol - 257) as usize;
                let length = LEN_BASE[index] as usize + bits.take(LEN_EXTRA[index] as u32)? as usize;
                let dsym = dist.decode_simple(bits)? as usize;
                if dsym >= 30 {
                    return None;
                }
                let distance =
                    DIST_BASE[dsym] as usize + bits.take(DIST_EXTRA[dsym] as u32)? as usize;
                if distance > out.len() {
                    return None;
                }
                let from = out.len() - distance;
                for i in 0..length {
                    let byte = out[from + i];
                    out.push(byte);
                }
            }
            _ => return None,
        }
    }
}

fn read_tables(bits: &mut BitReader) -> Option<(Huffman, Huffman)> {
    const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];
    let hlit = bits.take(5)? as usize + 257;
    let hdist = bits.take(5)? as usize + 1;
    let hclen = bits.take(4)? as usize + 4;
    let mut lengths = [0u8; 19];
    for i in 0..hclen {
        lengths[ORDER[i]] = bits.take(3)? as u8;
    }
    let code = Huffman::new(&lengths)?;
    let mut values: Vec<u8> = Vec::with_capacity(hlit + hdist);
    while values.len() < hlit + hdist {
        let symbol = code.decode_simple(bits)?;
        match symbol {
            0..=15 => values.push(symbol as u8),
            16 => {
                let previous = *values.last()?;
                let repeat = 3 + bits.take(2)? as usize;
                for _ in 0..repeat {
                    values.push(previous);
                }
            }
            17 => {
                let repeat = 3 + bits.take(3)? as usize;
                values.extend(std::iter::repeat(0).take(repeat));
            }
            18 => {
                let repeat = 11 + bits.take(7)? as usize;
                values.extend(std::iter::repeat(0).take(repeat));
            }
            _ => return None,
        }
    }
    let lit = Huffman::new(&values[..hlit])?;
    let dist = Huffman::new(&values[hlit..hlit + hdist])?;
    Some((lit, dist))
}

/// The bits of a deflate stream, least significant first.
struct BitReader<'a> {
    data: &'a [u8],
    bit: usize,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, bit: 0 }
    }

    fn take(&mut self, count: u32) -> Option<u32> {
        let mut value = 0u32;
        for i in 0..count {
            let index = self.bit / 8;
            let offset = self.bit % 8;
            let byte = *self.data.get(index)?;
            value |= (((byte >> offset) & 1) as u32) << i;
            self.bit += 1;
        }
        Some(value)
    }

    fn align(&mut self) {
        self.bit = (self.bit + 7) / 8 * 8;
    }
}

/// A canonical Huffman table, decoded by its lengths (the longest code in a
/// PNG is 15 bits, so a linear search of the bit pattern is enough).
struct Huffman {
    lengths: Vec<u8>,
    /// The first code of every length, and the index of its first symbol.
    first: [u32; 16],
    count: [u32; 16],
}

impl Huffman {
    fn new(lengths: &[u8]) -> Option<Self> {
        let mut count = [0u32; 16];
        for &len in lengths {
            if len as usize >= 16 {
                return None;
            }
            if len > 0 {
                count[len as usize] += 1;
            }
        }
        let mut first = [0u32; 16];
        let mut code = 0u32;
        for len in 1..16 {
            code = (code + count[len - 1]) << 1;
            first[len] = code;
        }
        Some(Self {
            lengths: lengths.to_vec(),
            first,
            count,
        })
    }

    fn fixed_literal() -> Self {
        let mut lengths = vec![0u8; 288];
        for (symbol, len) in lengths.iter_mut().enumerate() {
            *len = match symbol {
                0..=143 => 8,
                144..=255 => 9,
                256..=279 => 7,
                _ => 8,
            };
        }
        Self::new(&lengths).expect("the fixed table")
    }

    fn fixed_distance() -> Self {
        Self::new(&[5u8; 32]).expect("the fixed distance table")
    }

    fn decode_simple(&self, bits: &mut BitReader) -> Option<u32> {
        let mut code = 0u32;
        for len in 1..16 {
            code = (code << 1) | bits.take(1)?;
            if code >= self.first[len] && self.count[len] > 0 {
                let index = (code - self.first[len]) as usize;
                if index < self.count[len] as usize {
                    let mut seen = 0usize;
                    for (symbol, &symbol_len) in self.lengths.iter().enumerate() {
                        if symbol_len as usize == len {
                            if seen == index {
                                return Some(symbol as u32);
                            }
                            seen += 1;
                        }
                    }
                }
            }
        }
        None
    }
}

impl eframe::App for Setup {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // The mark, once: the first frame has no texture yet.
        if self.logo.is_none() {
            if let Some((width, height, pixels)) = icon_pixels(ICON) {
                let image = egui::ColorImage::from_rgba_unmultiplied([width, height], &pixels);
                let texture = ctx.load_texture(
                    "flowget-logo",
                    image,
                    egui::TextureOptions::LINEAR,
                );
                ctx.send_viewport_cmd(egui::ViewportCommand::Icon(Some(std::sync::Arc::new(
                    egui::IconData {
                        rgba: pixels.clone(),
                        width: width as u32,
                        height: height as u32,
                    },
                ))));
                self.logo = Some(texture);
            }
        }
        let title = if self.uninstall_mode {
            "FlowGet - Uninstall"
        } else {
            "FlowGet - Setup"
        };
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.add_space(22.0);
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(42.0), egui::Sense::hover());
                if let Some(tex) = &self.logo {
                    // The mark, drawn at the size of the header: the same
                    // picture as the icon of the installed app.
                    ui.painter().add(egui::Shape::image(
                        tex.id(),
                        rect,
                        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                        Color32::WHITE,
                    ));
                } else {
                    ui.painter().rect_filled(rect, 9.0, BLUE);
                    ui.painter().text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        "FG",
                        FontId::proportional(17.0),
                        Color32::WHITE,
                    );
                }
                ui.add_space(12.0);
                ui.vertical(|ui| {
                    label(ui, title, 20.0, INK);
                    label(ui, "FlowGet Download Manager", 11.5, MUTED);
                });
            });
            ui.add_space(14.0);
            ui.separator();
            ui.add_space(14.0);

            match self.page {
                Page::Welcome => {
                    label(ui, "Welcome to FlowGet Setup", 17.0, INK);
                    ui.add_space(8.0);
                    label(
                        ui,
                        "This installs FlowGet, its browser bridge and the Chrome / Firefox\n\
                         extension files on your computer. Your existing downloads are kept.",
                        12.5,
                        INK,
                    );
                    ui.add_space(6.0);
                    label(ui, &format!("Version {APP_VERSION}"), 11.0, MUTED);
                }
                Page::Folder => {
                    label(ui, "Choose the install folder", 16.0, INK);
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.dir).desired_width(330.0),
                        );
                    });
                    ui.add_space(6.0);
                    label(
                        ui,
                        "The default needs no administrator rights. You can pick another folder.",
                        11.0,
                        MUTED,
                    );
                }
                Page::Options => {
                    label(ui, "Choose what to install", 16.0, INK);
                    ui.add_space(10.0);
                    ui.checkbox(&mut self.desktop, "Desktop shortcut");
                    ui.checkbox(&mut self.start_menu, "Start menu shortcut");
                    ui.checkbox(&mut self.launch, "Launch FlowGet when finished");
                    ui.checkbox(
                        &mut self.autostart,
                        "Start FlowGet with Windows (in the tray)",
                    );
                    ui.add_space(10.0);
                    label(
                        ui,
                        "FlowGet and its browser bridge are always installed.",
                        11.0,
                        MUTED,
                    );
                }
                Page::Installing => {
                    label(ui, "Installing FlowGet...", 16.0, INK);
                    ui.add_space(12.0);
                    ui.spinner();
                    ui.add_space(6.0);
                    label(ui, &self.message, 12.0, INK);
                }
                Page::Done => {
                    label(ui, "Installation complete", 17.0, Color32::from_rgb(0x24, 0x7A, 0x4E));
                    ui.add_space(10.0);
                    label(
                        ui,
                        "FlowGet is installed. Load the extension from the install folder:\n\
                           extension\\chrome in Chrome / Edge (Developer mode -> Load unpacked),\n\
                           extension\\firefox\\manifest.json in Firefox (Temporary Add-on).",
                        12.0,
                        INK,
                    );
                    ui.add_space(6.0);
                    label(ui, &self.message, 11.0, MUTED);
                }
                Page::Uninstall => {
                    label(ui, "Remove FlowGet from this computer?", 17.0, INK);
                    ui.add_space(10.0);
                    label(
                        ui,
                        "The app, its shortcuts and the browser bridge will be removed.\n\
                         Your download list and settings are kept.",
                        12.0,
                        INK,
                    );
                    ui.add_space(6.0);
                    label(ui, &format!("Folder: {}", self.dir.trim()), 11.0, MUTED);
                }
            }

            if !self.message.is_empty() && self.page != Page::Installing && self.page != Page::Done {
                ui.add_space(8.0);
                label(ui, &self.message, 11.0, Color32::from_rgb(0xB1, 0x36, 0x2B));
            }

            ui.add_space(20.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                match self.page {
                    Page::Welcome => {
                        if button(ui, "Next", true) {
                            self.message.clear();
                            self.page = Page::Folder;
                        }
                        if button(ui, "Cancel", false) {
                            std::process::exit(0);
                        }
                    }
                    Page::Folder => {
                        if button(ui, "Next", true) {
                            if PathBuf::from(self.dir.trim()).as_os_str().is_empty() {
                                self.message = "Choose a folder.".to_string();
                            } else {
                                self.message.clear();
                                self.page = Page::Options;
                            }
                        }
                        if button(ui, "Back", false) {
                            self.page = Page::Welcome;
                        }
                    }
                    Page::Options => {
                        if button(ui, "Install", true) {
                            self.busy = true;
                            self.page = Page::Installing;
                            match self.install() {
                                Ok(()) => {
                                    self.message = "Binaries, bridge and shortcuts installed.".to_string();
                                    if self.launch {
                                        run_hidden("cmd", &["/C", "start", "", &(self.dir.clone() + "\\flowget.exe")]);
                                    }
                                }
                                Err(err) => self.message = err,
                            }
                            self.busy = false;
                            self.page = Page::Done;
                        }
                        if button(ui, "Back", false) {
                            self.page = Page::Folder;
                        }
                    }
                    Page::Installing => {
                        let _ = &self.busy;
                    }
                    Page::Done => {
                        if button(ui, "Finish", true) {
                            std::process::exit(0);
                        }
                    }
                    Page::Uninstall => {
                        if button(ui, "Uninstall", true) {
                            match self.uninstall() {
                                Ok(()) => self.message = "FlowGet was removed.".to_string(),
                                Err(err) => self.message = err,
                            }
                        }
                        if button(ui, "Cancel", false) {
                            std::process::exit(0);
                        }
                    }
                }
            });
        });
    }
}

fn main() {
    // Silent mode: `FlowGet-Setup.exe --silent --dir <folder>` installs without
    // a window. Used for scripted installs and for verifying the payload.
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--silent") {
        let mut app = Setup::new();
        if let Some(index) = args.iter().position(|a| a == "--dir") {
            if let Some(value) = args.get(index + 1) {
                app.dir = value.clone();
            }
        }
        let result = if app.uninstall_mode {
            app.uninstall()
        } else {
            app.install()
        };
        match result {
            Ok(()) => println!("OK: installed to {}", app.dir),
            Err(error) => {
                eprintln!("ERROR: {error}");
                std::process::exit(1);
            }
        }
        return;
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("FlowGet Setup")
            .with_inner_size([540.0, 430.0])
            .with_min_inner_size([540.0, 430.0])
            .with_resizable(false),
        ..Default::default()
    };
    if let Err(err) = eframe::run_native(
        "FlowGet Setup",
        options,
        Box::new(|_cc| Ok(Box::new(Setup::new()))),
    ) {
        eprintln!("setup error: {err:?}");
    }
}
