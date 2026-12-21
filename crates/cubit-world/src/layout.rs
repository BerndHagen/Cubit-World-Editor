//! Where a world keeps its files, which changed in 26.1: the game's
//! dimensions moved from the world folder, `DIM-1` and `DIM1` into
//! `dimensions/minecraft/`, and player files into `players/`.
//!
//! Servers of the Bukkit family (CraftBukkit, Spigot, Paper) before 26.1
//! keep the Nether and the End as worlds of their own beside the main one:
//! `world_nether/DIM-1/` and `world_the_end/DIM1/`. A [`Layout`] finds those
//! folders, so the world is read and edited as one.

use std::path::{Path, PathBuf};

use cubit_nbt::{Compound, Flavor};
use cubit_session::WorldFolders;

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

/// Where a world keeps each dimension: its folders, and each dimension's
/// folder relative to their root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    folders: WorldFolders,
    data_version: i32,
    /// In [`Dimension::ALL`] order, relative to the root with `/` between
    /// folders; empty for the Overworld of a world in one folder before 26.1.
    dimensions: [String; 3],
}

impl Layout {
    /// The layout of the world in `world`. Given a folder that holds the
    /// Nether or the End of a server world, it is that world's layout.
    pub fn of(world: &Path) -> Result<Self> {
        if let Some(main) = main_of_member(world) {
            return Self::of_main(&main);
        }
        Self::of_main(world)
    }

    fn of_main(world: &Path) -> Result<Self> {
        let version = data_version(world)?;
        let siblings = split_members(world, version);
        if siblings.is_empty() {
            return Ok(Self::single(world, version));
        }
        let root = world.parent().map_or_else(PathBuf::new, Path::to_path_buf);
        let main = folder_name(world).unwrap_or_default();
        let mut members = vec![main.clone()];
        let dimensions = Dimension::ALL.map(|d| match siblings.iter().find(|(s, _)| *s == d) {
            Some((_, member)) => {
                members.push(member.clone());
                format!("{member}/{}", d.folder(version))
            }
            None => match d.folder(version) {
                "" => main.clone(),
                folder => format!("{main}/{folder}"),
            },
        });
        Ok(Self { folders: WorldFolders::split(root, members), data_version: version, dimensions })
    }

    /// A world in one folder, as the game keeps it.
    pub fn single(world: &Path, data_version: i32) -> Self {
        Self {
            folders: WorldFolders::single(world),
            data_version,
            dimensions: Dimension::ALL.map(|d| d.folder(data_version).to_owned()),
        }
    }

    /// The folder every path of the layout is relative to: the world
    /// folder, or for a server world the folder that holds its worlds.
    pub fn root(&self) -> &Path {
        self.folders.root()
    }

    /// The main world folder, with the world's `level.dat`.
    pub fn main(&self) -> PathBuf {
        self.folders.main()
    }

    pub fn folders(&self) -> &WorldFolders {
        &self.folders
    }

    /// True for a server world whose dimensions are in folders of their own.
    pub fn is_split(&self) -> bool {
        self.folders.is_split()
    }

    pub fn data_version(&self) -> i32 {
        self.data_version
    }

    /// The dimension's folder relative to [`Layout::root`]; empty for the
    /// Overworld of a world in one folder before 26.1.
    pub fn dimension_folder(&self, dimension: Dimension) -> &str {
        &self.dimensions[dimension as usize]
    }

    /// A folder of the dimension, such as `region` or `entities`, relative
    /// to [`Layout::root`].
    pub fn folder(&self, dimension: Dimension, name: &str) -> String {
        match self.dimension_folder(dimension) {
            "" => name.to_owned(),
            folder => format!("{folder}/{name}"),
        }
    }

    /// The dimension's block region folder relative to [`Layout::root`].
    pub fn region_folder(&self, dimension: Dimension) -> String {
        self.folder(dimension, "region")
    }

    /// The full path of each of the world's folders, main first.
    pub fn member_dirs(&self) -> Vec<PathBuf> {
        self.folders.members().iter().map(|m| self.folders.member_dir(m)).collect()
    }

    /// The dimension whose folder, relative to [`Layout::root`], is
    /// `folder`. A world in one folder also answers for the other layout of
    /// the game, as a world being upgraded may hold both.
    pub fn dimension_of(&self, folder: &str) -> Option<Dimension> {
        Dimension::ALL
            .into_iter()
            .find(|&d| self.dimension_folder(d) == folder)
            .or_else(|| if self.is_split() { None } else { Dimension::from_folder(folder) })
    }

    /// A path relative to the main world folder, such as `playerdata`, as
    /// a path relative to [`Layout::root`].
    pub fn from_main(&self, path: &str) -> String {
        self.folders.from_main(path)
    }
}

/// The folder's name, when it is valid Unicode.
fn folder_name(path: &Path) -> Option<String> {
    path.file_name().and_then(|n| n.to_str()).map(str::to_owned)
}

/// True when the folder holds a region file with something in it; the game
/// leaves empty ones behind.
fn has_regions(dir: &Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|entries| {
        entries.flatten().any(|e| {
            e.path().extension().is_some_and(|x| x == "mca")
                && e.metadata().is_ok_and(|m| m.is_file() && m.len() > 0)
        })
    })
}

/// The suffix of a server's world folder for a dimension, and its folder in it.
fn server_world(dimension: Dimension) -> Option<(&'static str, &'static str)> {
    match dimension {
        Dimension::Overworld => None,
        Dimension::Nether => Some(("_nether", "DIM-1")),
        Dimension::End => Some(("_the_end", "DIM1")),
    }
}

/// The dimensions a server keeps beside the main world, with their folder
/// names. Only before 26.1, when Paper and Spigot moved to the game's
/// layout, and only where the main world has no regions of that dimension
/// itself, so a world taken from a server to the game is never split.
fn split_members(main: &Path, data_version: i32) -> Vec<(Dimension, String)> {
    if data_version >= DIMENSIONS_FOLDER {
        return Vec::new();
    }
    let (Some(parent), Some(name)) = (main.parent(), folder_name(main)) else {
        return Vec::new();
    };
    Dimension::ALL
        .into_iter()
        .filter_map(|d| {
            let (suffix, folder) = server_world(d)?;
            let member = format!("{name}{suffix}");
            let sibling = parent.join(&member);
            let own = main.join(folder).join("region");
            (!has_regions(&own) && sibling.join("level.dat").is_file() && sibling.join(folder).is_dir())
                .then_some((d, member))
        })
        .collect()
}

/// For a server's Nether or End world folder, the main world it belongs to.
fn main_of_member(world: &Path) -> Option<PathBuf> {
    let name = folder_name(world)?;
    let parent = world.parent()?;
    Dimension::ALL.into_iter().find_map(|d| {
        let (suffix, _) = server_world(d)?;
        let main = parent.join(name.strip_suffix(suffix).filter(|m| !m.is_empty())?);
        let version = data_version(&main).unwrap_or(0);
        split_members(&main, version).iter().any(|(_, m)| *m == name).then_some(main)
    })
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

/// The data version that last saved the world, from its `level.dat`: 0, as
/// the game takes it, for a world of 1.8 and older, which wrote none.
pub fn data_version(world: &Path) -> Result<i32> {
    Ok(data_version_of(world, &level_data(world)?))
}

/// [`data_version`] of a `level.dat`'s data. World Downloader's `level.dat`
/// names no version, whatever its chunks are of: the chunks are asked then.
pub(crate) fn data_version_of(world: &Path, level: &cubit_nbt::Compound) -> i32 {
    let own = level.get_i64("DataVersion").and_then(|v| i32::try_from(v).ok());
    own.or_else(|| chunks_version(world)).unwrap_or(0)
}

/// The version of a chunk of the overworld, where it names one.
fn chunks_version(world: &Path) -> Option<i32> {
    let folder = ["region", "dimensions/minecraft/overworld/region"].map(|f| world.join(f));
    let folder = folder.iter().find(|f| f.is_dir())?;
    let first = std::fs::read_dir(folder)
        .ok()?
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "mca"))
        .find_map(|p| {
            let region = cubit_anvil::Region::open(&p).ok()?;
            let index = region.chunks().next()?;
            region.chunk(index).ok()??.decompress().ok()
        })?;
    let (doc, _) = cubit_nbt::from_slice_prefix(&first, Flavor::Java).ok()?;
    i32::try_from(doc.tag.as_compound()?.get_i64("DataVersion")?).ok()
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
