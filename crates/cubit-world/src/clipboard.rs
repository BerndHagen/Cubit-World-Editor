//! Copied blocks: a box of block states with their block entities and the
//! entities in it, as
//! [`crate::stage::Stage::copy`] reads them, for pasting elsewhere, turned
//! or mirrored ([`crate::transform`]).

use std::collections::HashMap;

use cubit_chunk::BlockState;
use cubit_nbt::{Compound, Tag};

use crate::transform::Transform;

/// A position of the box the world had no block for: a chunk the game had
/// not generated, or a height outside the world. Pasting leaves it alone.
pub(crate) const NOTHING: u16 = u16::MAX;

/// The most blocks one copy may hold: about 270 MB of block indices.
pub const MAX_BLOCKS: u64 = 1 << 27;

/// A copied box of blocks. Positions are local, from 0 to the size minus 1
/// on each axis, from the box's lowest corner.
#[derive(Clone, Debug, PartialEq)]
pub struct Clipboard {
    size: [u32; 3],
    /// Each state with every property, as the world's version has them.
    palette: Vec<BlockState>,
    /// Per position, y then z then x, an index into the palette, or NOTHING.
    indices: Vec<u16>,
    /// Block entities by local position, as stored (x, y and z are set anew on paste).
    block_entities: Vec<([i32; 3], Compound)>,
    /// Entities whose position is in the box, as stored, positions in world coordinates.
    entities: Vec<Compound>,
    /// The box's lowest corner in the world it was copied from.
    origin: [i32; 3],
    data_version: i32,
}

impl Clipboard {
    pub(crate) fn new(
        size: [u32; 3],
        palette: Vec<BlockState>,
        indices: Vec<u16>,
        block_entities: Vec<([i32; 3], Compound)>,
        entities: Vec<Compound>,
        origin: [i32; 3],
        data_version: i32,
    ) -> Self {
        Self { size, palette, indices, block_entities, entities, origin, data_version }
    }

    /// Entities copied with the blocks.
    pub fn entity_count(&self) -> usize {
        self.entities.len()
    }

    pub(crate) fn entities(&self) -> &[Compound] {
        &self.entities
    }

    pub(crate) fn origin(&self) -> [i32; 3] {
        self.origin
    }

    /// The box's size in blocks along x, y and z.
    pub fn size(&self) -> [u32; 3] {
        self.size
    }

    /// The data version of the world the blocks were copied from.
    pub fn data_version(&self) -> i32 {
        self.data_version
    }

    /// Blocks other than air, and positions the world had a block for.
    pub fn counts(&self) -> (u64, u64) {
        let air: Vec<bool> = self.palette.iter().map(is_air).collect();
        let mut solid = 0;
        let mut known = 0;
        for &i in &self.indices {
            if i != NOTHING {
                known += 1;
                if !air[usize::from(i)] {
                    solid += 1;
                }
            }
        }
        (solid, known)
    }

    pub fn block_entity_count(&self) -> usize {
        self.block_entities.len()
    }

    fn index(&self, [x, y, z]: [i32; 3]) -> Option<usize> {
        let [sx, sy, sz] = self.size.map(|s| i32::try_from(s).unwrap_or(i32::MAX));
        if !(0..sx).contains(&x) || !(0..sy).contains(&y) || !(0..sz).contains(&z) {
            return None;
        }
        usize::try_from((i64::from(y) * i64::from(sz) + i64::from(z)) * i64::from(sx) + i64::from(x)).ok()
    }

    /// The block at a local position; `None` outside the box and where the
    /// world had no block.
    pub fn block(&self, local: [i32; 3]) -> Option<&BlockState> {
        let i = *self.indices.get(self.index(local)?)?;
        (i != NOTHING).then(|| &self.palette[usize::from(i)])
    }

    /// The palette index at a local position, for a paste that transforms
    /// the palette once; `None` where [`Clipboard::block`] is.
    pub fn palette_index(&self, local: [i32; 3]) -> Option<usize> {
        let i = *self.indices.get(self.index(local)?)?;
        (i != NOTHING).then_some(usize::from(i))
    }

    /// The distinct states copied, which [`Clipboard::palette_index`] indexes.
    pub fn palette(&self) -> &[BlockState] {
        &self.palette
    }

    /// The block entities by local position.
    pub(crate) fn block_entities(&self) -> HashMap<[i32; 3], &Compound> {
        self.block_entities.iter().map(|(p, c)| (*p, c)).collect()
    }

    /// The block entity as it is to be placed at world position `at`:
    /// its data with x, y and z set there.
    pub(crate) fn placed_entity(data: &Compound, [x, y, z]: [i32; 3]) -> Compound {
        let mut c = data.clone();
        c.insert("x", Tag::Int(x));
        c.insert("y", Tag::Int(y));
        c.insert("z", Tag::Int(z));
        c
    }

    /// The size of the box a paste with this transform covers.
    pub fn pasted_size(&self, transform: Transform) -> [u32; 3] {
        transform.size(self.size)
    }
}

/// Air of any kind, which a paste can leave out.
pub fn is_air(state: &BlockState) -> bool {
    matches!(state.name.as_str(), "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air")
}
