//! Chunk data: every tag the game keeps of one chunk, to see and change as
//! it is stored. The game keeps a chunk in up to three places: its blocks
//! and land (`region/`), its entities since 1.17 (`entities/`) and, since
//! 1.14, its points of interest (`poi/`).
//!
//! Changes to tags are those of [`crate::raw_data`] with its rules on paths
//! and order. Some tags are fixed: where the chunk is, its version and how
//! its sections are laid out, as a change to one of them makes a chunk the
//! game drops or misreads. The blocks and biomes of a section are packed
//! numbers; they are told as kinds with their counts and changed by
//! [`ChunkEdit::ReplaceBlock`] and [`ChunkEdit::ReplaceBiome`], after the
//! changes to tags. A chunk must still read as one once changed. Bedrock's
//! chunks are told in [`crate::bedrock_chunk`].

use std::collections::BTreeMap;

use cubit_chunk::{BlockState, Chunk};
use cubit_datafix::numeric::Era;
use cubit_nbt::{NamedTag, Tag};

use crate::raw_data::{Known, RawEdit, RawNode, apply_raw_to, raw_tree};
use crate::world_data::data_error;
use crate::{Error, Result};

/// One of the places a chunk is kept in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Part {
    Blocks,
    Entities,
    Poi,
}

impl Part {
    pub const ALL: [Self; 3] = [Self::Blocks, Self::Entities, Self::Poi];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Blocks => "blocks",
            Self::Entities => "entities",
            Self::Poi => "poi",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.name() == name)
    }
}

/// A change to a chunk's data.
#[derive(Clone, Debug, PartialEq)]
pub enum ChunkEdit {
    /// To a part's tags; the edit's `file` is not looked at.
    Raw(Part, RawEdit),
    /// Every block of one state in a section becomes another, as a fill leaves them.
    ReplaceBlock { section: i32, from: BlockState, to: BlockState },
    /// Every cell of one biome in a section (1.18 on) becomes another.
    ReplaceBiome { section: i32, from: String, to: String },
}

/// What one section holds, most first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SectionKinds {
    /// Its height in sections: blocks from `y * 16` up.
    pub y: i32,
    pub blocks: Vec<(BlockState, u32)>,
    /// By name, in 4 x 4 x 4 cells (since 26.4 by block); none before 1.18, where the chunk keeps numbers.
    pub biomes: Vec<(String, u32)>,
}

/// One part as stored, or with the edits staged.
#[derive(Clone, Debug)]
pub struct PartData {
    pub part: Part,
    pub tree: RawNode,
    /// Compressed, as a region file holds it.
    pub bytes: u64,
}

/// A chunk's data.
#[derive(Clone, Debug)]
pub struct ChunkData {
    pub parts: Vec<PartData>,
    pub sections: Vec<SectionKinds>,
    /// Why its blocks cannot be read, where they cannot: its tags are still shown.
    pub damage: Option<String>,
    /// Lowest and highest surface block, where the chunk keeps its height map.
    pub surface: Option<(i32, i32)>,
    pub data_version: Option<i32>,
    /// Of a Bedrock chunk: what the game keeps of it for itself, shown only,
    /// its size, and the number of the chunk's form.
    pub records: Option<(RawNode, u64)>,
    pub form: Option<i64>,
}

/// What a tag is to this page; `None` for one changed like any other.
fn role(part: Part, path: &[String]) -> Option<Known> {
    let names: Vec<&str> = path.iter().map(String::as_str).collect();
    match part {
        Part::Entities => matches!(names[..], ["DataVersion" | "Position"]).then_some(Known::Fixed),
        Part::Poi => matches!(names[..], ["DataVersion"]).then_some(Known::Fixed),
        Part::Blocks => {
            // Before 1.18 all but the version is in `Level`.
            let (names, levelled) = match names[..] {
                ["Level"] => return Some(Known::Fixed),
                ["Level", ref rest @ ..] => (rest, true),
                ref all => (all, false),
            };
            match *names {
                ["DataVersion"] if !levelled => Some(Known::Fixed),
                ["xPos" | "zPos" | "yPos" | "sections" | "Sections"] => Some(Known::Fixed),
                ["sections" | "Sections", _] | ["sections" | "Sections", _, "Y"] => Some(Known::Fixed),
                ["sections", _, "block_states"] => Some(Known::Blocks),
                ["Sections", _, "Palette" | "BlockStates"] => Some(Known::Blocks),
                // Before 1.13, by number.
                ["Sections", _, "Blocks" | "Data" | "Add"] => Some(Known::Blocks),
                ["sections", _, "biomes"] => Some(Known::Biomes),
                _ => None,
            }
        }
    }
}

/// Why a tag's change is refused, or `Ok`.
fn allowed(part: Part, edit: &RawEdit) -> Result<()> {
    let path = edit.path();
    let refused = |what: &[String]| {
        Err(data_error(format!(
            "{} is fixed: the game would not read the chunk as it is now",
            if what.is_empty() { "the chunk itself".to_owned() } else { what.join(" > ") }
        )))
    };
    // Nothing inside packed blocks and biomes is changed as a tag.
    if let Some(n) =
        (1..=path.len()).find(|&n| matches!(role(part, &path[..n]), Some(Known::Blocks | Known::Biomes)))
    {
        return Err(data_error(format!("{} is packed: replace its kinds instead", path[..n].join(" > "))));
    }
    match edit {
        RawEdit::Set { .. } | RawEdit::Remove { .. } => {
            if path.is_empty() || role(part, path) == Some(Known::Fixed) {
                return refused(path);
            }
        }
        RawEdit::Add { key, .. } => {
            // No new section, and no tag that would be a fixed one.
            let list = matches!(path.last().map(String::as_str), Some("sections" | "Sections"))
                && role(part, path).is_some();
            let mut named = path.to_vec();
            named.extend(key.clone());
            if list || (key.is_some() && role(part, &named).is_some()) {
                return refused(&named);
            }
        }
    }
    Ok(())
}

fn mark(part: Part, path: &mut Vec<String>, node: &mut RawNode) {
    node.known = role(part, path);
    for child in &mut node.children {
        path.push(child.name.clone());
        mark(part, path, child);
        path.pop();
    }
}

/// A part's tags, the fixed and the packed ones marked.
pub(crate) fn tree(part: Part, doc: &NamedTag) -> RawNode {
    let mut tree = raw_tree(&doc.tag);
    mark(part, &mut Vec::new(), &mut tree);
    tree
}

/// The kinds of block and biome in each section that holds blocks, from the lowest up.
pub(crate) fn sections(chunk: &Chunk) -> Vec<SectionKinds> {
    fn counted<T: Clone>(palette: &[T], indices: &[u16]) -> Vec<(T, u32)> {
        let mut counts = vec![0u32; palette.len()];
        for &i in indices {
            if let Some(n) = counts.get_mut(usize::from(i)) {
                *n += 1;
            }
        }
        let mut out: Vec<(T, u32)> = palette.iter().cloned().zip(counts).filter(|(_, n)| *n > 0).collect();
        out.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        out
    }
    let mut out: Vec<SectionKinds> = chunk
        .sections()
        .iter()
        .filter(|s| s.blocks.is_some())
        .map(|s| SectionKinds {
            y: s.y,
            blocks: s.blocks.as_ref().map(|b| counted(b.palette(), b.indices())).unwrap_or_default(),
            biomes: s.biomes.as_ref().map(|b| counted(b.palette(), b.indices())).unwrap_or_default(),
        })
        .collect();
    out.sort_by_key(|s| s.y);
    out
}

/// The lowest and the highest surface block, from the chunk's own height map.
pub(crate) fn surface(chunk: &Chunk) -> Option<(i32, i32)> {
    let lowest = chunk.sections().iter().filter(|s| s.blocks.is_some()).map(|s| s.y).min()?;
    let floor = if chunk.layout() == cubit_chunk::Layout::Flat { lowest * 16 } else { 0 };
    let map = chunk.heightmap("WORLD_SURFACE")?;
    let heights = || map.values().iter().map(|v| floor + i32::from(*v) - 1);
    Some((heights().min()?, heights().max()?))
}

/// The parts changed, and what a chunk's new blocks ask of its neighbours.
#[derive(Default, Debug)]
pub(crate) struct Changed {
    pub docs: BTreeMap<Part, NamedTag>,
    pub blocks: u64,
    pub biomes: u64,
    /// Blocks in other chunks beside changed ones, for the game to fit.
    pub outside: Vec<[i32; 3]>,
}

/// Makes `edits` to a chunk's parts; `at` is where the chunk is.
pub(crate) fn apply(
    mut docs: BTreeMap<Part, NamedTag>,
    edits: &[ChunkEdit],
    at: (i32, i32),
) -> Result<Changed> {
    let before = docs.clone();
    let mut changed = Changed::default();
    for part in Part::ALL {
        let raw: Vec<RawEdit> = edits
            .iter()
            .filter_map(|e| match e {
                ChunkEdit::Raw(p, e) if *p == part => Some(e.clone()),
                _ => None,
            })
            .collect();
        if raw.is_empty() {
            continue;
        }
        for e in &raw {
            allowed(part, e)?;
        }
        let doc = docs
            .get_mut(&part)
            .ok_or_else(|| data_error(format!("the game keeps no {} of this chunk", part.name())))?;
        apply_raw_to(&mut doc.tag, &raw)?;
    }
    let wrong = |e: cubit_chunk::ChunkError| Error::Edit {
        reason: format!("the chunk would not read any more: {e}"),
    };
    for doc in docs.values() {
        lists_hold_compounds(doc)?;
    }
    let replaces = edits.iter().any(|e| !matches!(e, ChunkEdit::Raw(..)));
    if let Some(doc) = docs.get(&Part::Blocks)
        && (replaces || before.get(&Part::Blocks) != Some(doc))
    {
        let mut chunk = Chunk::from_nbt(doc.clone()).map_err(wrong)?;
        if chunk.position() != at {
            return Err(data_error("a chunk stays where it is"));
        }
        for e in edits {
            match e {
                ChunkEdit::Raw(..) => {}
                ChunkEdit::ReplaceBlock { section, from, to } => {
                    replace_block(&mut chunk, at, *section, from, to, &mut changed)?;
                }
                ChunkEdit::ReplaceBiome { section, from, to } => {
                    let biomes = chunk
                        .section_mut(*section)
                        .and_then(|s| s.biomes.as_mut())
                        .ok_or_else(|| data_error(format!("section {section} keeps no biomes by name")))?;
                    for i in 0..biomes.len() {
                        if biomes.get(i) == from {
                            biomes.set(i, to.clone());
                            changed.biomes += 1;
                        }
                    }
                }
            }
        }
        if replaces {
            let doc = chunk.to_nbt(cubit_chunk::Encode::Changed).map_err(wrong)?;
            docs.insert(Part::Blocks, doc);
        }
    }
    if let Some(doc) = docs.get(&Part::Entities)
        && before.get(&Part::Entities) != Some(doc)
    {
        let entities = cubit_chunk::EntityChunk::from_nbt(doc.clone()).map_err(wrong)?;
        if entities.position() != at {
            return Err(data_error("a chunk stays where it is"));
        }
    }
    if let Some(doc) = docs.get(&Part::Poi)
        && !doc
            .tag
            .as_compound()
            .is_some_and(|c| c.get("Sections").is_none_or(|s| matches!(s, Tag::Compound(_))))
    {
        return Err(data_error("points of interest keep their Sections, a compound"));
    }
    changed.docs = docs.into_iter().filter(|(part, doc)| before.get(part) != Some(doc)).collect();
    Ok(changed)
}

/// [`apply`] for a chunk of before 1.13 as its world stores it (`old`): its
/// tags are changed in that form, its blocks by their names since. The
/// document made is the stage's ([`crate::old_world::with_stored`]).
pub(crate) fn apply_old(old: &NamedTag, edits: &[ChunkEdit], at: (i32, i32), era: Era) -> Result<Changed> {
    let mut new = old.clone();
    let mut raw: Vec<RawEdit> = Vec::new();
    for e in edits {
        match e {
            ChunkEdit::Raw(part @ Part::Blocks, e) => {
                allowed(*part, e)?;
                raw.push(e.clone());
            }
            ChunkEdit::Raw(part, _) => {
                return Err(data_error(format!("the game keeps no {} of this chunk", part.name())));
            }
            ChunkEdit::ReplaceBlock { to, .. } => {
                let whole = cubit_registry::complete(to, cubit_datafix::legacy::FLATTENED);
                if era.number(&whole).is_none() {
                    return Err(data_error(format!("Minecraft {} has no {}", era.name(), to.name)));
                }
            }
            ChunkEdit::ReplaceBiome { .. } => {
                return Err(data_error("a chunk of before 1.13 keeps its biomes by column, not by section"));
            }
        }
    }
    apply_raw_to(&mut new.tag, &raw)?;
    lists_hold_compounds(&new)?;
    let wrong = |e: cubit_chunk::ChunkError| Error::Edit {
        reason: format!("the chunk would not read any more: {e}"),
    };
    let mut chunk = cubit_datafix::legacy::readable_chunk(new.clone()).map_err(wrong)?.for_staging();
    if chunk.position() != at {
        return Err(data_error("a chunk stays where it is"));
    }
    let mut changed = Changed::default();
    for e in edits {
        if let ChunkEdit::ReplaceBlock { section, from, to } = e {
            replace_block(&mut chunk, at, *section, from, to, &mut changed)?;
        }
    }
    if new != *old || changed.blocks > 0 {
        let flat = chunk.to_nbt(cubit_chunk::Encode::Changed).map_err(wrong)?;
        changed.docs.insert(Part::Blocks, crate::old_world::with_stored(flat, &new));
    }
    Ok(changed)
}

/// The game drops a chunk whose objects are no compounds, which the block
/// reader does not look at.
fn lists_hold_compounds(doc: &NamedTag) -> Result<()> {
    let Some(root) = doc.tag.as_compound() else { return Err(data_error("a chunk is a compound")) };
    for level in [Some(root), root.get_compound("Level")].into_iter().flatten() {
        for key in ["block_entities", "TileEntities", "Entities"] {
            let fine = match level.get(key) {
                None => true,
                Some(Tag::List(l)) => l.iter().all(|t| t.as_compound().is_some()),
                Some(_) => false,
            };
            if !fine {
                return Err(data_error(format!("{key} is a list of compounds")));
            }
        }
    }
    Ok(())
}

fn replace_block(
    chunk: &mut Chunk,
    (cx, cz): (i32, i32),
    section: i32,
    from: &BlockState,
    to: &BlockState,
    changed: &mut Changed,
) -> Result<()> {
    let same = |a: &BlockState| {
        a.name == from.name
            && a.properties.len() == from.properties.len()
            && from.properties.iter().all(|(k, v)| a.property(k) == Some(v))
    };
    let places: Vec<[i32; 3]> = {
        let blocks = chunk
            .section(section)
            .and_then(|s| s.blocks.as_ref())
            .ok_or_else(|| data_error(format!("there are no blocks in section {section}")))?;
        let wanted: Vec<bool> = blocks.palette().iter().map(same).collect();
        (0i32..)
            .zip(blocks.indices())
            .filter(|(_, i)| wanted[usize::from(**i)])
            .map(|(n, _)| [cx * 16 + (n & 15), section * 16 + (n >> 8), cz * 16 + ((n >> 4) & 15)])
            .collect()
    };
    if places.is_empty() {
        return Err(data_error(format!("there is no {from} in section {section} any more")));
    }
    // Properties not given take their default; one the block lacks would be written as it is.
    if let Some(problem) = cubit_registry::state_problem(chunk.data_version(), to) {
        return Err(data_error(problem));
    }
    let placed = crate::place::place_in_chunk(chunk, places.into_iter().map(|p| (p, to)))?;
    changed.blocks += placed.changed as u64;
    changed.outside.extend(placed.outside);
    Ok(())
}
