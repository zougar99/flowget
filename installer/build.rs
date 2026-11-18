use std::{fs, path::Path};

fn main() {
    // build-setup.ps1 writes the real payload before building. This only
    // guarantees the file exists so `cargo build` alone still compiles.
    let payload = Path::new("payload.zip");
    if !payload.exists() {
        fs::write(payload, b"").ok();
    }
    println!("cargo:rerun-if-changed=payload.zip");
}
