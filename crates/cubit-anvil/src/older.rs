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

/// How many chunks each region of a `region` folder holds, by its name as
/// `.mca`, where every chunk has a file of its own: told by the files'
/// names, as there may be tens of thousands. `None` for any other folder.
pub fn chunks_in_files(folder: &Path) -> io::Result<Option<BTreeMap<PathBuf, usize>>> {
    if !is_block_folder(folder) || !list(folder)?.is_empty() {
        return Ok(None);
    }
    let mut out = BTreeMap::new();
    for (x, z) in chunk_files(folder)?.into_keys() {
        let name = format!("r.{}.{}.mca", x.div_euclid(32), z.div_euclid(32));
        *out.entry(folder.join(name)).or_default() += 1;
    }
    Ok((!out.is_empty()).then_some(out))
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
    let Some(world) = folder.parent() else { return Err(missing) };
    let mut builder = RegionBuilder::new();
    let mut any = false;
    // Each chunk's file is asked for by its name: a world played far and wide
    // has thousands of folders, too many to look through for every region.
    for i in 0..1024 {
        let (lx, lz) = (i % 32, i / 32);
        let (Some(x), Some(z)) = (rx.checked_mul(32), rz.checked_mul(32)) else { return Err(missing) };
        let (x, z) = (x + lx, z + lz);
        let data = match std::fs::read(chunk_file(world, x, z)) {
            Ok(data) => Cow::Owned(data),
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        };
        let local = |v: i32| usize::try_from(v).unwrap_or(0);
        let Some(index) = ChunkIndex::new(local(lx), local(lz)) else { continue };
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

/// [`list`], and nothing for a file that only has a folder's name.
fn folders(path: &Path) -> io::Result<Vec<PathBuf>> {
    match list(path) {
        Err(e) if e.kind() == io::ErrorKind::NotADirectory => Ok(Vec::new()),
        other => other,
    }
}

/// Alpha's chunk files beside a `region` folder that is not there, by chunk.
fn chunk_files(folder: &Path) -> io::Result<BTreeMap<(i32, i32), PathBuf>> {
    let mut found = BTreeMap::new();
    let Some(world) = folder.parent() else { return Ok(found) };
    let outer: Vec<(i32, PathBuf)> =
        list(world)?.into_iter().filter_map(|p| Some((digits(&p)?, p))).collect();
    // Up to 4,096 folders, each a wait for the disk: looked through side by side.
    let part = outer.len().div_ceil(16).max(1);
    let parts = std::thread::scope(|scope| {
        let look = |part| scope.spawn(move || chunks_below(part));
        let running: Vec<_> = outer.chunks(part).map(look).collect();
        let gone = |_| Err(io::Error::other("a look through the chunk files failed"));
        running.into_iter().map(|t| t.join().unwrap_or_else(gone)).collect::<io::Result<Vec<_>>>()
    })?;
    for part in parts {
        found.extend(part);
    }
    Ok(found)
}

/// A folder's name as Alpha's numbers for them, 0 to 63 in base 36.
fn digits(p: &Path) -> Option<i32> {
    let name = p.file_name().and_then(|n| n.to_str()).filter(|n| (1..=2).contains(&n.len()))?;
    i32::from_str_radix(name, 36).ok().filter(|n| (0..64).contains(n))
}

fn chunks_below(outer: &[(i32, PathBuf)]) -> io::Result<Vec<((i32, i32), PathBuf)>> {
    let mut found = Vec::new();
    for (x_folder, outer) in outer {
        for inner in folders(outer)? {
            let Some(z_folder) = digits(&inner) else { continue };
            for file in folders(&inner)? {
                let Some((x, z)) = chunk_file_name(&file) else { continue };
                if (x.rem_euclid(64), z.rem_euclid(64)) == (*x_folder, z_folder) {
                    found.push(((x, z), file));
                }
            }
        }
    }
    Ok(found)
}

/// Where Alpha kept a chunk.
fn chunk_file(world: &Path, x: i32, z: i32) -> PathBuf {
    let folder = |v: i32| base36(v.rem_euclid(64));
    world.join(folder(x)).join(folder(z)).join(format!("c.{}.{}.dat", base36(x), base36(z)))
}

fn base36(v: i32) -> String {
    let mut rest = v.unsigned_abs();
    let mut out = Vec::new();
    loop {
        out.push(char::from_digit(rest % 36, 36).unwrap_or('0'));
        rest /= 36;
        if rest == 0 {
            break;
        }
    }
    if v < 0 {
        out.push('-');
    }
    out.iter().rev().collect()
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

    #[test]
    fn a_chunks_file_is_named_as_alpha_named_it() {
        let w = Path::new("w");
        for (x, z, name) in
            [(0, 0, "0/0/c.0.0.dat"), (-13, 44, "1f/18/c.-d.18.dat"), (-65, 127, "1r/1r/c.-1t.3j.dat")]
        {
            let file = chunk_file(w, x, z);
            assert_eq!(file, w.join(name));
            assert_eq!(chunk_file_name(&file), Some((x, z)));
        }
    }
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
        let counts: Vec<usize> = chunks_in_files(&region).unwrap().unwrap().into_values().collect();
        assert_eq!(counts, [1, 2, 1]);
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
