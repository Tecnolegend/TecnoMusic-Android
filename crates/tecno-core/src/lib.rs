//! TecnoMusic engine: playback, library, providers, downloads and settings.
//! Pure Rust; no UI or platform types.

pub mod analysis;
pub mod core;
pub mod demo;
pub mod downloads;
pub mod library;
pub mod lyrics;
pub mod meta;
pub mod model;
pub mod net;
pub mod player;
pub mod presence;
pub mod providers;
pub mod queue;
pub mod scanner;
pub mod taste;
pub mod testutil;
pub mod tint;

pub use crate::core::{Core, Paths, Settings, background};
pub use model::{Group, Playlist, Provider, Source, Track};
pub use player::{Command, PlayState, Player, Status};

/// Engine version, shown in Settings > About.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
