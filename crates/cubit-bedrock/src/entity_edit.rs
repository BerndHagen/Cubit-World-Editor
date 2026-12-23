//! Bedrock entities as the stage works on them, and saved back.
//!
//! The stage edits Java chunk documents. A Bedrock chunk's entities are given
//! to it as a Java entity chunk ([`World::java_entity_document`]): each
//! entity wrapped as a Java entity ([`BEDROCK_ENTITY`]) with the `Pos`
//! where it stands, its `Motion` and `Rotation`, a UUID made from its
//! unique id ([`uuid_of_unique_id`]), the entities it names by unique id
//! as UUIDs under [`ENTITY_REFS`] (the riders a vehicle lists in
//! `LinksTag`, the entity holding its leash, its owner), and its Bedrock
//! record unchanged under `bedrock`. A copy or a move places the wrapper as
//! it places any Java entity: a new position, turned and mirrored, a new
//! UUID, and its references following the entities copied with it.
//!
//! [`World::entity_edit`] saves the staged chunks: an entity whose UUID is
//! still the one its unique id makes is the world's own, kept (and written
//! again where the stage changed it); one with another UUID is new, a copy,
//! and gets a unique id of its own; an entity of the world no staged chunk
//! holds any more is removed. New unique ids are taken as the game takes
//! them when it loads the world: the high half the `worldStartCount` of
//! `level.dat`, the low half counting from 1, and `worldStartCount` stored
//! one less, so the game's next load takes the next one and never makes an
//! id Cubit gave. A copy names the entities copied with it where the
//! original named theirs; it rides nothing and carries no rider that was not
//! copied with it, and it has no target. A chunk of before 1.18.30 keeps its
//! entities in one record of its own (tag 50), and Cubit writes them there.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use cubit_leveldb::Change;
use cubit_nbt::{Compound, Flavor, List, NamedTag, NbtString, Tag, TagKind};

use crate::actors::{Actor, Stored, actor_key, digp_key, storage_key_of};
use crate::key::{ChunkKey, Dimension, tag};
use crate::world::{Error, Result, World};

/// The id of a Bedrock entity carried in a Java entity chunk; its Bedrock
/// record is under `bedrock`.
pub const BEDROCK_ENTITY: &str = "cubit:bedrock_entity";

/// The key under which a carried Bedrock entity names other entities, by
/// UUID: `LeasherID` and `OwnerNew` an int array each, `Links` a list of
/// them (the riders of `LinksTag`, in its order).
pub const ENTITY_REFS: &str = "cubit_refs";

/// The first two words of the UUIDs made from unique ids: "cubi" "tbed".
const UUID_MARK: [i32; 2] = [0x6375_6269, 0x7462_6564];

/// The UUID a carried entity of `unique_id` has, as four ints.
pub fn uuid_of_unique_id(unique_id: i64) -> [i32; 4] {
    #[allow(clippy::cast_possible_truncation)] // The two halves of the number.
    let (high, low) = ((unique_id >> 32) as i32, unique_id as i32);
    [UUID_MARK[0], UUID_MARK[1], high, low]
}

/// The unique id a UUID was made from ([`uuid_of_unique_id`]); `None` for
/// any other UUID, such as a copy's.
pub fn unique_id_of_uuid(uuid: &[i32]) -> Option<i64> {
    match uuid {
        [a, b, high, low] if [*a, *b] == UUID_MARK => {
            Some((i64::from(*high) << 32) | i64::from(low.cast_unsigned()))
        }
        _ => None,
    }
}

fn refused(reason: impl Into<String>) -> Error {
    Error::Refused { reason: reason.into() }
}

fn floats(values: [f64; 3]) -> Tag {
    #[allow(clippy::cast_possible_truncation)] // The game keeps floats.
    let items = values.map(|v| Tag::Float(v as f32)).to_vec();
    Tag::List(List::from_items(items).unwrap_or(List::empty(TagKind::Float)))
}

fn doubles(values: [f64; 3]) -> Tag {
    Tag::List(List::from_items(values.map(Tag::Double).to_vec()).unwrap_or(List::empty(TagKind::Double)))
}

fn three(c: &Compound, key: &str) -> Option<[f64; 3]> {
    let list = c.get_list(key)?;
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

/// The entities a Bedrock record names by unique id, `-1` for none.
fn named_id(c: &Compound, key: &str) -> Option<i64> {
    c.get_i64(key).filter(|v| *v != -1)
}

impl Actor {
    /// The entity wrapped for a Java entity chunk (see the module).
    pub fn java_wrapper(&self) -> Option<Compound> {
        let c = self.nbt.tag.as_compound()?;
        let unique_id = self.unique_id()?;
        let mut w = Compound::new();
        w.insert("id", Tag::String(BEDROCK_ENTITY.into()));
        w.insert("Pos", doubles(self.feet()?));
        if let Some(m) = three(c, "Motion") {
            w.insert("Motion", doubles(m));
        }
        if let Some(r) = c.get("Rotation") {
            w.insert("Rotation", r.clone());
        }
        w.insert("UUID", Tag::IntArray(uuid_of_unique_id(unique_id).to_vec()));
        let mut refs = Compound::new();
        for key in ["LeasherID", "OwnerNew"] {
            if let Some(id) = named_id(c, key) {
                refs.insert(key, Tag::IntArray(uuid_of_unique_id(id).to_vec()));
            }
        }
        let links: Vec<Tag> = c
            .get_list("LinksTag")
            .into_iter()
            .flat_map(List::iter)
            .filter_map(Tag::as_compound)
            .filter_map(|l| l.get_i64("entityID"))
            .map(|id| Tag::IntArray(uuid_of_unique_id(id).to_vec()))
            .collect();
        if !links.is_empty() {
            refs.insert("Links", Tag::List(List::from_items(links).ok()?));
        }
        if !refs.is_empty() {
            w.insert(ENTITY_REFS, Tag::Compound(refs));
        }
        w.insert("bedrock", Tag::Compound(c.clone()));
        Some(w)
    }
}

/// The Bedrock record a wrapper carries, at the place the wrapper has: where
/// it stands ([`Actor::feet`] the other way round), how it moves and faces.
pub fn record_in_place(wrapper: &Compound) -> Option<Compound> {
    let mut c = wrapper.get_compound("bedrock")?.clone();
    if let Some([x, y, z]) = three(wrapper, "Pos") {
        let identifier = crate::old_entities::identifier(&c).unwrap_or_default();
        let offset = cubit_registry::bedrock::entity_height_offset(&identifier);
        #[allow(clippy::cast_possible_truncation)] // The game keeps floats.
        let y = f64::from(y as f32 + offset);
        c.insert("Pos", floats([x, y, z]));
    }
    if let Some(m) = three(wrapper, "Motion") {
        c.insert("Motion", floats(m));
    }
    if let Some(r) = wrapper.get("Rotation") {
        c.insert("Rotation", r.clone());
    }
    Some(c)
}

/// Where a record's entity stands and how it moves, as its wrapper has them;
/// `None` without a position.
pub fn place_of_record(record: &Compound) -> Option<([f64; 3], Option<[f64; 3]>)> {
    let nbt = NamedTag::new(Tag::Compound(record.clone()));
    let actor = Actor { dimension: Dimension::OVERWORLD, chunk: (0, 0), stored: Stored::InChunk(0), nbt };
    Some((actor.feet()?, three(record, "Motion")))
}

/// A staged chunk of entities: its wrapped entities as the stage left them.
#[derive(Clone, Debug)]
pub struct EntityChunkEdit {
    pub dimension: Dimension,
    pub cx: i32,
    pub cz: i32,
    pub entities: Vec<Compound>,
}

/// What saving staged entity chunks writes.
#[derive(Clone, Debug, Default)]
pub struct EntityChanges {
    pub changes: Vec<Change>,
    /// The `worldStartCount` to store in `level.dat` before the changes are
    /// written, where new unique ids were taken.
    pub world_start_count: Option<i64>,
    /// The unique ids new entities got, by the UUID they were staged with.
    pub new_ids: Vec<(Vec<i32>, i64)>,
    pub added: usize,
    pub removed: usize,
    pub rewritten: usize,
}

/// A staged entity, read.
struct Staged<'a> {
    dimension: Dimension,
    chunk: (i32, i32),
    wrapper: &'a Compound,
    bedrock: &'a Compound,
    uuid: &'a [i32],
    /// The world's entity it is, where its UUID is the one the world's made.
    own: Option<i64>,
}

/// A UUID in a chunk: the dimension, the chunk's place, the UUID.
type InChunk<'a> = (i32, (i32, i32), &'a [i32]);

impl World {
    /// A chunk's entities as a Java entity chunk document (see the module):
    /// `None` where the chunk has none and no list of them.
    pub fn java_entity_document(
        &self,
        dimension: Dimension,
        cx: i32,
        cz: i32,
        data_version: i32,
    ) -> Result<Option<NamedTag>> {
        let listed = self.db.contains(&digp_key(dimension, cx, cz));
        let found = self.actors_in(dimension, cx, cz)?;
        if !listed && found.actors.is_empty() {
            return Ok(None);
        }
        let mut entities = Vec::new();
        for a in &found.actors {
            let w = a.java_wrapper().ok_or_else(|| Error::Corrupt {
                what: format!("an entity of chunk {cx} {cz} of the {}", dimension.name()),
                reason: "it has no unique id or position".to_owned(),
            })?;
            entities.push(Tag::Compound(w));
        }
        let mut root = Compound::new();
        root.insert("DataVersion", Tag::Int(data_version));
        root.insert("Position", Tag::IntArray(vec![cx, cz]));
        let list = if entities.is_empty() {
            List::empty(TagKind::End)
        } else {
            List::from_items(entities).map_err(|e| Error::Corrupt {
                what: "an entity chunk document".to_owned(),
                reason: e.to_string(),
            })?
        };
        root.insert("Entities", Tag::List(list));
        Ok(Some(NamedTag::new(Tag::Compound(root))))
    }

    /// The changes saving `chunks` makes (see the module), worked out
    /// against the world as it is. Refused for a Java entity (one from a
    /// Java world), for a chunk not generated, and where
    /// `level.dat` has no `worldStartCount` to take new ids from.
    pub fn entity_edit(&self, chunks: &[EntityChunkEdit]) -> Result<EntityChanges> {
        // The world's entities in the staged chunks.
        let mut before: HashMap<i64, Actor> = HashMap::new();
        let mut lists: BTreeMap<(i32, i32, i32), Vec<[u8; 8]>> = BTreeMap::new();
        // The chunks that keep theirs in one record, and what it will hold.
        let mut records: BTreeMap<(i32, i32, i32), Vec<u8>> = BTreeMap::new();
        for e in chunks {
            let found = self.actors_in(e.dimension, e.cx, e.cz)?;
            let place = (e.dimension.0, e.cx, e.cz);
            let in_chunk = found.actors.iter().any(|a| matches!(a.stored, Stored::InChunk(_)));
            if in_chunk || self.keeps_entities_in_chunk(e.dimension, e.cx, e.cz)? {
                records.insert(place, Vec::new());
            }
            if let Some(list) = self.actor_list(e.dimension, e.cx, e.cz)? {
                lists.insert(place, list);
            } else if !records.contains_key(&place) {
                lists.insert(place, Vec::new());
            }
            for a in found.actors {
                if let Some(id) = a.unique_id() {
                    before.insert(id, a);
                }
            }
        }
        // The staged entities.
        let mut staged = Vec::new();
        for e in chunks {
            for w in &e.entities {
                if w.get_str("id") != Some(BEDROCK_ENTITY) {
                    return Err(refused(format!(
                        "a {} entity from a Java world in chunk {} {}: Cubit cannot write Java entities to Bedrock worlds yet",
                        w.get_str("id").unwrap_or("(no id)"),
                        e.cx,
                        e.cz
                    )));
                }
                let (Some(bedrock), Some(Tag::IntArray(uuid))) = (w.get_compound("bedrock"), w.get("UUID"))
                else {
                    return Err(refused(format!(
                        "a carried Bedrock entity in chunk {} {} lost its data",
                        e.cx, e.cz
                    )));
                };
                let own = unique_id_of_uuid(uuid).filter(|id| bedrock.get_i64("UniqueID") == Some(*id));
                // An entity of the world comes back only into the staged chunks it was in.
                if let Some(id) = own
                    && !before.contains_key(&id)
                {
                    return Err(refused(format!(
                        "entity {id} is staged in chunk {} {}, away from the chunk the world keeps it in",
                        e.cx, e.cz
                    )));
                }
                staged.push(Staged {
                    dimension: e.dimension,
                    chunk: (e.cx, e.cz),
                    wrapper: w,
                    bedrock,
                    uuid,
                    own,
                });
            }
        }
        let mut kept: BTreeSet<i64> = BTreeSet::new();
        let mut twice = None;
        let mut first: HashMap<i64, &Compound> = HashMap::new();
        staged.retain(|s| {
            let Some(id) = s.own else { return true };
            if kept.insert(id) {
                first.insert(id, s.bedrock);
                return true;
            }
            // The world may name one in several chunks' lists: it stays in the first.
            if first.get(&id) != Some(&s.bedrock) {
                twice = Some(id);
            }
            false
        });
        if let Some(id) = twice {
            return Err(refused(format!("entity {id} is staged twice")));
        }
        let removed: Vec<i64> = before.keys().copied().filter(|id| !kept.contains(id)).collect();

        // New unique ids, as the game's next load would take them.
        let new_count = staged.iter().filter(|s| s.own.is_none()).count();
        // Java worlds can hold two entities of one UUID, as after a crash or
        // with a region file copied: each gets its own id, and what names the
        // UUID means the one in its chunk, else the first.
        let mut new_ids: HashMap<&[i32], i64> = HashMap::new();
        let mut nearby: HashMap<InChunk<'_>, i64> = HashMap::new();
        let mut ids: Vec<i64> = staged.iter().map(|s| s.own.unwrap_or(-1)).collect();
        let mut world_start_count = None;
        if new_count > 0 {
            let count = self
                .level
                .nbt
                .tag
                .as_compound()
                .and_then(|c| c.get_i64("worldStartCount"))
                .ok_or_else(|| refused("level.dat has no worldStartCount to take new entity ids from"))?;
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            // The count is the high half, as 32 bits.
            let high = i64::from(count as u32 as i32);
            let mut low = 0i64;
            for (s, own) in staged.iter().zip(&mut ids).filter(|(s, _)| s.own.is_none()) {
                let id = loop {
                    low += 1;
                    let id = (high << 32) | low;
                    if !self.db.contains(&actor_key(storage_key_of(id))) {
                        break id;
                    }
                };
                *own = id;
                new_ids.entry(s.uuid).or_insert(id);
                nearby.entry((s.dimension.0, s.chunk, s.uuid)).or_insert(id);
            }
            world_start_count = Some(count - 1);
        }
        let removed_set: BTreeSet<i64> = removed.iter().copied().collect();
        // A UUID as the unique id it now names: a copy's new one, or a world's entity that stays.
        let resolve = |uuid: &[i32]| -> Option<i64> {
            new_ids
                .get(uuid)
                .copied()
                .or_else(|| unique_id_of_uuid(uuid).filter(|id| !removed_set.contains(id)))
        };

        let mut out = EntityChanges {
            world_start_count,
            new_ids: new_ids.iter().map(|(uuid, id)| (uuid.to_vec(), *id)).collect(),
            ..EntityChanges::default()
        };
        let mut puts: Vec<(Dimension, (i32, i32), i64, Compound)> = Vec::new();
        // The riders of new entities: each sits on one.
        let mut seated: BTreeSet<i64> = BTreeSet::new();
        for (s, &id) in staged.iter().zip(&ids) {
            let is_new = s.own.is_none();
            let mut c = record_in_place(s.wrapper).unwrap_or_else(|| s.bedrock.clone());
            let refs = s.wrapper.get_compound(ENTITY_REFS);
            for key in ["LeasherID", "OwnerNew"] {
                if c.get(key).is_some() {
                    let named = refs.and_then(|r| match r.get(key) {
                        Some(Tag::IntArray(u)) => resolve(u),
                        _ => None,
                    });
                    c.insert(key, Tag::Long(named.unwrap_or(-1)));
                }
            }
            if let Some(links) = c.get_list("LinksTag").cloned() {
                let uuids: Vec<&[i32]> = refs
                    .and_then(|r| r.get_list("Links"))
                    .into_iter()
                    .flat_map(List::iter)
                    .filter_map(|t| match t {
                        Tag::IntArray(u) => Some(u.as_slice()),
                        _ => None,
                    })
                    .collect();
                let mut kept_links = Vec::new();
                for (link, uuid) in links.iter().filter_map(Tag::as_compound).zip(uuids) {
                    // A copy carries only riders copied with it; the world's entities keep those that stay.
                    let rider = if is_new {
                        let near = nearby.get(&(s.dimension.0, s.chunk, uuid)).or_else(|| new_ids.get(uuid));
                        near.copied().filter(|r| seated.insert(*r))
                    } else {
                        resolve(uuid)
                    };
                    if let Some(rider) = rider {
                        let mut l = link.clone();
                        l.insert("entityID", Tag::Long(rider));
                        kept_links.push(Tag::Compound(l));
                    }
                }
                let list = if kept_links.is_empty() {
                    List::empty(links.kind())
                } else {
                    List::from_items(kept_links).map_err(|e| refused(e.to_string()))?
                };
                c.insert("LinksTag", Tag::List(list));
            }
            if is_new {
                c.insert("UniqueID", Tag::Long(id));
                if c.get("TargetID").is_some() {
                    c.insert("TargetID", Tag::Long(-1));
                }
                let key = storage_key_of(id);
                let mut storage = Compound::new();
                storage.insert("StorageKey", Tag::String(NbtString::from_raw(key.to_vec())));
                let mut internal = c.get_compound("internalComponents").cloned().unwrap_or_default();
                internal.insert("EntityStorageKeyComponent", Tag::Compound(storage));
                c.insert("internalComponents", Tag::Compound(internal));
            }
            puts.push((s.dimension, s.chunk, id, c));
        }

        // Records: removed, new and changed entities.
        let own_record = |id: &i64| before.get(id).is_some_and(|a| matches!(a.stored, Stored::Own(_)));
        for id in &removed {
            if own_record(id) {
                out.changes.push(Change::Delete(actor_key(storage_key_of(*id))));
            }
            out.removed += 1;
        }
        for (dimension, (cx, cz), id, c) in &puts {
            if !self.has_chunk(*dimension, *cx, *cz) {
                return Err(refused(format!(
                    "chunk {cx} {cz} of the {} is not generated: the game has not made it yet",
                    dimension.name()
                )));
            }
            let unchanged = before.get(id).and_then(|a| a.nbt.tag.as_compound()) == Some(c);
            let moved = before.get(id).is_some_and(|a| a.chunk != (*cx, *cz) || a.dimension != *dimension);
            let record = records.get_mut(&(dimension.0, *cx, *cz));
            if unchanged && !moved && record.is_none() {
                continue;
            }
            let bytes = cubit_nbt::to_vec(&NamedTag::new(Tag::Compound(c.clone())), Flavor::Bedrock)
                .map_err(|e| refused(e.to_string()))?;
            let key = actor_key(storage_key_of(*id));
            if let Some(record) = record {
                // One of a record of its own that comes into such a chunk leaves it.
                if own_record(id) {
                    out.changes.push(Change::Delete(key));
                }
                record.extend_from_slice(&bytes);
                if unchanged && !moved {
                    continue;
                }
            } else {
                out.changes.push(Change::Put(key, bytes));
            }
            if before.contains_key(id) {
                out.rewritten += 1;
            } else {
                out.added += 1;
            }
        }
        // Each chunk's list: its entities that stay, in their order, then those new to it.
        let mut now: BTreeMap<(i32, i32, i32), Vec<[u8; 8]>> = lists.clone();
        // Those removed leave; a key without a record is left as the world has it.
        for list in now.values_mut() {
            list.retain(|k| !removed_set.contains(&crate::actors::unique_id_of(*k)));
        }
        for (dimension, (cx, cz), id, _) in &puts {
            let key = storage_key_of(*id);
            let in_record = records.contains_key(&(dimension.0, *cx, *cz));
            // An entity of the world staged in another chunk than its own leaves its list.
            for (place, list) in &mut now {
                if in_record || *place != (dimension.0, *cx, *cz) {
                    list.retain(|k| *k != key);
                }
            }
            if in_record {
                continue;
            }
            let list = now.entry((dimension.0, *cx, *cz)).or_default();
            if !list.contains(&key) {
                list.push(key);
            }
        }
        for ((d, cx, cz), list) in &now {
            if lists.get(&(*d, *cx, *cz)) == Some(list) {
                continue;
            }
            out.changes.push(Change::Put(digp_key(Dimension(*d), *cx, *cz), list.concat()));
        }
        for ((d, cx, cz), record) in records {
            let key = ChunkKey::new(Dimension(d), cx, cz, tag::ENTITY).to_bytes();
            let stored = if self.db.contains(&key) { self.db.get(&key)? } else { None };
            if stored.as_deref().unwrap_or_default() != record.as_slice() {
                out.changes.push(if record.is_empty() {
                    Change::Delete(key)
                } else {
                    Change::Put(key, record)
                });
            }
        }
        Ok(out)
    }

    /// Whether a chunk is of a version that keeps its entities in one record
    /// of the chunk (tag 50): before 1.18.30, whose chunks are of version 40.
    fn keeps_entities_in_chunk(&self, dimension: Dimension, cx: i32, cz: i32) -> Result<bool> {
        for t in [tag::VERSION, tag::LEGACY_VERSION] {
            if let Some(v) = self.db.get(&ChunkKey::new(dimension, cx, cz, t).to_bytes())? {
                return Ok(v.first().is_some_and(|v| *v < 40));
            }
        }
        Ok(self.has_chunk(dimension, cx, cz))
    }
}

/// `level.dat` with its `worldStartCount` set.
pub fn with_world_start_count(level: &crate::world::LevelDat, count: i64) -> Result<crate::world::LevelDat> {
    let mut l = level.clone();
    let root = l.nbt.tag.as_compound_mut().ok_or_else(|| refused("level.dat is not a compound"))?;
    root.insert("worldStartCount", Tag::Long(count));
    Ok(l)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uuids_of_unique_ids_go_both_ways() {
        for id in [-4_294_967_294i64, -8_589_934_591, 7, i64::MIN, i64::MAX] {
            assert_eq!(unique_id_of_uuid(&uuid_of_unique_id(id)), Some(id), "{id}");
        }
        assert_eq!(unique_id_of_uuid(&[1, 2, 3, 4]), None);
    }
}
