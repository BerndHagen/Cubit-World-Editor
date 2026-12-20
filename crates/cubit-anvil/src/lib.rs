//! Exact reader and writer for Minecraft Java region files (`.mca`).
//!
//! A region file holds up to 32 x 32 chunks in 4 KiB sectors. Each chunk is
//! stored as compressed NBT; chunks larger than 1 MiB live in a separate
//! `c.<x>.<z>.mcc` file next to the region.
//!
//! The reader exposes each chunk's stored bytes unchanged, and the writer
//! stores them unchanged, so chunks that were not edited are never
//! recompressed or rewritten.

mod compression;
mod error;
mod lz4;
mod older;
mod region;
mod writer;

pub use compression::Compression;
pub use error::{Error, Result};
pub use older::{chunks_in_files, read_region, region_paths};
pub use region::{ChunkIndex, Region, StoredChunk, parse_region_name};
pub use writer::{BuiltRegion, RegionBuilder};

/// Bytes per sector.
pub const SECTOR_BYTES: usize = 4096;
/// Chunks along each side of a region.
pub const REGION_CHUNKS: usize = 32;
/// Chunks per region.
pub const CHUNKS_PER_REGION: usize = REGION_CHUNKS * REGION_CHUNKS;
