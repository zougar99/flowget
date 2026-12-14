//! The commands Tauri registers. Each one is a wrapper: it names the arguments
//! the front end sends and defers to `commands_api`, which takes `&App` and can
//! therefore be called by a test without a webview.
//!
//! Before this split every command carried `#[tauri::command]` and took
//! `State<'_, App>`, so the only way to exercise the application's own path was
//! to start a window. That is why 218 tests could pass while the desktop build
//! could not download a file.

use flowget_rules::model::{Bootstrap, Download, Settings};
use crate::commands_api;
use crate::App;
use tauri::State;

type R = Result<(), String>;

#[tauri::command]
pub fn bootstrap(app: State<'_, App>) -> Bootstrap {
    commands_api::bootstrap(&app)
}

#[tauri::command]
pub fn get_downloads(app: State<'_, App>) -> Vec<Download> {
    commands_api::get_downloads(&app)
}

#[tauri::command]
pub async fn start_items(app: State<'_, App>, ids: Vec<String>) -> R {
    commands_api::start(&app, &ids)
}

#[tauri::command]
pub async fn pause_items(app: State<'_, App>, ids: Vec<String>) -> R {
    commands_api::pause(&app, &ids)
}

#[tauri::command]
pub async fn resume_items(app: State<'_, App>, ids: Vec<String>) -> R {
    commands_api::resume(&app, &ids)
}

#[tauri::command]
pub async fn cancel_items(app: State<'_, App>, ids: Vec<String>) -> R {
    commands_api::cancel(&app, &ids)
}

#[tauri::command]
pub async fn retry_items(app: State<'_, App>, ids: Vec<String>) -> R {
    commands_api::retry(&app, &ids)
}

#[tauri::command]
pub async fn approve_items(app: State<'_, App>, ids: Vec<String>) -> R {
    commands_api::approve(&app, &ids)
}

#[tauri::command]
pub async fn reject_items(app: State<'_, App>, ids: Vec<String>) -> R {
    commands_api::reject(&app, &ids)
}

#[tauri::command]
pub async fn delete_items(app: State<'_, App>, ids: Vec<String>, delete_file: Option<bool>) -> R {
    commands_api::delete(&app, &ids, delete_file)
}

#[tauri::command]
pub async fn update_settings(app: State<'_, App>, patch: Settings) -> Result<Settings, String> {
    commands_api::update_settings(&app, patch)
}

#[tauri::command]
pub async fn reveal_path(app: State<'_, App>, path: String) -> R {
    commands_api::reveal_path(&app, path)
}

/// A URL the user typed, or a source that captured one.
#[tauri::command]
pub async fn add_download(
    app: State<'_, App>,
    url: String,
    source: Option<String>,
    name: Option<String>,
) -> Result<Download, String> {
    let source = match source.as_deref() {
        Some("chrome") => flowget_rules::model::Source::Chrome,
        Some("firefox") => flowget_rules::model::Source::Firefox,
        Some("watchFolder") => flowget_rules::model::Source::WatchFolder,
        Some("scheduler") => flowget_rules::model::Source::Scheduler,
        Some("cli") => flowget_rules::model::Source::Cli,
        Some("api") => flowget_rules::model::Source::Api,
        Some("recovery") => flowget_rules::model::Source::Recovery,
        _ => flowget_rules::model::Source::Manual,
    };
    commands_api::add_download(&app, &url, source, name)
}
