use cubit_nbt::{Compound, List, NamedTag, Tag, TagKind};

use crate::packed::{Packing, bits_for, pack, unpack};
use crate::{BlockEntity, BlockState, ChunkError, Entity, PalettedContainer};

/// The first data version with named block states in palettes (17w47a, the 1.13 "flattening").
pub const FLATTENING: i32 = 1451;
/// Blocks in a section: 16 x 16 x 16.
pub const SECTION_BLOCKS: usize = 4096;
/// Biome cells in a section: 4 x 4 x 4, from 1.18 to 26.3.
pub const SECTION_BIOMES: usize = 64;
/// The first release that keeps a biome for each block (26.4).
pub const BLOCK_BIOMES: i32 = 5136;
/// Columns in a chunk, each with one height map value.
const COLUMNS: usize = 256;
/// Height maps before 1.18 always use 9 bits.
const LEGACY_HEIGHTMAP_BITS: u32 = 9;

/// Where a chunk keeps its data.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Layout {
    /// 1.13 to 1.17: everything inside a `Level` compound, sections with
    /// `Palette` and `BlockStates`, biomes as one integer array per chunk.
    Level,
    /// 1.18 and later: data at the root, sections with `block_states` and
    /// `biomes` palettes.
    Flat,
}

impl Layout {
    fn sections_key(self) -> &'static str {
        match self {
            Self::Level => "Sections",
            Self::Flat => "sections",
        }
    }

    fn block_entities_key(self) -> &'static str {
        match self {
            Self::Level => "TileEntities",
            Self::Flat => "block_entities",
        }
    }
}

/// Which parts [`Chunk::to_nbt`] encodes again.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Encode {
    /// Only containers and height maps that were changed. The rest keeps
    /// the stored tags as they are.
    Changed,
    /// Every decoded part, from the model. Used to prove the model is exact.
    All,
}

/// One 16-block-high slice of a chunk.
#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    /// The section's height in sections: block y divided by 16.
    pub y: i32,
    /// Its position in the stored section list.
    list_index: usize,
    /// The section's blocks; absent in sections that only hold light.
    pub blocks: Option<PalettedContainer<BlockState>>,
    /// Biomes in 4 x 4 x 4 cells, since 1.18.
    pub biomes: Option<PalettedContainer<String>>,
    /// The block palette entries as stored, so states read from disk are
    /// written back in their stored form. Key order differs between writers:
    /// the game puts Properties first, some tools put Name first.
    stored_palette: Vec<(BlockState, Tag)>,
    /// True when the stored block palette was a list of strings (26.3 and
    /// later, when every entry is a default state).
    stored_strings: bool,
}

/// One height map: the height of a kind of surface in each of the 256 columns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Heightmap {
    /// Such as `WORLD_SURFACE` or `MOTION_BLOCKING`.
    pub name: String,
    values: Vec<u16>,
    bits: u32,
    modified: bool,
}

impl Heightmap {
    /// One value per column, at index `z * 16 + x`, counted from the
    /// world's lowest block: 0 means the column is empty.
    pub fn values(&self) -> &[u16] {
        &self.values
    }

    /// Bits per stored value.
    pub fn bits(&self) -> u32 {
        self.bits
    }

    /// Changes one column's value.
    pub fn set(&mut self, x: usize, z: usize, value: u16) {
        self.values[z * 16 + x] = value;
        self.modified = true;
    }
}

/// Where a chunk keeps its biomes, which decides how much one biome covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BiomeStorage {
    /// 1.13 and 1.14: a numeric id per block column (`Biomes`, 256 values, `z * 16 + x`).
    Columns,
    /// 1.15 to 1.17: numeric ids in 4 x 4 x 4 cells from height 0 up
    /// (`Biomes`, 1,024 values, 1,536 in taller worlds), 64 cells per 16
    /// blocks of height, `(y / 4) * 16 + (z / 4) * 4 + x / 4`, as the
    /// game's own upgrade to 1.18 reads them.
    Cells,
    /// 1.18 to 26.3: names in 4 x 4 x 4 cells, a palette in each section.
    Sections,
    /// 26.4 on: a name for each block, a palette in each section.
    Blocks,
}

impl BiomeStorage {
    /// Whether biomes are stored by name (since 1.18), not by number.
    pub fn named(self) -> bool {
        matches!(self, Self::Sections | Self::Blocks)
    }

    /// What tells the place `at` is stored under from every other: the
    /// column, the cell or the block.
    pub fn place(self, at: [i32; 3]) -> [i32; 3] {
        match self {
            Self::Columns => [at[0], 0, at[2]],
            Self::Cells | Self::Sections => at.map(|v| v.div_euclid(4)),
            Self::Blocks => at,
        }
    }
}

/// Where a section's biomes keep block `x`, `y`, `z` (each 0 to 15): `len`
/// is 64 for cells of 4 x 4 x 4, 4,096 for one to a block.
pub fn section_biome_index(len: usize, x: usize, y: usize, z: usize) -> usize {
    if len == SECTION_BLOCKS { block_index_in(x, y, z) } else { (y / 4 * 4 + z / 4) * 4 + x / 4 }
}

fn block_index_in(x: usize, y: usize, z: usize) -> usize {
    (y * 16 + z) * 16 + x
}

/// A biome as a chunk stores it: by name since 1.18, by number before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoredBiome<'a> {
    Name(&'a str),
    Id(i32),
}

/// A decoded block chunk: blocks, biomes and height maps, with every other
/// field kept as the stored NBT.
///
/// The chunk keeps the document it was read from. [`Chunk::to_nbt`] writes
/// the decoded parts back into that document in place, so fields this crate
/// does not model, including those of mods, are preserved, and an unchanged
/// chunk writes back byte for byte.
#[derive(Clone, Debug, PartialEq)]
pub struct Chunk {
    doc: NamedTag,
    layout: Layout,
    data_version: i32,
    x: i32,
    z: i32,
    sections: Vec<Section>,
    heightmaps: Vec<Heightmap>,
    relight: bool,
    /// Set when blocks changed in ways the height maps were not updated for;
    /// see [`Chunk::drop_heightmaps`].
    heightmaps_dropped: bool,
    /// Set on a chunk made for reading only; see [`Chunk::for_reading`].
    read_only: bool,
    /// Whether each block has a biome of its own; see [`BiomeStorage::Blocks`].
    block_biomes: bool,
    /// Set where the document does not hold the sections' blocks, so that
    /// writing puts in all of them; see [`Chunk::for_staging`].
    whole: bool,
}

fn int(compound: &Compound, key: &str) -> Result<i32, ChunkError> {
    match compound.get(key) {
        Some(Tag::Int(v)) => Ok(*v),
        Some(_) => Err(ChunkError::malformed(format!("{key} is not an integer"))),
        None => Err(ChunkError::malformed(format!("{key} is missing"))),
    }
}

fn long_array<'a>(compound: &'a Compound, key: &str) -> Result<Option<&'a [i64]>, ChunkError> {
    match compound.get(key) {
        Some(Tag::LongArray(v)) => Ok(Some(v)),
        Some(_) => Err(ChunkError::malformed(format!("{key} is not a long array"))),
        None => Ok(None),
    }
}

fn list<'a>(compound: &'a Compound, key: &str) -> Result<Option<&'a List>, ChunkError> {
    match compound.get(key) {
        Some(Tag::List(v)) => Ok(Some(v)),
        Some(_) => Err(ChunkError::malformed(format!("{key} is not a list"))),
        None => Ok(None),
    }
}

/// Bits per block index: at least 4; since 1.18 none for a single-entry palette.
fn block_bits(palette_len: usize, layout: Layout) -> u32 {
    if layout == Layout::Flat && palette_len == 1 { 0 } else { bits_for(palette_len).max(4) }
}

/// Decodes a palette and its packed indices.
fn decode_container<T: Clone + PartialEq>(
    palette: Vec<T>,
    data: Option<&[i64]>,
    bits: u32,
    len: usize,
    packing: Packing,
) -> Result<PalettedContainer<T>, ChunkError> {
    let indices = match (bits, data) {
        // The game writes none here and ignores any stored (Paper writes biomes so).
        (0, _) => vec![0; len],
        (_, None) => return Err(ChunkError::malformed("the packed data is missing")),
        (bits, Some(data)) => unpack(data, bits, len, packing)?,
    };
    PalettedContainer::from_parts(palette, indices)
}

/// Whether a section keeps a biome for each block, told by the length of its
/// data: the snapshots of 26.4 changed to that between two releases, whose
/// data versions say nothing of it.
fn has_block_biomes(sections: &List, packing: Packing) -> bool {
    compounds(Some(sections)).filter_map(|s| s.get_compound("biomes")).any(|b| {
        let (Some(palette), Some(Tag::LongArray(data))) = (b.get_list("palette"), b.get("data")) else {
            return false;
        };
        let bits = bits_for(palette.len());
        bits > 0 && data.len() == crate::packed::packed_len(SECTION_BLOCKS, bits, packing)
    })
}

fn decode_section(
    tag: &Tag,
    layout: Layout,
    packing: Packing,
    biomes_len: usize,
    list_index: usize,
) -> Result<Section, ChunkError> {
    let s = tag.as_compound().ok_or_else(|| ChunkError::malformed("a section is not a compound"))?;
    let y = match s.get("Y") {
        Some(Tag::Byte(y)) => i32::from(*y),
        Some(Tag::Int(y)) => *y,
        _ => return Err(ChunkError::malformed("a section has no Y")),
    };
    let decode = || -> Result<Section, ChunkError> {
        let mut section = Section {
            y,
            list_index,
            blocks: None,
            biomes: None,
            stored_palette: Vec::new(),
            stored_strings: false,
        };
        match layout {
            Layout::Level => {
                if let Some(palette) = list(s, "Palette")? {
                    let palette = read_block_palette(palette, &mut section.stored_palette)?;
                    let bits = block_bits(palette.len(), layout);
                    section.blocks = Some(decode_container(
                        palette,
                        long_array(s, "BlockStates")?,
                        bits,
                        SECTION_BLOCKS,
                        packing,
                    )?);
                }
            }
            Layout::Flat => {
                if let Some(states) = s.get_compound("block_states") {
                    let palette = list(states, "palette")?
                        .ok_or_else(|| ChunkError::malformed("block_states has no palette"))?;
                    section.stored_strings = palette.kind() == TagKind::String;
                    let palette = read_block_palette(palette, &mut section.stored_palette)?;
                    let bits = block_bits(palette.len(), layout);
                    section.blocks = Some(decode_container(
                        palette,
                        long_array(states, "data")?,
                        bits,
                        SECTION_BLOCKS,
                        packing,
                    )?);
                }
                if let Some(biomes) = s.get_compound("biomes") {
                    let palette = list(biomes, "palette")?
                        .ok_or_else(|| ChunkError::malformed("biomes has no palette"))?;
                    let palette = palette
                        .iter()
                        .map(|t| {
                            t.as_str()
                                .map(str::to_owned)
                                .ok_or_else(|| ChunkError::malformed("a biome is not text"))
                        })
                        .collect::<Result<Vec<_>, _>>()?;
                    let bits = bits_for(palette.len());
                    section.biomes = Some(decode_container(
                        palette,
                        long_array(biomes, "data")?,
                        bits,
                        biomes_len,
                        packing,
                    )?);
                }
            }
        }
        Ok(section)
    };
    decode().map_err(|e| e.at(format_args!("section {y}")))
}

/// The sky light of a section that is all air, for chunks the game does not
/// relight: each column carries down the light at the bottom of the section
/// above, 15 straight down and anything less one level weaker per block, as
/// sky light travels; with no section above, open sky. Light spreading in
/// from the sides is left out.
fn air_sky_light(above: Option<&[i8]>) -> Vec<i8> {
    let nibble = |light: &[i8], i: usize| (light[i / 2].cast_unsigned() >> ((i % 2) * 4)) & 0x0f;
    let mut out = vec![0u8; 2048];
    for column in 0..256 {
        let mut value = above.map_or(15, |light| nibble(light, column));
        for y in (0..16).rev() {
            if value < 15 {
                value = value.saturating_sub(1);
            }
            let i = y * 256 + column;
            out[i / 2] |= value << ((i % 2) * 4);
        }
    }
    out.into_iter().map(u8::cast_signed).collect()
}

/// Bits of a height map stored in `len` longs since 1.18, where they depend on the world's height.
fn flat_heightmap_bits(len: usize) -> Option<u32> {
    (1..=16).find(|&bits| crate::packed::packed_len(COLUMNS, bits, Packing::Aligned) == len)
}

fn decode_heightmaps(
    level: &Compound,
    layout: Layout,
    packing: Packing,
) -> Result<Vec<Heightmap>, ChunkError> {
    let Some(maps) = level.get_compound("Heightmaps") else { return Ok(Vec::new()) };
    let mut out = Vec::with_capacity(maps.len());
    for (name, tag) in maps.iter() {
        let name = name.to_string_lossy().into_owned();
        let Tag::LongArray(longs) = tag else {
            return Err(ChunkError::malformed(format!("height map {name} is not a long array")));
        };
        let bits = match layout {
            Layout::Level => Some(LEGACY_HEIGHTMAP_BITS),
            Layout::Flat => flat_heightmap_bits(longs.len()),
        }
        .ok_or_else(|| ChunkError::malformed(format!("height map {name} has {} longs", longs.len())))?;
        let values =
            unpack(longs, bits, COLUMNS, packing).map_err(|e| e.at(format_args!("height map {name}")))?;
        out.push(Heightmap { name, values, bits, modified: false });
    }
    Ok(out)
}

impl Chunk {
    /// Decodes a block chunk as read from a region file.
    pub fn from_nbt(doc: NamedTag) -> Result<Self, ChunkError> {
        let root =
            doc.tag.as_compound().ok_or_else(|| ChunkError::malformed("the chunk is not a compound"))?;
        let data_version = match root.get("DataVersion") {
            Some(Tag::Int(v)) => *v,
            Some(_) => return Err(ChunkError::malformed("DataVersion is not an integer")),
            None => {
                return Err(ChunkError::unsupported("the chunk has no DataVersion; it was saved before 1.9"));
            }
        };
        if data_version < FLATTENING {
            return Err(ChunkError::unsupported(format!(
                "data version {data_version} uses the numeric block ids from before 1.13"
            )));
        }
        let (layout, level) = match root.get("Level") {
            Some(Tag::Compound(level)) => (Layout::Level, level),
            Some(_) => return Err(ChunkError::malformed("Level is not a compound")),
            None => (Layout::Flat, root),
        };
        let x = int(level, "xPos")?;
        let z = int(level, "zPos")?;
        let packing = Packing::for_data_version(data_version);
        let stored = list(level, layout.sections_key())?;
        let block_biomes = layout == Layout::Flat
            && (data_version >= BLOCK_BIOMES || stored.is_some_and(|s| has_block_biomes(s, packing)));
        let biomes_len = if block_biomes { SECTION_BLOCKS } else { SECTION_BIOMES };
        let sections = match stored {
            Some(sections) => sections
                .iter()
                .enumerate()
                .map(|(i, tag)| decode_section(tag, layout, packing, biomes_len, i))
                .collect::<Result<_, _>>()?,
            None => Vec::new(),
        };
        let heightmaps = decode_heightmaps(level, layout, packing)?;
        Ok(Self {
            doc,
            layout,
            data_version,
            x,
            z,
            sections,
            heightmaps,
            relight: false,
            heightmaps_dropped: false,
            read_only: false,
            block_biomes,
            whole: false,
        })
    }

    /// Marks the chunk as made for reading: a view of one stored in a form
    /// Cubit does not write, such as 1.12's. What the game needs beside the
    /// blocks to load it (its status, the upgrade's unfinished work) is not
    /// there, so a world it were written into would lose the chunk: the game
    /// would generate it anew. [`Chunk::to_nbt`] refuses it.
    #[must_use]
    pub fn for_reading(mut self) -> Self {
        self.read_only = true;
        self
    }

    /// A chunk made for reading to be edited all the same, where its own
    /// document is not what will be written: a stage keeps it so, and
    /// saving puts the changes into the chunk as the world stores it. Every
    /// section is written, as the document holds none of their blocks.
    #[must_use]
    pub fn for_staging(mut self) -> Self {
        self.read_only = false;
        self.whole = true;
        self
    }

    /// Whether the chunk is for reading only and [`Chunk::to_nbt`] refuses it.
    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    /// Writes the chunk back into its document.
    pub fn to_nbt(&self, encode: Encode) -> Result<NamedTag, ChunkError> {
        if self.read_only {
            return Err(ChunkError::unsupported(
                "the chunk was saved before 1.13 and is read as 1.13 would upgrade it; it is never written",
            ));
        }
        let encode = if self.whole { Encode::All } else { encode };
        let mut doc = self.doc.clone();
        let packing = Packing::for_data_version(self.data_version);
        let level = level_mut(&mut doc, self.layout)?;
        if let Some(Tag::List(list)) = level.get_mut(self.layout.sections_key()) {
            for section in &self.sections {
                let mut item = list
                    .get_mut(section.list_index)
                    .ok_or_else(|| ChunkError::malformed(format!("section {} is gone", section.y)))?;
                let compound = item
                    .as_compound_mut()
                    .ok_or_else(|| ChunkError::malformed("a section is not a compound"))?;
                encode_section(compound, section, self.layout, packing, self.data_version, encode)
                    .map_err(|e| e.at(format_args!("section {}", section.y)))?;
            }
        }
        if self.relight && level.contains_key("isLightOn") {
            level.insert("isLightOn", Tag::Byte(0));
        }
        if self.heightmaps_dropped {
            if let Some(Tag::Compound(maps)) = level.get_mut("Heightmaps") {
                *maps = Compound::new();
            }
        } else if let Some(Tag::Compound(maps)) = level.get_mut("Heightmaps") {
            for map in &self.heightmaps {
                if encode == Encode::All || map.modified {
                    maps.insert(map.name.as_str(), Tag::LongArray(pack(&map.values, map.bits, packing)?));
                }
            }
        }
        Ok(doc)
    }

    /// Asks the game to compute the chunk's light again when it loads it,
    /// after blocks changed. Since 1.14 the game relights a chunk whose
    /// `isLightOn` is 0; earlier versions have no such flag.
    pub fn request_relight(&mut self) {
        self.relight = true;
    }

    /// Leaves the height maps out when the chunk is written, after blocks
    /// changed, so the game computes them again when it loads the chunk.
    ///
    /// The game fills in every height map a chunk's status calls for that
    /// the chunk does not store, by its own rules for each kind of surface:
    /// which blocks block motion depends on their collision shapes, which
    /// are not in the game's data. Leaving them out keeps them exact where
    /// Cubit could only approximate them. The `Heightmaps` compound itself
    /// stays, empty. [`Chunk::heightmaps`] is empty from then on.
    pub fn drop_heightmaps(&mut self) {
        self.heightmaps.clear();
        self.heightmaps_dropped = true;
    }

    /// Asks the game to fit the blocks at these positions, in world
    /// coordinates inside this chunk, to their neighbours when it loads the
    /// chunk: fences and walls connect, a chest pairs with or leaves its
    /// neighbour, stairs take their corner shape, as when the game itself
    /// places a block.
    ///
    /// The positions join the chunk's `PostProcessing` list, which the game
    /// works through after loading a chunk, recomputing each listed block
    /// from its neighbours' shapes. A position listed already is not listed
    /// again; one above or below the build height is skipped, as it holds no
    /// block to fit. A position outside the chunk is an error. Returns how
    /// many positions were added.
    pub fn request_shape_updates(
        &mut self,
        positions: impl IntoIterator<Item = [i32; 3]>,
    ) -> Result<usize, ChunkError> {
        // The list has one entry per section from the world's lowest: section
        // 0 before 1.18, the chunk's yPos since.
        let lowest = match self.layout {
            Layout::Level => 0,
            Layout::Flat => match self.level().get("yPos") {
                Some(Tag::Int(v)) => *v,
                _ => self.sections.iter().filter(|s| s.blocks.is_some()).map(|s| s.y).min().unwrap_or(0),
            },
        };
        // Entries run from the lowest section to the highest that holds blocks.
        let highest = self.sections.iter().filter(|s| s.blocks.is_some()).map(|s| s.y).max();
        let sections = match self.layout {
            Layout::Level => 16,
            Layout::Flat => highest.map_or(0, |h| usize::try_from(h - lowest + 1).unwrap_or(0)),
        };
        // The game packs a position within its section as x | y << 4 | z << 8.
        let mut by_index: std::collections::BTreeMap<usize, Vec<i16>> = std::collections::BTreeMap::new();
        for [x, y, z] in positions {
            if (x.div_euclid(16), z.div_euclid(16)) != (self.x, self.z) {
                return Err(ChunkError::malformed(format!(
                    "{x} {y} {z} is outside chunk {}, {}",
                    self.x, self.z
                )));
            }
            let Ok(index) = usize::try_from(y.div_euclid(16) - lowest) else { continue };
            if index >= sections {
                continue;
            }
            let local = |v: i32| v.rem_euclid(16);
            by_index
                .entry(index)
                .or_default()
                .push(i16::try_from(local(x) | local(y) << 4 | local(z) << 8).unwrap_or(0));
        }
        if by_index.is_empty() {
            return Ok(0);
        }
        let level = level_mut(&mut self.doc, self.layout)?;
        if !matches!(level.get("PostProcessing"), Some(Tag::List(_))) {
            let empty = (0..sections).map(|_| Tag::List(List::empty(TagKind::End))).collect();
            level.insert(
                "PostProcessing",
                Tag::List(List::from_items(empty).map_err(|e| ChunkError::malformed(e.to_string()))?),
            );
        }
        let Some(Tag::List(lists)) = level.get_mut("PostProcessing") else {
            return Err(ChunkError::malformed("PostProcessing is not a list"));
        };
        let mut added = 0;
        for (index, packed) in by_index {
            while lists.len() <= index {
                lists
                    .push(Tag::List(List::empty(TagKind::End)))
                    .map_err(|e| ChunkError::malformed(e.to_string()))?;
            }
            let mut item =
                lists.get_mut(index).ok_or_else(|| ChunkError::malformed("PostProcessing is short"))?;
            let Tag::List(entries) = item.get() else {
                return Err(ChunkError::malformed("a PostProcessing entry is not a list"));
            };
            // One bit per packed position, 0 to 4095. A stored value outside
            // that range is kept, but equals no position added here.
            let mut listed = [0u64; 64];
            let mut list = |v: i16| {
                let Some(i) = usize::try_from(v).ok().filter(|&i| i < 4096) else { return true };
                let fresh = listed[i / 64] & (1 << (i % 64)) == 0;
                listed[i / 64] |= 1 << (i % 64);
                fresh
            };
            for t in entries.iter() {
                if let Tag::Short(v) = t {
                    list(*v);
                }
            }
            let mut entries = entries.clone();
            for p in packed {
                if list(p) {
                    entries.push(Tag::Short(p)).map_err(|e| ChunkError::malformed(e.to_string()))?;
                    added += 1;
                }
            }
            item.set(Tag::List(entries)).map_err(|e| ChunkError::malformed(e.to_string()))?;
        }
        Ok(added)
    }

    /// The stored document, as read.
    pub fn nbt(&self) -> &NamedTag {
        &self.doc
    }

    pub fn layout(&self) -> Layout {
        self.layout
    }

    /// The game version that saved the chunk, as a data version.
    pub fn data_version(&self) -> i32 {
        self.data_version
    }

    /// The chunk's position in chunks: block coordinates divided by 16.
    pub fn position(&self) -> (i32, i32) {
        (self.x, self.z)
    }

    fn level(&self) -> &Compound {
        let root = self.doc.tag.as_compound().expect("checked when decoded");
        match self.layout {
            Layout::Level => root.get_compound("Level").expect("checked when decoded"),
            Layout::Flat => root,
        }
    }

    /// Whether the game has finished making the chunk. Around the land players
    /// reached it saves chunks it only began: most hold no block yet. What is
    /// written into one is lost as the game goes on making it, or taken for
    /// its terrain, which then is never made. One that says no status is taken
    /// as finished.
    pub fn is_finished(&self) -> bool {
        self.status().is_none_or(|s| {
            matches!(s.trim_start_matches("minecraft:"), "full" | "fullchunk" | "postprocessed")
        }) || self.awaits_depths()
    }

    /// Whether the chunk is finished land of before 1.18 whose part below
    /// y 0 the game has still to make. That is how 1.18 and later leave
    /// every older chunk they upgrade (Optimize World, `--forceUpgrade`)
    /// until somebody goes there: its status says it is empty, and
    /// `below_zero_retrogen` how far it was made before.
    pub fn awaits_depths(&self) -> bool {
        self.level().get_compound("below_zero_retrogen").and_then(|r| r.get_str("target_status")).is_some_and(
            |s| matches!(s.trim_start_matches("minecraft:"), "spawn" | "heightmaps" | "light" | "full"),
        )
    }

    /// How far generation got, such as `minecraft:full` or, before 1.14,
    /// `postprocessed`: `status` since 26.4, `Status` before.
    pub fn status(&self) -> Option<&str> {
        let level = self.level();
        level.get_str("status").or_else(|| level.get_str("Status"))
    }

    /// How many ticks players have spent near the chunk, all of them
    /// together (`InhabitedTime`): what makes local difficulty rise.
    pub fn inhabited_ticks(&self) -> Option<i64> {
        self.level().get_i64("InhabitedTime")
    }

    /// The world's game time, in ticks, when the chunk was last saved (`LastUpdate`).
    pub fn last_update(&self) -> Option<i64> {
        self.level().get_i64("LastUpdate")
    }

    /// The sections in stored order.
    pub fn sections(&self) -> &[Section] {
        &self.sections
    }

    /// The section at section height `y`.
    pub fn section(&self, y: i32) -> Option<&Section> {
        self.sections.iter().find(|s| s.y == y)
    }

    /// The section at section height `y`, mutably.
    pub fn section_mut(&mut self, y: i32) -> Option<&mut Section> {
        self.sections.iter_mut().find(|s| s.y == y)
    }

    /// The lowest and highest section a chunk of the `Flat` layout (1.18 on)
    /// can hold blocks in; `None` where it has none. The game stores every
    /// section of its height, and `yPos`, the lowest. A chunk without `yPos`
    /// is another program's (World Downloader's), which may leave out empty
    /// ones: it goes to the edge of the game's own dimensions, those of the
    /// overworld where it has a section only that has.
    pub fn section_range(&self) -> Option<(i32, i32)> {
        let with_blocks = || self.sections.iter().filter(|s| s.blocks.is_some()).map(|s| s.y);
        let (low, high) = (with_blocks().min()?, with_blocks().max()?);
        if self.layout != Layout::Flat || self.level().contains_key("yPos") {
            return Some((low, high));
        }
        let (bottom, top) = if low < 0 || high > 15 { (-4, 19) } else { (0, 15) };
        Some((low.min(bottom), high.max(top)))
    }

    /// The blocks of the section that holds block height `y`, for editing.
    ///
    /// Before 1.18 the game leaves out sections that are all air, or keeps
    /// them for their light only; such a section gets blocks here, all air,
    /// and a missing one is inserted into the section list in height order,
    /// as the game orders it. That is done within the vanilla build height,
    /// sections 0 to 15, and between the lowest and highest sections the
    /// chunk already holds blocks in, which covers the taller worlds data
    /// packs could make in 1.17. Since 1.18 every section within the build
    /// height is stored with blocks, so a height without them is outside it
    /// (but for another program's chunks, [`Self::section_range`]).
    pub fn blocks_mut(&mut self, y: i32) -> Result<&mut PalettedContainer<BlockState>, ChunkError> {
        let sy = y.div_euclid(16);
        let outside = ChunkError::OutsideBuildHeight { y };
        let found = self.sections.iter().position(|s| s.y == sy);
        let has_blocks = found.is_some_and(|i| self.sections[i].blocks.is_some());
        if !has_blocks {
            let left_out = !self.level().contains_key("yPos")
                && self.section_range().is_some_and(|(low, high)| (low..=high).contains(&sy));
            if self.layout != Layout::Level && !left_out {
                return Err(outside);
            }
            let block_sections = || self.sections.iter().filter(|s| s.blocks.is_some()).map(|s| s.y);
            let within_chunk = matches!(
                (block_sections().min(), block_sections().max()),
                (Some(low), Some(high)) if (low..=high).contains(&sy)
            );
            if !(0..=15).contains(&sy) && !within_chunk && self.layout == Layout::Level {
                return Err(outside);
            }
        }
        let index = match found {
            Some(i) => i,
            None => self.insert_section(sy)?,
        };
        let section = &mut self.sections[index];
        Ok(section.blocks.get_or_insert_with(|| {
            PalettedContainer::filled(BlockState::new("minecraft:air"), SECTION_BLOCKS)
        }))
    }

    /// Adds an empty section at section height `sy` to the stored list, after
    /// every section below it; returns its index in [`Chunk::sections`],
    /// which keeps the list's order.
    fn insert_section(&mut self, sy: i32) -> Result<usize, ChunkError> {
        let y = i8::try_from(sy).map_err(|_| ChunkError::OutsideBuildHeight { y: sy * 16 })?;
        let key = self.layout.sections_key();
        let level = level_mut(&mut self.doc, self.layout)?;
        if !level.contains_key(key) {
            level.insert(key, Tag::List(List::empty(TagKind::Compound)));
        }
        let relit = level.contains_key("isLightOn");
        let Some(Tag::List(list)) = level.get_mut(key) else {
            return Err(ChunkError::malformed(format!("{key} is not a list")));
        };
        // After every stored section below it, wherever the list has them.
        let position = self.sections.iter().filter(|s| s.y < sy).map(|s| s.list_index + 1).max().unwrap_or(0);
        let mut compound = Compound::new();
        compound.insert("Y", Tag::Byte(y));
        // Chunks without isLightOn (1.13) are never relit, and the game reads
        // both light arrays of every section unconditionally.
        if !relit {
            let above = self.sections.iter().filter(|s| s.y > sy).min_by_key(|s| s.y);
            let sky_above = above.and_then(|s| list.items().get(s.list_index)).and_then(|t| match t {
                Tag::Compound(c) => match c.get("SkyLight") {
                    Some(Tag::ByteArray(light)) if light.len() == 2048 => Some(light.clone()),
                    _ => None,
                },
                _ => None,
            });
            let has_sky = list.iter().any(|t| t.as_compound().is_some_and(|c| c.contains_key("SkyLight")));
            compound.insert("BlockLight", Tag::ByteArray(vec![0; 2048]));
            if has_sky {
                compound.insert("SkyLight", Tag::ByteArray(air_sky_light(sky_above.as_deref())));
            }
        }
        list.insert(position, Tag::Compound(compound)).map_err(|e| ChunkError::malformed(e.to_string()))?;
        for section in &mut self.sections {
            if section.list_index >= position {
                section.list_index += 1;
            }
        }
        // Sections keep the list's order.
        let at = self.sections.iter().filter(|s| s.list_index < position).count();
        self.sections.insert(
            at,
            Section {
                y: sy,
                list_index: position,
                blocks: None,
                biomes: None,
                stored_palette: Vec::new(),
                stored_strings: false,
            },
        );
        Ok(at)
    }

    /// The block at `x`, `z` within the chunk (0 to 15) and world height `y`.
    pub fn block(&self, x: usize, y: i32, z: usize) -> Option<&BlockState> {
        if x >= 16 || z >= 16 {
            return None;
        }
        let blocks = self.section(y.div_euclid(16))?.blocks.as_ref()?;
        Some(blocks.get(block_index(x, y, z)))
    }

    /// The biome at `x`, `z` within the chunk (0 to 15) and world height `y`, since 1.18.
    pub fn biome(&self, x: usize, y: i32, z: usize) -> Option<&str> {
        if x >= 16 || z >= 16 {
            return None;
        }
        let biomes = self.section(y.div_euclid(16))?.biomes.as_ref()?;
        let local_y = y.rem_euclid(16).unsigned_abs() as usize;
        Some(biomes.get(section_biome_index(biomes.len(), x, local_y, z)))
    }

    /// How the chunk keeps its biomes; `None` for a chunk before 1.18
    /// without a biome array, or with one of a length no version writes.
    pub fn biome_storage(&self) -> Option<BiomeStorage> {
        match self.layout {
            Layout::Flat if self.block_biomes => Some(BiomeStorage::Blocks),
            Layout::Flat => Some(BiomeStorage::Sections),
            Layout::Level => match self.legacy_biomes()?.len() {
                256 => Some(BiomeStorage::Columns),
                n if n >= 1024 && n % 64 == 0 => Some(BiomeStorage::Cells),
                _ => None,
            },
        }
    }

    /// The biome stored for block `x`, `z` (0 to 15) at height `y`; `None`
    /// where the chunk keeps none for that place.
    pub fn stored_biome(&self, x: usize, y: i32, z: usize) -> Option<StoredBiome<'_>> {
        match self.biome_storage()? {
            BiomeStorage::Sections | BiomeStorage::Blocks => self.biome(x, y, z).map(StoredBiome::Name),
            storage => {
                let ids = self.legacy_biomes()?;
                legacy_biome_index(storage, ids.len(), x, y, z).map(|i| StoredBiome::Id(ids[i]))
            }
        }
    }

    /// Sets the biome of the biome cell (a column in 1.13 and 1.14, the block
    /// itself since 26.4)
    /// holding block `x`, `z` (0 to 15) at height `y`. A name goes into a
    /// chunk since 1.18, a number into an older one. Returns whether the
    /// stored biome changed; false where the chunk keeps no biome for that
    /// place, or when the biome is of the other kind.
    pub fn set_biome(&mut self, x: usize, y: i32, z: usize, biome: StoredBiome<'_>) -> bool {
        if x >= 16 || z >= 16 {
            return false;
        }
        match (self.biome_storage(), biome) {
            (Some(BiomeStorage::Sections | BiomeStorage::Blocks), StoredBiome::Name(name)) => {
                let Some(biomes) = self.section_mut(y.div_euclid(16)).and_then(|s| s.biomes.as_mut()) else {
                    return false;
                };
                let local_y = y.rem_euclid(16).unsigned_abs() as usize;
                let index = section_biome_index(biomes.len(), x, local_y, z);
                if biomes.get(index) == name {
                    return false;
                }
                biomes.set(index, name.to_owned());
                true
            }
            (Some(storage @ (BiomeStorage::Columns | BiomeStorage::Cells)), StoredBiome::Id(id)) => {
                let layout = self.layout;
                let Ok(level) = level_mut(&mut self.doc, layout) else { return false };
                let Some(Tag::IntArray(ids)) = level.get_mut("Biomes") else { return false };
                match legacy_biome_index(storage, ids.len(), x, y, z) {
                    Some(i) if ids[i] != id => {
                        ids[i] = id;
                        true
                    }
                    _ => false,
                }
            }
            _ => false,
        }
    }

    /// Before 1.18: numeric biome ids for the whole chunk, 256 (one per
    /// column, before 1.15) or 1024 (4 x 4 x 4 cells).
    pub fn legacy_biomes(&self) -> Option<&[i32]> {
        match self.level().get("Biomes") {
            Some(Tag::IntArray(ids)) if self.layout == Layout::Level => Some(ids),
            _ => None,
        }
    }

    /// The height maps in stored order.
    pub fn heightmaps(&self) -> &[Heightmap] {
        &self.heightmaps
    }

    /// One height map by name, such as `WORLD_SURFACE`.
    pub fn heightmap(&self, name: &str) -> Option<&Heightmap> {
        self.heightmaps.iter().find(|h| h.name == name)
    }

    /// One height map by name, mutably.
    pub fn heightmap_mut(&mut self, name: &str) -> Option<&mut Heightmap> {
        self.heightmaps.iter_mut().find(|h| h.name == name)
    }

    /// Chests, signs, spawners and other blocks with data of their own.
    pub fn block_entities(&self) -> impl Iterator<Item = BlockEntity<'_>> {
        compounds(self.level().get_list(self.layout.block_entities_key())).map(BlockEntity::new)
    }

    /// The block entity at a block position in world coordinates.
    pub fn block_entity_at(&self, position: [i32; 3]) -> Option<BlockEntity<'_>> {
        self.block_entities().find(|b| b.position() == Some(position))
    }

    /// Removes the block entity at a block position in world coordinates, as
    /// the game does when a block is replaced by another block. Returns
    /// whether there was one.
    pub fn remove_block_entity(&mut self, position: [i32; 3]) -> Result<bool, ChunkError> {
        let key = self.layout.block_entities_key();
        let level = level_mut(&mut self.doc, self.layout)?;
        let Some(Tag::List(list)) = level.get_mut(key) else { return Ok(false) };
        let before = list.len();
        list.retain(|t| !t.as_compound().is_some_and(|c| BlockEntity::new(c).position() == Some(position)));
        Ok(list.len() != before)
    }

    /// Removes the block entities at these block positions, in one pass;
    /// returns how many there were.
    pub fn remove_block_entities(
        &mut self,
        positions: &std::collections::HashSet<[i32; 3]>,
    ) -> Result<usize, ChunkError> {
        if positions.is_empty() {
            return Ok(0);
        }
        let key = self.layout.block_entities_key();
        let level = level_mut(&mut self.doc, self.layout)?;
        let Some(Tag::List(list)) = level.get_mut(key) else { return Ok(0) };
        let before = list.len();
        list.retain(|t| {
            !t.as_compound()
                .is_some_and(|c| BlockEntity::new(c).position().is_some_and(|p| positions.contains(&p)))
        });
        Ok(before - list.len())
    }

    /// Adds a block entity, replacing the one at its position. It must have
    /// an `id` and integer `x`, `y` and `z` inside this chunk.
    pub fn put_block_entity(&mut self, entity: Compound) -> Result<(), ChunkError> {
        let position = BlockEntity::new(&entity)
            .position()
            .filter(|_| BlockEntity::new(&entity).id().is_some())
            .ok_or_else(|| ChunkError::malformed("a block entity needs an id and x, y and z"))?;
        if (position[0].div_euclid(16), position[2].div_euclid(16)) != (self.x, self.z) {
            return Err(ChunkError::malformed(format!(
                "block entity at {} {} {} is outside chunk {}, {}",
                position[0], position[1], position[2], self.x, self.z
            )));
        }
        self.remove_block_entity(position)?;
        let key = self.layout.block_entities_key();
        let level = level_mut(&mut self.doc, self.layout)?;
        if !matches!(level.get(key), Some(Tag::List(_))) {
            level.insert(key, Tag::List(List::empty(TagKind::Compound)));
        }
        let Some(Tag::List(list)) = level.get_mut(key) else {
            return Err(ChunkError::malformed(format!("{key} is not a list")));
        };
        list.push(Tag::Compound(entity)).map_err(|e| ChunkError::malformed(e.to_string()))
    }

    /// Adds block entities in one pass, as [`Chunk::put_block_entity`] adds
    /// each in turn: one replaces any at its position, a later one at the
    /// same position wins, and they are listed after the others in order.
    pub fn put_block_entities(&mut self, entities: Vec<Compound>) -> Result<(), ChunkError> {
        if entities.is_empty() {
            return Ok(());
        }
        let mut positions = Vec::with_capacity(entities.len());
        for entity in &entities {
            let position = BlockEntity::new(entity)
                .position()
                .filter(|_| BlockEntity::new(entity).id().is_some())
                .ok_or_else(|| ChunkError::malformed("a block entity needs an id and x, y and z"))?;
            if (position[0].div_euclid(16), position[2].div_euclid(16)) != (self.x, self.z) {
                return Err(ChunkError::malformed(format!(
                    "block entity at {} {} {} is outside chunk {}, {}",
                    position[0], position[1], position[2], self.x, self.z
                )));
            }
            positions.push(position);
        }
        let all: std::collections::HashSet<[i32; 3]> = positions.iter().copied().collect();
        self.remove_block_entities(&all)?;
        // Of several at one position, the last stays.
        let mut last = std::collections::HashMap::new();
        for (i, p) in positions.iter().enumerate() {
            last.insert(*p, i);
        }
        let key = self.layout.block_entities_key();
        let level = level_mut(&mut self.doc, self.layout)?;
        if !matches!(level.get(key), Some(Tag::List(_))) {
            level.insert(key, Tag::List(List::empty(TagKind::Compound)));
        }
        let Some(Tag::List(list)) = level.get_mut(key) else {
            return Err(ChunkError::malformed(format!("{key} is not a list")));
        };
        for (i, entity) in entities.into_iter().enumerate() {
            if last.get(&positions[i]) == Some(&i) {
                list.push(Tag::Compound(entity)).map_err(|e| ChunkError::malformed(e.to_string()))?;
            }
        }
        Ok(())
    }

    /// Entities stored in the chunk itself, before 1.17. Later versions keep
    /// them in separate entity chunks; see [`crate::EntityChunk`].
    pub fn entities(&self) -> impl Iterator<Item = Entity<'_>> {
        compounds(self.level().get_list("Entities")).map(Entity::new)
    }

    /// Adds entities to those stored in the chunk itself (before 1.17).
    pub fn push_entities(&mut self, entities: Vec<Compound>) -> Result<(), ChunkError> {
        if entities.is_empty() {
            return Ok(());
        }
        push_compounds(level_mut(&mut self.doc, self.layout)?, "Entities", entities)
    }

    /// Replaces the data of the block entity at its position in place,
    /// keeping its place in the list; returns whether there was one. The
    /// new data must keep the position.
    pub fn replace_block_entity(&mut self, entity: Compound) -> Result<bool, ChunkError> {
        let position = BlockEntity::new(&entity)
            .position()
            .ok_or_else(|| ChunkError::malformed("a block entity needs x, y and z"))?;
        let key = self.layout.block_entities_key();
        let level = level_mut(&mut self.doc, self.layout)?;
        Ok(replace_compound(level, key, |c| BlockEntity::new(c).position() == Some(position), entity))
    }

    /// Replaces the first entity stored in the chunk itself (before 1.17)
    /// for which `which` is true, in place; returns whether there was one.
    pub fn replace_entity(
        &mut self,
        which: impl FnMut(&Entity<'_>) -> bool,
        entity: Compound,
    ) -> Result<bool, ChunkError> {
        let mut which = which;
        Ok(replace_compound(
            level_mut(&mut self.doc, self.layout)?,
            "Entities",
            |c| which(&Entity::new(c)),
            entity,
        ))
    }

    /// Removes the entities stored in the chunk itself (before 1.17) for
    /// which `remove` is true; returns how many.
    pub fn remove_entities(&mut self, remove: impl FnMut(&Entity<'_>) -> bool) -> Result<usize, ChunkError> {
        Ok(remove_compounds(level_mut(&mut self.doc, self.layout)?, "Entities", remove))
    }
}

/// Appends compounds to the list `key` of `parent`, creating it.
pub(crate) fn push_compounds(
    parent: &mut Compound,
    key: &str,
    items: Vec<Compound>,
) -> Result<(), ChunkError> {
    if !matches!(parent.get(key), Some(Tag::List(_))) {
        parent.insert(key, Tag::List(List::empty(TagKind::Compound)));
    }
    let Some(Tag::List(list)) = parent.get_mut(key) else {
        return Err(ChunkError::malformed(format!("{key} is not a list")));
    };
    for item in items {
        list.push(Tag::Compound(item)).map_err(|e| ChunkError::malformed(e.to_string()))?;
    }
    Ok(())
}

/// Removes the compounds of the list `key` of `parent` that `remove` picks, as entities.
pub(crate) fn remove_compounds(
    parent: &mut Compound,
    key: &str,
    mut remove: impl FnMut(&Entity<'_>) -> bool,
) -> usize {
    let Some(Tag::List(list)) = parent.get_mut(key) else { return 0 };
    let before = list.len();
    list.retain(|t| !t.as_compound().is_some_and(|c| remove(&Entity::new(c))));
    before - list.len()
}

/// Replaces the first compound of the list `key` for which `which` is
/// true, keeping its place; returns whether there was one.
pub(crate) fn replace_compound(
    parent: &mut Compound,
    key: &str,
    mut which: impl FnMut(&Compound) -> bool,
    new: Compound,
) -> bool {
    let Some(Tag::List(list)) = parent.get_mut(key) else { return false };
    let Some(i) = list.iter().position(|t| t.as_compound().is_some_and(&mut which)) else { return false };
    match list.get_mut(i) {
        Some(mut item) => item.set(Tag::Compound(new)).is_ok(),
        None => false,
    }
}

/// Index of a block in a section: y, then z, then x.
fn block_index(x: usize, y: i32, z: usize) -> usize {
    (y.rem_euclid(16).unsigned_abs() as usize * 16 + z) * 16 + x
}

pub(crate) fn compounds(list: Option<&List>) -> impl Iterator<Item = &Compound> {
    list.into_iter().flat_map(List::iter).filter_map(Tag::as_compound)
}

/// Where a numeric biome array of `len` values keeps block `x`, `y`, `z`;
/// see [`BiomeStorage`].
fn legacy_biome_index(storage: BiomeStorage, len: usize, x: usize, y: i32, z: usize) -> Option<usize> {
    match storage {
        BiomeStorage::Columns => Some(z * 16 + x),
        BiomeStorage::Cells => {
            let qy = usize::try_from(y.div_euclid(4)).ok()?;
            let i = qy * 16 + (z / 4) * 4 + x / 4;
            (i < len).then_some(i)
        }
        BiomeStorage::Sections | BiomeStorage::Blocks => None,
    }
}

fn level_mut(doc: &mut NamedTag, layout: Layout) -> Result<&mut Compound, ChunkError> {
    let root =
        doc.tag.as_compound_mut().ok_or_else(|| ChunkError::malformed("the chunk is not a compound"))?;
    match layout {
        Layout::Level => root
            .get_mut("Level")
            .and_then(Tag::as_compound_mut)
            .ok_or_else(|| ChunkError::malformed("Level is gone")),
        Layout::Flat => Ok(root),
    }
}

/// Decodes a block palette, remembering each entry's stored tag.
fn read_block_palette(
    list: &List,
    stored: &mut Vec<(BlockState, Tag)>,
) -> Result<Vec<BlockState>, ChunkError> {
    let mut palette = Vec::with_capacity(list.len());
    for tag in list {
        let state = BlockState::from_nbt(tag)?;
        stored.push((state.clone(), tag.clone()));
        palette.push(state);
    }
    Ok(palette)
}

/// The palette list: states read from disk in their stored form, new ones in
/// the game's form for `data_version`.
///
/// Since 26.3 a palette whose entries are all block ids (default states) is
/// a list of strings; one that also holds compounds wraps each id as
/// `{"": id}`, as the game writes lists of mixed types. An unchanged palette
/// keeps the list type it was stored with.
fn block_palette(
    container: &PalettedContainer<BlockState>,
    section: &Section,
    data_version: i32,
) -> Result<Tag, ChunkError> {
    let entry = |state: &BlockState| {
        section
            .stored_palette
            .iter()
            .find(|(s, _)| s == state)
            .map_or_else(|| state.to_nbt(data_version), |(_, tag)| tag.clone())
    };
    let entries: Vec<Tag> = container.palette().iter().map(entry).collect();
    let id = |tag: &Tag| match tag {
        Tag::String(id) => Some(id.clone()),
        Tag::Compound(c) if c.len() == 1 => c.get("").and_then(Tag::as_str).map(Into::into),
        _ => None,
    };
    let items =
        if entries.iter().all(|t| id(t).is_some()) && (section.stored_strings || container.is_modified()) {
            entries.iter().filter_map(id).map(Tag::String).collect()
        } else {
            entries
                .into_iter()
                .map(|t| match t {
                    Tag::String(id) => {
                        let mut wrapped = Compound::new();
                        wrapped.insert("", Tag::String(id));
                        Tag::Compound(wrapped)
                    }
                    other => other,
                })
                .collect()
        };
    List::from_items(items).map(Tag::List).map_err(|e| ChunkError::malformed(e.to_string()))
}

fn encode_section(
    compound: &mut Compound,
    section: &Section,
    layout: Layout,
    packing: Packing,
    data_version: i32,
    encode: Encode,
) -> Result<(), ChunkError> {
    let wanted = |modified: bool| encode == Encode::All || modified;
    if let Some(blocks) = section.blocks.as_ref().filter(|b| wanted(b.is_modified())) {
        let bits = block_bits(blocks.palette().len(), layout);
        match layout {
            Layout::Level => {
                compound.insert("Palette", block_palette(blocks, section, data_version)?);
                compound.insert("BlockStates", Tag::LongArray(pack(blocks.indices(), bits, packing)?));
            }
            Layout::Flat => {
                let mut states = compound.get_compound("block_states").cloned().unwrap_or_default();
                write_container(
                    &mut states,
                    block_palette(blocks, section, data_version)?,
                    blocks,
                    bits,
                    packing,
                )?;
                compound.insert("block_states", Tag::Compound(states));
            }
        }
    }
    if let Some(biomes) = section.biomes.as_ref().filter(|b| wanted(b.is_modified())) {
        let palette =
            List::from_items(biomes.palette().iter().map(|b| Tag::String(b.as_str().into())).collect())
                .map_err(|e| ChunkError::malformed(e.to_string()))?;
        let mut stored = compound.get_compound("biomes").cloned().unwrap_or_default();
        write_container(&mut stored, Tag::List(palette), biomes, bits_for(biomes.palette().len()), packing)?;
        compound.insert("biomes", Tag::Compound(stored));
    }
    Ok(())
}

/// Writes a 1.18 container compound: `palette`, and `data` unless one entry
/// needs no bits. Over its stored form: one unchanged keeps what was stored
/// with a single entry, as nothing reads it.
fn write_container<T: Clone + PartialEq>(
    compound: &mut Compound,
    palette: Tag,
    container: &PalettedContainer<T>,
    bits: u32,
    packing: Packing,
) -> Result<(), ChunkError> {
    compound.insert("palette", palette);
    if bits == 0 {
        if container.is_modified() {
            compound.remove("data");
        }
    } else {
        compound.insert("data", Tag::LongArray(pack(container.indices(), bits, packing)?));
    }
    Ok(())
}
