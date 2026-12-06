//! FlowGet — shared library code for the desktop app and the native
//! messaging host.
//!
//! * `flowget.exe` — the desktop application (egui window).
//! * `flowget-host.exe` — the native messaging host the browser starts.

// The domain lives in its own crate (`domain/`), with no window and no
// network. The two names it had in this tree are re-exported here, so every
// `crate::model::Download` and `crate::i18n::Locale` in the code below keeps
// resolving exactly as before: the split changed where the types are built,
// not how they are named.
pub use flowget_domain::i18n;
pub use flowget_domain::model;

pub mod api;
pub mod app;
pub mod cli;
pub mod design;
pub mod engine;
pub mod hls;
pub mod inbox;
pub mod ipc;
pub mod logo;
pub mod media_merge;
pub mod native_host;
pub mod power;
pub mod sound;
pub mod thumbs;
pub mod toast;
pub mod tools;
pub mod torrent;
pub mod transfer;
pub mod update;
pub mod whats_new;
pub mod ws;
