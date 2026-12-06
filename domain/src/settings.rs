//! Settings that belong to the domain but were born in the updater.
//!
//! `UpdateSettings` is plain data: six fields that are saved in `state.json`
//! and read by the Preferences window. It lived in `crate::update` only
//! because that is where the first user of it was written, and the domain
//! cannot depend on that module: `update` reaches the network and the window.
//! The updater re-exports it, so a caller still writes
//! `update::UpdateSettings` and nothing else changes.

use serde::{Deserialize, Serialize};

/// The "FlowGet 0.3.0 is available" check: the shapes of it that are stored.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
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
            check_url: crate::settings::DEFAULT_CHECK_URL.to_string(),
            token: String::new(),
            found_version: String::new(),
            found_url: String::new(),
            note: String::new(),
        }
    }
}

/// The address the check asks, unless the user changed it.
pub const DEFAULT_CHECK_URL: &str =
    "https://api.github.com/repos/zougar99/flowget/releases/latest";
