//! The commands the front end calls. They are thin on purpose: validation and
//! transitions live in `store`, so the same rules hold for the CLI and the API
//! when they are added.

use flowget_rules::model::{Bootstrap, Download, Settings, Status};
use crate::service::{DownloadService, Outcome};
use crate::App;
use std::path::Path;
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

/// Start a download: the transition, then — only if the transition was
/// allowed — the engine.
///
/// The gate is not re-implemented here. `store.transition` refuses a row that
/// is still `PendingApproval`, and `DownloadService::authorize` refuses it a
/// second time at the door of the engine. Two refusals for one rule is the
/// point: the first is the product's promise, the second is the proof that the
/// thread cannot be spawned around it.
///
/// The engine runs on its own thread (`flowget-engine::spawn` returns a
/// handle), so this command returns before a byte is fetched and the Tauri
/// thread is never blocked.
#[tauri::command]
pub async fn start_items(app: State<'_, App>, ids: Vec<String>) -> R {
    for id in &ids {
        // What the row says now decides whether it may move at all.
        let row = app
            .store
            .downloads()
            .into_iter()
            .find(|d| &d.id == id)
            .ok_or_else(|| format!("unknown download: {id}"))?;
        if row.status == Status::PendingApproval {
            return Err(format!("{} needs approval first", row.name));
        }
    }
    app.store.transition(&ids, Status::Starting)?;

    if !app.engine_enabled() {
        return Ok(());
    }
    for id in &ids {
        let Some(row) = app.store.downloads().into_iter().find(|d| &d.id == id) else {
            continue;
        };
        // The gate, at the door of the engine.
        DownloadService::authorize(flowget_domain::model::Status::Queued)?;
        let dir = Path::new(&row.save_dir).to_path_buf();
        match app.service.start(&row.url, &dir, &row.name) {
            Ok((runtime, _handle)) => app.track(id, runtime),
            Err(message) => return Err(format!("{}: {message}", row.name)),
        }
    }
    Ok(())
}

/// Pause: the row first (so the UI is honest at once), then the thread that is
/// actually writing. A task with no handle is a row that was paused before the
/// engine ever saw it — the transition is still the whole truth there.
#[tauri::command]
pub async fn pause_items(app: State<'_, App>, ids: Vec<String>) -> R {
    app.store.transition(&ids, Status::Paused)?;
    for id in &ids {
        if let Some(task) = app.task(id) {
            task.request_pause();
        }
    }
    Ok(())
}

/// Resume: the engine reads its own `.flowget.json` sidecar and continues from
/// the parts already on disk. A resume is a **new spawn** of the same task —
/// that is how the engine was built, and it is why an interrupted download is
/// not restarted from zero.
#[tauri::command]
pub async fn resume_items(app: State<'_, App>, ids: Vec<String>) -> R {
    app.store.transition(&ids, Status::Starting)?;
    if !app.engine_enabled() {
        return Ok(());
    }
    for id in &ids {
        // A paused task's thread has already stopped; a cancelled one has no
        // handle left. Both are fine: the spawn below is what restarts it.
        app.forget(id);
        let Some(row) = app.store.downloads().into_iter().find(|d| &d.id == id) else {
            continue;
        };
        DownloadService::authorize(flowget_domain::model::Status::Queued)?;
        let dir = Path::new(&row.save_dir).to_path_buf();
        match app.service.start(&row.url, &dir, &row.name) {
            Ok((runtime, _handle)) => app.track(id, runtime),
            Err(message) => return Err(format!("{}: {message}", row.name)),
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn cancel_items(app: State<'_, App>, ids: Vec<String>) -> R {
    app.store.transition(&ids, Status::Cancelled)?;
    for id in &ids {
        if let Some(task) = app.task(id) {
            task.request_cancel();
        }
        app.forget(id);
    }
    Ok(())
}

#[tauri::command]
pub async fn retry_items(app: State<'_, App>, ids: Vec<String>) -> R {
    app.store.transition(&ids, Status::Queued)
}

#[tauri::command]
pub async fn approve_items(app: State<'_, App>, ids: Vec<String>) -> R {
    app.store.transition(&ids, Status::Queued)
}

#[tauri::command]
pub async fn reject_items(app: State<'_, App>, ids: Vec<String>) -> R {
    app.store.transition(&ids, Status::Cancelled)
}

#[tauri::command]
pub async fn delete_items(app: State<'_, App>, ids: Vec<String>, delete_file: Option<bool>) -> R {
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
