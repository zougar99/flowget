use std::{fs, path::Path};

fn main() {
    // `cargo run --bin release -- --setup` writes the real payload before building. This only
    // guarantees the file exists so `cargo build` alone still compiles.
    let payload = Path::new("payload.zip");
    if !payload.exists() {
        fs::write(payload, b"").ok();
    }
    println!("cargo:rerun-if-changed=payload.zip");

    // The same for the mark: `release --setup` copies `assets/flowget.ico`
    // here before the build, so the wizard's own window carries the icon of
    // the app. A `cargo build` alone leaves the file empty and the wizard
    // draws its two letters.
    let icon = Path::new("icon.ico");
    if !icon.exists() {
        fs::write(icon, b"").ok();
    }
    println!("cargo:rerun-if-changed=icon.ico");

    // The version the wizard shows is the version of the program it installs,
    // not the wizard's own (0.1.0, which never moves). The root manifest is
    // the one place that number lives, so it is read at build time and handed
    // to `main.rs` as an environment variable.
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../Cargo.toml");
    println!("cargo:rerun-if-changed=../Cargo.toml");
    let text = fs::read_to_string(&root).expect("the root Cargo.toml");
    let version = text
        .lines()
        .find_map(|line| line.strip_prefix("version = \""))
        .and_then(|rest| rest.split('"').next())
        .expect("a version in the root Cargo.toml");
    println!("cargo:rustc-env=FLOWGET_VERSION={version}");
}
