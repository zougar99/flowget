//! The design layer of the window: the tokens and the small painters that make
//! FlowGet look and move the way Prism does.
//!
//! Prism (github.com/FortoGraphy/prism-download-manager) keeps its look in
//! `app/src/design/tokens.css`: a 4 px grid, a five-step motion scale, three
//! easings and an eight-colour "prism spectrum" that is used for the
//! connections only. egui has no CSS, so the same numbers live here as Rust
//! constants, and every animation is a pure function of `time`: the frame asks
//! for the value at `t`. Nothing is stored, nothing is ticked, and the window
//! already repaints while a download runs (`ctx.request_repaint()` in
//! `FlowGetApp::update`), so the animations cost no timer of their own.
//!
//! The three rules of the palette, taken from `docs/design-system.md`:
//!   1. the accent is for what is *happening*; a finished file is calm;
//!   2. the spectrum is for *connections* — never for a button, a label or a
//!      status;
//!   3. a status is always told by colour **and** text, never by colour alone.
#![allow(dead_code)]

use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2};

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
    ctx.animate_value_with_time(egui::Id::new(id), target, secs)
}

/// 0…1, looping every `period` seconds, eased: the phase of a shimmer or a
/// breathing dot.
pub fn looped(time: f32, period: f32, ease: Ease) -> f32 {
    if period <= 0.0 {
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
    Color32::from_rgb(0x8B, 0x7B, 0xFF),
    Color32::from_rgb(0x6A, 0x8C, 0xFF),
    Color32::from_rgb(0x46, 0xA8, 0xFF),
    Color32::from_rgb(0x2F, 0xCB, 0xE6),
    Color32::from_rgb(0x2E, 0xD3, 0xA9),
    Color32::from_rgb(0x7A, 0xD6, 0x6A),
    Color32::from_rgb(0xF2, 0xC1, 0x4E),
    Color32::from_rgb(0xFF, 0x7F, 0x8F),
];

/// The colour of the connection `index` (0-based). Prism keeps a second,
/// hand-picked set for the light theme in `tokens.css`; FlowGet starts from the
/// same eight hues and deepens them so they still read on a white card.
pub fn spectrum(index: usize, dark: bool) -> Color32 {
    let base = SPECTRUM_DARK[index % SPECTRUM_DARK.len()];
    if dark {
        base
    } else {
        mix(base, Color32::BLACK, 0.28)
    }
}

/// Blends two colours: `t = 0` is `a`, `t = 1` is `b`.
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
/// Prism (`.glass::before` — a 1 px gradient border, bright at the top left) is
/// approximated by a hairline plus a lighter top edge. On a solid window this
/// is what still reads as depth.
pub fn paint_glass_rim(painter: &egui::Painter, rect: Rect, radius: f32, dark: bool) {
    let outer = if dark {
        Color32::from_rgba_unmultiplied(255, 255, 255, 18)
    } else {
        Color32::from_rgba_unmultiplied(15, 23, 42, 22)
    };
    let highlight = if dark {
        Color32::from_rgba_unmultiplied(255, 255, 255, 34)
    } else {
        Color32::WHITE
    };
    painter.rect_stroke(
        rect,
        radius,
        Stroke::new(1.0_f32, outer),
        egui::StrokeKind::Inside,
    );
    // The key light: a short line on the top edge, inset from both corners so
    // it follows the round corner instead of crossing it.
    let inset = radius.min(rect.width() / 2.0);
    painter.line_segment(
        [
            egui::pos2(rect.left() + inset, rect.top() + 0.5),
            egui::pos2(rect.right() - inset, rect.top() + 0.5),
        ],
        Stroke::new(1.0_f32, fade(highlight, if dark { 0.30 } else { 0.75 })),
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
// 6. Size helpers — `tokens.css` §layout
// ---------------------------------------------------------------------------

/// The row height of the list. Prism: 44 px "comfortable", 30 px "compact".
pub const ROW_COMFORTABLE: f32 = 44.0;
pub const ROW_COMPACT: f32 = 30.0;

/// The height of the list of FlowGet today. A density setting would switch it
/// to [`ROW_COMPACT`] (`docs/PRISM-IDEAS.md`, idea 3).
pub const ROW_HEIGHT: f32 = 58.0;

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
        let filled = Rect::from_min_size(egui::pos2(10.0, 0.0), Vec2::new(80.0, 8.0));
        for step in 0..40 {
            let time = step as f32 * 0.11;
            let band = shimmer_rect(filled, time);
            assert!(band.left() >= filled.left() - 0.01);
            assert!(band.right() <= filled.right() + 0.01);
        }
    }

    #[test]
    fn a_block_is_never_smaller_than_three_pixels() {
        assert!(segment_block(60.0, 40) >= 3.0);
        assert_eq!(segment_block(0.0, 0), 0.0);
    }
}
