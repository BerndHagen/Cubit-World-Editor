//! Setting blocks in a chunk the way the game does when it places them.

use std::collections::{HashMap, HashSet};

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
    // Each position once, in the order first asked for, as the game's list keeps them.
    let mut fit = FitList::default();
    let mut outside: HashSet<[i32; 3]> = HashSet::new();
    // A fill gives the same few states again and again: prepare each once.
    let mut prepared: Vec<(&'s BlockState, BlockState, PlacedBlockEntity)> = Vec::new();
    // Only these positions have a block entity to lose.
    let had_entity: HashSet<[i32; 3]> = chunk.block_entities().filter_map(|b| b.position()).collect();
    for (position, given) in blocks {
        let [x, y, z] = position;
        if (x.div_euclid(16), z.div_euclid(16)) != (cx, cz) {
            return Err(Error::Edit { reason: format!("{x} {y} {z} is outside chunk {cx}, {cz}") });
        }
        let slot = match prepared.iter().position(|(g, _, _)| std::ptr::eq(*g, given) || *g == given) {
            Some(slot) => slot,
            None => {
                // Since 26.3 the game stores default states by their id alone; write as it does.
                let state = cubit_registry::for_storage(given, data_version);
                let entity = cubit_registry::placed_block_entity(data_version, &state.name);
                prepared.push((given, state, entity));
                prepared.len() - 1
            }
        };
        let (_, state, entity) = &prepared[slot];
        let previous = chunk.block(local(x), y, local(z));
        // A section the chunk leaves out (before 1.18) is air already.
        if previous == Some(state) || (previous.is_none() && state.name == "minecraft:air") {
            continue;
        }
        if previous.map(|p| p.name.as_str()) != Some(state.name.as_str()) && had_entity.contains(&position) {
            lose_entity.insert(position);
        }
        if let PlacedBlockEntity::Of(kind) = entity {
            new_entities.push((position, kind));
        }
        chunk.blocks_mut(y).map_err(chunk_error)?.set_ref((local(y) * 16 + local(z)) * 16 + local(x), state);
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
    // A block keeps the block entity it has; the others get a fresh one.
    let kept: HashSet<[i32; 3]> = chunk.block_entities().filter_map(|b| b.position()).collect();
    let fresh = new_entities
        .into_iter()
        .filter(|(position, _)| !kept.contains(position))
        .map(|([x, y, z], kind)| {
            let mut entity = Compound::new();
            entity.insert("id", Tag::String(kind.into()));
            entity.insert("x", Tag::Int(x));
            entity.insert("y", Tag::Int(y));
            entity.insert("z", Tag::Int(z));
            entity
        })
        .collect();
    chunk.put_block_entities(fresh).map_err(chunk_error)?;
    chunk.request_shape_updates(fit.positions).map_err(chunk_error)?;
    placed.outside = outside.into_iter().collect();
    placed.outside.sort_unstable();
    Ok(placed)
}

/// Positions within one chunk, each kept once, in the order first pushed.
#[derive(Default)]
struct FitList {
    positions: Vec<[i32; 3]>,
    /// Per section height, a bit for each of its 4096 positions; the last
    /// section used is kept at hand, as positions come section by section.
    seen: HashMap<i32, Box<[u64; 64]>>,
    last: Option<(i32, Box<[u64; 64]>)>,
}

impl FitList {
    fn push(&mut self, p @ [x, y, z]: [i32; 3]) {
        let sy = y.div_euclid(16);
        if self.last.as_ref().is_none_or(|(s, _)| *s != sy) {
            if let Some((s, bits)) = self.last.take() {
                self.seen.insert(s, bits);
            }
            let bits = self.seen.remove(&sy).unwrap_or_else(|| Box::new([0; 64]));
            self.last = Some((sy, bits));
        }
        let Some((_, bits)) = self.last.as_mut() else { return };
        let i =
            usize::try_from((y.rem_euclid(16) * 16 + z.rem_euclid(16)) * 16 + x.rem_euclid(16)).unwrap_or(0);
        let (word, bit) = (i / 64, 1u64 << (i % 64));
        if bits[word] & bit == 0 {
            bits[word] |= bit;
            self.positions.push(p);
        }
    }
}
