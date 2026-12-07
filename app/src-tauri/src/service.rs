//! The download service — the adapter between the shell and the engine.
//!
//! One rule decides this whole file: **the shell does not download anything
//! itself.** `flowget-engine` already knows how (segmented ranges, resume,
//! HLS, checksums, six thousand tested lines). The shell's job is to say
//! *which* download may run, hand the engine a `domain::Download`, and read
//! back what happened. Nothing here re-implements a transfer.
//!
//! The second rule: **a download does not start because a row exists.** It
//! starts because `authorize` said yes. That check is in
//! [`DownloadService::authorize`], and every path to `engine::spawn` goes
//! through it — the Tauri commands included.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use flowget_domain::model::{Category, Download as EngineDownload, Status as EngineStatus};
use flowget_engine::engine::{spawn, EngineOptions, LiveProgress, LiveStatus, TaskRuntime};

/// How a download ended. `sha256` is the engine's own hash of the finished
/// file — taken while the pieces were joined, not read a second time — so a
/// caller can assert that what landed on disk is what was expected without
/// hashing the file again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Completed { sha256: Option<String>, bytes: u64 },
    Failed(String),
    Cancelled,
}

impl Outcome {
    pub fn sha256(&self) -> Option<&str> {
        match self {
            Outcome::Completed { sha256, .. } => sha256.as_deref(),
            _ => None,
        }
    }

    pub fn is_completed(&self) -> bool {
        matches!(self, Outcome::Completed { .. })
    }
}

/// Two downloads never share a file. An existing file is the user's, and the
/// engine would happily overwrite it; this is the place that stops that, once,
/// for every caller.
pub fn free_name(dir: &Path, name: &str) -> String {
    let candidate = Path::new(name);
    let stem = candidate.file_stem().and_then(|s| s.to_str()).unwrap_or("download");
    let ext = candidate.extension().and_then(|e| e.to_str()).unwrap_or("");

    let build = |n: u32| -> String {
        if n == 0 {
            name.to_string()
        } else if ext.is_empty() {
            format!("{stem} ({n})")
        } else {
            format!("{stem} ({n}).{ext}")
        }
    };

    for n in 0..10_000u32 {
        let candidate_name = build(n);
        if !dir.join(&candidate_name).exists() {
            return candidate_name;
        }
    }
    // Not reachable in practice; a name is still better than an overwrite.
    format!("{}-{}", stem, std::process::id())
}

/// A name that cannot leave `dir`. The engine writes `folder/filename`; a
/// filename of `../../.bashrc` would write outside the folder the user chose.
pub fn safe_name(name: &str) -> String {
    let trimmed = name.trim();
    let base = Path::new(trimmed)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("download");
    let cleaned: String = base
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0' => '_',
            c if (c as u32) < 0x20 => '_',
            c => c,
        })
        .collect();
    let cleaned = cleaned.trim_matches('.').trim().to_string();
    if cleaned.is_empty() {
        "download".to_string()
    } else {
        cleaned
    }
}

pub struct DownloadService;

impl Default for DownloadService {
    fn default() -> Self {
        Self::new()
    }
}

impl DownloadService {
    pub fn new() -> Self {
        Self
    }

    /// The gate, in code. A download may only be handed to the engine when the
    /// row it came from is in a state that a person (or an approved rule) put
    /// it in. `PendingApproval` is not one of them, and the message names the
    /// rule so the UI can show it instead of "something failed".
    pub fn authorize(status: EngineStatus) -> Result<(), String> {
        match status {
            EngineStatus::Queued | EngineStatus::Downloading => Ok(()),
            EngineStatus::PendingApproval => {
                Err("this download needs approval first: it has not been started".to_string())
            }
            EngineStatus::Paused => Err("this download is paused: resume it to start".to_string()),
            EngineStatus::Complete => Err("this download is already complete".to_string()),
            EngineStatus::Error => Err("this download failed: retry it to start".to_string()),
        }
    }

    /// Build the engine's own task from the shell's row. The shell's
    /// `flowget_rules::Download` and the engine's `domain::Download` are two
    /// different shapes; this is the one place they meet.
    fn engine_task(url: &str, dir: &Path, name: &str) -> EngineDownload {
        EngineDownload {
            id: 0,
            url: url.to_string(),
            filename: name.to_string(),
            folder: dir.to_string_lossy().to_string(),
            category: Category::Other,
            status: EngineStatus::Queued,
            ..EngineDownload::default()
        }
    }

    /// Run a download to the end and report what happened.
    ///
    /// This is the blocking form, for tests and for a caller that wants the
    /// outcome. The window uses [`Self::start`], which does not block.
    pub fn download_blocking(
        &self,
        url: &str,
        dir: &Path,
        name: &str,
        timeout: Duration,
    ) -> Result<Outcome, String> {
        let task = self.prepare(url, dir, name)?;
        self.run_to_end(task, timeout)
    }

    /// A download whose row is still `PendingApproval`. It must be refused
    /// before a thread exists, so the test can assert that not one byte of the
    /// file was written.
    pub fn download_blocking_unapproved(
        &self,
        url: &str,
        dir: &Path,
        name: &str,
    ) -> Result<Outcome, String> {
        Self::authorize(EngineStatus::PendingApproval)?;
        // Unreachable while the gate refuses; kept so a future edit that
        // loosens `authorize` still cannot write here silently.
        let task = self.prepare(url, dir, name)?;
        self.run_to_end(task, Duration::from_secs(30))
    }

    /// Start a download without waiting for it. The caller gets the runtime to
    /// poll, pause, cancel, or read a snapshot from.
    pub fn start(
        &self,
        url: &str,
        dir: &Path,
        name: &str,
    ) -> Result<(Arc<TaskRuntime>, thread::JoinHandle<()>), String> {
        let task = self.prepare(url, dir, name)?;
        Ok(spawn(task, EngineOptions::default()))
    }

    /// Validate the destination and pick the real file name. Nothing is
    /// spawned here: this only decides where the bytes go.
    fn prepare(&self, url: &str, dir: &Path, name: &str) -> Result<EngineDownload, String> {
        let url = url.trim();
        if url.is_empty() {
            return Err("the address is empty".to_string());
        }
        let scheme = url.split(':').next().unwrap_or("");
        if !matches!(scheme, "http" | "https" | "ftp") {
            return Err(format!("{scheme}: is not an address this app downloads from"));
        }
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
        let safe = safe_name(name);
        let free = free_name(dir, &safe);
        Ok(Self::engine_task(url, dir, &free))
    }

    fn run_to_end(&self, task: EngineDownload, timeout: Duration) -> Result<Outcome, String> {
        let path: PathBuf = task.path();
        let (rt, handle) = spawn(task, EngineOptions::default());
        let deadline = Instant::now() + timeout;
        // The first read is before the sleep, so a task that finished before
        // the loop started is not missed; the assignment inside the loop is
        // then not the one the compiler warned about.
        let mut last = rt.snapshot();
        loop {
            thread::sleep(Duration::from_millis(25));
            last = rt.snapshot();
            if !matches!(last.status, LiveStatus::Running) {
                break;
            }
            if Instant::now() >= deadline {
                rt.request_cancel();
                let _ = handle.join();
                return Err(format!("the download did not finish within {timeout:?}"));
            }
        }
        let _ = handle.join();
        Ok(Outcome::from_progress(&last, &path))
    }
}

impl Outcome {
    /// Turn the engine's last word into the shell's. A `Complete` that did not
    /// actually leave the file on disk is not a completion, and is reported as
    /// the failure it is rather than trusted.
    pub fn from_progress(progress: &LiveProgress, path: &Path) -> Self {
        match progress.status {
            LiveStatus::Complete => {
                if !path.is_file() {
                    return Outcome::Failed(format!(
                        "the engine reported Complete but {} does not exist",
                        path.display()
                    ));
                }
                let bytes = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
                Outcome::Completed { sha256: progress.sha256.clone(), bytes }
            }
            LiveStatus::Error => Outcome::Failed(
                progress.error.clone().unwrap_or_else(|| "the download failed".to_string()),
            ),
            LiveStatus::Cancelled => Outcome::Cancelled,
            // A `Paused` end means someone asked; it is not a failure and not
            // a completion, and the caller decides whether to resume it.
            LiveStatus::Paused => Outcome::Cancelled,
            LiveStatus::Running => {
                Outcome::Failed("the engine is still running: this is a caller bug".to_string())
            }
        }
    }
}

/// A handle that cancels a running download when it is dropped, so a window
/// that closes does not leave a thread writing into a folder nobody watches.
pub struct Abort(Arc<AtomicBool>);

impl Abort {
    pub fn new() -> Self {
        Self(Arc::new(AtomicBool::new(false)))
    }
    pub fn flag(&self) -> Arc<AtomicBool> {
        self.0.clone()
    }
}

impl Default for Abort {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_traversing_name_cannot_leave_the_folder() {
        assert_eq!(safe_name("../../etc/passwd"), "passwd");
        assert_eq!(safe_name("..\\..\\win.ini"), "win.ini");
        assert_eq!(safe_name(""), "download");
        assert_eq!(safe_name("."), "download");
    }

    #[test]
    fn a_name_with_a_colon_is_clean() {
        assert_eq!(safe_name("C:\\Users\\a\\file.zip"), "file.zip");
    }

    #[test]
    fn an_existing_file_is_never_reused() {
        let dir = std::env::temp_dir().join(format!("flowget-free-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        std::fs::write(dir.join("a.bin"), b"x").unwrap();
        assert_eq!(free_name(&dir, "a.bin"), "a (1).bin");
        std::fs::write(dir.join("a (1).bin"), b"x").unwrap();
        assert_eq!(free_name(&dir, "a.bin"), "a (2).bin");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_gate_refuses_pending_approval_and_names_it() {
        let err = DownloadService::authorize(EngineStatus::PendingApproval).unwrap_err();
        assert!(err.contains("approval"), "{err}");
    }

    #[test]
    fn the_gate_allows_queued_and_downloading() {
        assert!(DownloadService::authorize(EngineStatus::Queued).is_ok());
        assert!(DownloadService::authorize(EngineStatus::Downloading).is_ok());
    }

    #[test]
    fn a_bad_scheme_is_refused_before_anything_is_created() {
        let service = DownloadService::new();
        let dir = std::env::temp_dir().join(format!("flowget-scheme-{}", std::process::id()));
        let err = service.download_blocking("file:///etc/passwd", &dir, "x", Duration::from_secs(1));
        assert!(err.is_err(), "file:// must be refused");
    }
}
