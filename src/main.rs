#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use flowget::{api, app, cli, ipc, native_host, ws};
use serde_json::json;
use std::path::PathBuf;
use std::sync::mpsc;
use std::sync::Arc;
use std::time::Duration;

/// The port the extension connects to (the browser integration module uses 1001;
/// 1001 belongs to FlowGet itself when it is installed).
const WS_PORT: u16 = 1002;

fn main() {
    let mut screenshot: Option<PathBuf> = None;
    let mut demo = false;
    let mut dialog: Option<String> = None;
    let mut native_messaging = false;
    let mut sniff_media: Option<String> = None;
    let mut show_window = false;
    let mut portable = false;
    let mut ws_enabled = false;
    let mut theme: Option<flowget::model::Theme> = None;
    let mut locale: Option<flowget::i18n::Locale> = None;
    let mut api_port: u16 = api::API_PORT;
    let args: Vec<String> = std::env::args().collect();

    // The command line of the app: the commands drive the running instance,
    // the other options belong to the window.
    let command = cli::parse(&args);
    if !matches!(command, cli::Command::Run) {
        // The command talks to the app that is already running.
        let code = cli::run(&command);
        std::process::exit(code);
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
            "--ws" => {
                // The WebSocket door is off by default: the browser companion
                // of v2 talks through the native messaging host, and an open
                // port on the loopback interface is an attack surface nothing
                // needs. Kept for the old tooling and the tests.
                ws_enabled = true;
            }
            "--api-port" => {
                if let Some(value) = args.get(index + 1).and_then(|v| v.parse::<u16>().ok()) {
                    api_port = value;
                    index += 1;
                }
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
        // Browser native messaging host mode: listen on stdin/stdout.
        if let Err(err) = native_host::run_native_host() {
            eprintln!("flowget native messaging host error: {err}");
            std::process::exit(1);
        }
        return;
    }

    // Only one desktop instance may own the window and the state file.
    // Screenshot / demo runs are throwaway processes and never touch the
    // running instance.
    let ephemeral = screenshot_mode || demo;

    // The local command channel for the browser extension.
    let (ipc_tx, ipc_rx) = mpsc::channel::<ipc::IpcRequest>();
    let ws_tx = ipc_tx.clone();
    // A copy of the sender, so the port can be opened again if another
    // program takes it.
    let ipc_tx_keepalive = ipc_tx.clone();
    // The channel of the local API (the command line and the scripts).
    let (api_tx, api_rx) = mpsc::channel::<api::ApiRequest>();

    if !ephemeral {
        // The lock makes the decision atomic: exactly one instance owns the
        // window and the state file.
        //
        // It is claimed **before** the ports are opened. On Windows a second
        // socket may take a port that is already in use, so a second copy of
        // the app would steal the port of the running one — the browser would
        // then no longer find the app.
        if !ipc::claim_instance_lock() {
            // Another instance owns the app: hand the request over and quit.
            let request = match sniff_media.as_deref() {
                Some(url) => json!({ "action": "sniff_media", "url": url }),
                None => json!({ "action": "show" }),
            };
            let _ = ipc::send_to_app(&request);
            return;
        }
    }

    let (ipc_port, _ipc_keepalive) = if ephemeral {
        // Keep the channel open without opening the port: the running
        // instance must keep it.
        (None, Some(ipc_tx))
    } else {
        match ipc::start_server(ipc_tx) {
            Ok(port) => (Some(port), None),
            Err(err) => {
                // The extension still has the WebSocket: the app goes on.
                eprintln!("flowget ipc server error: {err}");
                (None, None)
            }
        }
    };
    // The port is written again and again, so the browser always finds the app
    // (even when the file was removed by something else). It is also checked:
    // when the port is really free (another program took it), the app takes
    // it back.
    if let Some(port) = ipc_port {
        ipc::publish_port(port);
        let tx = ipc_tx_keepalive.clone();
        std::thread::Builder::new()
            .name("flowget-port".to_string())
            .spawn(move || {
                let mut round = 0u32;
                loop {
                    std::thread::sleep(Duration::from_secs(3));
                    ipc::publish_port(port);
                    round += 1;
                    // Every ten seconds: is the port still ours?
                    if round.is_multiple_of(10) && !ipc::port_is_open(port) {
                        // Nobody is listening any more: the port was taken away.
                        let _ = ipc::start_server(tx.clone());
                    }
                }
            })
            .ok();
    }

    let mut ws_hub = None;
    if !ephemeral {
        // The token of the local API is created now, so `flowget token` and a
        // script can use it from the first moment.
        let _ = flowget::model::bridge_token();
    }
    if !ephemeral && ws_enabled {
        // Only with `--ws`: the companion of v2 uses the native messaging
        // host, so nothing listens on the loopback interface by default.
        match ws::start(WS_PORT, ws_tx) {
            Ok(hub) => ws_hub = Some(hub),
            Err(err) => {
                eprintln!("flowget websocket server: {err}");
            }
        }
    }
    if !ephemeral {
        // The local API: a script or another program can drive the app
        // without the browser.
        match api::start_on(api_tx, api_port) {
            Ok(port) => {
                eprintln!("flowget api listening on 127.0.0.1:{port}");
            }
            Err(err) => {
                eprintln!("flowget api server: {err}");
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

    if let Err(err) = eframe::run_native(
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
                ws_hub.clone(),
                theme,
                locale,
            )))
        }),
    ) {
        eprintln!("eframe error: {err:?}");
    }
    if !ephemeral {
        ipc::remove_port_file();
        ipc::release_instance_lock();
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
