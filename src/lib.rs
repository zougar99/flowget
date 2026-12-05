//! FlowGet — shared library code for the desktop app and the native
//! messaging host.
//!
//! * `flowget.exe` — the desktop application (egui window).
//! * `flowget-host.exe` — the native messaging host the browser starts.

pub mod api;
pub mod app;
pub mod cli;
pub mod design;
pub mod engine;
pub mod hls;
pub mod i18n;
pub mod inbox;
pub mod ipc;
pub mod logo;
pub mod media_merge;
pub mod model;
pub mod native_host;
pub mod power;
pub mod sound;
pub mod thumbs;
pub mod tools;
pub mod toast;
pub mod torrent;
pub mod transfer;
pub mod update;
pub mod whats_new;
pub mod ws;
