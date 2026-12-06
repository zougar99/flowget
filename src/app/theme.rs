//! The colours and the small text helpers of the window.
//!
//! They were the first block of `app.rs`: every one of them is a pure
//! function of the theme (or of a number), so the file that draws a download
//! row does not need to know how a byte count is shortened. Moving them here
//! takes nothing from the window and gives the rest of the module a place to
//! grow.

use crate::design;
use crate::model::{Category, Theme};
use eframe::egui;
use eframe::egui::{Color32, Rect, Vec2};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// The accent in force (the one the user picked in Preferences). It is a
/// function and not a constant since Prism's six presets arrived: the painters
/// ask [`design::accent`], which the window registers once per frame.
pub(super) fn accent() -> Color32 {
    design::accent()
}

/// The status tokens of the design system, for the place that has no theme at
/// hand: a toast painted before the frame knows the theme, or a test.
pub(super) fn green() -> Color32 {
    design::status_tone(design::StatusTone::Done, dark_mode())
}
pub(super) fn amber() -> Color32 {
    design::status_tone(design::StatusTone::Waiting, dark_mode())
}
pub(super) fn red() -> Color32 {
    design::status_tone(design::StatusTone::Failed, dark_mode())
}

pub(super) fn dark_mode() -> bool {
    DARK_MODE.load(Ordering::Relaxed)
}
/// The colour of the text in the window.
pub(super) fn text_color() -> Color32 {
    if DARK_MODE.load(Ordering::Relaxed) {
        Color32::from_rgb(0xE7, 0xEA, 0xF0)
    } else {
        TEXT
    }
}
/// The soft accent (the chosen row, the chosen category).
/// The colour of a category, from the plain bytes the domain keeps.
///
/// `model::Category` carries `rgb()` and not a `Color32`: the model is the
/// part of the tree that a build with no window must still be able to use
/// (the tests, a future head-less server), and a colour of `egui` there would
/// drag the whole toolkit in. The palette itself has not moved.
pub(super) fn category_color(category: Category) -> Color32 {
    let [r, g, b] = category.rgb();
    Color32::from_rgb(r, g, b)
}

pub(super) fn accent_soft_color(theme: Theme) -> Color32 {
    match theme {
        Theme::Light => design::accent_soft(),
        Theme::Dark => Color32::from_rgb(0x24, 0x26, 0x42),
    }
}
/// The colour of the accent text (the column that is sorted).
pub(super) fn accent_text_color() -> Color32 {
    if DARK_MODE.load(Ordering::Relaxed) {
        Color32::from_rgb(0xA5, 0xB4, 0xFC)
    } else {
        design::accent_deep()
    }
}
/// The accent as a gradient: `--gradient-accent` and `--progress-fill` of
/// Prism. The second stop is the accent mixed a quarter towards white on the
/// dark theme (a beam has a bright end) and towards black on the light one.
///
/// It is drawn as a horizontal gradient in two bands; egui has no mesh
/// gradient on a rectangle without a texture, and two bands at this size read
/// as one smooth ramp.
pub(super) fn paint_accent_gradient(painter: &egui::Painter, rect: Rect, radius: f32) {
    let start = accent();
    let end = design::mix(
        start,
        if dark_mode() { WHITE } else { Color32::BLACK },
        0.22,
    );
    let middle = design::mix(start, end, 0.5);
    let half = rect.width() / 2.0;
    painter.rect_filled(
        Rect::from_min_size(rect.min, Vec2::new(half, rect.height())),
        egui::CornerRadius {
            nw: radius as u8,
            sw: radius as u8,
            ne: 0,
            se: 0,
        },
        start,
    );
    painter.rect_filled(
        Rect::from_min_size(
            egui::pos2(rect.left() + half, rect.top()),
            Vec2::new(half, rect.height()),
        ),
        egui::CornerRadius {
            nw: 0,
            sw: 0,
            ne: radius as u8,
            se: radius as u8,
        },
        middle,
    );
    // A soft cap at the far end, so the ramp does not stop on a hard edge.
    painter.rect_filled(
        Rect::from_min_size(
            egui::pos2(rect.right() - 3.0, rect.top()),
            Vec2::new(3.0, rect.height()),
        ),
        egui::CornerRadius {
            nw: 0,
            sw: 0,
            ne: radius as u8,
            se: radius as u8,
        },
        end,
    );
}
/// The colour of the quiet text in the window.
pub(super) fn muted_color() -> Color32 {
    if DARK_MODE.load(Ordering::Relaxed) {
        Color32::from_rgb(0x94, 0x9D, 0xAE)
    } else {
        MUTED
    }
}
/// "just now", "3 minutes ago", ...
pub(super) fn describe_ago(elapsed: Duration) -> String {
    let seconds = elapsed.as_secs();
    if seconds < 5 {
        "just now".to_string()
    } else if seconds < 60 {
        format!("{seconds} seconds ago")
    } else if seconds < 3600 {
        let minutes = seconds / 60;
        format!(
            "{minutes} minute{} ago",
            if minutes == 1 { "" } else { "s" }
        )
    } else {
        let hours = seconds / 3600;
        format!("{hours} hour{} ago", if hours == 1 { "" } else { "s" })
    }
}
pub(super) fn short_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.1} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}
pub(super) fn domain_of(url: &str) -> String {
    let after = url
        .split("://")
        .nth(1)
        .unwrap_or(url)
        .split('/')
        .next()
        .unwrap_or(url);
    after.to_string()
}
pub(super) fn save_png(path: &Path, image: &egui::ColorImage) -> Result<(), String> {
    let [width, height] = image.size;
    let mut buffer = Vec::with_capacity(width * height * 4);
    for pixel in &image.pixels {
        let [r, g, b, a] = pixel.to_array();
        buffer.extend_from_slice(&[r, g, b, a]);
    }
    let rgba = image::RgbaImage::from_raw(width as u32, height as u32, buffer)
        .ok_or_else(|| "the picture had an unexpected size".to_string())?;
    rgba.save(path).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------- the palette

/// True when the dark theme is on. The painted parts of the window follow it.
pub(super) static DARK_MODE: AtomicBool = AtomicBool::new(false);

/// The window behind everything: the canvas the glass sits on.
pub(super) const BG: Color32 = Color32::from_rgb(0xE6, 0xE8, 0xEE);
/// A raised sheet (the light theme's cards are white porcelain).
pub(super) const WHITE: Color32 = Color32::WHITE;

pub(super) const SIDEBAR: Color32 = Color32::from_rgb(0xF8, 0xF9, 0xFC); // --glass-tint, light
pub(super) const MENU_BG: Color32 = Color32::from_rgb(0xFF, 0xFF, 0xFF); // --surface-overlay
pub(super) const BORDER: Color32 = Color32::from_rgb(0xE3, 0xE5, 0xEB); // --border-default, light
pub(super) const GRID: Color32 = Color32::from_rgb(0xF0, 0xF1, 0xF5); // --divider, light
pub(super) const TEXT: Color32 = Color32::from_rgb(0x11, 0x13, 0x18); // --text-primary, light
pub(super) const MUTED: Color32 = Color32::from_rgb(0x5E, 0x63, 0x73); // --text-tertiary, light
