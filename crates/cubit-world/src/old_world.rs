//! Saving into a world of before 1.13. The stage holds its chunks in
//! 1.13.2's form, as it reads them; what was changed goes back by number
//! into the chunks as they are stored (`cubit_datafix::numeric`), and the
//! light and height maps around it are made anew ([`crate::light`]), which
//! that game does not do by itself.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use cubit_anvil::Region;
use cubit_datafix::Report;
use cubit_datafix::legacy;
use cubit_datafix::numeric::{Era, unflatten_chunk};
use cubit_nbt::{Compound, Flavor, NamedTag, Tag};

use crate::stage::ChunkPos;
use crate::{Dimension, Error, Layout, Result};

/// Which Minecraft of before 1.13 the world is of, for writing to it; `None`
/// for a newer one, and for one of before 1.2, whose files Cubit does not write.
pub fn era(world: &Path) -> Result<Option<Era>> {
    let version = crate::data_version(world)?;
    if version >= cubit_chunk::FLATTENING {
        return Ok(None);
    }
    let level = crate::level_data(world)?;
    // Before 1.2 no chunk needs to be looked at, of which an Alpha world has thousands of files.
    if version < 100 && level.get_i64("version") != Some(19133) {
        return Ok(None);
    }
    // Before 1.9 what its chunks keep tells which one. Those saved last may be newer than the first.
    let chunk = if version < 100 { newest_chunk(world, &Layout::of(world)?)? } else { None };
    Ok(Era::of(version, &level, chunk.as_ref()))
}

/// The `Level` of the chunk of the overworld saved last.
fn newest_chunk(world: &Path, layout: &Layout) -> Result<Option<Compound>> {
    let folder = layout.root().join(layout.region_folder(Dimension::Overworld));
    let mut newest: Option<(u32, Compound)> = None;
    for path in cubit_anvil::region_paths(&folder).map_err(|e| Error::io(world, e))? {
        let Ok(region) = Region::open(&path) else { continue };
        let Some(index) = region.chunks().max_by_key(|&i| region.timestamp(i)) else { continue };
        let at = region.timestamp(index);
        if newest.as_ref().is_some_and(|(t, _)| *t >= at) {
            continue;
        }
        let level = region
            .chunk(index)
            .ok()
            .flatten()
            .and_then(|s| s.decompress().ok())
            .and_then(|nbt| cubit_nbt::from_slice_prefix(&nbt, Flavor::Java).ok())
            .and_then(|(doc, _)| doc.tag.as_compound()?.get_compound("Level").cloned());
        if let Some(level) = level {
            newest = Some((at, level));
        }
    }
    Ok(newest.map(|(_, level)| level))
}

fn error(reason: impl Into<String>) -> Error {
    Error::Edit { reason: reason.into() }
}

fn parse(nbt: &[u8], (cx, cz): ChunkPos) -> Result<NamedTag> {
    let doc = cubit_nbt::from_slice_prefix(nbt, Flavor::Java);
    doc.map(|d| d.0).map_err(|e| error(format!("chunk {cx}, {cz}: {e}")))
}

/// What saving writes for the staged chunks of one dimension: each of them,
/// and those beside them whose light the change reaches, as the world's own
/// Minecraft stores them, uncompressed. `stored` gives a chunk as the world
/// has it; `gone` are the chunks the save deletes.
pub(crate) fn written(
    era: Era,
    dimension: Dimension,
    staged: &[(ChunkPos, Vec<u8>)],
    gone: &BTreeSet<ChunkPos>,
    stored: &(dyn Fn(ChunkPos) -> Result<Option<Vec<u8>>> + Sync),
    report: &mut Report,
) -> Result<BTreeMap<ChunkPos, Vec<u8>>> {
    let mut edited: HashMap<ChunkPos, NamedTag> = HashMap::new();
    for (at, nbt) in staged {
        let doc = parse(nbt, *at)?;
        let chunk_error = |e: cubit_chunk::ChunkError| error(format!("chunk {}, {}: {e}", at.0, at.1));
        // Undone to what the world has: kept as it is.
        let version = doc.tag.as_compound().and_then(|c| c.get_i64("DataVersion")).unwrap_or(0);
        if version < i64::from(cubit_chunk::FLATTENING) {
            continue;
        }
        let Some(original) = stored(*at)? else {
            return Err(error(format!("chunk {}, {} is gone from the world", at.0, at.1)));
        };
        let original = parse(&original, *at)?;
        let then = legacy::flatten_chunk(&original, &mut Report::default()).map_err(chunk_error)?;
        let after = cubit_chunk::Chunk::from_nbt(doc).map_err(chunk_error)?;
        edited.insert(*at, unflatten_chunk(&original, &then, &after, era, report).map_err(chunk_error)?);
    }
    // Light goes one chunk beyond a change, and comes from one further.
    let reached = |r: i32| -> BTreeSet<ChunkPos> {
        edited
            .keys()
            .flat_map(|&(x, z)| (-r..=r).flat_map(move |dx| (-r..=r).map(move |dz| (x + dx, z + dz))))
            .filter(|p| !gone.contains(p))
            .collect()
    };
    let mut beside: HashMap<ChunkPos, NamedTag> = HashMap::new();
    for at in reached(2).into_iter().filter(|p| !edited.contains_key(p)) {
        if let Some(nbt) = stored(at)? {
            beside.insert(at, parse(&nbt, at)?);
        }
    }
    let chunk = |at: ChunkPos| edited.get(&at).or_else(|| beside.get(&at));
    let lit: Vec<ChunkPos> = reached(1).into_iter().filter(|&p| chunk(p).is_some()).collect();
    let threads = std::thread::available_parallelism().map_or(1, usize::from).min(lit.len().max(1));
    let next = std::sync::atomic::AtomicUsize::new(0);
    type Made = Result<Vec<(ChunkPos, Vec<u8>)>>;
    let made: Vec<Made> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    let mut out = Vec::new();
                    while let Some(&at) = lit.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                        let Some(own) = chunk(at) else { continue };
                        let ours = edited.contains_key(&at);
                        // The game lights a chunk it has not lit yet itself.
                        if !ours && !is_lit(own) {
                            continue;
                        }
                        let mut around = [[None; 3]; 3];
                        for (z, row) in (-1..).zip(around.iter_mut()) {
                            for (x, slot) in (-1..).zip(row.iter_mut()) {
                                *slot = chunk((at.0 + x, at.1 + z));
                            }
                        }
                        let mut doc = own.clone();
                        let changed =
                            crate::light::relight(&mut doc, &around, dimension == Dimension::Overworld);
                        if ours {
                            // Lit: a later Minecraft makes a chunk that is not anew, its blocks gone.
                            if let Some(Tag::Compound(level)) =
                                doc.tag.as_compound_mut().and_then(|r| r.get_mut("Level"))
                                && level.contains_key("LightPopulated")
                            {
                                level.insert("LightPopulated", Tag::Byte(1));
                            }
                        } else if !changed {
                            continue;
                        }
                        let nbt = cubit_nbt::to_vec(&doc, Flavor::Java);
                        out.push((at, nbt.map_err(|e| error(format!("chunk {}, {}: {e}", at.0, at.1)))?));
                    }
                    Ok(out)
                })
            })
            .collect();
        workers
            .into_iter()
            .map(|w| w.join().unwrap_or_else(|_| Err(error("lighting the chunks failed"))))
            .collect()
    });
    let mut out = BTreeMap::new();
    for part in made {
        out.extend(part?);
    }
    Ok(out)
}

fn is_lit(doc: &NamedTag) -> bool {
    let level = doc.tag.as_compound().and_then(|r| r.get_compound("Level"));
    level.is_some_and(|l| l.get_i64("LightPopulated") != Some(0))
}
