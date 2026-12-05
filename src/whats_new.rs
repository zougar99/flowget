//! The sheet of the changes, shown once after an update.
//!
//! Prism keeps its `WhatsNewSheet.tsx` for the same job: the first time the
//! window opens on a version the user has not seen, it says what moved. The
//! notes live here rather than in the release JSON, because the app already
//! carries them (they are compiled in, so they work offline and for a build
//! that was not made by the release script).

use crate::update::Version;

/// The notes of one version, newest first. Keep a release's list to what a
/// user notices, not to the commits.
pub struct Release {
    pub version: &'static str,
    pub notes: &'static [&'static str],
}

pub const RELEASES: &[Release] = &[
    Release {
        version: "0.5.0",
        notes: &[
            "The window is Prism's: the six accents, both themes, the density, the motion, the mini window and the toasts.",
            "A free connection now cuts the widest running piece in two, so no worker waits while another is behind.",
            "A site that refuses a burst of connections is remembered, and its next file starts at the number it took.",
            "The browser companion is 2.1: it takes the download over before the browser's Save As, finds a manifest the page hides, and looks like the window.",
            "External tools: yt-dlp and ffmpeg are found, versioned and installed from Preferences; the grabber can read a video page with yt-dlp.",
            "Fifteen chimes, played from memory, with the completion and failure guarded.",
        ],
    },
];

/// The notes to show, or `None` when there is nothing to say.
///
/// `seen` is the last version whose sheet was closed (empty on a first run:
/// then the sheet is not shown, because there is no update to announce — the
/// welcome already introduces the app).
pub fn notes_for(current: &str, seen: &str) -> Option<&'static Release> {
    if seen.trim().is_empty() {
        return None;
    }
    let seen = Version::parse(seen)?;
    let current = Version::parse(current)?;
    if current <= seen {
        return None;
    }
    RELEASES
        .iter()
        .find(|release| Version::parse(release.version) == Some(current))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_version_has_a_sheet_and_an_old_one_does_not() {
        assert_eq!(notes_for("0.5.0", "0.4.1").map(|r| r.version), Some("0.5.0"));
        assert!(notes_for("0.5.0", "0.5.0").is_none());
        assert!(notes_for("0.4.1", "0.5.0").is_none(), "a downgrade is quiet");
    }

    #[test]
    fn a_first_run_does_not_open_the_sheet() {
        // No version was seen: the welcome is the introduction, not this.
        assert!(notes_for("0.5.0", "").is_none());
    }

    #[test]
    fn a_version_without_notes_says_nothing() {
        assert!(notes_for("0.6.0", "0.5.0").is_none());
    }

    #[test]
    fn every_release_has_notes_and_a_readable_version() {
        for release in RELEASES {
            assert!(Version::parse(release.version).is_some(), "{}", release.version);
            assert!(!release.notes.is_empty(), "{}", release.version);
            assert!(
                release.notes.iter().all(|note| note.len() > 12),
                "{} has a note too short to say anything",
                release.version
            );
        }
    }
}
