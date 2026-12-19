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
        version: "0.8.1",
        notes: &[
            "A native Rust desktop application with a dashboard and live transfers.",
            "Reopening FlowGet restores its window, and the installer includes a software renderer.",
            "Browser integration and the legacy command line are not enabled in this build.",
        ],
    },
    Release {
        version: "0.7.2",
        notes: &[
            "The README that comes with the portable copy points at a command that exists instead of a folder that never did.",
        ],
    },
    Release {
        version: "0.7.1",
        notes: &[
            "The message the installer prints at the end no longer carries a quote PowerShell cannot read: the install script is syntax-checked before a release is built.",
        ],
    },
    Release {
        version: "0.7.0",
        notes: &[
            "A download link waits for your decision: the browser companion asks, the window shows it, and nothing is fetched until you say so.",
            "The program is cut in two: the engine (the transfers, the playlists, the tools, the archives) builds and tests on its own, with no window anywhere in it.",
            "The browser's copy of a file you are downloading is no longer taken from under you.",
            "Pause and resume: pressing Pause a moment before the end no longer publishes a file that is not finished, and a resume no longer re-opens the pieces that are complete.",
            "Fixed: two Preferences switches that had no effect (the WebSocket preference, now removed with the WebSocket, and the automatic join of a stream's tracks).",
            "Removed: the optional WebSocket on port 1002, which no companion of this version used.",
        ],
    },
    Release {
        version: "0.6.0",
        notes: &[
            "The Aria2 / IDM engine: a free connection cuts the widest running piece in two, and a site that refuses a burst is remembered.",
            "The browser companion 2.1: it takes the download over before the browser's Save As, finds the media a page hides, and a video with a separate audio track is joined with ffmpeg by the app itself.",
            "External tools: yt-dlp and ffmpeg are found, versioned and installed from Preferences; \"Download with yt-dlp\" reads a video page in the grabber.",
            "Prism's look everywhere: six accents, both themes, the density, the motion, the mini window, the toasts, the new slider and the graph tooltip.",
            "A What's new sheet like this one, and a setup wizard that carries the icon of the app.",
        ],
    },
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
        assert_eq!(
            notes_for("0.6.0", "0.5.0").map(|r| r.version),
            Some("0.6.0")
        );
        assert!(notes_for("0.6.0", "0.6.0").is_none());
        assert!(
            notes_for("0.5.0", "0.6.0").is_none(),
            "a downgrade is quiet"
        );
    }

    #[test]
    fn the_notes_of_the_current_version_are_there() {
        // A release is published with a sheet, or the update says nothing.
        let current = env!("CARGO_PKG_VERSION");
        assert!(
            RELEASES.iter().any(|r| r.version == current),
            "no notes for {current}"
        );
    }

    #[test]
    fn a_first_run_does_not_open_the_sheet() {
        // No version was seen: the welcome is the introduction, not this.
        assert!(notes_for("0.5.0", "").is_none());
    }

    #[test]
    fn a_version_without_notes_says_nothing() {
        // A version newer than the sheet has no entry: it stays quiet rather
        // than showing the notes of an older one. The example must be a
        // version no release will ever carry, or this test fails the day its
        // number is used - which is what happened to the 0.7.0 that used to
        // stand here.
        assert!(notes_for("0.9.99-future", "0.6.0").is_none());
    }

    #[test]
    fn every_release_has_notes_and_a_readable_version() {
        for release in RELEASES {
            assert!(
                Version::parse(release.version).is_some(),
                "{}",
                release.version
            );
            assert!(!release.notes.is_empty(), "{}", release.version);
            assert!(
                release.notes.iter().all(|note| note.len() > 12),
                "{} has a note too short to say anything",
                release.version
            );
        }
    }
}
