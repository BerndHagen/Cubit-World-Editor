//! The entities ("actors") of a Bedrock world.
//!
//! Since 1.18.30 each entity is a record of its own: the key `actorprefix`
//! followed by the entity's eight-byte storage key, the value one
//! little-endian NBT compound. For each chunk, the record `digp` followed
//! by the chunk's x and z (and its dimension unless the Overworld, all
//! 32-bit little-endian) lists the storage keys of the entities in that
//! chunk, one after another; a chunk whose entities all left keeps an empty
//! list. Before, a chunk's entities were NBT compounds one after another in
//! its record 50 ([`tag::ENTITY`]); Cubit reads both.
//!
//! Each entity keeps its storage key in its data too
//! (`internalComponents.EntityStorageKeyComponent.StorageKey`, the eight
//! bytes as a string). The storage key is the entity's `UniqueID` in two
//! big-endian halves, the high half negated ([`storage_key_of`]): the high
//! half of a `UniqueID` is the `worldStartCount` of `level.dat` the world
//! was loaded with (counting down from 2^32 - 1, one less stored for the
//! next load), the low half counts the entities made in that load. Found in
//! the worlds of the corpus, where every entity's key is so;
//! `tools/gate/bedrock-entities.mjs` follows it over several loads.

use std::borrow::Cow;

use cubit_nbt::{Compound, Flavor, NamedTag, Tag};

use crate::key::{ChunkKey, Dimension, tag};
use crate::world::{Error, Result, World};

/// The start of each entity record's key.
pub const ACTOR_PREFIX: &[u8] = b"actorprefix";
/// The start of each chunk's list of entities.
pub const DIGP: &[u8] = b"digp";

/// The key of the entity record with storage key `storage`.
pub fn actor_key(storage: [u8; 8]) -> Vec<u8> {
    [ACTOR_PREFIX, &storage].concat()
}

/// The storage key of an entity record's key; `None` for any other key.
pub fn parse_actor_key(key: &[u8]) -> Option<[u8; 8]> {
    key.strip_prefix(ACTOR_PREFIX)?.try_into().ok()
}

/// The key of a chunk's list of entities.
pub fn digp_key(dimension: Dimension, cx: i32, cz: i32) -> Vec<u8> {
    let mut key = DIGP.to_vec();
    key.extend_from_slice(&cx.to_le_bytes());
    key.extend_from_slice(&cz.to_le_bytes());
    if dimension != Dimension::OVERWORLD {
        key.extend_from_slice(&dimension.0.to_le_bytes());
    }
    key
}

/// The chunk of a list of entities' key; `None` for any other key.
pub fn parse_digp_key(key: &[u8]) -> Option<(Dimension, i32, i32)> {
    let rest = key.strip_prefix(DIGP)?;
    let int = |at: usize| i32::from_le_bytes([rest[at], rest[at + 1], rest[at + 2], rest[at + 3]]);
    match rest.len() {
        8 => Some((Dimension::OVERWORLD, int(0), int(4))),
        12 => Some((Dimension(int(8)), int(0), int(4))),
        _ => None,
    }
}

/// The storage key the game gives an entity of `unique_id`: its high half
/// negated, then its low half, each big-endian.
pub fn storage_key_of(unique_id: i64) -> [u8; 8] {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // The two halves of the number.
    let (high, low) = ((unique_id >> 32) as i32, unique_id as u32);
    let mut key = [0; 8];
    key[..4].copy_from_slice(&high.wrapping_neg().to_be_bytes());
    key[4..].copy_from_slice(&low.to_be_bytes());
    key
}

/// The `UniqueID` of the entity whose storage key is `key`
/// ([`storage_key_of`] the other way round).
pub fn unique_id_of(key: [u8; 8]) -> i64 {
    let high = i32::from_be_bytes([key[0], key[1], key[2], key[3]]).wrapping_neg();
    let low = u32::from_be_bytes([key[4], key[5], key[6], key[7]]);
    (i64::from(high) << 32) | i64::from(low)
}

/// Where an entity is stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Stored {
    /// Its own record, by its storage key.
    Own([u8; 8]),
    /// In its chunk's record 50, the old form: the record's n-th entity.
    InChunk(usize),
}

/// An entity of a Bedrock world, as stored.
#[derive(Clone, Debug, PartialEq)]
pub struct Actor {
    pub dimension: Dimension,
    /// The chunk whose list (or record 50) holds it.
    pub chunk: (i32, i32),
    pub stored: Stored,
    pub nbt: NamedTag,
}

impl Actor {
    fn compound(&self) -> Option<&Compound> {
        self.nbt.tag.as_compound()
    }

    /// Its kind, such as `minecraft:cow`, also where an old world says it by
    /// number ([`crate::old_entities`]).
    pub fn identifier(&self) -> Option<Cow<'_, str>> {
        crate::old_entities::identifier(self.compound()?)
    }

    pub fn unique_id(&self) -> Option<i64> {
        self.compound()?.get_i64("UniqueID")
    }

    /// `Pos` as stored (the game keeps floats): for some kinds above where
    /// the entity stands, see [`Actor::feet`].
    pub fn position(&self) -> Option<[f64; 3]> {
        floats(self.compound()?.get_list("Pos")?)
    }

    /// Where it stands, as the game tells it: `Pos` less the height the game
    /// stores its kind above its feet
    /// ([`cubit_registry::bedrock::entity_height_offset`]), worked out as
    /// the game's floats.
    pub fn feet(&self) -> Option<[f64; 3]> {
        let [x, y, z] = self.position()?;
        let offset = cubit_registry::bedrock::entity_height_offset(&self.identifier().unwrap_or_default());
        #[allow(clippy::cast_possible_truncation)] // The game's float.
        let y = f64::from(y as f32 - offset);
        Some([x, y, z])
    }

    /// Its name tag, `CustomName`; `None` without one.
    pub fn name(&self) -> Option<&str> {
        self.compound()?.get_str("CustomName").filter(|n| !n.is_empty())
    }

    /// The storage key its data says it has, where it says one.
    pub fn storage_key_in_data(&self) -> Option<[u8; 8]> {
        let key = self
            .compound()?
            .get_compound("internalComponents")?
            .get_compound("EntityStorageKeyComponent")?
            .get("StorageKey")?;
        match key {
            Tag::String(s) => s.bytes().try_into().ok(),
            _ => None,
        }
    }
}

/// Three floats of a list, as `Pos` and `Motion` keep them.
fn floats(list: &cubit_nbt::List) -> Option<[f64; 3]> {
    let mut out = [0.0; 3];
    let mut items = list.iter();
    for v in &mut out {
        *v = match items.next()? {
            Tag::Float(f) => f64::from(*f),
            Tag::Double(d) => *d,
            _ => return None,
        };
    }
    Some(out)
}

/// A chunk's entities, and the storage keys its list names that have no
/// record (which the game, finding none, leaves out).
#[derive(Clone, Debug, Default)]
pub struct ChunkActors {
    pub actors: Vec<Actor>,
    pub missing: Vec<[u8; 8]>,
}

impl World {
    /// The storage keys a chunk's list names, in its order; `None` where
    /// the chunk has no list.
    pub fn actor_list(&self, dimension: Dimension, cx: i32, cz: i32) -> Result<Option<Vec<[u8; 8]>>> {
        let Some(bytes) = self.db.get(&digp_key(dimension, cx, cz))? else { return Ok(None) };
        if bytes.len() % 8 != 0 {
            return Err(Error::Corrupt {
                what: format!("the list of entities of chunk {cx} {cz} of the {}", dimension.name()),
                reason: format!("{} bytes, not a whole number of eight-byte keys", bytes.len()),
            });
        }
        Ok(Some(bytes.as_chunks::<8>().0.to_vec()))
    }

    /// The entity record of a storage key; `None` where there is none.
    pub fn actor(&self, storage: [u8; 8]) -> Result<Option<NamedTag>> {
        let Some(bytes) = self.db.get(&actor_key(storage))? else { return Ok(None) };
        cubit_nbt::from_slice(&bytes, Flavor::Bedrock)
            .map(Some)
            .map_err(|e| Error::Corrupt { what: format!("entity {}", hex(&storage)), reason: e.to_string() })
    }

    /// A chunk's entities: those its list names, then those of its record
    /// 50 (the old form).
    pub fn actors_in(&self, dimension: Dimension, cx: i32, cz: i32) -> Result<ChunkActors> {
        let mut out = ChunkActors::default();
        for storage in self.actor_list(dimension, cx, cz)?.unwrap_or_default() {
            match self.actor(storage)? {
                Some(nbt) => {
                    out.actors.push(Actor { dimension, chunk: (cx, cz), stored: Stored::Own(storage), nbt })
                }
                None => out.missing.push(storage),
            }
        }
        let key = ChunkKey::new(dimension, cx, cz, tag::ENTITY).to_bytes();
        if let Some(bytes) = self.db.get(&key)? {
            let (mut at, mut n) = (0, 0);
            while at < bytes.len() {
                let (nbt, used) =
                    cubit_nbt::from_slice_prefix(&bytes[at..], Flavor::Bedrock).map_err(|e| {
                        Error::Corrupt {
                            what: format!("entities of chunk {cx} {cz} of the {}", dimension.name()),
                            reason: e.to_string(),
                        }
                    })?;
                out.actors.push(Actor { dimension, chunk: (cx, cz), stored: Stored::InChunk(n), nbt });
                at += used;
                n += 1;
            }
        }
        Ok(out)
    }

    /// Every chunk that has entities or a list of them, by dimension and
    /// position, in order.
    pub fn actor_chunks(&self) -> Vec<(Dimension, i32, i32)> {
        let mut chunks: Vec<(Dimension, i32, i32)> = self
            .db
            .keys()
            .filter_map(|k| {
                parse_digp_key(k).or_else(|| {
                    ChunkKey::parse(k).filter(|c| c.tag == tag::ENTITY).map(|c| (c.dimension, c.x, c.z))
                })
            })
            .collect();
        chunks.sort_unstable();
        chunks.dedup();
        chunks
    }

    /// Every entity of the world, chunk by chunk.
    pub fn actors(&self) -> Result<ChunkActors> {
        let mut all = ChunkActors::default();
        for (dimension, cx, cz) in self.actor_chunks() {
            let ChunkActors { actors, missing } = self.actors_in(dimension, cx, cz)?;
            all.actors.extend(actors);
            all.missing.extend(missing);
        }
        Ok(all)
    }
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn storage_keys_and_unique_ids_go_both_ways() {
        // As in the corpus: the first load's entities.
        assert_eq!(storage_key_of(-4_294_967_294), [0, 0, 0, 1, 0, 0, 0, 2]);
        for id in [-4_294_967_294i64, -8_589_934_591, (-3i64 << 32) | 0xffff_ffff, 5, i64::MIN, i64::MAX] {
            assert_eq!(unique_id_of(storage_key_of(id)), id, "{id}");
        }
    }

    #[test]
    fn list_keys_name_their_chunk() {
        for (d, x, z) in [(Dimension::OVERWORLD, -30, 7), (Dimension::NETHER, 3, -1), (Dimension::END, 0, 0)]
        {
            let key = digp_key(d, x, z);
            assert_eq!(key.len(), if d == Dimension::OVERWORLD { 12 } else { 16 });
            assert_eq!(parse_digp_key(&key), Some((d, x, z)));
        }
        assert_eq!(parse_digp_key(b"digpX"), None);
        assert_eq!(parse_actor_key(&actor_key([1, 2, 3, 4, 5, 6, 7, 8])), Some([1, 2, 3, 4, 5, 6, 7, 8]));
    }
}
