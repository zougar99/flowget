//! FlowGet — the engine: everything that moves bytes, and nothing that draws
//! a window.
//!
//! The transfers (`engine`), the HLS playlists, the browser history, the
//! archive tools, the ffmpeg merge and the torrent handoff. It depends on the
//! domain and on the crates of a transport; it must never name `egui`,
//! `eframe`, `tray-icon` or `winit`, so a command-line build, a test and a
//! future head-less server can carry it.
//!
//! The names are re-exported at the root the way the binary crate used them
//! (`crate::engine::…`, `crate::hls::…`), so the code that stayed behind resolves
//! the same paths it always did.

pub mod engine;
pub mod hls;
pub mod media_merge;
pub mod tools;
pub mod torrent;
pub mod transfer;

// The two helpers of the domain that the engine builds with: a re-export here
// means `flowget_engine::model::Download` is the same type the app uses.
pub use flowget_domain::model;
