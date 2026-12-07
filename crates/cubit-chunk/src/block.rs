use std::fmt;

use cubit_nbt::{Compound, Tag};

use crate::ChunkError;

/// A block with its properties, such as `minecraft:oak_stairs[facing=east,half=top]`.
///
/// Properties keep the order they were stored in, so a state writes back
/// exactly as it was read. They are a map all the same: two states with the
/// same properties in another order are equal and hash alike, as the game
/// writes them in its own order and tables list them in another.
#[derive(Clone, Debug)]
pub struct BlockState {
    pub name: String,
    pub properties: Vec<(String, String)>,
}

impl PartialEq for BlockState {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
            && self.properties.len() == other.properties.len()
            && self.properties.iter().all(|(k, v)| other.property(k) == Some(v.as_str()))
    }
}

impl Eq for BlockState {}

impl std::hash::Hash for BlockState {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};
        self.name.hash(state);
        // Each property hashed alone and summed, so the order does not count.
        let pairs = BuildHasherDefault::<DefaultHasher>::default();
        let sum = self.properties.iter().fold(0u64, |sum, pair| sum.wrapping_add(pairs.hash_one(pair)));
        sum.hash(state);
    }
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

    /// Reads a palette entry in any form the game has written:
    ///
    /// - `{Name: "...", Properties: {key: "value", ...}}`, from 1.13 on;
    /// - `{id: "...", properties: {...}}`, since 26.3 (data version
    ///   [`ID_PALETTE`]), where `properties` is left out for the block's
    ///   default state;
    /// - `"minecraft:water"`: the default state by its id alone, since 26.3,
    ///   or `{"": "minecraft:water"}` when the palette list also holds
    ///   compounds and so wraps its strings.
    ///
    /// A state read without properties is the block's default state only in
    /// the 26.3 forms; before, it is a block that has no properties. Other
    /// fields, which only tools write, are not part of the state; a chunk
    /// keeps them by writing stored entries back as they were.
    pub fn from_nbt(tag: &Tag) -> Result<Self, ChunkError> {
        let compound = match tag {
            Tag::String(id) => return Ok(Self::new(id.to_string())),
            Tag::Compound(c) => c,
            _ => return Err(ChunkError::malformed("a palette entry is neither a compound nor a block id")),
        };
        if compound.len() == 1
            && let Some(id) = compound.get_str("")
        {
            return Ok(Self::new(id));
        }
        let (name_key, properties_key) =
            if compound.contains_key("id") { ("id", "properties") } else { ("Name", "Properties") };
        let name = compound
            .get_str(name_key)
            .ok_or_else(|| ChunkError::malformed("a palette entry has no id or Name"))?;
        let mut properties = Vec::new();
        if let Some(props) = compound.get(properties_key) {
            let props = props.as_compound().ok_or_else(|| {
                ChunkError::malformed(format!("{name}: {properties_key} is not a compound"))
            })?;
            for (key, value) in props.iter() {
                let (Some(key), Some(value)) = (key.as_str(), value.as_str()) else {
                    return Err(ChunkError::malformed(format!("{name}: a property is not text")));
                };
                properties.push((key.to_owned(), value.to_owned()));
            }
        }
        Ok(Self { name: name.to_owned(), properties })
    }

    /// The palette entry as the game writes it at `data_version`.
    ///
    /// Before 26.3: Properties when there are any, then Name, as every
    /// version from 1.13 to 26.2 orders them. Since 26.3: the id alone for a
    /// state without properties, else `{id, properties}`. A state without
    /// properties stands for the block's default state there, so callers
    /// leave properties out exactly when the state is the default one; the
    /// palette list wraps ids when it also holds compounds.
    pub fn to_nbt(&self, data_version: i32) -> Tag {
        let properties = || {
            let mut props = Compound::new();
            for (key, value) in &self.properties {
                props.insert(key.as_str(), Tag::String(value.as_str().into()));
            }
            Tag::Compound(props)
        };
        let mut compound = Compound::new();
        if data_version >= ID_PALETTE {
            if self.properties.is_empty() {
                return Tag::String(self.name.as_str().into());
            }
            compound.insert("id", Tag::String(self.name.as_str().into()));
            compound.insert("properties", properties());
        } else {
            if !self.properties.is_empty() {
                compound.insert("Properties", properties());
            }
            compound.insert("Name", Tag::String(self.name.as_str().into()));
        }
        Tag::Compound(compound)
    }
}

/// The first data version whose palettes use `id` and `properties` and store
/// default states by their id alone: 26.3 Snapshot 7.
pub const ID_PALETTE: i32 = 5009;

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

impl std::str::FromStr for BlockState {
    type Err = ChunkError;

    /// Reads a state as players write it: `oak_stairs[facing=east,half=top]`.
    /// A name without a namespace is in `minecraft:`.
    fn from_str(text: &str) -> Result<Self, ChunkError> {
        let bad = || {
            ChunkError::malformed(format!(
                "{text:?} is not a block state such as stone or oak_stairs[facing=east]"
            ))
        };
        let text = text.trim();
        let (name, props) = match text.split_once('[') {
            Some((name, rest)) => (name, Some(rest.strip_suffix(']').ok_or_else(bad)?)),
            None => (text, None),
        };
        let valid =
            |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "_-.:/".contains(c));
        if !valid(name) || name.matches(':').count() > 1 {
            return Err(bad());
        }
        let name = if name.contains(':') { name.to_owned() } else { format!("minecraft:{name}") };
        let mut properties = Vec::new();
        for pair in props.into_iter().flat_map(|p| p.split(',')).filter(|p| !p.trim().is_empty()) {
            let (key, value) = pair.split_once('=').ok_or_else(bad)?;
            let (key, value) = (key.trim(), value.trim());
            if !valid(key) || !valid(value) || properties.iter().any(|(k, _)| k == key) {
                return Err(bad());
            }
            properties.push((key.to_owned(), value.to_owned()));
        }
        Ok(Self { name, properties })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn compound(entries: &[(&str, Tag)]) -> Tag {
        let mut c = Compound::new();
        for (k, v) in entries {
            c.insert(*k, v.clone());
        }
        Tag::Compound(c)
    }

    fn text(s: &str) -> Tag {
        Tag::String(s.into())
    }

    #[test]
    fn reads_every_palette_entry_form() {
        let lichen = BlockState {
            name: "minecraft:glow_lichen".into(),
            properties: vec![("up".into(), "true".into()), ("down".into(), "false".into())],
        };
        let props = compound(&[("up", text("true")), ("down", text("false"))]);
        // 1.13 to 26.2.
        let old = compound(&[("Properties", props.clone()), ("Name", text("minecraft:glow_lichen"))]);
        assert_eq!(BlockState::from_nbt(&old).unwrap(), lichen);
        // 26.3, as the game writes it: id first.
        let new = compound(&[("id", text("minecraft:glow_lichen")), ("properties", props)]);
        assert_eq!(BlockState::from_nbt(&new).unwrap(), lichen);
        // Default states: the id alone, wrapped in a list of compounds, or without properties.
        let water = BlockState::new("minecraft:water");
        for tag in [
            text("minecraft:water"),
            compound(&[("", text("minecraft:water"))]),
            compound(&[("id", text("minecraft:water"))]),
        ] {
            assert_eq!(BlockState::from_nbt(&tag).unwrap(), water, "{tag:?}");
        }
        assert!(BlockState::from_nbt(&Tag::Int(1)).is_err());
        assert!(BlockState::from_nbt(&compound(&[("properties", compound(&[]))])).is_err());
    }

    #[test]
    fn property_order_does_not_count() {
        use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};
        let a: BlockState = "oak_stairs[facing=east,half=top]".parse().unwrap();
        let b: BlockState = "oak_stairs[half=top,facing=east]".parse().unwrap();
        let hash = |s: &BlockState| BuildHasherDefault::<DefaultHasher>::default().hash_one(s);
        assert_eq!(a, b);
        assert_eq!(hash(&a), hash(&b));
        assert_ne!(a, "oak_stairs[facing=east,half=bottom]".parse::<BlockState>().unwrap());
        assert_ne!(a, "oak_stairs[facing=east]".parse::<BlockState>().unwrap());
    }

    #[test]
    fn writes_the_form_of_the_data_version() {
        let lichen = BlockState {
            name: "minecraft:glow_lichen".into(),
            properties: vec![("up".into(), "true".into())],
        };
        let props = compound(&[("up", text("true"))]);
        assert_eq!(
            lichen.to_nbt(ID_PALETTE - 1),
            compound(&[("Properties", props.clone()), ("Name", text("minecraft:glow_lichen"))])
        );
        assert_eq!(
            lichen.to_nbt(ID_PALETTE),
            compound(&[("id", text("minecraft:glow_lichen")), ("properties", props)])
        );
        let water = BlockState::new("minecraft:water");
        assert_eq!(water.to_nbt(ID_PALETTE - 1), compound(&[("Name", text("minecraft:water"))]));
        assert_eq!(water.to_nbt(ID_PALETTE), text("minecraft:water"));
    }

    #[test]
    fn parses_states_as_players_write_them() {
        let stairs: BlockState = "oak_stairs[facing=east, half=top]".parse().unwrap();
        assert_eq!(stairs.name, "minecraft:oak_stairs");
        assert_eq!(stairs.property("half"), Some("top"));
        assert_eq!(stairs.to_string(), "minecraft:oak_stairs[facing=east,half=top]");
        assert_eq!("mymod:thing".parse::<BlockState>().unwrap().name, "mymod:thing");
        for bad in ["", "stone[", "stone[facing]", "a:b:c", "stone[x=1,x=2]", "st one"] {
            assert!(bad.parse::<BlockState>().is_err(), "{bad:?}");
        }
    }
}
