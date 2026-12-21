//! The world check for Bedrock worlds: every record Cubit reads must write
//! back byte for byte, as `cubit verify` asks of Java worlds.
//!
//! Sub-chunks and `Data3D` records are decoded into their model and encoded
//! again from it alone. Block entities, legacy entities, scheduled and random
//! ticks, `level.dat`, entities under `actorprefix` keys and every other
//! value that is little-endian NBT (players, the scoreboard, villages, maps)
//! are read and written back. Each chunk's list of entities (`digp`) must
//! name entities that have records; one in several lists, as the game leaves
//! arrows that flew off, and one no list names, which it does not load, are
//! counted apart. Other records are counted as kept unread.

use std::collections::{BTreeMap, HashMap};

use cubit_nbt::Flavor;

use crate::actors::{self, hex};
use crate::data_2d::Data2d;
use crate::data_3d::Data3d;
use crate::key::{ChunkKey, tag};
use crate::sub_chunk::SubChunk;
use crate::world::World;

pub const LEVEL_DAT: &str = "level.dat";
pub const SUB_CHUNKS: &str = "Sub-chunks";
pub const HEIGHTS_AND_BIOMES: &str = "Heights and biomes";
/// Block entities, entities of the old form, scheduled and random ticks.
pub const BLOCK_DATA: &str = "Block data and ticks";
pub const CHUNK_VERSIONS: &str = "Chunk versions";
/// Entities under their own keys (`actorprefix`).
pub const ENTITIES: &str = "Entities";
/// Each chunk's list of its entities (`digp`).
pub const ENTITY_LISTS: &str = "Lists of entities";
/// Entities no chunk's list names: kept, but the game does not load them.
pub const UNLISTED_ENTITIES: &str = "Entities in no chunk's list";
/// Entities the game left in more than one chunk's list.
const OFTEN_LISTED: &str = "Entities in several chunks' lists";
/// A chunk's list naming an entity without a record; the game drops the
/// name as it loads the chunk (a world of 1.20.41, checked by the server).
pub const LISTED_WITHOUT_RECORD: &str = "Entities listed without a record";
/// Every other value that is NBT: entities, players, the scoreboard, villages, maps.
pub const OTHER_VALUES: &str = "Other values";

/// What the check found.
#[derive(Clone, Debug, Default)]
pub struct Report {
    /// Records checked by kind: [`LEVEL_DAT`], [`SUB_CHUNKS`], [`HEIGHTS_AND_BIOMES`],
    /// [`BLOCK_DATA`], [`CHUNK_VERSIONS`], [`OTHER_VALUES`].
    pub checked: BTreeMap<&'static str, usize>,
    /// Of the sub-chunks, those with a second layer (the water of waterlogged blocks).
    pub two_layer_sub_chunks: usize,
    /// Records kept as they are, unread, by kind.
    pub unread: BTreeMap<String, usize>,
    /// Each failure: the record and why.
    pub failures: Vec<String>,
}

impl Report {
    pub fn ok(&self) -> bool {
        self.failures.is_empty()
    }
}

fn describe(key: &[u8]) -> String {
    if let Some(storage) = actors::parse_actor_key(key) {
        return format!("entity {}", hex(&storage));
    }
    match ChunkKey::parse(key) {
        Some(k) => match k.sub_chunk {
            Some(y) => format!("sub-chunk {} {y} {} of the {}", k.x, k.z, k.dimension.name()),
            None => format!("chunk {} {} of the {}, record {}", k.x, k.z, k.dimension.name(), k.tag),
        },
        None if key.iter().all(u8::is_ascii_graphic) => format!("key {}", String::from_utf8_lossy(key)),
        None => format!("key 0x{}", key.iter().map(|b| format!("{b:02x}")).collect::<String>()),
    }
}

/// Little-endian NBT compounds one after another, each written back.
fn nbt_run(bytes: &[u8]) -> Result<usize, String> {
    let mut at = 0;
    let mut n = 0;
    while at < bytes.len() {
        let (doc, used) = cubit_nbt::from_slice_prefix(&bytes[at..], Flavor::Bedrock)
            .map_err(|e| format!("NBT at byte {at}: {e}"))?;
        let back = cubit_nbt::to_vec(&doc, Flavor::Bedrock).map_err(|e| e.to_string())?;
        if back != bytes[at..at + used] {
            return Err(format!("the NBT at byte {at} does not write back the same"));
        }
        at += used;
        n += 1;
    }
    Ok(n)
}

/// Checks the whole world. It never changes it.
pub fn verify(world: &World) -> Report {
    let mut r = Report::default();
    match world.level.write() {
        Ok(back) if std::fs::read(world.folder.join("level.dat")).is_ok_and(|b| b == back) => {
            *r.checked.entry(LEVEL_DAT).or_default() += 1
        }
        _ => r.failures.push("level.dat does not write back the same".to_owned()),
    }
    // Each storage key: the lists naming it, and whether it has a record.
    let mut listed: HashMap<[u8; 8], (usize, bool)> = HashMap::new();
    for key in world.db.keys() {
        let value = match world.db.get(key) {
            Ok(Some(v)) => v,
            Ok(None) => continue,
            Err(e) => {
                r.failures.push(format!("{}: {e}", describe(key)));
                continue;
            }
        };
        let fail = |r: &mut Report, why: String| r.failures.push(format!("{}: {why}", describe(key)));
        if let Some((dimension, cx, cz)) = actors::parse_digp_key(key) {
            if value.len() % 8 == 0 {
                *r.checked.entry(ENTITY_LISTS).or_default() += 1;
                for storage in value.as_chunks::<8>().0 {
                    listed.entry(*storage).or_default().0 += 1;
                }
            } else {
                r.failures.push(format!(
                    "the list of entities of chunk {cx} {cz} of the {}: {} bytes, not a whole number of eight-byte keys",
                    dimension.name(),
                    value.len()
                ));
            }
            continue;
        }
        if let Some(storage) = actors::parse_actor_key(key) {
            match nbt_run(&value) {
                Ok(1) => {
                    *r.checked.entry(ENTITIES).or_default() += 1;
                    listed.entry(storage).or_default().1 = true;
                }
                Ok(n) => fail(&mut r, format!("{n} NBT documents, not one")),
                Err(e) => fail(&mut r, e),
            }
            continue;
        }
        match ChunkKey::parse(key) {
            Some(k) if k.tag == tag::SUB_CHUNK => match SubChunk::read(&value) {
                Ok(sub) if sub.y.is_some_and(|y| Some(y) != k.sub_chunk) => {
                    fail(&mut r, format!("holds y index {:?}", sub.y));
                }
                Ok(sub) => match sub.write() {
                    Ok(back) if back == value => {
                        *r.checked.entry(SUB_CHUNKS).or_default() += 1;
                        if sub.layers.len() > 1 {
                            r.two_layer_sub_chunks += 1;
                        }
                    }
                    _ => fail(&mut r, "does not write back the same".to_owned()),
                },
                Err(e) => fail(&mut r, e.to_string()),
            },
            Some(k) if k.tag == tag::DATA_3D => match Data3d::read(&value) {
                Ok(d) if let Some(problem) = d.problem() => fail(&mut r, problem),
                Ok(d) if d.write() == value => *r.checked.entry(HEIGHTS_AND_BIOMES).or_default() += 1,
                Ok(_) => fail(&mut r, "does not write back the same".to_owned()),
                Err(e) => fail(&mut r, e),
            },
            Some(k) if k.tag == tag::DATA_2D || k.tag == tag::DATA_2D_LEGACY => {
                match Data2d::read(&value, k.tag == tag::DATA_2D_LEGACY) {
                    Ok(d) if d.write() == value => *r.checked.entry(HEIGHTS_AND_BIOMES).or_default() += 1,
                    Ok(_) => fail(&mut r, "does not write back the same".to_owned()),
                    Err(e) => fail(&mut r, e),
                }
            }
            Some(k)
                if matches!(
                    k.tag,
                    tag::BLOCK_ENTITY | tag::ENTITY | tag::PENDING_TICKS | tag::RANDOM_TICKS
                ) =>
            {
                match nbt_run(&value) {
                    Ok(_) => *r.checked.entry(BLOCK_DATA).or_default() += 1,
                    Err(e) => fail(&mut r, e),
                }
            }
            Some(k) if k.tag == tag::VERSION || k.tag == tag::LEGACY_VERSION => {
                if value.len() == 1 {
                    *r.checked.entry(CHUNK_VERSIONS).or_default() += 1;
                } else {
                    fail(&mut r, format!("a version of {} bytes", value.len()));
                }
            }
            Some(k) => *r.unread.entry(format!("chunk record {}", k.tag)).or_default() += 1,
            None => match nbt_run(&value) {
                Ok(n) if n > 0 => *r.checked.entry(OTHER_VALUES).or_default() += 1,
                _ => {
                    let name: String = key
                        .iter()
                        .take_while(|b| b.is_ascii_alphabetic() || **b == b'_')
                        .map(|&b| char::from(b))
                        .collect();
                    *r.unread.entry(if name.is_empty() { "other".to_owned() } else { name }).or_default() +=
                        1;
                }
            },
        }
    }
    for (lists, has_record) in listed.into_values() {
        match (lists, has_record) {
            (0, _) => *r.unread.entry(UNLISTED_ENTITIES.to_owned()).or_default() += 1,
            (_, false) => *r.unread.entry(LISTED_WITHOUT_RECORD.to_owned()).or_default() += 1,
            (1, true) => {}
            // The game leaves one behind where an arrow flies on through land it has not loaded.
            (_, true) => *r.unread.entry(OFTEN_LISTED.to_owned()).or_default() += 1,
        }
    }
    r
}
