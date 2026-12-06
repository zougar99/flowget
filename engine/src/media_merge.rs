//! Joining separate DASH video + audio tracks into one MP4 file.
//!
//! YouTube and many sites serve a video-only track and an audio-only track.
//! The app downloads both; this module joins them with `ffmpeg` when it is
//! installed. The copy mode (`-c copy`) is used first: it is instant and loses
//! no quality. If it fails (some codecs need a real re-encode), the caller can
//! retry with `reencode = true`.
//!
//! ffmpeg is never bundled: the user points at it in Preferences, or it is
//! taken from `PATH`. This keeps the portable package small.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Where the ffmpeg program is found: the path of the settings, the one the
/// tool search of `crate::tools` found (next to the app, its tool folder,
/// `PATH`), or the bare name for `PATH` to resolve.
pub fn ffmpeg_program(configured: &str) -> String {
    crate::tools::ffmpeg_for_merge(configured)
}

/// True when ffmpeg can be started (a configured path, a found one, or one on
/// `PATH`).
pub fn ffmpeg_available(configured: &str) -> bool {
    Command::new(ffmpeg_program(configured))
        .arg("-version")
        .output()
        .map(|out| out.status.success())
        .unwrap_or(false)
}

/// A pair of DASH tracks that can be joined.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DashPair {
    pub video: PathBuf,
    pub audio: PathBuf,
    pub output: PathBuf,
}

impl DashPair {
    pub fn new(
        video: impl Into<PathBuf>,
        audio: impl Into<PathBuf>,
        output: impl Into<PathBuf>,
    ) -> Self {
        Self {
            video: video.into(),
            audio: audio.into(),
            output: output.into(),
        }
    }

    /// The arguments passed to ffmpeg. `reencode` switches from stream copy
    /// to a real encode (slower, but works when copy is not possible).
    pub fn args(&self, reencode: bool) -> Vec<String> {
        let mut args = vec![
            "-y".to_string(),
            "-i".to_string(),
            self.video.to_string_lossy().to_string(),
            "-i".to_string(),
            self.audio.to_string_lossy().to_string(),
        ];
        if reencode {
            args.extend([
                "-c:v".to_string(),
                "libx264".to_string(),
                "-c:a".to_string(),
                "aac".to_string(),
            ]);
        } else {
            args.extend(["-c".to_string(), "copy".to_string()]);
        }
        args.extend([
            "-movflags".to_string(),
            "+faststart".to_string(),
            self.output.to_string_lossy().to_string(),
        ]);
        args
    }

    /// Joins the two tracks. Tries stream copy, then a re-encode on failure.
    pub fn merge(&self, configured_ffmpeg: &str) -> Result<PathBuf, String> {
        if !self.video.exists() {
            return Err(format!("video track not found: {}", self.video.display()));
        }
        if !self.audio.exists() {
            return Err(format!("audio track not found: {}", self.audio.display()));
        }
        if let Some(parent) = self.output.parent() {
            if !parent.as_os_str().is_empty() && !parent.exists() {
                let _ = std::fs::create_dir_all(parent);
            }
        }
        let program = ffmpeg_program(configured_ffmpeg);
        let mut last = String::new();
        for reencode in [false, true] {
            match Command::new(&program).args(self.args(reencode)).output() {
                Ok(out) if out.status.success() => return Ok(self.output.clone()),
                Ok(out) => {
                    last = String::from_utf8_lossy(&out.stderr).trim().to_string();
                }
                Err(err) => {
                    last = format!("{program}: {err}");
                    break;
                }
            }
        }
        if last.is_empty() {
            last = "ffmpeg failed".to_string();
        }
        Err(last)
    }
}

/// Which half of a pair a name belongs to, from the extension of the file:
/// `mp4`/`webm` is the video, `m4a`/`mp3`/`opus` the audio. It is what tells
/// the two rows of a pair apart when both are in the list.
pub fn track_of(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .as_deref()
    {
        Some("m4a" | "mp3" | "opus" | "aac" | "ogg") => "audio",
        _ => "video",
    }
}

/// True when the two names look like the video and the audio of one item.
pub fn looks_like_dash_pair(video: &Path, audio: &Path) -> bool {
    let a = video.to_string_lossy().to_ascii_lowercase();
    let b = audio.to_string_lossy().to_ascii_lowercase();
    (a.contains("video") || a.contains("1080") || a.contains("720"))
        && (b.contains("audio") || b.contains("mp3") || b.contains("m4a"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_command_copies_streams_by_default() {
        let pair = DashPair::new("v.mp4", "a.m4a", "out.mp4");
        let args = pair.args(false);
        assert!(args.contains(&"-c".to_string()));
        assert!(args.contains(&"copy".to_string()));
        assert!(!args.contains(&"libx264".to_string()));
        assert_eq!(args.last().unwrap(), "out.mp4");
    }

    #[test]
    fn the_command_can_reencode() {
        let pair = DashPair::new("v.mp4", "a.m4a", "out.mp4");
        let args = pair.args(true);
        assert!(args.contains(&"libx264".to_string()));
        assert!(args.contains(&"aac".to_string()));
        assert!(!args.contains(&"copy".to_string()));
    }

    #[test]
    fn the_ffmpeg_program_uses_path_when_unset() {
        assert_eq!(ffmpeg_program(""), "ffmpeg");
        assert_eq!(
            ffmpeg_program("  C:\\ffmpeg\\ffmpeg.exe  "),
            "C:\\ffmpeg\\ffmpeg.exe"
        );
    }

    #[test]
    fn a_track_is_told_by_its_extension() {
        assert_eq!(track_of(Path::new("film.video.mp4")), "video");
        assert_eq!(track_of(Path::new("film.audio.m4a")), "audio");
        assert_eq!(track_of(Path::new("song.MP3")), "audio");
        assert_eq!(track_of(Path::new("no-extension")), "video");
    }

    #[test]
    fn dash_pairs_are_recognised_by_name() {
        assert!(looks_like_dash_pair(
            Path::new("clip_1080p_video.mp4"),
            Path::new("clip_audio.m4a")
        ));
        assert!(!looks_like_dash_pair(
            Path::new("movie.mp4"),
            Path::new("song.mp3")
        ));
    }
}
