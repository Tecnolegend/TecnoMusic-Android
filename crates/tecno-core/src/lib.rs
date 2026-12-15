//! TecnoMusic engine: playback, library, providers and settings.
//!
//! Pure Rust: no UI, no Android or Windows types. UI shells talk to it through
//! plain data and commands, so the same engine runs on every platform.

pub mod demo;
pub mod model;

pub use model::{Source, Track};

/// Engine version, shown in About.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
