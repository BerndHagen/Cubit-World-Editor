//! Locating and reading the files of a Java world.

use std::io::Read;
use std::path::{Path, PathBuf};

use cubit_nbt::{Flavor, NamedTag};
use flate2::read::GzDecoder;

/// What a region folder holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum RegionKind {
    Blocks,
    Entities,
    Poi,
}

impl RegionKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Blocks => "Block chunks",
            Self::Entities => "Entity chunks",
            Self::Poi => "POI chunks",
        }
    }
}

/// Every `.mca` file in the world, with its kind, sorted by path.
pub fn region_files(world: &Path) -> Result<Vec<(RegionKind, PathBuf)>, String> {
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

/// The gzip-compressed NBT files: level data, players, statistics-free data files.
pub fn data_files(world: &Path) -> Result<Vec<PathBuf>, String> {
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

fn read_dir(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    entries.map(|entry| entry.map(|e| e.path()).map_err(|e| format!("{}: {e}", dir.display()))).collect()
}

/// Visits `dir` and every folder below it, not following links.
fn walk(dir: &Path, visit: &mut dyn FnMut(&Path) -> Result<(), String>) -> Result<(), String> {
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
pub fn read_nbt_bytes(path: &Path) -> Result<Vec<u8>, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if bytes.starts_with(&[0x1F, 0x8B]) {
        let mut out = Vec::new();
        GzDecoder::new(bytes.as_slice())
            .read_to_end(&mut out)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(out)
    } else {
        Ok(bytes)
    }
}

fn read_level(world: &Path) -> Result<NamedTag, String> {
    let path = world.join("level.dat");
    if !path.is_file() {
        return Err(format!("{} has no level.dat; is it a Java world folder?", world.display()));
    }
    let bytes = read_nbt_bytes(&path)?;
    cubit_nbt::from_slice(&bytes, Flavor::Java).map_err(|e| format!("{}: {e}", path.display()))
}

/// Prints the world's name, version and file counts.
pub fn info(world: &Path) -> Result<bool, String> {
    let level = read_level(world)?;
    let data = level
        .tag
        .as_compound()
        .and_then(|root| root.get_compound("Data"))
        .ok_or("level.dat has no Data compound")?;
    let text = |key: &str| data.get_str(key).unwrap_or("unknown").to_owned();
    let version = data.get_compound("Version").and_then(|v| v.get_str("Name")).unwrap_or("unknown");
    let number = |key: &str| data.get_i64(key).map_or_else(|| "unknown".to_owned(), |v| v.to_string());

    let regions = region_files(world)?;
    let count = |kind| regions.iter().filter(|(k, _)| *k == kind).count();
    println!("Name          {}", text("LevelName"));
    println!("Version       {version}");
    println!("DataVersion   {}", number("DataVersion"));
    println!("Folder        {}", world.display());
    println!(
        "Region files  {} block, {} entity, {} POI",
        count(RegionKind::Blocks),
        count(RegionKind::Entities),
        count(RegionKind::Poi)
    );
    Ok(true)
}
