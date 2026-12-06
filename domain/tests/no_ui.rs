//! The boundary, read from the manifest: the domain may not name a window.
//!
//! The split this crate exists for has one rule that is worth a test: a build
//! of the domain - and of the engine, the command line and a future head-less
//! server that will depend on it - must never pull in a window toolkit. A
//! comment can be forgotten; a manifest cannot be changed quietly without this
//! failing.
//!
//! The test reads `Cargo.toml` as text on purpose: a dependency can be added
//! with a rename (`egui2 = { package = "egui" }`), with a feature, or through a
//! table this file cannot parse as TOML without the very crate it forbids. The
//! string of the forbidden name in the manifest is the failure.

/// The crates that draw a window, or make one usable. None of them belongs in
/// a build of the domain.
const FORBIDDEN: &[&str] = &[
    "eframe",
    "egui",
    "egui_extras",
    "tray-icon",
    "winit",
    "glutin",
    "wgpu",
    "egui-winit",
    "egui_glow",
];

#[test]
fn the_domain_does_not_depend_on_a_window() {
    let manifest = include_str!("../Cargo.toml");
    // Only the dependency tables matter; the comment above the test names some
    // of these words and must not count.
    let deps = manifest
        .split("[dependencies]")
        .nth(1)
        .expect("the domain has a [dependencies] table")
        .split('[')
        .next()
        .unwrap_or("");
    for forbidden in FORBIDDEN {
        assert!(
            !deps.contains(forbidden),
            "the domain must not depend on `{forbidden}`: the whole point of the crate is \
             that the engine, the command line and a head-less server build without a window"
        );
    }
}

#[test]
fn the_domain_does_not_dial_the_network() {
    // The same rule for the transport: a type of a download is not a request.
    let manifest = include_str!("../Cargo.toml");
    let deps = manifest
        .split("[dependencies]")
        .nth(1)
        .expect("the domain has a [dependencies] table")
        .split('[')
        .next()
        .unwrap_or("");
    for forbidden in ["reqwest", "ureq", "tokio", "curl", "hyper"] {
        assert!(
            !deps.contains(forbidden),
            "the domain must not depend on `{forbidden}`: saving a preference is not a request"
        );
    }
}
