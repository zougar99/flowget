#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use flowget::{api, app, cli, ipc};
use std::path::PathBuf;
use std::sync::mpsc;
use std::sync::Arc;

fn main() {
    // The Windows installer ships Mesa beside the executable. Select the
    // reliable software driver unless the user explicitly chose another one;
    // Mesa's automatic D3D12 selection can fail on headless or older systems.
    #[cfg(target_os = "windows")]
    if std::env::var_os("GALLIUM_DRIVER").is_none() {
        std::env::set_var("GALLIUM_DRIVER", "llvmpipe");
    }

    let mut screenshot: Option<PathBuf> = None;
    let mut demo = false;
    let mut dialog: Option<String> = None;
    let mut native_messaging = false;
    let mut sniff_media: Option<String> = None;
    let mut show_window = false;
    let mut portable = false;
    let mut theme: Option<flowget::model::Theme> = None;
    let mut locale: Option<flowget::i18n::Locale> = None;
    let args: Vec<String> = std::env::args().collect();

    // The command line of the app: the commands drive the running instance,
    // the other options belong to the window.
    let command = cli::parse(&args);
    if !matches!(command, cli::Command::Run) {
        eprintln!("The native build does not enable the legacy localhost command API.");
        std::process::exit(2);
    }

    let mut index = 1;
    while index < args.len() {
        match args[index].as_str() {
            "--screenshot" => {
                if let Some(path) = args.get(index + 1) {
                    screenshot = Some(PathBuf::from(path));
                    index += 1;
                } else {
                    screenshot = Some(PathBuf::from("flowget-screenshot.png"));
                }
            }
            "--demo" => demo = true,
            "--locale" => {
                // The language of the window for this run (screenshots).
                if let Some(value) = args.get(index + 1) {
                    locale = match value.to_ascii_lowercase().as_str() {
                        "fr" => Some(flowget::i18n::Locale::Fr),
                        "darija" => Some(flowget::i18n::Locale::Darija),
                        "ar" => Some(flowget::i18n::Locale::Ar),
                        "en" => Some(flowget::i18n::Locale::En),
                        _ => locale,
                    };
                    index += 1;
                }
            }
            "--theme" => {
                // Used by the screenshots and by anyone who wants one theme
                // without opening Preferences.
                if let Some(value) = args.get(index + 1) {
                    theme = match value.to_ascii_lowercase().as_str() {
                        "dark" => Some(flowget::model::Theme::Dark),
                        "light" => Some(flowget::model::Theme::Light),
                        _ => theme,
                    };
                    index += 1;
                }
            }
            "--dialog" => {
                if let Some(name) = args.get(index + 1) {
                    dialog = Some(name.clone());
                    index += 1;
                }
            }
            "--native-messaging" => native_messaging = true,
            "--sniff-media" => {
                if let Some(url) = args.get(index + 1) {
                    sniff_media = Some(url.clone());
                    index += 1;
                }
            }
            "--show" => {
                show_window = true;
            }
            "--portable" => {
                // The data is kept beside the program: no folder in the
                // profile of the user, so the app can live on a key or on a
                // server.
                portable = true;
            }
            _ => {}
        }
        index += 1;
    }
    let screenshot_mode = screenshot.is_some();
    let demo = demo || screenshot_mode;

    // The portable mode is chosen before anything is written, so the state
    // and the settings go to the right place from the very first moment.
    if portable {
        flowget::model::set_portable(true);
    }

    if native_messaging {
        eprintln!("Browser native messaging is not connected in this native build.");
        std::process::exit(2);
    }

    // Only one desktop instance may own the window and the state file.
    // Screenshot / demo runs are throwaway processes and never touch the
    // running instance.
    let ephemeral = screenshot_mode || demo;

    // The UI and engine run in the same process. No localhost listener or
    // browser bridge is started by the native application.
    let (_ipc_tx, ipc_rx) = mpsc::channel::<ipc::IpcRequest>();
    let (_api_tx, api_rx) = mpsc::channel::<api::ApiRequest>();
    if !ephemeral {
        match ipc::claim_native_instance_lock() {
            Ok(true) => {}
            Ok(false) => {
                if !ipc::restore_native_instance_window() {
                    show_startup_error(
                        "FlowGet is already running, but its window could not be restored. \
                         Check the taskbar or system tray. If it is stuck, end FlowGet in Task Manager and try again.",
                    );
                }
                return;
            }
            Err(error) => {
                show_startup_error(&format!(
                    "Could not access the FlowGet instance lock: {error}"
                ));
                std::process::exit(1);
            }
        }
    }

    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_title("FlowGet - Download Manager")
        .with_inner_size(if screenshot_mode {
            [1200.0, 780.0]
        } else {
            [1160.0, 740.0]
        })
        .with_min_inner_size([900.0, 580.0])
        .with_icon(Arc::new(app_icon()))
        .with_decorations(true);

    if screenshot_mode {
        viewport = viewport.with_resizable(true);
    }
    if show_window {
        viewport = viewport.with_visible(true);
    }

    let native_options = eframe::NativeOptions {
        viewport,
        vsync: true,
        ..Default::default()
    };

    let result = eframe::run_native(
        "FlowGet",
        native_options,
        Box::new(move |cc| {
            Ok(Box::new(app::FlowGetApp::new(
                cc,
                screenshot.clone(),
                demo,
                dialog.clone(),
                sniff_media.clone(),
                ipc_rx,
                api_rx,
                theme,
                locale,
            )))
        }),
    );
    if !ephemeral {
        ipc::release_native_instance_lock();
    }
    if let Err(err) = result {
        let message = format!("Native window could not start: {err:?}");
        eprintln!("{message}");
        if let Some(path) = std::env::var_os("FLOWGET_STARTUP_LOG") {
            let _ = std::fs::write(path, &message);
        } else {
            show_startup_error(&format!(
                "{message}\n\nPlease reinstall FlowGet or update your graphics driver."
            ));
        }
        std::process::exit(1);
    }
}

fn show_startup_error(message: &str) {
    eprintln!("{message}");
    #[cfg(target_os = "windows")]
    {
        #[link(name = "user32")]
        extern "system" {
            fn MessageBoxW(
                window: *mut std::ffi::c_void,
                text: *const u16,
                title: *const u16,
                flags: u32,
            ) -> i32;
        }
        let text: Vec<u16> = message.encode_utf16().chain(std::iter::once(0)).collect();
        let title: Vec<u16> = "FlowGet".encode_utf16().chain(std::iter::once(0)).collect();
        // The strings are NUL-terminated and remain alive for the call.
        unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), 0x10) };
    }
}

fn app_icon() -> eframe::egui::IconData {
    let size = 64u32;
    let rgba = flowget::logo::logo_rgba(size);
    eframe::egui::IconData {
        rgba,
        width: size,
        height: size,
    }
}
