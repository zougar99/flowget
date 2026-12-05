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
    dir: String,
    desktop: bool,
    start_menu: bool,
    launch: bool,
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
            dir: default_dir,
            desktop: true,
            start_menu: true,
            launch: true,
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

        // Start with Windows, hidden in the tray, so the browser bridge is
        // always reachable.
        reg_set(
            "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run",
            "FlowGet",
            &format!("\"{}\" --minimized", dir.join("flowget.exe").display()),
        )?;

        // Firefox also reads the manifest from its own folder.
        if let Ok(appdata) = std::env::var("APPDATA") {
            let ff_dir = Path::new(&appdata).join("Mozilla\\NativeMessagingHosts");
            std::fs::create_dir_all(&ff_dir).ok();
            std::fs::copy(
                &firefox_manifest,
                ff_dir.join(format!("{HOST_NAME}.json")),
            )
            .ok();

            // 4. Update token for the private repo (only if not already there).
            let data = Path::new(&appdata).join("FlowGet");
            let token_file = data.join("update-token.txt");
            if !token_file.exists() {
                let token = run_output("gh", &["auth", "token"]);
                let token = token.trim();
                if !token.is_empty() {
                    std::fs::create_dir_all(&data).ok();
                    std::fs::write(&token_file, token).ok();
                }
            }
        }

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

fn run_output(program: &str, args: &[&str]) -> String {
    hidden_command(program, args)
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
        .unwrap_or_default()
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

fn ps_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

fn make_shortcut(link: &Path, exe: &str, dir: &Path) {
    let script = format!(
        "$w=New-Object -ComObject WScript.Shell; $s=$w.CreateShortcut({l}); $s.TargetPath={e}; $s.WorkingDirectory={d}; $s.Description='FlowGet Download Manager'; $s.Save()",
        l = ps_quote(&link.to_string_lossy()),
        e = ps_quote(exe),
        d = ps_quote(&dir.to_string_lossy())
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

impl eframe::App for Setup {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let title = if self.uninstall_mode {
            "FlowGet - Uninstall"
        } else {
            "FlowGet - Setup"
        };
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.add_space(22.0);
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(42.0), egui::Sense::hover());
                ui.painter().rect_filled(rect, 9.0, BLUE);
                ui.painter().text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    "FG",
                    FontId::proportional(17.0),
                    Color32::WHITE,
                );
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
