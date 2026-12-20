//! Chunk data of a Bedrock chunk: what [`crate::chunk_data`] is to a Java
//! one. Bedrock keeps a chunk as records of the world's database. Three
//! kinds of data are told apart here:
//!
//! - the block entities and the entities, each as the game stores it, with
//!   the edits staged: the stage carries them unchanged in its Java
//!   documents ([`cubit_bedrock::BEDROCK_BLOCK_ENTITY`],
//!   [`cubit_bedrock::BEDROCK_ENTITY`]), and a change to a tag goes back
//!   into the one it is of;
//! - the sections' kinds of block and biome, as the Java ones they are read
//!   as, replaced as in a Java chunk;
//! - the other records (versions, waiting ticks, heights, how the blocks are
//!   packed), from the world as it is: shown only, as the game keeps them
//!   for itself.
//!
//! Where a thing is, its identity and whom it names (what it rides, leads
//! or belongs to) stay as they are: a move, a copy and Inspect change those.

use std::collections::BTreeMap;

use cubit_bedrock::{BEDROCK_BLOCK_ENTITY, BEDROCK_ENTITY, ChunkKey, World, tag};
use cubit_nbt::{Compound, Flavor, List, NamedTag, Tag, TagKind};

use crate::Result;
use crate::chunk_data::{Changed, ChunkEdit, Part};
use crate::raw_data::{Known, RawEdit, RawNode, apply_raw_to, raw_tree};
use crate::world_data::data_error;

/// The tag that says which of the chunk's things an item of the list is, while edits are made.
const PLACE: &str = "cubit:place";

/// The list a part's things are shown under, and where the stage's document has them.
fn lists(part: Part) -> Option<(&'static str, &'static str, &'static str)> {
    match part {
        Part::Blocks => Some(("BlockEntities", "block_entities", BEDROCK_BLOCK_ENTITY)),
        Part::Entities => Some(("Entities", "Entities", BEDROCK_ENTITY)),
        Part::Poi => None,
    }
}

/// The things a part's document carries: each wrapper's place in the list, and its Bedrock data as it is now.
fn carried(part: Part, doc: &NamedTag) -> Vec<(usize, Compound)> {
    let Some((_, list, id)) = lists(part) else { return Vec::new() };
    let items = doc.tag.as_compound().and_then(|c| c.get_list(list)).map(List::items).unwrap_or_default();
    let wrappers = items.iter().enumerate().filter_map(|(i, t)| Some((i, t.as_compound()?)));
    wrappers
        .filter(|(_, w)| w.get_str("id") == Some(id))
        .filter_map(|(i, w)| {
            let record = match part {
                Part::Entities => cubit_bedrock::entity_edit::record_in_place(w)?,
                _ => {
                    let mut c = w.get_compound("bedrock")?.clone();
                    for key in ["x", "y", "z"] {
                        c.insert(key, w.get(key)?.clone());
                    }
                    c
                }
            };
            Some((i, record))
        })
        .collect()
}

fn list_of(items: Vec<Compound>) -> Result<Tag> {
    if items.is_empty() {
        return Ok(Tag::List(List::empty(TagKind::Compound)));
    }
    let items = items.into_iter().map(Tag::Compound).collect();
    List::from_items(items).map(Tag::List).map_err(|e| data_error(e.to_string()))
}

/// What a tag is to the page; `None` for one changed like any other.
fn role(part: Part, path: &[String]) -> Option<Known> {
    let names: Vec<&str> = path.iter().map(String::as_str).collect();
    let fixed = match (part, &names[..]) {
        (_, [] | [_]) | (Part::Blocks, [_, _, "x" | "y" | "z"]) => true,
        (Part::Entities, [_, _, key]) => {
            matches!(*key, "UniqueID" | "LinksTag" | "LeasherID" | "OwnerNew" | "internalComponents")
        }
        _ => false,
    };
    fixed.then_some(Known::Fixed)
}

fn mark(part: Part, path: &mut Vec<String>, node: &mut RawNode) {
    node.known = role(part, path);
    for child in &mut node.children {
        path.push(child.name.clone());
        mark(part, path, child);
        path.pop();
    }
}

/// A part's things as the game stores them, the fixed tags marked.
pub(crate) fn tree(part: Part, doc: &NamedTag) -> Result<RawNode> {
    let Some((name, ..)) = lists(part) else { return Ok(raw_tree(&Tag::Compound(Compound::new()))) };
    let mut root = Compound::new();
    root.insert(name, list_of(carried(part, doc).into_iter().map(|(_, c)| c).collect())?);
    let mut tree = raw_tree(&Tag::Compound(root));
    mark(part, &mut Vec::new(), &mut tree);
    Ok(tree)
}

/// Makes the changes to tags of one part, and gives the document with them.
fn with_tags(part: Part, doc: &NamedTag, edits: &[RawEdit], at: (i32, i32)) -> Result<NamedTag> {
    let Some((name, list, _)) = lists(part) else {
        return Err(data_error("Bedrock keeps no points of interest with a chunk"));
    };
    for e in edits {
        let (path, adding) = (e.path(), matches!(e, RawEdit::Add { .. }));
        let mut named = path.to_vec();
        if let RawEdit::Add { key, .. } = e {
            named.extend(key.clone());
        }
        // Into the list itself nothing is put: a placed block or a copy brings its own.
        if (adding && path.len() < 2) || role(part, &named).is_some() {
            return Err(data_error(format!("{} stays as it is", named.join(" > "))));
        }
    }
    let mut things = carried(part, doc);
    let before: BTreeMap<usize, Compound> = things.iter().cloned().collect();
    for (i, c) in &mut things {
        c.insert(PLACE, Tag::Int(i32::try_from(*i).unwrap_or(i32::MAX)));
    }
    let mut root = Compound::new();
    root.insert(name, list_of(things.into_iter().map(|(_, c)| c).collect())?);
    let mut root = Tag::Compound(root);
    apply_raw_to(&mut root, edits)?;
    let now = root.as_compound().and_then(|c| c.get_list(name)).map(List::items).unwrap_or_default();
    let mut after: BTreeMap<usize, Compound> = BTreeMap::new();
    for t in now {
        let Some(mut c) = t.as_compound().cloned() else {
            return Err(data_error(format!("{name} is a list of compounds")));
        };
        let place = c.remove(PLACE).and_then(|p| p.as_i64()).and_then(|p| usize::try_from(p).ok());
        let place = place.ok_or_else(|| data_error("a whole one is replaced by a copy, not as a tag"))?;
        after.insert(place, c);
    }

    let mut out = doc.clone();
    let root = out.tag.as_compound_mut().ok_or_else(|| data_error("a chunk is a compound"))?;
    let stored = root.get_list(list).map(List::items).unwrap_or_default();
    let mut kept = Vec::with_capacity(stored.len());
    for (i, t) in stored.iter().enumerate() {
        let Some(mut w) = t.as_compound().cloned() else { continue };
        if let Some(was) = before.get(&i) {
            let Some(c) = after.remove(&i) else { continue };
            if c != *was {
                w = rewrapped(part, w, c, at)?;
            }
        }
        kept.push(w);
    }
    let kept = list_of(kept)?;
    root.insert(list, kept);
    Ok(out)
}

/// The wrapper of a thing whose Bedrock data was changed to `c`.
fn rewrapped(part: Part, mut wrapper: Compound, c: Compound, (cx, cz): (i32, i32)) -> Result<Compound> {
    if part == Part::Entities {
        let place = cubit_bedrock::entity_edit::place_of_record(&c)
            .ok_or_else(|| data_error("an entity keeps its Pos, three numbers"))?;
        #[allow(clippy::cast_possible_truncation)] // Within the world's border.
        let chunk = |v: f64| (v / 16.0).floor() as i32;
        if (chunk(place.0[0]), chunk(place.0[2])) != (cx, cz) {
            return Err(data_error("an entity stays in its chunk here; Inspect moves it anywhere"));
        }
        let doubles = |v: [f64; 3]| {
            List::from_items(v.map(Tag::Double).to_vec())
                .map(Tag::List)
                .map_err(|e| data_error(e.to_string()))
        };
        wrapper.insert("Pos", doubles(place.0)?);
        if let Some(motion) = place.1 {
            wrapper.insert("Motion", doubles(motion)?);
        }
        if let Some(turn) = c.get("Rotation") {
            wrapper.insert("Rotation", turn.clone());
        }
    }
    wrapper.insert("bedrock", Tag::Compound(c));
    Ok(wrapper)
}

/// Makes `edits` to a chunk's parts, as [`crate::chunk_data::apply`] does to a Java chunk's.
pub(crate) fn apply(docs: BTreeMap<Part, NamedTag>, edits: &[ChunkEdit], at: (i32, i32)) -> Result<Changed> {
    let mut changed_docs = docs.clone();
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
        let doc = docs
            .get(&part)
            .ok_or_else(|| data_error(format!("the game keeps no {} of this chunk", part.name())))?;
        changed_docs.insert(part, with_tags(part, doc, &raw, at)?);
    }
    // A chunk of before 1.18 has one biome for each column, whatever the height.
    let chunk = changed_docs.get(&Part::Blocks).and_then(|d| cubit_chunk::Chunk::from_nbt(d.clone()).ok());
    let columns: Option<Vec<i32>> =
        chunk.filter(cubit_chunk::Chunk::awaits_depths).map(|c| c.sections().iter().map(|s| s.y).collect());
    let replaces: Vec<ChunkEdit> = edits
        .iter()
        .flat_map(|e| match (e, &columns) {
            (ChunkEdit::Raw(..), _) => Vec::new(),
            (ChunkEdit::ReplaceBiome { from, to, .. }, Some(all)) => all
                .iter()
                .map(|y| ChunkEdit::ReplaceBiome { section: *y, from: from.clone(), to: to.clone() })
                .collect(),
            (e, _) => vec![e.clone()],
        })
        .collect();
    let mut changed = crate::chunk_data::apply(changed_docs.clone(), &replaces, at)?;
    for (part, doc) in changed_docs {
        if docs.get(&part) != Some(&doc) {
            changed.docs.entry(part).or_insert(doc);
        }
    }
    Ok(changed)
}

/// What the records of a chunk are, by their tags.
const RECORDS: [(u8, &str); 19] = [
    (tag::VERSION, "Version"),
    (tag::LEGACY_VERSION, "Version"),
    (tag::FINALIZED_STATE, "FinalizedState"),
    (tag::PENDING_TICKS, "PendingTicks"),
    (tag::RANDOM_TICKS, "RandomTicks"),
    (52, "BlockExtraData"),
    (53, "BiomeState"),
    (55, "ConversionData"),
    (56, "BorderBlocks"),
    (57, "HardcodedSpawners"),
    (59, "Checksums"),
    (60, "GenerationSeed"),
    (61, "GeneratedPreCavesAndCliffsBlending"),
    (62, "BlendingBiomeHeight"),
    (63, "MetaDataHash"),
    (64, "BlendingData"),
    (65, "ActorDigestVersion"),
    (119, "AABBVolumes"),
    (tag::LEGACY_TERRAIN, "LegacyTerrain"),
];

/// What the game keeps of a chunk for itself, and how many bytes its records
/// of block entities, entities and the rest are; `None` where the
/// world has no such chunk.
pub(crate) fn records(
    world: &World,
    dimension: cubit_bedrock::Dimension,
    (cx, cz): (i32, i32),
) -> Result<Option<(RawNode, [u64; 3])>> {
    let wrong = |e: cubit_bedrock::Error| data_error(e.to_string());
    if !world.has_chunk(dimension, cx, cz) {
        return Ok(None);
    }
    let get = |key: Vec<u8>| -> Result<Option<Vec<u8>>> {
        if world.db.contains(&key) {
            world.db.get(&key).map_err(|e| data_error(e.to_string()))
        } else {
            Ok(None)
        }
    };
    let record = |t: u8| get(ChunkKey::new(dimension, cx, cz, t).to_bytes());
    let mut bytes = [0u64; 3];
    let mut root = Compound::new();
    for (t, name) in RECORDS {
        let Some(v) = record(t)? else { continue };
        bytes[2] += v.len() as u64;
        let value = match (t, v.as_slice()) {
            (_, [one]) => Tag::Byte(one.cast_signed()),
            (tag::FINALIZED_STATE, [a, b, c, d]) => Tag::Int(i32::from_le_bytes([*a, *b, *c, *d])),
            (tag::PENDING_TICKS | tag::RANDOM_TICKS, _) => match cubit_nbt::from_slice(&v, Flavor::Bedrock) {
                Ok(doc) => doc.tag,
                Err(_) => Tag::ByteArray(v.iter().map(|b| b.cast_signed()).collect()),
            },
            _ => Tag::ByteArray(v.iter().map(|b| b.cast_signed()).collect()),
        };
        root.insert(name, value);
    }
    if let Some(data) = world.data_3d(dimension, cx, cz).map_err(wrong)? {
        let floor = i32::from(cubit_bedrock::lowest_sub_chunk(dimension)) * 16;
        root.insert("Heights", Tag::IntArray(data.heights.iter().map(|h| floor + i32::from(*h)).collect()));
    }
    let mut subs = Vec::new();
    for sy in cubit_bedrock::lowest_sub_chunk(dimension)..=cubit_bedrock::highest_sub_chunk(dimension) {
        let Some(v) = get(ChunkKey::sub_chunk(dimension, cx, cz, sy).to_bytes())? else { continue };
        bytes[2] += v.len() as u64;
        let mut c = Compound::new();
        c.insert("Y", Tag::Byte(sy));
        c.insert("Form", Tag::Byte(v.first().copied().unwrap_or(0).cast_signed()));
        if let Some(sub) = world.sub_chunk(dimension, cx, cz, sy).map_err(wrong)? {
            let count = |n: usize| i32::try_from(n).unwrap_or(i32::MAX);
            c.insert("BitsPerBlock", Tag::IntArray(sub.layers.iter().map(|l| i32::from(l.bits)).collect()));
            c.insert("Kinds", Tag::IntArray(sub.layers.iter().map(|l| count(l.palette.len())).collect()));
        }
        c.insert("Bytes", Tag::Int(i32::try_from(v.len()).unwrap_or(i32::MAX)));
        subs.push(c);
    }
    root.insert("SubChunks", list_of(subs)?);
    bytes[0] += record(tag::BLOCK_ENTITY)?.map_or(0, |v| v.len() as u64);
    for a in world.actors_in(dimension, cx, cz).map_err(wrong)?.actors {
        bytes[1] += cubit_nbt::to_vec(&a.nbt, Flavor::Bedrock).map_or(0, |v| v.len() as u64);
    }
    let mut tree = raw_tree(&Tag::Compound(root));
    fn own(node: &mut RawNode) {
        node.known = Some(Known::Own);
        node.children.iter_mut().for_each(own);
    }
    own(&mut tree);
    Ok(Some((tree, bytes)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc() -> NamedTag {
        let text = r#"{DataVersion:5023,xPos:0,zPos:0,block_entities:[
            {id:"cubit:bedrock_block_entity",x:3,y:70,z:4,bedrock:{id:"Chest",x:1,y:70,z:4,CustomName:"Old"}},
            {id:"minecraft:chest",x:9,y:70,z:4},
            {id:"cubit:bedrock_block_entity",x:5,y:70,z:4,bedrock:{id:"Sign",x:5,y:70,z:4}}]}"#;
        NamedTag::new(cubit_nbt::snbt::parse(text).unwrap())
    }

    fn set(path: &[&str], value: &str) -> RawEdit {
        let path = path.iter().map(|s| (*s).to_owned()).collect();
        RawEdit::Set { file: String::new(), path, value: cubit_nbt::snbt::parse(value).unwrap() }
    }

    #[test]
    fn a_change_goes_into_the_thing_it_is_of() {
        let tree = tree(Part::Blocks, &doc()).unwrap();
        let list = &tree.children[0];
        assert_eq!((list.name.as_str(), list.children.len()), ("BlockEntities", 2));
        // The second shown is the third of the document.
        let gone = RawEdit::Remove { file: String::new(), path: vec!["BlockEntities".into(), "1".into()] };
        let edits = [set(&["BlockEntities", "0", "CustomName"], "\"New\""), gone];
        let out = with_tags(Part::Blocks, &doc(), &edits, (0, 0)).unwrap();
        let items = out.tag.as_compound().unwrap().get_list("block_entities").unwrap().items().to_vec();
        assert_eq!(items.len(), 2);
        let chest = items[0].as_compound().unwrap().get_compound("bedrock").unwrap();
        assert_eq!((chest.get_str("CustomName"), chest.get_i64("x")), (Some("New"), Some(3)));
        assert!(chest.get(PLACE).is_none());
        assert_eq!(items[1].as_compound().unwrap().get_str("id"), Some("minecraft:chest"));
    }

    #[test]
    fn where_a_thing_is_stays() {
        for path in [&["BlockEntities", "0", "x"][..], &["BlockEntities"]] {
            let e = with_tags(Part::Blocks, &doc(), &[set(path, "4")], (0, 0)).unwrap_err();
            assert!(e.to_string().contains("stays as it is"), "{e}");
        }
    }
}
