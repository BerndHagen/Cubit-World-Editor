//! Chunks deleted from a Bedrock world, for the game to make anew.
//!
//! A chunk is every record keyed by its position ([`ChunkKey`]): its
//! version, sub-chunks, heights and biomes, block entities, pending and
//! random ticks, finalized state, the old entity record 50 and whatever
//! else the game files under it. Its entities are records of their own,
//! named by its list (`digp`). [`World::delete_chunks`] removes all of them;
//! without its version record the game counts the chunk as never generated
//! and generates it again when a player comes near
//! (`tools/gate/bedrock-delete.mjs`). Records of the world that only name a
//! place in it, such as a player's position or a ticking area, are left as
//! they are, as deleting a Java chunk leaves them.

use std::collections::BTreeSet;

use cubit_leveldb::Change;

use crate::actors::{actor_key, parse_digp_key};
use crate::key::{ChunkKey, Dimension};
use crate::world::{Result, World};

impl World {
    /// The database changes that delete `chunks` (dimension, x, z), each
    /// whole with its entities, in one write batch's worth; a chunk the
    /// world does not hold adds none.
    pub fn delete_chunks(&self, chunks: &[(Dimension, i32, i32)]) -> Result<Vec<Change>> {
        let wanted: BTreeSet<(i32, i32, i32)> = chunks.iter().map(|&(d, x, z)| (d.0, x, z)).collect();
        let mut keys: Vec<Vec<u8>> = Vec::new();
        for key in self.db.keys() {
            if let Some(k) = ChunkKey::parse(key) {
                if wanted.contains(&(k.dimension.0, k.x, k.z)) {
                    keys.push(key.to_vec());
                }
            } else if let Some((d, x, z)) = parse_digp_key(key)
                && wanted.contains(&(d.0, x, z))
            {
                keys.push(key.to_vec());
                for storage in self.actor_list(d, x, z)?.unwrap_or_default() {
                    let actor = actor_key(storage);
                    if self.db.contains(&actor) {
                        keys.push(actor);
                    }
                }
            }
        }
        keys.sort();
        keys.dedup();
        Ok(keys.into_iter().map(Change::Delete).collect())
    }
}
