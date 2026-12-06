//! The sounds of the window: thirteen short WAV files, played by Windows
//! itself.
//!
//! They come from Prism (`github.com/FortoGraphy/prism-download-manager`,
//! MIT, `app/public/sounds/`), which embeds the same files in its own app:
//! eleven "a file is finished" chimes to choose from, one for a failure and
//! one for a queue that ends. FlowGet plays the two that its own events have
//! a moment for: a file finished, and a download that failed for good. Before this module FlowGet played
//! `MessageBeep`, a single beep of the system with no character — the sound
//! of a dialog box, not of a download that just landed.
//!
//! ## How a file is played without a crate
//!
//! `PlaySoundW` from `winmm.dll` plays a WAV that is already in memory
//! (`SND_MEMORY`) asynchronously (`SND_ASYNC`). That is exactly the shape of
//! what is needed: the bytes are embedded in the executable, nothing is
//! written to disk, and the call returns at once, so the thread that draws
//! the window never waits for a second and a half of sound.
//!
//! Two calls in a row (`SND_NOSTOP` is not set) cut the first one off, which
//! is the behaviour of Prism too: a sound picked one after another in
//! Preferences does not play over itself.
//!
//! On a machine that is not Windows the module compiles to no-ops: the
//! engine tests and the screenshots run on the three systems.

use crate::model::SoundChoice;

/// One of the thirteen files, with the bytes and the name of the setting.
struct Sound {
    slug: &'static str,
    bytes: &'static [u8],
}

/// The files, as in `app/public/sounds/` of Prism. `include_bytes!` is what
/// makes a missing file a compile error instead of a silent no-op.
const SOUNDS: &[Sound] = &[
    Sound {
        slug: "complete",
        bytes: include_bytes!("../assets/sounds/complete.wav"),
    },
    Sound {
        slug: "complete-prism",
        bytes: include_bytes!("../assets/sounds/complete-prism.wav"),
    },
    Sound {
        slug: "complete-pop",
        bytes: include_bytes!("../assets/sounds/complete-pop.wav"),
    },
    Sound {
        slug: "complete-kalimba",
        bytes: include_bytes!("../assets/sounds/complete-kalimba.wav"),
    },
    Sound {
        slug: "complete-snap",
        bytes: include_bytes!("../assets/sounds/complete-snap.wav"),
    },
    Sound {
        slug: "complete-cascade",
        bytes: include_bytes!("../assets/sounds/complete-cascade.wav"),
    },
    Sound {
        slug: "complete-glide",
        bytes: include_bytes!("../assets/sounds/complete-glide.wav"),
    },
    Sound {
        slug: "complete-harp",
        bytes: include_bytes!("../assets/sounds/complete-harp.wav"),
    },
    Sound {
        slug: "complete-droplet",
        bytes: include_bytes!("../assets/sounds/complete-droplet.wav"),
    },
    Sound {
        slug: "complete-music-box",
        bytes: include_bytes!("../assets/sounds/complete-music-box.wav"),
    },
    Sound {
        slug: "complete-sparkle",
        bytes: include_bytes!("../assets/sounds/complete-sparkle.wav"),
    },
    Sound {
        slug: "failed",
        bytes: include_bytes!("../assets/sounds/failed.wav"),
    },
    Sound {
        slug: "queue",
        bytes: include_bytes!("../assets/sounds/queue.wav"),
    },
];

impl SoundChoice {
    /// The file of this choice in [`SOUNDS`]. The list of the choices itself
    /// lives in `itunes_like` (the settings of Prefs are there); this is the
    /// half that knows what the files are called.
    pub fn slug(self) -> &'static str {
        match self {
            SoundChoice::Classic => "complete",
            SoundChoice::Prism => "complete-prism",
            SoundChoice::Pop => "complete-pop",
            SoundChoice::Kalimba => "complete-kalimba",
            SoundChoice::Snap => "complete-snap",
            SoundChoice::Cascade => "complete-cascade",
            SoundChoice::Glide => "complete-glide",
            SoundChoice::Harp => "complete-harp",
            SoundChoice::Droplet => "complete-droplet",
            SoundChoice::MusicBox => "complete-music-box",
            SoundChoice::Sparkle => "complete-sparkle",
        }
    }
}

fn bytes_for(slug: &str) -> Option<&'static [u8]> {
    SOUNDS
        .iter()
        .find(|sound| sound.slug == slug)
        .map(|sound| sound.bytes)
}

/// Plays the sound of `slug` and returns at once (the sound plays while the
/// window keeps drawing). An unknown slug plays the classic chime, which is
/// what Prism does with a setting it does not know.
pub fn play(slug: &str) {
    let bytes = bytes_for(slug).or_else(|| bytes_for("complete"));
    let Some(bytes) = bytes else {
        return;
    };
    #[cfg(target_os = "windows")]
    {
        // `pszSound` is declared `LPCWSTR`, but with `SND_MEMORY` Windows reads
        // it as a pointer to the bytes of the file, not as text (the
        // documentation says so outright: "the sound is played from memory, as
        // a wave image"). The `*const u8` signature is the honest one for a
        // byte buffer; no text is ever passed through this function.
        #[link(name = "winmm")]
        extern "system" {
            fn PlaySoundW(data: *const u8, module: isize, flags: u32) -> i32;
        }
        // SND_ASYNC | SND_MEMORY | SND_NODEFAULT: a sound that cannot be
        // played is silence, never the little ding of the system.
        const FLAGS: u32 = 0x0001 | 0x0004 | 0x0002;
        unsafe {
            PlaySoundW(bytes.as_ptr(), 0, FLAGS);
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = bytes;
    }
}

/// The chime of a file that is finished, in the choice the user made.
pub fn complete(choice: SoundChoice) {
    play(choice.slug());
}

/// The sound of a download that failed.
pub fn failed() {
    play("failed");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_choice_has_a_file_and_the_file_is_a_wav() {
        for choice in SoundChoice::ALL {
            let bytes =
                bytes_for(choice.slug()).unwrap_or_else(|| panic!("no file for {:?}", choice));
            // "RIFF" …. "WAVE": the two stamps of the format PlaySoundW wants.
            assert_eq!(&bytes[0..4], b"RIFF", "the header of {:?}", choice);
            assert_eq!(&bytes[8..12], b"WAVE", "the format of {:?}", choice);
        }
    }

    #[test]
    fn the_files_are_thirteen_with_unique_names() {
        let slugs: std::collections::BTreeSet<&str> =
            SOUNDS.iter().map(|sound| sound.slug).collect();
        assert_eq!(slugs.len(), SOUNDS.len(), "two files share a slug");
        assert!(slugs.contains("failed"));
        assert!(
            slugs.contains("queue"),
            "the file is kept for a queue that ends"
        );
        // The eleven completion chimes, and nothing else with the prefix.
        let chimes = slugs
            .iter()
            .filter(|slug| slug.starts_with("complete"))
            .count();
        assert_eq!(chimes, SoundChoice::ALL.len());
    }

    #[test]
    fn an_unknown_slug_falls_back_to_the_classic_chime() {
        assert!(bytes_for("does-not-exist").is_none());
        // `play` does not panic on it; the fallback is the same bytes as the
        // classic choice.
        assert_eq!(
            bytes_for(SoundChoice::Classic.slug()),
            bytes_for("complete")
        );
    }
}
