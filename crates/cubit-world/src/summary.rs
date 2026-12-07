//! What a world library shows about each world.

use std::path::{Path, PathBuf};

use cubit_anvil::Region;
use cubit_nbt::{Compound, Flavor};

use crate::files::{read_dir, walk};
use crate::{Error, RegionKind, Result, read_nbt_bytes, region_files};

/// The game mode a world starts players in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GameMode {
    Survival,
    Creative,
    Adventure,
    Spectator,
}

impl GameMode {
    fn from_id(id: i64) -> Option<Self> {
        match id {
            0 => Some(Self::Survival),
            1 => Some(Self::Creative),
            2 => Some(Self::Adventure),
            3 => Some(Self::Spectator),
            _ => None,
        }
    }

    /// The name shown to people.
    pub fn label(self) -> &'static str {
        match self {
            Self::Survival => "Survival",
            Self::Creative => "Creative",
            Self::Adventure => "Adventure",
            Self::Spectator => "Spectator",
        }
    }
}

/// Region file and chunk counts by kind.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RegionCounts {
    pub block_files: u32,
    pub entity_files: u32,
    pub poi_files: u32,
    /// Chunks listed in the block region headers.
    pub chunks: u32,
    /// Of those, the chunks of the overworld, the Nether and the End.
    pub overworld_chunks: u32,
    pub nether_chunks: u32,
    pub end_chunks: u32,
}

/// What the library needs to show and sort a world.
#[derive(Clone, Debug, PartialEq)]
pub struct WorldSummary {
    /// The world folder.
    pub folder: PathBuf,
    /// The level name, or the folder name when the level has none.
    pub name: String,
    /// The game version that last saved the world, such as `1.21.11`.
    pub version: Option<String>,
    /// The data version number that last saved the world.
    pub data_version: Option<i32>,
    pub game_mode: Option<GameMode>,
    pub hardcore: bool,
    /// When the world was last played, in milliseconds since the Unix epoch.
    pub last_played: Option<i64>,
    pub seed: Option<i64>,
    /// The world spawn as block coordinates.
    pub spawn: Option<[i32; 3]>,
    /// `icon.png`, when the world has one.
    pub icon: Option<PathBuf>,
    /// Total size of all files in the folder.
    pub size_bytes: u64,
    pub regions: RegionCounts,
}

/// Reads a world's summary. Reads only `level.dat` and region headers.
pub fn read_summary(folder: &Path) -> Result<WorldSummary> {
    let level_path = folder.join("level.dat");
    if !level_path.is_file() {
        return Err(Error::NotAWorld { path: folder.to_owned() });
    }
    let bytes = read_nbt_bytes(&level_path)?;
    let level = cubit_nbt::from_slice_prefix(&bytes, Flavor::Java)
        .map_err(|source| Error::Nbt { path: level_path.clone(), source })?
        .0;
    let data = level
        .tag
        .as_compound()
        .and_then(|root| root.get_compound("Data"))
        .ok_or(Error::MissingLevelData { path: level_path })?;

    let folder_name = folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let icon = folder.join("icon.png");
    Ok(WorldSummary {
        folder: folder.to_owned(),
        name: data.get_str("LevelName").filter(|n| !n.trim().is_empty()).map_or(folder_name, str::to_owned),
        version: data.get_compound("Version").and_then(|v| v.get_str("Name")).map(str::to_owned),
        data_version: data.get_i64("DataVersion").and_then(|v| i32::try_from(v).ok()),
        game_mode: data.get_i64("GameType").and_then(GameMode::from_id),
        hardcore: data.get_i64("hardcore").is_some_and(|v| v != 0),
        last_played: data.get_i64("LastPlayed"),
        seed: seed(data),
        spawn: spawn(data),
        icon: icon.is_file().then_some(icon),
        size_bytes: folder_size(folder)?,
        regions: region_counts(folder)?,
    })
}

/// The spawn: `spawn.pos` since 1.21.9, `SpawnX`, `SpawnY` and `SpawnZ` before.
fn spawn(data: &Compound) -> Option<[i32; 3]> {
    if let Some(cubit_nbt::Tag::IntArray(p)) = data.get_compound("spawn").and_then(|s| s.get("pos"))
        && let [x, y, z] = p.as_slice()
    {
        return Some([*x, *y, *z]);
    }
    let int = |k| data.get_i64(k).and_then(|v| i32::try_from(v).ok());
    Some([int("SpawnX")?, int("SpawnY")?, int("SpawnZ")?])
}

/// The seed: `WorldGenSettings.seed` since 1.16, `RandomSeed` before.
fn seed(data: &Compound) -> Option<i64> {
    data.get_compound("WorldGenSettings")
        .and_then(|w| w.get_i64("seed"))
        .or_else(|| data.get_i64("RandomSeed"))
}

fn folder_size(folder: &Path) -> Result<u64> {
    let mut total = 0u64;
    walk(folder, &mut |dir| {
        for path in read_dir(dir)? {
            if let Ok(meta) = std::fs::symlink_metadata(&path)
                && meta.is_file()
            {
                total += meta.len();
            }
        }
        Ok(())
    })?;
    Ok(total)
}

fn region_counts(folder: &Path) -> Result<RegionCounts> {
    let mut counts = RegionCounts::default();
    for (kind, path) in region_files(folder)? {
        match kind {
            RegionKind::Blocks => {
                counts.block_files += 1;
                let Ok(region) = Region::open(&path) else { continue };
                let n = u32::try_from(region.chunks().count()).unwrap_or(0);
                counts.chunks += n;
                // `region` sits in the world folder, `DIM-1` or `DIM1`; other
                // dimensions, such as those of data packs, count only in the total.
                let parent = path.parent().and_then(Path::parent);
                match parent.and_then(|p| p.strip_prefix(folder).ok()).and_then(Path::to_str) {
                    Some("") => counts.overworld_chunks += n,
                    Some("DIM-1") => counts.nether_chunks += n,
                    Some("DIM1") => counts.end_chunks += n,
                    _ => {}
                }
            }
            RegionKind::Entities => counts.entity_files += 1,
            RegionKind::Poi => counts.poi_files += 1,
        }
    }
    Ok(counts)
}

/// Summaries of every world directly inside `folder`, such as a `saves` folder.
///
/// Each entry is the world folder with its summary or the reason it could
/// not be read. Subfolders without a `level.dat` are skipped.
pub fn scan_folder(folder: &Path) -> Result<Vec<(PathBuf, Result<WorldSummary>)>> {
    let mut worlds: Vec<PathBuf> =
        read_dir(folder)?.into_iter().filter(|p| p.is_dir() && p.join("level.dat").is_file()).collect();
    worlds.sort();
    Ok(worlds
        .into_iter()
        .map(|w| {
            let summary = read_summary(&w);
            (w, summary)
        })
        .collect())
}
