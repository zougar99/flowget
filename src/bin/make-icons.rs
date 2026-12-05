//! Writes the icons of the app and of the extension.
//!
//!     cargo run --release --bin make-icons
//!
//! The mark is drawn once (`logo.rs`) and written in every size the browser
//! and Windows want.

use flowget::logo::logo_rgba;
use std::fs;
use std::path::{Path, PathBuf};

/// The sizes the browser asks for.
const BROWSER_SIZES: [u32; 5] = [16, 32, 48, 64, 128];
/// The sizes of the program.
const APP_SIZES: [u32; 6] = [16, 24, 32, 48, 64, 256];

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let project = project_dir()?;
    let extension = project.join("extension-v2");
    let assets = project.join("assets");
    fs::create_dir_all(&assets)?;

    // The icons of the extension (Chrome and Firefox use the same ones).
    for browser in ["chrome", "firefox"] {
        let folder = extension.join(browser).join("icons");
        fs::create_dir_all(&folder)?;
        for size in BROWSER_SIZES {
            let path = folder.join(format!("icon{size}.png"));
            write_png(&path, size)?;
            println!("{}", path.display());
        }
    }

    // The icons of the program.
    for size in APP_SIZES {
        let path = assets.join(format!("flowget-{size}.png"));
        write_png(&path, size)?;
        println!("{}", path.display());
    }

    // The mark in the sizes the README, the shop page and GitHub use.
    for size in [512u32, 1024] {
        let path = assets.join(format!("logo-{size}.png"));
        write_png(&path, size)?;
        println!("{}", path.display());
    }

    // The icon of the program file (Windows).
    let ico = assets.join("flowget.ico");
    write_ico(&ico, &[16, 32, 48, 64, 128, 256])?;
    println!("{}", ico.display());

    // The mark inside the two program files, so the taskbar and the Explorer
    // show it too: the app, and the setup wizard (which is built after this
    // one is run at release time, so `build-setup.ps1` calls this again).
    for name in ["flowget.exe", "flowget-setup.exe"] {
        let exe = project.join("target").join("release").join(name);
        if exe.is_file() {
            match patch_exe_icon(&exe, &[16, 32, 48, 64, 128, 256]) {
                Ok(()) => println!("the icon of {} was updated", exe.display()),
                Err(err) => println!("the icon of {} was not changed: {err}", exe.display()),
            }
        }
    }

    Ok(())
}

/// Puts the mark into the program file as its icon.
fn patch_exe_icon(exe: &Path, sizes: &[u32]) -> Result<(), Box<dyn std::error::Error>> {
    use std::os::windows::ffi::OsStrExt;

    #[link(name = "kernel32")]
    extern "system" {
        fn BeginUpdateResourceW(
            file: *const u16,
            update: i32,
            discard: i32,
        ) -> *mut std::ffi::c_void;
        fn UpdateResourceW(
            update: *mut std::ffi::c_void,
            kind: *const u16,
            name: *const u16,
            language: u16,
            data: *const u8,
            size: u32,
        ) -> i32;
        fn EndUpdateResourceW(update: *mut std::ffi::c_void, discard: i32) -> i32;
    }

    const RT_ICON: u16 = 3;
    const RT_GROUP_ICON: u16 = 14;
    const LANGUAGE: u16 = 0x0409; // English (United States)

    let wide: Vec<u16> = exe
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    unsafe {
        let handle = BeginUpdateResourceW(wide.as_ptr(), 0, 0);
        if handle.is_null() {
            return Err("the program file cannot be opened".into());
        }

        // Every size is a picture of its own.
        let mut entries: Vec<u8> = Vec::new();
        for (index, size) in sizes.iter().enumerate() {
            let rgba = logo_rgba(*size);
            let image = image::RgbaImage::from_raw(*size, *size, rgba)
                .ok_or("the image has the wrong size")?;
            let mut png: Vec<u8> = Vec::new();
            image.write_to(
                &mut std::io::Cursor::new(&mut png),
                image::ImageFormat::Png,
            )?;
            let id = (index + 1) as u16;
            let ok = UpdateResourceW(
                handle,
                &RT_ICON as *const u16,
                &id as *const u16,
                LANGUAGE,
                png.as_ptr(),
                png.len() as u32,
            );
            if ok == 0 {
                EndUpdateResourceW(handle, 1);
                return Err("the picture could not be written".into());
            }
            // The entry of the group.
            entries.push(if *size >= 256 { 0 } else { *size as u8 });
            entries.push(if *size >= 256 { 0 } else { *size as u8 });
            entries.push(0); // colours in the palette
            entries.push(0); // reserved
            entries.extend_from_slice(&1u16.to_le_bytes()); // colour planes
            entries.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
            entries.extend_from_slice(&(png.len() as u32).to_le_bytes());
            entries.extend_from_slice(&id.to_le_bytes());
        }

        // The group that Windows shows.
        let mut group: Vec<u8> = Vec::new();
        group.extend_from_slice(&0u16.to_le_bytes()); // reserved
        group.extend_from_slice(&1u16.to_le_bytes()); // type: icon
        group.extend_from_slice(&(sizes.len() as u16).to_le_bytes());
        group.extend_from_slice(&entries);
        let group_id: u16 = 1;
        let ok = UpdateResourceW(
            handle,
            &RT_GROUP_ICON as *const u16,
            &group_id as *const u16,
            LANGUAGE,
            group.as_ptr(),
            group.len() as u32,
        );
        if ok == 0 {
            EndUpdateResourceW(handle, 1);
            return Err("the group of the icon could not be written".into());
        }
        if EndUpdateResourceW(handle, 0) == 0 {
            return Err("the program file could not be finished".into());
        }
    }
    Ok(())
}

/// The folder of the app (the parent of `src`).
fn project_dir() -> Result<PathBuf, Box<dyn std::error::Error>> {
    // The program runs from `target/release`, so the app is two levels up.
    let exe = std::env::current_exe()?;
    let mut path = exe.as_path();
    while let Some(parent) = path.parent() {
        if parent.join("Cargo.toml").is_file() {
            return Ok(parent.to_path_buf());
        }
        path = parent;
    }
    Err("could not find the app folder".into())
}

/// Writes one PNG.
fn write_png(path: &Path, size: u32) -> Result<(), Box<dyn std::error::Error>> {
    let rgba = logo_rgba(size);
    let image = image::RgbaImage::from_raw(size, size, rgba).ok_or("the image has the wrong size")?;
    image.save(path)?;
    Ok(())
}

/// Writes an .ico file with the given sizes (the images are PNG inside, which
/// Windows understands since Vista).
fn write_ico(path: &Path, sizes: &[u32]) -> Result<(), Box<dyn std::error::Error>> {
    let mut images: Vec<(u32, Vec<u8>)> = Vec::new();
    for size in sizes {
        let rgba = logo_rgba(*size);
        let image = image::RgbaImage::from_raw(*size, *size, rgba)
            .ok_or("the image has the wrong size")?;
        let mut bytes: Vec<u8> = Vec::new();
        image
            .write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png)?;
        images.push((*size, bytes));
    }

    let mut ico: Vec<u8> = Vec::new();
    ico.extend_from_slice(&0u16.to_le_bytes()); // reserved
    ico.extend_from_slice(&1u16.to_le_bytes()); // type: icon
    ico.extend_from_slice(&(images.len() as u16).to_le_bytes());

    // The directory: 16 bytes for every image.
    let mut offset = 6 + images.len() * 16;
    for (size, bytes) in &images {
        ico.push(if *size >= 256 { 0 } else { *size as u8 });
        ico.push(if *size >= 256 { 0 } else { *size as u8 });
        ico.push(0); // colours in the palette
        ico.push(0); // reserved
        ico.extend_from_slice(&1u16.to_le_bytes()); // colour planes
        ico.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
        ico.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        ico.extend_from_slice(&(offset as u32).to_le_bytes());
        offset += bytes.len();
    }
    for (_, bytes) in &images {
        ico.extend_from_slice(bytes);
    }
    fs::write(path, ico)?;
    Ok(())
}
