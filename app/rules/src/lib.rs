//! The rules of a download, with no window around them.
//!
//! `model` is the state machine and the shapes; `store` is the rows and the
//! guard that applies the machine. The native backend calls into this crate,
//! so the rules are testable with `cargo test` without a window.

pub mod model;
pub mod store;
