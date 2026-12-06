//! FlowGet — the domain: the types of the program, and nothing that draws,
//! fetches or dials.
//!
//! This crate is the boundary the split is built on. It may depend on `serde`
//! and `chrono`; it may **not** depend on `egui`, `eframe`, `ureq` or `tray-icon`.
//! A dependency it must never have is what `tests/no_ui.rs` reads the manifest
//! for: the point of the crate is that the engine, the command line and a
//! future head-less server can be built without a window toolkit, and a review
//! can check that in one place instead of trusting a comment.
//!
//! The files here were `src/i18n.rs` and `src/model.rs`: the types of a
//! download, the preferences, the categories, the statuses, and the strings of
//! the four languages. They moved; their content did not.

pub mod i18n;
pub mod model;
pub mod settings;
