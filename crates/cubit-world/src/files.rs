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

/// Every `.mca` file in the world, with its kind, sorted by path.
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
        for entry in read_dir(dir)? {
            if entry.extension().is_some_and(|e| e == "mca") && entry.is_file() {
                out.push((kind, entry));
            }
        }
        Ok(())
    })?;
    out.sort();
    Ok(out)
}

/// The NBT data files: `level.dat`, its backup, player files and `data/`.
pub fn data_files(world: &Path) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    for name in ["level.dat", "level.dat_old"] {
        let path = world.join(name);
        if path.is_file() {
            out.push(path);
        }
    }
    for folder in ["playerdata", "data"] {
        let dir = world.join(folder);
        if dir.is_dir() {
            let mut files: Vec<PathBuf> = read_dir(&dir)?
                .into_iter()
                .filter(|p| p.extension().is_some_and(|e| e == "dat") && p.is_file())
                .collect();
            files.sort();
            out.extend(files);
        }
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
    for path in read_dir(dir)? {
        let is_dir = std::fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_dir());
        if is_dir {
            walk(&path, visit)?;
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
