//! Inbox for downloads that arrive while the desktop app is closed.
//!
//! The native messaging host cannot write the download list itself: the
//! running app owns `%APPDATA%\FlowGet\state.json` (it is the only writer, it
//! assigns the ids and it decides what starts). So the host drops a small
//! file in the inbox folder and the app picks it up when it starts (or on the
//! next poll).
//!
//! One file per entry, named after a unique id, so two host processes can
//! never overwrite each other and the app never reads a half written file.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static COUNTER: AtomicU64 = AtomicU64::new(0);

pub fn inbox_dir() -> PathBuf {
    crate::model::app_folder().join("inbox")
}

/// A new id for a capture. The same id is used for the command that goes to
/// the running app and for the inbox entry, so a capture that is delivered
/// twice is only added once.
pub fn new_capture_id() -> String {
    unique_id()
}

/// Writes one entry and returns its id.
pub fn write_entry(id: &str, url: &str, filename: &str, referrer: &str) -> std::io::Result<String> {
    write_capture(
        id,
        &json!({
            "url": url,
            "filename": filename,
            "referrer": referrer,
        }),
    )
}

/// Writes one entry with the whole command of the capture.
///
/// The cookies, the user agent and the size of the browser session travel with
/// the link: a capture that arrives while the app is closed must be downloaded
/// with the same session as one that arrives while it runs.
pub fn write_capture(id: &str, command: &Value) -> std::io::Result<String> {
    let dir = inbox_dir();
    std::fs::create_dir_all(&dir)?;
    let final_path = dir.join(format!("{id}.json"));
    let temp_path = dir.join(format!("{id}.tmp"));
    std::fs::write(&temp_path, serde_json::to_vec(command)?)?;
    std::fs::rename(&temp_path, &final_path)?;
    Ok(id.to_string())
}

/// Reads every pending entry. The files stay in place until they are removed
/// with [`remove_entry`], so a crash cannot lose a download.
pub fn pending_entries() -> Vec<(String, Value)> {
    let dir = inbox_dir();
    let Ok(read_dir) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut entries = Vec::new();
    for entry in read_dir.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let Some(id) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let Ok(value) = serde_json::from_str::<Value>(&text) else {
            // A broken entry must not block the others.
            let _ = std::fs::remove_file(&path);
            continue;
        };
        entries.push((id.to_string(), value));
    }
    entries
}

/// Removes an entry that was handled.
pub fn remove_entry(id: &str) {
    if id.is_empty() || id.contains(['/', '\\']) {
        return;
    }
    let path = inbox_dir().join(format!("{id}.json"));
    let _ = std::fs::remove_file(path);
    let _ = std::fs::remove_file(inbox_dir().join(format!("{id}.tmp")));
}

/// Removes what was left behind: the temporary files of a host that died and
/// the entries that were never picked up (after a generous time, so a capture
/// is never dropped while the app is being installed).
pub fn clean_stale(max_age: std::time::Duration) {
    let dir = inbox_dir();
    let Ok(read_dir) = std::fs::read_dir(&dir) else {
        return;
    };
    let now = SystemTime::now();
    for entry in read_dir.flatten() {
        let path = entry.path();
        let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        let age = std::fs::metadata(&path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| now.duration_since(t).ok());
        let Some(age) = age else { continue };
        if extension == "tmp" {
            // A temporary file is never picked up: it can go right away.
            let _ = std::fs::remove_file(&path);
        } else if extension == "json" && age > max_age {
            let _ = std::fs::remove_file(&path);
        }
    }
}

fn unique_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{nanos}-{}-{seq}", std::process::id())
}

/// True when the folder exists and holds at least one entry.
pub fn has_entries() -> bool {
    let dir = inbox_dir();
    let Ok(read_dir) = std::fs::read_dir(dir) else {
        return false;
    };
    read_dir.flatten().any(|entry| {
        Path::new(&entry.path())
            .extension()
            .and_then(|e| e.to_str())
            == Some("json")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_entry_survives_until_it_is_removed() {
        let id = new_capture_id();
        write_entry(
            &id,
            "https://example.com/file.zip",
            "file.zip",
            "https://example.com/",
        )
        .expect("the entry must be written");
        let entries = pending_entries();
        let found = entries
            .iter()
            .find(|(entry_id, _)| entry_id == &id)
            .expect("the entry must be listed");
        assert_eq!(found.1["url"], "https://example.com/file.zip");
        assert_eq!(found.1["filename"], "file.zip");

        remove_entry(&id);
        assert!(!pending_entries()
            .iter()
            .any(|(entry_id, _)| entry_id == &id));
    }

    #[test]
    fn the_session_of_the_capture_travels_with_the_entry() {
        let id = new_capture_id();
        let command = json!({
            "action": "download",
            "url": "https://example.com/protected.zip",
            "filename": "protected.zip",
            "referrer": "https://example.com/page",
            "cookies": "sid=secret",
            "user_agent": "Mozilla/5.0 test",
            "content_length": 4096,
        });
        write_capture(&id, &command).expect("the entry must be written");
        let found = pending_entries()
            .into_iter()
            .find(|(entry_id, _)| entry_id == &id)
            .expect("the entry must be listed");
        assert_eq!(found.1["cookies"], "sid=secret");
        assert_eq!(found.1["user_agent"], "Mozilla/5.0 test");
        assert_eq!(found.1["content_length"], 4096);
        remove_entry(&id);
    }
}
