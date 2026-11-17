//! The small pictures of the downloads.
//!
//! A picture that was downloaded shows a small copy of itself in the list,
//! so the user sees what the file is without opening it. Only the pictures
//! are shown: a video would need a program that is not here.
//!
//! The picture is read once and kept, so the list stays quick even with
//! hundreds of rows.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// The size of the small picture.
pub const SIZE: usize = 48;

/// The file types that can be shown.
pub fn is_image(name: &str) -> bool {
    matches!(
        crate::model::extension_of(name).as_str(),
        "png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp" | "ico" | "tif" | "tiff"
    )
}

/// The small pictures, in memory.
///
/// The key is the path of the file: the picture of a file is read once.
#[derive(Default)]
pub struct Thumbnails {
    pictures: HashMap<PathBuf, Option<eframe::egui::TextureHandle>>,
    ctx: Option<eframe::egui::Context>,
}

impl Thumbnails {
    pub fn new(ctx: eframe::egui::Context) -> Self {
        Self {
            pictures: HashMap::new(),
            ctx: Some(ctx),
        }
    }

    /// The small picture of a file, when it is an image.
    ///
    /// The picture is read the first time it is asked for. A file that is
    /// not an image never gets a picture.
    pub fn get(&mut self, path: &Path) -> Option<eframe::egui::TextureHandle> {
        if !is_image(&path.to_string_lossy()) {
            return None;
        }
        let key = path.to_path_buf();
        if let Some(found) = self.pictures.get(&key) {
            return found.clone();
        }
        // The file is read here: it must not hold the window.
        let loaded = self.load(path);
        self.pictures.insert(key, loaded.clone());
        loaded
    }

    /// Forgets the pictures of the files that are not there any more.
    pub fn forget_missing(&mut self) {
        self.pictures.retain(|path, _| path.exists());
    }

    /// The pictures of the files that changed.
    pub fn forget(&mut self, path: &Path) {
        self.pictures.remove(path);
    }

    /// Reads the file and makes a small picture of it.
    fn load(&self, path: &Path) -> Option<eframe::egui::TextureHandle> {
        let ctx = self.ctx.as_ref()?;
        let bytes = std::fs::read(path).ok()?;
        // The file may be big: only the first part is read.
        let bytes = if bytes.len() > 4 * 1024 * 1024 {
            bytes[..4 * 1024 * 1024].to_vec()
        } else {
            bytes
        };
        let picture = image::load_from_memory(&bytes).ok()?.to_rgba8();
        let picture = resize(&picture, SIZE);
        let texture = eframe::egui::ColorImage::from_rgba_unmultiplied(
            [picture.width() as usize, picture.height() as usize],
            picture.as_raw(),
        );
        Some(ctx.load_texture(
            "flowget-thumb",
            texture,
            eframe::egui::TextureOptions::LINEAR,
        ))
    }
}

/// Makes a small copy of a picture, keeping the shape of it.
fn resize(source: &image::RgbaImage, size: usize) -> image::RgbaImage {
    let width = source.width() as usize;
    let height = source.height() as usize;
    if width == 0 || height == 0 {
        return image::RgbaImage::new(size as u32, size as u32);
    }
    // The picture keeps its shape: a wide picture stays wide.
    let (target_width, target_height) = if width >= height {
        (size, (size * height / width).max(1))
    } else {
        ((size * width / height).max(1), size)
    };
    let mut out = image::RgbaImage::new(target_width as u32, target_height as u32);
    for y in 0..target_height {
        for x in 0..target_width {
            let source_x = x * width / target_width;
            let source_y = y * height / target_height;
            let pixel = source.get_pixel(source_x as u32, source_y as u32);
            out.put_pixel(x as u32, y as u32, *pixel);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pictures_are_recognized() {
        assert!(is_image("photo.jpg"));
        assert!(is_image("PHOTO.PNG"));
        assert!(is_image("icon.webp"));
        // A video is not a picture.
        assert!(!is_image("movie.mp4"));
        assert!(!is_image("archive.zip"));
    }

    #[test]
    fn a_small_picture_keeps_its_shape() {
        // A wide picture stays wide.
        let wide = image::RgbaImage::new(200, 100);
        let small = resize(&wide, SIZE);
        assert_eq!(small.width(), SIZE as u32);
        assert_eq!(small.height(), (SIZE / 2) as u32);
        // A tall picture stays tall.
        let tall = image::RgbaImage::new(100, 400);
        let small = resize(&tall, SIZE);
        assert_eq!(small.height(), SIZE as u32);
        assert!(small.width() < SIZE as u32);
    }
}
