//! World discovery, summaries and integrity checks for Java Edition worlds.
//!
//! This crate works on world folders as a whole. It finds worlds, reads what
//! a library needs to show them, and verifies that every file reads and
//! writes back exactly. It never writes to a world itself: [`edit`] turns
//! edits into journal changes for a `cubit_session::Session` to commit.

pub mod bedrock_data;
pub mod chunk_data;
pub mod clipboard;
pub mod convert;
pub mod distribution;
pub mod edit;
mod entity;
mod error;
pub mod expr;
mod files;
pub mod formula;
pub mod game_world;
pub mod hollow;
pub mod hull;
pub mod item_data;
mod layout;
pub mod mask;
pub mod moves;
pub mod objects;
pub mod place;
pub mod player_data;
pub mod players;
pub mod raw_data;
pub mod region;
pub mod respawn;
pub mod shape;
pub mod stage;
pub mod structure;
pub mod substitutes;
mod summary;
pub mod terrain;
pub mod transform;
pub mod tree;
mod verify;
pub mod world_data;

/// Said of a world from before 1.12, which Cubit does not open.
pub const WORLD_TOO_OLD: &str = "Minecraft older than 1.12 last saved this world, and Cubit does not read such worlds. Open it once in Minecraft 1.13 or later, or better choose Edit > Optimize World there, which upgrades all of it; then open it here.";

pub use error::{Error, Result};
pub use files::{RegionKind, data_files, read_nbt_bytes, region_files};
pub use layout::{DIMENSIONS_FOLDER, Dimension, Layout, data_version, level_data};
pub use summary::{GameMode, RegionCounts, WorldSummary, read_summary, scan_folder};
pub use verify::{Finding, Tally, VerifyProgress, VerifyReport, verify_world};
