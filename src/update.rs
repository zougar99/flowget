//! Checking for a new version of FlowGet.
//!
//! On startup the app can ask a URL for the latest release and tell the user
//! when a newer version exists. The URL is configurable (Preferences → General
//! → Updates); it defaults to the GitHub "latest release" endpoint of this
//! project. The answer is a small JSON object, the shape GitHub uses:
//!
//! ```json
//! { "tag_name": "v0.3.0", "html_url": "https://github.com/.../releases/tag/v0.3.0" }
//! ```
//!
//! A private repository does not allow anonymous reads. In that case put a
//! personal access token in the settings (Preferences → Updates → Access
//! token); it is only sent to the URL above and stored in the local state.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The endpoint used by default (the latest release of this project).
pub const DEFAULT_CHECK_URL: &str =
    "https://api.github.com/repos/zougar99/flowget/releases/latest";

/// The settings of the update check, stored in `Prefs`.
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateSettings {
    /// Check for a new version when the window opens.
    pub check_on_start: bool,
    /// The URL that answers with the latest release.
    pub check_url: String,
    /// An optional token for a private repository.
    pub token: String,
    /// The version the last check found (empty when none).
    pub found_version: String,
    /// The page where the new version can be downloaded.
    pub found_url: String,
    /// A short note shown in the app (error or "up to date").
    pub note: String,
}

impl Default for UpdateSettings {
    fn default() -> Self {
        Self {
            check_on_start: true,
            check_url: DEFAULT_CHECK_URL.to_string(),
            token: String::new(),
            found_version: String::new(),
            found_url: String::new(),
            note: String::new(),
        }
    }
}

/// A version written as `x.y.z` (a leading `v` is allowed).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(u32, u32, u32);

impl Version {
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim().trim_start_matches('v').trim();
        let core = text.split(['-', '+']).next().unwrap_or(text);
        let parts: Vec<u32> = core.split('.').filter_map(|p| p.parse().ok()).collect();
        if parts.is_empty() {
            return None;
        }
        Some(Self(
            *parts.first().unwrap_or(&0),
            *parts.get(1).unwrap_or(&0),
            *parts.get(2).unwrap_or(&0),
        ))
    }

    pub fn text(self) -> String {
        format!("{}.{}.{}", self.0, self.1, self.2)
    }
}

/// The answer of a check: the version and the download page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    pub url: String,
}

/// Reads the latest release from the JSON of the endpoint.
pub fn parse_release(body: &str) -> Result<Release, String> {
    let value: Value = serde_json::from_str(body).map_err(|e| format!("bad answer: {e}"))?;
    let version = value
        .get("tag_name")
        .and_then(|v| v.as_str())
        .or_else(|| value.get("version").and_then(|v| v.as_str()))
        .unwrap_or("")
        .trim()
        .to_string();
    if version.is_empty() || Version::parse(&version).is_none() {
        return Err("the answer has no version".to_string());
    }
    let url = value
        .get("html_url")
        .and_then(|v| v.as_str())
        .or_else(|| value.get("url").and_then(|v| v.as_str()))
        .unwrap_or("")
        .to_string();
    Ok(Release { version, url })
}

/// The token a private repository needs. It is read in this order:
/// the one typed in Preferences, a file written by `install.ps1`, then the
/// environment. This way the user installs once and updates just work.
pub fn resolve_token(pref_token: &str) -> String {
    let pref_token = pref_token.trim();
    if !pref_token.is_empty() {
        return pref_token.to_string();
    }
    if let Ok(appdata) = std::env::var("APPDATA") {
        let path = std::path::Path::new(&appdata)
            .join("FlowGet")
            .join("update-token.txt");
        if let Ok(text) = std::fs::read_to_string(path) {
            let token = text.trim();
            if !token.is_empty() {
                return token.to_string();
            }
        }
    }
    std::env::var("FLOWGET_UPDATE_TOKEN")
        .map(|v| v.trim().to_string())
        .unwrap_or_default()
}

/// Asks the endpoint for the latest release.
pub fn check(url: &str, token: &str) -> Result<Release, String> {
    if url.trim().is_empty() {
        return Err("no update URL is set".to_string());
    }
    let token = resolve_token(token);
    let mut request = ureq::get(url.trim()).set("Accept", "application/vnd.github+json");
    if !token.is_empty() {
        request = request.set("Authorization", &format!("Bearer {token}"));
    }
    let body = match request.call() {
        Ok(response) => response.into_string().map_err(|e| e.to_string())?,
        Err(ureq::Error::Status(code, response)) => {
            let text = response.into_string().unwrap_or_default();
            if code == 401 || code == 403 {
                return Err(format!(
                    "the server refused the request ({code}) — a private repository needs an access token"
                ));
            }
            return Err(format!("the server answered {code}: {text}"));
        }
        Err(err) => return Err(err.to_string()),
    };
    parse_release(&body).map_err(|err| err.to_string())
}

/// True when `found` is newer than `current`.
pub fn is_newer(current: &str, found: &str) -> bool {
    match (Version::parse(current), Version::parse(found)) {
        (Some(current), Some(found)) => found > current,
        _ => false,
    }
}

/// Opens the download page in the default browser.
pub fn open_url(url: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("cmd")
            .args(["/C", "start", "", url])
            .creation_flags(0x0800_0000)
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    #[cfg(not(windows))]
    {
        std::process::Command::new("xdg-open")
            .arg(url)
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
}

/// Opens a file with the program Windows associates with it.
pub fn open_path(path: &str) -> Result<(), String> {
    if path.trim().is_empty() {
        return Err("the file has no path".to_string());
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("cmd")
            .args(["/C", "start", "", path])
            .creation_flags(0x0800_0000)
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    #[cfg(not(windows))]
    {
        std::process::Command::new("xdg-open")
            .arg(path)
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
}

/// Opens a folder in Explorer (a folder, not a file: no program is run).
pub fn open_folder(path: &str) -> Result<(), String> {
    if path.trim().is_empty() {
        return Err("the file has no folder".to_string());
    }
    let folder = std::path::Path::new(path);
    let folder = if folder.is_dir() {
        folder.to_path_buf()
    } else {
        folder
            .parent()
            .map(|parent| parent.to_path_buf())
            .unwrap_or_else(|| folder.to_path_buf())
    };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("explorer")
            .arg(folder)
            .creation_flags(0x0800_0000)
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    #[cfg(not(windows))]
    {
        std::process::Command::new("xdg-open")
            .arg(folder)
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
}

/// The note shown in the app after a check.
pub fn note_for(current: &str, release: &Release) -> String {
    if is_newer(current, &release.version) {
        format!("FlowGet {} is available.", release.version)
    } else {
        "FlowGet is up to date.".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{"tag_name":"v0.3.0","html_url":"https://github.com/zougar99/flowget/releases/tag/v0.3.0"}"#;

    #[test]
    fn a_github_release_is_read() {
        let release = parse_release(SAMPLE).unwrap();
        assert_eq!(release.version, "v0.3.0");
        assert!(release.url.contains("v0.3.0"));
    }

    #[test]
    fn a_missing_version_is_an_error() {
        assert!(parse_release(r#"{"html_url":"https://x"}"#).is_err());
        assert!(parse_release("not json").is_err());
    }

    #[test]
    fn versions_compare() {
        assert_eq!(Version::parse("v0.3.0"), Some(Version(0, 3, 0)));
        assert_eq!(Version::parse("0.2.0-beta"), Some(Version(0, 2, 0)));
        assert!(is_newer("0.2.0", "v0.3.0"));
        assert!(!is_newer("0.2.0", "0.2.0"));
        assert!(!is_newer("0.3.0", "0.2.9"));
    }

    #[test]
    fn a_token_from_preferences_wins() {
        // The explicit value is returned before any file/environment lookup.
        assert_eq!(resolve_token("  my-token  "), "my-token");
    }

    #[test]
    fn the_note_tells_the_user() {
        let release = Release {
            version: "v0.4.0".to_string(),
            url: String::new(),
        };
        assert_eq!(note_for("0.2.0", &release), "FlowGet v0.4.0 is available.");
        let same = Release {
            version: "0.2.0".to_string(),
            url: String::new(),
        };
        assert_eq!(note_for("0.2.0", &same), "FlowGet is up to date.");
    }
}
