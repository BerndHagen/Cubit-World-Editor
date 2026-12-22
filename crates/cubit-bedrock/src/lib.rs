//! Minecraft Bedrock worlds, read exactly: the keys of chunk records,
//! sub-chunks of block states, heightmaps and biomes, and `level.dat`, over
//! the world's LevelDB database ([`cubit_leveldb`]).
//!
//! Every record this crate decodes writes back byte for byte; [`verify`]
//! checks that for a whole world. Worlds of every version are read, their block
//! states in today's form ([`upgrade`]); a chunk keeps the form it has when
//! Cubit writes it, so far as the game still takes it.

pub mod actors;
pub mod block_data;
pub mod block_entities;
pub mod commands;
pub mod convert;
pub mod data_2d;
pub mod data_3d;
pub mod delete;
pub mod edit;
pub mod effects;
pub mod entity_edit;
pub mod frames;
pub mod fresh;
pub mod item_data;
pub mod java;
pub mod key;
pub mod looks;
mod loot;
pub mod map_marks;
pub mod old_block_entities;
pub mod old_entities;
pub mod old_items;
pub mod paintings;
pub mod players;
pub mod states;
pub mod storage;
pub mod structure;
pub mod sub_chunk;
pub mod text;
pub mod upgrade;
pub mod verify;
pub mod world;

pub use actors::{Actor, ChunkActors, Stored};
pub use data_2d::Data2d;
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
