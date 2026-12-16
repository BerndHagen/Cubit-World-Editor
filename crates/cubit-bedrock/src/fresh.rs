//! Chunks made from nothing, for a world Cubit writes itself.

use cubit_leveldb::Change;

use crate::data_3d::{Biomes, Data3d};
use crate::key::{ChunkKey, Dimension, tag};
use crate::storage;
use crate::world::{highest_sub_chunk, lowest_sub_chunk};

/// The chunk storage version Bedrock 1.26.70 writes.
const CHUNK_VERSION: u8 = 42;
/// `FinalizedState` of a chunk the game has finished.
const FINISHED: i32 = 2;

/// The records of a finished chunk of air, `biome` everywhere, for
/// [`crate::World::edit`] to set blocks in. The game takes a chunk with
/// these as its own and makes nothing more in it.
pub fn new_chunk(dimension: Dimension, cx: i32, cz: i32, biome: u32) -> Vec<Change> {
    let subs = i32::from(highest_sub_chunk(dimension)) - i32::from(lowest_sub_chunk(dimension)) + 1;
    let mut biomes = vec![Biomes::of_values(&[biome; storage::VOLUME])];
    biomes.extend((1..subs).map(|_| Biomes::SameAsBelow));
    let data = Data3d { heights: [0; 256], biomes };
    let put = |t: u8, v: Vec<u8>| Change::Put(ChunkKey::new(dimension, cx, cz, t).to_bytes(), v);
    vec![
        put(tag::VERSION, vec![CHUNK_VERSION]),
        put(tag::FINALIZED_STATE, FINISHED.to_le_bytes().to_vec()),
        put(tag::DATA_3D, data.write()),
    ]
}
