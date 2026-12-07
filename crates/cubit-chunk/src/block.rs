use std::fmt;

use cubit_nbt::{Compound, Tag};

use crate::ChunkError;

/// A block with its properties, such as `minecraft:oak_stairs[facing=east,half=top]`.
///
/// Properties keep the order they were stored in, so a state writes back
/// exactly as it was read.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct BlockState {
    pub name: String,
    pub properties: Vec<(String, String)>,
}

impl BlockState {
    /// A state without properties.
    pub fn new(name: impl Into<String>) -> Self {
        Self { name: name.into(), properties: Vec::new() }
    }

    /// The value of one property.
    pub fn property(&self, key: &str) -> Option<&str> {
        self.properties.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }

    /// Reads a palette entry: `{Name: "...", Properties: {key: "value", ...}}`.
    /// Other fields, which only tools write, are not part of the state; a
    /// chunk keeps them by writing stored entries back as they were.
    pub fn from_nbt(tag: &Tag) -> Result<Self, ChunkError> {
        let compound =
            tag.as_compound().ok_or_else(|| ChunkError::malformed("a palette entry is not a compound"))?;
        let name =
            compound.get_str("Name").ok_or_else(|| ChunkError::malformed("a palette entry has no Name"))?;
        let mut properties = Vec::new();
        if let Some(props) = compound.get("Properties") {
            let props = props
                .as_compound()
                .ok_or_else(|| ChunkError::malformed(format!("{name}: Properties is not a compound")))?;
            for (key, value) in props.iter() {
                let (Some(key), Some(value)) = (key.as_str(), value.as_str()) else {
                    return Err(ChunkError::malformed(format!("{name}: a property is not text")));
                };
                properties.push((key.to_owned(), value.to_owned()));
            }
        }
        Ok(Self { name: name.to_owned(), properties })
    }

    /// The palette entry, in the game's order: Properties when there are
    /// any, then Name. Every version from 1.13 to 1.21 writes them so.
    pub fn to_nbt(&self) -> Tag {
        let mut compound = Compound::new();
        if !self.properties.is_empty() {
            let mut props = Compound::new();
            for (key, value) in &self.properties {
                props.insert(key.as_str(), Tag::String(value.as_str().into()));
            }
            compound.insert("Properties", Tag::Compound(props));
        }
        compound.insert("Name", Tag::String(self.name.as_str().into()));
        Tag::Compound(compound)
    }
}

impl fmt::Display for BlockState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.name)?;
        if !self.properties.is_empty() {
            f.write_str("[")?;
            for (i, (key, value)) in self.properties.iter().enumerate() {
                if i > 0 {
                    f.write_str(",")?;
                }
                write!(f, "{key}={value}")?;
            }
            f.write_str("]")?;
        }
        Ok(())
    }
}
