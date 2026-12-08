//! A chunk as the viewer needs it: blocks and biomes only, compactly stored.
//!
//! The chunk model keeps the whole stored document so that it can write a
//! chunk back byte for byte, and holds block indices unpacked; that is about
//! 400 KB for a modern chunk. Drawing and picking need neither, so the
//! viewer's cache holds this read-only form instead: block states completed
//! with their defaults once, indices packed into as few bits as the palette
//! allows, and nothing at all for a section of a single block.

use cubit_chunk::{BlockState, Chunk, PalettedContainer};

/// Indices into a palette, packed into 0, 1, 2, 4, 8 or 16 bits each. Each
/// width divides 64, so no index spans two words.
#[derive(Clone, Debug)]
struct Packed {
    bits: u32,
    words: Box<[u64]>,
}

impl Packed {
    /// Packs `indices`, all below `palette_len`.
    fn new(indices: &[u16], palette_len: usize) -> Self {
        let bits = match palette_len {
            0 | 1 => 0,
            2 => 1,
            3..=4 => 2,
            5..=16 => 4,
            17..=256 => 8,
            _ => 16,
        };
        if bits == 0 {
            return Self { bits, words: Box::new([]) };
        }
        let per_word = 64 / bits as usize;
        let mut words = vec![0u64; indices.len().div_ceil(per_word)];
        for (i, &index) in indices.iter().enumerate() {
            words[i / per_word] |= u64::from(index) << ((i % per_word) as u32 * bits);
        }
        Self { bits, words: words.into_boxed_slice() }
    }

    fn get(&self, i: usize) -> usize {
        if self.bits == 0 {
            return 0;
        }
        let per_word = 64 / self.bits as usize;
        let word = self.words[i / per_word];
        ((word >> ((i % per_word) as u32 * self.bits)) & ((1u64 << self.bits) - 1)) as usize
    }

    #[cfg(test)]
    fn bytes(&self) -> usize {
        self.words.len() * 8
    }
}

/// A palette and its packed indices.
#[derive(Clone, Debug)]
struct Container<T> {
    palette: Box<[T]>,
    indices: Packed,
}

impl<T> Container<T> {
    fn get(&self, i: usize) -> &T {
        &self.palette[self.indices.get(i)]
    }
}

/// One section's blocks: 16 x 16 x 16, indexed `(y * 16 + z) * 16 + x`.
#[derive(Clone, Debug)]
pub struct ViewBlocks(Container<BlockState>);

impl ViewBlocks {
    /// The section's distinct states, every one with all its properties.
    pub fn palette(&self) -> &[BlockState] {
        &self.0.palette
    }

    /// The palette index of the block at `i`.
    pub fn index(&self, i: usize) -> usize {
        self.0.indices.get(i)
    }
}

/// One 16-block section of a [`ViewChunk`].
#[derive(Clone, Debug)]
pub struct ViewSection {
    pub y: i32,
    pub blocks: Option<ViewBlocks>,
    /// 4 x 4 x 4 cells, indexed `(y * 4 + z) * 4 + x`, since 1.18.
    biomes: Option<Container<Box<str>>>,
}

/// The blocks and biomes of a chunk, read-only. Block states stored by their
/// id alone (26.3 and later) carry their default properties.
#[derive(Clone, Debug)]
pub struct ViewChunk {
    sections: Box<[ViewSection]>,
}

fn container<T, U>(source: &PalettedContainer<T>, map: impl FnMut(&T) -> U) -> Container<U>
where
    T: Clone + PartialEq,
{
    Container {
        palette: source.palette().iter().map(map).collect(),
        indices: Packed::new(source.indices(), source.palette().len()),
    }
}

impl ViewChunk {
    /// The view of a decoded chunk.
    pub fn new(chunk: &Chunk) -> Self {
        let data_version = chunk.data_version();
        let mut sections: Vec<ViewSection> = chunk
            .sections()
            .iter()
            .map(|s| ViewSection {
                y: s.y,
                blocks: s.blocks.as_ref().map(|b| {
                    ViewBlocks(container(b, |state| {
                        cubit_registry::complete(state, data_version).into_owned()
                    }))
                }),
                biomes: s.biomes.as_ref().map(|b| container(b, |name| name.as_str().into())),
            })
            .collect();
        sections.sort_by_key(|s| s.y);
        Self { sections: sections.into_boxed_slice() }
    }

    /// A chunk made in memory, not read from a world: sections as their
    /// height, their states (each with every property) and an index into
    /// them per block, `(y * 16 + z) * 16 + x`. It has no biomes. For
    /// showing blocks that are not in the world yet, such as a paste.
    pub fn from_blocks(sections: Vec<(i32, Vec<BlockState>, Vec<u16>)>) -> Self {
        let mut sections: Vec<ViewSection> = sections
            .into_iter()
            .map(|(y, palette, indices)| ViewSection {
                y,
                blocks: Some(ViewBlocks(Container {
                    indices: Packed::new(&indices, palette.len()),
                    palette: palette.into_boxed_slice(),
                })),
                biomes: None,
            })
            .collect();
        sections.sort_by_key(|s| s.y);
        Self { sections: sections.into_boxed_slice() }
    }

    /// The sections, lowest first.
    pub fn sections(&self) -> &[ViewSection] {
        &self.sections
    }

    fn section(&self, y: i32) -> Option<&ViewSection> {
        let sy = y.div_euclid(16);
        self.sections.binary_search_by_key(&sy, |s| s.y).ok().map(|i| &self.sections[i])
    }

    /// The block at `x`, `z` within the chunk (0 to 15) and world height `y`.
    pub fn block(&self, x: usize, y: i32, z: usize) -> Option<&BlockState> {
        if x >= 16 || z >= 16 {
            return None;
        }
        let blocks = self.section(y)?.blocks.as_ref()?;
        let local_y = y.rem_euclid(16).unsigned_abs() as usize;
        Some(blocks.0.get((local_y * 16 + z) * 16 + x))
    }

    /// The chunk without its blocks below height `floor`, which become air:
    /// a cut-out whose underside shows.
    pub fn clipped(&self, floor: i32) -> Self {
        let lowest = floor.div_euclid(16);
        let cut = floor.rem_euclid(16).unsigned_abs() as usize;
        let sections = self
            .sections
            .iter()
            .filter(|s| s.y >= lowest)
            .map(|s| match &s.blocks {
                Some(blocks) if s.y == lowest && cut > 0 => {
                    let mut palette = blocks.palette().to_vec();
                    let air = palette.iter().position(is_air).unwrap_or_else(|| {
                        palette.push(BlockState::new("minecraft:air"));
                        palette.len() - 1
                    });
                    let air = u16::try_from(air).unwrap_or(0);
                    let indices: Vec<u16> = (0..4096)
                        .map(
                            |i| if i / 256 < cut { air } else { u16::try_from(blocks.index(i)).unwrap_or(0) },
                        )
                        .collect();
                    ViewSection {
                        y: s.y,
                        blocks: Some(ViewBlocks(Container {
                            indices: Packed::new(&indices, palette.len()),
                            palette: palette.into_boxed_slice(),
                        })),
                        biomes: s.biomes.clone(),
                    }
                }
                _ => s.clone(),
            })
            .collect();
        Self { sections }
    }

    /// The height of the highest block at `x`, `z` (0 to 15) that is not air.
    pub fn top(&self, x: usize, z: usize) -> Option<i32> {
        if x >= 16 || z >= 16 {
            return None;
        }
        for section in self.sections.iter().rev() {
            let Some(blocks) = &section.blocks else { continue };
            let air: Vec<bool> = blocks.palette().iter().map(is_air).collect();
            if air.iter().all(|&a| a) {
                continue;
            }
            for ly in (0..16).rev() {
                if !air[blocks.index((ly * 16 + z) * 16 + x)] {
                    return Some(section.y * 16 + i32::try_from(ly).unwrap_or(0));
                }
            }
        }
        None
    }

    /// The biome at `x`, `z` within the chunk (0 to 15) and world height `y`, since 1.18.
    pub fn biome(&self, x: usize, y: i32, z: usize) -> Option<&str> {
        if x >= 16 || z >= 16 {
            return None;
        }
        let biomes = self.section(y)?.biomes.as_ref()?;
        let local_y = y.rem_euclid(16).unsigned_abs() as usize;
        Some(biomes.get((local_y / 4 * 4 + z / 4) * 4 + x / 4))
    }
}

/// Air of any kind: the game's three air blocks.
pub fn is_air(state: &BlockState) -> bool {
    matches!(state.name.as_str(), "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air")
}

#[cfg(test)]
mod tests {
    use cubit_chunk::ID_PALETTE;
    use cubit_chunk::packed::{Packing, bits_for, pack};
    use cubit_nbt::{Compound, List, NamedTag, Tag};

    use super::*;

    fn compound(entries: Vec<(&str, Tag)>) -> Tag {
        let mut c = Compound::new();
        for (k, v) in entries {
            c.insert(k, v);
        }
        Tag::Compound(c)
    }

    fn list(items: Vec<Tag>) -> Tag {
        Tag::List(List::from_items(items).unwrap())
    }

    fn text(s: &str) -> Tag {
        Tag::String(s.into())
    }

    /// A container of `palette` (entries as stored) with an index per position.
    fn container(palette: Vec<Tag>, len: usize, index: impl Fn(usize) -> u16) -> Tag {
        let n = palette.len();
        let mut entries = vec![("palette", list(palette))];
        if n > 1 {
            let indices: Vec<u16> = (0..len).map(index).collect();
            let bits = if len == 4096 { bits_for(n).max(4) } else { bits_for(n) };
            entries.push(("data", Tag::LongArray(pack(&indices, bits, Packing::Aligned).unwrap())));
        }
        compound(entries)
    }

    /// A 26.3 chunk, its sections listed top first: a mixed section of 20
    /// states (8-bit view indices), some stored by their id alone, and a
    /// section of stone alone.
    fn chunk_26_3() -> Chunk {
        let mut palette = vec![
            text("minecraft:air"),
            text("minecraft:oak_log"),
            compound(vec![
                ("id", text("minecraft:oak_stairs")),
                // The game stores a state that is not the default with every property.
                (
                    "properties",
                    compound(vec![
                        ("facing", text("east")),
                        ("half", text("top")),
                        ("shape", text("straight")),
                        ("waterlogged", text("false")),
                    ]),
                ),
            ]),
        ];
        palette.extend((0..17).map(|i| compound(vec![("", text(&format!("minecraft:block_{i}")))])));
        let palette: Vec<Tag> = palette
            .into_iter()
            .map(|t| match t {
                Tag::String(id) => compound(vec![("", Tag::String(id))]),
                other => other,
            })
            .collect();
        let mixed = compound(vec![
            ("Y", Tag::Byte(-3)),
            ("block_states", container(palette, 4096, |i| u16::try_from((i * 7 + i / 256) % 20).unwrap())),
            (
                "biomes",
                container(
                    vec![text("minecraft:plains"), text("minecraft:river"), text("minecraft:forest")],
                    64,
                    |i| u16::try_from(i % 3).unwrap(),
                ),
            ),
        ]);
        let stone = compound(vec![
            ("Y", Tag::Byte(-4)),
            ("block_states", container(vec![text("minecraft:stone")], 4096, |_| 0)),
            ("biomes", container(vec![text("minecraft:plains")], 64, |_| 0)),
        ]);
        let doc = compound(vec![
            ("DataVersion", Tag::Int(5023)),
            ("xPos", Tag::Int(0)),
            ("zPos", Tag::Int(0)),
            ("yPos", Tag::Int(-4)),
            ("Status", text("minecraft:full")),
            ("sections", list(vec![mixed, stone])),
        ]);
        let chunk = Chunk::from_nbt(NamedTag::new(doc)).unwrap();
        assert!(chunk.data_version() >= ID_PALETTE);
        chunk
    }

    #[test]
    fn the_view_holds_every_block_and_biome_of_the_chunk() {
        let chunk = chunk_26_3();
        let view = ViewChunk::new(&chunk);
        assert_eq!(view.sections().iter().map(|s| s.y).collect::<Vec<_>>(), [-4, -3], "lowest first");
        for y in -64..-32 {
            for z in 0..16 {
                for x in 0..16 {
                    let stored = chunk.block(x, y, z).unwrap();
                    let expected = cubit_registry::complete(stored, chunk.data_version());
                    assert_eq!(view.block(x, y, z), Some(expected.as_ref()), "{x} {y} {z}");
                    assert_eq!(view.biome(x, y, z), chunk.biome(x, y, z), "{x} {y} {z}");
                }
            }
        }
        // Ids alone carry their default properties; given ones are kept.
        let palette = view.sections()[1].blocks.as_ref().unwrap().palette();
        assert!(palette.contains(&"minecraft:oak_log[axis=y]".parse().unwrap()));
        let stairs: BlockState =
            "oak_stairs[facing=east,half=top,shape=straight,waterlogged=false]".parse().unwrap();
        assert!(palette.contains(&stairs));
        // Outside the chunk or its sections there is nothing.
        assert_eq!(view.block(16, -64, 0), None);
        assert_eq!(view.block(0, -65, 0), None);
        assert_eq!(view.block(0, -32, 0), None);
    }

    #[test]
    fn clipping_and_tops() {
        let state = |s: &str| s.parse::<BlockState>().unwrap();
        // Section -1: stone at the bottom row; section 0: grass at y 5 in one column, cave air above.
        let mut low = vec![0u16; 4096];
        low[..256].fill(1);
        let mut high = vec![2u16; 4096];
        high[(5 * 16 + 3) * 16 + 2] = 1;
        let chunk = ViewChunk::from_blocks(vec![
            (-1, vec![state("air"), state("stone")], low),
            (0, vec![state("air"), state("grass_block"), state("cave_air")], high),
            (1, vec![state("air")], vec![0; 4096]),
        ]);
        assert_eq!(chunk.top(2, 3), Some(5));
        assert_eq!(chunk.top(0, 0), Some(-16));
        assert_eq!(chunk.top(16, 0), None);
        let cut = chunk.clipped(3);
        assert_eq!(cut.sections().iter().map(|s| s.y).collect::<Vec<_>>(), vec![0, 1]);
        assert_eq!(cut.top(0, 0), None);
        assert_eq!(cut.top(2, 3), Some(5));
        // Within a section the cut is exact: at 6 the grass at 5 goes, at 5 it stays.
        assert_eq!(chunk.clipped(6).top(2, 3), None);
        assert_eq!(chunk.clipped(5).top(2, 3), Some(5));
        assert_eq!(chunk.clipped(-16).sections().len(), 3);
        assert_eq!(chunk.clipped(-16).top(0, 0), Some(-16));
        assert_eq!(chunk.clipped(-15).top(0, 0), None);
    }

    #[test]
    fn packing_round_trips_at_every_width() {
        for palette_len in [1usize, 2, 3, 4, 5, 16, 17, 256, 257, 4096] {
            let indices: Vec<u16> =
                (0..4096).map(|i| u16::try_from((i * 7919 + i / 3) % palette_len).unwrap()).collect();
            let packed = Packed::new(&indices, palette_len);
            assert!(
                indices.iter().enumerate().all(|(i, &v)| packed.get(i) == usize::from(v)),
                "{palette_len}"
            );
        }
        assert_eq!(Packed::new(&[0; 4096], 1).bytes(), 0);
        assert_eq!(Packed::new(&[0; 4096], 16).bytes(), 2048);
    }
}
