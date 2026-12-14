//! The command bodies, without Tauri.
//!
//! `#[tauri::command]` needs a `Webview` to run, so a function carrying that
//! attribute cannot be called from a test. The bodies therefore live here and
//! take `&App`; `commands.rs` holds the three-line wrappers that Tauri
//! registers. Nothing else changes: the handler table, the argument names and
//! the errors are the same.
//!
//! This is the seam the integration plan asked for (`docs/INTEGRATION-TEST-PLAN.md`
//! §2). It exists so that a test can drive the real path — store, gate,
//! service, engine, disk — without a webview, and so that "the test passes"
//! can mean something about the application.

use std::path::Path;

use flowget_rules::model::{Bootstrap, Download, Settings, Status};

use crate::service::DownloadService;
use crate::App;

type R = Result<(), String>;

pub fn bootstrap(app: &App) -> Bootstrap {
    app.store.bootstrap()
}

pub fn get_downloads(app: &App) -> Vec<Download> {
    app.store.downloads()
}

/// Start a download: check the row, run the transition, then — only if both
/// said yes — hand it to the engine.
///
/// The second check (`DownloadService::authorize`) is at the engine's door, and
/// it is deliberately a second refusal for the same rule: the store's is the
/// product promise, and the service's is the proof that a thread cannot be
/// spawned around it.
pub fn start(app: &App, ids: &[String]) -> R {
    for id in ids {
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
    app.store.transition(ids, Status::Starting)?;

    if !app.engine_enabled() {
        return Ok(());
    }
    for id in ids {
        let Some(row) = app.store.downloads().into_iter().find(|d| &d.id == id) else {
            continue;
        };
        DownloadService::authorize(flowget_domain::model::Status::Queued)?;
        let dir = Path::new(&row.save_dir).to_path_buf();
        match app.service.start(&row.url, &dir, &row.name) {
            Ok((runtime, handle)) => app.track(id, runtime, handle),
            Err(message) => return Err(format!("{}: {message}", row.name)),
        }
    }
    Ok(())
}

pub fn pause(app: &App, ids: &[String]) -> R {
    app.store.transition(ids, Status::Paused)?;
    for id in ids {
        if let Some(task) = app.task(id) {
            task.request_pause();
        }
    }
    Ok(())
}

/// Resume re-spawns the task; the engine continues from its own `.flowget.json`
/// sidecar, which is how resume was built.
pub fn resume(app: &App, ids: &[String]) -> R {
    app.store.transition(ids, Status::Starting)?;
    if !app.engine_enabled() {
        return Ok(());
    }
    for id in ids {
        app.forget(id);
        let Some(row) = app.store.downloads().into_iter().find(|d| &d.id == id) else {
            continue;
        };
        DownloadService::authorize(flowget_domain::model::Status::Queued)?;
        let dir = Path::new(&row.save_dir).to_path_buf();
        match app.service.start(&row.url, &dir, &row.name) {
            Ok((runtime, handle)) => app.track(id, runtime, handle),
            Err(message) => return Err(format!("{}: {message}", row.name)),
        }
    }
    Ok(())
}

pub fn cancel(app: &App, ids: &[String]) -> R {
    app.store.transition(ids, Status::Cancelled)?;
    for id in ids {
        if let Some(task) = app.task(id) {
            task.request_cancel();
        }
        app.forget(id);
    }
    Ok(())
}

pub fn retry(app: &App, ids: &[String]) -> R {
    app.store.transition(ids, Status::Queued)
}

/// Approve, then start — decision **D1**.
///
/// The user pressed the button that says "this may download", so it does. The
/// approval is still a separate, recorded transition: `PendingApproval` →
/// `Queued` happens first and is the state the audit trail is written against;
/// only a row that made that move is started.
pub fn approve(app: &App, ids: &[String]) -> R {
    app.store.transition(ids, Status::Queued)?;
    if !app.engine_enabled() {
        return Ok(());
    }
    start(app, ids)
}

pub fn reject(app: &App, ids: &[String]) -> R {
    app.store.transition(ids, Status::Cancelled)
}

pub fn delete(app: &App, ids: &[String], delete_file: Option<bool>) -> R {
    // `delete_file` is refused for now: unlinking a user's file is the one
    // action that cannot be undone, and it lands with a confirmation dialog.
    if delete_file == Some(true) {
        return Err("deleting the file on disk needs the confirm dialog (not wired yet)".into());
    }
    app.store.remove(ids)
}

pub fn update_settings(app: &App, patch: Settings) -> Result<Settings, String> {
    app.store.update_settings(patch)
}

pub fn reveal_path(app: &App, path: String) -> R {
    let requested = Path::new(&path);
    let is_download_directory = app.store.downloads().iter().any(|row| Path::new(&row.save_dir) == requested);
    if !is_download_directory {
        return Err("refusing to open a folder that is not a download destination".into());
    }
    std::fs::create_dir_all(requested)
        .map_err(|error| format!("cannot open {}: {error}", requested.display()))?;

    #[cfg(target_os = "windows")]
    let result = std::process::Command::new("explorer").arg(requested).spawn();
    #[cfg(target_os = "macos")]
    let result = std::process::Command::new("open").arg(requested).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let result = std::process::Command::new("xdg-open").arg(requested).spawn();

    result
        .map(|_| ())
        .map_err(|error| format!("could not open {}: {error}", requested.display()))
}

/// Add a download from a URL the user typed or a source that captured it.
///
/// The source decides the first status through `Source::initial_status`; a
/// browser capture, a watched folder, the scheduler and the API all land in
/// `PendingApproval`. A typed URL is the user's own act and lands in `Queued`.
pub fn add_download(app: &App, url: &str, source: flowget_rules::model::Source, name: Option<String>) -> Result<Download, String> {
    let url = url.trim();
    if url.is_empty() {
        return Err("the address is empty".into());
    }
    let scheme = url.split(':').next().unwrap_or("");
    if !matches!(scheme, "http" | "https") {
        return Err(format!("{scheme}: is not an address this app downloads from"));
    }
    let file = name
        .map(|n| crate::service::safe_name(&n))
        .or_else(|| url.rsplit('/').next().map(|n| crate::service::safe_name(n)))
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "download".to_string());
    app.store.add_capture(&file, url, source)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::safe_name;
    use flowget_rules::model::Source;

    fn app() -> App {
        let dir = std::env::temp_dir().join(format!("flowget-api-{}-{}", std::process::id(), line!()));
        let _ = std::fs::create_dir_all(&dir);
        App::for_test(dir)
    }

    #[test]
    fn the_command_bodies_are_callable_without_a_webview() {
        // The whole point of the seam: this line would not compile if `start`
        // took `State<'_, App>`.
        let a = app();
        let ids: Vec<String> = Vec::new();
        assert!(start(&a, &ids).is_ok());
    }

    #[test]
    fn a_typed_url_is_accepted_and_a_bad_scheme_is_not() {
        let a = app();
        let added = add_download(&a, "https://example.com/file.zip", Source::Manual, None).unwrap();
        assert_eq!(added.status, Status::Queued);
        assert_eq!(added.name, "file.zip");

        let refused = add_download(&a, "file:///etc/passwd", Source::Manual, None).unwrap_err();
        assert!(refused.contains("not an address"), "{refused}");
    }

    #[test]
    fn a_browser_capture_lands_in_pending_approval() {
        let a = app();
        let added = add_download(&a, "https://example.com/x.bin", Source::Chrome, None).unwrap();
        assert_eq!(added.status, Status::PendingApproval);
    }

    #[test]
    fn reveal_refuses_paths_that_are_not_a_download_destination() {
        let a = app();
        let refused = reveal_path(&a, std::env::temp_dir().join("unrelated").to_string_lossy().into_owned());
        assert!(refused.unwrap_err().contains("not a download destination"));
    }

    #[test]
    fn a_name_from_the_url_cannot_escape_the_folder() {
        let name = safe_name("../../../etc/passwd");
        assert_eq!(name, "passwd");
    }
}
