//! The rules of a download, with no window around them.
//!
//! `model` is the state machine and the shapes; `store` is the rows and the
//! guard that applies the machine. The Tauri shell (and, later, the CLI and the
//! local API) call into this crate, so a rule holds for every entry point at
//! once, and every rule below is testable with `cargo test` on a machine with
//! no GTK and no webview.

pub mod model;
pub mod store;
