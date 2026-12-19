//! The files that held chunks before Minecraft 1.2, read as the region files
//! they became.
//!
//! - Beta 1.3 to 1.1 kept `region/r.<x>.<z>.mcr`: the container of `.mca`,
//!   with chunks in an older form.
//! - Alpha and Beta up to 1.2 kept one file a chunk, its NBT gzipped, two
//!   folders deep in the world or dimension folder itself:
//!   `<x mod 64>/<z mod 64>/c.<x>.<z>.dat`, every number in base 36.
//!
//! The game rewrites such a world into the next form as it opens it and
//! leaves the old files behind, so they count only where a folder has none
//! of the next. Everything here goes by the name the region has since,
//! `region/r.<x>.<z>.mca`, whatever holds it on disk.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use crate::{ChunkIndex, Compression, RegionBuilder, StoredChunk, parse_region_name};

/// The region files of a `region` folder, by their names as `.mca`, sorted;
/// none when neither it nor an older form of it is there.
pub fn region_paths(folder: &Path) -> io::Result<Vec<PathBuf>> {
    let files = list(folder)?;
    let mut found: Vec<PathBuf> = files.iter().filter(|p| parse_region_name(p).is_some()).cloned().collect();
    if found.is_empty() {
        found = files
            .iter()
            .filter(|p| p.extension().is_some_and(|e| e == "mcr"))
            .map(|p| p.with_extension("mca"))
            .filter(|p| parse_region_name(p).is_some())
            .collect();
    }
    if found.is_empty() && is_block_folder(folder) {
        let regions: std::collections::BTreeSet<(i32, i32)> =
            chunk_files(folder)?.keys().map(|(x, z)| (x.div_euclid(32), z.div_euclid(32))).collect();
        found = regions.into_iter().map(|(x, z)| folder.join(format!("r.{x}.{z}.mca"))).collect();
    }
    found.sort();
    Ok(found)
}

/// The bytes of a region file by its name as `.mca`: the file's own, or
/// those of the older form that holds its chunks.
pub fn read_region(path: &Path) -> io::Result<Vec<u8>> {
    let missing = match std::fs::read(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => e,
        read => return read,
    };
    let Some(folder) = path.parent() else { return Err(missing) };
    let Some((rx, rz)) = parse_region_name(path) else { return Err(missing) };
    // A region missing among others of its form is one the world does not have.
    let files = list(folder)?;
    if !is_block_folder(folder) || files.iter().any(|p| parse_region_name(p).is_some()) {
        return Err(missing);
    }
    if files.iter().any(|p| p.extension().is_some_and(|e| e == "mcr")) {
        return std::fs::read(path.with_extension("mcr"));
    }
    let mut builder = RegionBuilder::new();
    let mut any = false;
    let here = |x: i32, z: i32| (x.div_euclid(32), z.div_euclid(32)) == (rx, rz);
    for ((x, z), file) in chunk_files(folder)?.into_iter().filter(|((x, z), _)| here(*x, *z)) {
        let local = |v: i32| usize::try_from(v.rem_euclid(32)).unwrap_or(0);
        let Some(index) = ChunkIndex::new(local(x), local(z)) else { continue };
        let data = Cow::Owned(std::fs::read(&file)?);
        builder.insert(
            index,
            StoredChunk { compression: Compression::Gzip, external: false, data, timestamp: 0 },
        );
        any = true;
    }
    if !any {
        return Err(missing);
    }
    builder.build().map(|b| b.region).map_err(|e| io::Error::other(e.to_string()))
}

/// Older forms held blocks only: `entities` and `poi` came long after.
fn is_block_folder(folder: &Path) -> bool {
    folder.file_name().is_some_and(|n| n == "region")
}

fn list(folder: &Path) -> io::Result<Vec<PathBuf>> {
    match std::fs::read_dir(folder) {
        Ok(entries) => Ok(entries.flatten().map(|e| e.path()).collect()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

/// Alpha's chunk files beside a `region` folder that is not there, by chunk.
fn chunk_files(folder: &Path) -> io::Result<BTreeMap<(i32, i32), PathBuf>> {
    let mut found = BTreeMap::new();
    let Some(world) = folder.parent() else { return Ok(found) };
    let digits = |p: &Path| {
        let name = p.file_name().and_then(|n| n.to_str()).filter(|n| (1..=2).contains(&n.len()))?;
        i32::from_str_radix(name, 36).ok().filter(|n| (0..64).contains(n))
    };
    for outer in list(world)? {
        let Some(x_folder) = digits(&outer).filter(|_| outer.is_dir()) else { continue };
        for inner in list(&outer)? {
            let Some(z_folder) = digits(&inner).filter(|_| inner.is_dir()) else { continue };
            for file in list(&inner)? {
                let Some((x, z)) = chunk_file_name(&file) else { continue };
                if (x.rem_euclid(64), z.rem_euclid(64)) == (x_folder, z_folder) {
                    found.insert((x, z), file);
                }
            }
        }
    }
    Ok(found)
}

/// Parses `c.<x>.<z>.dat`, both in base 36.
fn chunk_file_name(path: &Path) -> Option<(i32, i32)> {
    let name = path.file_name()?.to_str()?;
    let (x, z) = name.strip_prefix("c.")?.strip_suffix(".dat")?.split_once('.')?;
    Some((i32::from_str_radix(x, 36).ok()?, i32::from_str_radix(z, 36).ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Region;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("cubit-older-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn alpha_chunk_files_read_as_regions() {
        let world = folder("alpha");
        let chunks = [(0, 0), (-13, 44), (31, 31), (32, -1)];
        for (x, z) in chunks.map(|(x, z): (i32, i32)| (x, z)) {
            let base36 = |v: i32| {
                let mut n = v.unsigned_abs();
                let mut digits = Vec::new();
                loop {
                    digits.push(char::from_digit(n % 36, 36).unwrap());
                    n /= 36;
                    if n == 0 {
                        break;
                    }
                }
                let text: String = digits.iter().rev().collect();
                if v < 0 { format!("-{text}") } else { text }
            };
            let dir = world.join(base36(x.rem_euclid(64))).join(base36(z.rem_euclid(64)));
            std::fs::create_dir_all(&dir).unwrap();
            let data = Compression::Gzip.compress(format!("{x} {z}").as_bytes()).unwrap();
            std::fs::write(dir.join(format!("c.{}.{}.dat", base36(x), base36(z))), data).unwrap();
        }
        let region = world.join("region");
        let paths = region_paths(&region).unwrap();
        let names: Vec<_> =
            paths.iter().map(|p| p.file_name().unwrap().to_str().unwrap().to_owned()).collect();
        assert_eq!(names, ["r.-1.1.mca", "r.0.0.mca", "r.1.-1.mca"]);
        for (x, z) in chunks.map(|(x, z): (i32, i32)| (x, z)) {
            let path = region.join(format!("r.{}.{}.mca", i32::div_euclid(x, 32), i32::div_euclid(z, 32)));
            let read = Region::open(&path).unwrap();
            let local = |v: i32| usize::try_from(v.rem_euclid(32)).unwrap();
            let chunk = read.chunk(ChunkIndex::new(local(x), local(z)).unwrap()).unwrap().unwrap();
            assert_eq!(chunk.decompress().unwrap(), format!("{x} {z}").as_bytes());
        }
        assert!(Region::open(&region.join("r.5.5.mca")).is_err());
        std::fs::remove_dir_all(&world).unwrap();
    }

    #[test]
    fn old_files_count_only_where_there_are_none_of_the_next_form() {
        let region = folder("beta").join("region");
        std::fs::create_dir_all(&region).unwrap();
        std::fs::write(region.join("r.0.0.mcr"), vec![0; 8192]).unwrap();
        std::fs::write(region.join("r.1.0.mcr"), vec![0; 8192]).unwrap();
        assert_eq!(region_paths(&region).unwrap(), [region.join("r.0.0.mca"), region.join("r.1.0.mca")]);
        assert!(Region::open(&region.join("r.1.0.mca")).is_ok());
        // Converted: the old files are left behind, and a region deleted since stays deleted.
        std::fs::write(region.join("r.0.0.mca"), vec![0; 8192]).unwrap();
        assert_eq!(region_paths(&region).unwrap(), [region.join("r.0.0.mca")]);
        assert!(Region::open(&region.join("r.1.0.mca")).is_err());
        std::fs::remove_dir_all(region.parent().unwrap()).unwrap();
    }
}
