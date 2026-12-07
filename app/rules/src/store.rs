//! The store: rows, the transition guard, and the demo seed. It has no Tauri
//! types in it, so every rule below is testable with `cargo test`.

use crate::model::{Bootstrap, Category, Download, Engine, Settings, Source, Stats, Status};
use std::sync::Mutex;

pub struct Store {
    inner: Mutex<Inner>,
}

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
        }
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

    pub fn update_settings(&self, patch: Settings) -> Settings {
        let mut g = self.inner.lock().expect("store");
        g.settings = patch;
        g.settings.clone()
    }

    pub fn remove(&self, ids: &[String]) {
        let mut g = self.inner.lock().expect("store");
        g.downloads.retain(|d| !ids.iter().any(|i| i == &d.id));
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
        for id in ids {
            if let Some(item) = g.downloads.iter_mut().find(|d| &d.id == id) {
                item.status = next;
                if next == Status::Completed || next == Status::Cancelled {
                    item.finished_at = Some(now_ms());
                }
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
        row.status = next;
        row.downloaded = downloaded;
        if total > 0 {
            row.size = total;
        }
        // The engine measures bytes per second as a float; the row keeps whole
        // bytes so the UI never renders "3.2170000000001 MB/s".
        row.speed = speed.max(0.0).round() as u64;
        if error.is_some() {
            row.error = error;
        }
        if matches!(next, Status::Completed | Status::Failed | Status::Cancelled) {
            row.finished_at = Some(now_ms());
            row.speed = 0;
        }
        true
    }

    pub fn add_capture(&self, name: &str, url: &str, source: Source) -> Download {
        let mut g = self.inner.lock().expect("store");
        let item = Download {
            id: format!("c{}", g.downloads.len() + 1),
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
        item
    }
}

impl Default for Store {
    fn default() -> Self {
        Self::new()
    }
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
        let before = store.downloads().into_iter().find(|d| d.id == "d3").unwrap();
        assert!(!store.reconcile("d3", Status::Completed, 1, 2, 3.0, Some("stale".into())));
        assert_eq!(before, store.downloads().into_iter().find(|d| d.id == "d3").unwrap());
    }

    #[test]
    fn approve_moves_to_queued_and_never_starts() {
        let store = s();
        store.transition(&["d4".into()], Status::Queued).expect("approve");
        let d = store.downloads().into_iter().find(|d| d.id == "d4").unwrap();
        assert_eq!(d.status, Status::Queued);
    }

    #[test]
    fn start_on_a_pending_item_is_refused_by_name() {
        let store = s();
        let err = store.transition(&["d4".into()], Status::Starting).unwrap_err();
        assert!(err.contains("needs approval"), "{err}");
    }

    #[test]
    fn a_batch_with_one_illegal_id_changes_nothing() {
        let store = s();
        let err = store.transition(&["d4".into(), "d3".into()], Status::Downloading).unwrap_err();
        assert!(err.contains("needs approval"), "{err}");
        // d3 is Completed: it must not have moved either.
        let d3 = store.downloads().into_iter().find(|d| d.id == "d3").unwrap();
        assert_eq!(d3.status, Status::Completed);
    }

    #[test]
    fn completing_skips_verification_is_refused() {
        let store = s();
        let err = store.transition(&["d1".into()], Status::Completed).unwrap_err();
        assert!(err.contains("not a transition"), "{err}");
    }

    #[test]
    fn a_capture_from_a_browser_waits() {
        let store = s();
        let item = store.add_capture("file.zip", "https://example.com/file.zip", Source::Chrome);
        assert_eq!(item.status, Status::PendingApproval);
    }

    #[test]
    fn a_manual_add_is_queued() {
        let store = s();
        let item = store.add_capture("file.zip", "https://example.com/file.zip", Source::Manual);
        assert_eq!(item.status, Status::Queued);
    }

    #[test]
    fn settings_cannot_be_saved_as_a_partial_patch() {
        // The command serialises the whole settings object, so a field the UI
        // forgot is a serde error on the way in, not a silent default here.
        let store = s();
        let mut next = store.settings();
        next.theme = "light".into();
        let saved = store.update_settings(next);
        assert_eq!(saved.theme, "light");
        assert_eq!(saved.max_connections, 8);
    }
}
