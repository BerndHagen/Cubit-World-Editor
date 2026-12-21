//! A typed model of Minecraft Java Edition chunks, from 1.13 on.
//!
//! [`Chunk`] decodes a block chunk's sections into palettes of block states
//! and biomes, and its height maps into one value per column, across the
//! formats the game has used:
//!
//! | Versions | Layout | Packing |
//! | --- | --- | --- |
//! | 1.13 to 1.15 | `Level` compound, `Palette` and `BlockStates` | values span longs |
//! | 1.16 to 1.17 | the same | values aligned to longs |
//! | 1.18 and later | root compound, `block_states` and `biomes` | values aligned to longs |
//!
//! Everything else stays the stored NBT and is written back untouched.
//! [`Chunk::to_nbt`] with [`Encode::All`] rebuilds every decoded part from
//! the model; for an unchanged chunk the result is identical to the stored
//! document, which is how the model is checked against real worlds.
//!
//! Entity chunks (the `entities` folder, since 1.17) are read by [`EntityChunk`].

mod block;
mod chunk;
mod container;
mod entities;
mod error;
pub mod packed;

pub use block::{BlockState, ID_PALETTE};
pub use chunk::{
    BLOCK_BIOMES, BiomeStorage, Chunk, Encode, FLATTENING, Heightmap, Layout, SECTION_BIOMES, SECTION_BLOCKS,
    Section, StoredBiome, section_biome_index,
};
pub use container::PalettedContainer;
pub use entities::{BlockEntity, Entity, EntityChunk};
pub use error::ChunkError;
