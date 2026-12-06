//! The design layer of the window: the tokens and the small painters that make
//! FlowGet look and move the way Prism does.
//!
//! Prism (github.com/FortoGraphy/prism-download-manager) keeps its look in
//! `app/src/design/tokens.css`: a 4 px grid, a five-step motion scale, three
//! easings, six accent presets and an eight-colour "prism spectrum" that is
//! used for the connections only. egui has no CSS, so the same numbers live
//! here as Rust constants, and every animation is a pure function of `time`:
//! the frame asks for the value at `t`. Nothing is stored, nothing is ticked,
//! and the window already repaints while a download runs
//! (`ctx.request_repaint()` in `FlowGetApp::update`), so the animations cost no
//! timer of their own.
//!
//! `design.rs` was the first quarter of the port; the rest of Prism's design
//! system lives where it is used, because in egui a widget *is* the code that
//! paints it: the toasts and the welcome are in `app.rs` next to the windows,
//! the mini window is a second viewport (`draw_mini`), and the power calls are
//! in `power.rs`. What stayed here is what more than one painter asks for.
//!
//! The three rules of the palette, taken from `docs/design-system.md`:
//!   1. the accent is for what is *happening*; a finished file is calm;
//!   2. the spectrum is for *connections* — never for a button, a label or a
//!      status;
//!   3. a status is always told by colour **and** text, never by colour alone.
//!
//! The user chooses three of these: the **accent** (six presets, `tokens.css`
//! §accents), the **motion** (full / reduced / off) and the **density** of the
//! list. The first two live here, because they are the same decision for every
//! painter: `design::accent()`, and `design::motion()` which shuts the loops
//! down without touching the values.
#![allow(dead_code)]

use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2};
use std::sync::atomic::{AtomicU8, Ordering};

// ---------------------------------------------------------------------------
// 0. The three choices of the window
// ---------------------------------------------------------------------------

/// The six accents of Prism (`tokens.css` §1.2, "Prism spectrum" presets).
/// The first one is FlowGet's own indigo; the other five are the ones Prism
/// offers in Settings → Appearance.
pub const ACCENTS: [Color32; 6] = [
    Color32::from_rgb(0x8E, 0x8C, 0xFF), // prism: the signature violet-blue
    Color32::from_rgb(0x4F, 0xD3, 0xEE), // cyan
    Color32::from_rgb(0x46, 0xD9, 0x9C), // emerald
    Color32::from_rgb(0xF5, 0xBD, 0x55), // amber
    Color32::from_rgb(0xFF, 0x8A, 0xA5), // rose
    Color32::from_rgb(0xD6, 0xD9, 0xE2), // graphite: no colour in the chrome
];

/// The light-theme value of each accent, from the same table of Prism
/// (`tokens.css` §4 — the light value is darker, so it stays readable on a
/// sheet of near-white). A pair, not a formula: the two are picked by eye, and
/// a formula that guessed one from the other would not pass a contrast check.
pub const ACCENTS_LIGHT: [Color32; 6] = [
    Color32::from_rgb(0x4F, 0x4B, 0xE0), // prism
    Color32::from_rgb(0x0A, 0x78, 0x99), // cyan
    Color32::from_rgb(0x08, 0x7F, 0x53), // emerald
    Color32::from_rgb(0xA3, 0x5F, 0x00), // amber
    Color32::from_rgb(0xC4, 0x2D, 0x58), // rose
    Color32::from_rgb(0x2B, 0x2F, 0x38), // graphite
];

/// The ink that sits on a filled accent button. The dark accents are light
/// enough that white would be a 2:1 smudge: Prism gives each one its own
/// contrast colour, and this is the same table.
pub const ACCENT_INK: [Color32; 6] = [
    Color32::from_rgb(0x11, 0x11, 0x18), // prism (dark theme: a light violet)
    Color32::from_rgb(0x03, 0x14, 0x1B), // cyan
    Color32::from_rgb(0x04, 0x15, 0x0E), // emerald
    Color32::from_rgb(0x1A, 0x12, 0x03), // amber
    Color32::from_rgb(0x1A, 0x06, 0x0C), // rose
    Color32::from_rgb(0x11, 0x13, 0x18), // graphite
];

/// The same six inks for the light theme, where every accent is dark.
pub const ACCENT_INK_LIGHT: [Color32; 6] = [Color32::WHITE; 6];

static ACCENT_INDEX: AtomicU8 = AtomicU8::new(0);

/// The accent that is in force now: what is *happening* (a running download,
/// the chosen row, the primary button). The status colours never come from
/// here — a finished file stays green whatever the accent is.
pub fn accent() -> Color32 {
    let table = if dark() { &ACCENTS } else { &ACCENTS_LIGHT };
    table[(ACCENT_INDEX.load(Ordering::Relaxed) as usize) % table.len()]
}

/// The soft shadow under a raised card (`--shadow-2` of Prism, approximated):
/// egui has no blur, so a stack of rounded rectangles, each a little larger
/// and a little fainter, is the pen. Four passes is enough to read as a
/// shadow at the sizes of the window and cheap enough to run per frame.
pub fn paint_shadow(painter: &egui::Painter, rect: Rect, radius: f32, dark: bool) {
    // The farthest pass is the faintest: the outermost rect is drawn first,
    // then each smaller (and stronger) one covers the middle of it, which
    // leaves a gradient of four steps around the card.
    let alpha = if dark { 6 } else { 5 };
    let layers = 5;
    for step in (1..=layers).rev() {
        let grow = step as f32 * 1.8;
        let faded = Rect::from_min_max(
            egui::pos2(rect.left() - grow, rect.top() - grow + 3.0),
            egui::pos2(rect.right() + grow, rect.bottom() + grow + 3.0),
        );
        painter.rect_filled(
            faded,
            radius + grow,
            Color32::from_rgba_unmultiplied(8, 10, 18, alpha),
        );
    }
}

/// The ink of a filled accent surface (a primary button, a filled chip). Both
/// themes have one: white on the dark accents, near-black on the light ones.
pub fn on_accent() -> Color32 {
    let table = if dark() {
        &ACCENT_INK
    } else {
        &ACCENT_INK_LIGHT
    };
    table[(ACCENT_INDEX.load(Ordering::Relaxed) as usize) % table.len()]
}

/// Registers the accent picked in Preferences. Called once per frame by the
/// window, like [`set_motion`], so a change is seen by the next painter.
pub fn set_accent(index: u8) {
    ACCENT_INDEX.store(index % ACCENTS.len() as u8, Ordering::Relaxed);
}

/// A darker accent for text on a white card, and a paler one for a tint on a
/// dark one — the pairs Prism derives with `color-mix()`.
pub fn accent_deep() -> Color32 {
    let base = accent();
    if dark() {
        mix(base, Color32::WHITE, 0.30)
    } else {
        mix(base, Color32::BLACK, 0.32)
    }
}

/// The soft accent: the fill of the chosen row.
pub fn accent_soft() -> Color32 {
    let base = accent();
    if dark() {
        mix(Color32::from_rgb(0x1A, 0x1E, 0x27), base, 0.22)
    } else {
        mix(Color32::WHITE, base, 0.08)
    }
}

static DARK: AtomicU8 = AtomicU8::new(0);
/// 0 = full, 1 = reduced, 2 = off (the numbers of `MotionPref`).
static MOTION: AtomicU8 = AtomicU8::new(0);

pub fn set_dark(dark_theme: bool) {
    DARK.store(u8::from(dark_theme), Ordering::Relaxed);
}

pub fn dark() -> bool {
    DARK.load(Ordering::Relaxed) != 0
}

/// Registers the motion setting (`MotionPref::Full` = 0, `Reduced` = 1,
/// `Off` = 2). Every painter below asks this instead of being passed a flag.
pub fn set_motion(level: u8) {
    MOTION.store(level.min(2), Ordering::Relaxed);
}

/// True while the repeating decorations may run.
pub fn motion_loops() -> bool {
    MOTION.load(Ordering::Relaxed) == 0
}

/// True while a value may travel to its new place (toggles, entrances).
pub fn motion_transitions() -> bool {
    MOTION.load(Ordering::Relaxed) < 2
}

// ---------------------------------------------------------------------------
// 1. Motion — `tokens.css` §motion
// ---------------------------------------------------------------------------

/// The press of a button: the state change is seen, not watched.
pub const DUR_INSTANT: f32 = 0.08;
/// Hover and focus.
pub const DUR_FAST: f32 = 0.14;
/// A menu, a tooltip, a state change.
pub const DUR_BASE: f32 = 0.20;
/// A dialog opening, a row arriving.
pub const DUR_SLOW: f32 = 0.32;
/// The completion celebration.
pub const DUR_SLOWER: f32 = 0.48;
/// One pass of the shimmer over a running progress bar (1.8 s in Prism).
pub const SHIMMER: f32 = 1.8;
/// The breathing of a "waiting" dot (2.4 s in Prism).
pub const PULSE: f32 = 2.4;
/// The progress fill itself: it eases, so a jumpy server does not make the bar
/// jump.
pub const PROGRESS: f32 = 0.25;

/// The curves of `tokens.css`, sampled by hand (egui has no CSS timing
/// functions). Each one takes 0…1 and returns 0…1 — except [`Ease::Spring`],
/// which overshoots a little on purpose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ease {
    /// cubic-bezier(0.2, 0, 0, 1) — hover, focus, colour.
    Standard,
    /// cubic-bezier(0.16, 1, 0.3, 1) — things that enter the screen.
    Out,
    /// cubic-bezier(0.34, 1.36, 0.64, 1) — the completion burst, a toast.
    Spring,
    /// Symmetric: the shimmer's sweep, a value going up and down.
    InOut,
}

impl Ease {
    pub fn at(self, t: f32) -> f32 {
        ease(self, t)
    }
}

/// The value of the `curve` at `t` (clamped to 0…1).
pub fn ease(curve: Ease, t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    match curve {
        // Smoothstep: slow out of rest, slow into rest.
        Ease::Standard => t * t * (3.0 - 2.0 * t),
        // Cubic out: arrives fast, lands softly (CSS `ease-out`'s feel).
        Ease::Out => 1.0 - (1.0 - t).powi(3),
        // A damped spring: 12 % overshoot around a third of the way.
        Ease::Spring => 1.0 - (-6.0 * t).exp() * (9.0 * t).cos(),
        Ease::InOut => {
            if t < 0.5 {
                4.0 * t * t * t
            } else {
                1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
            }
        }
    }
}

/// A value that eases towards `target` across frames (the same idea as
/// `egui::Context::animate_value_with_time`, wrapped so the call sites name the
/// curve and the duration they mean).
pub fn animated(ctx: &egui::Context, id: impl std::hash::Hash, target: f32, secs: f32) -> f32 {
    if !motion_transitions() {
        // "Off" means the value is what it is: no tween, no frame asked for.
        return target;
    }
    ctx.animate_value_with_time(egui::Id::new(id), target, secs)
}

/// 0…1, looping every `period` seconds, eased: the phase of a shimmer or a
/// breathing dot.
pub fn looped(time: f32, period: f32, ease: Ease) -> f32 {
    if period <= 0.0 || !motion_loops() {
        // With the motion reduced or off a "loop" sits at its start: the
        // shimmer band stays at the left edge, the pulse stops breathing.
        return 0.0;
    }
    ease.at((time / period).rem_euclid(1.0))
}

// ---------------------------------------------------------------------------
// 2. Colour — `tokens.css` §spectrum, §accents
// ---------------------------------------------------------------------------

/// The brand spectrum of Prism, dark theme (`--spectrum-1…8`). The connections
/// of a download take these colours in order.
pub const SPECTRUM_DARK: [Color32; 8] = [
    Color32::from_rgb(0x8B, 0x7B, 0xFF), // violet
    Color32::from_rgb(0x6A, 0x8C, 0xFF), // indigo
    Color32::from_rgb(0x46, 0xA8, 0xFF), // blue
    Color32::from_rgb(0x2F, 0xCB, 0xE6), // cyan
    Color32::from_rgb(0x2E, 0xD3, 0xA9), // teal
    Color32::from_rgb(0x7A, 0xD6, 0x6A), // green
    Color32::from_rgb(0xF2, 0xC1, 0x4E), // amber
    Color32::from_rgb(0xFF, 0x7F, 0x8F), // rose
];

/// The light-theme spectrum: the same eight, darkened to hold their contrast
/// on a near-white sheet.
pub const SPECTRUM_LIGHT: [Color32; 8] = [
    Color32::from_rgb(0x7A, 0x68, 0xF5),
    Color32::from_rgb(0x52, 0x77, 0xF5),
    Color32::from_rgb(0x2A, 0x8F, 0xF0),
    Color32::from_rgb(0x12, 0xAC, 0xD0),
    Color32::from_rgb(0x10, 0xB4, 0x8D),
    Color32::from_rgb(0x4C, 0xB4, 0x3C),
    Color32::from_rgb(0xE0, 0xA2, 0x1C),
    Color32::from_rgb(0xF0, 0x5D, 0x72),
];

/// The colour of connection `index`: the beam, split. The argument is the
/// number of the connection, and the table loops, so a download with sixteen
/// connections still gets a colour for each.
pub fn spectrum(index: usize, dark: bool) -> Color32 {
    let table = if dark {
        &SPECTRUM_DARK
    } else {
        &SPECTRUM_LIGHT
    };
    table[index % table.len()]
}

/// The colour of a file type, from the same table (`--type-*` in Prism): the
/// tile of an icon in the list, and the tint of its thumbnail.
pub fn type_color(category: crate::model::Category, dark: bool) -> Color32 {
    use crate::model::Category;
    let dark_values = |c: Category| match c {
        Category::Video => Color32::from_rgb(0x8B, 0x7B, 0xFF),
        Category::Music => Color32::from_rgb(0xFF, 0x7F, 0x8F),
        Category::Other => Color32::from_rgb(0x2E, 0xD3, 0xA9),
        Category::Compressed => Color32::from_rgb(0xF2, 0xC1, 0x4E),
        Category::Documents => Color32::from_rgb(0x46, 0xA8, 0xFF),
        Category::Programs => Color32::from_rgb(0xA3, 0xA7, 0xB5),
    };
    let light_values = |c: Category| match c {
        Category::Video => Color32::from_rgb(0x6B, 0x5B, 0xF0),
        Category::Music => Color32::from_rgb(0xE0, 0x48, 0x66),
        Category::Other => Color32::from_rgb(0x0D, 0x9A, 0x78),
        Category::Compressed => Color32::from_rgb(0xB7, 0x77, 0x00),
        Category::Documents => Color32::from_rgb(0x1F, 0x7F, 0xE0),
        Category::Programs => Color32::from_rgb(0x5B, 0x60, 0x70),
    };
    if dark {
        dark_values(category)
    } else {
        light_values(category)
    }
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    Color32::from_rgb(
        (a.r() as f32 + (b.r() as f32 - a.r() as f32) * t) as u8,
        (a.g() as f32 + (b.g() as f32 - a.g() as f32) * t) as u8,
        (a.b() as f32 + (b.b() as f32 - a.b() as f32) * t) as u8,
    )
}

/// The same colour, quieter: used for the track under a piece of a file and for
/// the halo of a dot.
pub fn fade(color: Color32, alpha: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(
        color.r(),
        color.g(),
        color.b(),
        (alpha.clamp(0.0, 1.0) * 255.0) as u8,
    )
}

// ---------------------------------------------------------------------------
// 3. The speed graph — `components/Visuals.tsx` (SpeedChart, Sparkline)
// ---------------------------------------------------------------------------

/// The step of the y axis of a speed graph: 256 KiB, 512 KiB, 1 MiB … 1000 MiB
/// (the list of Prism's `niceMax`, so the labels do not read "13.7 MB/s").
pub fn nice_max(value: f32) -> f32 {
    const KIB: f32 = 1024.0;
    const MIB: f32 = KIB * 1024.0;
    let steps = [
        256.0 * KIB,
        512.0 * KIB,
        MIB,
        2.0 * MIB,
        4.0 * MIB,
        5.0 * MIB,
        10.0 * MIB,
        20.0 * MIB,
        25.0 * MIB,
        40.0 * MIB,
        50.0 * MIB,
        80.0 * MIB,
        100.0 * MIB,
        200.0 * MIB,
        400.0 * MIB,
        1000.0 * MIB,
    ];
    steps
        .iter()
        .copied()
        .find(|step| *step >= value * 1.05)
        .unwrap_or(value * 1.2)
}

fn catmull_rom(p0: Pos2, p1: Pos2, p2: Pos2, p3: Pos2, t: f32) -> Pos2 {
    let t2 = t * t;
    let t3 = t2 * t;
    let x = 0.5
        * (2.0 * p1.x
            + (-p0.x + p2.x) * t
            + (2.0 * p0.x - 5.0 * p1.x + 4.0 * p2.x - p3.x) * t2
            + (-p0.x + 3.0 * p1.x - 3.0 * p2.x + p3.x) * t3);
    let y = 0.5
        * (2.0 * p1.y
            + (-p0.y + p2.y) * t
            + (2.0 * p0.y - 5.0 * p1.y + 4.0 * p2.y - p3.y) * t2
            + (-p0.y + 3.0 * p1.y - 3.0 * p2.y + p3.y) * t3);
    egui::pos2(x, y)
}

/// The samples of a speed history as a smooth polyline inside `rect`, oldest on
/// the left. A Catmull-Rom curve through the points (Prism's `smoothPath`),
/// sampled six times per span: egui draws a polyline, and six points per span
/// look curved at every window size.
pub fn polyline_through(samples: &[f32], rect: Rect, max: f32) -> Vec<Pos2> {
    if samples.len() < 2 || rect.width() < 4.0 || rect.height() < 4.0 {
        return Vec::new();
    }
    let top = if max > 0.0 {
        max
    } else {
        samples.iter().copied().fold(1.0_f32, f32::max)
    } * 1.1;
    let pad = 2.0;
    let step = rect.width() / (samples.len() - 1) as f32;
    let points: Vec<Pos2> = samples
        .iter()
        .enumerate()
        .map(|(index, value)| {
            let x = rect.left() + index as f32 * step;
            let fraction = (value.max(0.0) / top).clamp(0.0, 1.0);
            let y = rect.bottom() - pad - fraction * (rect.height() - pad * 2.0);
            egui::pos2(x, y)
        })
        .collect();
    let mut out = Vec::with_capacity(samples.len() * 6);
    out.push(points[0]);
    for index in 0..points.len() - 1 {
        let p0 = if index == 0 {
            points[0]
        } else {
            points[index - 1]
        };
        let p1 = points[index];
        let p2 = points[index + 1];
        let p3 = if index + 2 < points.len() {
            points[index + 2]
        } else {
            p2
        };
        for step in 1..=6 {
            out.push(catmull_rom(p0, p1, p2, p3, step as f32 / 6.0));
        }
    }
    out
}

/// A speed graph: the area under the curve, faded from the line down to the
/// floor of the rect (the gradient of Prism's `SpeedChart`, as a mesh), then
/// the line itself.
pub fn paint_sparkline(
    painter: &egui::Painter,
    rect: Rect,
    samples: &[f32],
    max: f32,
    color: Color32,
    line_width: f32,
) {
    let points = polyline_through(samples, rect, max);
    if points.len() < 2 {
        return;
    }
    // One triangle per span, from the line down to the floor: the area is
    // painted as a `Mesh`, which takes any shape (a `convex_polygon` would cut
    // the valleys of a graph that goes up and down).
    let mut mesh = egui::Mesh::default();
    let top_alpha = fade(color, 0.24);
    let bottom_alpha = fade(color, 0.02);
    let floor = rect.bottom();
    for span in points.windows(2) {
        let (left, right) = (span[0], span[1]);
        let index = mesh.vertices.len() as u32;
        mesh.colored_vertex(left, top_alpha);
        mesh.colored_vertex(right, top_alpha);
        mesh.colored_vertex(egui::pos2(right.x, floor), bottom_alpha);
        mesh.colored_vertex(egui::pos2(left.x, floor), bottom_alpha);
        mesh.add_triangle(index, index + 1, index + 2);
        mesh.add_triangle(index, index + 2, index + 3);
    }
    painter.add(egui::Shape::mesh(mesh));
    painter.add(egui::Shape::line(
        points,
        Stroke::new(line_width.max(1.0), color),
    ));
}

// ---------------------------------------------------------------------------
// 4. Materials — the parts of the glass that egui can draw
// ---------------------------------------------------------------------------

/// The rim of a "glass" card: egui has no backdrop blur, so the material of
/// Prism's `.glass` is told with its edge — the 1 px gradient border that goes
/// from a bright top-left corner to a quiet bottom-right one.
///
/// egui cannot paint a gradient stroke, so the rim is a few segments: the top
/// edge is the key light (brightest at the left, fading right), the sides are
/// quiet, and the bottom edge is the shadow of the pane rather than a
/// highlight. That is what a light coming from above leaves on a sheet of glass.
pub fn paint_glass_rim(painter: &egui::Painter, rect: Rect, radius: f32, dark: bool) {
    let white = |alpha: u8| Color32::from_rgba_unmultiplied(255, 255, 255, alpha);
    let quiet = if dark {
        white(8)
    } else {
        Color32::from_rgba_unmultiplied(16, 20, 40, 12)
    };
    let inset = radius.min(rect.width() / 2.0).min(rect.height() / 2.0);
    let top = rect.top() + 0.5;
    let bottom = rect.bottom() - 0.5;
    painter.line_segment(
        [
            egui::pos2(rect.left() + 0.5, rect.top() + inset),
            egui::pos2(rect.left() + 0.5, rect.bottom() - inset),
        ],
        Stroke::new(1.0_f32, quiet),
    );
    painter.line_segment(
        [
            egui::pos2(rect.right() - 0.5, rect.top() + inset),
            egui::pos2(rect.right() - 0.5, rect.bottom() - inset),
        ],
        Stroke::new(1.0_f32, quiet),
    );
    let width = (rect.width() - 2.0 * inset).max(0.0);
    if width > 0.0 {
        let steps = 3u32;
        for step in 0..steps {
            let from = rect.left() + inset + width * step as f32 / steps as f32;
            let to = rect.left() + inset + width * (step + 1) as f32 / steps as f32;
            let alpha = match step {
                0 => 40,
                1 => 24,
                _ => 12,
            };
            painter.line_segment(
                [egui::pos2(from, top), egui::pos2(to, top)],
                Stroke::new(1.0_f32, white(alpha)),
            );
        }
    }
    painter.line_segment(
        [
            egui::pos2(rect.left() + inset, bottom),
            egui::pos2(rect.right() - inset, bottom),
        ],
        Stroke::new(1.0_f32, quiet),
    );
}

// ---------------------------------------------------------------------------
// 5. The completion burst — `shell.css` `.burst`
// ---------------------------------------------------------------------------

/// The spectral halo of a finished download (Prism: a 64 px circle with a
/// blurred conic gradient of the eight spectrum colours behind a checked tile).
///
/// Here it is a ring of short arcs, one per colour, that breathe with `time`:
/// the inner part is covered by the file tile the caller paints on top, so only
/// the glow shows. `time` is `ctx.input(|i| i.time)`.
pub fn paint_burst(painter: &egui::Painter, center: Pos2, radius: f32, time: f32) {
    // The burst is the one decoration that may be hidden completely: the row
    // already says "Complete" in words.
    if !motion_loops() {
        return;
    }
    let breathe = 0.72 + 0.28 * ((time * std::f32::consts::TAU / PULSE).sin() * 0.5 + 0.5);
    let sweep = time * 0.35;
    const ARC: usize = 8;
    for (index, colour) in SPECTRUM_DARK.iter().enumerate() {
        let start = sweep + index as f32 * std::f32::consts::TAU / ARC as f32;
        let mut arc = Vec::with_capacity(6);
        for step in 0..=5 {
            let angle = start + step as f32 / 5.0 * (std::f32::consts::TAU / ARC as f32) * 0.92;
            arc.push(egui::pos2(
                center.x + angle.cos() * radius,
                center.y + angle.sin() * radius,
            ));
        }
        painter.add(egui::Shape::line(
            arc,
            Stroke::new(3.0_f32, fade(*colour, 0.55 * breathe)),
        ));
    }
    // A soft disc under the arcs: the blurred gradient of the CSS, as far as a
    // flat painter can go.
    painter.circle_filled(
        center,
        radius * 1.06,
        Color32::from_rgba_unmultiplied(139, 123, 255, (16.0 * breathe) as u8),
    );
}

// ---------------------------------------------------------------------------
// 5b. A slider with a painted track — `components.css` `.slider`
// ---------------------------------------------------------------------------

/// The height of the track of a slider, and of its thumb.
pub const SLIDER_TRACK: f32 = 4.0;
pub const SLIDER_THUMB: f32 = 14.0;

/// Draws the track of a slider from `fraction` (0…1), with the accent on the
/// filled part.
///
/// egui's own `Slider` paints its track with the widget visuals, which are the
/// same grey for every accent; Prism's `.slider` fills the left part with the
/// accent and leaves a 4 px track under it. `slider()` below is the widget
/// built on this painting.
pub fn paint_slider_track(painter: &egui::Painter, rect: Rect, fraction: f32, dark: bool) {
    let fraction = fraction.clamp(0.0, 1.0);
    let track = Rect::from_center_size(rect.center(), Vec2::new(rect.width(), SLIDER_TRACK));
    let empty = if dark {
        Color32::from_rgb(0x2E, 0x33, 0x3D)
    } else {
        Color32::from_rgb(0xDF, 0xE5, 0xED)
    };
    painter.rect_filled(track, SLIDER_TRACK / 2.0, empty);
    if fraction > 0.0 {
        // The filled part runs from the accent to a lighter mix of it: the
        // same "one beam" idea as the spectrum, in one hue.
        let filled = Rect::from_min_size(
            track.min,
            Vec2::new((track.width() * fraction).max(SLIDER_TRACK), SLIDER_TRACK),
        );
        painter.rect_filled(filled, SLIDER_TRACK / 2.0, accent());
        let tip = Rect::from_min_size(
            egui::pos2(filled.right() - 18.0, filled.top()),
            Vec2::new(18.0, filled.height()),
        )
        .intersect(filled);
        if tip.width() > 1.0 {
            painter.rect_filled(tip, SLIDER_TRACK / 2.0, mix(accent(), Color32::WHITE, 0.35));
        }
    }
    // The thumb: a white disc with the accent ring, the way Prism's is drawn.
    let x = track.left() + track.width() * fraction;
    let center = egui::pos2(x, track.center().y);
    painter.circle_filled(center, SLIDER_THUMB / 2.0, Color32::WHITE);
    painter.circle_stroke(center, SLIDER_THUMB / 2.0, Stroke::new(2.0_f32, accent()));
}

/// The value a slider takes when its thumb sits at `fraction` of the track:
/// rounded to the step of the range (1), then clamped into it.
///
/// The rounding is why a slider of 1…=8 can never show 3.6: every range of the
/// window is a count of files, connections or seconds.
pub fn slider_value(lo: f64, hi: f64, fraction: f32) -> f64 {
    let fraction = f64::from(fraction.clamp(0.0, 1.0));
    let raw = lo + (hi - lo) * fraction;
    raw.round().clamp(lo.min(hi), lo.max(hi))
}

/// Prism's slider: the 4 px track with the accent on the filled part, a white
/// thumb with an accent ring, the value to its right.
///
/// egui's own `Slider` is not used because it cannot paint a gradient rail and
/// its thumb is as tall as the row (24 px here, 14 in `tokens.css`). The
/// interactions are the ones expected of a slider: click a point of the track
/// to jump there, drag the thumb, and the arrow keys when the slider has the
/// focus (with Shift for five steps at a time).
/// The value of a slider, moved by `steps` whole steps and kept inside the
/// range. A negative `steps` moves the thumb left.
pub fn stepped(lo: f64, hi: f64, value: f64, steps: f64) -> f64 {
    (value + steps).clamp(lo.min(hi), lo.max(hi))
}

/// Prism's slider: the 4 px track with the accent on the filled part, a white
/// thumb with an accent ring, the value to its right.
///
/// egui's own `Slider` is not used because its thumb is as tall as the row and
/// its rail is a flat grey of the widget visuals. The interactions here are
/// the ones expected of a slider: click a point of the track to jump there,
/// drag the thumb, and the arrows when the slider has the focus (Shift moves
/// five steps at a time).
pub fn slider<T: egui::emath::Numeric>(
    ui: &mut egui::Ui,
    value: &mut T,
    range: std::ops::RangeInclusive<T>,
    suffix: &str,
) -> egui::Response {
    let lo = range.start().to_f64();
    let hi = range.end().to_f64();
    let span = (hi - lo).abs().max(f64::MIN_POSITIVE);
    let (track_wide, value_wide, gap) = (132.0_f32, 34.0_f32, 8.0_f32);
    let height = SLIDER_THUMB + 8.0;
    let (rect, mut response) = ui.allocate_exact_size(
        Vec2::new(track_wide + gap + value_wide, height),
        egui::Sense::click_and_drag(),
    );
    let track = Rect::from_min_size(rect.min, Vec2::new(track_wide, height));

    // A click or a drag jumps the thumb to the pointer; the keyboard moves it
    // one step (five with Shift) and only while the slider has the focus.
    let mut wanted: Option<f64> = None;
    let pointer = if response.clicked() || response.dragged() {
        // Only the track moves the thumb: a click on the number to the right is
        // not a request to jump to the end of the range.
        response
            .interact_pointer_pos()
            .filter(|pos| pos.x <= track.right() + 6.0)
    } else {
        None
    };
    if let Some(pos) = pointer {
        let at = ((pos.x - track.left()) / track.width()).clamp(0.0, 1.0);
        wanted = Some(slider_value(lo, hi, at));
    } else if response.has_focus() {
        let step = if ui.input(|input| input.modifiers.shift) {
            5.0
        } else {
            1.0
        };
        let mut moves = 0.0_f64;
        ui.input_mut(|input| {
            if input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight)
                || input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp)
            {
                moves += step;
            }
            if input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft)
                || input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown)
            {
                moves -= step;
            }
        });
        if moves != 0.0 {
            wanted = Some(stepped(lo, hi, value.to_f64(), moves));
        }
    }
    if let Some(next) = wanted {
        if next != value.to_f64() {
            *value = T::from_f64(next);
            response.mark_changed();
        }
    }

    if ui.is_rect_visible(rect) {
        let dark = dark();
        let shown = (((value.to_f64() - lo) / span) as f32).clamp(0.0, 1.0);
        paint_slider_track(ui.painter(), track, shown, dark);
        if response.has_focus() {
            // The ring of the keyboard focus: the accent, at 18 %.
            ui.painter().rect_stroke(
                track.expand(3.0),
                SLIDER_TRACK,
                Stroke::new(2.0_f32, accent().gamma_multiply(0.18)),
                egui::StrokeKind::Outside,
            );
        }
        let label = if T::INTEGRAL {
            format!("{}{suffix}", value.to_f64().round() as i64)
        } else {
            format!("{:.1}{suffix}", value.to_f64())
        };
        let ink = if dark {
            Color32::from_rgb(0xC9, 0xCD, 0xD8)
        } else {
            Color32::from_rgb(0x3A, 0x3F, 0x4B)
        };
        ui.painter().text(
            egui::pos2(rect.right(), rect.center().y),
            egui::Align2::RIGHT_CENTER,
            label,
            egui::FontId::proportional(11.5),
            ink,
        );
    }
    response
}

// ---------------------------------------------------------------------------
// 6. Size helpers — `tokens.css` §layout
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// 5b. Status — `tokens.css` §status (dark "Obsidian" / light "Porcelain")
// ---------------------------------------------------------------------------

/// The colours of the five states of a download, as Prism's status tokens.
///
/// Dark: `#3dd68c` done, `#f5b544` waiting, `#ff6b6b` failed, `#5cc8f0` a
/// transfer that runs, `#8a8fa0` a row that is not started. Light: `#0a7d50`,
/// `#9a5800`, `#c42f35`, `#0a70a0`, and the muted ink of the theme.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusTone {
    Done,
    Waiting,
    Failed,
    Running,
    Idle,
}

/// The colour of a state, for the theme in `dark`.
pub fn status_tone(tone: StatusTone, dark: bool) -> Color32 {
    if dark {
        return match tone {
            StatusTone::Done => Color32::from_rgb(0x3D, 0xD6, 0x8C),
            StatusTone::Waiting => Color32::from_rgb(0xF5, 0xB5, 0x44),
            StatusTone::Failed => Color32::from_rgb(0xFF, 0x6B, 0x6B),
            StatusTone::Running => Color32::from_rgb(0x5C, 0xC8, 0xF0),
            StatusTone::Idle => Color32::from_rgb(0x8A, 0x8F, 0xA0),
        };
    }
    match tone {
        StatusTone::Done => Color32::from_rgb(0x0A, 0x7D, 0x50),
        StatusTone::Waiting => Color32::from_rgb(0x9A, 0x58, 0x00),
        StatusTone::Failed => Color32::from_rgb(0xC4, 0x2F, 0x35),
        StatusTone::Running => Color32::from_rgb(0x0A, 0x70, 0xA0),
        StatusTone::Idle => Color32::from_rgb(0x55, 0x5A, 0x68),
    }
}

/// The colour of the dot of the category of a download (Prism's sidebar uses
/// the accent for the first one and a token for each of the others).
pub fn category_tone(category: crate::model::Category, dark: bool) -> Color32 {
    use crate::model::Category;
    match category {
        // The accent follows the settings, so the first category does too.
        Category::Video => accent(),
        Category::Music => status_tone(StatusTone::Done, dark),
        Category::Documents => {
            if dark {
                Color32::from_rgb(0x6C, 0x9B, 0xFF)
            } else {
                Color32::from_rgb(0x25, 0x5F, 0xD6)
            }
        }
        Category::Programs => status_tone(StatusTone::Waiting, dark),
        Category::Compressed => {
            if dark {
                Color32::from_rgb(0xA9, 0x8A, 0xF0)
            } else {
                Color32::from_rgb(0x6D, 0x3C, 0xC7)
            }
        }
        Category::Other => status_tone(StatusTone::Idle, dark),
    }
}

/// The row height of the list. Prism: 44 px "comfortable", 30 px "compact".
pub const ROW_COMFORTABLE: f32 = 44.0;
pub const ROW_COMPACT: f32 = 30.0;

/// The height of a row when nothing chose one: the comfortable one. The window
/// reads the density of the settings every frame (`Prefs::density`), so this
/// constant is only the fallback of the painters and the tests.
pub const ROW_HEIGHT: f32 = ROW_COMFORTABLE;

/// The width of one of the eight pieces of a bar when `count` connections share
/// `width`, with a 2 px gap between them.
pub fn segment_block(width: f32, count: usize) -> f32 {
    if count == 0 {
        return 0.0;
    }
    ((width - 2.0 * (count as f32 - 1.0)) / count as f32).clamp(3.0, 11.0)
}

/// The shimmer band of a running bar: the rect it covers this frame. `filled`
/// is the part of the bar that is already done, so the light never runs over
/// the empty track.
pub fn shimmer_rect(filled: Rect, time: f32) -> Rect {
    // A band 60 % of the bar wide, at least 18 px, so a 12 px mini bar still
    // has a band (Prism's is a 40 % band with a 2 px minimum).
    if !motion_loops() {
        return Rect::NOTHING;
    }
    let span = (filled.width() * 0.6).max(18.0);
    let travel = filled.width() + span * 2.0;
    let x = filled.left() - span + travel * looped(time, SHIMMER, Ease::InOut);
    Rect::from_min_max(
        egui::pos2(x, filled.top() + 1.0),
        egui::pos2(x + span, filled.bottom() - 1.0),
    )
    .intersect(filled)
}

/// The rect of the "pulse" of a download that has not received its first byte
/// yet: the bar breathes instead of showing 0 % forever.
pub fn pulse_amount(time: f32) -> f32 {
    if !motion_loops() {
        // A steady half-lit bar: the state is still visible, it just does not
        // breathe.
        return 0.5;
    }
    (time * std::f32::consts::TAU / PULSE).sin() * 0.5 + 0.5
}

/// The vertical position of a value inside the graph of a speed card.
pub fn graph_y(rect: Rect, value: f32, max: f32) -> f32 {
    let fraction = (value / max.max(1.0)).clamp(0.0, 1.0);
    rect.bottom() - 3.0 - fraction * (rect.height() - 6.0)
}

/// The size of a dot that marks a connection on the file map, so an idle
/// connection and a busy one are told apart at a glance.
pub fn head_height(fraction: f32, height: f32) -> f32 {
    (height * fraction.clamp(0.0, 1.0)).max(2.0)
}

/// Widens a rect by `amount` on every side — used to draw `n` pastilles around
/// a centre with an even gap.
pub fn around(center: Pos2, radius: f32) -> Rect {
    Rect::from_center_size(center, Vec2::splat(radius * 2.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slider_lands_on_a_whole_step() {
        // 1…=8: the middle of the track is 4.5 and rounds to 5, never 3.6.
        assert_eq!(slider_value(1.0, 8.0, 0.0), 1.0);
        assert_eq!(slider_value(1.0, 8.0, 0.5), 5.0);
        assert_eq!(slider_value(1.0, 8.0, 1.0), 8.0);
        // A fraction outside the track stays on the range.
        assert_eq!(slider_value(1.0, 8.0, -3.0), 1.0);
        assert_eq!(slider_value(0.0, 300.0, 4.0), 300.0);
        assert_eq!(stepped(1.0, 8.0, 8.0, 5.0), 8.0);
        assert_eq!(stepped(1.0, 8.0, 2.0, -5.0), 1.0);
    }

    #[test]
    fn the_easings_start_at_zero_and_land_at_one() {
        for ease in [Ease::Standard, Ease::Out, Ease::Spring, Ease::InOut] {
            assert!(ease.at(0.0).abs() < 0.001, "{ease:?} starts at 0");
            assert!((ease.at(1.0) - 1.0).abs() < 0.02, "{ease:?} lands at 1");
        }
    }

    #[test]
    fn the_spring_overshoots_a_little_and_never_leaves_the_box() {
        let peak = (1..100)
            .map(|step| Ease::Spring.at(step as f32 / 100.0))
            .fold(0.0_f32, f32::max);
        assert!(peak > 1.0, "the spring overshoots");
        assert!(peak < 1.2, "the overshoot stays small");
    }

    #[test]
    fn a_speed_axis_lands_on_a_round_number() {
        assert_eq!(nice_max(0.0), 256.0 * 1024.0);
        assert_eq!(nice_max(3.0 * 1024.0 * 1024.0), 1024.0 * 1024.0 * 4.0);
        assert!(nice_max(900.0 * 1024.0 * 1024.0) >= 900.0 * 1024.0 * 1024.0);
    }

    /// The colours of the palette are picked by eye; the two things that can be
    /// checked without a screen are that every ink has a contrast on its accent
    /// (WCAG 4.5:1 for text, so the label of a primary button is readable), and
    /// that no two accents are the same colour.
    fn luminance(color: Color32) -> f32 {
        let channel = |value: u8| {
            let v = value as f32 / 255.0;
            if v <= 0.039_28 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(color.r()) + 0.7152 * channel(color.g()) + 0.0722 * channel(color.b())
    }

    fn contrast(a: Color32, b: Color32) -> f32 {
        let (la, lb) = (luminance(a), luminance(b));
        let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
        (hi + 0.05) / (lo + 0.05)
    }

    #[test]
    fn the_ink_of_every_accent_button_is_readable() {
        for index in 0..ACCENTS.len() {
            let dark_ink = contrast(ACCENTS[index], ACCENT_INK[index]);
            let light_ink = contrast(ACCENTS_LIGHT[index], ACCENT_INK_LIGHT[index]);
            assert!(
                dark_ink >= 4.5,
                "accent {index} on the dark theme: {dark_ink:.2}:1"
            );
            assert!(
                light_ink >= 4.5,
                "accent {index} on the light theme: {light_ink:.2}:1"
            );
        }
    }

    #[test]
    fn no_two_accents_are_the_same_colour() {
        for (index, accent) in ACCENTS.iter().enumerate() {
            for (other, second) in ACCENTS.iter().enumerate().skip(index + 1) {
                assert_ne!(accent, second, "the accents {index} and {other} match");
            }
        }
    }

    #[test]
    fn every_connection_gets_its_own_colour() {
        let first = spectrum(0, true);
        let ninth = spectrum(8, true);
        assert_eq!(first, ninth, "the colours loop after eight");
        assert_ne!(spectrum(0, true), spectrum(1, true));
        assert_ne!(spectrum(0, true), spectrum(0, false));
    }

    #[test]
    fn the_curve_of_a_speed_graph_needs_two_samples() {
        let rect = Rect::from_min_size(egui::pos2(0.0, 0.0), Vec2::new(100.0, 40.0));
        assert!(polyline_through(&[1.0], rect, 0.0).is_empty());
        let points = polyline_through(&[0.0, 10.0, 4.0], rect, 10.0);
        assert!(points.len() > 6, "the polyline is smoothed between samples");
        // Catmull-Rom stays near its control points; the curve may run a
        // fraction of a pixel outside the rect, never a visible amount.
        assert!(points.iter().all(|point| rect.expand(2.0).contains(*point)));
    }

    #[test]
    fn the_shimmer_stays_inside_the_filled_part() {
        // The tests of one binary share the statics: put the loops back on.
        set_motion(0);
        let filled = Rect::from_min_size(egui::pos2(10.0, 0.0), Vec2::new(80.0, 8.0));
        for step in 0..40 {
            let time = step as f32 * 0.11;
            let band = shimmer_rect(filled, time);
            assert!(band.left() >= filled.left() - 0.01);
            assert!(band.right() <= filled.right() + 0.01);
        }
    }

    #[test]
    fn a_reduced_motion_switch_stops_the_loops() {
        // The tests run in one process: put the switch back before leaving.
        set_motion(2);
        assert!(!motion_loops());
        assert_eq!(
            shimmer_rect(
                Rect::from_min_size(egui::pos2(0.0, 0.0), Vec2::new(60.0, 6.0)),
                1.0
            ),
            Rect::NOTHING
        );
        assert_eq!(pulse_amount(1.0), 0.5);
        set_motion(0);
        assert!(motion_loops());
        assert_ne!(
            shimmer_rect(
                Rect::from_min_size(egui::pos2(0.0, 0.0), Vec2::new(60.0, 6.0)),
                1.0
            ),
            Rect::NOTHING
        );
    }

    #[test]
    fn every_status_tone_is_readable_on_its_sheet() {
        // Prism's status tokens are chosen to sit on the sheet of their theme:
        // the dark ones are light (l > 0.45), the light ones are dark, and the
        // two sets never share a colour.
        for tone in [
            StatusTone::Done,
            StatusTone::Waiting,
            StatusTone::Failed,
            StatusTone::Running,
            StatusTone::Idle,
        ] {
            let dark = status_tone(tone, true);
            let light = status_tone(tone, false);
            let luma = |c: Color32| {
                (0.2126 * c.r() as f32 + 0.7152 * c.g() as f32 + 0.0722 * c.b() as f32) / 255.0
            };
            let dark_luma = luma(dark);
            let light_luma = luma(light);
            assert!(
                dark_luma > 0.40,
                "{tone:?} in dark is too dark: {dark_luma}"
            );
            assert!(
                light_luma < 0.55,
                "{tone:?} in light is too light: {light_luma}"
            );
            assert_ne!(dark, light, "{tone:?} must follow the theme");
        }
        // The six categories each have a mark. The first one is the accent of
        // the settings (so it is the same in both themes, by definition); the
        // others are tokens and follow the theme.
        use crate::model::Category;
        assert_eq!(category_tone(Category::Video, true), accent());
        assert_eq!(category_tone(Category::Video, false), accent());
        for category in [
            Category::Music,
            Category::Documents,
            Category::Programs,
            Category::Compressed,
            Category::Other,
        ] {
            let dark = category_tone(category, true);
            let light = category_tone(category, false);
            assert_ne!(dark, light, "{category:?} must follow the theme");
            assert_ne!(dark, Color32::TRANSPARENT);
        }
    }

    #[test]
    fn a_row_is_tall_enough_for_two_lines() {
        // The comfortable row (Prism 44) holds the title and the meta line; the
        // compact one (30) holds a single line.
        assert!(ROW_COMFORTABLE >= 40.0);
        assert!(ROW_COMPACT <= 32.0);
        assert_eq!(ROW_HEIGHT, ROW_COMFORTABLE);
    }

    #[test]
    fn the_accent_is_one_of_the_six_presets() {
        // Both themes have a value for every preset: the painter asks for the
        // accent of the theme in force, and neither table may be short.
        assert_eq!(ACCENTS.len(), ACCENTS_LIGHT.len());
        assert_eq!(ACCENTS.len(), ACCENT_INK.len());
        set_dark(true);
        for index in 0..12u8 {
            set_accent(index);
            assert!(
                ACCENTS.contains(&accent()),
                "index {index} wraps into the dark table"
            );
            assert!(
                ACCENT_INK.contains(&on_accent()),
                "the ink of index {index} is one of the six"
            );
        }
        set_dark(false);
        for index in 0..12u8 {
            set_accent(index);
            assert!(
                ACCENTS_LIGHT.contains(&accent()),
                "index {index} wraps into the light table"
            );
            assert_eq!(
                on_accent(),
                Color32::WHITE,
                "the light theme writes in white"
            );
        }
        set_accent(0);
        set_dark(true);
    }

    #[test]
    fn a_block_is_never_smaller_than_three_pixels() {
        assert!(segment_block(60.0, 40) >= 3.0);
        assert_eq!(segment_block(0.0, 0), 0.0);
    }
}
