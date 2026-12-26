//! Structure files: copies of blocks saved apart from a world, as other
//! tools and the game write them. Reading gives a [`Clipboard`] to paste;
//! writing saves one.
//!
//! - **Sponge schematic** (`.schem`), versions 1 to 3, as WorldEdit and
//!   FastAsyncWorldEdit write them. Written as version 3 from 1.20.5 on
//!   (WorldEdit 7.3 and later), as version 2 before, which older WorldEdit
//!   releases read. Spec: <https://github.com/SpongePowered/Schematic-Specification>.
//! - **Game structure** (`.nbt`), as structure blocks and `/place template`
//!   use them. Positions without a block are structure voids.
//! - **Litematica** (`.litematic`), every region of the file joined into
//!   one box. Written as version 7 from 1.20.5 on, as version 5 before,
//!   the newest each Litematica of those game versions reads.
//!
//! - **Bedrock structure** (`.mcstructure`), as structure blocks and
//!   `/structure` save them ([`cubit_bedrock::structure`]): read with its
//!   blocks as Java 26.4.1 states and its block entities and entities carried
//!   as Bedrock keeps them, as a copy from a Bedrock world holds them.
//!   Written from any copy: Java block entities and entities converted to
//!   Bedrock's ([`Clipboard::for_world`]).
//!
//! - **MCEdit schematic** (`.schematic`), as MCEdit and WorldEdit wrote it
//!   before 1.13, with numeric block ids: read only, flattened into 1.13.2's
//!   form as the game flattens a chunk from before 1.13 ([`cubit_datafix::legacy`]).
//!
//! A copy holding Bedrock data saved in one of the Java formats has it
//! converted to Java 26.4.1's first.
//!
//! Positions of entities and block entities are relative to the box's lowest
//! corner in every format; a clipboard read from a file has its origin at
//! 0, 0, 0, so a paste places them as it places a copy from a world.

use std::collections::HashMap;
use std::io::{Read, Write};

use cubit_chunk::BlockState;
use cubit_chunk::packed::{Packing, bits_for, pack, unpack};
use cubit_nbt::{Compound, Flavor, List, NamedTag, NbtString, Tag};
use cubit_registry::PlacedBlockEntity;
use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;

use crate::clipboard::{Clipboard, CopiedBiomes, MAX_BLOCKS, NOTHING, state_for_version};
use crate::{Error, Result};

/// A structure file format Cubit writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Sponge,
    Structure,
    Litematica,
    Bedrock,
}

impl Format {
    /// The format a file name's extension stands for.
    pub fn for_name(name: &str) -> Option<Self> {
        let lower = name.to_ascii_lowercase();
        if lower.ends_with(".schem") {
            Some(Self::Sponge)
        } else if lower.ends_with(".nbt") {
            Some(Self::Structure)
        } else if lower.ends_with(".litematic") {
            Some(Self::Litematica)
        } else if lower.ends_with(".mcstructure") {
            Some(Self::Bedrock)
        } else {
            None
        }
    }
}

/// The first data version with item components (1.20.5), from which
/// Sponge version 3 and Litematica version 7 are written.
const COMPONENTS: i32 = 3837;

fn bad(reason: impl Into<String>) -> Error {
    Error::Structure { reason: reason.into() }
}

fn compound<'a>(c: &'a Compound, key: &str) -> Result<&'a Compound> {
    c.get_compound(key).ok_or_else(|| bad(format!("it has no {key}")))
}

fn int(c: &Compound, key: &str) -> Result<i64> {
    c.get_i64(key).ok_or_else(|| bad(format!("it has no {key}")))
}

fn ints3(tag: Option<&Tag>) -> Option<[i32; 3]> {
    match tag? {
        Tag::IntArray(v) if v.len() == 3 => Some([v[0], v[1], v[2]]),
        Tag::List(l) if l.len() == 3 => {
            let v: Vec<i32> =
                l.iter().filter_map(|t| t.as_i64().and_then(|n| i32::try_from(n).ok())).collect();
            (v.len() == 3).then(|| [v[0], v[1], v[2]])
        }
        _ => None,
    }
}

fn doubles3(tag: Option<&Tag>) -> Option<[f64; 3]> {
    match tag? {
        Tag::List(l) if l.len() == 3 => {
            let v: Vec<f64> =
                l.iter().filter_map(|t| if let Tag::Double(d) = t { Some(*d) } else { None }).collect();
            (v.len() == 3).then(|| [v[0], v[1], v[2]])
        }
        _ => None,
    }
}

fn list(items: Vec<Tag>) -> Tag {
    Tag::List(List::from_items(items).unwrap_or_else(|_| List::empty(cubit_nbt::TagKind::Compound)))
}

fn int_list(v: [i32; 3]) -> Tag {
    list(v.iter().map(|&n| Tag::Int(n)).collect())
}

fn double_list(v: [f64; 3]) -> Tag {
    list(v.iter().map(|&n| Tag::Double(n)).collect())
}

fn size_of(dims: [i64; 3]) -> Result<[u32; 3]> {
    let size = dims.map(|d| u32::try_from(d).unwrap_or(0));
    if size.contains(&0) {
        return Err(bad("its size is empty"));
    }
    if size.iter().map(|&s| u64::from(s)).product::<u64>() > MAX_BLOCKS {
        return Err(bad("it holds more blocks than Cubit copies at once (about 134 million)"));
    }
    Ok(size)
}

fn volume(size: [u32; 3]) -> usize {
    size.iter().map(|&s| s as usize).product()
}

/// A state written as `minecraft:oak_log[axis=y]`, read back.
fn parse_state(text: &str) -> Result<BlockState> {
    text.parse().map_err(|_| bad(format!("{text:?} is not a block state")))
}

/// A palette entry in any form the game has written: `{Name, Properties}`,
/// as game structures before 26.3 and Litematica store them, and since 26.3
/// `{id, properties}` or the id alone. Properties left out are completed
/// later ([`finish`]).
fn state_from_tag(tag: &Tag) -> Result<BlockState> {
    BlockState::from_nbt(tag).map_err(|e| bad(format!("a palette entry cannot be read: {e}")))
}

/// A state as `{Name, Properties}`, or since 26.3 (`id_form`) as
/// `{id, properties}`, as the game writes structure palettes.
fn state_to_compound(s: &BlockState, id_form: bool) -> Tag {
    let (name_key, properties_key) = if id_form { ("id", "properties") } else { ("Name", "Properties") };
    let mut c = Compound::new();
    c.insert(name_key, Tag::String(s.name.as_str().into()));
    if !s.properties.is_empty() {
        let mut p = Compound::new();
        for (k, v) in &s.properties {
            p.insert(k.as_str(), Tag::String(v.as_str().into()));
        }
        c.insert(properties_key, Tag::Compound(p));
    }
    Tag::Compound(c)
}

/// The entity with its positions moved by whole blocks: `Pos`, and the
/// block a hanging entity hangs on (`TileX`/`TileY`/`TileZ`, `block_pos`
/// since 1.21.5).
fn moved_entity(e: &Compound, by: [i32; 3]) -> Compound {
    let mut e = e.clone();
    if let Some(p) = doubles3(e.get("Pos")) {
        e.insert("Pos", double_list([0, 1, 2].map(|i| p[i] + f64::from(by[i]))));
    }
    for (key, axis) in [("TileX", 0), ("TileY", 1), ("TileZ", 2)] {
        if let Some(v) = e.get_i64(key).and_then(|v| i32::try_from(v).ok()) {
            e.insert(key, Tag::Int(v.saturating_add(by[axis])));
        }
    }
    if let Some(p) = ints3(e.get("block_pos")) {
        e.insert("block_pos", Tag::IntArray([0, 1, 2].map(|i| p[i].saturating_add(by[i])).to_vec()));
    }
    e
}

/// The block a position lies in.
#[allow(clippy::cast_possible_truncation)] // Clamped to i32 first; block positions fit.
fn block_of(v: f64) -> i32 {
    v.floor().clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32
}

/// Index of a local position in a box of `size`, y then z then x; none outside it.
fn local_index(p: [i32; 3], size: [u32; 3]) -> Option<usize> {
    let [x, y, z] = [0, 1, 2].map(|i| u32::try_from(p[i]).ok().filter(|&v| v < size[i]).map(|v| v as usize));
    let [sx, _, sz] = size.map(|v| v as usize);
    Some((y? * sz + z?) * sx + x?)
}

/// The clipboard read from a file: each state completed with the default of
/// every property the file left out, as the file's game version has them
/// (blocks that version lacks, such as a mod's, stay as written), equal
/// states merged, origin at 0, 0, 0.
///
/// Block entity data takes its `id` from its block where the file leaves it
/// out, as the game's own structures do (1.20.6 trial spawners): placing a
/// template, the game makes the block's own block entity and loads the data
/// into it. Data under a block that has no block entity is dropped, as the
/// game drops it.
fn finish(
    size: [u32; 3],
    palette: Vec<BlockState>,
    indices: Vec<u16>,
    block_entities: Vec<([i32; 3], Compound)>,
    entities: Vec<Compound>,
    data_version: i32,
) -> Clipboard {
    let block_at = |p: [i32; 3]| {
        let i = *indices.get(local_index(p, size)?)?;
        palette.get(usize::from(i)).filter(|_| i != NOTHING)
    };
    let block_entities = block_entities
        .into_iter()
        .filter_map(|(p, mut data)| {
            if data.get_str("id").is_some_and(|id| !id.is_empty()) {
                return Some((p, data));
            }
            match cubit_registry::placed_block_entity(data_version, &block_at(p)?.name) {
                PlacedBlockEntity::Of(kind) => {
                    data.insert("id", Tag::String(kind.into()));
                    Some((p, data))
                }
                PlacedBlockEntity::None => None,
                PlacedBlockEntity::Unknown => Some((p, data)),
            }
        })
        .collect();
    let mut merged: Vec<BlockState> = Vec::with_capacity(palette.len());
    let remap: Vec<u16> = palette
        .into_iter()
        .map(|s| {
            let s = state_for_version(&s, data_version).unwrap_or(s);
            let at = merged.iter().position(|m| *m == s).unwrap_or_else(|| {
                merged.push(s);
                merged.len() - 1
            });
            u16::try_from(at).unwrap_or(NOTHING)
        })
        .collect();
    let indices =
        indices.into_iter().map(|i| if i == NOTHING { NOTHING } else { remap[usize::from(i)] }).collect();
    Clipboard::new(size, merged, indices, block_entities, entities, [0, 0, 0], data_version)
}

/// Reads a structure file in any of the formats above, gzipped or not.
pub fn read(bytes: &[u8]) -> Result<Clipboard> {
    if cubit_bedrock::structure::is_structure(bytes) {
        return read_bedrock(bytes);
    }
    let mut raw = Vec::new();
    let data = if bytes.starts_with(&[0x1F, 0x8B]) {
        GzDecoder::new(bytes).read_to_end(&mut raw).map_err(|e| bad(format!("it does not unpack: {e}")))?;
        &raw[..]
    } else {
        bytes
    };
    let doc =
        cubit_nbt::from_slice_prefix(data, Flavor::Java).map_err(|e| bad(format!("it is not NBT: {e}")))?.0;
    let root = doc.tag.as_compound().ok_or_else(|| bad("its root is not a compound"))?;
    if let Some(inner) = root.get_compound("Schematic") {
        return read_sponge(inner);
    }
    if root.contains_key("Regions") && root.contains_key("MinecraftDataVersion") {
        return read_litematica(root);
    }
    if root.contains_key("size") && root.contains_key("blocks") {
        return read_structure(root);
    }
    if root.contains_key("Materials") && root.contains_key("Blocks") {
        return read_schematic(root);
    }
    if root.contains_key("Palette") && root.contains_key("BlockData") {
        return read_sponge(root);
    }
    Err(bad("it is not a Sponge schematic, a game structure, a Litematica file or a Bedrock structure"))
}

// --- Sponge schematic -------------------------------------------------------

fn varints(bytes: &[i8], count: usize) -> Result<Vec<u32>> {
    let mut out = Vec::with_capacity(count);
    let mut value = 0u32;
    let mut shift = 0;
    for &b in bytes {
        let b = b.cast_unsigned();
        value |= u32::from(b & 0x7F) << shift;
        if b & 0x80 == 0 {
            out.push(value);
            value = 0;
            shift = 0;
        } else {
            shift += 7;
            if shift > 28 {
                return Err(bad("its block data holds a number too large"));
            }
        }
    }
    if out.len() != count {
        return Err(bad(format!("its block data has {} blocks, not {count}", out.len())));
    }
    Ok(out)
}

fn write_varints(values: &[u16]) -> Vec<i8> {
    let mut out = Vec::with_capacity(values.len());
    for &v in values {
        let mut v = u32::from(v);
        loop {
            let byte = (v & 0x7F) as u8;
            v >>= 7;
            if v == 0 {
                out.push(byte.cast_signed());
                break;
            }
            out.push((byte | 0x80).cast_signed());
        }
    }
    out
}

fn read_sponge(s: &Compound) -> Result<Clipboard> {
    let version = s.get_i64("Version").unwrap_or(1);
    // Version 1 has no data version; it was written by 1.13.2 tools.
    let data_version = i32::try_from(s.get_i64("DataVersion").unwrap_or(1631)).unwrap_or(1631);
    let dim = |k: &str| int(s, k).map(|v| v & 0xFFFF);
    let size = size_of([dim("Width")?, dim("Height")?, dim("Length")?])?;
    let blocks = if version >= 3 { compound(s, "Blocks")? } else { s };
    let palette_tag = compound(blocks, "Palette")?;
    let mut by_index: HashMap<u32, BlockState> = HashMap::new();
    for (name, value) in palette_tag.iter() {
        let index = value
            .as_i64()
            .and_then(|v| u32::try_from(v).ok())
            .ok_or_else(|| bad("a palette index is not a number"))?;
        by_index.insert(index, parse_state(name.as_str().unwrap_or_default())?);
    }
    let data_key = if version >= 3 { "Data" } else { "BlockData" };
    let Some(Tag::ByteArray(data)) = blocks.get(data_key) else {
        return Err(bad(format!("it has no {data_key}")));
    };
    if data.is_empty() && by_index.is_empty() {
        return Err(bad("it holds no blocks"));
    }
    let raw = varints(data, volume(size))?;
    let mut palette: Vec<BlockState> = Vec::new();
    let mut local: HashMap<u32, u16> = HashMap::new();
    let mut indices = Vec::with_capacity(raw.len());
    for v in raw {
        let i = match local.get(&v) {
            Some(&i) => i,
            None => {
                // Some tools write files whose block data names palette entries
                // they left out. Those positions hold no block: a paste leaves
                // the world as it is there, and the file's info counts them as
                // left alone.
                let Some(state) = by_index.get(&v) else {
                    local.insert(v, NOTHING);
                    indices.push(NOTHING);
                    continue;
                };
                palette.push(state.clone());
                let i = u16::try_from(palette.len() - 1)
                    .map_err(|_| bad("it has more than 65 535 kinds of block"))?;
                local.insert(v, i);
                i
            }
        };
        indices.push(i);
    }
    let mut block_entities = Vec::new();
    // Version 1 called them tile entities.
    let be_key = if version == 1 { "TileEntities" } else { "BlockEntities" };
    for be in blocks.get_list(be_key).map(List::items).unwrap_or_default() {
        let Some(c) = be.as_compound() else { continue };
        let Some(pos) = ints3(c.get("Pos")) else { continue };
        let mut data =
            if version >= 3 { c.get_compound("Data").cloned().unwrap_or_default() } else { c.clone() };
        if version < 3 {
            data.remove("Pos");
            data.remove("Id");
            data.remove("ContentVersion");
        }
        if let Some(id) = c.get_str("Id") {
            data.insert("id", Tag::String(id.into()));
        }
        block_entities.push((pos, data));
    }
    // WorldEdit writes version 2 with the box's lowest corner in the world as
    // Offset and entity positions in world coordinates, where the
    // specification has them relative to the box; its WEOffset metadata
    // names such a file.
    let world_positions =
        version == 2 && s.get_compound("Metadata").is_some_and(|m| m.contains_key("WEOffsetX"));
    let shift =
        if world_positions { ints3(s.get("Offset")).unwrap_or([0; 3]).map(f64::from) } else { [0.0; 3] };
    let mut entities = Vec::new();
    for e in s.get_list("Entities").map(List::items).unwrap_or_default() {
        let Some(c) = e.as_compound() else { continue };
        let mut data =
            if version >= 3 { c.get_compound("Data").cloned().unwrap_or_default() } else { c.clone() };
        if let Some(id) = c.get_str("Id") {
            data.insert("id", Tag::String(id.into()));
        }
        data.remove("Id");
        if let Some(p) = doubles3(c.get("Pos")) {
            data.insert("Pos", double_list([0, 1, 2].map(|i| p[i] - shift[i])));
        }
        entities.push(data);
    }
    Ok(finish(size, palette, indices, block_entities, entities, data_version)
        .with_biomes(read_sponge_biomes(s, version, size)?))
}

/// The biomes of a Sponge schematic: one per column in version 2, one per
/// block in version 3; `None` where it holds none.
fn read_sponge_biomes(s: &Compound, version: i64, size: [u32; 3]) -> Result<Option<CopiedBiomes>> {
    let (palette, data) = match version {
        2 => (s.get_compound("BiomePalette"), s.get("BiomeData")),
        3.. => {
            let biomes = s.get_compound("Biomes");
            (biomes.and_then(|b| b.get_compound("Palette")), biomes.and_then(|b| b.get("Data")))
        }
        _ => (None, None),
    };
    let (Some(palette), Some(Tag::ByteArray(data))) = (palette, data) else { return Ok(None) };
    if palette.is_empty() || data.is_empty() {
        return Ok(None);
    }
    let mut names: Vec<String> = Vec::new();
    let mut local: HashMap<u32, u16> = HashMap::new();
    for (name, value) in palette.iter() {
        let index = value
            .as_i64()
            .and_then(|v| u32::try_from(v).ok())
            .ok_or_else(|| bad("a biome palette index is not a number"))?;
        names.push(crate::stage::biome_name(name.as_str().unwrap_or_default()));
        local.insert(index, u16::try_from(names.len() - 1).unwrap_or(NOTHING));
    }
    let layer = size[0] as usize * size[2] as usize;
    let count = if version == 2 { layer } else { volume(size) };
    let mut indices: Vec<u16> =
        varints(data, count)?.into_iter().map(|v| local.get(&v).copied().unwrap_or(NOTHING)).collect();
    if version == 2 {
        indices = indices.repeat(size[1] as usize);
    }
    Ok(CopiedBiomes::new(names, indices))
}

/// A copy's biomes as a Sponge schematic has them, the palette and its data:
/// one per block, or one per column, each the lowest position's that has one.
/// The format has no gaps, so a position without takes the first biome's.
fn write_sponge_biomes(clip: &Clipboard, by_column: bool) -> (Compound, Tag) {
    let mut palette = Compound::new();
    for (i, name) in clip.biome_names().iter().enumerate() {
        palette.insert(name.as_str(), Tag::Int(i32::try_from(i).unwrap_or(0)));
    }
    let total = volume(clip.size());
    let indices: Vec<u16> = if by_column {
        let layer = clip.size()[0] as usize * clip.size()[2] as usize;
        (0..layer)
            .map(|c| (c..total).step_by(layer.max(1)).find_map(|i| clip.raw_biome(i)).unwrap_or(0))
            .collect()
    } else {
        (0..total).map(|i| clip.raw_biome(i).unwrap_or(0)).collect()
    };
    (palette, Tag::ByteArray(write_varints(&indices)))
}

fn write_sponge(clip: &Clipboard) -> Result<NamedTag> {
    let size = clip.size();
    let dims = size.map(|v| i16::from_ne_bytes(u16::try_from(v).unwrap_or(u16::MAX).to_ne_bytes()));
    if size.iter().any(|&v| v > u32::from(u16::MAX)) {
        return Err(bad("a Sponge schematic is at most 65 535 blocks on a side"));
    }
    let v3 = clip.data_version() >= COMPONENTS;
    // Positions the copy has no block for are written as air: the format has no gaps.
    let (palette, indices) = dense_palette(clip);
    let mut pal = Compound::new();
    for (i, s) in palette.iter().enumerate() {
        pal.insert(s.to_string(), Tag::Int(i32::try_from(i).unwrap_or(0)));
    }
    let data = Tag::ByteArray(write_varints(&indices));
    let origin = clip.origin();
    let block_entities: Vec<Tag> = clip
        .block_entity_list()
        .iter()
        .map(|(pos, c)| {
            let mut c = c.clone();
            let id = c.remove("id").and_then(|t| t.as_str().map(str::to_owned)).unwrap_or_default();
            for k in ["x", "y", "z"] {
                c.remove(k);
            }
            let mut out = Compound::new();
            out.insert("Pos", Tag::IntArray(pos.to_vec()));
            out.insert("Id", Tag::String(id.into()));
            if v3 {
                out.insert("Data", Tag::Compound(c));
            } else {
                for (k, v) in c.iter() {
                    out.insert(k.clone(), v.clone());
                }
            }
            Tag::Compound(out)
        })
        .collect();
    let entities: Vec<Tag> = clip
        .entities()
        .iter()
        .map(|e| {
            let mut e = moved_entity(e, origin.map(|v| -v));
            let pos = e.get("Pos").cloned().unwrap_or_else(|| double_list([0.0; 3]));
            let id = e.remove("id").and_then(|t| t.as_str().map(str::to_owned)).unwrap_or_default();
            e.remove("UUID");
            let mut out = Compound::new();
            out.insert("Pos", pos);
            out.insert("Id", Tag::String(id.into()));
            if v3 {
                out.insert("Data", Tag::Compound(e));
            } else {
                for (k, v) in e.iter() {
                    out.insert(k.clone(), v.clone());
                }
            }
            Tag::Compound(out)
        })
        .collect();
    let mut s = Compound::new();
    s.insert("Version", Tag::Int(if v3 { 3 } else { 2 }));
    s.insert("DataVersion", Tag::Int(clip.data_version()));
    s.insert("Width", Tag::Short(dims[0]));
    s.insert("Height", Tag::Short(dims[1]));
    s.insert("Length", Tag::Short(dims[2]));
    s.insert("Offset", Tag::IntArray(vec![0, 0, 0]));
    if v3 {
        let mut blocks = Compound::new();
        blocks.insert("Palette", Tag::Compound(pal));
        blocks.insert("Data", data);
        blocks.insert("BlockEntities", list(block_entities));
        s.insert("Blocks", Tag::Compound(blocks));
        if clip.has_biomes() {
            let (palette, data) = write_sponge_biomes(clip, false);
            let mut biomes = Compound::new();
            biomes.insert("Palette", Tag::Compound(palette));
            biomes.insert("Data", data);
            s.insert("Biomes", Tag::Compound(biomes));
        }
        s.insert("Entities", list(entities));
        let mut root = Compound::new();
        root.insert("Schematic", Tag::Compound(s));
        Ok(NamedTag::new(Tag::Compound(root)))
    } else {
        s.insert("PaletteMax", Tag::Int(i32::try_from(palette.len()).unwrap_or(0)));
        s.insert("Palette", Tag::Compound(pal));
        s.insert("BlockData", data);
        if clip.has_biomes() {
            let (palette, data) = write_sponge_biomes(clip, true);
            s.insert("BiomePaletteMax", Tag::Int(i32::try_from(palette.len()).unwrap_or(0)));
            s.insert("BiomePalette", Tag::Compound(palette));
            s.insert("BiomeData", data);
        }
        s.insert("BlockEntities", list(block_entities));
        s.insert("Entities", list(entities));
        Ok(NamedTag { name: NbtString::from("Schematic"), tag: Tag::Compound(s) })
    }
}

/// The palette and an index per position with gaps written as air.
fn dense_palette(clip: &Clipboard) -> (Vec<BlockState>, Vec<u16>) {
    let mut palette = clip.palette().to_vec();
    let air = palette.iter().position(|s| s.name == "minecraft:air").unwrap_or_else(|| {
        palette.push(BlockState::new("minecraft:air"));
        palette.len() - 1
    });
    let air = u16::try_from(air).unwrap_or(0);
    let indices = clip.raw_indices().iter().map(|&i| if i == NOTHING { air } else { i }).collect();
    (palette, indices)
}

// --- Game structure ---------------------------------------------------------

fn read_structure(root: &Compound) -> Result<Clipboard> {
    let data_version = i32::try_from(root.get_i64("DataVersion").unwrap_or(1631)).unwrap_or(1631);
    let dims = ints3(root.get("size")).ok_or_else(|| bad("its size is not three numbers"))?;
    let size = size_of(dims.map(i64::from))?;
    let palette_list = match root.get_list("palette") {
        Some(p) => p,
        // Several palettes (shipwrecks): the first, as the game picks one at random.
        None => root
            .get_list("palettes")
            .and_then(|ps| ps.items().first())
            .and_then(|t| t.as_list())
            .ok_or_else(|| bad("it has no palette"))?,
    };
    let palette: Vec<BlockState> = palette_list.items().iter().map(state_from_tag).collect::<Result<_>>()?;
    if palette.len() > usize::from(u16::MAX) {
        return Err(bad("it has more than 65 535 kinds of block"));
    }
    let mut indices = vec![NOTHING; volume(size)];
    let mut block_entities = Vec::new();
    for b in root.get_list("blocks").map(List::items).unwrap_or_default() {
        let Some(c) = b.as_compound() else { continue };
        let Some(p) = ints3(c.get("pos")) else { continue };
        let Some(at) = local_index(p, size) else {
            return Err(bad("a block lies outside the structure's size"));
        };
        let state = c
            .get_i64("state")
            .and_then(|v| u16::try_from(v).ok())
            .filter(|&s| usize::from(s) < palette.len());
        let Some(state) = state else { return Err(bad("a block names a palette entry that is not there")) };
        indices[at] = state;
        if let Some(nbt) = c.get_compound("nbt") {
            block_entities.push((p, nbt.clone()));
        }
    }
    let mut entities = Vec::new();
    for e in root.get_list("entities").map(List::items).unwrap_or_default() {
        let Some(c) = e.as_compound() else { continue };
        let Some(mut nbt) = c.get_compound("nbt").cloned() else { continue };
        if let Some(p) = doubles3(c.get("pos")) {
            nbt.insert("Pos", double_list(p));
        }
        entities.push(nbt);
    }
    Ok(finish(size, palette, indices, block_entities, entities, data_version))
}

fn write_structure(clip: &Clipboard) -> Result<NamedTag> {
    let size = clip.size();
    let [sx, sy, sz] = size.map(|v| i32::try_from(v).unwrap_or(i32::MAX));
    let block_entities = clip.block_entities();
    let raw = clip.raw_indices();
    let mut blocks = Vec::new();
    for y in 0..sy {
        for z in 0..sz {
            for x in 0..sx {
                let Some(i) = local_index([x, y, z], size).map(|at| raw[at]) else { continue };
                if i == NOTHING {
                    continue;
                }
                let mut c = Compound::new();
                c.insert("pos", int_list([x, y, z]));
                c.insert("state", Tag::Int(i32::from(i)));
                if let Some(be) = block_entities.get(&[x, y, z]) {
                    let mut nbt = (*be).clone();
                    for k in ["x", "y", "z"] {
                        nbt.remove(k);
                    }
                    c.insert("nbt", Tag::Compound(nbt));
                }
                blocks.push(Tag::Compound(c));
            }
        }
    }
    let origin = clip.origin();
    let entities: Vec<Tag> = clip
        .entities()
        .iter()
        .filter_map(|e| {
            let mut nbt = moved_entity(e, origin.map(|v| -v));
            nbt.remove("UUID");
            let pos = doubles3(nbt.get("Pos"))?;
            let mut c = Compound::new();
            c.insert("pos", double_list(pos));
            c.insert("blockPos", int_list(pos.map(block_of)));
            c.insert("nbt", Tag::Compound(nbt));
            Some(Tag::Compound(c))
        })
        .collect();
    let mut root = Compound::new();
    root.insert("DataVersion", Tag::Int(clip.data_version()));
    root.insert("size", int_list([sx, sy, sz]));
    let id_form = clip.data_version() >= cubit_chunk::ID_PALETTE;
    root.insert("palette", list(clip.palette().iter().map(|s| state_to_compound(s, id_form)).collect()));
    root.insert("blocks", list(blocks));
    root.insert("entities", list(entities));
    Ok(NamedTag::new(Tag::Compound(root)))
}

// --- Litematica -------------------------------------------------------------

/// Litematica's bits per block: enough for the palette, at least 2.
fn litematica_bits(palette: usize) -> u32 {
    bits_for(palette).max(2)
}

fn xyz(c: &Compound, key: &str) -> Result<[i32; 3]> {
    let p = compound(c, key)?;
    let get = |k: &str| {
        p.get_i64(k).and_then(|v| i32::try_from(v).ok()).ok_or_else(|| bad(format!("{key} has no {k}")))
    };
    Ok([get("x")?, get("y")?, get("z")?])
}

fn read_litematica(root: &Compound) -> Result<Clipboard> {
    let data_version = i32::try_from(int(root, "MinecraftDataVersion")?).unwrap_or(1631);
    let regions = compound(root, "Regions")?;
    // Each region's lowest corner and size; a negative size grows from the position downwards.
    let mut parts = Vec::new();
    for (_, region) in regions.iter() {
        let Some(r) = region.as_compound() else { continue };
        let pos = xyz(r, "Position")?;
        let size = xyz(r, "Size")?;
        let low = [0, 1, 2].map(|i| if size[i] < 0 { pos[i] + size[i] + 1 } else { pos[i] });
        let abs = size.map(i32::unsigned_abs);
        parts.push((r, low, abs));
    }
    if parts.is_empty() {
        return Err(bad("it has no regions"));
    }
    let min = [0, 1, 2].map(|i| parts.iter().map(|p| p.1[i]).min().unwrap_or(0));
    let max = [0, 1, 2].map(|i| {
        parts
            .iter()
            .map(|p| p.1[i].saturating_add(i32::try_from(p.2[i]).unwrap_or(i32::MAX)))
            .max()
            .unwrap_or(0)
    });
    let size = size_of([0, 1, 2].map(|i| i64::from(max[i] - min[i])))?;
    let mut palette: Vec<BlockState> = Vec::new();
    let mut lookup: HashMap<BlockState, u16> = HashMap::new();
    let mut indices = vec![NOTHING; volume(size)];
    let mut block_entities = Vec::new();
    let mut entities = Vec::new();
    for (r, low, abs) in parts {
        let region_palette: Vec<BlockState> = r
            .get_list("BlockStatePalette")
            .map(List::items)
            .unwrap_or_default()
            .iter()
            .map(state_from_tag)
            .collect::<Result<_>>()?;
        let count = volume(abs);
        let bits = litematica_bits(region_palette.len());
        let longs = match r.get("BlockStates") {
            Some(Tag::LongArray(l)) => l.clone(),
            _ => return Err(bad("a region has no BlockStates")),
        };
        let values = unpack(&longs, bits, count, Packing::Spanning)
            .map_err(|e| bad(format!("a region's blocks do not unpack: {e}")))?;
        let map: Vec<u16> = region_palette
            .iter()
            .map(|s| {
                *lookup.entry(s.clone()).or_insert_with(|| {
                    palette.push(s.clone());
                    u16::try_from(palette.len() - 1).unwrap_or(NOTHING)
                })
            })
            .collect();
        let shift = [0, 1, 2].map(|i| low[i] - min[i]);
        let [ax, ay, az] = abs.map(|v| i32::try_from(v).unwrap_or(0));
        for y in 0..ay {
            for z in 0..az {
                for x in 0..ax {
                    let Some(own) = local_index([x, y, z], abs) else { continue };
                    let v = usize::from(values[own]);
                    let Some(&i) = map.get(v) else {
                        return Err(bad("a region names a palette entry that is not there"));
                    };
                    let Some(at) = local_index([x + shift[0], y + shift[1], z + shift[2]], size) else {
                        continue;
                    };
                    indices[at] = i;
                }
            }
        }
        for t in r.get_list("TileEntities").map(List::items).unwrap_or_default() {
            let Some(c) = t.as_compound() else { continue };
            let (Some(x), Some(y), Some(z)) = (c.get_i64("x"), c.get_i64("y"), c.get_i64("z")) else {
                continue;
            };
            let p = [x, y, z].map(|v| i32::try_from(v).unwrap_or(0));
            let mut data = c.clone();
            for k in ["x", "y", "z"] {
                data.remove(k);
            }
            block_entities.push(([p[0] + shift[0], p[1] + shift[1], p[2] + shift[2]], data));
        }
        for e in r.get_list("Entities").map(List::items).unwrap_or_default() {
            let Some(c) = e.as_compound() else { continue };
            entities.push(moved_entity(c, shift));
        }
    }
    if palette.len() > usize::from(u16::MAX) {
        return Err(bad("it has more than 65 535 kinds of block"));
    }
    Ok(finish(size, palette, indices, block_entities, entities, data_version))
}

fn write_litematica(clip: &Clipboard, name: &str) -> Result<NamedTag> {
    let size = clip.size();
    let [sx, sy, sz] = size.map(|v| i32::try_from(v).unwrap_or(i32::MAX));
    // Air comes first in Litematica's palette, and stands for positions with nothing.
    let mut palette = vec![BlockState::new("minecraft:air")];
    let mut map: Vec<u16> = Vec::with_capacity(clip.palette().len());
    for s in clip.palette() {
        let at = palette.iter().position(|p| p == s).unwrap_or_else(|| {
            palette.push(s.clone());
            palette.len() - 1
        });
        map.push(u16::try_from(at).unwrap_or(0));
    }
    let values: Vec<u16> =
        clip.raw_indices().iter().map(|&i| if i == NOTHING { 0 } else { map[usize::from(i)] }).collect();
    let bits = litematica_bits(palette.len());
    let longs =
        pack(&values, bits, Packing::Spanning).map_err(|e| bad(format!("the blocks do not pack: {e}")))?;
    let solid = values.iter().filter(|&&v| v != 0).count();
    let origin = clip.origin();
    let tiles: Vec<Tag> = clip
        .block_entity_list()
        .iter()
        .map(|(p, c)| {
            let mut c = c.clone();
            c.insert("x", Tag::Int(p[0]));
            c.insert("y", Tag::Int(p[1]));
            c.insert("z", Tag::Int(p[2]));
            Tag::Compound(c)
        })
        .collect();
    let entities: Vec<Tag> = clip
        .entities()
        .iter()
        .map(|e| {
            let mut e = moved_entity(e, origin.map(|v| -v));
            e.remove("UUID");
            Tag::Compound(e)
        })
        .collect();
    let pos = |v: [i32; 3]| {
        let mut c = Compound::new();
        c.insert("x", Tag::Int(v[0]));
        c.insert("y", Tag::Int(v[1]));
        c.insert("z", Tag::Int(v[2]));
        Tag::Compound(c)
    };
    let mut region = Compound::new();
    region.insert("Position", pos([0, 0, 0]));
    region.insert("Size", pos([sx, sy, sz]));
    region.insert("BlockStatePalette", list(palette.iter().map(|s| state_to_compound(s, false)).collect()));
    region.insert("BlockStates", Tag::LongArray(longs));
    region.insert("TileEntities", list(tiles));
    region.insert("Entities", list(entities));
    region.insert("PendingBlockTicks", list(Vec::new()));
    region.insert("PendingFluidTicks", list(Vec::new()));
    let mut regions = Compound::new();
    regions.insert(name, Tag::Compound(region));
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(0));
    let mut meta = Compound::new();
    meta.insert("Name", Tag::String(name.into()));
    meta.insert("Author", Tag::String("Cubit".into()));
    meta.insert("Description", Tag::String("".into()));
    meta.insert("RegionCount", Tag::Int(1));
    meta.insert("TotalVolume", Tag::Int(sx.saturating_mul(sy).saturating_mul(sz)));
    meta.insert("TotalBlocks", Tag::Int(i32::try_from(solid).unwrap_or(i32::MAX)));
    meta.insert("EnclosingSize", pos([sx, sy, sz]));
    meta.insert("TimeCreated", Tag::Long(now));
    meta.insert("TimeModified", Tag::Long(now));
    let mut root = Compound::new();
    root.insert("MinecraftDataVersion", Tag::Int(clip.data_version()));
    root.insert("Version", Tag::Int(if clip.data_version() >= COMPONENTS { 7 } else { 5 }));
    root.insert("SubVersion", Tag::Int(1));
    root.insert("Metadata", Tag::Compound(meta));
    root.insert("Regions", Tag::Compound(regions));
    Ok(NamedTag::new(Tag::Compound(root)))
}

// --- MCEdit schematic ------------------------------------------------------

fn bytes<'a>(c: &'a Compound, key: &str) -> Option<&'a [i8]> {
    match c.get(key)? {
        Tag::ByteArray(b) => Some(b),
        _ => None,
    }
}

/// An MCEdit schematic: numeric ids (`Blocks`, the high bits in `AddBlocks`
/// two to a byte, the low nibble for even positions as WorldEdit reads it)
/// and `Data`, positions y then z then x; block entities from the box's
/// corner; entities where WorldEdit wrote them, from `WEOrigin` where it
/// says one, else from the box's corner as MCEdit wrote them.
fn read_schematic(root: &Compound) -> Result<Clipboard> {
    match root.get_str("Materials") {
        Some("Alpha") => {}
        Some(other) => {
            return Err(bad(format!(
                "it is an MCEdit schematic of {other:?} blocks; Cubit reads those of Java Edition (Alpha)"
            )));
        }
        None => return Err(bad("it has no Materials")),
    }
    let size = size_of([int(root, "Width")?, int(root, "Height")?, int(root, "Length")?])?;
    let volume = volume(size);
    let blocks = bytes(root, "Blocks").ok_or_else(|| bad("it has no Blocks"))?;
    let data = bytes(root, "Data").ok_or_else(|| bad("it has no Data"))?;
    if blocks.len() != volume || data.len() != volume {
        return Err(bad("its Blocks and Data do not hold one entry per position"));
    }
    let add = bytes(root, "AddBlocks").unwrap_or(&[]);
    #[allow(clippy::cast_sign_loss)] // Bytes read as unsigned, as the game stores them.
    let ids: Vec<u16> = (0..volume)
        .map(|i| {
            let high = add.get(i >> 1).map_or(0, |&a| if i & 1 == 0 { a as u8 & 0x0F } else { a as u8 >> 4 });
            (u16::from(high) << 8 | u16::from(blocks[i] as u8)) << 4 | u16::from(data[i] as u8 & 15)
        })
        .collect();
    let mut block_entities: Vec<([i32; 3], Compound)> = root
        .get_list("TileEntities")
        .map(List::items)
        .unwrap_or_default()
        .iter()
        .filter_map(Tag::as_compound)
        .filter_map(|c| {
            let p =
                [c.get_i64("x")?, c.get_i64("y")?, c.get_i64("z")?].map(|v| i32::try_from(v).unwrap_or(-1));
            local_index(p, size).map(|_| (p, c.clone()))
        })
        .collect();
    let mut report = cubit_datafix::Report::default();
    let flat = cubit_datafix::legacy::flatten_blocks(
        cubit_datafix::legacy::LegacyBox {
            size,
            ids: &ids,
            block_entities: &mut block_entities,
            converted: false,
        },
        &mut report,
    );
    for (p, c) in &mut block_entities {
        let at = local_index(*p, size).and_then(|i| flat.state(i));
        cubit_datafix::legacy::block_entity(c, at, &mut report);
        for (k, v) in ["x", "y", "z"].into_iter().zip(*p) {
            c.insert(k, Tag::Int(v));
        }
    }
    // WorldEdit wrote entities where they stood in the world; its box began at WEOrigin.
    let origin =
        ["WEOriginX", "WEOriginY", "WEOriginZ"].map(|k| root.get_i64(k).and_then(|v| i32::try_from(v).ok()));
    let by = match origin {
        [Some(x), Some(y), Some(z)] => [-x, -y, -z],
        _ => [0, 0, 0],
    };
    let entities = root
        .get_list("Entities")
        .map(List::items)
        .unwrap_or_default()
        .iter()
        .filter_map(Tag::as_compound)
        .map(|e| {
            let mut e = moved_entity(e, by);
            cubit_datafix::legacy::entity(&mut e, &mut report);
            e
        })
        .collect();
    // Kinds numbered as they first appear, position by position, each state parsed once.
    let mut palette: Vec<BlockState> = Vec::new();
    let mut number: Vec<Option<u16>> = vec![None; flat.palette.len()];
    let mut indices = Vec::with_capacity(volume);
    for &p in &flat.indices {
        let i = match number[p as usize] {
            Some(i) => i,
            None => {
                palette.push(parse_state(&flat.palette[p as usize])?);
                let i = u16::try_from(palette.len() - 1)
                    .map_err(|_| bad("it has more than 65 535 kinds of block"))?;
                number[p as usize] = Some(i);
                i
            }
        };
        indices.push(i);
    }
    Ok(finish(size, palette, indices, block_entities, entities, cubit_datafix::legacy::FLATTENED)
        .made_before_flattening())
}

// --- Bedrock structure -----------------------------------------------------

fn bedrock_error(e: cubit_bedrock::Error) -> Error {
    match e {
        cubit_bedrock::Error::Corrupt { reason, .. } => bad(reason),
        other => bad(other.to_string()),
    }
}

/// A Bedrock structure as a copy from a Bedrock world holds it: Java 26.4.1
/// states, block entities and entities carried as Bedrock data.
fn read_bedrock(bytes: &[u8]) -> Result<Clipboard> {
    let s = cubit_bedrock::structure::read(bytes).map_err(bedrock_error)?;
    let size = s.size;
    let mut palette: Vec<BlockState> = Vec::new();
    let mut seen: HashMap<BlockState, u16> = HashMap::new();
    let mut indices = vec![NOTHING; volume(size)];
    for x in 0..size[0] {
        for y in 0..size[1] {
            for z in 0..size[2] {
                let Some(state) = &s.blocks[cubit_bedrock::structure::Structure::index(size, [x, y, z])]
                else {
                    continue;
                };
                let p = *seen.entry(state.clone()).or_insert_with(|| {
                    palette.push(state.clone());
                    u16::try_from(palette.len() - 1).unwrap_or(NOTHING)
                });
                let local = [x, y, z].map(|v| i32::try_from(v).unwrap_or(0));
                if let Some(at) = local_index(local, size) {
                    indices[at] = p;
                }
            }
        }
    }
    if palette.len() >= usize::from(NOTHING) {
        return Err(bad("it has more than 65 534 kinds of block"));
    }
    let block_entities = s
        .block_entities
        .into_iter()
        .map(|(p, record)| {
            let mut w = Compound::new();
            w.insert("id", Tag::String(cubit_bedrock::BEDROCK_BLOCK_ENTITY.into()));
            for (k, v) in ["x", "y", "z"].into_iter().zip(p) {
                w.insert(k, Tag::Int(v));
            }
            w.insert("bedrock", Tag::Compound(record));
            (p, w)
        })
        .collect();
    let entities = cubit_bedrock::structure::read_entities(&s.entities);
    Ok(Clipboard::new(
        size,
        palette,
        indices,
        block_entities,
        entities,
        [0, 0, 0],
        cubit_bedrock::JAVA_DOCUMENT_VERSION,
    ))
}

/// The copy as a Bedrock structure: converted for Bedrock first where it
/// holds Java data, saved with the place it was copied from as its origin.
fn write_bedrock(clip: &Clipboard) -> Result<Vec<u8>> {
    let (clip, _) = clip.for_world(cubit_bedrock::JAVA_DOCUMENT_VERSION, true, None);
    let size = clip.size();
    let mut blocks = vec![None; volume(size)];
    for x in 0..size[0] {
        for y in 0..size[1] {
            for z in 0..size[2] {
                let local = [x, y, z].map(|v| i32::try_from(v).unwrap_or(0));
                blocks[cubit_bedrock::structure::Structure::index(size, [x, y, z])] =
                    clip.block(local).cloned();
            }
        }
    }
    let block_entities = clip
        .block_entity_list()
        .iter()
        .filter(|(_, c)| c.get_str("id") == Some(cubit_bedrock::BEDROCK_BLOCK_ENTITY))
        .filter_map(|(p, c)| Some((*p, c.get_compound("bedrock")?.clone())))
        .collect();
    let origin = clip.origin();
    #[allow(clippy::cast_precision_loss)] // Block positions, well within a float's whole numbers.
    let o = origin.map(|v| v as f32);
    let entities = cubit_bedrock::structure::entity_records(clip.entities())
        .into_iter()
        .map(|mut e| {
            let pos: Option<Vec<f32>> = e.get_list("Pos").map(|l| {
                l.iter().filter_map(|t| if let Tag::Float(f) = t { Some(*f) } else { None }).collect()
            });
            if let Some(p) = pos.filter(|p| p.len() == 3) {
                let rel: Vec<Tag> = (0..3).map(|i| Tag::Float(p[i] - o[i])).collect();
                e.insert(
                    "Pos",
                    Tag::List(List::from_items(rel).unwrap_or(List::empty(cubit_nbt::TagKind::Float))),
                );
            }
            e
        })
        .collect();
    let s = cubit_bedrock::structure::Structure { size, origin, blocks, block_entities, entities };
    cubit_bedrock::structure::write(&s).map_err(bedrock_error)
}

/// The copy as a structure file of `format`, gzipped as every format but
/// Bedrock's is. `name` titles a Litematica file and its region. A copy
/// holding Bedrock data has it converted to Java first for the Java formats.
pub fn write(clip: &Clipboard, format: Format, name: &str) -> Result<Vec<u8>> {
    if format == Format::Bedrock {
        return write_bedrock(clip);
    }
    let (blocks, entities) = crate::stage::bedrock_data_in(clip);
    let converted;
    let clip = if blocks + entities > 0 {
        converted = clip.for_world(cubit_bedrock::JAVA_DOCUMENT_VERSION, false, None).0;
        &converted
    } else {
        clip
    };
    let doc = match format {
        Format::Sponge => write_sponge(clip)?,
        Format::Structure => write_structure(clip)?,
        Format::Litematica => write_litematica(clip, name)?,
        Format::Bedrock => unreachable!("written above"),
    };
    let bytes = cubit_nbt::to_vec(&doc, Flavor::Java).map_err(|e| bad(format!("it does not write: {e}")))?;
    let mut gz = GzEncoder::new(Vec::new(), Compression::default());
    gz.write_all(&bytes).map_err(|e| bad(e.to_string()))?;
    gz.finish().map_err(|e| bad(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(s: &str) -> BlockState {
        s.parse().unwrap()
    }

    /// A 3x2x2 copy taken at 100 64 -20: stone, a chest with an item, stairs,
    /// air, one position without a block, and an armor stand.
    fn sample(data_version: i32) -> Clipboard {
        let palette = vec![
            state("minecraft:air"),
            state("minecraft:stone"),
            state("minecraft:chest[facing=east,type=single,waterlogged=false]"),
            state("minecraft:oak_stairs[facing=west,half=top,shape=straight,waterlogged=false]"),
        ];
        // y then z then x.
        let indices = vec![1, 1, 2, 1, NOTHING, 3, 0, 0, 0, 0, 3, 0];
        let mut item = Compound::new();
        item.insert("id", Tag::String("minecraft:diamond".into()));
        item.insert("count", Tag::Int(3));
        let mut chest = Compound::new();
        chest.insert("id", Tag::String("minecraft:chest".into()));
        chest.insert("Items", list(vec![Tag::Compound(item)]));
        let mut stand = Compound::new();
        stand.insert("id", Tag::String("minecraft:armor_stand".into()));
        stand.insert("Pos", double_list([101.5, 65.0, -19.25]));
        stand.insert("UUID", Tag::IntArray(vec![1, 2, 3, 4]));
        Clipboard::new(
            [3, 2, 2],
            palette,
            indices,
            vec![([2, 0, 0], chest)],
            vec![stand],
            [100, 64, -20],
            data_version,
        )
    }

    fn root(bytes: &[u8]) -> NamedTag {
        let mut raw = Vec::new();
        GzDecoder::new(bytes).read_to_end(&mut raw).unwrap();
        cubit_nbt::from_slice_prefix(&raw, Flavor::Java).unwrap().0
    }

    fn check_round_trip(format: Format, data_version: i32, gaps_kept: bool) {
        let clip = sample(data_version);
        let back = read(&write(&clip, format, "Sample").unwrap()).unwrap();
        assert_eq!(back.size(), [3, 2, 2], "{format:?}");
        assert_eq!(back.data_version(), data_version);
        for y in 0..2 {
            for z in 0..2 {
                for x in 0..3 {
                    let want = clip.block([x, y, z]).cloned();
                    let want = if want.is_none() && !gaps_kept { Some(state("minecraft:air")) } else { want };
                    assert_eq!(back.block([x, y, z]).cloned(), want, "{format:?} at {x} {y} {z}");
                }
            }
        }
        let (pos, chest) = &back.block_entity_list()[0];
        assert_eq!(*pos, [2, 0, 0], "{format:?}");
        assert_eq!(chest.get_str("id"), Some("minecraft:chest"), "{format:?}");
        assert!(chest.get_list("Items").is_some_and(|l| l.len() == 1), "{format:?}");
        assert!(!chest.contains_key("x"), "{format:?}: positions are set anew on paste");
        // The entity keeps its place in the box; its UUID is left for the paste to make.
        let entities = back.entity_positions();
        assert_eq!(entities, vec![("minecraft:armor_stand".to_owned(), [1.5, 1.0, 0.75])], "{format:?}");
        assert!(!back.entities()[0].contains_key("UUID"), "{format:?}");
    }

    #[test]
    fn every_format_reads_back_what_it_wrote() {
        for dv in [2586, 4671] {
            check_round_trip(Format::Sponge, dv, false);
            check_round_trip(Format::Structure, dv, true);
            check_round_trip(Format::Litematica, dv, false);
        }
    }

    #[test]
    fn versions_follow_the_game_version() {
        // Sponge 3 and Litematica 7 from 1.20.5 on, Sponge 2 and Litematica 5 before.
        let v3 = root(&write(&sample(COMPONENTS), Format::Sponge, "x").unwrap());
        let s = v3.tag.as_compound().unwrap().get_compound("Schematic").unwrap();
        assert_eq!(s.get_i64("Version"), Some(3));
        assert!(
            s.get_compound("Blocks").unwrap().get_list("BlockEntities").unwrap().items()[0]
                .as_compound()
                .unwrap()
                .contains_key("Data")
        );
        let v2 = root(&write(&sample(COMPONENTS - 1), Format::Sponge, "x").unwrap());
        assert_eq!(v2.name.as_str(), Some("Schematic"));
        let s = v2.tag.as_compound().unwrap();
        assert_eq!(s.get_i64("Version"), Some(2));
        assert!(s.contains_key("BlockData") && s.contains_key("PaletteMax"));
        let be = s.get_list("BlockEntities").unwrap().items()[0].as_compound().unwrap().clone();
        assert!(be.contains_key("Items") && be.get_str("Id") == Some("minecraft:chest"), "version 2 is flat");
        for (dv, want) in [(COMPONENTS, 7), (COMPONENTS - 1, 5)] {
            let l = root(&write(&sample(dv), Format::Litematica, "x").unwrap());
            assert_eq!(l.tag.as_compound().unwrap().get_i64("Version"), Some(want));
        }
    }

    #[test]
    fn a_sponge_schematic_keeps_the_biomes() {
        // Version 3 holds one for each block, version 2 one for each column.
        let names = || vec!["minecraft:plains".to_owned(), "minecraft:snowy_plains".to_owned()];
        for dv in [COMPONENTS, COMPONENTS - 1] {
            let clip = sample(dv);
            assert!(!read(&write(&clip, Format::Sponge, "x").unwrap()).unwrap().has_biomes());
            let [sx, _, sz] = clip.size().map(|v| v as usize);
            let total = volume(clip.size());
            // The columns of odd x are snowy; above the lowest layer, version 3 has the opposite.
            let v3 = dv >= COMPONENTS;
            let at = |i: usize| u16::try_from((i % sx + usize::from(v3 && i >= sx * sz)) % 2).unwrap();
            let clip = clip.with_biomes(CopiedBiomes::new(names(), (0..total).map(at).collect()));
            let back = read(&write(&clip, Format::Sponge, "x").unwrap()).unwrap();
            for x in 0..i32::try_from(clip.size()[0]).unwrap() {
                for y in 0..i32::try_from(clip.size()[1]).unwrap() {
                    let p = [x, y, 0];
                    assert!(back.biome(p).is_some());
                    assert_eq!(back.biome(p), clip.biome(p), "{p:?} in {dv}");
                }
            }
            // An older version's name for it; a biome it lacks is none.
            let old = clip.for_version(2730).0;
            assert_eq!(old.biome([1, 0, 0]), Some("minecraft:snowy_tundra"));
            let cherry =
                clip.with_biomes(CopiedBiomes::new(vec!["minecraft:cherry_grove".into()], vec![0; total]));
            assert!(!cherry.for_version(2730).0.has_biomes());
        }
    }

    #[test]
    fn worldedit_version_2_entities_are_in_world_coordinates() {
        // WorldEdit's version 2: Offset is the box's lowest corner in the
        // world, and entity positions are world positions.
        let mut s = Compound::new();
        s.insert("Version", Tag::Int(2));
        s.insert("DataVersion", Tag::Int(2586));
        s.insert("Width", Tag::Short(1));
        s.insert("Height", Tag::Short(1));
        s.insert("Length", Tag::Short(1));
        s.insert("Offset", Tag::IntArray(vec![200, 70, -40]));
        let mut meta = Compound::new();
        meta.insert("WEOffsetX", Tag::Int(0));
        s.insert("Metadata", Tag::Compound(meta.clone()));
        let mut pal = Compound::new();
        pal.insert("minecraft:stone", Tag::Int(0));
        s.insert("Palette", Tag::Compound(pal));
        s.insert("BlockData", Tag::ByteArray(vec![0]));
        let mut e = Compound::new();
        e.insert("Id", Tag::String("minecraft:pig".into()));
        e.insert("Pos", double_list([200.5, 70.0, -39.5]));
        s.insert("Entities", list(vec![Tag::Compound(e)]));
        let bytes = |s: &Compound| {
            cubit_nbt::to_vec(
                &NamedTag { name: NbtString::from("Schematic"), tag: Tag::Compound(s.clone()) },
                Flavor::Java,
            )
            .unwrap()
        };
        let clip = read(&bytes(&s)).unwrap();
        assert_eq!(clip.entity_positions(), vec![("minecraft:pig".to_owned(), [0.5, 0.0, 0.5])]);
        // Without WorldEdit's metadata the specification holds: relative to the box.
        s.remove("Metadata");
        let clip = read(&bytes(&s)).unwrap();
        assert_eq!(clip.entity_positions()[0].1, [200.5, 70.0, -39.5]);
    }

    /// Files some tools write name palette entries they left out (WorldEdit
    /// schematics of 1.20.6 in the wild); those positions hold no block.
    #[test]
    fn block_data_naming_a_palette_entry_the_file_lacks_leaves_that_position_alone() {
        let mut s = Compound::new();
        s.insert("Version", Tag::Int(2));
        s.insert("DataVersion", Tag::Int(3953));
        s.insert("Width", Tag::Short(3));
        s.insert("Height", Tag::Short(1));
        s.insert("Length", Tag::Short(1));
        s.insert("PaletteMax", Tag::Int(3));
        let mut pal = Compound::new();
        pal.insert("minecraft:stone", Tag::Int(0));
        pal.insert("minecraft:glass", Tag::Int(2));
        s.insert("Palette", Tag::Compound(pal));
        s.insert("BlockData", Tag::ByteArray(vec![0, 1, 2]));
        let bytes = cubit_nbt::to_vec(
            &NamedTag { name: NbtString::from("Schematic"), tag: Tag::Compound(s) },
            Flavor::Java,
        )
        .unwrap();
        let clip = read(&bytes).unwrap();
        assert_eq!(clip.block([0, 0, 0]).unwrap().to_string(), "minecraft:stone");
        assert_eq!(clip.block([1, 0, 0]), None, "palette entry 1 is not in the file");
        assert_eq!(clip.block([2, 0, 0]).unwrap().to_string(), "minecraft:glass");
        assert_eq!(clip.counts(), (2, 2));
    }

    #[test]
    fn version_1_tile_entities_and_partial_states_are_read() {
        let mut s = Compound::new();
        s.insert("Version", Tag::Int(1));
        s.insert("Width", Tag::Short(2));
        s.insert("Height", Tag::Short(1));
        s.insert("Length", Tag::Short(1));
        let mut pal = Compound::new();
        // A state with properties left out takes their defaults.
        pal.insert("minecraft:oak_log", Tag::Int(0));
        pal.insert("minecraft:furnace[facing=south]", Tag::Int(1));
        s.insert("Palette", Tag::Compound(pal));
        s.insert("BlockData", Tag::ByteArray(vec![0, 1]));
        let mut te = Compound::new();
        te.insert("ContentVersion", Tag::Int(1));
        te.insert("Id", Tag::String("minecraft:furnace".into()));
        te.insert("Pos", Tag::IntArray(vec![1, 0, 0]));
        te.insert("BurnTime", Tag::Short(5));
        s.insert("TileEntities", list(vec![Tag::Compound(te)]));
        let bytes = cubit_nbt::to_vec(
            &NamedTag { name: NbtString::from("Schematic"), tag: Tag::Compound(s) },
            Flavor::Java,
        )
        .unwrap();
        let clip = read(&bytes).unwrap();
        assert_eq!(clip.data_version(), 1631);
        assert_eq!(clip.block([0, 0, 0]).unwrap().to_string(), "minecraft:oak_log[axis=y]");
        assert_eq!(clip.block([1, 0, 0]).unwrap().to_string(), "minecraft:furnace[facing=south,lit=false]");
        let (pos, data) = &clip.block_entity_list()[0];
        assert_eq!(*pos, [1, 0, 0]);
        assert_eq!(data.get_str("id"), Some("minecraft:furnace"));
        assert!(
            data.contains_key("BurnTime")
                && !data.contains_key("ContentVersion")
                && !data.contains_key("Pos")
        );
    }

    #[test]
    fn files_that_cannot_be_used_say_why() {
        let named = |c: Compound| cubit_nbt::to_vec(&NamedTag::new(Tag::Compound(c)), Flavor::Java).unwrap();
        let mut mcedit = Compound::new();
        mcedit.insert("Materials", Tag::String("Alpha".into()));
        mcedit.insert("Blocks", Tag::ByteArray(vec![1]));
        assert!(read(&named(mcedit.clone())).unwrap_err().to_string().contains("it has no Width"));
        mcedit.insert("Materials", Tag::String("Pocket".into()));
        assert!(read(&named(mcedit)).unwrap_err().to_string().contains("of \"Pocket\" blocks"));
        assert!(read(&named(Compound::new())).unwrap_err().to_string().contains("is not a Sponge schematic"));
        assert!(read(b"not nbt at all").is_err());
        // A structure block outside its size.
        let mut st = Compound::new();
        st.insert("size", int_list([1, 1, 1]));
        st.insert("palette", list(vec![state_to_compound(&state("minecraft:stone"), false)]));
        let mut b = Compound::new();
        b.insert("pos", int_list([1, 0, 0]));
        b.insert("state", Tag::Int(0));
        st.insert("blocks", list(vec![Tag::Compound(b)]));
        assert!(read(&named(st)).unwrap_err().to_string().contains("outside"));
    }

    #[test]
    fn block_data_without_an_id_takes_its_blocks() {
        // As the game's 1.20.6 trial spawner templates store it.
        let mut st = Compound::new();
        st.insert("DataVersion", Tag::Int(3839));
        st.insert("size", int_list([2, 1, 1]));
        st.insert(
            "palette",
            list(vec![
                state_to_compound(&state("minecraft:trial_spawner"), false),
                state_to_compound(&state("minecraft:stone"), false),
            ]),
        );
        let block = |x: i32, s: i32| {
            let mut nbt = Compound::new();
            nbt.insert("required_player_range", Tag::Int(14));
            let mut b = Compound::new();
            b.insert("pos", int_list([x, 0, 0]));
            b.insert("state", Tag::Int(s));
            b.insert("nbt", Tag::Compound(nbt));
            Tag::Compound(b)
        };
        st.insert("blocks", list(vec![block(0, 0), block(1, 1)]));
        let clip =
            read(&cubit_nbt::to_vec(&NamedTag::new(Tag::Compound(st)), Flavor::Java).unwrap()).unwrap();
        // The spawner's data gets its type; the data under stone, which has no block entity, goes.
        assert_eq!(clip.block_entity_count(), 1);
        let (pos, data) = &clip.block_entity_list()[0];
        assert_eq!((*pos, data.get_str("id")), ([0, 0, 0], Some("minecraft:trial_spawner")));
    }

    #[test]
    fn format_follows_the_extension() {
        assert_eq!(Format::for_name("House.SCHEM"), Some(Format::Sponge));
        assert_eq!(Format::for_name("a.nbt"), Some(Format::Structure));
        assert_eq!(Format::for_name("b.litematic"), Some(Format::Litematica));
        assert_eq!(Format::for_name("c.schematic"), None, "read, never written");
        assert_eq!(Format::for_name("d.McStructure"), Some(Format::Bedrock));
    }

    /// An MCEdit schematic as WorldEdit 6 wrote one: 2 x 2 x 1 at 100 64 -20,
    /// stone and a chest with a sword below, a red wool block and air above,
    /// a pig named Bob standing in the world at 100.5 65 -19.5.
    #[test]
    fn an_mcedit_schematic_opens_flattened_into_1_13() {
        let mut root = Compound::new();
        for (k, v) in [("Width", 2), ("Height", 2), ("Length", 1)] {
            root.insert(k, Tag::Short(v));
        }
        root.insert("Materials", Tag::String("Alpha".into()));
        // y then z then x: stone, chest (facing south, meta 3); red wool, air.
        root.insert("Blocks", Tag::ByteArray(vec![1, 54, 35, 0]));
        root.insert("Data", Tag::ByteArray(vec![0, 3, 14, 0]));
        let chest = cubit_nbt::snbt::parse(r#"{id: "minecraft:chest", x: 1, y: 0, z: 0, Items: [{Slot: 0b, id: "minecraft:diamond_sword", Damage: 7s, Count: 1b}]}"#).unwrap();
        root.insert("TileEntities", list(vec![chest]));
        let pig = cubit_nbt::snbt::parse(r#"{id: "Pig", Pos: [100.5d, 65.0d, -19.5d], CustomName: "Bob"}"#)
            .unwrap();
        root.insert("Entities", list(vec![pig]));
        for (k, v) in [
            ("WEOriginX", 100),
            ("WEOriginY", 64),
            ("WEOriginZ", -20),
            ("WEOffsetX", 0),
            ("WEOffsetY", 0),
            ("WEOffsetZ", 0),
        ] {
            root.insert(k, Tag::Int(v));
        }
        let doc = NamedTag { name: "Schematic".into(), tag: Tag::Compound(root) };
        let mut gz = GzEncoder::new(Vec::new(), Compression::default());
        gz.write_all(&cubit_nbt::to_vec(&doc, Flavor::Java).unwrap()).unwrap();
        let clip = read(&gz.finish().unwrap()).unwrap();
        assert_eq!((clip.data_version(), clip.legacy()), (cubit_datafix::legacy::FLATTENED, true));
        let at = |p: [i32; 3]| clip.block(p).map(ToString::to_string).unwrap_or_default();
        assert_eq!(at([0, 0, 0]), "minecraft:stone");
        assert!(at([1, 0, 0]).starts_with("minecraft:chest[facing=south"), "{}", at([1, 0, 0]));
        assert_eq!(at([0, 1, 0]), "minecraft:red_wool");
        assert_eq!(at([1, 1, 0]), "minecraft:air");
        let [(p, chest)] = clip.block_entity_list() else { panic!() };
        let chest = cubit_nbt::snbt::to_snbt(&Tag::Compound(chest.clone()));
        assert_eq!(*p, [1, 0, 0]);
        assert!(
            chest.contains(r#"{Slot: 0b, id: "minecraft:diamond_sword", Count: 1b, tag: {Damage: 7}}"#),
            "{chest}"
        );
        let [pig] = clip.entities() else { panic!() };
        let pig = cubit_nbt::snbt::to_snbt(&Tag::Compound(pig.clone()));
        assert!(
            pig.contains(r#"id: "minecraft:pig""#)
                && pig.contains("Pos: [0.5d, 1.0d, 0.5d]")
                && pig.contains(r#"CustomName: "{\"text\":\"Bob\"}""#),
            "{pig}"
        );
    }

    /// Saved by the Bedrock game (see `cubit_bedrock::structure`'s tests).
    const BEDROCK_GAME: &[u8] = include_bytes!("../../cubit-bedrock/tests/data/game-1.26.70.mcstructure");

    #[test]
    fn a_bedrock_structure_opens_as_a_copy_from_a_bedrock_world() {
        let clip = read(BEDROCK_GAME).unwrap();
        assert_eq!((clip.size(), clip.data_version()), ([4, 3, 5], cubit_bedrock::JAVA_DOCUMENT_VERSION));
        assert_eq!(clip.block([0, 0, 0]).map(ToString::to_string).as_deref(), Some("minecraft:stone"));
        assert!(clip.block([2, 0, 2]).unwrap().to_string().contains("waterlogged=true"));
        assert_eq!(clip.block([0, 1, 3]), None, "the structure void");
        assert_eq!(
            crate::stage::bedrock_data_in(&clip),
            (1, 1),
            "the chest and the sheep carried as Bedrock keeps them"
        );
        let [(at, chest)] = clip.block_entity_list() else { panic!() };
        assert_eq!(*at, [1, 0, 0]);
        assert!(
            cubit_nbt::snbt::to_snbt(&Tag::Compound(chest.clone()))
                .contains(r#"Name: "minecraft:diamond", Slot: 4b"#)
        );
        let (name, pos) = &clip.entity_positions()[0];
        assert_eq!((name.as_str(), pos[0], pos[2]), ("cubit:bedrock_entity", 1.5, 2.5));
    }

    #[test]
    fn opened_and_saved_again_a_bedrock_structure_holds_the_same() {
        let once = write(&read(BEDROCK_GAME).unwrap(), Format::Bedrock, "x").unwrap();
        let (a, b) = (
            cubit_bedrock::structure::read(BEDROCK_GAME).unwrap(),
            cubit_bedrock::structure::read(&once).unwrap(),
        );
        assert_eq!((a.size, a.blocks, a.block_entities), (b.size, b.blocks, b.block_entities));
        let [x, y] =
            [&a.entities[0], &b.entities[0]].map(|e| cubit_nbt::snbt::to_snbt(&Tag::Compound(e.clone())));
        assert_eq!(x, y, "the sheep, where it was and as it was");
        assert_eq!(b.origin, [0, 0, 0], "a file opened has its corner at 0 0 0");
        // Twice through the copy changes nothing more.
        assert_eq!(write(&read(&once).unwrap(), Format::Bedrock, "x").unwrap(), once);
    }

    #[test]
    fn a_bedrock_structure_saved_for_java_converts_what_it_holds() {
        let bytes = write(&read(BEDROCK_GAME).unwrap(), Format::Sponge, "x").unwrap();
        let clip = read(&bytes).unwrap();
        assert_eq!(crate::stage::bedrock_data_in(&clip), (0, 0));
        let [(_, chest)] = clip.block_entity_list() else { panic!() };
        let chest = cubit_nbt::snbt::to_snbt(&Tag::Compound(chest.clone()));
        assert!(
            chest.contains(r#"id: "minecraft:chest""#)
                && chest.contains(r#"{id: "minecraft:diamond", count: 5, Slot: 4b}"#),
            "{chest}"
        );
        assert_eq!(clip.entities()[0].get_str("id"), Some("minecraft:sheep"));
    }

    #[test]
    fn a_java_copy_saved_for_bedrock_converts_what_it_holds() {
        let palette = vec![
            state("minecraft:stone"),
            state("minecraft:chest[facing=east,type=single,waterlogged=true]"),
        ];
        let mut item = Compound::new();
        item.insert("id", Tag::String("minecraft:diamond".into()));
        item.insert("count", Tag::Int(3));
        item.insert("Slot", Tag::Byte(2));
        let mut chest = Compound::new();
        chest.insert("id", Tag::String("minecraft:chest".into()));
        chest.insert("Items", list(vec![Tag::Compound(item)]));
        let mut pig = Compound::new();
        pig.insert("id", Tag::String("minecraft:pig".into()));
        pig.insert("Pos", double_list([101.5, 65.0, -19.5]));
        pig.insert("UUID", Tag::IntArray(vec![1, 2, 3, 4]));
        let clip = Clipboard::new(
            [2, 1, 1],
            palette,
            vec![0, 1],
            vec![([1, 0, 0], chest)],
            vec![pig],
            [100, 64, -20],
            cubit_bedrock::JAVA_DOCUMENT_VERSION,
        );
        let s = cubit_bedrock::structure::read(&write(&clip, Format::Bedrock, "x").unwrap()).unwrap();
        assert_eq!(s.origin, [100, 64, -20], "saved with where it was copied from");
        let chest = s.blocks[cubit_bedrock::structure::Structure::index([2, 1, 1], [1, 0, 0])]
            .as_ref()
            .unwrap()
            .to_string();
        assert!(
            chest.starts_with("minecraft:chest[facing=east") && chest.contains("waterlogged=true"),
            "{chest}"
        );
        let [(_, record)] = s.block_entities.as_slice() else { panic!() };
        let record = cubit_nbt::snbt::to_snbt(&Tag::Compound(record.clone()));
        assert!(
            record.contains(r#"id: "Chest""#) && record.contains(r#"Name: "minecraft:diamond", Slot: 2b"#),
            "{record}"
        );
        let [pig] = s.entities.as_slice() else { panic!() };
        assert_eq!(pig.get_str("identifier"), Some("minecraft:pig"));
        let pos = cubit_nbt::snbt::to_snbt(pig.get("Pos").unwrap());
        assert!(pos.starts_with("[1.5f, ") && pos.ends_with(", 0.5f]"), "{pos}");
    }
}
