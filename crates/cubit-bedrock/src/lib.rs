//! Minecraft Bedrock worlds, read exactly: the keys of chunk records,
//! sub-chunks of block states, heightmaps and biomes, and `level.dat`, over
//! the world's LevelDB database ([`cubit_leveldb`]).
//!
//! Every record this crate decodes writes back byte for byte; [`verify`]
//! checks that for a whole world. The forms are those of worlds since 1.18
//! (sub-chunks of versions 1, 8 and 9, `Data3D` biomes); the forms before
//! 1.2.13 and the old world type's 2D biomes are recognised and not read.

pub mod actors;
pub mod block_data;
pub mod block_entities;
pub mod convert;
pub mod data_3d;
pub mod delete;
pub mod edit;
pub mod entity_edit;
pub mod fresh;
pub mod java;
pub mod key;
pub mod looks;
pub mod players;
pub mod states;
pub mod storage;
pub mod structure;
pub mod sub_chunk;
pub mod verify;
pub mod world;

pub use actors::{Actor, ChunkActors, Stored};
pub use data_3d::{Biomes, Data3d};
pub use edit::{BLOCK_STATE_VERSION, Edits, PutBlockEntity, SetBiome, SetBlock};
pub use entity_edit::{BEDROCK_ENTITY, ENTITY_REFS, EntityChanges, EntityChunkEdit, with_world_start_count};
pub use java::{BEDROCK_BLOCK_ENTITY, JAVA_DOCUMENT_VERSION, JavaSection, java_state, state_parts};
pub use key::{ChunkKey, Dimension, tag};
pub use sub_chunk::{Layer, SubChunk, SubChunkError, state_command, state_text};
pub use verify::{Report, verify};
pub use world::{
    BlockEntities, Error, LevelDat, Result, Summary, World, db_create, game_mode_label, highest_sub_chunk,
    in_use, is_bedrock_world, lowest_sub_chunk,
};
