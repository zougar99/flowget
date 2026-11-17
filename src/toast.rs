//! The notifications of Windows.
//!
//! The toast of Windows is shown by a small script of PowerShell: the
//! notification is a part of the system, so the program does not have to
//! carry a library of its own and does not have to be built against the
//! headers of the Windows SDK.
//!
//! The script runs hidden and quits as soon as the notification is on the
//! screen, so it never bothers the user.

use std::path::PathBuf;

/// The name that is shown on the toast.
pub const APP_TITLE: &str = "FlowGet";

/// Shows a toast of Windows.
///
/// The path of the file is the one that is opened when the user clicks on
/// the notification. It is optional.
pub fn show(title: &str, message: &str, path: Option<&PathBuf>) {
    let title = title.to_string();
    let message = message.to_string();
    let path = path.cloned();
    // A thread of its own: the toast must not hold the window.
    let _ = std::thread::Builder::new()
        .name("flowget-toast".to_string())
        .spawn(move || {
            show_now(&title, &message, path.as_ref());
        });
}

/// The call to Windows itself.
#[cfg(target_os = "windows")]
fn show_now(title: &str, message: &str, path: Option<&PathBuf>) {
    let argument = match path {
        Some(path) => path.to_string_lossy().to_string(),
        None => String::new(),
    };
    let title = escape(title);
    let message = escape(message);
    let argument = escape(&argument);

    // The XML of the toast: the notification of Windows is built from it.
    let xml = format!(
        "<toast launch=\"{argument}\"><visual><binding template=\"ToastGeneric\">\
         <text>{title}</text><text>{message}</text></binding></visual></toast>"
    );
    // The script carries the XML in base64, so no quote of it can break it.
    let xml = base64(&xml);

    let script = format!(
        r#"
$ErrorActionPreference = 'Stop'
try {{
  [Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] | Out-Null
  [Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom, ContentType = WindowsRuntime] | Out-Null
  $xml = [System.Convert]::FromBase64String('{xml}')
  $doc = New-Object Windows.Data.Xml.Dom.XmlDocument
  $doc.LoadXml([System.Text.Encoding]::UTF8.GetString($xml))
  $toast = New-Object Windows.UI.Notifications.ToastNotification $doc
  [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('FlowGet').Show($toast)
}} catch {{}}
"#
    );

    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let _ = std::process::Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            &script,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

/// The toast does nothing when the system is not Windows.
#[cfg(not(target_os = "windows"))]
fn show_now(_title: &str, _message: &str, _path: Option<&PathBuf>) {}

/// The bytes of a text, in base64, so the script carries no quote.
#[cfg(target_os = "windows")]
fn base64(text: &str) -> String {
    const ALPHABET: &[u8; 64] =
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let bytes = text.as_bytes();
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(ALPHABET[(triple >> 18) as usize & 63] as char);
        out.push(ALPHABET[(triple >> 12) as usize & 63] as char);
        if chunk.len() > 1 {
            out.push(ALPHABET[(triple >> 6) as usize & 63] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(ALPHABET[triple as usize & 63] as char);
        } else {
            out.push('=');
        }
    }
    out
}

/// The characters that would break the XML are taken out.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if (c as u32) < 0x20 && c != '\n' && c != '\r' && c != '\t' => {}
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_xml_is_not_broken_by_the_text() {
        assert_eq!(escape("a & b"), "a &amp; b");
        assert_eq!(escape("<tag>"), "&lt;tag&gt;");
        assert_eq!(escape("say \"hi\""), "say &quot;hi&quot;");
        // The name of a file can carry everything.
        let name = escape(r#"C:\Downloads\a&b "x".zip"#);
        assert!(!name.contains('<'));
        assert!(!name.contains('>'));
    }

    #[test]
    fn the_title_of_the_app_is_used() {
        assert_eq!(APP_TITLE, "FlowGet");
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn the_base64_is_the_one_of_everybody() {
        // The three letters of "abc" are "YWJj".
        assert_eq!(base64("abc"), "YWJj");
        assert_eq!(base64("a"), "YQ==");
        assert_eq!(base64("ab"), "YWI=");
        assert_eq!(base64(""), "");
    }
}
