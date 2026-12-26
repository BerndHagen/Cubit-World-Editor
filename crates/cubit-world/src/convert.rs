//! A whole world made anew for another game version or the other edition.
//!
//! The converted world is a new folder; the source is only read. It starts
//! from the settings files of a new world of its version
//! (`data/templates/`, taken from worlds the game's own servers made) and
//! gets the source's name, seed, spawn, time, weather, mode, difficulty and
//! game rules. Every chunk the source's game has finished is copied as a
//! paste would copy it ([`Clipboard::for_world`]): blocks in the target's
//! form, their data, entities with what they carry, and biomes.
//!
//! - A block the target does not have becomes the closest it has
//!   ([`crate::substitutes`]), counted in the [`Report`] under both names.
//!   What lies above or below the target's heights is left out and counted.
//! - Light and height maps are left for the game, which computes them when
//!   it loads a chunk. 1.13 never does, so 1.14 is the oldest target.
//! - Java worlds go to an older Java version or to Bedrock, Bedrock worlds
//!   to any Java version from 1.14. To a newer Java version the game
//!   upgrades a world itself when it opens it, and better: before 1.18 it
//!   makes the land below 0 as well.
//! - Players go along with what they carry: all of them to an older Java
//!   version, one as the host of a world of the other edition
//!   ([`Options::player`]). To an older Java version their statistics,
//!   advancements and learned recipes go along too; to Bedrock and back the
//!   recipes only, as it keeps none of the others.
//! - Maps keep their numbers, and so show in every map item what they showed.
//! - Scoreboards go along everywhere ([`scores`]), data packs and what
//!   commands stored to older Java versions ([`packs`]), and the commands of
//!   command blocks into Bedrock's words ([`bedrock::commands`]).
//! - Structures in the making (what `/locate` finds), boss bars made by
//!   command and structures saved by structure blocks are not converted;
//!   [`Report::notes`] says so of the last two.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::Mutex;

use cubit_anvil::{ChunkIndex, Compression, RegionBuilder, StoredChunk};
use cubit_bedrock as bedrock;
use cubit_chunk::{BiomeStorage, BlockState, Chunk, Encode, EntityChunk, PalettedContainer, StoredBiome};
use cubit_nbt::{Compound, Flavor, List, NamedTag, Tag, TagKind};
use cubit_registry::{Collision, PlacedBlockEntity};

use crate::clipboard::{Clipboard, NOTHING, is_air, state_between, state_for_version};
use crate::region::Region;
use crate::stage::{Progress, RegionCache, RegionChunks, Selection, Stage, parallel};
use crate::world_data::{DataEdit, Value, WorldData};
use crate::{Dimension, Error, Layout, Result, substitutes};

mod maps;
mod packs;
mod players;
mod progress;
mod scores;

pub use players::Options;
use players::People;

/// What a world is converted to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// Java Edition at this data version, one of [`java_targets`].
    Java(i32),
    /// Bedrock Edition at [`cubit_registry::bedrock::BEDROCK_VERSION`].
    Bedrock,
}

impl Target {
    /// Such as `Java 1.20.6`.
    pub fn name(self) -> String {
        match self {
            Self::Java(v) => format!("Java {}", cubit_registry::version_name(v).unwrap_or("?")),
            Self::Bedrock => format!("Bedrock {}", cubit_registry::bedrock::BEDROCK_VERSION),
        }
    }

    /// The data version of the Java form its blocks are worked out in.
    fn form(self) -> i32 {
        match self {
            Self::Java(v) => v,
            Self::Bedrock => bedrock::JAVA_DOCUMENT_VERSION,
        }
    }

    /// The lowest and highest block of a dimension.
    fn heights(self, dimension: Dimension) -> (i32, i32) {
        match (self, dimension) {
            (Self::Java(v), Dimension::Overworld) if v >= TALL => (-64, 319),
            (Self::Bedrock, Dimension::Overworld) => (-64, 319),
            (Self::Bedrock, Dimension::Nether) => (0, 127),
            _ => (0, 255),
        }
    }
}

/// Since 1.18 a chunk is stored without its `Level` compound, its biomes by
/// name in its sections, and the Overworld is 384 blocks high.
const TALL: i32 = 2825;
/// Since 1.17 entities are stored in files of their own.
const ENTITY_FILES: i32 = 2681;
/// Biomes in cells of 4 x 4 x 4 rather than by column, since 1.15.
const BIOME_CELLS: i32 = 2203;

type Files = &'static [(&'static str, &'static [u8])];

macro_rules! template {
    ($version:literal) => {
        &[("level.dat", include_bytes!(concat!("../data/templates/", $version, "/level.dat")))]
    };
    ($version:literal, split) => {
        &[
            ("level.dat", include_bytes!(concat!("../data/templates/", $version, "/level.dat"))),
            (
                "data/minecraft/game_rules.dat",
                include_bytes!(concat!("../data/templates/", $version, "/data__minecraft__game_rules.dat")),
            ),
            (
                "data/minecraft/weather.dat",
                include_bytes!(concat!("../data/templates/", $version, "/data__minecraft__weather.dat")),
            ),
            (
                "data/minecraft/world_clocks.dat",
                include_bytes!(concat!("../data/templates/", $version, "/data__minecraft__world_clocks.dat")),
            ),
            (
                "data/minecraft/world_gen_settings.dat",
                include_bytes!(concat!(
                    "../data/templates/",
                    $version,
                    "/data__minecraft__world_gen_settings.dat"
                )),
            ),
        ]
    };
}

/// The settings files of a new world, by data version, oldest first; by
/// `tools/registry/world-templates.mjs`.
const TEMPLATES: &[(i32, Files)] = &[
    (1976, template!("1976")),
    (2230, template!("2230")),
    (2586, template!("2586")),
    (2730, template!("2730")),
    (2975, template!("2975")),
    (3337, template!("3337")),
    (3839, template!("3839")),
    (3955, template!("3955")),
    (4082, template!("4082")),
    (4189, template!("4189")),
    (4325, template!("4325")),
    (4671, template!("4671")),
    (4790, template!("4790", split)),
    (4903, template!("4903", split)),
    (5023, template!("5023", split)),
    (5141, template!("5141", split)),
];
/// The seed the templates' worlds were made with; every place that keeps it gets the source's.
const TEMPLATE_SEED: i64 = 1_747_564_154;
const BEDROCK_LEVEL: &[u8] = include_bytes!("../data/templates/bedrock/level.dat");

/// The Java versions a world can be converted to, oldest first, as data versions.
pub fn java_targets() -> impl Iterator<Item = i32> {
    TEMPLATES.iter().map(|(v, _)| *v)
}

/// Why a world of this kind is not converted to `target`; `None` where it is.
pub fn refusal(data_version: i32, is_bedrock: bool, target: Target) -> Option<String> {
    match target {
        Target::Bedrock if is_bedrock => Some("The world is a Bedrock world already.".to_owned()),
        Target::Java(v) if !java_targets().any(|t| t == v) => {
            Some("Cubit does not write worlds of that version.".to_owned())
        }
        Target::Java(v) if !is_bedrock && v >= data_version => Some(format!(
            "{} upgrades the world itself when it opens it: copy the world and open the copy.",
            target.name()
        )),
        _ => None,
    }
}

/// What a conversion made, and what it could not bring along.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    pub chunks: u64,
    /// Players brought along.
    pub players: u64,
    /// Chunks the source's game had not finished, left for the new one to make.
    pub unfinished: u64,
    /// Chunks whose land below y 0 the source's game had still to make: the
    /// new world, which goes as deep, has none there.
    pub shallow: u64,
    pub entities: u64,
    pub block_entities: u64,
    /// Blocks the target does not have, what stands in for each, and how many.
    pub replaced: Vec<(String, String, u64)>,
    /// The same for biomes, by name only.
    pub biomes: Vec<(String, String)>,
    /// Blocks above or below the target's heights.
    pub outside: u64,
    /// Parts of block data, entities and items the target cannot hold.
    pub lost: Vec<(String, u64)>,
    /// What a conversion does not bring along, as sentences.
    pub notes: Vec<String>,
}

fn list(items: Vec<Tag>) -> Result<Tag> {
    List::from_items(items).map(Tag::List).map_err(|e| error(e.to_string()))
}

/// The compounds of a list, none where there is no such list.
fn compound_list<'c>(c: &'c Compound, key: &str) -> impl Iterator<Item = &'c Compound> {
    c.get_list(key).into_iter().flat_map(List::iter).filter_map(Tag::as_compound)
}

fn error(reason: impl Into<String>) -> Error {
    Error::Edit { reason: reason.into() }
}

fn poisoned<T>(e: std::sync::PoisonError<T>) -> T {
    e.into_inner()
}

/// Counts gathered from many threads.
#[derive(Default)]
struct Tally {
    replaced: BTreeMap<(String, String), u64>,
    biomes: BTreeMap<(String, String), ()>,
    lost: BTreeMap<String, u64>,
    chunks: u64,
    unfinished: u64,
    shallow: u64,
    entities: u64,
    block_entities: u64,
    outside: u64,
}

/// Makes the world in `source` anew in the folder `out`, which must not
/// exist, for `target`. Stopped or failed, it leaves nothing behind.
pub fn convert_world(
    source: &Path,
    out: &Path,
    target: Target,
    options: &Options<'_>,
    progress: &Progress,
) -> Result<Report> {
    if out.exists() {
        return Err(error(format!("{} exists already; a converted world gets a new folder", out.display())));
    }
    let parent = out.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    if !parent.is_dir() {
        return Err(error(format!("there is no folder {}", parent.display())));
    }
    let stem = out.file_name().and_then(|n| n.to_str()).ok_or_else(|| error("the new folder has no name"))?;
    // Made beside its place and moved there when it is whole.
    let work = parent.join(format!(".{stem}.cubit-part"));
    let clean = || match std::fs::remove_dir_all(&work) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(Error::io(&work, e)),
        _ => Ok(()),
    };
    clean()?;
    let made = (|| {
        let world = work.join("world");
        std::fs::create_dir_all(&world).map_err(|e| Error::io(&world, e))?;
        // A stage that holds nothing: the source as its game saved it.
        let stage = Stage::open(&work.join("stage"), source)?;
        if let Some(why) = refusal(stage.world_version(), stage.is_bedrock(), target) {
            return Err(error(why));
        }
        let maps = maps::Carried::read(source, stage.is_bedrock(), target)?;
        let report =
            Conversion { stage: &stage, target, progress, maps }.run(source, &world, out, options)?;
        std::fs::rename(&world, out).map_err(|e| Error::io(out, e))?;
        Ok(report)
    })();
    let cleaned = clean();
    let report = made?;
    cleaned?;
    Ok(report)
}

struct Conversion<'a> {
    stage: &'a Stage,
    target: Target,
    progress: &'a Progress,
    maps: maps::Carried,
}

/// A source chunk in the target's form.
struct Converted {
    clip: Clipboard,
    biomes: Biomes,
    inhabited: i64,
}

/// The biomes of a converted chunk over the target's heights, by name.
struct Biomes {
    /// How many blocks a value covers each way: 1 where both the source and
    /// the target keep a biome for each block (Java since 26.4, Bedrock),
    /// else 4.
    side: usize,
    names: Vec<String>,
    /// An index into `names` for each place: y, then z, then x.
    values: Vec<u16>,
}

impl Biomes {
    /// How many values lie side by side in a chunk.
    fn width(&self) -> usize {
        16 / self.side
    }

    fn name(&self, value: usize) -> &str {
        &self.names[usize::from(self.values[value])]
    }
}

impl Conversion<'_> {
    /// Makes the world in `world`, to be moved to `out`.
    fn run(&self, source: &Path, world: &Path, out: &Path, options: &Options<'_>) -> Result<Report> {
        let tally = Mutex::new(Tally::default());
        let from = if self.stage.is_bedrock() {
            crate::bedrock_data::read_world_data(source)?
        } else {
            crate::world_data::read_world_data(source)?
        };
        let mut notes = self.settings(&from, world, options.name)?;
        let people = self.people(source, &from, out, options)?;
        let all = self.stage.finished_regions()?;
        self.progress.begin(all.iter().map(|(_, r)| r.iter().map(|(_, c)| c.len()).sum::<usize>()).sum());
        // The ids Bedrock's entities got, by their UUID.
        let mut entities = HashMap::new();
        match self.target {
            Target::Java(version) => {
                for (dimension, regions) in &all {
                    for (_, chunks) in regions {
                        self.java_region(world, version, *dimension, chunks, &people, &tally)?;
                    }
                }
            }
            Target::Bedrock => entities = self.bedrock(world, &all, &people, &tally)?,
        }
        people.write(world)?;
        let mut t = tally.into_inner().unwrap_or_else(poisoned);
        if t.chunks == 0 {
            return Err(error("the world holds no finished chunks to convert"));
        }
        for (what, n) in people.lost {
            *t.lost.entry(what).or_default() += n;
        }
        notes.extend(people.notes);
        notes.extend(self.maps.write(world, self.target)?);
        let board = scores::Scoreboard::read(source, self.stage.is_bedrock(), self.stage.world_version())?;
        if let Some(board) = board {
            let known = scores::Known { name: people.name.as_deref(), id: people.id, entities };
            notes.extend(board.write(world, self.target, &known, &mut t.lost)?);
        }
        if let Target::Java(version) = self.target
            && !self.stage.is_bedrock()
        {
            notes.extend(self.java_progress(source, world, version, &mut t.lost)?);
            notes.extend(packs::carry(source, world, version)?);
        } else {
            notes.push(
                "Statistics and advancements are not converted, as Bedrock keeps none in a world.".to_owned(),
            );
            if packs::has_packs(source) {
                notes.push(
                    "Data packs are not converted: Bedrock has behavior packs instead, of another form."
                        .to_owned(),
                );
            }
            if packs::has_storage(source) {
                notes.push("What commands stored is left out, as Bedrock has no command storage.".to_owned());
            }
        }
        if !self.stage.is_bedrock() {
            notes.extend(packs::left_out(source));
        }
        notes.push(
            "Where no chunk was, the new game makes land by its own rules, so the edges may not meet."
                .to_owned(),
        );
        let mut replaced: Vec<_> = t.replaced.into_iter().map(|((a, b), n)| (a, b, n)).collect();
        replaced.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
        Ok(Report {
            chunks: t.chunks,
            players: people.count,
            unfinished: t.unfinished,
            shallow: t.shallow,
            entities: t.entities,
            block_entities: t.block_entities,
            replaced,
            biomes: t.biomes.into_keys().collect(),
            outside: t.outside,
            lost: t.lost.into_iter().collect(),
            notes,
        })
    }

    // ----- Settings

    /// Writes the new world's settings files; returns notes on what was not taken over.
    fn settings(&self, from: &WorldData, world: &Path, name: Option<&str>) -> Result<Vec<String>> {
        let seed = match from.setting("seed").map(|s| &s.value) {
            Some(Value::Int(n)) => *n,
            Some(Value::Text(t)) => t.parse().unwrap_or(0),
            _ => 0,
        };
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()
            .and_then(|d| i64::try_from(d.as_millis()).ok())
            .unwrap_or(0);
        let refused = match self.target {
            Target::Java(version) => {
                let files = TEMPLATES.iter().find(|(v, _)| *v == version).map(|(_, f)| *f);
                for (path, bytes) in files.ok_or_else(|| error("no settings for that version"))? {
                    write_template(&world.join(path), bytes, seed, now)?;
                }
                let edits = edits(from, &crate::world_data::read_world_data(world)?, name, false);
                let mut refused = Vec::new();
                for edit in edits {
                    // One by one: a value the version does not take is left as a new world has it.
                    match crate::world_data::world_data_changes(world, std::slice::from_ref(&edit)) {
                        Ok(changes) => write_changes(world, &changes)?,
                        Err(_) => refused.push(key_of(&edit)),
                    }
                }
                refused
            }
            Target::Bedrock => {
                let path = world.join("level.dat");
                std::fs::write(&path, BEDROCK_LEVEL).map_err(|e| Error::io(&path, e))?;
                bedrock_error(bedrock::db_create(&world.join("db")))?;
                let edits = edits(from, &crate::bedrock_data::read_world_data(world)?, name, true);
                let mut made = bedrock_error(bedrock::World::open(world))?;
                let (mut level, refused) = crate::bedrock_data::level_with(&made.level, &edits);
                if let Some(root) = level.nbt.tag.as_compound_mut() {
                    root.insert("RandomSeed", Tag::Long(seed));
                    root.insert("LastPlayed", Tag::Long(now / 1000));
                }
                bedrock_error(made.write_level(level))?;
                let title = crate::bedrock_data::read_world_data(world)?;
                if let Some(Value::Text(t)) = title.setting("name").map(|s| &s.value) {
                    let path = world.join("levelname.txt");
                    std::fs::write(&path, t).map_err(|e| Error::io(&path, e))?;
                }
                refused
            }
        };
        let mut notes = Vec::new();
        if !refused.is_empty() {
            notes.push(format!("Settings left as a new world has them: {}.", refused.join(", ")));
        }
        Ok(notes)
    }

    // ----- Chunks

    /// A source chunk in the target's form; `None` where the game has not finished it.
    fn chunk(
        &self,
        dimension: Dimension,
        cx: i32,
        cz: i32,
        regions: &RegionCache,
        people: &People,
        tally: &Mutex<Tally>,
    ) -> Result<Option<Converted>> {
        let Some(chunk) = self.stage.current_chunk(dimension, cx, cz, regions)? else { return Ok(None) };
        if !chunk.is_finished() {
            tally.lock().unwrap_or_else(poisoned).unfinished += 1;
            return Ok(None);
        }
        let mut own = Tally { chunks: 1, ..Tally::default() };
        let (low, high) = self.target.heights(dimension);
        own.shallow = u64::from(low < 0 && chunk.awaits_depths());
        let sections: Vec<i32> =
            chunk.sections().iter().filter(|s| s.blocks.is_some()).map(|s| s.y).collect();
        let from = sections.iter().min().map_or(low, |s| s * 16);
        let to = sections.iter().max().map_or(high, |s| s * 16 + 15);
        for y in (from..=to).filter(|y| !(low..=high).contains(y)) {
            for i in 0..256usize {
                own.outside += u64::from(chunk.block(i % 16, y, i / 16).is_some_and(|b| !is_air(b)));
            }
        }
        let (x, z) = (cx * 16, cz * 16);
        let region = Region::Box(Selection::between([x, low, z], [x + 15, high, z + 15]));
        let clip = self.stage.copy_region_from(dimension, &region, regions, &Progress::new())?;
        let clip = if self.stage.is_bedrock() && self.target != Target::Bedrock {
            let (mut clip, mut lost) = (clip, Vec::new());
            clip.frames_to_java(&mut lost);
            for what in lost {
                *own.lost.entry(what).or_default() += 1;
            }
            clip
        } else {
            clip
        };
        let clip = self.fitted(clip, dimension, &mut own);
        let clip = match people.beside.get(&(dimension, cx, cz)) {
            Some(entities) => clip.and_entities(entities),
            None => clip,
        };
        let (clip, translated) = clip.for_world_with(
            self.target.form(),
            self.target == Target::Bedrock,
            people.owner,
            self.maps.numbers.as_ref(),
        );
        for (what, n) in translated.unknown.into_iter().chain(translated.data_lost) {
            *own.lost.entry(what).or_default() += n;
        }
        let clip = match self.target {
            Target::Java(version) => clip.with_things(|c, entity| known(c, entity, version, &mut own.lost)),
            Target::Bedrock => clip,
        };
        let biomes = self.biomes(&chunk, dimension, (low, high), &mut own);
        own.entities = clip.entities().len() as u64;
        own.block_entities = clip.block_entity_list().len() as u64;
        let inhabited = chunk.inhabited_ticks().unwrap_or(0);
        merge(&mut tally.lock().unwrap_or_else(poisoned), own);
        Ok(Some(Converted { clip, biomes, inhabited }))
    }

    /// A state the target has for `state`, and the name of one it does not.
    fn fit(&self, state: &BlockState, dimension: Dimension) -> (BlockState, bool) {
        let (from, to) = (self.stage.world_version(), self.target.form());
        let has = |s: BlockState| self.target != Target::Bedrock || cubit_registry::bedrock::has_block(&s);
        if state_for_version(state, to).is_some_and(has) {
            return (state.clone(), true);
        }
        let whole = cubit_registry::collision(state, from) == Collision::Full;
        (substitutes::block(state, to, dimension, whole), false)
    }

    /// The copy with every block the target does not have replaced.
    fn fitted(&self, clip: Clipboard, dimension: Dimension, own: &mut Tally) -> Clipboard {
        let fits: Vec<(BlockState, bool)> = clip.palette().iter().map(|s| self.fit(s, dimension)).collect();
        if fits.iter().all(|(_, same)| *same) {
            return clip;
        }
        let mut counts: HashMap<u16, u64> = HashMap::new();
        for i in clip.raw_indices() {
            *counts.entry(*i).or_default() += 1;
        }
        for (i, (with, same)) in fits.iter().enumerate() {
            let n = u16::try_from(i).ok().and_then(|i| counts.get(&i)).copied().unwrap_or(0);
            if !same && n > 0 {
                let key = (clip.palette()[i].name.clone(), with.name.clone());
                *own.replaced.entry(key).or_default() += n;
            }
        }
        clip.with_palette(fits.into_iter().map(|(s, _)| s).collect())
    }

    /// The biomes of the target's heights, by their names there.
    fn biomes(
        &self,
        chunk: &Chunk,
        dimension: Dimension,
        (low, high): (i32, i32),
        own: &mut Tally,
    ) -> Biomes {
        let from = cubit_registry::biomes(chunk.data_version());
        let to = cubit_registry::biomes(self.target.form());
        let is_bedrock = self.target == Target::Bedrock;
        let knows = |n: &str| {
            if is_bedrock { cubit_registry::bedrock::bedrock_biome(n).is_some() } else { to.knows(n) }
        };
        let by_block = self.target.form() >= cubit_chunk::BLOCK_BIOMES
            && chunk.biome_storage() == Some(BiomeStorage::Blocks);
        let side = if by_block { 1 } else { 4 };
        let layer = (16 / side) * (16 / side);
        let mut known: HashMap<String, u16> = HashMap::new();
        // The ground's first, for what lies below everything the source keeps.
        let mut names = vec![substitutes::biome("", dimension, &knows).0];
        let mut out: Vec<u16> = Vec::new();
        for y in (low..=high).step_by(side) {
            for z in (0..16).step_by(side) {
                for x in (0..16).step_by(side) {
                    let stored = match chunk.stored_biome(x, y, z) {
                        Some(StoredBiome::Name(n)) => Some(n),
                        Some(StoredBiome::Id(id)) => from.name_of(id),
                        None => None,
                    };
                    let Some(name) = stored else {
                        // Below or above what the source keeps: as the place under it, else the ground's.
                        out.push(out.len().checked_sub(layer).map_or(0, |under| out[under]));
                        continue;
                    };
                    let found = known.get(name).copied().unwrap_or_else(|| {
                        let (found, same) = substitutes::biome(name, dimension, &knows);
                        if !same {
                            own.biomes.insert((name.to_owned(), found.clone()), ());
                        }
                        let at = names.iter().position(|n| *n == found).unwrap_or_else(|| {
                            names.push(found);
                            names.len() - 1
                        });
                        let at = u16::try_from(at).unwrap_or(0);
                        known.insert(name.to_owned(), at);
                        at
                    });
                    out.push(found);
                }
            }
        }
        Biomes { side, names, values: out }
    }

    // ----- Java

    fn java_region(
        &self,
        world: &Path,
        version: i32,
        dimension: Dimension,
        chunks: &[(i32, i32)],
        people: &People,
        tally: &Mutex<Tally>,
    ) -> Result<()> {
        let Some(&(cx, cz)) = chunks.first() else { return Ok(()) };
        let regions = self.stage.cache()?;
        let made = parallel(chunks, self.progress, true, |&(cx, cz)| {
            let Some(c) = self.chunk(dimension, cx, cz, &regions, people, tally)? else { return Ok(None) };
            let (blocks, entities) = self.java_chunk(version, dimension, cx, cz, &c)?;
            let store = |doc: &NamedTag| -> Result<StoredChunk<'static>> {
                let nbt = cubit_nbt::to_vec(doc, Flavor::Java).map_err(|e| error(e.to_string()))?;
                let data = Compression::Zlib.compress(&nbt).map_err(|e| error(e.to_string()))?;
                Ok(StoredChunk {
                    compression: Compression::Zlib,
                    external: false,
                    data: data.into(),
                    timestamp: 0,
                })
            };
            Ok(Some((cx, cz, store(&blocks)?, entities.as_ref().map(store).transpose()?)))
        })?;
        let (mut blocks, mut entities) = (RegionBuilder::new(), RegionBuilder::new());
        let (mut any, mut any_entities) = (false, false);
        for (cx, cz, block, entity) in made.into_iter().flatten() {
            let local = |v: i32| usize::try_from(v.rem_euclid(32)).unwrap_or(0);
            let Some(index) = ChunkIndex::new(local(cx), local(cz)) else { continue };
            blocks.insert(index, block);
            any = true;
            if let Some(e) = entity {
                entities.insert(index, e);
                any_entities = true;
            }
        }
        let layout = Layout::single(world, version);
        let (rx, rz) = (cx.div_euclid(32), cz.div_euclid(32));
        let write = |folder: &str, builder: &RegionBuilder| -> Result<()> {
            let dir = world.join(layout.folder(dimension, folder));
            std::fs::create_dir_all(&dir).map_err(|e| Error::io(&dir, e))?;
            let built = builder.build().map_err(|e| error(e.to_string()))?;
            let path = dir.join(format!("r.{rx}.{rz}.mca"));
            std::fs::write(&path, built.region).map_err(|e| Error::io(&path, e))?;
            for (index, bytes) in built.external {
                let at = |r: i32, i: usize| r * 32 + i32::try_from(i).unwrap_or(0);
                let path = dir.join(format!("c.{}.{}.mcc", at(rx, index.x()), at(rz, index.z())));
                std::fs::write(&path, bytes).map_err(|e| Error::io(&path, e))?;
            }
            Ok(())
        };
        if any {
            write("region", &blocks)?;
        }
        if any_entities {
            write("entities", &entities)?;
        }
        Ok(())
    }

    /// A chunk's document, and its entities' where the version keeps them apart.
    fn java_chunk(
        &self,
        version: i32,
        dimension: Dimension,
        cx: i32,
        cz: i32,
        c: &Converted,
    ) -> Result<(NamedTag, Option<NamedTag>)> {
        let chunk_error = |e: cubit_chunk::ChunkError| error(format!("chunk {cx} {cz}: {e}"));
        let (low, high) = self.target.heights(dimension);
        let mut chunk =
            Chunk::from_nbt(empty_chunk(version, (low, high), cx, cz, c.inhabited)?).map_err(chunk_error)?;
        let palette = c.clip.palette();
        let stored: Vec<BlockState> =
            palette.iter().map(|s| cubit_registry::for_storage(s, version)).collect();
        let air: Vec<bool> = palette.iter().map(is_air).collect();
        // Blocks whose form follows their neighbours, for the game to fit: where it does not come from the source.
        let replaced = |s: &BlockState| self.stage.is_bedrock() && joins(s);
        let fit: Vec<bool> = palette.iter().map(replaced).collect();
        let mut fitted = Vec::new();
        let indices = c.clip.raw_indices();
        for (n, y) in (low..=high).step_by(16).enumerate() {
            let cells = &indices[n * 4096..(n + 1) * 4096];
            if cells.iter().all(|&i| i == NOTHING || air[usize::from(i)]) {
                continue;
            }
            let mut own: Vec<BlockState> = Vec::new();
            let mut slots: HashMap<u16, u16> = HashMap::new();
            let mut values = Vec::with_capacity(4096);
            for (at, &i) in cells.iter().enumerate() {
                let slot = *slots.entry(i).or_insert_with(|| {
                    let state = match stored.get(usize::from(i)) {
                        Some(s) if i != NOTHING => s.clone(),
                        _ => BlockState::new("minecraft:air"),
                    };
                    let found = own.iter().position(|s| *s == state).unwrap_or_else(|| {
                        own.push(state);
                        own.len() - 1
                    });
                    u16::try_from(found).unwrap_or(0)
                });
                values.push(slot);
                if i != NOTHING && fit[usize::from(i)] {
                    let at = i32::try_from(at).unwrap_or(0);
                    fitted.push([cx * 16 + at % 16, y + at / 256, cz * 16 + at / 16 % 16]);
                }
            }
            *chunk.blocks_mut(y).map_err(chunk_error)? =
                PalettedContainer::from_parts(own, values).map_err(chunk_error)?;
        }
        let table = cubit_registry::biomes(version);
        let (side, width) = (c.biomes.side, c.biomes.width());
        for i in 0..c.biomes.values.len() {
            let name = c.biomes.name(i);
            let (x, z) = (i % width * side, i / width % width * side);
            let y = low + i32::try_from(i / (width * width) * side).unwrap_or(0);
            if !table.numeric() {
                // Since 26.4 every block has its own: all a value covers get it.
                let side = if chunk.biome_storage() == Some(BiomeStorage::Blocks) { side } else { 1 };
                for dy in 0..i32::try_from(side).unwrap_or(1) {
                    for (dx, dz) in (0..side * side).map(|n| (n % side, n / side)) {
                        chunk.set_biome(x + dx, y + dy, z + dz, StoredBiome::Name(name));
                    }
                }
                continue;
            }
            let Some(id) = table.id_of(name) else { continue };
            if version >= BIOME_CELLS && dimension != Dimension::Overworld {
                chunk.set_biome(x, y, z, StoredBiome::Id(id));
            } else if version >= BIOME_CELLS {
                // The game reads a column's biome from its lowest cell there, where a cave's may be: the land's at sea level.
                if y == 64 {
                    for y in (low..=high).step_by(4) {
                        chunk.set_biome(x, y, z, StoredBiome::Id(id));
                    }
                }
            } else if y == 64 {
                // By column, as the land is at sea level.
                for (dx, dz) in (0..16).map(|n| (n % 4, n / 4)) {
                    chunk.set_biome(x + dx, y, z + dz, StoredBiome::Id(id));
                }
            }
        }
        let mut data = Vec::new();
        for (local, entity) in c.clip.block_entity_list() {
            let at = [cx * 16 + local[0], low + local[1], cz * 16 + local[2]];
            // A block that stands in for another may keep other data, or none.
            let wanted = c.clip.block(*local).map(|s| cubit_registry::placed_block_entity(version, &s.name));
            let fits = match wanted {
                Some(PlacedBlockEntity::Of(kind)) => entity.get_str("id") == Some(kind),
                Some(PlacedBlockEntity::Unknown) => true,
                _ => false,
            };
            if fits {
                data.push(Clipboard::placed_entity(entity, at));
            }
        }
        chunk.put_block_entities(data).map_err(chunk_error)?;
        chunk.request_shape_updates(fitted).map_err(chunk_error)?;
        let entities = c.clip.entities().to_vec();
        let mut apart = None;
        if version >= ENTITY_FILES {
            if !entities.is_empty() {
                let mut e = EntityChunk::empty(version, cx, cz);
                e.push_entities(entities).map_err(chunk_error)?;
                apart = Some(e.nbt().clone());
            }
        } else {
            chunk.push_entities(entities).map_err(chunk_error)?;
        }
        Ok((chunk.to_nbt(Encode::All).map_err(chunk_error)?, apart))
    }

    // ----- Bedrock

    /// Writes a Bedrock world's chunks and entities; returns the ids those got, by their UUID.
    fn bedrock(
        &self,
        world: &Path,
        all: &[(Dimension, Vec<RegionChunks>)],
        people: &People,
        tally: &Mutex<Tally>,
    ) -> Result<HashMap<u128, i64>> {
        let mut made = bedrock_error(bedrock::World::open(world))?;
        let mut entity_chunks = Vec::new();
        for (dimension, regions) in all {
            let bd = match dimension {
                Dimension::Overworld => bedrock::Dimension::OVERWORLD,
                Dimension::Nether => bedrock::Dimension::NETHER,
                Dimension::End => bedrock::Dimension::END,
            };
            let low = self.target.heights(*dimension).0;
            for (_, chunks) in regions {
                let cache = self.stage.cache()?;
                // A part of a region at a time: its blocks are held until they are written.
                for part in chunks.chunks(128) {
                    let converted = parallel(part, self.progress, true, |&(cx, cz)| {
                        Ok(self.chunk(*dimension, cx, cz, &cache, people, tally)?.map(|c| ((cx, cz), c)))
                    })?;
                    let converted: Vec<((i32, i32), Converted)> = converted.into_iter().flatten().collect();
                    let ground = substitutes::biome("", *dimension, &|n| {
                        cubit_registry::bedrock::bedrock_biome(n).is_some()
                    });
                    let ground = cubit_registry::bedrock::bedrock_biome(&ground.0).unwrap_or(1);
                    let fresh: Vec<_> = converted
                        .iter()
                        .flat_map(|((cx, cz), _)| bedrock::fresh::new_chunk(bd, *cx, *cz, ground))
                        .collect();
                    bedrock_error(made.db.write(&fresh))?;
                    // Half of a double chest may lie in a chunk not written yet: the source says what is there.
                    let elsewhere = |d: bedrock::Dimension, at: [i32; 3]| -> Option<BlockState> {
                        let key = (at[0].div_euclid(16), at[2].div_euclid(16));
                        let chunk = self.stage.current_chunk(*dimension, key.0, key.1, &cache).ok()??;
                        let local = |v: i32| usize::try_from(v.rem_euclid(16)).unwrap_or(0);
                        let state = chunk.block(local(at[0]), at[1], local(at[2])).filter(|_| d == bd)?;
                        let from = chunk.data_version();
                        let state = cubit_registry::complete(state, from);
                        let state = state_between(&state, from, self.target.form())?;
                        Some(cubit_registry::complete(&state, self.target.form()).into_owned())
                    };
                    let made_ref = &made;
                    let changes = parallel(&converted, self.progress, false, |((cx, cz), c)| {
                        let edits = bedrock_edits(bd, low, *cx, *cz, c);
                        bedrock_error(made_ref.edit_with(&edits, &elsewhere))
                    })?;
                    let changes: Vec<_> = changes.into_iter().flatten().collect();
                    bedrock_error(made.db.write(&changes))?;
                    for ((cx, cz), c) in converted {
                        if !c.clip.entities().is_empty() {
                            entity_chunks.push(bedrock::EntityChunkEdit {
                                dimension: bd,
                                cx,
                                cz,
                                entities: c.clip.entities().to_vec(),
                            });
                        }
                    }
                }
            }
        }
        let entities = bedrock_error(made.entity_edit(&entity_chunks))?;
        if let Some(count) = entities.world_start_count {
            let level = bedrock_error(bedrock::with_world_start_count(&made.level, count))?;
            bedrock_error(made.write_level(level))?;
        }
        bedrock_error(made.db.write(&entities.changes))?;
        Ok(entities.new_ids.iter().filter_map(|(uuid, id)| Some((scores::uuid_number(uuid)?, *id))).collect())
    }
}

/// An entity or block entity without the kinds of mobs and items a Java
/// version does not have, each named in `lost`; `None` for an entity that is one.
fn known(mut c: Compound, entity: bool, version: i32, lost: &mut BTreeMap<String, u64>) -> Option<Compound> {
    if entity && let Some(id) = c.get_str("id").filter(|id| !cubit_registry::has_entity(version, id)) {
        *lost.entry(format!("{id}, which that version does not have")).or_default() += 1;
        return None;
    }
    strip(&mut c, version, lost);
    Some(c)
}

/// The item a compound is a stack of, where the version does not have it.
fn unknown_item(t: &Tag, version: i32) -> Option<String> {
    let c = t.as_compound()?;
    let id = c.get_str("id").filter(|_| c.contains_key("Count") || c.contains_key("count"))?;
    let mine = id.starts_with("minecraft:") && id != "minecraft:air";
    (mine && cubit_registry::item(version, id).is_none()).then(|| id.to_owned())
}

fn strip(c: &mut Compound, version: i32, lost: &mut BTreeMap<String, u64>) {
    let mut lose =
        |id: String| *lost.entry(format!("item {id}, which that version does not have")).or_default() += 1;
    let keys: Vec<String> = c.iter().map(|(k, _)| k.to_string_lossy().into_owned()).collect();
    let mut gone = Vec::new();
    for key in &keys {
        let Some(tag) = c.get_mut(key) else { continue };
        if let Some(id) = unknown_item(tag, version) {
            lose(id);
            gone.push(key.clone());
            continue;
        }
        let Tag::List(l) = tag else { continue };
        let mut kept = Vec::with_capacity(l.len());
        for item in l.iter() {
            // A trade lives by all it names; equipment by its place in the list.
            let trade = key == "Recipes";
            let named = match item.as_compound() {
                Some(r) if trade => ["buy", "buyB", "sell"]
                    .iter()
                    .find_map(|k| r.get(k).and_then(|t| unknown_item(t, version))),
                _ => unknown_item(item, version),
            };
            match named {
                None => kept.push(item.clone()),
                Some(id) => {
                    lose(id);
                    if matches!(key.as_str(), "ArmorItems" | "HandItems") {
                        kept.push(Tag::Compound(Compound::new()));
                    }
                }
            }
        }
        if let Ok(kept) = List::from_items(kept) {
            *l = kept;
        }
    }
    for key in gone {
        c.remove(&key);
    }
    for key in keys {
        match c.get_mut(&key) {
            Some(Tag::Compound(inner)) => strip(inner, version, lost),
            Some(Tag::List(l)) => {
                let riders = key == "Passengers";
                let mut items: Vec<Tag> = Vec::with_capacity(l.len());
                for item in l.iter() {
                    match item {
                        Tag::Compound(inner) => {
                            items.extend(known(inner.clone(), riders, version, lost).map(Tag::Compound));
                        }
                        other => items.push(other.clone()),
                    }
                }
                if let Ok(items) = List::from_items(items) {
                    *l = items;
                }
            }
            _ => {}
        }
    }
}

fn bedrock_error<T, E: std::fmt::Display>(r: std::result::Result<T, E>) -> Result<T> {
    r.map_err(|e| error(e.to_string()))
}

/// A converted chunk as edits of a Bedrock chunk of air.
fn bedrock_edits(dimension: bedrock::Dimension, low: i32, cx: i32, cz: i32, c: &Converted) -> bedrock::Edits {
    let (x, z) = (cx * 16, cz * 16);
    let palette = c.clip.palette();
    let air: Vec<bool> = palette.iter().map(is_air).collect();
    let mut edits = bedrock::Edits::default();
    for (at, &i) in c.clip.raw_indices().iter().enumerate() {
        if i == NOTHING || air[usize::from(i)] {
            continue;
        }
        let n = i32::try_from(at).unwrap_or(0);
        edits.blocks.push(bedrock::SetBlock {
            dimension,
            at: [x + n % 16, low + n / 256, z + n / 16 % 16],
            state: palette[usize::from(i)].clone(),
        });
    }
    for (local, data) in c.clip.block_entity_list() {
        if let Some(record) = data.get_compound("bedrock") {
            edits.block_entities.push(bedrock::PutBlockEntity {
                dimension,
                at: [x + local[0], low + local[1], z + local[2]],
                data: record.clone(),
            });
        }
    }
    // Runs of one biome up a column, each one box.
    let (side, width) = (c.biomes.side, c.biomes.width());
    let layer = width * width;
    let layers = c.biomes.values.len() / layer;
    for cell in 0..layer {
        let mut start = 0;
        while start < layers {
            let value = c.biomes.values[start * layer + cell];
            let end = (start..layers)
                .take_while(|l| c.biomes.values[l * layer + cell] == value)
                .last()
                .unwrap_or(start);
            let at = |v: usize| i32::try_from(v * side).unwrap_or(0);
            let from = [x + at(cell % width), low + at(start), z + at(cell / width)];
            let last = at(1) - 1;
            edits.biomes.push(bedrock::SetBiome {
                dimension,
                from,
                to: [from[0] + last, low + at(end) + last, from[2] + last],
                biome: c.biomes.name(start * layer + cell).to_owned(),
            });
            start = end + 1;
        }
    }
    edits
}

/// Whether a block's state says what it is joined to.
fn joins(s: &BlockState) -> bool {
    s.property("north").is_some() || (s.property("shape").is_some() && s.property("half").is_some())
}

fn merge(into: &mut Tally, from: Tally) {
    for (k, n) in from.replaced {
        *into.replaced.entry(k).or_default() += n;
    }
    for (k, n) in from.lost {
        *into.lost.entry(k).or_default() += n;
    }
    into.biomes.extend(from.biomes);
    into.chunks += from.chunks;
    into.entities += from.entities;
    into.block_entities += from.block_entities;
    into.outside += from.outside;
    into.shallow += from.shallow;
}

/// The edits that give the new world the source's settings and rules, as
/// far as it has them. A rule whose usual value differs between the
/// editions (`randomTickSpeed` is 3 in Java, 1 in Bedrock) stays.
fn edits(from: &WorldData, to: &WorldData, name: Option<&str>, to_bedrock: bool) -> Vec<DataEdit> {
    let other_edition = to_bedrock || from.rules.iter().any(|r| r.id == "showCoordinates");
    let mut out = Vec::new();
    for s in &from.settings {
        if matches!(s.key, "seed" | "last_played" | "game_time" | "spawn_angle")
            || to.setting(s.key).is_none()
        {
            continue;
        }
        let value = match (s.key, name) {
            ("name", Some(n)) => Value::Text(n.to_owned()),
            _ => s.value.clone(),
        };
        if to.setting(s.key).is_some_and(|t| t.value != value) {
            out.push(DataEdit::Setting { key: s.key.to_owned(), value });
        }
    }
    for r in &to.rules {
        let (key, opposite) = substitutes::rule(&r.id);
        if other_edition
            && matches!(key.as_str(), "randomtickspeed" | "spawnradius" | "maxcommandchainlength")
        {
            continue;
        }
        let Some((found, was)) = from.rules.iter().find_map(|f| {
            let (k, o) = substitutes::rule(&f.id);
            (k == key).then_some((f, o))
        }) else {
            continue;
        };
        let value = match &found.value {
            Value::Bool(b) => Value::Bool(*b != (was != opposite)),
            v => v.clone(),
        };
        if value != r.value && std::mem::discriminant(&value) == std::mem::discriminant(&r.value) {
            out.push(DataEdit::Rule { id: r.id.clone(), value });
        }
    }
    out
}

fn key_of(edit: &DataEdit) -> String {
    match edit {
        DataEdit::Setting { key, .. } => key.replace('_', " "),
        DataEdit::Rule { id, .. } => id.clone(),
        _ => String::new(),
    }
}

/// Every long that is the template's seed made the source's.
fn reseed(tag: &mut Tag, seed: i64) {
    match tag {
        Tag::Long(v) if *v == TEMPLATE_SEED => *v = seed,
        Tag::Compound(c) => {
            let keys: Vec<String> = c.iter().map(|(k, _)| k.to_string_lossy().into_owned()).collect();
            for k in keys {
                if let Some(t) = c.get_mut(&k) {
                    reseed(t, seed);
                }
            }
        }
        _ => {}
    }
}

/// Writes one settings file of a new Java world.
fn write_template(path: &Path, bytes: &[u8], seed: i64, now: i64) -> Result<()> {
    use std::io::Read;
    let mut nbt = Vec::new();
    flate2::read::GzDecoder::new(bytes).read_to_end(&mut nbt).map_err(|e| Error::io(path, e))?;
    let nbt_error = |source| Error::Nbt { path: path.to_owned(), source };
    let mut doc = cubit_nbt::from_slice_prefix(&nbt, Flavor::Java).map_err(nbt_error)?.0;
    reseed(&mut doc.tag, seed);
    if let Some(Tag::Compound(data)) = doc.tag.as_compound_mut().and_then(|c| c.get_mut("Data"))
        && data.contains_key("LastPlayed")
    {
        data.insert("LastPlayed", Tag::Long(now));
    }
    write_gz(path, &doc)
}

/// Writes a Java data file, with the folders it lies in.
fn write_gz(path: &Path, doc: &NamedTag) -> Result<()> {
    use std::io::Write;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| Error::io(dir, e))?;
    }
    let nbt = cubit_nbt::to_vec(doc, Flavor::Java)
        .map_err(|source| Error::Nbt { path: path.to_owned(), source })?;
    let file = std::fs::File::create(path).map_err(|e| Error::io(path, e))?;
    let mut gz = flate2::write::GzEncoder::new(file, flate2::Compression::default());
    gz.write_all(&nbt).map_err(|e| Error::io(path, e))?;
    gz.finish().map_err(|e| Error::io(path, e))?;
    Ok(())
}

fn write_changes(world: &Path, changes: &[cubit_session::Change]) -> Result<()> {
    for c in changes {
        let path = world.join(&c.path);
        if let Some(cubit_session::Contents::Bytes(b)) = &c.contents {
            std::fs::write(&path, b).map_err(|e| Error::io(&path, e))?;
        }
    }
    Ok(())
}

/// A finished chunk of air as the version stores one, its light for the game to compute.
fn empty_chunk(version: i32, (low, high): (i32, i32), cx: i32, cz: i32, inhabited: i64) -> Result<NamedTag> {
    let list = |items: Vec<Tag>| List::from_items(items).map(Tag::List).map_err(|e| error(e.to_string()));
    let compounds = || Tag::List(List::empty(TagKind::Compound));
    let compound = |entries: Vec<(&str, Tag)>| {
        let mut c = Compound::new();
        for (k, v) in entries {
            c.insert(k, v);
        }
        Tag::Compound(c)
    };
    let text = |t: &str| Tag::String(t.into());
    let mut shared = vec![
        ("xPos", Tag::Int(cx)),
        ("zPos", Tag::Int(cz)),
        ("LastUpdate", Tag::Long(0)),
        ("InhabitedTime", Tag::Long(inhabited)),
        ("Heightmaps", compound(vec![])),
        ("isLightOn", Tag::Byte(0)),
    ];
    let root = if version >= TALL {
        let mut sections = Vec::new();
        for y in (low..=high).step_by(16) {
            let single = |item: Tag| Ok::<_, Error>(compound(vec![("palette", list(vec![item])?)]));
            sections.push(compound(vec![
                ("Y", Tag::Byte(i8::try_from(y / 16).unwrap_or(0))),
                ("block_states", single(BlockState::new("minecraft:air").to_nbt(version))?),
                ("biomes", single(text("minecraft:plains"))?),
            ]));
        }
        shared.extend([
            ("DataVersion", Tag::Int(version)),
            ("yPos", Tag::Int(low / 16)),
            (
                if version >= cubit_chunk::BLOCK_BIOMES { "status" } else { "Status" },
                text(if version >= 3454 { "minecraft:full" } else { "full" }),
            ),
            ("sections", list(sections)?),
            ("block_entities", compounds()),
            ("block_ticks", compounds()),
            ("fluid_ticks", compounds()),
            ("structures", compound(vec![("References", compound(vec![])), ("starts", compound(vec![]))])),
        ]);
        compound(shared)
    } else {
        let biomes = if version >= BIOME_CELLS { 1024 } else { 256 };
        shared.extend([
            ("Status", text("full")),
            ("Sections", compounds()),
            ("Biomes", Tag::IntArray(vec![1; biomes])),
            ("TileEntities", compounds()),
            ("TileTicks", compounds()),
            ("LiquidTicks", compounds()),
            ("Structures", compound(vec![("References", compound(vec![])), ("Starts", compound(vec![]))])),
        ]);
        if version < ENTITY_FILES {
            shared.push(("Entities", compounds()));
        }
        compound(vec![("DataVersion", Tag::Int(version)), ("Level", compound(shared))])
    };
    Ok(NamedTag::new(root))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_template_is_there_and_made_with_the_seed_it_is_said_to_be() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/data/templates");
        assert_eq!(std::fs::read_dir(dir).unwrap().count(), TEMPLATES.len() + 1);
        for (version, files) in TEMPLATES {
            assert!(cubit_registry::version_name(*version).is_some(), "{version} has a name");
            let seeded = files.iter().any(|(_, bytes)| {
                use std::io::Read;
                let mut nbt = Vec::new();
                flate2::read::GzDecoder::new(*bytes).read_to_end(&mut nbt).unwrap();
                nbt.windows(8).any(|w| w == TEMPLATE_SEED.to_be_bytes())
            });
            assert!(seeded, "{version}");
        }
    }

    #[test]
    fn what_the_game_does_better_is_refused() {
        assert!(refusal(2586, false, Target::Java(5023)).unwrap().contains("upgrades the world itself"));
        assert!(refusal(5023, false, Target::Java(5023)).is_some());
        assert!(refusal(5023, true, Target::Bedrock).is_some());
        assert!(refusal(5023, false, Target::Java(1631)).unwrap().contains("does not write"));
        assert_eq!(refusal(5023, false, Target::Java(1976)), None);
        assert_eq!(refusal(1631, false, Target::Bedrock), None);
        assert_eq!(refusal(5023, true, Target::Java(5023)), None);
    }
}
