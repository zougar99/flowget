//! Import and export of the list of downloads.
//!
//! The list is a small JSON file, so it can be moved from one machine to
//! another: the same downloads, the same categories, the same settings.
//!
//! It is also the way to bring the old downloads of the browser into
//! FlowGet: the browser gives its list, the app reads it and asks what to
//! keep.

use crate::model::{Download, Prefs};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// The version of the file, so a file of an older app can still be read.
const FORMAT_VERSION: u32 = 1;

/// What is written in a file.
#[derive(Clone, Serialize, Deserialize)]
pub struct ExportFile {
    /// The version of the format.
    pub version: u32,
    /// The name of the app that wrote the file.
    pub app: String,
    /// The moment the file was written.
    pub exported_at: i64,
    /// The downloads.
    pub downloads: Vec<Download>,
    /// The settings (optional: a file of downloads only is valid too).
    #[serde(default)]
    pub prefs: Option<Prefs>,
}

impl ExportFile {
    pub fn new(downloads: Vec<Download>, prefs: Option<Prefs>) -> Self {
        Self {
            version: FORMAT_VERSION,
            app: crate::model::APP_NAME.to_string(),
            exported_at: now_seconds(),
            downloads,
            prefs,
        }
    }
}

/// The moment, in seconds since 1970.
fn now_seconds() -> i64 {
    chrono::Local::now().timestamp()
}

/// Writes the list in a file.
pub fn export_to_file(
    path: &Path,
    downloads: &[Download],
    prefs: Option<&Prefs>,
) -> Result<(), String> {
    let file = ExportFile::new(downloads.to_vec(), prefs.cloned());
    let text = serde_json::to_string_pretty(&file)
        .map_err(|error| format!("the list could not be written: {error}"))?;
    if let Some(parent) = path.parent() {
        if !parent.is_dir() {
            let _ = std::fs::create_dir_all(parent);
        }
    }
    std::fs::write(path, text).map_err(|error| format!("the file could not be written: {error}"))
}

/// Reads a list from a file.
///
/// A file that only holds a list of downloads (without the wrapper) is read
/// as well: that is what a simple script writes.
pub fn import_from_file(path: &Path) -> Result<ExportFile, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|error| format!("the file could not be read: {error}"))?;
    if let Ok(file) = serde_json::from_str::<ExportFile>(text.trim()) {
        return Ok(file);
    }
    // The plain form: a list of downloads.
    let downloads: Vec<Download> = serde_json::from_str(text.trim())
        .map_err(|error| format!("the file is not a list of downloads: {error}"))?;
    Ok(ExportFile::new(downloads, None))
}

/// The downloads of the browser, as the extension sends them.
///
/// The browser gives the files it downloaded before: the address, the name
/// and the date. Only the finished ones are useful.
#[derive(Clone, Serialize, Deserialize)]
pub struct BrowserEntry {
    pub url: String,
    #[serde(default)]
    pub filename: String,
    #[serde(default)]
    pub folder: String,
    /// The size in bytes, when the browser knows it.
    #[serde(default)]
    pub total_bytes: u64,
    /// The moment the download was finished, in milliseconds.
    #[serde(default)]
    pub finished_at: i64,
    #[serde(default)]
    pub mime: String,
}

impl BrowserEntry {
    /// True when the entry can be brought back (a real file, not a page).
    pub fn is_usable(&self) -> bool {
        let url = self.url.trim();
        if !url.starts_with("http://") && !url.starts_with("https://") {
            return false;
        }
        // The pages of the browser are not files.
        let looks_like_a_page = self.filename.trim().to_ascii_lowercase().ends_with(".html");
        !looks_like_a_page
    }
}

/// Turns the entries of the browser into downloads for FlowGet.
///
/// The ones that are already in the list are left out, so the import does
/// not fill the list with copies.
pub fn downloads_from_browser(
    entries: &[BrowserEntry],
    existing: &[Download],
    folder: &str,
) -> Vec<Download> {
    let mut out: Vec<Download> = Vec::new();
    for entry in entries {
        if !entry.is_usable() {
            continue;
        }
        let url = entry.url.trim();
        if existing.iter().any(|d| d.url == url) {
            continue;
        }
        if out.iter().any(|d| d.url == url) {
            continue;
        }
        let filename = if entry.filename.trim().is_empty() {
            crate::model::filename_from_url(url)
        } else {
            sanitize(entry.filename.trim())
        };
        let category = crate::model::Category::from_filename(&filename);
        out.push(Download {
            id: 0,
            url: url.to_string(),
            filename,
            folder: if entry.folder.trim().is_empty() {
                folder.to_string()
            } else {
                entry.folder.trim().to_string()
            },
            description: String::new(),
            category,
            status: crate::model::Status::Complete,
            total_bytes: entry.total_bytes,
            downloaded_bytes: entry.total_bytes,
            speed: 0.0,
            error: None,
            source_id: None,
            custom_category: None,
            priority: crate::model::Priority::Normal,
            speed_limit_kbps: 0,
            stop_at_bytes: None,
            scheduled_at: None,
            cookies: String::new(),
            name_template: String::new(),
            queue: String::new(),
            added_at: entry.finished_at / 1000,
            retries: 0,
            retry_at: None,
            archived: false,
            checksum: None,
            expected_checksum: None,
            remote_time: false,
            extracted_to: None,
            mirrors: Vec::new(),
            referrer: String::new(),
            user_agent: String::new(),
            auth: String::new(),
            proxy: String::new(),
            dash_pair: None,
        });
    }
    out
}

/// Removes the parts of a name that a path may not have.
fn sanitize(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c == '\\'
                || c == '/'
                || c == ':'
                || c == '*'
                || c == '?'
                || c == '"'
                || c == '<'
                || c == '>'
                || c == '|'
            {
                '_'
            } else {
                c
            }
        })
        .collect();
    let cleaned = cleaned.trim().trim_matches('.').to_string();
    if cleaned.is_empty() {
        "download".to_string()
    } else {
        cleaned
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Status;

    #[test]
    fn a_list_is_written_and_read_again() {
        let dir = std::env::temp_dir().join("flowget-export-test");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("list.json");
        let downloads = vec![Download {
            id: 1,
            url: "https://a.test/f.zip".to_string(),
            filename: "f.zip".to_string(),
            folder: "C:\\Downloads".to_string(),
            status: Status::Complete,
            total_bytes: 100,
            downloaded_bytes: 100,
            ..Default::default()
        }];
        export_to_file(&path, &downloads, None).expect("the list must be written");
        let read = import_from_file(&path).expect("the list must be read");
        assert_eq!(read.downloads.len(), 1);
        assert_eq!(read.downloads[0].filename, "f.zip");
        assert_eq!(read.downloads[0].mirrors.len(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_plain_list_is_read_as_well() {
        // A script writes only the list: the app reads it too.
        let text = r#"[{"id":3,"url":"https://a.test/g.zip","filename":"g.zip"}]"#;
        let downloads: Vec<Download> = serde_json::from_str(text).expect("the list must be read");
        assert_eq!(downloads.len(), 1);
        assert_eq!(downloads[0].id, 3);
    }

    #[test]
    fn the_downloads_of_the_browser_are_brought_back() {
        let entries = vec![
            BrowserEntry {
                url: "https://site.com/file.zip".to_string(),
                filename: "file.zip".to_string(),
                folder: String::new(),
                total_bytes: 500,
                finished_at: 1_700_000_000_000,
                mime: "application/zip".to_string(),
            },
            // A page of the browser is not a file.
            BrowserEntry {
                url: "https://site.com/page.html".to_string(),
                filename: "page.html".to_string(),
                folder: String::new(),
                total_bytes: 10,
                finished_at: 1_700_000_000_000,
                mime: "text/html".to_string(),
            },
        ];
        let downloads = downloads_from_browser(&entries, &[], "C:\\Downloads");
        assert_eq!(downloads.len(), 1);
        assert_eq!(downloads[0].filename, "file.zip");
        assert_eq!(downloads[0].folder, "C:\\Downloads");
        assert_eq!(downloads[0].status, Status::Complete);
    }

    #[test]
    fn a_file_that_is_already_in_the_list_is_not_added_again() {
        let entries = vec![BrowserEntry {
            url: "https://site.com/file.zip".to_string(),
            filename: "file.zip".to_string(),
            folder: String::new(),
            total_bytes: 500,
            finished_at: 0,
            mime: String::new(),
        }];
        let existing = vec![Download {
            url: "https://site.com/file.zip".to_string(),
            ..Default::default()
        }];
        assert!(downloads_from_browser(&entries, &existing, "C:\\Downloads").is_empty());
    }
}
