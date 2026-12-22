//! The data packs of a converted world, and the storage their commands
//! keep: both go along into an older Java version.
//!
//! A pack says which versions it is made for. One made for the new world's
//! goes on doing what it did; any other is copied too, but switched off, as
//! the game would read of it what it happens to understand. Which packs a
//! world has on or off is in its `level.dat`: one named nowhere there the
//! game switches on by itself.

use std::io::Read;
use std::path::Path;

use cubit_json::Json;
use cubit_nbt::{Compound, List, NamedTag, Tag, TagKind};

use super::write_gz;
use crate::layout::DIMENSIONS_FOLDER;
use crate::players::read_compound;
use crate::{Error, Result};

/// The data pack format of each version a world is converted to, by its
/// data version, as the game's own `version.json` gives it.
const FORMATS: [(i32, i64); 16] = [
    (1976, 4),
    (2230, 5),
    (2586, 6),
    (2730, 7),
    (2975, 9),
    (3337, 12),
    (3839, 41),
    (3955, 48),
    (4082, 57),
    (4189, 61),
    (4325, 71),
    (4671, 94),
    (4790, 101),
    (4903, 107),
    (5023, 121),
    (5141, 129),
];
/// The first data version with command storage (1.15).
const STORAGE: i32 = 2225;

/// The data pack format of a version.
pub(super) fn format_of(version: i32) -> Option<i64> {
    FORMATS.iter().find(|(v, _)| *v == version).map(|(_, f)| *f)
}

/// The formats a pack says it is made for, first and last; `None` where it says none.
fn made_for(meta: &Json) -> Option<(i64, i64)> {
    #[allow(clippy::cast_possible_truncation)]
    let whole = |j: &Json| j.as_f64().map(|n| n as i64);
    // Since 1.21.9 also with a minor number behind it.
    let major = |j: &Json| whole(j).or_else(|| whole(j.as_array()?.first()?));
    let pack = meta.get("pack")?;
    if let (Some(a), Some(b)) =
        (pack.get("min_format").and_then(major), pack.get("max_format").and_then(major))
    {
        return Some((a, b));
    }
    let own = pack.get("pack_format").and_then(whole);
    let range = pack.get("supported_formats").and_then(|s| {
        if let Some(n) = whole(s) {
            return Some((n, n));
        }
        if let Some([a, b]) = s.as_array() {
            return Some((whole(a)?, whole(b)?));
        }
        Some((whole(s.get("min_inclusive")?)?, whole(s.get("max_inclusive")?)?))
    });
    match (range, own) {
        (Some((a, b)), Some(n)) => Some((a.min(n), b.max(n))),
        (Some(r), None) => Some(r),
        (None, n) => n.map(|n| (n, n)),
    }
}

/// The description of a pack: a folder or a zip file; `None` where it is none.
fn meta(pack: &Path) -> Option<Json> {
    let bytes = if pack.is_dir() {
        std::fs::read(pack.join("pack.mcmeta")).ok()?
    } else {
        cubit_assets::Archive::open(pack).ok()?.read("pack.mcmeta").ok()??
    };
    cubit_json::parse_lenient(std::str::from_utf8(&bytes).ok()?).ok()
}

fn copy(from: &Path, to: &Path) -> Result<()> {
    if !from.is_dir() {
        std::fs::copy(from, to).map_err(|e| Error::io(to, e))?;
        return Ok(());
    }
    std::fs::create_dir_all(to).map_err(|e| Error::io(to, e))?;
    for entry in std::fs::read_dir(from).map_err(|e| Error::io(from, e))? {
        let entry = entry.map_err(|e| Error::io(from, e))?;
        copy(&entry.path(), &to.join(entry.file_name()))?;
    }
    Ok(())
}

/// The names in one of the lists of `DataPacks`.
fn listed(level: &Compound, key: &str) -> Vec<String> {
    let packs = level.get_compound("Data").and_then(|d| d.get_compound("DataPacks"));
    let list = packs.and_then(|p| p.get_list(key)).into_iter().flat_map(List::iter);
    list.filter_map(|t| t.as_str().map(str::to_owned)).collect()
}

fn named(names: &[String]) -> String {
    let more = names.len().saturating_sub(5);
    let more = if more > 0 { format!(" and {more} more") } else { String::new() };
    format!("{}{more}", names.iter().take(5).map(String::as_str).collect::<Vec<_>>().join(", "))
}

/// The packs in a world's folder, by name.
fn packs(world: &Path) -> Result<Vec<String>> {
    let dir = world.join("datapacks");
    let entries = match std::fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(Error::io(&dir, e)),
    };
    let mut names = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| Error::io(&dir, e))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        let is_zip = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip"));
        if path.is_dir() && path.join("pack.mcmeta").exists() || path.is_file() && is_zip {
            names.push(name);
        }
    }
    names.sort();
    Ok(names)
}

/// Whether a world has data packs of its own.
pub(super) fn has_packs(world: &Path) -> bool {
    packs(world).is_ok_and(|p| !p.is_empty())
}

/// Copies the data packs of `source` into `world`, a Java world of `version`,
/// and what commands stored; returns notes on them.
pub(super) fn carry(source: &Path, world: &Path, version: i32) -> Result<Vec<String>> {
    let mut notes = Vec::new();
    let names = packs(source)?;
    if !names.is_empty() {
        let was = read_compound(&source.join("level.dat")).unwrap_or_default();
        let (was_on, was_off) = (listed(&was, "Enabled"), listed(&was, "Disabled"));
        let format = format_of(version);
        let (mut on, mut off, mut unfit) = (Vec::new(), Vec::new(), Vec::new());
        let into = world.join("datapacks");
        std::fs::create_dir_all(&into).map_err(|e| Error::io(&into, e))?;
        for name in names {
            copy(&source.join("datapacks").join(&name), &into.join(&name))?;
            let made = meta(&source.join("datapacks").join(&name)).as_ref().and_then(made_for);
            let fits = made.zip(format).is_some_and(|((a, b), f)| (a..=b).contains(&f));
            if was_off.contains(&format!("file/{name}")) {
                off.push(name);
            } else if fits {
                on.push(name);
            } else {
                unfit.push(name);
            }
        }
        // In the order they were on: a later pack goes over an earlier.
        on.sort_by_key(|n| was_on.iter().position(|w| *w == format!("file/{n}")).unwrap_or(usize::MAX));
        switch(world, &on, &[off.as_slice(), unfit.as_slice()].concat())?;
        if !on.is_empty() {
            notes.push(format!("Data packs copied: {}.", named(&on)));
        }
        if !off.is_empty() {
            notes.push(format!("Data packs copied, switched off as they were: {}.", named(&off)));
        }
        if !unfit.is_empty() {
            notes.push(format!(
                "Data packs copied but switched off, as they are not made for this version: {}. If there is a version of a pack for it, put that in the world's datapacks folder.",
                named(&unfit)
            ));
        }
    }
    notes.extend(storage(source, world, version)?);
    Ok(notes)
}

/// Writes which packs are on and off into a world's `level.dat`, beside the game's own.
fn switch(world: &Path, on: &[String], off: &[String]) -> Result<()> {
    let path = world.join("level.dat");
    let mut nbt = Vec::new();
    let file = std::fs::File::open(&path).map_err(|e| Error::io(&path, e))?;
    flate2::read::GzDecoder::new(file).read_to_end(&mut nbt).map_err(|e| Error::io(&path, e))?;
    let nbt_error = |source| Error::Nbt { path: path.clone(), source };
    let mut doc: NamedTag = cubit_nbt::from_slice_prefix(&nbt, cubit_nbt::Flavor::Java).map_err(nbt_error)?.0;
    if let Some(Tag::Compound(data)) = doc.tag.as_compound_mut().and_then(|c| c.get_mut("Data")) {
        let mut packs = data.get_compound("DataPacks").cloned().unwrap_or_default();
        for (key, names) in [("Enabled", on), ("Disabled", off)] {
            let mut all: Vec<Tag> = packs.get_list(key).into_iter().flat_map(List::iter).cloned().collect();
            all.extend(names.iter().map(|n| Tag::String(format!("file/{n}").into())));
            packs.insert(key, Tag::List(List::from_items(all).unwrap_or(List::empty(TagKind::String))));
        }
        data.insert("DataPacks", Tag::Compound(packs));
    }
    write_gz(&path, &doc)
}

/// Every namespace's command storage in a world, and what it holds.
fn stored(world: &Path) -> Vec<(String, Compound)> {
    let entries = |dir: &Path| {
        let read = std::fs::read_dir(dir).into_iter().flatten().filter_map(std::result::Result::ok);
        read.map(|e| (e.file_name().to_string_lossy().into_owned(), e.path())).collect::<Vec<_>>()
    };
    let mut out = Vec::new();
    for (name, path) in entries(&world.join("data")) {
        // Since 26.1 each namespace has a folder.
        let (space, file) = match name.strip_prefix("command_storage_").and_then(|n| n.strip_suffix(".dat")) {
            Some(space) => (space.to_owned(), path),
            None if path.is_dir() => (name, path.join("command_storage.dat")),
            None => continue,
        };
        let contents =
            read_compound(&file).and_then(|c| c.get_compound("data")?.get_compound("contents").cloned());
        out.extend(contents.filter(|c| !c.is_empty()).map(|c| (space, c)));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// Whether commands of a world stored anything.
pub(super) fn has_storage(world: &Path) -> bool {
    !stored(world).is_empty()
}

/// Notes on what no conversion takes along: boss bars made by command, and
/// the structures structure blocks saved.
pub(super) fn left_out(world: &Path) -> Vec<String> {
    let mut notes = Vec::new();
    // Since 26.1 in a file of their own.
    let bars = read_compound(&world.join("level.dat"))
        .and_then(|l| l.get_compound("Data")?.get_compound("CustomBossEvents").cloned())
        .or_else(|| {
            let file = world.join("data").join("minecraft").join("custom_boss_events.dat");
            read_compound(&file)?.get_compound("data").cloned()
        });
    if bars.is_some_and(|b| !b.is_empty()) {
        notes.push("Boss bars made by command are not converted.".to_owned());
    }
    let saved = structures(&world.join("generated"));
    if saved > 0 {
        notes.push(format!(
            "Structures saved by structure blocks are not converted: {saved}. They are in the old world's \
             generated folder; Cubit opens each and saves it for the new version."
        ));
    }
    notes
}

/// How many structure files a folder holds, those below it included.
fn structures(dir: &Path) -> usize {
    let read = std::fs::read_dir(dir).into_iter().flatten().filter_map(std::result::Result::ok);
    read.map(|e| match e.file_type() {
        Ok(t) if t.is_dir() => structures(&e.path()),
        Ok(t) if t.is_file() => usize::from(e.path().extension().is_some_and(|x| x == "nbt")),
        _ => 0,
    })
    .sum()
}

/// Copies what commands stored, which is theirs to read and has no form the game knows.
fn storage(source: &Path, world: &Path, version: i32) -> Result<Vec<String>> {
    let found = stored(source);
    if found.is_empty() {
        return Ok(Vec::new());
    }
    if version < STORAGE {
        return Ok(vec![
            "What commands stored is left out, as this version has no command storage.".to_owned(),
        ]);
    }
    for (space, contents) in found {
        let path = if version >= DIMENSIONS_FOLDER {
            format!("data/{space}/command_storage.dat")
        } else {
            format!("data/command_storage_{space}.dat")
        };
        let (mut data, mut doc) = (Compound::new(), Compound::new());
        data.insert("contents", Tag::Compound(contents));
        doc.insert("data", Tag::Compound(data));
        doc.insert("DataVersion", Tag::Int(version));
        write_gz(&world.join(path), &NamedTag::new(Tag::Compound(doc)))?;
    }
    Ok(vec!["What commands stored is copied as it is.".to_owned()])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pack_says_what_it_is_made_for_in_the_form_of_its_time() {
        let of = |t: &str| made_for(&cubit_json::parse(t.as_bytes()).unwrap());
        assert_eq!(of(r#"{"pack": {"pack_format": 48}}"#), Some((48, 48)));
        assert_eq!(of(r#"{"pack": {"pack_format": 48, "supported_formats": [41, 61]}}"#), Some((41, 61)));
        assert_eq!(
            of(
                r#"{"pack": {"pack_format": 48, "supported_formats": {"min_inclusive": 48, "max_inclusive": 71}}}"#
            ),
            Some((48, 71))
        );
        assert_eq!(of(r#"{"pack": {"min_format": [94, 1], "max_format": 129}}"#), Some((94, 129)));
        assert_eq!((of(r#"{"pack": {}}"#), of("{}")), (None, None));
    }

    #[test]
    fn every_version_converted_to_has_its_format() {
        for version in crate::convert::java_targets() {
            assert!(format_of(version).is_some(), "{version}");
        }
    }
}
