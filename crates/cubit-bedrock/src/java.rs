//! A Bedrock chunk read as Java sections, for the 3D view and the tools
//! that work on Java block states.
//!
//! Each sub-chunk's first layer is translated state by state
//! ([`cubit_registry::bedrock::java_state`]) and its indices reordered from
//! Bedrock's `(x * 16 + z) * 16 + y` to Java's `(y * 16 + z) * 16 + x`. Water
//! in the second layer makes the block waterlogged, where the Java block can
//! be. Biomes are sampled into Java's 4 x 4 x 4 cells at each cell's lowest
//! corner, numbers read as Java biomes. A block Java does not have keeps its
//! Bedrock name, as an unknown block.

use cubit_chunk::BlockState;
use cubit_nbt::{NamedTag, Tag};

use crate::data_3d::Data3d;
use crate::key::{ChunkKey, Dimension, tag};
use crate::storage;
use crate::world::{Result, World, lowest_sub_chunk};

/// One Java section of a translated chunk.
#[derive(Clone, Debug)]
pub struct JavaSection {
    pub y: i32,
    pub palette: Vec<BlockState>,
    /// Java order: `(y * 16 + z) * 16 + x`.
    pub indices: Vec<u16>,
    /// Biome names and the 64 cells' indices, `(y * 4 + z) * 4 + x`.
    pub biomes: Option<(Vec<String>, Vec<u16>)>,
}

/// A Bedrock state's name and properties as text, bytes as 0 and 1, as the
/// translation tables key them.
pub fn state_parts(state: &NamedTag) -> (String, Vec<(String, String)>) {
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

impl World {
    /// A chunk's sub-chunks as Java sections, lowest first, with its biomes;
    /// `None` where the chunk does not exist.
    pub fn java_sections(&self, dimension: Dimension, cx: i32, cz: i32) -> Result<Option<Vec<JavaSection>>> {
        let has = |t| self.db.contains(&ChunkKey::new(dimension, cx, cz, t).to_bytes());
        if !has(tag::VERSION) && !has(tag::LEGACY_VERSION) {
            return Ok(None);
        }
        let data: Option<Data3d> = self.data_3d(dimension, cx, cz)?;
        let lowest = i32::from(lowest_sub_chunk(dimension));
        let mut out = Vec::new();
        for sy in -64i8..=63 {
            let Some(sub) = self.sub_chunk(dimension, cx, cz, sy)? else { continue };
            let Some(first) = sub.layers.first() else { continue };
            let water = sub.layers.get(1);
            // Java palette entries by (first layer index, waterlogged).
            let mut palette: Vec<BlockState> = Vec::new();
            let mut seen: std::collections::HashMap<(u16, bool), u16> = std::collections::HashMap::new();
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
                            palette.push(if logged { waterlogged(state) } else { state });
                            u16::try_from(palette.len() - 1).unwrap_or(u16::MAX)
                        });
                        indices[(y * 16 + z) * 16 + x] = p;
                    }
                }
            }
            let biomes = data.as_ref().and_then(|d| {
                let sub = usize::try_from(i32::from(sy) - lowest).ok()?;
                let mut names: Vec<String> = Vec::new();
                let mut cells = vec![0u16; 64];
                for cy in 0..4 {
                    for cz2 in 0..4 {
                        for cx2 in 0..4 {
                            let id = d.biome(sub, cx2 * 4, cy * 4, cz2 * 4)?;
                            let name = cubit_registry::bedrock::java_biome(id)
                                .unwrap_or("minecraft:plains")
                                .to_owned();
                            let at = names.iter().position(|n| *n == name).unwrap_or_else(|| {
                                names.push(name);
                                names.len() - 1
                            });
                            cells[(cy * 4 + cz2) * 4 + cx2] = u16::try_from(at).unwrap_or(0);
                        }
                    }
                }
                Some((names, cells))
            });
            out.push(JavaSection { y: i32::from(sy), palette, indices, biomes });
        }
        Ok(Some(out))
    }

    /// Every chunk of a dimension, as chunk coordinates.
    pub fn chunk_positions(&self, dimension: Dimension) -> Vec<(i32, i32)> {
        self.db
            .keys()
            .filter_map(ChunkKey::parse)
            .filter(|k| k.dimension == dimension && k.marks_generated_chunk())
            .map(|k| (k.x, k.z))
            .collect()
    }
}
