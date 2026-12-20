//! Locating and reading the files of a Java world.

use std::io::Read;
use std::path::{Path, PathBuf};

use flate2::read::GzDecoder;

use crate::{Error, Result};

/// What a region folder holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RegionKind {
    /// `region/`: blocks, biomes, lighting and block entities.
    Blocks,
    /// `entities/`: mobs, items and other entities, since 1.17.
    Entities,
    /// `poi/`: points of interest such as beds and workstations.
    Poi,
}

impl RegionKind {
    /// A short label for reports.
    pub fn label(self) -> &'static str {
        match self {
            Self::Blocks => "Block chunks",
            Self::Entities => "Entity chunks",
            Self::Poi => "POI chunks",
        }
    }
}

/// Every region file in the world by its name as `.mca`
/// ([`cubit_anvil::region_paths`]), with its kind, sorted by path.
///
/// All dimensions are included: the Overworld, `DIM-1`, `DIM1` and data
/// pack dimensions under `dimensions/`.
pub fn region_files(world: &Path) -> Result<Vec<(RegionKind, PathBuf)>> {
    let mut out = Vec::new();
    walk(world, &mut |dir| {
        let kind = match dir.file_name().and_then(|n| n.to_str()) {
            Some("region") => RegionKind::Blocks,
            Some("entities") => RegionKind::Entities,
            Some("poi") => RegionKind::Poi,
            _ => return Ok(()),
        };
        let mut named = cubit_anvil::region_paths(dir).map_err(|e| Error::io(dir, e))?;
        // A file of another name is listed too, for the world check to name.
        for entry in read_dir(dir)? {
            if entry.extension().is_some_and(|e| e == "mca") && entry.is_file() && !named.contains(&entry) {
                named.push(entry);
            }
        }
        out.extend(named.into_iter().map(|path| (kind, path)));
        Ok(())
    })?;
    // Alpha kept its chunks in no region folder.
    if out.is_empty() {
        for dimension in ["", "DIM-1"] {
            let dir = world.join(dimension).join("region");
            let named = cubit_anvil::region_paths(&dir).map_err(|e| Error::io(&dir, e))?;
            out.extend(named.into_iter().map(|path| (RegionKind::Blocks, path)));
        }
    }
    out.sort();
    Ok(out)
}

/// The NBT data files: `level.dat`, its backup, player files, and the saved
/// data of the world and of each dimension.
///
/// Player files are in `playerdata/` (up to 1.7.5 `players/`), since 26.1 in `players/data/`. Saved
/// data is in `data/` and the `data/` of `DIM-1`, `DIM1` and each folder
/// under `dimensions/`; since 26.1 it is namespaced in subfolders, such as
/// `data/minecraft/maps/`. Data packs are not saved data and are left out.
pub fn data_files(world: &Path) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    for name in ["level.dat", "level.dat_old"] {
        let path = world.join(name);
        if path.is_file() {
            out.push(path);
        }
    }
    let mut roots: Vec<PathBuf> = ["playerdata", "players/data", "data", "DIM-1/data", "DIM1/data"]
        .iter()
        .map(|f| world.join(f))
        .collect();
    // The players of 1.7.5 and older, by name.
    if !world.join("players/data").is_dir() {
        roots.push(world.join("players"));
    }
    let dimensions = world.join("dimensions");
    if dimensions.is_dir() {
        for namespace in read_dir(&dimensions)?.into_iter().filter(|p| p.is_dir()) {
            for dimension in read_dir(&namespace)?.into_iter().filter(|p| p.is_dir()) {
                roots.push(dimension.join("data"));
            }
        }
    }
    for root in roots.into_iter().filter(|r| r.is_dir()) {
        let mut files = Vec::new();
        walk(&root, &mut |dir| {
            files.extend(
                read_dir(dir)?
                    .into_iter()
                    .filter(|p| p.extension().is_some_and(|e| e == "dat") && p.is_file()),
            );
            Ok(())
        })?;
        files.sort();
        out.extend(files);
    }
    Ok(out)
}

pub(crate) fn read_dir(dir: &Path) -> Result<Vec<PathBuf>> {
    let entries = std::fs::read_dir(dir).map_err(|e| Error::io(dir, e))?;
    entries.map(|entry| entry.map(|e| e.path()).map_err(|e| Error::io(dir, e))).collect()
}

/// Visits `dir` and every folder below it, without following links.
pub(crate) fn walk(dir: &Path, visit: &mut dyn FnMut(&Path) -> Result<()>) -> Result<()> {
    visit(dir)?;
    for entry in std::fs::read_dir(dir).map_err(|e| Error::io(dir, e))? {
        // The listing says what each is: asking for every file anew takes far longer.
        let entry = entry.map_err(|e| Error::io(dir, e))?;
        if entry.file_type().is_ok_and(|t| t.is_dir()) {
            walk(&entry.path(), visit)?;
        }
    }
    Ok(())
}

/// The bytes of an NBT file, gunzipped when compressed.
pub fn read_nbt_bytes(path: &Path) -> Result<Vec<u8>> {
    let bytes = std::fs::read(path).map_err(|e| Error::io(path, e))?;
    if bytes.starts_with(&[0x1F, 0x8B]) {
        let mut out = Vec::new();
        GzDecoder::new(bytes.as_slice()).read_to_end(&mut out).map_err(|e| Error::io(path, e))?;
        Ok(out)
    } else {
        Ok(bytes)
    }
}
