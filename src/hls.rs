//! HLS (`.m3u8`) playlist support.
//!
//! A playlist is either a *master* playlist (it lists other playlists, one per
//! quality) or a *media* playlist (it lists the segments of the stream). The
//! browser extension can hand a playlist to the app, and the app then
//! downloads the segments and joins them into one file.

use crate::engine::{origin_of, resolve_url};

/// How a segment is protected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SegmentKey {
    /// AES-128-CBC with a key file. The IV is the one of the tag, or the media
    /// sequence number of the segment when the tag has none (RFC 8216).
    Aes128 {
        key_uri: String,
        iv: Option<[u8; 16]>,
    },
    /// A method this build cannot open (SAMPLE-AES and friends): the download
    /// is refused with a sentence instead of writing a file no player reads.
    Unsupported(String),
}

/// One segment of a media playlist.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Segment {
    pub url: String,
    /// None means "in the clear".
    pub key: Option<SegmentKey>,
    /// The media sequence number (the default IV of AES-128).
    pub sequence: u64,
}

/// A parsed playlist.
#[derive(Debug, Default)]
pub struct Playlist {
    /// The media playlist of a master playlist (the best quality variant).
    pub media_url: Option<String>,
    /// The segments of a media playlist, in order.
    pub segments: Vec<Segment>,
    /// The duration of the stream in seconds (the sum of the `#EXTINF` values).
    pub duration: f64,
    /// The initialization segment of an fMP4 stream (`#EXT-X-MAP`): it has to
    /// be joined before the first segment.
    pub map_url: Option<String>,
    /// The segments are byte ranges of one file (`#EXT-X-BYTERANGE`), which
    /// needs a `Range` request per segment.
    pub byte_ranges: bool,
}

impl Playlist {
    /// The sentence of the first method this build cannot open, if any.
    pub fn unsupported_encryption(&self) -> Option<&str> {
        self.segments.iter().find_map(|segment| match &segment.key {
            Some(SegmentKey::Unsupported(method)) => Some(method.as_str()),
            _ => None,
        })
    }
}

/// True when the URL points at a playlist.
pub fn is_playlist_url(url: &str) -> bool {
    let path = url
        .split(['?', '#'])
        .next()
        .unwrap_or(url)
        .to_ascii_lowercase();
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
    let mut current_key: Option<SegmentKey> = None;
    let mut media_sequence: u64 = 0;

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
            } else if let Some(rest) = line.strip_prefix("#EXT-X-MEDIA-SEQUENCE:") {
                media_sequence = rest.trim().parse::<u64>().unwrap_or(0);
            } else if let Some(rest) = line.strip_prefix("#EXT-X-KEY:") {
                current_key = parse_key(rest, &origin, base_url);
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
            let sequence = media_sequence + playlist.segments.len() as u64;
            playlist.segments.push(Segment {
                url,
                key: current_key.clone(),
                sequence,
            });
        }
    }

    playlist.media_url = best_variant.map(|(_, url)| url);
    playlist
}

/// The key tag of a segment.
fn parse_key(text: &str, origin: &str, base_url: &str) -> Option<SegmentKey> {
    let method = attribute(text, "METHOD").unwrap_or_default();
    if method.eq_ignore_ascii_case("NONE") || method.is_empty() {
        return None;
    }
    let uri = attribute(text, "URI").unwrap_or_default();
    if !method.eq_ignore_ascii_case("AES-128") {
        return Some(SegmentKey::Unsupported(method));
    }
    let key_uri = resolve_url(origin, base_url, &uri)?;
    let iv = attribute(text, "IV").and_then(|value| parse_iv(&value));
    Some(SegmentKey::Aes128 { key_uri, iv })
}

/// The 16 bytes of an `IV=0x...` of a playlist.
fn parse_iv(value: &str) -> Option<[u8; 16]> {
    let digits = value
        .trim()
        .strip_prefix("0x")
        .or_else(|| value.trim().strip_prefix("0X"))
        .unwrap_or(value.trim());
    if digits.len() != 32 {
        return None;
    }
    let mut iv = [0u8; 16];
    for (index, byte) in iv.iter_mut().enumerate() {
        let pair = &digits[index * 2..index * 2 + 2];
        *byte = u8::from_str_radix(pair, 16).ok()?;
    }
    Some(iv)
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
        let urls: Vec<&str> = playlist.segments.iter().map(|s| s.url.as_str()).collect();
        assert_eq!(
            urls,
            vec![
                "https://cdn.example.com/video/seg0.ts",
                "https://cdn.example.com/video/seg1.ts"
            ]
        );
        assert!(playlist
            .segments
            .iter()
            .all(|segment| segment.key.is_none()));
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
    fn an_encrypted_stream_keeps_its_key_and_iv() {
        let text = "#EXTM3U\n#EXT-X-MEDIA-SEQUENCE:7\n#EXT-X-KEY:METHOD=AES-128,URI=\"key.bin\",IV=0x000102030405060708090a0b0c0d0e0f\n#EXTINF:4,\nseg0.ts\n#EXTINF:4,\nseg1.ts\n";
        let playlist = parse(text, "https://cdn.example.com/v/index.m3u8");
        assert_eq!(playlist.unsupported_encryption(), None);
        let first = &playlist.segments[0];
        assert_eq!(first.sequence, 7);
        assert_eq!(
            first.key,
            Some(SegmentKey::Aes128 {
                key_uri: "https://cdn.example.com/v/key.bin".to_string(),
                iv: Some([
                    0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c,
                    0x0d, 0x0e, 0x0f
                ]),
            })
        );
        // The second segment has no IV of its own: it is the media sequence.
        assert_eq!(playlist.segments[1].sequence, 8);
    }

    #[test]
    fn a_method_this_build_cannot_open_is_reported() {
        let text = "#EXTM3U\n#EXT-X-KEY:METHOD=SAMPLE-AES,URI=\"skd://x\"\n#EXTINF:4,\nseg0.ts\n";
        let playlist = parse(text, "https://cdn.example.com/v/index.m3u8");
        assert_eq!(playlist.unsupported_encryption(), Some("SAMPLE-AES"));
        // `METHOD=NONE` puts the stream back in the clear.
        let plain = "#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"k\",IV=0x000102030405060708090a0b0c0d0e0f\n#EXT-X-KEY:METHOD=NONE\n#EXTINF:4,\nseg0.ts\n";
        let playlist = parse(plain, "https://cdn.example.com/v/index.m3u8");
        assert!(playlist.segments[0].key.is_none());
    }

    #[test]
    fn byte_ranges_and_the_init_segment_are_seen() {
        let text =
            "#EXTM3U\n#EXT-X-MAP:URI=\"init.mp4\"\n#EXT-X-BYTERANGE:1000@0\n#EXTINF:4,\nmain.mp4\n";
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
