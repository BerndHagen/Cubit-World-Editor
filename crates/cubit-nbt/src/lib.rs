//! Exact, lossless NBT codec for Minecraft Java and Bedrock data.
//!
//! The codec guarantees that reading a document and writing it back with the
//! same [`Flavor`] produces the original bytes. Compound entry order, the
//! declared element type of empty lists, float bit patterns and strings that
//! are not canonically encoded are all preserved.
//!
//! ```
//! use cubit_nbt::{from_slice, to_vec, Flavor};
//!
//! // The "hello world" example from the NBT specification.
//! let bytes = b"\x0a\x00\x0bhello world\x08\x00\x04name\x00\x09Bananrama\x00";
//! let doc = from_slice(bytes, Flavor::Java).unwrap();
//! let root = doc.tag.as_compound().unwrap();
//! assert_eq!(root.get_str("name"), Some("Bananrama"));
//! assert_eq!(to_vec(&doc, Flavor::Java).unwrap(), bytes);
//! ```

mod error;
mod mutf8;
mod read;
pub mod snbt;
mod string;
mod tag;
mod write;

pub use error::{Error, Result};
pub use read::{from_slice, from_slice_prefix};
pub use string::NbtString;
pub use tag::{Compound, Inner, List, ListItemMut, Tag, TagKind};
pub use write::{to_vec, write_into};

/// The byte layout of an NBT document.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Flavor {
    /// Java Edition: big-endian numbers, modified UTF-8 strings.
    Java,
    /// Bedrock Edition files (LevelDB values, `level.dat`, `.mcstructure`):
    /// little-endian numbers, UTF-8 strings.
    Bedrock,
}

/// The deepest nesting of lists and compounds accepted, matching the game's own limit.
pub const MAX_DEPTH: usize = 512;

/// A root tag together with its name, as stored in NBT files.
#[derive(Clone, Debug, PartialEq)]
pub struct NamedTag {
    /// The root name. Java chunk and level files use an empty name.
    pub name: NbtString,
    /// The root value, normally a compound.
    pub tag: Tag,
}

impl NamedTag {
    /// Creates a root tag with an empty name.
    pub fn new(tag: Tag) -> Self {
        Self { name: NbtString::default(), tag }
    }
}
