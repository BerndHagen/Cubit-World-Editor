//! What a world library shows about each world.

use std::path::{Path, PathBuf};

use cubit_anvil::Region;
use cubit_nbt::{Compound, Flavor};

use crate::files::{read_dir, walk};
use crate::{Layout, RegionKind, Result, level_data, read_nbt_bytes, region_files};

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
    /// For a world of before 1.13 that Cubit edits, which Minecraft it
    /// writes it for, such as `1.8` ([`crate::old_world::era`]).
    pub era: Option<String>,
    pub game_mode: Option<GameMode>,
    pub hardcore: bool,
    /// When the world was last played, in milliseconds since the Unix epoch.
    pub last_played: Option<i64>,
    pub seed: Option<i64>,
    /// The world spawn as block coordinates.
    pub spawn: Option<[i32; 3]>,
    /// `icon.png`, when the world has one.
    pub icon: Option<PathBuf>,
    /// Total size of all files in the world's folders.
    pub size_bytes: u64,
    pub regions: RegionCounts,
    /// For a server world before 26.1, the folders beside it that hold its
    /// Nether and End, such as `world_nether`; empty for a world in one folder.
    pub dimension_folders: Vec<PathBuf>,
}

/// Reads a world's summary. Reads only `level.dat`, since 26.1 also the
/// world generation settings, and region headers.
pub fn read_summary(folder: &Path) -> Result<WorldSummary> {
    let data = &level_data(folder)?;
    let layout = Layout::of(folder)?;
    let mut size_bytes = 0;
    for member in layout.member_dirs() {
        size_bytes += folder_size(&member)?;
    }

    let folder_name = folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let icon = folder.join("icon.png");
    let data_version = crate::layout::data_version_of(folder, data);
    Ok(WorldSummary {
        folder: folder.to_owned(),
        name: data.get_str("LevelName").filter(|n| !n.trim().is_empty()).map_or(folder_name, str::to_owned),
        // Minecraft 1.8 and older did not write which version saved a world.
        version: data.get_compound("Version").and_then(|v| v.get_str("Name")).map(str::to_owned).or_else(
            || match data_version {
                0 => Some("1.8 or older".to_owned()),
                // World Downloader names none; the chunks' version tells it.
                v => cubit_registry::version_name(v).map(str::to_owned),
            },
        ),
        data_version: Some(data_version),
        era: crate::old_world::era(folder)?.map(cubit_datafix::numeric::Era::name),
        game_mode: data.get_i64("GameType").and_then(GameMode::from_id),
        hardcore: hardcore(data),
        last_played: data.get_i64("LastPlayed"),
        seed: seed(folder, data),
        spawn: spawn(data),
        icon: icon.is_file().then_some(icon),
        size_bytes,
        regions: region_counts(&layout)?,
        dimension_folders: layout.member_dirs().into_iter().skip(1).collect(),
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

/// Hardcore: `difficulty_settings.hardcore` since 26.1, `hardcore` before.
fn hardcore(data: &Compound) -> bool {
    data.get_compound("difficulty_settings")
        .and_then(|d| d.get_i64("hardcore"))
        .or_else(|| data.get_i64("hardcore"))
        .is_some_and(|v| v != 0)
}

/// The seed: since 26.1 in `data/minecraft/world_gen_settings.dat`;
/// `WorldGenSettings.seed` in `level.dat` from 1.16, `RandomSeed` before.
fn seed(folder: &Path, data: &Compound) -> Option<i64> {
    let settings = || -> Option<i64> {
        let bytes = read_nbt_bytes(&folder.join("data/minecraft/world_gen_settings.dat")).ok()?;
        let doc = cubit_nbt::from_slice_prefix(&bytes, Flavor::Java).ok()?.0;
        doc.tag.as_compound()?.get_compound("data")?.get_i64("seed")
    };
    data.get_compound("WorldGenSettings")
        .and_then(|w| w.get_i64("seed"))
        .or_else(|| data.get_i64("RandomSeed"))
        .or_else(settings)
}

fn folder_size(folder: &Path) -> Result<u64> {
    let mut total = 0u64;
    walk(folder, &mut |dir| {
        for entry in std::fs::read_dir(dir).map_err(|e| crate::Error::io(dir, e))?.flatten() {
            if let Ok(meta) = entry.metadata()
                && meta.is_file()
            {
                total += meta.len();
            }
        }
        Ok(())
    })?;
    Ok(total)
}

fn region_counts(layout: &Layout) -> Result<RegionCounts> {
    let mut counts = RegionCounts::default();
    let mut files = Vec::new();
    for member in layout.member_dirs() {
        files.extend(region_files(&member)?);
    }
    // Alpha's chunks, counted by their files' names.
    let mut named = std::collections::BTreeMap::new();
    let mut folders: Vec<&Path> = files.iter().filter_map(|(_, p)| p.parent()).collect();
    folders.dedup();
    for folder in folders {
        named.extend(
            cubit_anvil::chunks_in_files(folder)
                .map_err(|e| crate::Error::io(folder, e))?
                .unwrap_or_default(),
        );
    }
    for (kind, path) in files {
        match kind {
            RegionKind::Blocks => {
                counts.block_files += 1;
                let n = if let Some(n) = named.get(&path) {
                    *n
                } else {
                    let Ok(region) = Region::open(&path) else { continue };
                    region.chunks().count()
                };
                let n = u32::try_from(n).unwrap_or(0);
                counts.chunks += n;
                // The game's dimensions by their folder in either layout; others,
                // such as those of data packs, count only in the total.
                let parent = path.parent().and_then(Path::parent);
                let relative = parent.and_then(|p| p.strip_prefix(layout.root()).ok());
                let relative = relative.map(|p| {
                    p.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/")
                });
                match relative.as_deref().and_then(|r| layout.dimension_of(r)) {
                    Some(crate::Dimension::Overworld) => counts.overworld_chunks += n,
                    Some(crate::Dimension::Nether) => counts.nether_chunks += n,
                    Some(crate::Dimension::End) => counts.end_chunks += n,
                    None => {}
                }
            }
            RegionKind::Entities => counts.entity_files += 1,
            RegionKind::Poi => counts.poi_files += 1,
        }
    }
    Ok(counts)
}

/// Summaries of every world directly inside `folder`, such as a `saves` folder
/// or a server's folder; when `folder` is a world itself (it holds a
/// `level.dat`), that world alone.
///
/// Each entry is the world folder with its summary or the reason it could
/// not be read. Subfolders without a `level.dat` are skipped, and so are a
/// server's Nether and End folders: they are part of their main world. Such
/// a folder given on its own stands for its main world.
pub fn scan_folder(folder: &Path) -> Result<Vec<(PathBuf, Result<WorldSummary>)>> {
    if folder.join("level.dat").is_file() {
        let main = Layout::of(folder).map_or_else(|_| folder.to_path_buf(), |l| l.main());
        let summary = read_summary(&main);
        return Ok(vec![(main, summary)]);
    }
    let mut worlds: Vec<PathBuf> =
        read_dir(folder)?.into_iter().filter(|p| p.is_dir() && p.join("level.dat").is_file()).collect();
    worlds.retain(|w| Layout::of(w).map_or(true, |l| l.main() == *w));
    worlds.sort();
    Ok(worlds
        .into_iter()
        .map(|w| {
            let summary = read_summary(&w);
            (w, summary)
        })
        .collect())
}
