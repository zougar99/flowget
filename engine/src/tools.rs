//! The external tools: yt-dlp (a video site into a file) and ffmpeg (two
//! tracks into one MP4).
//!
//! Both are the idea of FLEX (`src/ytdlp.cpp`): the program is never bundled —
//! the portable package stays small — but the app knows where to look for it,
//! can download the official build into its own folder, and can run it with a
//! console the user sees. What FLEX does in Win32 (`ConsoleProcess`,
//! `InstallFfmpeg`) is done here with `std::process` and the `zip` crate the
//! engine already uses.
//!
//! The search order is FLEX's, and it matters on a machine where the user
//! dropped a new `yt-dlp.exe` next to the app and an old one is on `PATH`:
//!
//! 1. the path the user set in Preferences;
//! 2. next to the executable (`flowget.exe`);
//! 3. in a `tools` folder next to the executable;
//! 4. in the per-user tool folder of the app (`%APPDATA%\FlowGet\tools`);
//! 5. on `PATH`.
//!
//! A tool that is found is *reported* with its version (`yt-dlp --version`),
//! so the Preferences page can say "2026.12.01" instead of "found".

use crate::model::app_data_dir;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Where the official builds come from.
///
/// yt-dlp publishes `yt-dlp.exe` on GitHub; ffmpeg's Windows "essentials" zip
/// is the one FLEX downloads (gyan.dev). Both can be replaced with
/// [`set_download_url`], which is what a mirror (or a test) uses.
pub const YTDLP_URL: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe";
pub const FFMPEG_URL: &str = "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip";

/// Which tool.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    YtDlp,
    Ffmpeg,
}

impl Tool {
    /// The name of the program on disk.
    pub fn program(self) -> &'static str {
        #[cfg(target_os = "windows")]
        match self {
            Tool::YtDlp => "yt-dlp.exe",
            Tool::Ffmpeg => "ffmpeg.exe",
        }
        #[cfg(not(target_os = "windows"))]
        match self {
            Tool::YtDlp => "yt-dlp",
            Tool::Ffmpeg => "ffmpeg",
        }
    }

    /// The name the user reads.
    pub fn label(self) -> &'static str {
        match self {
            Tool::YtDlp => "yt-dlp",
            Tool::Ffmpeg => "ffmpeg",
        }
    }

    /// The default address of its official build.
    pub fn url(self) -> &'static str {
        match self {
            Tool::YtDlp => YTDLP_URL,
            Tool::Ffmpeg => FFMPEG_URL,
        }
    }

    /// `true` when the official build is one executable (yt-dlp), `false` when
    /// it is an archive (ffmpeg's zip).
    pub fn is_single_file(self) -> bool {
        matches!(self, Tool::YtDlp)
    }

    /// The version argument, and the one that prints a short line.
    pub fn version_args(self) -> &'static [&'static str] {
        match self {
            Tool::YtDlp => &["--version"],
            Tool::Ffmpeg => &["-version"],
        }
    }
}

/// The folder the app owns: `%APPDATA%\FlowGet\tools` (the name FLEX uses,
/// with the name of this app).
pub fn tool_dir() -> PathBuf {
    let dir = app_data_dir().join("FlowGet").join("tools");
    let _ = fs::create_dir_all(&dir);
    dir
}

/// The program next to the executable, and in a `tools` folder next to it.
///
/// `current_exe` is a `Result` on purpose: the tests (and a library that is
/// not the app) have no executable of their own, and the search simply skips
/// those two places.
fn near_the_app(tool: Tool) -> Vec<PathBuf> {
    let mut places = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            places.push(dir.join(tool.program()));
            places.push(dir.join("tools").join(tool.program()));
        }
    }
    places
}

/// Where a tool is, in the order of the module comment.
///
/// `configured` is the path of the settings; it wins over everything (the user
/// who pointed at a program meant it).
pub fn find(tool: Tool, configured: &str) -> Option<PathBuf> {
    let configured = configured.trim();
    if !configured.is_empty() {
        let path = PathBuf::from(configured);
        if path.is_file() {
            return Some(path);
        }
    }
    for place in near_the_app(tool) {
        if place.is_file() {
            return Some(place);
        }
    }
    // The per-user folder: the program itself, and ffmpeg inside its own
    // subfolder (that is what the archive unpacks to).
    let dir = tool_dir();
    for place in [
        dir.join(tool.program()),
        dir.join("ffmpeg").join(tool.program()),
    ] {
        if place.is_file() {
            return Some(place);
        }
    }
    on_path(tool.program())
}

/// A program on `PATH` (the last resort).
fn on_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    for folder in std::env::split_paths(&path) {
        let candidate = folder.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// The path of a tool — the configured one, or [`find`].
pub fn locate(tool: Tool, configured: &str) -> Option<PathBuf> {
    find(tool, configured)
}

/// True when the tool can be started.
pub fn available(tool: Tool, configured: &str) -> bool {
    let Some(path) = locate(tool, configured) else {
        return false;
    };
    Command::new(path)
        .args(tool.version_args())
        .output()
        .map(|out| out.status.success())
        .unwrap_or(false)
}

/// The first line of the version the tool prints ("2026.12.01" for yt-dlp,
/// "ffmpeg version 7.1 ..." for ffmpeg), trimmed.
pub fn version(tool: Tool, configured: &str) -> Option<String> {
    let path = locate(tool, configured)?;
    let out = Command::new(path).args(tool.version_args()).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().next()?.trim().to_string();
    if line.is_empty() {
        None
    } else {
        Some(line)
    }
}

/// The arguments that make yt-dlp save a video into a file, with the sound
/// joined when ffmpeg is there.
///
/// The format is the best MP4 that already has both tracks; when only DASH
/// exists, yt-dlp downloads the two and hands them to ffmpeg itself (`--merge`
/// is implicit when `-f` names two streams). The output template puts the file
/// where the user asked, with the title of the video as the name.
pub fn ytdlp_args(url: &str, folder: &Path, ffmpeg: Option<&Path>) -> Vec<String> {
    let mut args = vec![
        "--no-playlist".to_string(),
        "--no-progress".to_string(),
        "-f".to_string(),
        "bv*+ba/b".to_string(),
        "-o".to_string(),
        folder
            .join("%(title).180B [%(id)s].%(ext)s")
            .to_string_lossy()
            .to_string(),
    ];
    if let Some(ffmpeg) = ffmpeg {
        // yt-dlp calls `ffmpeg` from `PATH` unless told otherwise.
        args.push("--ffmpeg-location".to_string());
        args.push(
            ffmpeg
                .parent()
                .map(|dir| dir.to_string_lossy().to_string())
                .unwrap_or_else(|| ffmpeg.to_string_lossy().to_string()),
        );
    }
    args.push(url.to_string());
    args
}

/// The address a tool is downloaded from, or its default (a test, or a mirror
/// set through the environment, replaces it).
pub fn download_url(tool: Tool) -> String {
    let key = match tool {
        Tool::YtDlp => "FLOWGET_YTDLP_URL",
        Tool::Ffmpeg => "FLOWGET_FFMPEG_URL",
    };
    std::env::var(key)
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| tool.url().to_string())
}

/// The `ffmpeg` path the merge should use: the found one, or the configured
/// string as it was typed (`merge` lets `PATH` resolve it).
pub fn ffmpeg_for_merge(configured: &str) -> String {
    if let Some(path) = locate(Tool::Ffmpeg, configured) {
        return path.to_string_lossy().to_string();
    }
    // Nothing was found: the bare name lets `PATH` try one more time (the
    // settings may point at a program that is installed later).
    let configured = configured.trim();
    if configured.is_empty() {
        "ffmpeg".to_string()
    } else {
        configured.to_string()
    }
}

/// The folder a download of the tool goes to temporarily (it is removed after
/// the unpack).
fn download_staging(tool: Tool) -> PathBuf {
    tool_dir().join(format!("{}-download", tool.label()))
}

/// Downloads a tool and puts the program in [`tool_dir`].
///
/// `progress(done, total)` runs while the archive comes down; `total` is 0
/// when the server did not say the size.
///
/// The download goes through the same engine as any other file (so a slow
/// mirror, a proxy and the retries are the engine's), and the archive is
/// unpacked with [`crate::engine::extract_archive`]: the zip crate is already
/// a dependency, and a path that tries to leave the folder is refused there.
///
/// `cancel` is checked between the blocks of the download.
pub fn install(
    tool: Tool,
    progress: &dyn Fn(u64, u64),
    cancel: &std::sync::atomic::AtomicBool,
    options: &crate::engine::EngineOptions,
) -> Result<PathBuf, String> {
    use crate::engine;
    use crate::model::Download;
    use std::sync::atomic::Ordering;

    let target_dir = tool_dir();
    let staging = download_staging(tool);
    let _ = fs::remove_dir_all(&staging);
    fs::create_dir_all(&staging).map_err(|e| format!("The tool folder cannot be created: {e}"))?;
    let url = download_url(tool);
    let name = if tool.is_single_file() {
        tool.program().to_string()
    } else {
        "tool.zip".to_string()
    };
    let archive = staging.join(&name);

    // The download is the engine's: the proxy, the retries and the timeouts of
    // a normal download, and no cutting (a build is one file of a few tens of
    // megabytes, and a mirror that does not do ranges is common).
    let mut options = options.clone();
    options.connections = 1;
    options.stop_at_bytes = None;
    let task = Download {
        url: url.clone(),
        filename: name.clone(),
        folder: staging.to_string_lossy().to_string(),
        ..Default::default()
    };
    let (rt, handle) = engine::spawn(task, options);
    // The window of the installer follows the same numbers as a download.
    loop {
        if cancel.load(Ordering::SeqCst) {
            rt.request_cancel();
            let _ = handle.join();
            let _ = fs::remove_dir_all(&staging);
            return Err("Stopped".to_string());
        }
        let live = rt.snapshot();
        progress(live.downloaded, live.total);
        if live.status != crate::engine::LiveStatus::Running {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(120));
    }
    let _ = handle.join();
    let live = rt.snapshot();
    if live.status != crate::engine::LiveStatus::Complete {
        let _ = fs::remove_dir_all(&staging);
        return Err(live
            .error
            .unwrap_or_else(|| "The tool was not downloaded.".to_string()));
    }
    if !archive.is_file() {
        let _ = fs::remove_dir_all(&staging);
        return Err("The tool was not downloaded.".to_string());
    }

    let installed = if tool.is_single_file() {
        let destination = target_dir.join(tool.program());
        if destination.exists() {
            let _ = fs::remove_file(&destination);
        }
        fs::rename(&archive, &destination)
            .map_err(|e| format!("The tool cannot be moved in place: {e}"))?;
        destination
    } else {
        let unpack = staging.join("unpack");
        engine::extract_archive(&archive, &unpack)?;
        // The archive has a folder of its own ("ffmpeg-7.1-essentials_build"):
        // the program is found wherever it landed.
        let found = search_recursive(&unpack, tool.program(), 0)
            .ok_or_else(|| "The archive does not carry the program.".to_string())?;
        let destination_dir = target_dir.join("ffmpeg");
        let _ = fs::remove_dir_all(&destination_dir);
        fs::create_dir_all(&destination_dir)
            .map_err(|e| format!("The tool folder cannot be created: {e}"))?;
        let destination = destination_dir.join(tool.program());
        fs::copy(&found, &destination)
            .map_err(|e| format!("The program cannot be copied out of the archive: {e}"))?;
        destination
    };
    let _ = fs::remove_dir_all(&staging);
    Ok(installed)
}

/// Reads a page with yt-dlp (`-J`: the info of the video as JSON) and returns
/// the formats a user can pick, the way the grabber shows them.
///
/// It is FLEX's `--dump-json` pass: yt-dlp does the page (the JavaScript, the
/// signature, the cookies of the browser), FlowGet only chooses. A format that
/// needs two downloads (a DASH video and its audio) is shown once, with the
/// note that yt-dlp will join them.
/// The `http_headers` of a format, as the (name, value) pairs the engine
/// takes. yt-dlp puts there the `Referer`, the `Origin` and the `User-Agent`
/// the CDN expects: downloading the URL without them is a 403 for most sites.
fn headers_of(format: &serde_json::Value) -> Vec<(String, String)> {
    let Some(map) = format.get("http_headers").and_then(|v| v.as_object()) else {
        return Vec::new();
    };
    // Only the headers that decide access: a captured `Accept-Encoding` or
    // `Cookie` belongs to yt-dlp, and the engine sets its own.
    const WANTED: [&str; 4] = ["User-Agent", "Referer", "Origin", "Accept-Language"];
    map.iter()
        .filter(|(name, _)| WANTED.iter().any(|w| w.eq_ignore_ascii_case(name)))
        .filter_map(|(name, value)| value.as_str().map(|text| (name.clone(), text.to_string())))
        .collect()
}

pub fn read_media(
    url: &str,
    ytdlp_path: &str,
    ffmpeg_path: &str,
) -> Result<Vec<crate::engine::GrabLink>, String> {
    let program = locate(Tool::YtDlp, ytdlp_path)
        .ok_or_else(|| "yt-dlp was not found: set its path in Preferences.".to_string())?;
    let ffmpeg = locate(Tool::Ffmpeg, ffmpeg_path);
    let mut command = Command::new(program);
    command
        .arg("-J")
        .arg("--no-playlist")
        .arg("--no-warnings")
        .arg(url);
    if let Some(ffmpeg) = &ffmpeg {
        command.arg("--ffmpeg-location").arg(
            ffmpeg
                .parent()
                .map(|dir| dir.to_string_lossy().to_string())
                .unwrap_or_else(|| ffmpeg.to_string_lossy().to_string()),
        );
    }
    let output = command
        .output()
        .map_err(|e| format!("yt-dlp could not be started: {e}"))?;
    if !output.status.success() {
        let text = String::from_utf8_lossy(&output.stderr);
        let line = text
            .lines()
            .rev()
            .find(|line| line.contains("ERROR"))
            .or_else(|| text.lines().last())
            .unwrap_or("yt-dlp failed")
            .trim()
            .to_string();
        return Err(line);
    }
    let info: serde_json::Value = serde_json::from_slice(&output.stdout)
        .map_err(|e| format!("yt-dlp gave an answer that is not JSON: {e}"))?;
    let title = info
        .get("title")
        .and_then(|value| value.as_str())
        .unwrap_or("video")
        .to_string();
    // The direct URLs (a site that gives one file) come first: they download
    // with the engine alone, without the tool.
    let mut items: Vec<crate::engine::GrabLink> = Vec::new();
    if let Some(direct) = info.get("url").and_then(|value| value.as_str()) {
        items.push(crate::engine::GrabLink {
            url: direct.to_string(),
            name: format!("{title}.{}", if ffmpeg.is_some() { "mp4" } else { "webm" }),
            category: crate::model::Category::Video,
            selected: true,
            headers: headers_of(&info),
        });
    }
    let formats = info
        .get("formats")
        .and_then(|value| value.as_array())
        .cloned()
        .unwrap_or_default();
    for format in formats.iter().rev() {
        let Some(link) = format.get("url").and_then(|value| value.as_str()) else {
            continue;
        };
        // A manifest is not a file: the engine downloads it, not the tool.
        if link.contains(".m3u8") || link.contains(".mpd") {
            continue;
        }
        let height = format.get("height").and_then(|value| value.as_u64());
        let ext = format
            .get("ext")
            .and_then(|value| value.as_str())
            .unwrap_or("mp4");
        let note = format
            .get("format_note")
            .and_then(|value| value.as_str())
            .unwrap_or("");
        let label = match height {
            Some(height) => format!("{height}p"),
            None => note.to_string(),
        };
        if label.is_empty() {
            continue;
        }
        // One row per resolution: the best URL of that height wins (the list
        // is walked from the best format down).
        if items
            .iter()
            .any(|item| item.name.starts_with(&format!("{title} {label}")))
        {
            continue;
        }
        items.push(crate::engine::GrabLink {
            url: link.to_string(),
            name: format!("{title} {label}.{ext}"),
            category: crate::model::Category::Video,
            selected: true,
            headers: headers_of(format),
        });
        if items.len() >= 30 {
            break;
        }
    }
    if items.is_empty() {
        return Err("yt-dlp found nothing to download here.".to_string());
    }
    Ok(items)
}

/// Looks for `name` in `dir`, four folders deep (the shape of an ffmpeg zip).
fn search_recursive(dir: &Path, name: &str, depth: usize) -> Option<PathBuf> {
    if depth > 4 {
        return None;
    }
    let entries = fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if let Some(found) = search_recursive(&path, name, depth + 1) {
                return Some(found);
            }
        } else if path
            .file_name()
            .map(|file| file.to_string_lossy().eq_ignore_ascii_case(name))
            .unwrap_or(false)
        {
            return Some(path);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_headers_yt_dlp_reports_reach_the_engine() {
        let format = serde_json::json!({
            "http_headers": {
                "User-Agent": "Mozilla/5.0 (a video player)",
                "Referer": "https://www.youtube.com/",
                "Origin": "https://www.youtube.com",
                "Accept-Encoding": "gzip, br",
                "Cookie": "secret"
            }
        });
        let headers = headers_of(&format);
        assert!(headers
            .iter()
            .any(|(n, v)| n == "Referer" && v == "https://www.youtube.com/"));
        assert!(headers
            .iter()
            .any(|(n, _)| n.eq_ignore_ascii_case("user-agent")));
        // What belongs to yt-dlp stays with yt-dlp.
        assert!(!headers.iter().any(|(n, _)| n == "Cookie"));
        assert!(!headers.iter().any(|(n, _)| n == "Accept-Encoding"));
        // A format with no headers is not an error.
        assert!(headers_of(&serde_json::json!({})).is_empty());
    }

    #[test]
    fn every_tool_has_a_name_and_an_address() {
        for tool in [Tool::YtDlp, Tool::Ffmpeg] {
            assert!(!tool.program().is_empty());
            assert!(tool.url().starts_with("https://"), "{tool:?}");
            assert!(!tool.version_args().is_empty());
        }
        assert!(Tool::YtDlp.is_single_file());
        assert!(!Tool::Ffmpeg.is_single_file());
    }

    #[test]
    fn a_configured_path_that_exists_wins() {
        // The test writes a file of its own: a "tool" that does not have to be
        // an executable, only a found path.
        let dir = std::env::temp_dir().join(format!("flowget-tools-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let fake = dir.join("my-yt-dlp");
        fs::write(&fake, b"#!/bin/sh\n").unwrap();
        let found = find(Tool::YtDlp, &fake.to_string_lossy());
        assert_eq!(found.as_deref(), Some(fake.as_path()));
        // A configured path that does not exist falls through to the search
        // (which cannot know the result of this machine, so only the type is
        // checked: an `Option`, never a panic).
        let _ = find(Tool::YtDlp, "C:/nowhere/yt-dlp.exe");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_arguments_of_yt_dlp_put_the_file_where_it_was_asked() {
        let folder = std::env::temp_dir();
        let args = ytdlp_args("https://youtu.be/x", &folder, None);
        assert!(args.iter().any(|arg| arg == "--no-playlist"));
        assert!(args.iter().any(|arg| arg == "bv*+ba/b"));
        // The output template is in the folder the caller gave.
        let out = args
            .iter()
            .position(|arg| arg == "-o")
            .map(|index| args[index + 1].clone())
            .expect("an -o");
        assert!(out.contains(&folder.to_string_lossy().to_string()), "{out}");
        // The address is the last argument: it follows all the options.
        assert_eq!(args.last().map(String::as_str), Some("https://youtu.be/x"));
        // With ffmpeg, its folder is handed to yt-dlp.
        let ffmpeg = folder.join("ffmpeg.exe");
        let args = ytdlp_args("https://youtu.be/x", &folder, Some(&ffmpeg));
        assert!(args.iter().any(|arg| arg == "--ffmpeg-location"));
        assert!(!args.iter().any(|arg| arg == "--no-ffmpeg"));
    }

    #[test]
    fn a_download_address_can_be_replaced_for_a_mirror() {
        // The environment is the same process the tests share: the key is set
        // and restored, so the other tests see the default.
        let before = std::env::var("FLOWGET_YTDLP_URL").ok();
        std::env::set_var("FLOWGET_YTDLP_URL", "https://mirror.test/yt-dlp.exe");
        assert_eq!(download_url(Tool::YtDlp), "https://mirror.test/yt-dlp.exe");
        // ffmpeg keeps its own default: the keys are separate.
        assert_eq!(download_url(Tool::Ffmpeg), FFMPEG_URL);
        match before {
            Some(value) => std::env::set_var("FLOWGET_YTDLP_URL", value),
            None => std::env::remove_var("FLOWGET_YTDLP_URL"),
        }
    }

    #[test]
    fn a_tool_folder_is_under_the_data_folder_of_the_app() {
        let dir = tool_dir();
        assert!(dir.ends_with("tools"), "{}", dir.display());
        assert!(dir.is_dir(), "the folder is created on demand");
    }
}
