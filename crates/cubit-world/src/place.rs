//! Setting blocks in a chunk the way the game does when it places them.

use std::collections::HashSet;

use cubit_chunk::{BlockState, Chunk};
use cubit_nbt::{Compound, Tag};
use cubit_registry::PlacedBlockEntity;

use crate::{Error, Result};

/// The block itself and its six neighbours.
const AROUND: [[i32; 3]; 7] =
    [[0, 0, 0], [1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]];

/// What placing blocks in one chunk did.
#[derive(Debug, Default)]
pub struct Placed {
    /// Blocks whose state changed; a block set to the state it has is not counted.
    pub changed: usize,
    /// Neighbours of changed blocks that lie in other chunks: the game is to
    /// fit them too, through their own chunks; see
    /// [`Chunk::request_shape_updates`].
    pub outside: Vec<[i32; 3]>,
}

/// Sets blocks of one chunk, given by world position, as the game's own
/// setBlock leaves things:
///
/// - each state is written as the chunk's version stores it
///   ([`cubit_registry::for_storage`]);
/// - a block replaced by a different block loses its block entity, and a
///   block the game gives one to gets a fresh `{id, x, y, z}` where none is
///   stored, while the same block in another state keeps its data
///   ([`cubit_registry::placed_block_entity`]);
/// - the game is asked to compute light and height maps again and to fit
///   each changed block and its neighbours to each other when it loads the
///   chunk ([`Chunk::request_relight`], [`Chunk::drop_heightmaps`],
///   [`Chunk::request_shape_updates`]).
///
/// Blocks that already have the given state change nothing. Before 1.18 a
/// section that is all air gets blocks first ([`Chunk::blocks_mut`]).
pub fn place_in_chunk<'s>(
    chunk: &mut Chunk,
    blocks: impl IntoIterator<Item = ([i32; 3], &'s BlockState)>,
) -> Result<Placed> {
    let (cx, cz) = chunk.position();
    let chunk_error = |e: cubit_chunk::ChunkError| Error::Edit { reason: format!("chunk {cx}, {cz}: {e}") };
    let data_version = chunk.data_version();
    let local = |v: i32| usize::try_from(v.rem_euclid(16)).unwrap_or(0);
    let mut placed = Placed::default();
    let mut lose_entity: HashSet<[i32; 3]> = HashSet::new();
    let mut new_entities: Vec<([i32; 3], &'static str)> = Vec::new();
    let mut fit: Vec<[i32; 3]> = Vec::new();
    let mut outside: HashSet<[i32; 3]> = HashSet::new();
    for (position, state) in blocks {
        let [x, y, z] = position;
        if (x.div_euclid(16), z.div_euclid(16)) != (cx, cz) {
            return Err(Error::Edit { reason: format!("{x} {y} {z} is outside chunk {cx}, {cz}") });
        }
        // Since 26.3 the game stores default states by their id alone; write as it does.
        let state = cubit_registry::for_storage(state, data_version);
        let previous = chunk.block(local(x), y, local(z));
        // A section the chunk leaves out (before 1.18) is air already.
        if previous == Some(&state) || (previous.is_none() && state.name == "minecraft:air") {
            continue;
        }
        if previous.map(|p| p.name.as_str()) != Some(state.name.as_str()) {
            lose_entity.insert(position);
        }
        if let PlacedBlockEntity::Of(kind) = cubit_registry::placed_block_entity(data_version, &state.name) {
            new_entities.push((position, kind));
        }
        chunk.blocks_mut(y).map_err(chunk_error)?.set((local(y) * 16 + local(z)) * 16 + local(x), state);
        placed.changed += 1;
        for [dx, dy, dz] in AROUND {
            let p = [x + dx, y + dy, z + dz];
            if (p[0].div_euclid(16), p[2].div_euclid(16)) == (cx, cz) {
                fit.push(p);
            } else {
                outside.insert(p);
            }
        }
    }
    if placed.changed == 0 {
        return Ok(placed);
    }
    chunk.request_relight();
    chunk.drop_heightmaps();
    chunk.remove_block_entities(&lose_entity).map_err(chunk_error)?;
    for (position, kind) in new_entities {
        if chunk.block_entity_at(position).is_none() {
            let [x, y, z] = position;
            let mut entity = Compound::new();
            entity.insert("id", Tag::String(kind.into()));
            entity.insert("x", Tag::Int(x));
            entity.insert("y", Tag::Int(y));
            entity.insert("z", Tag::Int(z));
            chunk.put_block_entity(entity).map_err(chunk_error)?;
        }
    }
    chunk.request_shape_updates(fit).map_err(chunk_error)?;
    placed.outside = outside.into_iter().collect();
    placed.outside.sort_unstable();
    Ok(placed)
}
