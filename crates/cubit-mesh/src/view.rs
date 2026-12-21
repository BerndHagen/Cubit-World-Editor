//! A chunk as the viewer needs it: blocks and biomes only, compactly stored.
//!
//! The chunk model keeps the whole stored document so that it can write a
//! chunk back byte for byte, and holds block indices unpacked; that is about
//! 400 KB for a modern chunk. Drawing and picking need neither, so the
//! viewer's cache holds this read-only form instead: block states completed
//! with their defaults once, indices packed into as few bits as the palette
//! allows, and nothing at all for a section of a single block.

use cubit_chunk::{BiomeStorage, BlockState, Chunk, PalettedContainer};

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
    /// Since 1.18: 4 x 4 x 4 cells, indexed `(y * 4 + z) * 4 + x`, or since
    /// 26.4 one for each block.
    biomes: Option<Container<Box<str>>>,
    /// How many biomes the section keeps, 64 or 4,096.
    biomes_len: usize,
}

/// The blocks and biomes of a chunk, read-only. Block states stored by their
/// id alone (26.3 and later) carry their default properties.
#[derive(Clone, Debug)]
pub struct ViewChunk {
    sections: Box<[ViewSection]>,
    /// Where the world leaves unsaid how blocks join those beside them
    /// ([`cubit_registry::joins`]): the rules to settle them by.
    unsaid: Option<Unsaid>,
    /// Before 1.18: the numeric biomes, how they are laid out, and the
    /// version's biome table that names them.
    legacy: Option<(Box<[i32]>, BiomeStorage, &'static cubit_registry::Biomes)>,
}

/// Bedrock's rules, its blocks read as Java's.
pub(crate) const BEDROCK: cubit_registry::joins::Rules = cubit_registry::joins::Rules {
    version: cubit_bedrock::JAVA_DOCUMENT_VERSION,
    flattened: false,
    bedrock: true,
};

/// A Java world of before 1.13, read in 1.13.2's form.
pub(crate) const FLATTENED: cubit_registry::joins::Rules = cubit_registry::joins::Rules {
    version: cubit_datafix::legacy::FLATTENED,
    flattened: true,
    bedrock: false,
};

/// Which blocks of a chunk need their joins worked out, and by which rules.
#[derive(Clone, Debug)]
struct Unsaid {
    rules: cubit_registry::joins::Rules,
    /// By section, lowest first: for each palette entry, whether it needs them.
    entries: Box<[Box<[bool]>]>,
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
                biomes_len: s.biomes.as_ref().map_or(0, PalettedContainer::len),
            })
            .collect();
        sections.sort_by_key(|s| s.y);
        let legacy = match (chunk.biome_storage(), chunk.legacy_biomes()) {
            (Some(storage @ (BiomeStorage::Columns | BiomeStorage::Cells)), Some(ids)) => {
                Some((ids.into(), storage, cubit_registry::biomes(data_version)))
            }
            _ => None,
        };
        Self { sections: sections.into_boxed_slice(), legacy, unsaid: None }
    }

    /// The same, its blocks that join others needing their shapes worked
    /// out by these rules ([`cubit_registry::joins::settled`]): those `which` takes.
    #[must_use]
    pub fn unsaid(
        mut self,
        rules: cubit_registry::joins::Rules,
        which: impl Fn(&BlockState) -> bool,
    ) -> Self {
        let entries: Box<[Box<[bool]>]> = self
            .sections
            .iter()
            .map(|s| {
                s.blocks.as_ref().map_or_else(Box::default, |b| b.palette().iter().map(&which).collect())
            })
            .collect();
        let any = entries.iter().any(|e| e.iter().any(|u| *u));
        self.unsaid = any.then_some(Unsaid { rules, entries });
        self
    }

    /// Whether some of its blocks need their joins worked out ([`ViewChunk::settled`]).
    pub fn leaves_joins_unsaid(&self) -> bool {
        self.unsaid.is_some()
    }

    /// The chunk with the shapes the game gives its blocks that join, from
    /// the blocks around: `near` gives this chunk's eight neighbours and
    /// itself as they are stored, by their offset from it.
    #[must_use]
    pub fn settled(&self, cx: i32, cz: i32, near: &[Option<std::sync::Arc<ViewChunk>>; 9]) -> Self {
        let Some(unsaid) = &self.unsaid else { return self.clone() };
        let local = |v: i32| usize::try_from(v.rem_euclid(16)).unwrap_or(0);
        let block = |[x, y, z]: [i32; 3]| {
            let (dx, dz) = (x.div_euclid(16) - cx, z.div_euclid(16) - cz);
            if dx.abs() > 1 || dz.abs() > 1 {
                return None;
            }
            let chunk = if (dx, dz) == (0, 0) {
                self
            } else {
                near[usize::try_from((dz + 1) * 3 + dx + 1).ok()?].as_deref()?
            };
            chunk.block(local(x), y, local(z))
        };
        let mut sections = self.sections.clone();
        for (section, entries) in sections.iter_mut().zip(unsaid.entries.iter()) {
            let Some(blocks) = &section.blocks else { continue };
            if !entries.iter().any(|u| *u) {
                continue;
            }
            let mut palette = blocks.palette().to_vec();
            let mut indices: Vec<u16> =
                (0..4096).map(|i| u16::try_from(blocks.index(i)).unwrap_or(0)).collect();
            let mut changed = false;
            for (i, index) in indices.iter_mut().enumerate() {
                if !entries[usize::from(*index)] {
                    continue;
                }
                let n = i32::try_from(i).unwrap_or(0);
                let at = [cx * 16 + (n & 15), section.y * 16 + (n >> 8), cz * 16 + (n >> 4 & 15)];
                let Some(now) = cubit_registry::joins::settled(&block, at, unsaid.rules) else {
                    continue;
                };
                let p = palette.iter().position(|s| *s == now).unwrap_or_else(|| {
                    palette.push(now);
                    palette.len() - 1
                });
                *index = u16::try_from(p).unwrap_or(0);
                changed = true;
            }
            if changed {
                section.blocks = Some(ViewBlocks(Container {
                    indices: Packed::new(&indices, palette.len()),
                    palette: palette.into_boxed_slice(),
                }));
            }
        }
        Self { sections, legacy: self.legacy.clone(), unsaid: None }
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
                biomes_len: 0,
            })
            .collect();
        sections.sort_by_key(|s| s.y);
        Self { sections: sections.into_boxed_slice(), legacy: None, unsaid: None }
    }

    /// A Bedrock chunk read as Java sections ([`cubit_bedrock::java`]),
    /// with its biomes.
    pub fn from_bedrock(mut sections: Vec<cubit_bedrock::JavaSection>) -> Self {
        sections.sort_by_key(|s| s.y);
        let entries: Box<[Box<[bool]>]> =
            sections.iter().map(|s| s.unsaid.clone().into_boxed_slice()).collect();
        let any = entries.iter().any(|e| e.iter().any(|u| *u));
        let unsaid = any.then_some(Unsaid { rules: BEDROCK, entries });
        let mut sections: Vec<ViewSection> = sections
            .into_iter()
            .map(|s| ViewSection {
                y: s.y,
                blocks: Some(ViewBlocks(Container {
                    indices: Packed::new(&s.indices, s.palette.len()),
                    palette: s.palette.into_boxed_slice(),
                })),
                biomes_len: s.biomes.as_ref().map_or(0, |(_, cells)| cells.len()),
                biomes: s.biomes.map(|(names, cells)| Container {
                    indices: Packed::new(&cells, names.len()),
                    palette: names.into_iter().map(String::into_boxed_str).collect(),
                }),
            })
            .collect();
        sections.sort_by_key(|s| s.y);
        Self { sections: sections.into_boxed_slice(), legacy: None, unsaid }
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

    /// The biome at `x`, `z` within the chunk (0 to 15) and world height
    /// `y`; before 1.18 the version's name for its stored number.
    pub fn biome(&self, x: usize, y: i32, z: usize) -> Option<&str> {
        if x >= 16 || z >= 16 {
            return None;
        }
        if let Some((ids, storage, table)) = &self.legacy {
            let i = match storage {
                BiomeStorage::Columns => z * 16 + x,
                _ => usize::try_from(y.div_euclid(4)).ok()? * 16 + (z / 4) * 4 + x / 4,
            };
            return table.name_of(*ids.get(i)?);
        }
        let section = self.section(y)?;
        let biomes = section.biomes.as_ref()?;
        let local_y = y.rem_euclid(16).unsigned_abs() as usize;
        Some(biomes.get(cubit_chunk::section_biome_index(section.biomes_len, x, local_y, z)))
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
    fn tops() {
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
    }

    #[test]
    fn settling_joins_blocks_across_chunks() {
        let state = |s: &str| s.parse::<BlockState>().unwrap();
        let fence =
            state("minecraft:oak_fence[east=false,north=false,south=false,waterlogged=false,west=false]");
        let pane =
            state("minecraft:glass_pane[east=false,north=false,south=false,waterlogged=false,west=false]");
        // One section of air with the given blocks, by x, y, z.
        let chunk = |blocks: &[([usize; 3], &BlockState)]| {
            let mut palette = vec![BlockState::new("minecraft:air")];
            let mut indices = vec![0u16; 4096];
            for ([x, y, z], b) in blocks {
                palette.push((*b).clone());
                indices[(y * 16 + z) * 16 + x] = u16::try_from(palette.len() - 1).unwrap();
            }
            ViewChunk::from_blocks(vec![(0, palette, indices)])
                .unsaid(FLATTENED, |s| cubit_registry::joins::joins(&s.name))
        };
        let stone = BlockState::new("minecraft:stone");
        let here = chunk(&[([15, 1, 0], &fence), ([5, 1, 5], &pane), ([6, 1, 5], &stone)]);
        let east = std::sync::Arc::new(chunk(&[([0, 1, 0], &fence)]));
        assert!(here.leaves_joins_unsaid());
        let mut near: [Option<std::sync::Arc<ViewChunk>>; 9] = Default::default();
        near[5] = Some(east);
        let settled = here.settled(0, 0, &near);
        assert!(!settled.leaves_joins_unsaid());
        let at = |x, z| settled.block(x, 1, z).unwrap().clone();
        assert_eq!(at(15, 0).property("east"), Some("true"), "the fence joins the one in the next chunk");
        assert_eq!(at(15, 0).property("west"), Some("false"));
        assert_eq!(at(5, 5).property("east"), Some("true"), "the pane joins the stone");
        assert_eq!(at(5, 5).property("north"), Some("false"));
        // Without the neighbour the fence stands alone.
        let alone = here.settled(0, 0, &Default::default());
        assert_eq!(alone.block(15, 1, 0).unwrap().property("east"), Some("false"));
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
