//! A world for the game's own server to work in, beside the world Cubit
//! edits: what the server needs to generate land as the world's game would
//! (its `level.dat` with the seed and generator, its world generation
//! settings and data packs) and, where the server is to change land that is
//! there, those chunks as the stage has them now. The server writes into
//! that world only; Cubit then takes what it made back into the stage
//! ([`crate::stage::Stage::copy_from_world`]) as one undoable operation.
//!
//! The world's spawn is moved to the middle of the land asked for, so the
//! chunks every server keeps loaded around the spawn are of use and not a
//! waste; the server is kept quiet with the game rules that stop time,
//! weather, random ticks and mobs spawning, so what it hands back is what it
//! generated or placed and not what happened afterwards.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::Path;

use cubit_anvil::{ChunkIndex, Compression, Region as RegionFile, RegionBuilder, StoredChunk};
use cubit_nbt::Flavor;

use crate::chunk_data::Part;
use crate::layout::Layout;
use crate::stage::{ChunkPos, Stage};
use crate::world_data::{DataEdit, Value};
use crate::{Dimension, Error, Result};

/// Game rules that keep the server's world still, by each name a version
/// has given them, with the value that does it.
const QUIET: [(&[&str], Value); 9] = [
    (&["doDaylightCycle", "minecraft:advance_time"], Value::Bool(false)),
    (&["doWeatherCycle", "minecraft:advance_weather"], Value::Bool(false)),
    (&["randomTickSpeed", "minecraft:random_tick_speed"], Value::Int(0)),
    (&["doMobSpawning", "minecraft:spawn_mobs"], Value::Bool(false)),
    (&["doPatrolSpawning", "minecraft:spawn_patrols"], Value::Bool(false)),
    (&["doTraderSpawning", "minecraft:spawn_wandering_traders"], Value::Bool(false)),
    (&["doInsomnia", "minecraft:spawn_phantoms"], Value::Bool(false)),
    (&["doFireTick"], Value::Bool(false)),
    // Since 1.20.5 the spawn keeps chunks loaded only within this radius.
    (&["spawnChunkRadius"], Value::Int(0)),
];

/// The saved data a world for the server takes along besides its
/// `level.dat`: how land is generated (since 26.1 in a file of its own), the
/// game rules, weather and clocks the quiet rules are set in, and the random
/// sequences loot is drawn from. Not the chunks the world keeps loaded,
/// which would have the server generate them all, nor maps, raids or
/// scores.
const KEPT_DATA: [&str; 5] =
    ["world_gen_settings.dat", "game_rules.dat", "random_sequences.dat", "weather.dat", "world_clocks.dat"];

/// What a world for the server holds besides its `level.dat`: its data packs and [`KEPT_DATA`].
fn wanted(relative: &str) -> bool {
    let name = relative.rsplit('/').next().unwrap_or(relative);
    relative.starts_with("datapacks/") || (relative.starts_with("data/") && KEPT_DATA.contains(&name))
}

fn copy_tree(from: &Path, to: &Path, base: &Path, keep: &dyn Fn(&str) -> bool) -> Result<()> {
    let Ok(entries) = std::fs::read_dir(from) else { return Ok(()) };
    for entry in entries {
        let entry = entry.map_err(|e| Error::io(from, e))?;
        let path = entry.path();
        let relative = path.strip_prefix(base).unwrap_or(&path).to_string_lossy().replace('\\', "/");
        if path.is_dir() {
            copy_tree(&path, &to.join(entry.file_name()), base, keep)?;
        } else if keep(&relative) {
            std::fs::create_dir_all(to).map_err(|e| Error::io(to, e))?;
            let target = to.join(entry.file_name());
            std::fs::copy(&path, &target).map_err(|e| Error::io(&target, e))?;
        }
    }
    Ok(())
}

impl Stage {
    /// Makes `dest`, an empty folder, a world for the server of this world's
    /// version: its `level.dat`, generation settings and data packs, the
    /// spawn at block `centre`, the quiet game rules, and the chunks of
    /// `chunks` in `dimension` as the stage has them now (none for land to
    /// be generated anew). A Bedrock world, and one Cubit reads only, are
    /// refused.
    pub fn prepare_game_world(
        &self,
        dest: &Path,
        dimension: Dimension,
        centre: [i32; 2],
        chunks: &[ChunkPos],
    ) -> Result<()> {
        if self.is_bedrock() {
            return Err(Error::Edit { reason: "the game's server works on Java worlds here".to_owned() });
        }
        if self.is_flattened() && self.era().is_none() {
            return Err(Error::Edit {
                reason: "only worlds of 1.2 and later can be generated anew from their seed".to_owned(),
            });
        }
        // The server is given no chunks of before 1.13: the stage has them in 1.13.2's form.
        if self.is_flattened() && !chunks.is_empty() {
            return Err(Error::Edit { reason: "a Minecraft before 1.13 has no place command".to_owned() });
        }
        if dest.exists() && std::fs::read_dir(dest).map_err(|e| Error::io(dest, e))?.next().is_some() {
            return Err(Error::Edit { reason: format!("{} is not empty", dest.display()) });
        }
        std::fs::create_dir_all(dest).map_err(|e| Error::io(dest, e))?;
        let main = self.layout().main();
        let level = main.join("level.dat");
        std::fs::copy(&level, dest.join("level.dat")).map_err(|e| Error::io(&level, e))?;
        copy_tree(&main, dest, &main, &|relative| relative.contains('/') && wanted(relative))?;

        // The spawn where the land is, and a quiet world.
        let rules = crate::world_data::read_world_data(dest)?.rules;
        let mut edits = vec![
            DataEdit::Setting { key: "spawn_x".to_owned(), value: Value::Int(i64::from(centre[0])) },
            DataEdit::Setting { key: "spawn_z".to_owned(), value: Value::Int(i64::from(centre[1])) },
        ];
        for (names, value) in &QUIET {
            if let Some(rule) = rules.iter().find(|r| names.contains(&r.id.as_str())) {
                edits.push(DataEdit::Rule { id: rule.id.clone(), value: value.clone() });
            }
        }
        for change in crate::world_data::world_data_changes(dest, &edits)? {
            let path = dest.join(&change.path);
            match change.contents {
                Some(cubit_session::Contents::Bytes(bytes)) => {
                    if let Some(parent) = path.parent() {
                        std::fs::create_dir_all(parent).map_err(|e| Error::io(parent, e))?;
                    }
                    std::fs::write(&path, bytes).map_err(|e| Error::io(&path, e))?;
                }
                Some(cubit_session::Contents::CopyOf(from)) => {
                    std::fs::copy(&from, &path).map_err(|e| Error::io(&path, e))?;
                }
                None => {}
            }
        }

        // The chunks, each of its parts into its region file.
        let regions = self.cache()?;
        let mut files: BTreeMap<(Part, i32, i32), RegionBuilder> = BTreeMap::new();
        for &(cx, cz) in chunks {
            for (part, doc) in self.chunk_parts(dimension, (cx, cz), &regions)? {
                let nbt = cubit_nbt::to_vec(&doc, Flavor::Java)
                    .map_err(|e| Error::Edit { reason: e.to_string() })?;
                let data =
                    Compression::Zlib.compress(&nbt).map_err(|e| Error::Edit { reason: e.to_string() })?;
                let local = |v: i32| usize::try_from(v.rem_euclid(32)).unwrap_or(0);
                let Some(index) = ChunkIndex::new(local(cx), local(cz)) else { continue };
                files.entry((part, cx.div_euclid(32), cz.div_euclid(32))).or_default().insert(
                    index,
                    StoredChunk {
                        compression: Compression::Zlib,
                        external: false,
                        data: Cow::Owned(data),
                        timestamp: 0,
                    },
                );
            }
        }
        let layout = Layout::single(dest, self.world_version());
        for ((part, rx, rz), builder) in files {
            let dir = dest
                .join(layout.folder(dimension, if part == Part::Blocks { "region" } else { part.name() }));
            std::fs::create_dir_all(&dir).map_err(|e| Error::io(&dir, e))?;
            let built = builder.build().map_err(|e| Error::Edit { reason: e.to_string() })?;
            let path = dir.join(format!("r.{rx}.{rz}.mca"));
            std::fs::write(&path, built.region).map_err(|e| Error::io(&path, e))?;
            for (index, bytes) in built.external {
                let at = |r: i32, i: usize| r * 32 + i32::try_from(i).unwrap_or(0);
                let path = dir.join(format!("c.{}.{}.mcc", at(rx, index.x()), at(rz, index.z())));
                std::fs::write(&path, bytes).map_err(|e| Error::io(&path, e))?;
            }
        }
        Ok(())
    }
}

/// The chunks of `chunks` the server has not yet saved whole in `world`, a
/// world of `data_version` laid out as one folder; a region file the server
/// is writing at that moment counts its chunks as not saved.
pub fn chunks_waiting(
    world: &Path,
    data_version: i32,
    dimension: Dimension,
    chunks: &[ChunkPos],
) -> Vec<ChunkPos> {
    let layout = Layout::single(world, data_version);
    let dir = world.join(layout.region_folder(dimension));
    let mut by_region: BTreeMap<(i32, i32), Vec<ChunkPos>> = BTreeMap::new();
    for &(cx, cz) in chunks {
        by_region.entry((cx.div_euclid(32), cz.div_euclid(32))).or_default().push((cx, cz));
    }
    let mut waiting = Vec::new();
    for ((rx, rz), here) in by_region {
        let Ok(region) = RegionFile::open(&dir.join(format!("r.{rx}.{rz}.mca"))) else {
            waiting.extend(here);
            continue;
        };
        for (cx, cz) in here {
            let local = |v: i32| usize::try_from(v.rem_euclid(32)).unwrap_or(0);
            let whole = ChunkIndex::new(local(cx), local(cz))
                .and_then(|index| region.chunk(index).ok().flatten())
                .and_then(|stored| stored.decompress().ok())
                .and_then(|nbt| cubit_nbt::from_slice_prefix(&nbt, Flavor::Java).ok())
                .and_then(|(doc, _)| {
                    let root = doc.tag.as_compound()?;
                    let level = root.get_compound("Level");
                    // Before 1.13 a chunk says whether its ores, plants and structures are in it.
                    if let Some(populated) = level.and_then(|l| l.get_i64("TerrainPopulated")) {
                        return Some(populated != 0);
                    }
                    let status = root
                        .get_str("status")
                        .or_else(|| root.get_str("Status"))
                        .or_else(|| level?.get_str("Status"))?;
                    Some(matches!(
                        status.trim_start_matches("minecraft:"),
                        "full" | "fullchunk" | "postprocessed"
                    ))
                })
                .unwrap_or(false);
            if !whole {
                waiting.push((cx, cz));
            }
        }
    }
    waiting
}
