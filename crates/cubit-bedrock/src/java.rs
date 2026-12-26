//! A Bedrock chunk read as Java sections, for the 3D view and the tools
//! that work on Java block states.
//!
//! Each sub-chunk's first layer is translated state by state
//! ([`cubit_registry::bedrock::java_state`]) and its indices reordered from
//! Bedrock's `(x * 16 + z) * 16 + y` to Java's `(y * 16 + z) * 16 + x`. Water
//! in the second layer makes the block waterlogged, where the Java block can
//! be. Both keep a biome for each block (Java since 26.4), numbers read as
//! Java biomes. A block Java does not have keeps its
//! Bedrock name, as an unknown block. Where Bedrock keeps part of a block's
//! Java state in its block entity (a bed's colour, a chest's half), the
//! block is read as its block entity says ([`crate::block_data`]).

use cubit_chunk::BlockState;
use cubit_nbt::{Compound, List, NamedTag, Tag};

use crate::data_3d::Data3d;
use crate::key::{ChunkKey, Dimension};
use crate::storage;
use crate::world::{BlockEntities, Error, Result, World, highest_sub_chunk, lowest_sub_chunk, position_of};

/// One Java section of a translated chunk.
#[derive(Clone, Debug)]
pub struct JavaSection {
    pub y: i32,
    pub palette: Vec<BlockState>,
    /// Java order: `(y * 16 + z) * 16 + x`.
    pub indices: Vec<u16>,
    /// Biome names and each block's index, in Java order as `indices`.
    pub biomes: Option<(Vec<String>, Vec<u16>)>,
    /// For each palette entry: whether the world leaves unsaid how it joins
    /// the blocks beside it ([`unsaid`]).
    pub unsaid: Vec<bool>,
}

/// Whether a Bedrock block, as stored, leaves unsaid how its Java form joins
/// the blocks beside it: fences, panes and stairs before they kept it (late
/// in 1.26), walls before 1.16, and redstone, tripwire, chorus and grass
/// under snow and fire always.
pub fn unsaid(stored: &NamedTag, java: &BlockState) -> bool {
    let name = java.name.as_str();
    if !cubit_registry::joins::joins(name) {
        return false;
    }
    let kept =
        || stored_parts(stored).1.iter().any(|(k, _)| k.contains("connection") || k.contains("corner"));
    let said_by_state = name.ends_with("_fence")
        || name.ends_with("pane")
        || name.ends_with("_bars")
        || name.ends_with("_wall")
        || name.ends_with("_stairs");
    if said_by_state {
        return !kept();
    }
    matches!(
        name,
        "minecraft:redstone_wire"
            | "minecraft:tripwire"
            | "minecraft:fire"
            | "minecraft:chorus_plant"
            | "minecraft:grass_block"
            | "minecraft:podzol"
            | "minecraft:mycelium"
    )
}

/// A Bedrock state's name and properties as text, bytes as 0 and 1, as the
/// translation tables key them, in today's form ([`crate::upgrade`]).
pub fn state_parts(state: &NamedTag) -> (String, Vec<(String, String)>) {
    stored_parts(&crate::upgrade::state(state))
}

/// [`state_parts`] of a state as it is stored.
pub(crate) fn stored_parts(state: &NamedTag) -> (String, Vec<(String, String)>) {
    let Some(root) = state.tag.as_compound() else { return (String::new(), Vec::new()) };
    let name = root.get_str("name").unwrap_or_default().to_owned();
    let props = root
        .get_compound("states")
        .map(|s| {
            s.iter()
                .map(|(k, v)| {
                    let value = match v {
                        Tag::String(s) => s.to_string_lossy().into_owned(),
                        other => other.as_i64().map_or_else(String::new, |n| n.to_string()),
                    };
                    (k.to_string_lossy().into_owned(), value)
                })
                .collect()
        })
        .unwrap_or_default();
    (name, props)
}

/// The Java state a Bedrock state is read as; a block Java lacks keeps its name.
pub fn java_state(state: &NamedTag) -> BlockState {
    let (name, props) = state_parts(state);
    cubit_registry::bedrock::java_state(&name, &props).unwrap_or_else(|| BlockState::new(name))
}

pub(crate) fn is_water(state: &NamedTag) -> bool {
    matches!(state_parts(state).0.as_str(), "minecraft:water" | "minecraft:flowing_water")
}

/// A Java state with water at its position: waterlogged, where the block can be.
pub(crate) fn waterlogged(mut state: BlockState) -> BlockState {
    for (k, v) in &mut state.properties {
        if k == "waterlogged" {
            "true".clone_into(v);
        }
    }
    state
}

/// The Java state a position reads as: its first layer's block,
/// waterlogged where the second layer holds water.
pub(crate) fn java_at(first: &NamedTag, second: Option<&NamedTag>) -> BlockState {
    let state = java_state(first);
    if second.is_some_and(is_water) { waterlogged(state) } else { state }
}

/// A block entity and where its block is.
type Placed = ([i32; 3], Compound);

/// Block entities by their position.
fn placed(entities: Vec<(NamedTag, std::ops::Range<usize>)>) -> Vec<Placed> {
    let one = |(e, _): (NamedTag, std::ops::Range<usize>)| {
        let at = position_of(&e)?.map(|v| i32::try_from(v).unwrap_or(i32::MIN));
        Some((at, e.tag.as_compound()?.clone()))
    };
    entities.into_iter().filter_map(one).collect()
}

/// What tells more of a block than its own state.
enum Says<'a> {
    Entity(&'a Compound),
    /// A sticky piston's head is here if one faces this way.
    Sticky(&'a str),
}

impl Says<'_> {
    fn of(&self, read: BlockState, at: [i32; 3]) -> BlockState {
        match self {
            Self::Entity(e) => crate::block_data::java_with_entity(read, e, at),
            Self::Sticky(facing) => crate::block_data::sticky_head(read, facing),
        }
    }
}

impl World {
    /// A chunk's sub-chunks as Java sections, lowest first, with its biomes;
    /// `None` where the chunk does not exist.
    pub fn java_sections(&self, dimension: Dimension, cx: i32, cz: i32) -> Result<Option<Vec<JavaSection>>> {
        if !self.has_chunk(dimension, cx, cz) {
            return Ok(None);
        }
        let data: Option<Data3d> = self.data_3d(dimension, cx, cz)?;
        let lowest = i32::from(lowest_sub_chunk(dimension));
        let entities = self.state_entities(dimension, cx, cz)?;
        let heads = crate::block_data::sticky_heads(&entities);
        let mut out = Vec::new();
        for sy in -64i8..=63 {
            let Some(sub) = self.sub_chunk(dimension, cx, cz, sy)? else { continue };
            let Some(first) = sub.layers.first() else { continue };
            let water = sub.layers.get(1);
            // Java palette entries by (first layer index, waterlogged).
            let mut palette: Vec<BlockState> = Vec::new();
            let mut seen: std::collections::HashMap<(u16, bool), u16> = std::collections::HashMap::new();
            let mut unsaid_of: Vec<bool> = Vec::new();
            let translated: Vec<BlockState> = first.palette.iter().map(java_state).collect();
            let wet: Vec<bool> = water.map(|w| w.palette.iter().map(is_water).collect()).unwrap_or_default();
            let mut indices = vec![0u16; storage::VOLUME];
            for x in 0..16 {
                for z in 0..16 {
                    for y in 0..16 {
                        let b = storage::index(x, y, z);
                        let i = first.indices[b];
                        let logged = water
                            .is_some_and(|w| wet.get(usize::from(w.indices[b])).copied().unwrap_or(false))
                            && translated[usize::from(i)].property("waterlogged").is_some();
                        let p = *seen.entry((i, logged)).or_insert_with(|| {
                            let state = translated[usize::from(i)].clone();
                            unsaid_of.push(unsaid(&first.palette[usize::from(i)], &state));
                            palette.push(if logged { waterlogged(state) } else { state });
                            u16::try_from(palette.len() - 1).unwrap_or(u16::MAX)
                        });
                        indices[(y * 16 + z) * 16 + x] = p;
                    }
                }
            }
            // Blocks whose block entity keeps part of their Java state.
            let refined = entities.iter().map(|(at, e)| (*at, Says::Entity(e)));
            let refined = refined.chain(heads.iter().map(|(at, facing)| (*at, Says::Sticky(facing))));
            for (at, says) in refined {
                let here = at[1].div_euclid(16) == i32::from(sy)
                    && (at[0].div_euclid(16), at[2].div_euclid(16)) == (cx, cz);
                if !here {
                    continue;
                }
                let local = |v: i32| v.rem_euclid(16).unsigned_abs() as usize;
                let i = (local(at[1]) * 16 + local(at[2])) * 16 + local(at[0]);
                let read = palette[usize::from(indices[i])].clone();
                let refined = says.of(read.clone(), at);
                if refined != read {
                    let p = palette.iter().position(|s| *s == refined).unwrap_or_else(|| {
                        palette.push(refined);
                        unsaid_of.push(false);
                        palette.len() - 1
                    });
                    indices[i] = u16::try_from(p).unwrap_or(u16::MAX);
                }
            }
            let biomes = java_biomes(data.as_ref(), i32::from(sy) - lowest);
            out.push(JavaSection { y: i32::from(sy), palette, indices, biomes, unsaid: unsaid_of });
        }
        Ok(Some(out))
    }

    /// The chunk's block entities by position, for the blocks whose Java
    /// state they keep part of.
    pub(crate) fn state_entities(&self, dimension: Dimension, cx: i32, cz: i32) -> Result<Vec<Placed>> {
        let Some(BlockEntities { entities, .. }) = self.block_entities(dimension, cx, cz)? else {
            return Ok(Vec::new());
        };
        let mut all = placed(entities);
        // Older versions wrote a double chest's other half into one of its two alone.
        let is_chest = |e: &Compound| e.get_str("id").is_some_and(|id| id.ends_with("Chest"));
        let alone = |all: &[Placed]| -> Vec<usize> {
            let one = |(_, e): &Placed| is_chest(e) && !e.contains_key("pairx");
            (0..all.len()).filter(|i| one(&all[*i])).collect()
        };
        let points_at = |(p, e): &Placed, at: [i32; 3]| {
            let near = p[1] == at[1] && (p[0] - at[0]).abs() + (p[2] - at[2]).abs() == 1;
            let pair = [e.get_i64("pairx"), e.get_i64("pairz")];
            near && is_chest(e) && pair == [Some(i64::from(at[0])), Some(i64::from(at[2]))]
        };
        let mut beside: std::collections::HashMap<(i32, i32), Vec<Placed>> = std::collections::HashMap::new();
        for i in alone(&all) {
            let at = all[i].0;
            let mut other = all.iter().find(|o| points_at(o, at)).map(|(p, _)| *p);
            for (dx, dz) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                let chunk = ((at[0] + dx).div_euclid(16), (at[2] + dz).div_euclid(16));
                if other.is_some() || chunk == (cx, cz) {
                    continue;
                }
                if let std::collections::hash_map::Entry::Vacant(e) = beside.entry(chunk) {
                    let found = self.block_entities(dimension, chunk.0, chunk.1)?;
                    e.insert(found.map(|b| placed(b.entities)).unwrap_or_default());
                }
                other = beside[&chunk].iter().find(|o| points_at(o, at)).map(|(p, _)| *p);
            }
            if let Some([x, _, z]) = other {
                all[i].1.insert("pairx", Tag::Int(x));
                all[i].1.insert("pairz", Tag::Int(z));
            }
        }
        Ok(all)
    }

    /// The Java state a block of the world reads as, its block entity
    /// included; `None` where its chunk does not exist.
    pub fn java_block_at(&self, dimension: Dimension, at: [i32; 3]) -> Result<Option<BlockState>> {
        let Some(layers) = self.blocks_at(dimension, at)? else { return Ok(None) };
        let read =
            layers.first().map_or_else(|| BlockState::new("minecraft:air"), |f| java_at(f, layers.get(1)));
        let entities = self.state_entities(dimension, at[0].div_euclid(16), at[2].div_euclid(16))?;
        if let Some((_, e)) = entities.iter().find(|(p, _)| *p == at) {
            return Ok(Some(crate::block_data::java_with_entity(read, e, at)));
        }
        let heads = crate::block_data::sticky_heads(&entities);
        let here = heads.into_iter().filter(|(p, _)| *p == at);
        Ok(Some(here.fold(read, |read, (_, facing)| crate::block_data::sticky_head(read, facing))))
    }

    /// A chunk as a Java chunk's NBT document ([`JAVA_DOCUMENT_VERSION`]),
    /// so Java tools and the stage can work on it; `None` where the chunk
    /// does not exist. Every section of the dimension is there, a sub-chunk
    /// the world does not store as air. Each Bedrock block entity rides
    /// along unchanged, wrapped as a Java block entity of its position
    /// ([`BEDROCK_BLOCK_ENTITY`], the Bedrock data under `bedrock`), so a
    /// copy or a move takes it with its block.
    pub fn java_chunk_document(&self, dimension: Dimension, cx: i32, cz: i32) -> Result<Option<NamedTag>> {
        let Some(stored) = self.java_sections(dimension, cx, cz)? else { return Ok(None) };
        let data: Option<Data3d> = self.data_3d(dimension, cx, cz)?;
        let (low, high) = (i32::from(lowest_sub_chunk(dimension)), i32::from(highest_sub_chunk(dimension)));
        let mut sections = Vec::new();
        for sy in low..=high {
            let section = match stored.iter().find(|s| s.y == sy) {
                Some(s) => s.clone(),
                None => JavaSection {
                    y: sy,
                    palette: vec![BlockState::new("minecraft:air")],
                    indices: vec![0; storage::VOLUME],
                    biomes: java_biomes(data.as_ref(), sy - low),
                    unsaid: vec![false],
                },
            };
            sections.push(Tag::Compound(section_nbt(&section)?));
        }
        let mut entities = Vec::new();
        if let Some(BlockEntities { entities: list, .. }) = self.block_entities(dimension, cx, cz)? {
            for (entity, _) in list {
                let (Some(c), Some([x, y, z])) = (entity.tag.as_compound(), position_of(&entity)) else {
                    continue;
                };
                let mut wrapped = Compound::new();
                wrapped.insert("id", Tag::String(BEDROCK_BLOCK_ENTITY.into()));
                for (k, v) in [("x", x), ("y", y), ("z", z)] {
                    wrapped.insert(k, Tag::Int(i32::try_from(v).unwrap_or(0)));
                }
                wrapped.insert("bedrock", Tag::Compound(c.clone()));
                entities.push(Tag::Compound(wrapped));
            }
        }
        let mut root = Compound::new();
        root.insert("DataVersion", Tag::Int(JAVA_DOCUMENT_VERSION));
        root.insert("xPos", Tag::Int(cx));
        root.insert("zPos", Tag::Int(cz));
        root.insert("yPos", Tag::Int(low));
        root.insert("Status", Tag::String("minecraft:full".into()));
        // As a Java chunk says that the game has its land below y 0 still to make.
        if low < 0 && self.is_shallow(dimension, cx, cz) {
            let mut rest = Compound::new();
            rest.insert("target_status", Tag::String("minecraft:full".into()));
            root.insert("below_zero_retrogen", Tag::Compound(rest));
        }
        root.insert("sections", Tag::List(list_of(sections)?));
        root.insert("block_entities", Tag::List(list_of(entities)?));
        root.insert("Heightmaps", Tag::Compound(Compound::new()));
        Ok(Some(NamedTag::new(Tag::Compound(root))))
    }

    /// Every chunk of a dimension, as chunk coordinates.
    pub fn chunk_positions(&self, dimension: Dimension) -> Vec<(i32, i32)> {
        self.db
            .keys()
            .filter_map(ChunkKey::parse)
            .filter(|k| k.dimension == dimension && k.marks_generated_chunk())
            .map(|k| (k.x, k.z))
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect()
    }
}

/// The data version of the Java chunk documents Bedrock chunks are read as.
pub const JAVA_DOCUMENT_VERSION: i32 = cubit_registry::bedrock::JAVA_DATA_VERSION;

/// The id of a Bedrock block entity carried in a Java chunk document; its
/// Bedrock data is under `bedrock`.
pub const BEDROCK_BLOCK_ENTITY: &str = "cubit:bedrock_block_entity";

fn list_of(items: Vec<Tag>) -> Result<List> {
    List::from_items(items)
        .map_err(|e| Error::Corrupt { what: "a Java chunk document".to_owned(), reason: e.to_string() })
}

/// A sub-chunk's biomes as Java keeps them since 26.4: names, and an index
/// for each block; `sub` counts from the dimension's lowest sub-chunk.
/// `None` without a `Data3D` record.
fn java_biomes(data: Option<&Data3d>, sub: i32) -> Option<(Vec<String>, Vec<u16>)> {
    let d = data?;
    let sub = usize::try_from(sub).ok()?;
    let values = d.biome_values(sub)?;
    let mut names: Vec<String> = Vec::new();
    let mut slots: Vec<(u32, u16)> = Vec::new();
    let mut indices = Vec::with_capacity(storage::VOLUME);
    for i in 0..storage::VOLUME {
        let id = *values.get(storage::index(i % 16, i / 256, i / 16 % 16))?;
        let slot = slots.iter().find(|(of, _)| *of == id).map(|(_, slot)| *slot).unwrap_or_else(|| {
            let name = cubit_registry::bedrock::java_biome(id).unwrap_or("minecraft:plains");
            let at = names.iter().position(|n| n == name).unwrap_or_else(|| {
                names.push(name.to_owned());
                names.len() - 1
            });
            let slot = u16::try_from(at).unwrap_or(0);
            slots.push((id, slot));
            slot
        });
        indices.push(slot);
    }
    Some((names, indices))
}

/// A section as the game writes it since 26.4: `Y`, `block_states` and
/// `biomes`, each a palette with its indices packed into longs (blocks at
/// least 4 bits, none for a palette of one), plains where no biome is known;
/// each block state as the game stores it at [`JAVA_DOCUMENT_VERSION`]
/// ([`cubit_registry::for_storage`]: since 26.3 a default state by its id
/// alone), so a block placed in it compares as the game's own would.
fn section_nbt(section: &JavaSection) -> Result<Compound> {
    use cubit_chunk::packed::{Packing, bits_for, pack};
    let bad = |e: cubit_chunk::ChunkError| Error::Corrupt {
        what: format!("section {}", section.y),
        reason: e.to_string(),
    };
    let container = |palette: Vec<Tag>, indices: &[u16], bits: u32| -> Result<Compound> {
        let mut c = Compound::new();
        c.insert("palette", Tag::List(list_of(palette)?));
        if bits > 0 {
            c.insert("data", Tag::LongArray(pack(indices, bits, Packing::Aligned).map_err(bad)?));
        }
        Ok(c)
    };
    let states = section
        .palette
        .iter()
        .map(|b| {
            // As the game stores it at the document's version: a default state by its id alone.
            let b = &cubit_registry::for_storage(b, JAVA_DOCUMENT_VERSION);
            let mut c = Compound::new();
            c.insert("Name", Tag::String(b.name.as_str().into()));
            if !b.properties.is_empty() {
                let mut props = Compound::new();
                for (k, v) in &b.properties {
                    props.insert(k.as_str(), Tag::String(v.as_str().into()));
                }
                c.insert("Properties", Tag::Compound(props));
            }
            Tag::Compound(c)
        })
        .collect();
    let n = section.palette.len();
    let block_bits = if n == 1 { 0 } else { bits_for(n).max(4) };
    let (names, cells) = section
        .biomes
        .clone()
        .unwrap_or_else(|| (vec!["minecraft:plains".to_owned()], vec![0; storage::VOLUME]));
    let biome_bits = bits_for(names.len());
    let mut out = Compound::new();
    out.insert("Y", Tag::Byte(i8::try_from(section.y).unwrap_or(0)));
    out.insert("block_states", Tag::Compound(container(states, &section.indices, block_bits)?));
    out.insert(
        "biomes",
        Tag::Compound(container(
            names.into_iter().map(|n| Tag::String(n.as_str().into())).collect(),
            &cells,
            biome_bits,
        )?),
    );
    Ok(out)
}
