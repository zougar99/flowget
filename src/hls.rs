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
    /// The initialization segment of an fMP4 stream (`#EXT-X-MAP`): it has to
    /// be joined before the first segment.
    pub map_url: Option<String>,
    /// The stream is encrypted (`#EXT-X-KEY` with a method other than NONE).
    pub encrypted: bool,
    /// The segments are byte ranges of one file (`#EXT-X-BYTERANGE`), which
    /// needs a `Range` request per segment.
    pub byte_ranges: bool,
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
            } else if let Some(rest) = line.strip_prefix("#EXT-X-KEY:") {
                // `METHOD=NONE` clears the encryption; anything else means the
                // segments are ciphertext that a plain join cannot play.
                let method = attribute(rest, "METHOD").unwrap_or_default();
                if !method.eq_ignore_ascii_case("NONE") {
                    playlist.encrypted = true;
                }
            } else if line.starts_with("#EXT-X-BYTERANGE:") {
                playlist.byte_ranges = true;
            } else if let Some(rest) = line.strip_prefix("#EXT-X-MAP:") {
                if let Some(uri) = attribute(rest, "URI") {
                    playlist.map_url = resolve_url(&origin, base_url, &uri);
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
    attribute(text, name).and_then(|value| value.parse::<u64>().ok())
}

/// Reads one attribute of a tag (`METHOD=AES-128`, `URI="init.mp4"`).
fn attribute(text: &str, name: &str) -> Option<String> {
    for part in text.split(',') {
        let part = part.trim();
        if let Some(value) = part.strip_prefix(name).and_then(|v| v.strip_prefix('=')) {
            let value = value.trim().trim_matches('"').trim();
            if !value.is_empty() {
                return Some(value.to_string());
            }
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
    fn an_encrypted_stream_says_so() {
        let text = "#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"key.bin\"\n#EXTINF:4,\nseg0.ts\n#EXT-X-KEY:METHOD=NONE\n";
        assert!(parse(text, "https://cdn.example.com/v/index.m3u8").encrypted);
        // `METHOD=NONE` turns the encryption off again.
        let plain = "#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"k\"\n#EXT-X-KEY:METHOD=NONE\n#EXTINF:4,\nseg0.ts\n";
        let playlist = parse(plain, "https://cdn.example.com/v/index.m3u8");
        assert!(playlist.encrypted, "the first key still marks the stream");
    }

    #[test]
    fn byte_ranges_and_the_init_segment_are_seen() {
        let text = "#EXTM3U\n#EXT-X-MAP:URI=\"init.mp4\"\n#EXT-X-BYTERANGE:1000@0\n#EXTINF:4,\nmain.mp4\n";
        let playlist = parse(text, "https://cdn.example.com/f/index.m3u8");
        assert!(playlist.byte_ranges);
        assert_eq!(
            playlist.map_url.as_deref(),
            Some("https://cdn.example.com/f/init.mp4")
        );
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
