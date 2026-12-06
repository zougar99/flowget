//! The boundary of the engine, read from its manifest.
//!
//! The point of `flowget-engine` is that a build with no window carries the
//! whole transport: the command line, a test, a future head-less server. A
//! comment can be forgotten; a dependency cannot appear without this failing.

#[test]
fn the_engine_does_not_depend_on_a_window() {
    let manifest = include_str!("../Cargo.toml");
    let deps = manifest
        .split("[dependencies]")
        .nth(1)
        .expect("the engine has a [dependencies] table")
        .split('[')
        .next()
        .unwrap_or("");
    for forbidden in [
        "eframe",
        "egui",
        "egui_extras",
        "tray-icon",
        "winit",
        "glutin",
        "wgpu",
    ] {
        assert!(
            !deps.contains(forbidden),
            "the engine must not depend on `{forbidden}`: the transfers have no window"
        );
    }
}
