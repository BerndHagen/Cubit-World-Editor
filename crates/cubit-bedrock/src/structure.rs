//! Bedrock structure files (`.mcstructure`), and the structures a Bedrock
//! world keeps in its database (`/structure save ... disk`, structure
//! blocks), which are the same document.
//!
//! The document is little-endian NBT: `format_version` 1, or 2 with
//! `compression` 0 as Bedrock 1.26.70 writes it (no other change), `size` (three
//! ints), `structure_world_origin` (where its lowest corner was in the
//! world it was saved from) and `structure`: `block_indices`, two layers of
//! one int per position (the block layer and the second layer, where water
//! is kept; int arrays as the game writes them now, lists of ints before),
//! `-1` for a position the structure leaves alone; `entities`,
//! each the entity's whole record with its world position; and
//! `palette.default` with `block_palette` (Bedrock states) and
//! `block_position_data`, the block entity of a position by its index.
//! Positions run with z fastest, then y, then x, as the game writes them.
//!
//! Reading gives the blocks as Java states (as [`crate::java`] reads a
//! world's), each block entity and entity as the game keeps it, positions
//! from the structure's lowest corner. Writing does the reverse with the
//! world writer's rules ([`crate::edit`]): water in the second layer for a
//! state in water, and the block entity a state decides part of (a bed's
//! colour, a chest's pair) set on what a block carries.

use cubit_chunk::BlockState;
use cubit_nbt::{Compound, Flavor, List, NamedTag, Tag, TagKind};

use crate::block_data;
use crate::edit::{bedrock_tag_of, in_water, water_tag};
use crate::java::{is_water, java_at};
use crate::world::{Error, Result, World};

/// The key prefix a world keeps its saved structures under, before the
/// structure's name (such as `mystructure:house`).
pub const TEMPLATE_PREFIX: &[u8] = b"structuretemplate_";

/// The most positions Cubit reads or writes in one structure: the game's
/// own limit is 64 x 384 x 64 for a structure block, larger by command.
const MAX_VOLUME: u64 = 1 << 27;

fn bad(reason: impl Into<String>) -> Error {
    Error::Corrupt { what: "the structure".to_owned(), reason: reason.into() }
}

/// A structure read: its size, where it was saved from, a Java state per
/// position (`None` where it leaves the world's block), the block entities
/// and entities as Bedrock keeps them, positions from its lowest corner.
#[derive(Clone, Debug, PartialEq)]
pub struct Structure {
    pub size: [u32; 3],
    pub origin: [i32; 3],
    /// One per position, x then y then z fastest: the order of [`Structure::index`].
    pub blocks: Vec<Option<BlockState>>,
    /// The record of each block entity, its `x`, `y` and `z` from the lowest corner.
    pub block_entities: Vec<([i32; 3], Compound)>,
    /// Each entity's whole record, its `Pos` from the lowest corner.
    pub entities: Vec<Compound>,
}

impl Structure {
    /// The index of a position from the lowest corner, as the file orders them.
    pub fn index(size: [u32; 3], [x, y, z]: [u32; 3]) -> usize {
        let [_, sy, sz] = size.map(|v| v as usize);
        (x as usize * sy + y as usize) * sz + z as usize
    }
}

fn ints3(c: &Compound, key: &str) -> Option<[i32; 3]> {
    let l = c.get_list(key)?;
    let v: Vec<i32> = l.iter().filter_map(|t| t.as_i64().and_then(|n| i32::try_from(n).ok())).collect();
    (v.len() == 3).then(|| [v[0], v[1], v[2]])
}

fn floats3(c: &Compound, key: &str) -> Option<[f32; 3]> {
    let l = c.get_list(key)?;
    let v: Vec<f32> = l.iter().filter_map(|t| if let Tag::Float(f) = t { Some(*f) } else { None }).collect();
    (v.len() == 3).then(|| [v[0], v[1], v[2]])
}

fn int_list(v: [i32; 3]) -> Tag {
    Tag::List(List::from_items(v.iter().map(|&n| Tag::Int(n)).collect()).unwrap_or(List::empty(TagKind::Int)))
}

fn float_list(v: [f32; 3]) -> Tag {
    Tag::List(
        List::from_items(v.iter().map(|&n| Tag::Float(n)).collect()).unwrap_or(List::empty(TagKind::Float)),
    )
}

/// Whether bytes are a Bedrock structure: little-endian NBT whose root has
/// `format_version` and `structure`.
pub fn is_structure(bytes: &[u8]) -> bool {
    cubit_nbt::from_slice_prefix(bytes, Flavor::Bedrock).is_ok_and(|(doc, _)| {
        doc.tag.as_compound().is_some_and(|c| c.contains_key("format_version") && c.contains_key("structure"))
    })
}

/// Reads a structure document.
pub fn read(bytes: &[u8]) -> Result<Structure> {
    let (doc, _) = cubit_nbt::from_slice_prefix(bytes, Flavor::Bedrock)
        .map_err(|e| bad(format!("it is not NBT: {e}")))?;
    let root = doc.tag.as_compound().ok_or_else(|| bad("its root is not a compound"))?;
    let version = root.get_i64("format_version").ok_or_else(|| bad("it has no format_version"))?;
    if !(1..=2).contains(&version) {
        return Err(bad(format!("it is of format version {version}; Cubit reads versions 1 and 2")));
    }
    if let Some(c) = root.get_i64("compression").filter(|&c| c != 0) {
        return Err(bad(format!(
            "its blocks are compressed (compression {c}), a form Cubit has not seen the game write"
        )));
    }
    let dims = ints3(root, "size").ok_or_else(|| bad("its size is not three numbers"))?;
    let size = dims.map(|d| u32::try_from(d).unwrap_or(0));
    if size.contains(&0) {
        return Err(bad("its size is empty"));
    }
    let volume = size.iter().map(|&s| u64::from(s)).product::<u64>();
    if volume > MAX_VOLUME {
        return Err(bad("it holds more blocks than Cubit copies at once (about 134 million)"));
    }
    let volume = usize::try_from(volume).map_err(|_| bad("it is too large"))?;
    let origin = ints3(root, "structure_world_origin").unwrap_or([0, 0, 0]);
    let structure = root.get_compound("structure").ok_or_else(|| bad("it has no structure"))?;
    let layers: Vec<Vec<i32>> = structure
        .get_list("block_indices")
        .ok_or_else(|| bad("it has no block_indices"))?
        .iter()
        .map(|l| match l {
            // As Bedrock 1.26.70 writes them; older writers kept lists of ints.
            Tag::IntArray(a) => a.clone(),
            Tag::List(l) => {
                l.iter().map(|t| t.as_i64().and_then(|n| i32::try_from(n).ok()).unwrap_or(-1)).collect()
            }
            _ => Vec::new(),
        })
        .collect();
    let first = layers.first().ok_or_else(|| bad("it has no block layer"))?;
    if first.len() != volume || layers.iter().any(|l| l.len() != volume) {
        return Err(bad("its block layers do not hold one entry per position"));
    }
    let default = structure.get_compound("palette").and_then(|p| p.get_compound("default"));
    let palette: Vec<NamedTag> = default
        .and_then(|d| d.get_list("block_palette"))
        .map(|l| l.iter().map(|t| NamedTag::new(t.clone())).collect())
        .unwrap_or_default();
    let state = |i: i32| usize::try_from(i).ok().and_then(|i| palette.get(i));
    let wet: Vec<bool> = palette.iter().map(is_water).collect();
    let mut blocks: Vec<Option<BlockState>> = Vec::with_capacity(volume);
    for at in 0..volume {
        let Some(block) = state(first[at]) else {
            if first[at] >= 0 {
                return Err(bad(format!(
                    "position {at} names palette entry {}, which is not there",
                    first[at]
                )));
            }
            blocks.push(None);
            continue;
        };
        let second = layers.get(1).and_then(|l| state(l[at]));
        let in_water = layers.get(1).and_then(|l| usize::try_from(l[at]).ok()).is_some_and(|i| wet[i]);
        blocks.push(Some(java_at(block, second.filter(|_| in_water))));
    }
    let position = |at: usize| -> [i32; 3] {
        let [_, sy, sz] = size.map(|v| v as usize);
        let (x, rest) = (at / (sy * sz), at % (sy * sz));
        [x, rest / sz, rest % sz].map(|v| i32::try_from(v).unwrap_or(0))
    };
    let mut block_entities = Vec::new();
    if let Some(data) = default.and_then(|d| d.get_compound("block_position_data")) {
        for (key, v) in data.iter() {
            let Some(at) = key.to_string_lossy().parse::<usize>().ok().filter(|&a| a < volume) else {
                continue;
            };
            let Some(mut entity) = v.as_compound().and_then(|c| c.get_compound("block_entity_data")).cloned()
            else {
                continue;
            };
            let local = position(at);
            for (k, v) in ["x", "y", "z"].into_iter().zip(local) {
                entity.insert(k, Tag::Int(v));
            }
            // Where the block entity keeps part of the Java state (a bed's colour), the block reads as it says.
            if let Some(Some(block)) = blocks.get_mut(at) {
                *block = block_data::java_with_entity(block.clone(), &entity, local);
            }
            block_entities.push((local, entity));
        }
    }
    block_entities.sort_by_key(|(p, _)| (p[1], p[2], p[0]));
    let o = origin.map(|v| v as f32);
    let entities = structure
        .get_list("entities")
        .into_iter()
        .flat_map(List::iter)
        .filter_map(Tag::as_compound)
        .map(|e| {
            let mut e = e.clone();
            if let Some(p) = floats3(&e, "Pos") {
                e.insert("Pos", float_list([0, 1, 2].map(|i| p[i] - o[i])));
            }
            e
        })
        .collect();
    Ok(Structure { size, origin, blocks, block_entities, entities })
}

/// The structure as a document: blocks as Bedrock states with water in the
/// second layer where a state is in water, the block entity each block
/// carries (with what its state decides set) or the one its state alone
/// decides, the entities moved to `origin`. Refused for a state Bedrock
/// has not.
pub fn write(s: &Structure) -> Result<Vec<u8>> {
    let volume = s.blocks.len();
    if s.size.iter().map(|&v| v as usize).product::<usize>() != volume {
        return Err(bad("its blocks are not one per position"));
    }
    let position = |at: usize| -> [i32; 3] {
        let [_, sy, sz] = s.size.map(|v| v as usize);
        let (x, rest) = (at / (sy * sz), at % (sy * sz));
        [x, rest / sz, rest % sz].map(|v| i32::try_from(v).unwrap_or(0))
    };
    let index_of = |p: [i32; 3]| -> Option<usize> {
        let p = [0, 1, 2].map(|i| u32::try_from(p[i]).ok().filter(|&v| v < s.size[i]));
        Some(Structure::index(s.size, [p[0]?, p[1]?, p[2]?]))
    };
    let mut palette: Vec<NamedTag> = Vec::new();
    let mut find = |t: NamedTag| -> i32 {
        let at = palette.iter().position(|p| *p == t).unwrap_or_else(|| {
            palette.push(t);
            palette.len() - 1
        });
        i32::try_from(at).unwrap_or(-1)
    };
    let mut first = Vec::with_capacity(volume);
    let mut second = Vec::with_capacity(volume);
    let mut completed: Vec<Option<BlockState>> = Vec::with_capacity(volume);
    for block in &s.blocks {
        let Some(block) = block else {
            first.push(-1);
            second.push(-1);
            completed.push(None);
            continue;
        };
        let state = cubit_registry::complete(block, cubit_registry::bedrock::JAVA_DATA_VERSION).into_owned();
        let tag =
            bedrock_tag_of(&state).ok_or_else(|| bad(format!("{state} has no Bedrock form Cubit knows")))?;
        first.push(find(tag));
        second.push(if in_water(&state) { find(water_tag()) } else { -1 });
        completed.push(Some(state));
    }
    let carried: std::collections::HashMap<usize, &Compound> =
        s.block_entities.iter().filter_map(|(p, c)| Some((index_of(*p)?, c))).collect();
    let mut position_data = Compound::new();
    for (at, state) in completed.iter().enumerate() {
        let Some(state) = state else { continue };
        let local = position(at);
        let whole = block_data::other_part(state, local)
            .and_then(index_of)
            .and_then(|o| completed[o].as_ref())
            .is_some_and(|other| block_data::completes(state, other));
        let entity = match carried.get(&at) {
            Some(c) => Some(block_data::block_entity(state, local, Some(c), whole).unwrap_or_else(|| {
                let mut c = (*c).clone();
                for (k, v) in ["x", "y", "z"].into_iter().zip(local) {
                    c.insert(k, Tag::Int(v));
                }
                c
            })),
            None => block_data::block_entity(state, local, None, whole),
        };
        if let Some(mut entity) = entity {
            // The game keeps world positions here: those of the origin it was saved at.
            for (i, k) in ["x", "y", "z"].into_iter().enumerate() {
                entity.insert(k, Tag::Int(local[i].saturating_add(s.origin[i])));
            }
            let mut holder = Compound::new();
            holder.insert("block_entity_data", Tag::Compound(entity));
            position_data.insert(at.to_string().as_str(), Tag::Compound(holder));
        }
    }
    let o = s.origin.map(|v| v as f32);
    let entities: Vec<Tag> = s
        .entities
        .iter()
        .map(|e| {
            let mut e = e.clone();
            if let Some(p) = floats3(&e, "Pos") {
                e.insert("Pos", float_list([0, 1, 2].map(|i| p[i] + o[i])));
            }
            Tag::Compound(e)
        })
        .collect();
    let mut default = Compound::new();
    default.insert(
        "block_palette",
        Tag::List(
            List::from_items(palette.into_iter().map(|t| t.tag).collect())
                .unwrap_or(List::empty(TagKind::Compound)),
        ),
    );
    default.insert("block_position_data", Tag::Compound(position_data));
    let mut palettes = Compound::new();
    palettes.insert("default", Tag::Compound(default));
    let mut structure = Compound::new();
    structure.insert(
        "block_indices",
        Tag::List(
            List::from_items(vec![Tag::IntArray(first), Tag::IntArray(second)])
                .map_err(|e| bad(e.to_string()))?,
        ),
    );
    structure
        .insert("entities", Tag::List(List::from_items(entities).unwrap_or(List::empty(TagKind::Compound))));
    structure.insert("palette", Tag::Compound(palettes));
    // As Bedrock 1.26.70 writes it: version 2, uncompressed, keys in order.
    let mut root = Compound::new();
    root.insert("compression", Tag::Int(0));
    root.insert("format_version", Tag::Int(2));
    root.insert("size", int_list(s.size.map(|v| i32::try_from(v).unwrap_or(i32::MAX))));
    root.insert("structure", Tag::Compound(structure));
    root.insert("structure_world_origin", int_list(s.origin));
    cubit_nbt::to_vec(&NamedTag::new(Tag::Compound(root)), Flavor::Bedrock).map_err(|e| bad(e.to_string()))
}

/// Entities carried for a Java document ([`crate::BEDROCK_ENTITY`], as a
/// copy or [`read_entities`] holds them) as the records a structure keeps:
/// `Pos` where the game keeps it above the feet, motion and turn as
/// carried, each its own `UniqueID` where it has one and a new one where
/// it was converted from Java, riders, owners and leashes linked by those
/// ids (an owner not in the structure by the player's own id), and no
/// storage key, as the game saves them. Anything not carried is left out.
pub fn entity_records(wrappers: &[Compound]) -> Vec<Compound> {
    use crate::entity_edit::{ENTITY_REFS, unique_id_of_uuid};
    let carried: Vec<(&Compound, &Compound, &[i32])> = wrappers
        .iter()
        .filter(|w| w.get_str("id") == Some(crate::BEDROCK_ENTITY))
        .filter_map(|w| match (w.get_compound("bedrock"), w.get("UUID")) {
            (Some(b), Some(Tag::IntArray(u))) => Some((w, b, u.as_slice())),
            _ => None,
        })
        .collect();
    let own =
        |b: &Compound, uuid: &[i32]| unique_id_of_uuid(uuid).filter(|id| b.get_i64("UniqueID") == Some(*id));
    let mut taken: std::collections::HashSet<i64> =
        carried.iter().filter_map(|(_, b, u)| own(b, u)).collect();
    let mut next = 0i64;
    let mut ids: std::collections::HashMap<&[i32], i64> = std::collections::HashMap::new();
    for (_, b, uuid) in &carried {
        let id = own(b, uuid).unwrap_or_else(|| {
            loop {
                next -= 1;
                if taken.insert(next) {
                    break next;
                }
            }
        });
        ids.insert(uuid, id);
    }
    let resolve = |t: Option<&Tag>, outside: bool| match t {
        Some(Tag::IntArray(u)) => {
            ids.get(u.as_slice()).copied().or_else(|| unique_id_of_uuid(u).filter(|_| outside))
        }
        _ => None,
    };
    carried
        .iter()
        .map(|(w, b, uuid)| {
            let mut c = (*b).clone();
            let identifier = crate::old_entities::identifier(&c).unwrap_or_default().into_owned();
            let three = |key: &str| -> Option<[f64; 3]> {
                let v: Vec<f64> = w
                    .get_list(key)?
                    .iter()
                    .filter_map(|t| match t {
                        Tag::Double(d) => Some(*d),
                        Tag::Float(f) => Some(f64::from(*f)),
                        _ => None,
                    })
                    .collect();
                (v.len() == 3).then(|| [v[0], v[1], v[2]])
            };
            #[allow(clippy::cast_possible_truncation)] // The game keeps floats.
            let f = |v: [f64; 3]| v.map(|n| n as f32);
            if let Some(p) = three("Pos") {
                let offset = cubit_registry::bedrock::entity_height_offset(&identifier);
                let [x, y, z] = f(p);
                c.insert("Pos", float_list([x, y + offset, z]));
            }
            if let Some(m) = three("Motion") {
                c.insert("Motion", float_list(f(m)));
            }
            if let Some(r) = w.get("Rotation") {
                c.insert("Rotation", r.clone());
            }
            let refs = w.get_compound(ENTITY_REFS);
            for (key, outside) in [("OwnerNew", true), ("LeasherID", false)] {
                if c.get(key).is_some() {
                    let id = resolve(refs.and_then(|r| r.get(key)), outside);
                    c.insert(key, Tag::Long(id.unwrap_or(-1)));
                }
            }
            if let Some(links) = c.get_list("LinksTag").cloned() {
                let riders: Vec<Option<i64>> = refs
                    .and_then(|r| r.get_list("Links"))
                    .into_iter()
                    .flat_map(List::iter)
                    .map(|t| resolve(Some(t), false))
                    .collect();
                let kept: Vec<Tag> = links
                    .iter()
                    .filter_map(Tag::as_compound)
                    .zip(riders)
                    .filter_map(|(l, rider)| {
                        let mut l = l.clone();
                        l.insert("entityID", Tag::Long(rider?));
                        Some(Tag::Compound(l))
                    })
                    .collect();
                c.insert("LinksTag", Tag::List(List::from_items(kept).unwrap_or(List::empty(links.kind()))));
            }
            c.insert("UniqueID", Tag::Long(ids.get(uuid).copied().unwrap_or(-1)));
            if let Some(mut internal) = c.get_compound("internalComponents").cloned() {
                internal.remove("EntityStorageKeyComponent");
                c.insert("internalComponents", Tag::Compound(internal));
            }
            c
        })
        .collect()
}

/// A structure's entity records carried for a Java document, as a copy from
/// a world carries them ([`crate::Actor::java_wrapper`]).
pub fn read_entities(records: &[Compound]) -> Vec<Compound> {
    records
        .iter()
        .filter_map(|e| {
            crate::Actor {
                dimension: crate::Dimension::OVERWORLD,
                chunk: (0, 0),
                stored: crate::Stored::InChunk(0),
                nbt: NamedTag::new(Tag::Compound(e.clone())),
            }
            .java_wrapper()
        })
        .collect()
}

impl World {
    /// The structures the world keeps (`/structure save ... disk`, structure
    /// blocks): each name, such as `mystructure:house`, with its document.
    pub fn saved_structures(&self) -> Result<Vec<(String, Vec<u8>)>> {
        let keys: Vec<Vec<u8>> =
            self.db.keys().filter(|k| k.starts_with(TEMPLATE_PREFIX)).map(<[u8]>::to_vec).collect();
        let mut out = Vec::new();
        for key in keys {
            if let Some(bytes) = self.db.get(&key)? {
                out.push((String::from_utf8_lossy(&key[TEMPLATE_PREFIX.len()..]).into_owned(), bytes));
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Saved by Bedrock Dedicated Server 1.26.70 (`/structure save ... disk`,
    /// read out of its world): 4 x 3 x 5 from 0 200 0 with stone at the
    /// lowest corner, a chest holding diamonds, a stone brick slab in water,
    /// oak stairs, a structure void, a gold block and a sheep.
    const GAME: &[u8] = include_bytes!("../tests/data/game-1.26.70.mcstructure");

    fn at(s: &Structure, p: [u32; 3]) -> Option<String> {
        s.blocks[Structure::index(s.size, p)].as_ref().map(ToString::to_string)
    }

    #[test]
    fn the_game_s_structure_reads_position_by_position() {
        let s = read(GAME).unwrap();
        assert_eq!((s.size, s.origin), ([4, 3, 5], [0, 200, 0]));
        assert_eq!(at(&s, [0, 0, 0]).as_deref(), Some("minecraft:stone"));
        assert!(at(&s, [1, 0, 0]).unwrap().starts_with("minecraft:chest[facing=south"));
        assert!(at(&s, [2, 0, 2]).unwrap().contains("waterlogged=true"), "the slab in water");
        assert!(at(&s, [3, 0, 4]).unwrap().starts_with("minecraft:oak_stairs"));
        assert_eq!(at(&s, [3, 2, 0]).as_deref(), Some("minecraft:gold_block"));
        assert_eq!(at(&s, [0, 1, 3]), None, "the structure void leaves the world's block");
        assert_eq!(s.blocks.iter().filter(|b| b.is_some()).count(), 59);
        let [(p, chest)] = s.block_entities.as_slice() else { panic!("{:?}", s.block_entities) };
        assert_eq!(*p, [1, 0, 0]);
        assert_eq!(
            (chest.get_i64("x"), chest.get_i64("y")),
            (Some(1), Some(0)),
            "positions from the lowest corner"
        );
        let [sheep] = s.entities.as_slice() else { panic!() };
        assert_eq!(floats3(sheep, "Pos").map(|p| [p[0], p[2]]), Some([1.5, 2.5]));
        // The game stored 200.92157 (falling); the origin's 200 taken off.
        assert_eq!(floats3(sheep, "Pos").map(|p| p[1]), Some(200.921_57_f32 - 200.0));
    }

    #[test]
    fn written_back_it_is_the_game_s_own_bytes() {
        assert_eq!(write(&read(GAME).unwrap()).unwrap(), GAME);
    }

    #[test]
    fn layers_kept_as_lists_of_ints_read_the_same() {
        let (doc, _) = cubit_nbt::from_slice_prefix(GAME, Flavor::Bedrock).unwrap();
        let mut root = doc.tag.as_compound().unwrap().clone();
        root.insert("format_version", Tag::Int(1));
        root.remove("compression");
        let mut structure = root.get_compound("structure").unwrap().clone();
        let layers: Vec<Tag> = structure
            .get_list("block_indices")
            .unwrap()
            .iter()
            .map(|l| match l {
                Tag::IntArray(a) => {
                    Tag::List(List::from_items(a.iter().map(|&n| Tag::Int(n)).collect()).unwrap())
                }
                other => other.clone(),
            })
            .collect();
        structure.insert("block_indices", Tag::List(List::from_items(layers).unwrap()));
        root.insert("structure", Tag::Compound(structure));
        let old = cubit_nbt::to_vec(&NamedTag::new(Tag::Compound(root)), Flavor::Bedrock).unwrap();
        assert_eq!(read(&old).unwrap(), read(GAME).unwrap());
        assert!(is_structure(&old) && is_structure(GAME));
    }

    #[test]
    fn what_it_cannot_read_is_said() {
        let (doc, _) = cubit_nbt::from_slice_prefix(GAME, Flavor::Bedrock).unwrap();
        let mut root = doc.tag.as_compound().unwrap().clone();
        root.insert("compression", Tag::Int(1));
        let bytes = cubit_nbt::to_vec(&NamedTag::new(Tag::Compound(root)), Flavor::Bedrock).unwrap();
        assert!(read(&bytes).unwrap_err().to_string().contains("compressed"));
    }
}
