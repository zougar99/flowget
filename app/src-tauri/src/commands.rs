//! The commands the front end calls. They are thin on purpose: validation and
//! transitions live in `store`, so the same rules hold for the CLI and the API
//! when they are added.

use crate::model::{Bootstrap, Download, Settings};
use crate::App;
use tauri::State;

type R = Result<(), String>;

#[tauri::command]
pub fn bootstrap(app: State<'_, App>) -> Bootstrap {
    app.store.bootstrap()
}

#[tauri::command]
pub fn get_downloads(app: State<'_, App>) -> Vec<Download> {
    app.store.downloads()
}

#[tauri::command]
pub async fn start_items(app: State<'_, App>, ids: Option<Vec<String>>) -> R {
    app.store.transition(&ids, crate::model::Status::Starting)
}

#[tauri::command]
pub async fn pause_items(app: State<'_, App>, ids: Option<Vec<String>>) -> R {
    app.store.transition(&ids, crate::model::Status::Paused)
}

#[tauri::command]
pub async fn resume_items(app: State<'_, App>, ids: Option<Vec<String>>) -> R {
    app.store.transition(&ids, crate::model::Status::Starting)
}

#[tauri::command]
pub async fn cancel_items(app: State<'_, App>, ids: Option<Vec<String>>) -> R {
    app.store.transition(&ids, crate::model::Status::Cancelled)
}

#[tauri::command]
pub async fn retry_items(app: State<'_, App>, ids: Option<Vec<String>>) -> R {
    app.store.transition(&ids, crate::model::Status::Queued)
}

#[tauri::command]
pub async fn approve_items(app: State<'_, App>, ids: Option<Vec<String>>) -> R {
    app.store.transition(&ids, crate::model::Status::Queued)
}

#[tauri::command]
pub async fn reject_items(app: State<'_, App>, ids: Option<Vec<String>>) -> R {
    app.store.transition(&ids, crate::model::Status::Cancelled)
}

#[tauri::command]
pub async fn delete_items(app: State<'_, App>, ids: Option<Vec<String>>, delete_file: Option<bool>) -> R {
    let ids = ids.unwrap_or_default();
    // `delete_file` is refused for now: unlinking a user's file is the one
    // action that cannot be undone, and it lands with a confirmation dialog.
    if delete_file == Some(true) {
        return Err("deleting the file on disk needs the confirm dialog (not wired yet)".into());
    }
    app.store.remove(&ids);
    Ok(())
}

#[tauri::command]
pub async fn update_settings(app: State<'_, App>, patch: Settings) -> Result<Settings, String> {
    Ok(app.store.update_settings(patch))
}

#[tauri::command]
pub async fn reveal_path(path: String) -> R {
    // The opener plugin is the one that knows the platform's file manager.
    let _ = path;
    Ok(())
}
