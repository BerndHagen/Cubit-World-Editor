use crate::{Error, NbtString, Result};

/// The type of a tag, with its on-disk id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum TagKind {
    End = 0,
    Byte = 1,
    Short = 2,
    Int = 3,
    Long = 4,
    Float = 5,
    Double = 6,
    ByteArray = 7,
    String = 8,
    List = 9,
    Compound = 10,
    IntArray = 11,
    LongArray = 12,
}

impl TagKind {
    /// The kind for an on-disk id, if valid.
    pub fn from_id(id: u8) -> Option<Self> {
        Some(match id {
            0 => Self::End,
            1 => Self::Byte,
            2 => Self::Short,
            3 => Self::Int,
            4 => Self::Long,
            5 => Self::Float,
            6 => Self::Double,
            7 => Self::ByteArray,
            8 => Self::String,
            9 => Self::List,
            10 => Self::Compound,
            11 => Self::IntArray,
            12 => Self::LongArray,
            _ => return None,
        })
    }

    /// The on-disk id.
    pub fn id(self) -> u8 {
        self as u8
    }

    /// The name used in the specification, such as `TAG_Compound`.
    pub fn name(self) -> &'static str {
        match self {
            Self::End => "TAG_End",
            Self::Byte => "TAG_Byte",
            Self::Short => "TAG_Short",
            Self::Int => "TAG_Int",
            Self::Long => "TAG_Long",
            Self::Float => "TAG_Float",
            Self::Double => "TAG_Double",
            Self::ByteArray => "TAG_Byte_Array",
            Self::String => "TAG_String",
            Self::List => "TAG_List",
            Self::Compound => "TAG_Compound",
            Self::IntArray => "TAG_Int_Array",
            Self::LongArray => "TAG_Long_Array",
        }
    }

    /// The fewest payload bytes a value of this kind can occupy.
    pub(crate) fn min_payload_size(self) -> usize {
        match self {
            Self::End => 0,
            Self::Byte | Self::Compound => 1,
            Self::Short | Self::String => 2,
            Self::Int | Self::Float | Self::ByteArray | Self::IntArray | Self::LongArray => 4,
            Self::List => 5,
            Self::Long | Self::Double => 8,
        }
    }
}

/// A value in an NBT document.
#[derive(Clone, Debug, PartialEq)]
pub enum Tag {
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    ByteArray(Vec<i8>),
    String(NbtString),
    List(List),
    Compound(Compound),
    IntArray(Vec<i32>),
    LongArray(Vec<i64>),
}

impl Tag {
    /// This value's kind.
    pub fn kind(&self) -> TagKind {
        match self {
            Self::Byte(_) => TagKind::Byte,
            Self::Short(_) => TagKind::Short,
            Self::Int(_) => TagKind::Int,
            Self::Long(_) => TagKind::Long,
            Self::Float(_) => TagKind::Float,
            Self::Double(_) => TagKind::Double,
            Self::ByteArray(_) => TagKind::ByteArray,
            Self::String(_) => TagKind::String,
            Self::List(_) => TagKind::List,
            Self::Compound(_) => TagKind::Compound,
            Self::IntArray(_) => TagKind::IntArray,
            Self::LongArray(_) => TagKind::LongArray,
        }
    }

    /// The compound, if this is one.
    pub fn as_compound(&self) -> Option<&Compound> {
        match self {
            Self::Compound(c) => Some(c),
            _ => None,
        }
    }

    /// The compound, mutably, if this is one.
    pub fn as_compound_mut(&mut self) -> Option<&mut Compound> {
        match self {
            Self::Compound(c) => Some(c),
            _ => None,
        }
    }

    /// The list, if this is one.
    pub fn as_list(&self) -> Option<&List> {
        match self {
            Self::List(l) => Some(l),
            _ => None,
        }
    }

    /// The text of a string tag that holds text.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(s) => s.as_str(),
            _ => None,
        }
    }

    /// Any integer tag widened to `i64`.
    pub fn as_i64(&self) -> Option<i64> {
        match *self {
            Self::Byte(v) => Some(v.into()),
            Self::Short(v) => Some(v.into()),
            Self::Int(v) => Some(v.into()),
            Self::Long(v) => Some(v),
            _ => None,
        }
    }

    /// Any number tag as `f64`; a long past 2^53 loses its last digits.
    #[allow(clippy::cast_precision_loss)]
    pub fn as_f64(&self) -> Option<f64> {
        match *self {
            Self::Float(v) => Some(v.into()),
            Self::Double(v) => Some(v),
            _ => self.as_i64().map(|v| v as f64),
        }
    }
}

/// A list whose items all share one kind.
///
/// The element kind of an empty list is kept, because the game writes empty
/// lists with different declared kinds and an exact round trip must repeat it.
#[derive(Clone, Debug, PartialEq)]
pub struct List {
    kind: TagKind,
    items: Vec<Tag>,
}

impl List {
    /// An empty list with a declared element kind.
    pub fn empty(kind: TagKind) -> Self {
        Self { kind, items: Vec::new() }
    }

    /// A list of `items`. An empty vector gives an empty list of kind End.
    pub fn from_items(items: Vec<Tag>) -> Result<Self> {
        let kind = items.first().map_or(TagKind::End, Tag::kind);
        if let Some(bad) = items.iter().find(|item| item.kind() != kind) {
            return Err(Error::ListKindMismatch { expected: kind, found: bad.kind() });
        }
        Ok(Self { kind, items })
    }

    pub(crate) fn from_parts(kind: TagKind, items: Vec<Tag>) -> Self {
        debug_assert!(items.iter().all(|item| item.kind() == kind));
        Self { kind, items }
    }

    /// The declared element kind.
    pub fn kind(&self) -> TagKind {
        self.kind
    }

    /// The items.
    pub fn items(&self) -> &[Tag] {
        &self.items
    }

    /// The number of items.
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// True when the list has no items.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Iterates over the items.
    pub fn iter(&self) -> std::slice::Iter<'_, Tag> {
        self.items.iter()
    }

    /// Appends an item. An empty list of kind End adopts the item's kind.
    pub fn push(&mut self, item: Tag) -> Result<()> {
        if self.items.is_empty() && self.kind == TagKind::End {
            self.kind = item.kind();
        }
        if item.kind() != self.kind {
            return Err(Error::ListKindMismatch { expected: self.kind, found: item.kind() });
        }
        self.items.push(item);
        Ok(())
    }

    /// Inserts an item at `index`, shifting later items up. An empty list of
    /// kind End adopts the item's kind.
    ///
    /// # Panics
    ///
    /// When `index` is greater than the list's length, as [`Vec::insert`] does.
    pub fn insert(&mut self, index: usize, item: Tag) -> Result<()> {
        if self.items.is_empty() && self.kind == TagKind::End {
            self.kind = item.kind();
        }
        if item.kind() != self.kind {
            return Err(Error::ListKindMismatch { expected: self.kind, found: item.kind() });
        }
        self.items.insert(index, item);
        Ok(())
    }

    /// Keeps only the items `keep` accepts, in their order. The declared
    /// kind stays, even when no item is left.
    pub fn retain(&mut self, keep: impl FnMut(&Tag) -> bool) {
        self.items.retain(keep);
    }

    /// Mutable access to an item. Replacing it with another kind is not possible through this.
    pub fn get_mut(&mut self, index: usize) -> Option<ListItemMut<'_>> {
        let kind = self.kind;
        self.items.get_mut(index).map(|tag| ListItemMut { kind, tag })
    }
}

/// A mutable list item that must keep the list's element kind.
#[derive(Debug)]
pub struct ListItemMut<'a> {
    kind: TagKind,
    tag: &'a mut Tag,
}

impl<'a> ListItemMut<'a> {
    /// The current value.
    pub fn get(&self) -> &Tag {
        self.tag
    }

    /// Replaces the value with one of the same kind.
    pub fn set(&mut self, value: Tag) -> Result<Tag> {
        if value.kind() != self.kind {
            return Err(Error::ListKindMismatch { expected: self.kind, found: value.kind() });
        }
        Ok(std::mem::replace(self.tag, value))
    }

    /// The compound, mutably, when the list holds compounds.
    pub fn as_compound_mut(&mut self) -> Option<&mut Compound> {
        self.tag.as_compound_mut()
    }

    /// What the item holds, mutably, for a change inside it: the item
    /// itself keeps its kind, so the list keeps its own.
    pub fn into_inner(self) -> Option<Inner<'a>> {
        match self.tag {
            Tag::Compound(c) => Some(Inner::Compound(c)),
            Tag::List(l) => Some(Inner::List(l)),
            Tag::ByteArray(v) => Some(Inner::Bytes(v)),
            Tag::IntArray(v) => Some(Inner::Ints(v)),
            Tag::LongArray(v) => Some(Inner::Longs(v)),
            _ => None,
        }
    }
}

/// The contents of a tag that holds others, to change inside it without
/// changing its kind.
#[derive(Debug)]
pub enum Inner<'a> {
    Compound(&'a mut Compound),
    List(&'a mut List),
    Bytes(&'a mut Vec<i8>),
    Ints(&'a mut Vec<i32>),
    Longs(&'a mut Vec<i64>),
}

impl<'a> Inner<'a> {
    /// The contents of `tag`, when it holds others.
    pub fn of(tag: &'a mut Tag) -> Option<Self> {
        match tag {
            Tag::Compound(c) => Some(Self::Compound(c)),
            Tag::List(l) => Some(Self::List(l)),
            Tag::ByteArray(v) => Some(Self::Bytes(v)),
            Tag::IntArray(v) => Some(Self::Ints(v)),
            Tag::LongArray(v) => Some(Self::Longs(v)),
            _ => None,
        }
    }
}

impl<'a> IntoIterator for &'a List {
    type Item = &'a Tag;
    type IntoIter = std::slice::Iter<'a, Tag>;

    fn into_iter(self) -> Self::IntoIter {
        self.items.iter()
    }
}

/// Named entries in their on-disk order.
///
/// Lookups follow the game: when a key appears more than once, the last
/// occurrence wins.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Compound {
    entries: Vec<(NbtString, Tag)>,
}

impl Compound {
    /// An empty compound.
    pub fn new() -> Self {
        Self::default()
    }

    /// The number of entries.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// True when there are no entries.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Iterates over the entries in order.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = (&NbtString, &Tag)> {
        self.entries.iter().map(|(k, v)| (k, v))
    }

    fn position(&self, key: &str) -> Option<usize> {
        self.entries.iter().rposition(|(k, _)| k.matches(key))
    }

    /// The value for `key`.
    pub fn get(&self, key: &str) -> Option<&Tag> {
        self.position(key).map(|i| &self.entries[i].1)
    }

    /// The value for `key`, mutably.
    pub fn get_mut(&mut self, key: &str) -> Option<&mut Tag> {
        self.position(key).map(|i| &mut self.entries[i].1)
    }

    /// True when `key` is present.
    pub fn contains_key(&self, key: &str) -> bool {
        self.position(key).is_some()
    }

    /// Sets `key`, keeping its position when it already exists. Returns the old value.
    pub fn insert(&mut self, key: impl Into<NbtString>, value: Tag) -> Option<Tag> {
        let key = key.into();
        let existing = self.entries.iter().rposition(|(k, _)| *k == key);
        match existing {
            Some(i) => Some(std::mem::replace(&mut self.entries[i].1, value)),
            None => {
                self.entries.push((key, value));
                None
            }
        }
    }

    /// Removes every entry for `key` and returns the value that was in effect.
    pub fn remove(&mut self, key: &str) -> Option<Tag> {
        let last = self.position(key)?;
        let (_, value) = self.entries.remove(last);
        self.entries.retain(|(k, _)| !k.matches(key));
        Some(value)
    }

    pub(crate) fn push_raw(&mut self, key: NbtString, value: Tag) {
        self.entries.push((key, value));
    }

    /// An integer entry of any width, widened to `i64`.
    pub fn get_i64(&self, key: &str) -> Option<i64> {
        self.get(key)?.as_i64()
    }

    /// A string entry's text.
    pub fn get_str(&self, key: &str) -> Option<&str> {
        self.get(key)?.as_str()
    }

    /// A compound entry.
    pub fn get_compound(&self, key: &str) -> Option<&Compound> {
        self.get(key)?.as_compound()
    }

    /// A list entry.
    pub fn get_list(&self, key: &str) -> Option<&List> {
        self.get(key)?.as_list()
    }
}
