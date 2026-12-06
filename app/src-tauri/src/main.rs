// Prevents a console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    flowget_desktop::builder()
        .run(tauri::generate_context!())
        .expect("the FlowGet window failed to start");
}
