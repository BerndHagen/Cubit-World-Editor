//! Where a world keeps its files, which changed in 26.1: the game's
//! dimensions moved from the world folder, `DIM-1` and `DIM1` into
//! `dimensions/minecraft/`, and player files into `players/`.

use std::path::Path;

use cubit_nbt::{Compound, Flavor};

use crate::{Error, Result, read_nbt_bytes};

/// The first data version with the 26.1 layout: 26.1 Snapshot 6.
pub const DIMENSIONS_FOLDER: i32 = 4774;

/// One of the game's three dimensions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Dimension {
    Overworld,
    Nether,
    End,
}

impl Dimension {
    pub const ALL: [Self; 3] = [Self::Overworld, Self::Nether, Self::End];

    /// A short stable name: `overworld`, `nether` or `end`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Overworld => "overworld",
            Self::Nether => "nether",
            Self::End => "end",
        }
    }

    /// The dimension with this [`Dimension::name`].
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|d| d.name() == name)
    }

    /// The dimension's folder inside a world saved at `data_version`, with
    /// `/` between folders; empty for the overworld before 26.1.
    pub fn folder(self, data_version: i32) -> &'static str {
        match (self, data_version >= DIMENSIONS_FOLDER) {
            (Self::Overworld, false) => "",
            (Self::Nether, false) => "DIM-1",
            (Self::End, false) => "DIM1",
            (Self::Overworld, true) => "dimensions/minecraft/overworld",
            (Self::Nether, true) => "dimensions/minecraft/the_nether",
            (Self::End, true) => "dimensions/minecraft/the_end",
        }
    }

    /// The block region folder inside a world saved at `data_version`.
    pub fn region_folder(self, data_version: i32) -> String {
        match self.folder(data_version) {
            "" => "region".to_owned(),
            folder => format!("{folder}/region"),
        }
    }

    /// The dimension whose folder, relative to the world, is `folder`, in
    /// either layout. Data pack dimensions have none.
    pub fn from_folder(folder: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|d| [0, DIMENSIONS_FOLDER].iter().any(|&v| d.folder(v) == folder))
    }
}

/// The `Data` compound of a world's `level.dat`.
pub fn level_data(world: &Path) -> Result<Compound> {
    let path = world.join("level.dat");
    if !path.is_file() {
        return Err(Error::NotAWorld { path: world.to_owned() });
    }
    let bytes = read_nbt_bytes(&path)?;
    let level = cubit_nbt::from_slice_prefix(&bytes, Flavor::Java)
        .map_err(|source| Error::Nbt { path: path.clone(), source })?
        .0;
    level
        .tag
        .as_compound()
        .and_then(|root| root.get_compound("Data"))
        .cloned()
        .ok_or(Error::MissingLevelData { path })
}

/// The data version that last saved the world, from its `level.dat`;
/// `None` when it has none.
pub fn data_version(world: &Path) -> Result<Option<i32>> {
    Ok(level_data(world)?.get_i64("DataVersion").and_then(|v| i32::try_from(v).ok()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dimensions_moved_in_26_1() {
        let before = DIMENSIONS_FOLDER - 1;
        assert_eq!(Dimension::Overworld.region_folder(before), "region");
        assert_eq!(Dimension::Nether.region_folder(before), "DIM-1/region");
        assert_eq!(Dimension::End.region_folder(DIMENSIONS_FOLDER), "dimensions/minecraft/the_end/region");
        assert_eq!(Dimension::from_folder(""), Some(Dimension::Overworld));
        assert_eq!(Dimension::from_folder("dimensions/minecraft/the_nether"), Some(Dimension::Nether));
        assert_eq!(Dimension::from_folder("dimensions/pack/moon"), None);
    }
}
