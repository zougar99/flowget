//! magnet: and .torrent links.
//!
//! FlowGet's engine downloads over HTTP(S) only. Rather than fail silently or
//! hand a magnet link to the browser (which would download the metadata file
//! again), this module recognises torrent links early and gives the user one
//! clear answer: pass them to a real torrent client.
//!
//! An optional external handler can be configured; when it is set, the link is
//! handed to that program with `open`. No peer-to-peer code lives in FlowGet.

use std::path::Path;
use std::process::Command;

/// The kind of torrent link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Magnet,
    File,
}

/// Recognise a torrent link by its scheme or file name.
pub fn recognise(url: &str) -> Option<Kind> {
    let text = url.trim();
    let lower = text.to_ascii_lowercase();
    if lower.starts_with("magnet:") {
        return Some(Kind::Magnet);
    }
    if lower.starts_with("http://") || lower.starts_with("https://") {
        let path = lower.split('?').next().unwrap_or(&lower);
        if path.ends_with(".torrent") {
            return Some(Kind::File);
        }
    } else if lower.ends_with(".torrent")
        || Path::new(text)
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("torrent"))
    {
        return Some(Kind::File);
    }
    None
}

/// The message shown when a torrent link arrives.
pub fn message(kind: Kind) -> &'static str {
    match kind {
        Kind::Magnet => "magnet links need a torrent client (qBittorrent, Transmission). Set an external handler in Preferences, or open the link in your torrent app.",
        Kind::File => ".torrent files need a torrent client. Set an external handler in Preferences, or open the file in your torrent app.",
    }
}

/// Hand the link to an external program. On Windows the default handler is
/// used when no program is configured.
pub fn open_externally(url: &str, handler: &str) -> Result<(), String> {
    let handler = handler.trim();
    #[cfg(windows)]
    {
        if handler.is_empty() {
            Command::new("cmd")
                .args(["/C", "start", "", url])
                .spawn()
                .map(|_| ())
                .map_err(|e| e.to_string())
        } else {
            Command::new(handler)
                .arg(url)
                .spawn()
                .map(|_| ())
                .map_err(|e| e.to_string())
        }
    }
    #[cfg(not(windows))]
    {
        if handler.is_empty() {
            Command::new("xdg-open")
                .arg(url)
                .spawn()
                .map(|_| ())
                .map_err(|e| e.to_string())
        } else {
            Command::new(handler)
                .arg(url)
                .spawn()
                .map(|_| ())
                .map_err(|e| e.to_string())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn magnet_links_are_recognised() {
        assert_eq!(
            recognise("magnet:?xt=urn:btih:ABC123&dn=file"),
            Some(Kind::Magnet)
        );
    }

    #[test]
    fn torrent_files_are_recognised() {
        assert_eq!(
            recognise("https://site.com/ubuntu.torrent"),
            Some(Kind::File)
        );
        assert_eq!(recognise("C:\\Downloads\\ubuntu.torrent"), Some(Kind::File));
    }

    #[test]
    fn normal_links_are_not_torrents() {
        assert_eq!(recognise("https://site.com/file.zip"), None);
        assert_eq!(recognise("ftp://site.com/file.iso"), None);
        assert_eq!(recognise("magnets://site.com"), None);
    }

    #[test]
    fn the_message_explains_what_to_do() {
        assert!(message(Kind::Magnet).contains("torrent client"));
        assert!(message(Kind::File).contains("torrent client"));
    }
}
