//! The shapes the front end reads, and the state machine that decides which
//! ones it may see. Plain data: no Tauri, no window, no clock.

use serde::{Deserialize, Serialize};

/// Every state a download can be in. `PendingApproval` has no automatic exit:
/// it leaves only through an approve or a reject. That rule is the reason the
/// browser integration is safe, and it is enforced in [`Status::can_move_to`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    PendingApproval,
    Queued,
    Starting,
    Downloading,
    Paused,
    Verifying,
    Completed,
    Failed,
    Cancelled,
}

impl Status {
    /// The transitions a backend may perform. Everything not listed is refused
    /// with a message that names both ends, so a bug reports itself instead of
    /// corrupting a row.
    pub fn can_move_to(self, next: Status) -> bool {
        use Status::*;
        match (self, next) {
            // A capture waits for a person. Approve -> Queued, reject -> Cancelled.
            (PendingApproval, Queued) | (PendingApproval, Cancelled) => true,
            // A queue hands a slot to a job, and a job can be pulled back.
            (Queued, Starting) | (Queued, Cancelled) | (Queued, Paused) => true,
            (Starting, Downloading) | (Starting, Paused) | (Starting, Failed) | (Starting, Cancelled) => true,
            (Downloading, Paused) | (Downloading, Verifying) | (Downloading, Failed) | (Downloading, Cancelled) => true,
            (Paused, Starting) | (Paused, Cancelled) | (Paused, Queued) => true,
            (Verifying, Completed) | (Verifying, Failed) | (Verifying, Paused) => true,
            // A failure can be retried; a cancel is final for that item.
            (Failed, Queued) | (Failed, Starting) => true,
            _ => false,
        }
    }

    pub fn is_terminal(self) -> bool {
        matches!(self, Status::Completed | Status::Cancelled)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Source {
    Manual,
    Chrome,
    Firefox,
    WatchFolder,
    Scheduler,
    Cli,
    Api,
    Recovery,
}

impl Source {
    /// Where a new item begins. A capture from a browser, a watched folder or
    /// the scheduler is never allowed to start on its own.
    pub fn initial_status(self) -> Status {
        match self {
            Source::Manual | Source::Cli => Status::Queued,
            Source::Chrome | Source::Firefox | Source::WatchFolder | Source::Scheduler | Source::Api | Source::Recovery => {
                Status::PendingApproval
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Download {
    pub id: String,
    pub name: String,
    pub url: String,
    pub save_dir: String,
    pub size: u64,
    pub downloaded: u64,
    pub speed: u64,
    pub status: Status,
    pub source: Source,
    pub category: String,
    pub queue: Option<String>,
    pub connections: u32,
    pub added_at: i64,
    pub finished_at: Option<i64>,
    pub error: Option<String>,
    pub samples: Vec<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Category {
    pub id: String,
    pub name: String,
    pub save_dir: String,
    pub count: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub theme: String,
    pub accent: String,
    pub density: String,
    pub max_connections: u32,
    pub global_speed_limit: u64,
    pub locale: String,
    pub auto_start: bool,
    pub capture_links: bool,
    pub capture_media: bool,
    pub require_approval: bool,
    /// Where a download is saved when the row does not name a folder. Before
    /// B2 this did not exist and every row carried a hard-coded
    /// `C:\Users\you\Downloads`, which is not a path on anyone's machine.
    #[serde(default)]
    pub save_dir: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: "dark".into(),
            accent: "violet".into(),
            density: "comfortable".into(),
            max_connections: 8,
            global_speed_limit: 0,
            locale: "en".into(),
            auto_start: true,
            capture_links: true,
            capture_media: true,
            // The safe default, and the one the whole browser policy exists for.
            require_approval: true,
            save_dir: default_save_dir(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    pub active_speed: u64,
    pub active_count: u32,
    pub queued_count: u32,
    pub pending_count: u32,
    pub total_downloaded: u64,
    pub free_disk: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Engine {
    pub running: bool,
    pub connections: u32,
    pub host: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Bootstrap {
    pub downloads: Vec<Download>,
    pub categories: Vec<Category>,
    pub settings: Settings,
    pub stats: Stats,
    pub version: String,
    pub engine: Engine,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_approval_has_exactly_two_exits() {
        let mut exits = Vec::new();
        for next in [
            Status::Queued,
            Status::Starting,
            Status::Downloading,
            Status::Paused,
            Status::Verifying,
            Status::Completed,
            Status::Failed,
            Status::Cancelled,
            Status::PendingApproval,
        ] {
            if Status::PendingApproval.can_move_to(next) {
                exits.push(next);
            }
        }
        assert_eq!(exits, vec![Status::Queued, Status::Cancelled]);
    }

    #[test]
    fn nothing_skips_verification() {
        assert!(!Status::Downloading.can_move_to(Status::Completed));
        assert!(Status::Downloading.can_move_to(Status::Verifying));
        assert!(Status::Verifying.can_move_to(Status::Completed));
    }

    #[test]
    fn a_terminal_item_moves_nowhere() {
        for s in [Status::Completed, Status::Cancelled] {
            for next in [
                Status::PendingApproval,
                Status::Queued,
                Status::Starting,
                Status::Downloading,
                Status::Paused,
                Status::Verifying,
                Status::Completed,
                Status::Failed,
                Status::Cancelled,
            ] {
                assert!(!s.can_move_to(next), "{s:?} moved to {next:?}");
            }
        }
    }

    #[test]
    fn every_automatic_source_needs_a_person_first() {
        for s in [Source::Chrome, Source::Firefox, Source::WatchFolder, Source::Scheduler, Source::Api, Source::Recovery] {
            assert_eq!(s.initial_status(), Status::PendingApproval, "{s:?}");
        }
        assert_eq!(Source::Manual.initial_status(), Status::Queued);
    }

    #[test]
    fn approval_is_on_by_default() {
        assert!(Settings::default().require_approval);
    }
}

/// The folder downloads land in when the user has not chosen one.
///
/// It is resolved on the machine the app runs on: `$HOME/Downloads` on a Unix,
/// `%USERPROFILE%\Downloads` on Windows. A path that does not exist on this
/// computer is worse than none, so the environment decides and the caller is
/// expected to `create_dir_all` before writing.
pub fn default_save_dir() -> String {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(std::path::PathBuf::from);
    match home {
        Some(home) => home.join("Downloads").to_string_lossy().to_string(),
        None => std::env::temp_dir().to_string_lossy().to_string(),
    }
}

#[cfg(test)]
mod save_dir_tests {
    use super::*;

    #[test]
    fn the_default_folder_is_a_real_path_on_this_machine() {
        let dir = default_save_dir();
        assert!(!dir.is_empty());
        assert!(!dir.contains("Users\\you"), "the placeholder path came back: {dir}");
        // It names the platform's home, not a literal. Neither variable is
        // guaranteed: Windows has USERPROFILE and usually no HOME, a container
        // can have the reverse. The test asserts the property, not one name.
        let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
        match home {
            Some(home) => assert!(
                std::path::Path::new(&dir).starts_with(std::path::PathBuf::from(home)),
                "{dir} does not start with the home folder"
            ),
            None => assert_eq!(dir, std::env::temp_dir().to_string_lossy()),
        }
    }
}
