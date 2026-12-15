use cubit_nbt::{Compound, NamedTag, Tag};

use crate::ChunkError;
use crate::chunk::compounds;

/// A block entity: a chest, sign, spawner or other block with data of its own.
#[derive(Clone, Copy, Debug)]
pub struct BlockEntity<'a>(&'a Compound);

impl<'a> BlockEntity<'a> {
    pub(crate) fn new(nbt: &'a Compound) -> Self {
        Self(nbt)
    }

    /// Its type, such as `minecraft:chest`.
    pub fn id(&self) -> Option<&'a str> {
        self.0.get_str("id")
    }

    /// Its block position in world coordinates.
    pub fn position(&self) -> Option<[i32; 3]> {
        let get = |k| match self.0.get(k) {
            Some(Tag::Int(v)) => Some(*v),
            _ => None,
        };
        Some([get("x")?, get("y")?, get("z")?])
    }

    /// All of its data.
    pub fn nbt(&self) -> &'a Compound {
        self.0
    }
}

/// A mob, item, minecart or other entity.
#[derive(Clone, Copy, Debug)]
pub struct Entity<'a>(&'a Compound);

impl<'a> Entity<'a> {
    pub(crate) fn new(nbt: &'a Compound) -> Self {
        Self(nbt)
    }

    /// Its type, such as `minecraft:villager`.
    pub fn id(&self) -> Option<&'a str> {
        self.0.get_str("id")
    }

    /// The position an entity's data gives, in world coordinates.
    pub fn position_of(nbt: &Compound) -> Option<[f64; 3]> {
        Entity(nbt).position()
    }

    /// Its position in world coordinates.
    pub fn position(&self) -> Option<[f64; 3]> {
        let pos = self.0.get_list("Pos")?;
        let mut out = [0.0; 3];
        if pos.len() != 3 {
            return None;
        }
        for (slot, tag) in out.iter_mut().zip(pos.iter()) {
            *slot = match tag {
                Tag::Double(v) => *v,
                Tag::Float(v) => f64::from(*v),
                _ => return None,
            };
        }
        Some(out)
    }

    /// Its UUID as four integers, as stored since 1.16.
    pub fn uuid(&self) -> Option<[i32; 4]> {
        match self.0.get("UUID") {
            Some(Tag::IntArray(v)) if v.len() == 4 => Some([v[0], v[1], v[2], v[3]]),
            _ => None,
        }
    }

    /// Entities riding this one.
    pub fn passengers(&self) -> impl Iterator<Item = Entity<'a>> {
        compounds(self.0.get_list("Passengers")).map(Entity::new)
    }

    /// All of its data.
    pub fn nbt(&self) -> &'a Compound {
        self.0
    }
}

/// An entity chunk from the `entities` folder, used since 1.17.
#[derive(Clone, Debug, PartialEq)]
pub struct EntityChunk {
    doc: NamedTag,
    data_version: i32,
    x: i32,
    z: i32,
}

impl EntityChunk {
    /// Decodes an entity chunk as read from a region file.
    pub fn from_nbt(doc: NamedTag) -> Result<Self, ChunkError> {
        let root = doc
            .tag
            .as_compound()
            .ok_or_else(|| ChunkError::malformed("the entity chunk is not a compound"))?;
        let data_version = match root.get("DataVersion") {
            Some(Tag::Int(v)) => *v,
            _ => return Err(ChunkError::malformed("DataVersion is missing")),
        };
        let (x, z) = match root.get("Position") {
            Some(Tag::IntArray(p)) if p.len() == 2 => (p[0], p[1]),
            _ => return Err(ChunkError::malformed("Position is not two integers")),
        };
        match root.get("Entities") {
            Some(Tag::List(list)) if list.is_empty() || list.iter().all(|t| t.as_compound().is_some()) => {}
            _ => return Err(ChunkError::malformed("Entities is not a list of compounds")),
        }
        Ok(Self { doc, data_version, x, z })
    }

    /// The stored document, as read.
    pub fn nbt(&self) -> &NamedTag {
        &self.doc
    }

    pub fn data_version(&self) -> i32 {
        self.data_version
    }

    /// The chunk's position in chunks.
    pub fn position(&self) -> (i32, i32) {
        (self.x, self.z)
    }

    /// The entities, not counting passengers.
    pub fn entities(&self) -> impl Iterator<Item = Entity<'_>> {
        let root = self.doc.tag.as_compound().expect("checked when decoded");
        compounds(root.get_list("Entities")).map(Entity::new)
    }

    /// An entity chunk with no entities, as the game writes one.
    pub fn empty(data_version: i32, x: i32, z: i32) -> Self {
        let mut root = Compound::new();
        root.insert("Entities", Tag::List(cubit_nbt::List::empty(cubit_nbt::TagKind::End)));
        root.insert("Position", Tag::IntArray(vec![x, z]));
        root.insert("DataVersion", Tag::Int(data_version));
        Self { doc: NamedTag::new(Tag::Compound(root)), data_version, x, z }
    }

    /// Adds entities.
    pub fn push_entities(&mut self, entities: Vec<Compound>) -> Result<(), ChunkError> {
        if entities.is_empty() {
            return Ok(());
        }
        crate::chunk::push_compounds(self.root_mut(), "Entities", entities)
    }

    /// Replaces the first entity for which `which` is true, in place;
    /// returns whether there was one.
    pub fn replace_entity(&mut self, mut which: impl FnMut(&Entity<'_>) -> bool, entity: Compound) -> bool {
        crate::chunk::replace_compound(self.root_mut(), "Entities", |c| which(&Entity::new(c)), entity)
    }

    /// Removes the entities for which `remove` is true; returns how many.
    pub fn remove_entities(&mut self, remove: impl FnMut(&Entity<'_>) -> bool) -> usize {
        crate::chunk::remove_compounds(self.root_mut(), "Entities", remove)
    }

    fn root_mut(&mut self) -> &mut Compound {
        self.doc.tag.as_compound_mut().expect("checked when decoded")
    }
}
