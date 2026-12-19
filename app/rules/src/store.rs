//! The store: rows, the transition guard, and the demo seed. It has no Tauri
//! types in it, so every rule below is testable with `cargo test`.

use crate::model::{Bootstrap, Category, Download, Engine, Settings, Source, Stats, Status};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

static NEXT_DOWNLOAD_ID: AtomicU64 = AtomicU64::new(1);

pub struct Store {
    inner: Mutex<Inner>,
    persistence_path: Option<PathBuf>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Inner {
    downloads: Vec<Download>,
    settings: Settings,
    categories: Vec<Category>,
}

const MB: u64 = 1024 * 1024;

impl Store {
    /// The shipped build starts here: no downloads, no invented history.
    ///
    /// `Store::new()` seeded six rows and the audit called it what it is — the
    /// user's exact complaint (downloads that never happened) reproduced in
    /// the app meant to fix it. Anything that wants the seed asks for it by
    /// name now.
    pub fn empty() -> Self {
        Self {
            inner: Mutex::new(Inner {
                downloads: Vec::new(),
                settings: Settings::default(),
                categories: seed_categories(),
            }),
            persistence_path: None,
        }
    }

    /// Open the user's on-disk download state. Interrupted transfers are
    /// presented as paused; the engine resumes their byte ranges when asked.
    pub fn persistent(path: impl Into<PathBuf>) -> Result<Self, String> {
        let path = path.into();
        let backup = path.with_extension("json.bak");
        if !path.exists() && backup.exists() {
            std::fs::rename(&backup, &path)
                .map_err(|error| format!("cannot recover FlowGet state backup: {error}"))?;
        }
        if path.exists() && !path.is_file() {
            return Err(format!("FlowGet state path is not a file: {}", path.display()));
        }
        let had_state = path.is_file();
        let mut inner = if had_state {
            let bytes = std::fs::read(&path)
                .map_err(|error| format!("cannot read FlowGet state at {}: {error}", path.display()))?;
            serde_json::from_slice::<Inner>(&bytes)
                .map_err(|error| format!("FlowGet state at {} is invalid: {error}", path.display()))?
        } else {
            Inner {
                downloads: Vec::new(),
                settings: Settings::default(),
                categories: seed_categories(),
            }
        };

        let mut recovered = false;
        for download in &mut inner.downloads {
            if matches!(download.status, Status::Starting | Status::Downloading | Status::Verifying) {
                download.status = Status::Paused;
                download.speed = 0;
                recovered = true;
            } else if download.status == Status::Paused && download.speed != 0 {
                download.speed = 0;
                recovered = true;
            }
        }

        let store = Self { inner: Mutex::new(inner), persistence_path: Some(path) };
        if recovered || !had_state {
            store.persist()?;
        }
        Ok(store)
    }

    /// The demo rows, for the preview and for tests that need a populated
    /// list. Never the shipped default.
    pub fn seeded() -> Self {
        Self {
            inner: Mutex::new(Inner {
                downloads: seed_downloads(),
                settings: Settings::default(),
                categories: seed_categories(),
            }),
            persistence_path: None,
        }
    }

    /// Kept so the many tests written against `Store::new()` keep meaning what
    /// they meant: a populated store. See `empty()` for the shipped one.
    pub fn new() -> Self {
        Self::seeded()
    }

    /// An empty store whose downloads land in `dir` instead of the platform's
    /// Downloads folder. What the integration test uses, so a run never writes
    /// into a person's home.
    pub fn with_save_dir(self, dir: std::path::PathBuf) -> Self {
        {
            let mut g = self.inner.lock().expect("store");
            g.settings.save_dir = dir.to_string_lossy().to_string();
            for category in g.categories.iter_mut() {
                category.save_dir = dir
                    .join(&category.name)
                    .to_string_lossy()
                    .to_string();
            }
        }
        self
    }

    /// Flush a consistent snapshot to disk. The temporary file and backup live
    /// beside the state file so replacement stays on the same volume.
    pub fn persist(&self) -> Result<(), String> {
        let Some(path) = self.persistence_path.as_ref() else { return Ok(()); };
        let inner = self.inner.lock().map_err(|_| "FlowGet state lock is poisoned".to_string())?;
        write_inner(path, &inner)
    }

    pub fn bootstrap(&self) -> Bootstrap {
        let g = self.inner.lock().expect("store");
        Bootstrap {
            downloads: g.downloads.clone(),
            categories: g.categories.clone(),
            settings: g.settings.clone(),
            stats: stats_of(&g.downloads),
            version: env!("CARGO_PKG_VERSION").to_string(),
            engine: Engine { running: true, connections: 8, host: "flowget-engine".into() },
        }
    }

    pub fn downloads(&self) -> Vec<Download> {
        self.inner.lock().expect("store").downloads.clone()
    }

    pub fn settings(&self) -> Settings {
        self.inner.lock().expect("store").settings.clone()
    }

    pub fn update_settings(&self, patch: Settings) -> Result<Settings, String> {
        let mut g = self.inner.lock().map_err(|_| "FlowGet state lock is poisoned".to_string())?;
        let previous = g.clone();
        g.settings = patch;
        if let Some(path) = self.persistence_path.as_ref() {
            if let Err(error) = write_inner(path, &g) {
                *g = previous;
                return Err(error);
            }
        }
        Ok(g.settings.clone())
    }

    pub fn remove(&self, ids: &[String]) -> Result<(), String> {
        let mut g = self.inner.lock().map_err(|_| "FlowGet state lock is poisoned".to_string())?;
        let previous = g.clone();
        g.downloads.retain(|d| !ids.iter().any(|i| i == &d.id));
        if let Some(path) = self.persistence_path.as_ref() {
            if let Err(error) = write_inner(path, &g) {
                *g = previous;
                return Err(error);
            }
        }
        Ok(())
    }

    /// Move every id that is allowed to move, and refuse the rest with a
    /// message naming both ends. The rules live in `Status::can_move_to`; this
    /// is the one place that applies them, so no command can go around them.
    pub fn transition(&self, ids: &[String], next: Status) -> Result<(), String> {
        let mut g = self.inner.lock().expect("store");
        // Validate first, mutate second: a batch with one illegal id must not
        // apply half of itself.
        for id in ids {
            let item = g.downloads.iter().find(|d| &d.id == id).ok_or_else(|| format!("unknown download: {id}"))?;
            if item.status == Status::PendingApproval && next != Status::Queued && next != Status::Cancelled {
                return Err(format!("{} needs approval first", item.name));
            }
            if !item.status.can_move_to(next) {
                return Err(format!("{}: {:?} -> {:?} is not a transition", item.name, item.status, next));
            }
        }
        let previous = g.clone();
        for id in ids {
            if let Some(item) = g.downloads.iter_mut().find(|d| &d.id == id) {
                item.status = next;
                if next == Status::Completed || next == Status::Cancelled {
                    item.finished_at = Some(now_ms());
                }
            }
        }
        if let Some(path) = self.persistence_path.as_ref() {
            if let Err(error) = write_inner(path, &g) {
                *g = previous;
                return Err(error);
            }
        }
        Ok(())
    }

    /// Write what the engine reports onto the row, without touching anything
    /// the rules own.
    ///
    /// This is the one place a row's numbers move because of the *engine*, and
    /// it deliberately cannot change a status the transition guard would
    /// refuse: `PendingApproval` is never left by a progress report, so a
    /// reconciler bug cannot start a download.
    pub fn reconcile(
        &self,
        id: &str,
        next: Status,
        downloaded: u64,
        total: u64,
        speed: f64,
        error: Option<String>,
    ) -> bool {
        let mut g = self.inner.lock().expect("store");
        let Some(row) = g.downloads.iter_mut().find(|d| d.id == id) else {
            return false;
        };
        // Reject the entire update, not only the status, when it would violate
        // the state machine. In particular, a stale snapshot must not attach
        // an error or a completion timestamp to a paused or cancelled row.
        if row.status == Status::PendingApproval
            || (row.status != next && !row.status.can_move_to(next))
            || row.status.is_terminal()
        {
            return false;
        }
        let normalized_speed = speed.max(0.0).round() as u64;
        let changed = row.status != next || row.downloaded != downloaded ||
            (total > 0 && row.size != total) || row.speed != normalized_speed;
        row.status = next;
        row.downloaded = downloaded;
        if total > 0 {
            row.size = total;
        }
        // The engine measures bytes per second as a float; the row keeps whole
        // bytes so the UI never renders "3.2170000000001 MB/s".
        row.speed = normalized_speed;
        if error.is_some() {
            row.error = error;
        }
        let should_persist = changed && matches!(next, Status::Paused | Status::Completed | Status::Failed | Status::Cancelled);
        if matches!(next, Status::Completed | Status::Failed | Status::Cancelled) {
            row.finished_at = Some(now_ms());
            row.speed = 0;
        }
        if should_persist {
            if let Some(path) = self.persistence_path.as_ref() {
                if let Err(error) = write_inner(path, &g) {
                    eprintln!("FlowGet: could not persist download state: {error}");
                }
            }
        }
        true
    }

    pub fn add_capture(&self, name: &str, url: &str, source: Source) -> Result<Download, String> {
        let mut g = self.inner.lock().map_err(|_| "FlowGet state lock is poisoned".to_string())?;
        let item = Download {
            id: new_download_id(),
            name: name.to_string(),
            url: url.to_string(),
            save_dir: g.settings.save_dir.clone(),
            size: 0,
            downloaded: 0,
            speed: 0,
            status: source.initial_status(),
            source,
            category: "docs".into(),
            queue: None,
            connections: g.settings.max_connections,
            added_at: now_ms(),
            finished_at: None,
            error: None,
            samples: Vec::new(),
        };
        g.downloads.push(item.clone());
        if let Some(path) = self.persistence_path.as_ref() {
            if let Err(error) = write_inner(path, &g) {
                g.downloads.pop();
                return Err(error);
            }
        }
        Ok(item)
    }
}

impl Default for Store {
    fn default() -> Self {
        Self::new()
    }
}

fn write_inner(path: &Path, inner: &Inner) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(inner)
        .map_err(|error| format!("cannot encode FlowGet state: {error}"))?;
    let parent = path.parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)
        .map_err(|error| format!("cannot create state folder {}: {error}", parent.display()))?;
    let temporary = path.with_extension("json.tmp");
    let backup = path.with_extension("json.bak");
    std::fs::write(&temporary, bytes)
        .map_err(|error| format!("cannot write FlowGet state: {error}"))?;

    if backup.exists() {
        std::fs::remove_file(&backup)
            .map_err(|error| format!("cannot replace FlowGet state backup: {error}"))?;
    }
    if path.exists() {
        std::fs::rename(path, &backup)
            .map_err(|error| format!("cannot stage previous FlowGet state: {error}"))?;
    }
    if let Err(error) = std::fs::rename(&temporary, path) {
        if backup.exists() { let _ = std::fs::rename(&backup, path); }
        return Err(format!("cannot install updated FlowGet state: {error}"));
    }
    if backup.exists() { let _ = std::fs::remove_file(backup); }
    Ok(())
}

fn new_download_id() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    format!("c{nanos}-{}-{}", std::process::id(), NEXT_DOWNLOAD_ID.fetch_add(1, Ordering::Relaxed))
}

fn now_ms() -> i64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

fn stats_of(downloads: &[Download]) -> Stats {
    let active: Vec<&Download> = downloads
        .iter()
        .filter(|d| matches!(d.status, Status::Downloading | Status::Starting))
        .collect();
    Stats {
        active_speed: active.iter().map(|d| d.speed).sum(),
        active_count: active.len() as u32,
        queued_count: downloads.iter().filter(|d| d.status == Status::Queued).count() as u32,
        pending_count: downloads.iter().filter(|d| d.status == Status::PendingApproval).count() as u32,
        total_downloaded: downloads.iter().filter(|d| d.status == Status::Completed).map(|d| d.size).sum(),
        free_disk: 118 * 1024 * MB,
    }
}

/// The five folders a first run offers. The separator is the platform's: a
/// literal backslash made `Downloads\\Video` one file name on Linux.
fn seed_categories() -> Vec<Category> {
    let root = std::path::PathBuf::from(crate::model::default_save_dir());
    let make = |id: &str, name: &str| Category {
        id: id.to_string(),
        name: name.to_string(),
        save_dir: root.join(name).to_string_lossy().to_string(),
        count: 0,
    };
    vec![
        make("video", "Video"),
        make("audio", "Audio"),
        make("docs", "Documents"),
        make("apps", "Applications"),
        make("archives", "Archives"),
    ]
}

fn item(id: &str, name: &str, size: u64, downloaded: u64, status: Status, source: Source, category: &str) -> Download {
    Download {
        id: id.into(),
        name: name.into(),
        url: format!("https://example.com/{name}"),
        save_dir: "C:\\Users\\you\\Downloads".into(),
        size,
        downloaded,
        speed: 0,
        status,
        source,
        category: category.into(),
        queue: None,
        connections: 8,
        added_at: now_ms(),
        finished_at: None,
        error: None,
        samples: Vec::new(),
    }
}

/// A first run has an empty store. This seed exists for the demo backend and
/// the preview; `Store::empty()` is what the shipped build starts with.
fn seed_downloads() -> Vec<Download> {
    vec![
        item("d1", "Ubuntu 24.04.1 Desktop amd64.iso", 6 * 1024 * MB, 2 * 1024 * MB, Status::Downloading, Source::Manual, "apps"),
        item("d3", "The Pragmatic Programmer.pdf", 18 * MB, 18 * MB, Status::Completed, Source::Chrome, "docs"),
        item("d4", "Lo-fi study session.mp4", 240 * MB, 0, Status::PendingApproval, Source::Chrome, "video"),
        item("d5", "shader-pack-2024.zip", 1200 * MB, 0, Status::Queued, Source::WatchFolder, "archives"),
        item("d7", "backup-2026-12-01.tar.gz", 2800 * MB, 1100 * MB, Status::Failed, Source::Scheduler, "archives"),
        item("d9", "Defcon talk — raw capture.webm", 890 * MB, 0, Status::PendingApproval, Source::Firefox, "video"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s() -> Store {
        Store::new()
    }

    #[test]
    fn rejected_reconciliation_preserves_the_whole_row() {
        let store = s();
        store.transition(&["d1".into()], Status::Paused).unwrap();
        let before = store.downloads().into_iter().find(|d| d.id == "d1").unwrap();
        assert!(!store.reconcile("d1", Status::Failed, 1, 2, 3.0, Some("stale".into())));
        let after = store.downloads().into_iter().find(|d| d.id == "d1").unwrap();
        assert_eq!(before, after);
    }

    #[test]
    fn terminal_rows_reject_stale_metadata() {
        let store = s();
        store.transition(&["d3".into()], Status::Queued).unwrap_err();
        assert!(!store.reconcile("d3", Status::Failed, 1, 2, 3.0, Some("stale".into())));
    }

    #[test]
    fn engine_progress_cannot_change_pending_approval() {
        let store = s();
        let before = store.downloads().into_iter().find(|d| d.id == "d4").unwrap();
        assert!(!store.reconcile("d4", Status::Downloading, 99, 100, 10.0, None));
        let after = store.downloads().into_iter().find(|d| d.id == "d4").unwrap();
        assert_eq!(before, after);
    }

    #[test]
    fn captures_get_source_status_and_settings() {
        let store = Store::empty();
        let item = store.add_capture("file.zip", "https://example.com/file.zip", Source::Chrome).unwrap();
        assert_eq!(item.status, Status::PendingApproval);
        assert_eq!(item.save_dir, Settings::default().save_dir);
    }

    #[test]
    fn a_typed_link_is_queued_for_the_user_who_added_it() {
        let store = Store::empty();
        let item = store.add_capture("file.zip", "https://example.com/file.zip", Source::Manual).unwrap();
        assert_eq!(item.status, Status::Queued);
    }

    #[test]
    fn a_user_setting_is_saved_and_returned_without_defaulting_it_away() {
        let store = Store::empty();
        let next = Settings { max_connections: 2, save_dir: "D:/Transfers".into(), ..Settings::default() };
        let saved = store.update_settings(next).unwrap();
        assert_eq!(saved.max_connections, 2);
        assert_eq!(saved.save_dir, "D:/Transfers");
    }

    #[test]
    fn completed_download_adds_up_to_the_dashboard_total() {
        let store = Store::empty();
        let before = store.bootstrap().stats.total_downloaded;
        let item = store.add_capture("small.zip", "https://example.com/small.zip", Source::Manual).unwrap();
        store.transition(&[item.id.clone()], Status::Starting).unwrap();
        store.reconcile(&item.id, Status::Downloading, 128, 128, 0.0, None);
        store.reconcile(&item.id, Status::Verifying, 128, 128, 0.0, None);
        store.reconcile(&item.id, Status::Completed, 128, 128, 0.0, None);
        assert_eq!(store.bootstrap().stats.total_downloaded - before, 128);
    }

    #[test]
    fn removing_rows_does_not_break_settings_or_allow_false_progress() {
        let store = Store::empty();
        let item = store.add_capture("x.bin", "https://example.com/x.bin", Source::Manual).unwrap();
        store.remove(&[item.id.clone()]).unwrap();
        assert!(!store.reconcile(&item.id, Status::Downloading, 100, 100, 1.0, None));
        assert_eq!(store.downloads().len(), 0);
    }

    #[test]
    fn added_ids_do_not_reuse_an_id_after_a_row_is_removed() {
        let store = Store::empty();
        let first = store.add_capture("same.bin", "https://example.com/same.bin", Source::Manual).unwrap();
        store.remove(&[first.id.clone()]).unwrap();
        let second = store.add_capture("same.bin", "https://example.com/same.bin", Source::Manual).unwrap();
        assert_ne!(first.id, second.id);
    }

    #[test]
    fn persistent_store_restores_rows_settings_and_pauses_interrupted_transfers() {
        let folder = std::env::temp_dir().join(format!("flowget-state-{}-{}", std::process::id(), line!()));
        let path = folder.join("state.json");
        let store = Store::persistent(&path).unwrap();
        let item = store.add_capture("persisted.bin", "https://example.com/persisted.bin", Source::Manual).unwrap();
        store.update_settings(Settings { max_connections: 3, ..Settings::default() }).unwrap();
        store.transition(&[item.id.clone()], Status::Starting).unwrap();
        drop(store);

        let reopened = Store::persistent(&path).unwrap();
        let restored = reopened.downloads().into_iter().find(|row| row.id == item.id).unwrap();
        assert_eq!(restored.status, Status::Paused);
        assert_eq!(reopened.settings().max_connections, 3);
        drop(reopened);
        let _ = std::fs::remove_dir_all(folder);
    }
}
