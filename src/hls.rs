//! HLS (`.m3u8`) playlist support.
//!
//! A playlist is either a *master* playlist (it lists other playlists, one per
//! quality) or a *media* playlist (it lists the segments of the stream). The
//! browser extension can hand a playlist to the app, and the app then
//! downloads the segments and joins them into one file.

use crate::engine::{origin_of, resolve_url};

/// A parsed playlist.
#[derive(Debug, Default)]
pub struct Playlist {
    /// The media playlist of a master playlist (the best quality variant).
    pub media_url: Option<String>,
    /// The segment URLs of a media playlist, in order.
    pub segments: Vec<String>,
    /// The duration of the stream in seconds (the sum of the `#EXTINF` values).
    pub duration: f64,
}

/// True when the URL points at a playlist.
pub fn is_playlist_url(url: &str) -> bool {
    let path = url.split(['?', '#']).next().unwrap_or(url).to_ascii_lowercase();
    path.ends_with(".m3u8") || path.ends_with(".m3u")
}

/// The name a playlist should be saved under (`.ts` instead of `.m3u8`).
pub fn media_file_name(file_name: &str) -> String {
    let lower = file_name.to_ascii_lowercase();
    if lower.ends_with(".m3u8") {
        let cut = file_name.len() - 5;
        return format!("{}.ts", &file_name[..cut]);
    }
    if lower.ends_with(".m3u") {
        let cut = file_name.len() - 4;
        return format!("{}.ts", &file_name[..cut]);
    }
    file_name.to_string()
}

/// Reads a playlist. `base_url` is the address the text came from; relative
/// names are resolved against it.
pub fn parse(text: &str, base_url: &str) -> Playlist {
    let origin = origin_of(base_url);
    let mut playlist = Playlist::default();
    let mut best_variant: Option<(u64, String)> = None;
    let mut variant_bandwidth = 0u64;
    let mut variant_pending = false;

    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('#') {
            if let Some(rest) = line.strip_prefix("#EXT-X-STREAM-INF:") {
                variant_pending = true;
                variant_bandwidth = attribute_u64(rest, "BANDWIDTH").unwrap_or(0);
            } else if let Some(rest) = line.strip_prefix("#EXTINF:") {
                if let Some(duration) = rest
                    .split(',')
                    .next()
                    .and_then(|d| d.trim().parse::<f64>().ok())
                {
                    playlist.duration += duration;
                }
            }
            continue;
        }
        let Some(url) = resolve_url(&origin, base_url, line) else {
            continue;
        };
        if variant_pending {
            // A quality variant of a master playlist: keep the best one.
            let better = match &best_variant {
                Some((bandwidth, _)) => variant_bandwidth > *bandwidth,
                None => true,
            };
            if better {
                best_variant = Some((variant_bandwidth, url));
            }
            variant_pending = false;
            variant_bandwidth = 0;
        } else {
            playlist.segments.push(url);
        }
    }

    playlist.media_url = best_variant.map(|(_, url)| url);
    playlist
}

/// Reads the value of an attribute of an `#EXT-X-STREAM-INF` line.
fn attribute_u64(text: &str, name: &str) -> Option<u64> {
    for part in text.split(',') {
        let part = part.trim();
        if let Some(value) = part.strip_prefix(name).and_then(|v| v.strip_prefix('=')) {
            return value.trim().parse::<u64>().ok();
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_media_playlist() {
        let text = "#EXTM3U\n#EXT-X-VERSION:3\n#EXTINF:9.009,\nseg0.ts\n#EXTINF:9.009,\nseg1.ts\n#EXT-X-ENDLIST\n";
        let playlist = parse(text, "https://cdn.example.com/video/index.m3u8");
        assert!(playlist.media_url.is_none());
        assert_eq!(
            playlist.segments,
            vec![
                "https://cdn.example.com/video/seg0.ts".to_string(),
                "https://cdn.example.com/video/seg1.ts".to_string(),
            ]
        );
        assert!((playlist.duration - 18.018).abs() < 0.001);
    }

    #[test]
    fn reads_a_master_playlist_and_keeps_the_best_variant() {
        let text = "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=800000,RESOLUTION=640x360\nlow.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=2400000,RESOLUTION=1280x720\nhigh.m3u8\n";
        let playlist = parse(text, "https://cdn.example.com/video/master.m3u8");
        assert_eq!(
            playlist.media_url.as_deref(),
            Some("https://cdn.example.com/video/high.m3u8")
        );
        assert!(playlist.segments.is_empty());
    }

    #[test]
    fn playlist_urls_are_recognised() {
        assert!(is_playlist_url("https://site/a/video.m3u8?token=1"));
        assert!(is_playlist_url("https://site/a/video.M3U8"));
        assert!(!is_playlist_url("https://site/a/video.mp4"));
    }

    #[test]
    fn media_files_are_named_after_the_stream() {
        assert_eq!(media_file_name("video.m3u8"), "video.ts");
        assert_eq!(media_file_name("Video.M3U8"), "Video.ts");
        assert_eq!(media_file_name("video.mp4"), "video.mp4");
    }
}
