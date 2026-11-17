//! The FlowGet mark.
//!
//! One drawing, used everywhere: the window of the app, the icon of the tray,
//! the icons of the extension and the icon of the program.
//!
//! The mark is a rounded badge with a diagonal gradient and a white arrow
//! whose shaft is made of three dashes — a download that is on its way.

/// The colour of the top left corner of the gradient.
const GRADIENT_FROM: [u8; 3] = [0x63, 0x66, 0xF1];
/// The colour of the bottom right corner of the gradient.
const GRADIENT_TO: [u8; 3] = [0x06, 0xB6, 0xD4];
/// How much of the square the badge takes.
const PADDING: f32 = 0.02;

/// The mark as RGBA bytes, ready for an image.
pub fn logo_rgba(size: u32) -> Vec<u8> {
    let size = size.max(4);
    let mut pixels = vec![0u8; (size * size * 4) as usize];
    let samples = 4u32; // 4x4 samples per pixel: smooth edges

    for y in 0..size {
        for x in 0..size {
            let mut coverage = 0.0f32;
            let mut color = [0u32; 3];
            for sy in 0..samples {
                for sx in 0..samples {
                    let px = (x as f32 + (sx as f32 + 0.5) / samples as f32) / size as f32;
                    let py = (y as f32 + (sy as f32 + 0.5) / samples as f32) / size as f32;
                    if !inside_badge(px, py) {
                        continue;
                    }
                    coverage += 1.0;
                    let mut sample = gradient(px, py);
                    if inside_glyph(px, py) {
                        // The glyph is white, with a soft shadow under it.
                        sample = [255, 255, 255];
                    }
                    for channel in 0..3 {
                        color[channel] += sample[channel] as u32;
                    }
                }
            }
            let alpha = (coverage / (samples * samples) as f32).min(1.0);
            let index = ((y * size + x) * 4) as usize;
            // The colour is the average of the covered samples.
            let covered = coverage.max(1.0);
            pixels[index] = (color[0] as f32 / covered).round() as u8;
            pixels[index + 1] = (color[1] as f32 / covered).round() as u8;
            pixels[index + 2] = (color[2] as f32 / covered).round() as u8;
            pixels[index + 3] = (alpha * 255.0).round() as u8;
        }
    }
    pixels
}

/// The colour of the badge at a point of the square.
fn gradient(x: f32, y: f32) -> [u8; 3] {
    let t = ((x + y) / 2.0).clamp(0.0, 1.0);
    let mut color = [0u8; 3];
    for channel in 0..3 {
        let from = GRADIENT_FROM[channel] as f32;
        let to = GRADIENT_TO[channel] as f32;
        color[channel] = (from + (to - from) * t).round() as u8;
    }
    color
}

/// True when the point is inside the rounded badge.
fn inside_badge(x: f32, y: f32) -> bool {
    let left = PADDING;
    let top = PADDING;
    let right = 1.0 - PADDING;
    let bottom = 1.0 - PADDING;
    if x < left || x > right || y < top || y > bottom {
        return false;
    }
    let radius = 0.22;
    let cx = x.clamp(left + radius, right - radius);
    let cy = y.clamp(top + radius, bottom - radius);
    let dx = x - cx;
    let dy = y - cy;
    dx * dx + dy * dy <= radius * radius
}

/// True when the point is inside the arrow.
fn inside_glyph(x: f32, y: f32) -> bool {
    // The three dashes of the shaft.
    for index in 0..3 {
        let top = 0.085 + index as f32 * 0.185;
        if inside_capsule(x, y, 0.5, top + 0.052, 0.052, 0.052) {
            return true;
        }
    }
    // The head of the arrow.
    inside_triangle(x, y, [(0.235, 0.640), (0.765, 0.640), (0.5, 0.935)])
}

/// A vertical capsule (a dash with round ends).
fn inside_capsule(x: f32, y: f32, cx: f32, cy: f32, half_width: f32, half_height: f32) -> bool {
    let dy = (y - cy).abs() - (half_height - half_width);
    let dx = (x - cx).abs() - half_width;
    if dy <= 0.0 && dx <= 0.0 {
        return true;
    }
    let outside = (dx.max(0.0)).powi(2) + (dy.max(0.0)).powi(2);
    outside <= half_width * half_width
}

/// True when the point is inside the triangle.
fn inside_triangle(x: f32, y: f32, points: [(f32, f32); 3]) -> bool {
    let sign = |ax: f32, ay: f32, bx: f32, by: f32| (x - bx) * (ay - by) - (ax - bx) * (y - by);
    let d1 = sign(points[0].0, points[0].1, points[1].0, points[1].1);
    let d2 = sign(points[1].0, points[1].1, points[2].0, points[2].1);
    let d3 = sign(points[2].0, points[2].1, points[0].0, points[0].1);
    let negative = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
    let positive = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
    !(negative && positive)
}

/// The mark as an egui image, for the window of the app.
pub fn logo_color_image(size: u32) -> eframe::egui::ColorImage {
    let rgba = logo_rgba(size);
    eframe::egui::ColorImage::from_rgba_unmultiplied([size as usize, size as usize], &rgba)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mark_is_drawn() {
        let pixels = logo_rgba(64);
        assert_eq!(pixels.len(), 64 * 64 * 4);
        // The middle of the badge is the colour of the gradient.
        let middle = ((32 * 64) + 32) * 4;
        assert!(pixels[middle + 3] > 200, "the badge must be opaque");
        // The corner is outside the badge.
        assert_eq!(pixels[3], 0, "the corner must be transparent");
    }

    #[test]
    fn the_arrow_is_white() {
        let pixels = logo_rgba(64);
        // The middle of the shaft is white.
        let index = ((20 * 64) + 32) * 4;
        assert!(pixels[index] > 240 && pixels[index + 1] > 240 && pixels[index + 2] > 240);
    }
}
