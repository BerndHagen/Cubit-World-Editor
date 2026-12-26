//! Staged editing: operations change a copy of the world's chunks kept in a
//! stage folder, with a history that can be undone and redone, and nothing
//! reaches the world until [`Stage::changes`] is committed through a
//! [`cubit_session::Session`].
//!
//! The stage folder holds:
//!
//! - `stage.dat`: the world, how many operations are applied, and an
//!   operation, undo or redo that was interrupted;
//! - `chunks/<dimension>/c.<x>.<z>.z`: each staged chunk's NBT document as
//!   it is now, zlib-compressed;
//! - `ops/<n>/`: operation `n`, its chunks before and after it (`before/`,
//!   `after/`; a `.disk` file stands for "as the world has it"), and
//!   `op.dat`, written last, with the digest of each region file it was the
//!   first to read. A new operation is built in `ops/next/` and moved into
//!   the history once complete.
//!
//! Every step is safe against a crash: an operation, undo or redo marks
//! itself pending in `stage.dat` first; an operation records a chunk's
//! "before" before it changes the chunk. On opening, a pending operation is
//! finished if its `op.dat` was written and rolled back otherwise, and a
//! pending undo or redo is finished; both steps give the same result when
//! run twice. The world is
//! read, never written, until the changes are committed, and a region file
//! the game changed since it was staged makes the commit fail rather than
//! overwrite the game's work.
//!
//! An operation works on its chunks in parallel, on every core; the result
//! never depends on the order the threads finish in. A [`Progress`] follows
//! it from another thread and can stop it: a stopped operation is rolled
//! back as a failed one is, and leaves the stage as it was.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Instant;

use cubit_anvil::{ChunkIndex, Region as RegionFile};
use cubit_chunk::{BlockState, Chunk, Encode, EntityChunk};
use cubit_datafix::numeric::Era;
use cubit_nbt::{Compound, Flavor, List, NamedTag, Tag, TagKind};
use cubit_session::Change;
use cubit_session::hash::{Digest, digest};

use crate::chunk_data::{ChunkData, ChunkEdit, Part, PartData};
use crate::clipboard::{Clipboard, CopiedBiomes, MAX_BLOCKS, NOTHING, is_air};
use crate::edit::{Replacement, rewrite_region};
use crate::entity::Placer;
use crate::place::place_in_chunk;
use crate::region::{Region, touches};
use crate::substitutes::same_biome;
use crate::transform::{Mirror, Transform};
use crate::{Dimension, Error, Layout, Result, data_version};

fn stage_error(reason: impl Into<String>) -> Error {
    Error::Edit { reason: reason.into() }
}

/// A box of blocks, both corners included.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    pub min: [i32; 3],
    pub max: [i32; 3],
}

impl Selection {
    /// The box between two corners, in any order.
    pub fn between(a: [i32; 3], b: [i32; 3]) -> Self {
        Self {
            min: [a[0].min(b[0]), a[1].min(b[1]), a[2].min(b[2])],
            max: [a[0].max(b[0]), a[1].max(b[1]), a[2].max(b[2])],
        }
    }

    /// How many blocks it holds.
    pub fn volume(&self) -> u64 {
        (0..3).map(|i| u64::try_from(self.max[i] - self.min[i] + 1).unwrap_or(0)).product()
    }

    /// The chunks it touches, as chunk coordinates.
    pub fn chunks(&self) -> impl Iterator<Item = (i32, i32)> + use<> {
        let (x0, x1) = (self.min[0].div_euclid(16), self.max[0].div_euclid(16));
        let (z0, z1) = (self.min[2].div_euclid(16), self.max[2].div_euclid(16));
        (z0..=z1).flat_map(move |cz| (x0..=x1).map(move |cx| (cx, cz)))
    }
}

/// Blocks to place, each chosen by weight: the same position always gets
/// the same block, so a preview shows exactly what applying does.
#[derive(Clone, Debug, PartialEq)]
pub struct Pattern {
    entries: Vec<(BlockState, u32)>,
    total: u64,
}

impl Pattern {
    /// One block everywhere.
    pub fn single(state: BlockState) -> Self {
        Self { entries: vec![(state, 1)], total: 1 }
    }

    /// Blocks by weight; weights of zero are left out.
    pub fn weighted(entries: Vec<(BlockState, u32)>) -> Result<Self> {
        let entries: Vec<_> = entries.into_iter().filter(|(_, w)| *w > 0).collect();
        let total = entries.iter().map(|(_, w)| u64::from(*w)).sum();
        if total == 0 {
            return Err(stage_error("a pattern needs at least one block with a weight above zero"));
        }
        Ok(Self { entries, total })
    }

    pub(crate) fn pick(&self, p: [i32; 3]) -> &BlockState {
        &self.entries[self.pick_place(p)].0
    }

    /// Which of its blocks, in their order, a position gets.
    pub(crate) fn pick_place(&self, [x, y, z]: [i32; 3]) -> usize {
        if self.entries.len() == 1 {
            return 0;
        }
        // SplitMix64 of the position: well spread, the same on every run.
        let mut h = i64::from(x).cast_unsigned().wrapping_mul(0x9E37_79B9_7F4A_7C15)
            ^ i64::from(y).cast_unsigned().wrapping_mul(0xC2B2_AE3D_27D4_EB4F)
            ^ i64::from(z).cast_unsigned().wrapping_mul(0x1656_67B1_9E37_79F9);
        h ^= h >> 30;
        h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
        h ^= h >> 27;
        h = h.wrapping_mul(0x94D0_49BB_1331_11EB);
        h ^= h >> 31;
        let mut point = h % self.total;
        for (i, (_, weight)) in self.entries.iter().enumerate() {
            if point < u64::from(*weight) {
                return i;
            }
            point -= u64::from(*weight);
        }
        self.entries.len() - 1
    }
}

use crate::mask::Around;
pub use crate::mask::Mask;

/// A block of a chunk saved at `saved_by`, in the form of game version
/// `version`: with every property, and by that version's name. A world played
/// since an upgrade keeps chunks of older versions where nobody went again.
pub(crate) fn seen_as(block: &BlockState, saved_by: i32, version: i32) -> Cow<'_, BlockState> {
    if saved_by != version
        && let Some(state) =
            crate::clipboard::state_between(&cubit_registry::complete(block, saved_by), saved_by, version)
    {
        return Cow::Owned(state);
    }
    cubit_registry::complete(block, saved_by)
}

/// A block of game version `version` as a chunk saved at `saved_by` stores
/// it; one that version did not have stays as it is, which the game's
/// upgrade of the chunk leaves alone.
fn stored_as(block: &BlockState, version: i32, saved_by: i32) -> Cow<'_, BlockState> {
    if saved_by != version
        && let Some(state) = crate::clipboard::state_between(block, version, saved_by)
    {
        return Cow::Owned(state);
    }
    Cow::Borrowed(block)
}

/// The data of a chunk's block entity in the form of `version`, with its
/// place. Before 1.13.2 a trapped chest's was a chest's, which later
/// versions put to no trapped chest: it is named for its block. A block
/// that has no block entity at `version` (a bed since 26.2) has no data, as
/// the game's upgrade leaves it none.
pub(crate) fn seen_data(
    b: &cubit_chunk::BlockEntity<'_>,
    chunk: &Chunk,
    version: i32,
) -> Option<([i32; 3], Compound)> {
    const TRAPPED: i32 = 1624;
    let at @ [x, y, z] = b.position()?;
    let mut data = data_as(b.nbt(), chunk.data_version(), version);
    if chunk.data_version() != version {
        let local = |v: i32| usize::try_from(v.rem_euclid(16)).unwrap_or(0);
        let block = chunk.block(local(x), y, local(z));
        if chunk.data_version() < TRAPPED
            && data.get_str("id") == Some("minecraft:chest")
            && block.is_some_and(|s| s.name == "minecraft:trapped_chest")
        {
            data.insert("id", Tag::String("minecraft:trapped_chest".into()));
        }
        let seen = block.map(|s| seen_as(s, chunk.data_version(), version));
        if seen.is_some_and(|s| {
            cubit_registry::placed_block_entity(version, &s.name) == cubit_registry::PlacedBlockEntity::None
        }) {
            return None;
        }
    }
    Some((at, data))
}

/// A block entity's data from the form of version `from` into that of `to`.
fn data_as(data: &Compound, from: i32, to: i32) -> Compound {
    let mut data = data.clone();
    cubit_datafix::block_entity(&mut data, from, to, &mut cubit_datafix::Report::default());
    data
}

/// An entity from the form of version `from` into that of `to`.
fn entity_as(entity: &Compound, from: i32, to: i32) -> Compound {
    let mut entity = entity.clone();
    cubit_datafix::entity(&mut entity, from, to, &mut cubit_datafix::Report::default());
    entity
}

/// The block at a position of a chunk as version `version` has it, with every property: air in a
/// section the chunk does not keep within its heights; `None` outside them
/// or outside the chunk.
fn block_of(chunk: &Chunk, [x, y, z]: [i32; 3], version: i32) -> Option<BlockState> {
    if (x.div_euclid(16), z.div_euclid(16)) != chunk.position() {
        return None;
    }
    let (bottom, top) = chunk_heights(chunk)?;
    if !(bottom..=top).contains(&y) {
        return None;
    }
    let air = BlockState::new("minecraft:air");
    let block = chunk.block(local(x), y, local(z)).unwrap_or(&air);
    Some(seen_as(block, chunk.data_version(), version).into_owned())
}

/// Sets the biome of a block's cell by name, or of the cells of its column at
/// these heights; whether that changed anything. A chunk from before 1.18
/// stores its version's number for it.
fn set_biome(chunk: &mut Chunk, [x, z]: [usize; 2], y: i32, layers: Option<&[i32]>, name: &str) -> bool {
    let biome = if chunk.biome_storage().is_some_and(cubit_chunk::BiomeStorage::named) {
        cubit_chunk::StoredBiome::Name(name)
    } else {
        match cubit_registry::biomes(chunk.data_version()).id_of(name) {
            Some(id) => cubit_chunk::StoredBiome::Id(id),
            None => return false,
        }
    };
    match layers {
        // Every one of them, whichever changes.
        Some(layers) => layers.iter().filter(|layer| chunk.set_biome(x, **layer, z, biome)).count() > 0,
        None => chunk.set_biome(x, y, z, biome),
    }
}

/// The biome at a position of a chunk, by name.
pub(crate) fn biome_of(chunk: &Chunk, [x, y, z]: [i32; 3]) -> Option<String> {
    if (x.div_euclid(16), z.div_euclid(16)) != chunk.position() {
        return None;
    }
    match chunk.stored_biome(local(x), y, local(z))? {
        cubit_chunk::StoredBiome::Name(n) => Some(n.to_owned()),
        cubit_chunk::StoredBiome::Id(id) => {
            cubit_registry::biomes(chunk.data_version()).name_of(id).map(str::to_owned)
        }
    }
}

/// What a mask sees around a block of a chunk: the chunk, and when the
/// pass only reads, the chunks around it as the stage has them.
struct Near<'a> {
    chunk: &'a Chunk,
    /// The game version whose names and states the mask is written in: the world's.
    version: i32,
    /// Reads other chunks; `None` in a pass that stages, where another
    /// chunk may already hold the operation's own blocks.
    others: Option<(&'a Stage, Dimension, &'a RegionCache)>,
    read: std::cell::RefCell<HashMap<(i32, i32), Option<Chunk>>>,
}

impl<'a> Near<'a> {
    fn chunk(chunk: &'a Chunk, version: i32) -> Self {
        Self { chunk, version, others: None, read: std::cell::RefCell::default() }
    }

    fn reading(stage: &'a Stage, dimension: Dimension, regions: &'a RegionCache, chunk: &'a Chunk) -> Self {
        Self {
            chunk,
            version: stage.world_version,
            others: Some((stage, dimension, regions)),
            read: std::cell::RefCell::default(),
        }
    }

    fn with<T>(&self, at: [i32; 3], f: impl Fn(&Chunk) -> Option<T>) -> Option<T> {
        let key = (at[0].div_euclid(16), at[2].div_euclid(16));
        if key == self.chunk.position() {
            return f(self.chunk);
        }
        let (stage, dimension, regions) = self.others?;
        let mut read = self.read.borrow_mut();
        let chunk = read
            .entry(key)
            .or_insert_with(|| stage.current_chunk(dimension, key.0, key.1, regions).ok().flatten());
        chunk.as_ref().and_then(f)
    }
}

impl Around for Near<'_> {
    fn block(&self, at: [i32; 3]) -> Option<BlockState> {
        self.with(at, |c| block_of(c, at, self.version))
    }
    fn biome(&self, at: [i32; 3]) -> Option<String> {
        self.with(at, |c| biome_of(c, at))
    }
}

/// Which positions of one chunk's part of an operation's box a mask
/// matches: y, then z, then x.
struct MaskBits {
    min: [i32; 3],
    size: [i32; 3],
    bits: Vec<u64>,
}

impl MaskBits {
    fn index(&self, at: [i32; 3]) -> Option<usize> {
        let d = [at[0] - self.min[0], at[1] - self.min[1], at[2] - self.min[2]];
        (0..3).all(|i| (0..self.size[i]).contains(&d[i])).then(|| {
            usize::try_from((d[1] * self.size[2] + d[2]) * self.size[0] + d[0]).unwrap_or(usize::MAX)
        })
    }

    fn get(&self, at: [i32; 3]) -> bool {
        self.index(at).is_some_and(|i| self.bits.get(i / 64).is_some_and(|w| w >> (i % 64) & 1 == 1))
    }
}

/// A mask ready for a pass that stages. One that looks into other chunks
/// (`~`, `#surface`) is matched over the box first, before anything is
/// staged, so each chunk sees its neighbours as they were.
struct ReadyMask<'a> {
    mask: &'a Mask,
    /// The world's game version, whose blocks the mask names.
    version: i32,
    planned: Option<HashMap<(i32, i32), MaskBits>>,
}

impl ReadyMask<'_> {
    /// Whether the mask matches `block`, with every property, at `at` of `chunk`.
    fn matches(&self, chunk: &Chunk, at: [i32; 3], block: &BlockState) -> bool {
        if let Some(planned) = &self.planned {
            return planned.get(&chunk.position()).is_some_and(|b| b.get(at));
        }
        if self.mask.by_state() {
            return self.mask.matches(block);
        }
        self.mask.matches_at(&Near::chunk(chunk, self.version), at, block)
    }
}

/// A region copied from a backup, for [`Operation::restore`].
#[derive(Clone, Debug)]
pub struct BackupCopy {
    /// The region as the backup holds it, in this world's version's form.
    pub clipboard: Arc<Clipboard>,
    /// What bringing it into this world's version changed or could not keep.
    pub translation: crate::clipboard::Translation,
    /// The chunks of the region the backup does not have: the game had not
    /// generated them then.
    pub absent: Vec<ChunkPos>,
    /// The backup's game version, as its data version.
    pub data_version: i32,
    /// The region's chunks, to take their biomes from: a backup's always,
    /// another world's where asked for.
    pub biomes: Option<Arc<SourceBiomes>>,
}

/// The chunks a restore takes its biomes from, as the other world holds
/// them; compared by identity, as one copy is one source.
#[derive(Default)]
pub struct SourceBiomes(pub HashMap<ChunkPos, Chunk>);

impl std::fmt::Debug for SourceBiomes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SourceBiomes({} chunks)", self.0.len())
    }
}

impl PartialEq for SourceBiomes {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}

/// The most positions a search lists: the nearest to where it looks from.
pub const FIND_MAX: usize = 10_000;

/// What a search for blocks found: the nearest positions (up to
/// [`FIND_MAX`]) with the state there, nearest first; how many there are in
/// all; and how many chunks were looked through.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    pub positions: Vec<([i32; 3], BlockState)>,
    pub total: u64,
    pub chunks: u64,
}

/// Follows a long operation from another thread and can stop it.
///
/// An operation counts the chunks of its selection as it finishes them, and
/// checks for a cancel before each chunk: a cancelled operation ends with
/// [`Error::Cancelled`] and changes nothing. Undo and redo count their
/// chunks too but always finish, as a half-undone operation is no state to
/// leave the stage in.
#[derive(Debug, Default)]
pub struct Progress {
    done: AtomicU64,
    total: AtomicU64,
    cancelled: AtomicBool,
    /// Which part of a job of several parts runs, such as saving; 0 for an operation.
    phase: AtomicU8,
}

impl Progress {
    pub fn new() -> Self {
        Self::default()
    }

    /// Chunks finished so far.
    pub fn done(&self) -> u64 {
        self.done.load(Ordering::Relaxed)
    }

    /// Chunks to work through; 0 until the operation knows.
    pub fn total(&self) -> u64 {
        self.total.load(Ordering::Relaxed)
    }

    /// Asks the operation to stop before its next chunk.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }

    /// The part of a longer job that runs, as its caller numbers them; 0 for an operation.
    pub fn phase(&self) -> u8 {
        self.phase.load(Ordering::Relaxed)
    }

    /// Says how far `phase` of a longer job has come, such as the files a
    /// save backed up: `done` of `total`.
    pub fn report(&self, phase: u8, done: u64, total: u64) {
        self.phase.store(phase, Ordering::Relaxed);
        self.total.store(total, Ordering::Relaxed);
        self.done.store(done, Ordering::Relaxed);
    }

    pub(crate) fn begin(&self, total: usize) {
        self.done.store(0, Ordering::Relaxed);
        self.total.store(total as u64, Ordering::Relaxed);
    }

    fn step(&self) {
        self.done.fetch_add(1, Ordering::Relaxed);
    }
}

/// Nothing follows the operation.
static UNWATCHED: Progress = Progress {
    done: AtomicU64::new(0),
    total: AtomicU64::new(0),
    cancelled: AtomicBool::new(false),
    phase: AtomicU8::new(0),
};

/// The first data version that keeps entities in their own files
/// (`entities/` beside `region/`): 20w45a, before 1.17.
pub const ENTITY_FILES: i32 = 2681;

/// Where a staged chunk belongs: a dimension's block chunks, or its entity
/// chunks (kept in their own region files since 1.17).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Area {
    pub dimension: Dimension,
    pub part: Part,
}

impl Area {
    pub const ALL: [Self; 9] = [
        Self::blocks(Dimension::Overworld),
        Self::blocks(Dimension::Nether),
        Self::blocks(Dimension::End),
        Self::entities(Dimension::Overworld),
        Self::entities(Dimension::Nether),
        Self::entities(Dimension::End),
        Self::poi(Dimension::Overworld),
        Self::poi(Dimension::Nether),
        Self::poi(Dimension::End),
    ];

    pub const fn blocks(dimension: Dimension) -> Self {
        Self { dimension, part: Part::Blocks }
    }

    pub const fn entities(dimension: Dimension) -> Self {
        Self { dimension, part: Part::Entities }
    }

    pub const fn poi(dimension: Dimension) -> Self {
        Self { dimension, part: Part::Poi }
    }

    /// `overworld`, `overworld.entities` or `overworld.poi`: the stage's folder name.
    pub fn name(self) -> String {
        match self.part {
            Part::Blocks => self.dimension.name().to_owned(),
            part => format!("{}.{}", self.dimension.name(), part.name()),
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        let (dimension, part) = match name.split_once('.') {
            Some((dimension, part)) => (dimension, Part::from_name(part)?),
            None => (name, Part::Blocks),
        };
        Dimension::from_name(dimension).map(|dimension| Self { dimension, part })
    }
}

/// A staged chunk: its area and position.
pub type ChunkKey = (Area, i32, i32);

/// What an operation does to the blocks of a selection.
#[derive(Clone, Debug, PartialEq)]
pub struct Operation {
    /// Shown in the history, such as "Replace stone".
    pub name: String,
    pub dimension: Dimension,
    /// The bounds of the blocks it may change: the box filled, or the box pasted into.
    pub selection: Selection,
    /// Which blocks of the bounds it changes: all of them for a box.
    pub region: Region,
    pub edit: Edit,
    /// Where it may change blocks at all, whatever it does: WorldEdit's
    /// global mask (`//gmask`). Biomes, entities and whole chunks are not
    /// held to it.
    pub global_mask: Option<Mask>,
}

/// How an operation changes its selection.
#[derive(Clone, Debug, PartialEq)]
pub enum Edit {
    /// Water and lava drained or settled ([`Fluids`]).
    Fluids(Fluids),
    /// Every block set to the pattern, only where the mask matches when
    /// there is one.
    Fill { pattern: Pattern, mask: Option<Mask> },
    /// Copied blocks, turned and mirrored, with their block entities and entities.
    Paste(Paste),
    /// Every block set to air and every entity in the box removed: what a
    /// cut leaves once the box is copied.
    Cut,
    /// The ground smoothed: each column's height (its highest block, or
    /// highest matching the mask) evened out with its neighbours'
    /// `iterations` times, the column stretched or shrunk to it.
    Smooth { iterations: u32, mask: Option<Mask> },
    /// `layers` blocks of the pattern on top of each column's surface: its
    /// highest block in the region that is not air, where that block
    /// matches the mask when there is one. The layers may rise above the
    /// region, as WorldEdit's `//overlay` does.
    Overlay { pattern: Pattern, layers: u32, mask: Option<Mask> },
    /// The region's blocks, block entities and entities moved: the copy
    /// pasted at its new place, and what it leaves behind set to `leave`,
    /// in one operation.
    Move { paste: Paste, from: Region, leave: Pattern },
    /// The biome of every biome cell the region reaches set to `biome`, only
    /// where the cell's biome is in `only` when given (WorldEdit's
    /// `//setbiome` and `//replacebiome`). A cell is 4 x 4 x 4 blocks since
    /// 1.15, a whole column before; in the overworld of 1.15 to 1.17, which
    /// the game reads by column, the cells of a 4 x 4 column at every height.
    Biome { biome: String, only: Option<Vec<String>> },
    /// What is solid in the region keeps a shell `thickness` blocks thick
    /// towards the outside, and everything it encloses becomes the pattern
    /// (WorldEdit's `//hollow`); see [`crate::hollow`].
    Hollow { thickness: u32, pattern: Pattern },
    /// Each block of the region replaced by the one a formula takes it
    /// from, its data with it, all read as they were before (WorldEdit's
    /// `//deform`); see [`crate::formula`]. Above and below the world is
    /// air; a block taken from a chunk not generated stays.
    Deform(crate::formula::Deformation),
    /// Copies of `from` turned about an upright axis, the region the box
    /// they lie in (WorldEdit's `//revolve`): their air leaves what is
    /// there, entities are not copied. Blocks are turned by the nearest
    /// quarter.
    Revolve { turn: crate::formula::Revolution, from: Region },
    /// The grass, dirt and stone of each column made as the ground is
    /// (WorldEdit's `//naturalize`): below the column's highest of them in
    /// the region, grass, then three of dirt, then stone. Other blocks stay,
    /// and still count towards the depth.
    Naturalize,
    /// A terrain brush over the region: erode, dilate, morph, raise, lower,
    /// gravity, snow, splatter or a heightmap; see [`crate::terrain`].
    Terrain(crate::terrain::Terrain),
    /// Every chunk the region reaches deleted, top to bottom, with its
    /// entities and points of interest, for the game to make anew from the
    /// world's seed when a player comes near.
    DeleteChunks,
    /// Every chunk of the dimension the region does not reach deleted, as
    /// [`Edit::DeleteChunks`] deletes one; with `min_inhabited`, chunks
    /// players spent at least that many ticks in are kept too (the game's
    /// `InhabitedTime`, which Bedrock worlds do not keep).
    Prune { min_inhabited: Option<i64> },
    /// The region put back as a backup holds it ([`Stage::copy_from_backup`]):
    /// the copy pasted where it was taken, air included, after the
    /// region's entities are removed. Where the backup has nothing (a chunk
    /// not generated then) the world stays as it is. An entity the world
    /// still holds in the region keeps its UUID; one that has left gets a
    /// new one, as the world may hold it elsewhere. The chunks in `absent`
    /// the backup does not have (the game had not generated them): they
    /// stay as they are, entities included.
    Restore { paste: Paste, absent: BTreeSet<ChunkPos>, biomes: Option<Arc<SourceBiomes>> },
    /// One block entity's or entity's data replaced by `data`
    /// ([`crate::objects`]); an entity is looked for in the chunk of `from`,
    /// where it was, and moves to the chunk its new `Pos` is in.
    SetObject { key: crate::objects::ObjectKey, from: [i32; 3], data: Compound },
    /// Changes the stored data of the one chunk the region lies in; see [`crate::chunk_data`].
    Chunk(Vec<ChunkEdit>),
    /// The region's entities the filter takes removed, riders with them
    /// (WorldEdit's `/remove` and `/butcher`).
    RemoveEntities(crate::objects::RemoveFilter),
    /// Everything a script set ([`crate::script`]), worked out beforehand.
    Script(Arc<crate::script::Made>),
}

/// The largest radius of a [`Hole`].
pub const HOLE_MAX: u32 = 64;

/// How far [`Stage::hole`] goes from the top of a hole.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hole {
    /// How far from the start, 0 to [`HOLE_MAX`].
    pub radius: u32,
    /// How many levels down, the start's own the first.
    pub depth: u32,
    /// Every way under the start's level, not only straight down.
    pub around: bool,
}

/// Names for a block the one it is taken from and how that is turned, with
/// the world around it and a test for whether a block is there and not air.
type TakenFrom<'a> =
    dyn Fn([i32; 3], &dyn Around, &dyn Fn([i32; 3]) -> bool) -> Option<([i32; 3], Transform)> + Sync + 'a;

/// The most blocks a deformation or a revolution spans.
pub const TAKEN_MAX: u64 = 16 << 20;

/// What a fluid edit does to the region's water and lava (WorldEdit's
/// `//drain`, `/fixwater`, `/fixlava`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FluidAction {
    /// Water and lava become air, and with them what holds water alone: a
    /// bubble column, kelp, seagrass. With `waterlogged`, blocks holding
    /// water keep standing, dry.
    Drain { waterlogged: bool },
    /// Flowing water and lava become still: each a source (`level=0`).
    Settle,
}

/// A fluid edit: what it does, and to which fluids.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fluids {
    pub action: FluidAction,
    pub water: bool,
    pub lava: bool,
}

impl Fluids {
    /// What the edit makes of `block` (complete, with every property), or
    /// `None` where it leaves it.
    pub fn apply(&self, block: &BlockState) -> Option<BlockState> {
        let name = block.name.as_str();
        let water = self.water
            && matches!(
                name,
                "minecraft:water"
                    | "minecraft:bubble_column"
                    | "minecraft:kelp"
                    | "minecraft:kelp_plant"
                    | "minecraft:seagrass"
                    | "minecraft:tall_seagrass"
            );
        let lava = self.lava && name == "minecraft:lava";
        match self.action {
            FluidAction::Drain { waterlogged } => {
                if water || lava {
                    return Some(BlockState::new("minecraft:air"));
                }
                if waterlogged && self.water && block.property("waterlogged") == Some("true") {
                    let mut dry = block.clone();
                    for (k, v) in &mut dry.properties {
                        if k == "waterlogged" {
                            *v = "false".to_owned();
                        }
                    }
                    return Some(dry);
                }
                None
            }
            FluidAction::Settle => {
                let flowing = |fluid: bool, id: &str| {
                    fluid && name == id && block.property("level").is_some_and(|l| l != "0")
                };
                if flowing(self.water, "minecraft:water") || flowing(self.lava, "minecraft:lava") {
                    let mut still = block.clone();
                    for (k, v) in &mut still.properties {
                        if k == "level" {
                            *v = "0".to_owned();
                        }
                    }
                    return Some(still);
                }
                None
            }
        }
    }
}

/// The blocks naturalizing remakes.
const NATURAL: [&str; 3] = ["minecraft:grass_block", "minecraft:dirt", "minecraft:stone"];

/// A biome name as the game writes it: `plains` is `minecraft:plains`.
pub fn biome_name(text: &str) -> String {
    let t = text.trim().to_lowercase();
    if t.contains(':') { t } else { format!("minecraft:{t}") }
}

/// The most layers an overlay lays.
pub const OVERLAY_MAX: u32 = 64;

/// Copied blocks placed with their lowest corner at the selection's.
#[derive(Clone, Debug, PartialEq)]
pub struct Paste {
    pub clipboard: Arc<Clipboard>,
    pub transform: Transform,
    /// Whether the copy's air replaces what is there; without, it leaves it.
    pub include_air: bool,
    /// Whether the copy's biomes are set too, where it holds them: at every
    /// position of the copy, its air as well.
    pub biomes: bool,
    /// The lowest corner of each copy placed: one for a paste, several for a
    /// stack. Where copies overlap, the later one wins.
    pub at: Vec<[i32; 3]>,
}

impl Operation {
    /// The operation held to a global mask: it changes blocks only where
    /// the mask matches as well.
    #[must_use]
    pub fn with_global_mask(mut self, mask: Option<Mask>) -> Self {
        self.global_mask = mask;
        self
    }

    /// A paste, stack or move that sets the copy's biomes too, where `on`
    /// (WorldEdit's `-b`); other operations are as they were.
    #[must_use]
    pub fn with_biomes(mut self, on: bool) -> Self {
        if let Edit::Paste(paste) | Edit::Move { paste, .. } = &mut self.edit {
            paste.biomes = on;
        }
        self
    }

    pub fn fill(
        name: impl Into<String>,
        dimension: Dimension,
        selection: Selection,
        pattern: Pattern,
        mask: Option<Mask>,
    ) -> Self {
        Self {
            global_mask: None,
            name: name.into(),
            dimension,
            selection,
            region: Region::Box(selection),
            edit: Edit::Fill { pattern, mask },
        }
    }

    /// Fills the blocks of a region; `None` for a region without blocks.
    pub fn fill_region(
        name: impl Into<String>,
        dimension: Dimension,
        region: Region,
        pattern: Pattern,
        mask: Option<Mask>,
    ) -> Option<Self> {
        let selection = region.bounds()?;
        Some(Self {
            name: name.into(),
            dimension,
            selection,
            region,
            edit: Edit::Fill { pattern, mask },
            global_mask: None,
        })
    }

    /// Hollows what is solid in a region, keeping a shell `thickness` blocks
    /// thick; `None` for a region without blocks.
    pub fn hollow(
        name: impl Into<String>,
        dimension: Dimension,
        region: Region,
        thickness: u32,
        pattern: Pattern,
    ) -> Option<Self> {
        let selection = region.bounds()?;
        let thickness = thickness.clamp(1, crate::hollow::THICKNESS_MAX);
        Some(Self {
            global_mask: None,
            name: name.into(),
            dimension,
            selection,
            region,
            edit: Edit::Hollow { thickness, pattern },
        })
    }

    /// Deletes every chunk a region reaches; `None` for a region without blocks.
    pub fn delete_chunks(name: impl Into<String>, dimension: Dimension, region: Region) -> Option<Self> {
        let selection = region.bounds()?;
        Some(Self {
            name: name.into(),
            dimension,
            selection,
            region,
            edit: Edit::DeleteChunks,
            global_mask: None,
        })
    }

    /// Deletes every chunk of the dimension the region does not reach, and
    /// that players spent fewer than `min_inhabited` ticks in where given;
    /// `None` for a region without blocks (pruning keeps at least it).
    pub fn prune(
        name: impl Into<String>,
        dimension: Dimension,
        keep: Region,
        min_inhabited: Option<i64>,
    ) -> Option<Self> {
        let selection = keep.bounds()?;
        Some(Self {
            global_mask: None,
            name: name.into(),
            dimension,
            selection,
            region: keep,
            edit: Edit::Prune { min_inhabited },
        })
    }

    /// Puts a region back as a backup holds it: `copy` must be
    /// [`Stage::copy_from_backup`]'s copy of exactly that region. `None` for a
    /// region without blocks.
    pub fn restore(
        name: impl Into<String>,
        dimension: Dimension,
        region: Region,
        copy: &BackupCopy,
    ) -> Option<Self> {
        let selection = region.bounds()?;
        let paste = Paste {
            clipboard: copy.clipboard.clone(),
            transform: Transform::IDENTITY,
            include_air: true,
            biomes: false,
            at: vec![selection.min],
        };
        let absent = copy.absent.iter().copied().collect();
        Some(Self {
            name: name.into(),
            dimension,
            selection,
            region,
            edit: Edit::Restore { paste, absent, biomes: copy.biomes.clone() },
            global_mask: None,
        })
    }

    /// Replaces one object's data: a block entity's at its block, or an
    /// entity's, found where it was (`from`, a block of its chunk).
    pub fn set_object(
        name: impl Into<String>,
        dimension: Dimension,
        key: crate::objects::ObjectKey,
        from: [i32; 3],
        data: Compound,
    ) -> Self {
        let selection = Selection::between(from, from);
        Self {
            global_mask: None,
            name: name.into(),
            dimension,
            selection,
            region: Region::Box(selection),
            edit: Edit::SetObject { key, from, data },
        }
    }

    /// Changes what is stored of one chunk, its blocks, entities and points of interest.
    pub fn chunk_data(
        name: impl Into<String>,
        dimension: Dimension,
        (cx, cz): (i32, i32),
        edits: Vec<ChunkEdit>,
    ) -> Self {
        let selection = Selection::between([cx * 16, 0, cz * 16], [cx * 16 + 15, 0, cz * 16 + 15]);
        Self {
            name: name.into(),
            dimension,
            selection,
            region: Region::Box(selection),
            edit: Edit::Chunk(edits),
            global_mask: None,
        }
    }

    /// Removes the region's entities that `filter` takes; `None` for a
    /// region without blocks.
    pub fn remove_entities(
        name: impl Into<String>,
        dimension: Dimension,
        region: Region,
        filter: crate::objects::RemoveFilter,
    ) -> Option<Self> {
        let selection = region.bounds()?;
        Some(Self {
            name: name.into(),
            dimension,
            selection,
            region,
            edit: Edit::RemoveEntities(filter),
            global_mask: None,
        })
    }

    /// Drains or settles the region's water and lava; `None` for a region
    /// without blocks.
    pub fn fluids(
        name: impl Into<String>,
        dimension: Dimension,
        region: Region,
        fluids: Fluids,
    ) -> Option<Self> {
        let selection = region.bounds()?;
        Some(Self {
            name: name.into(),
            dimension,
            selection,
            region,
            edit: Edit::Fluids(fluids),
            global_mask: None,
        })
    }

    /// Takes each block of a region from where a formula says; `None` for a
    /// region without blocks.
    pub fn deform(
        name: impl Into<String>,
        dimension: Dimension,
        region: Region,
        expr: crate::expr::Expr,
        origin: crate::formula::Origin,
    ) -> Option<Self> {
        let selection = region.bounds()?;
        let frame = crate::formula::Frame::over(&selection, origin);
        Some(Self {
            name: name.into(),
            dimension,
            selection,
            region,
            edit: Edit::Deform(crate::formula::Deformation { expr, frame, copy: None }),
            global_mask: None,
        })
    }

    /// A deformation that takes its blocks from a copy instead of the world
    /// (WorldEdit's `-l`), the copy's own coordinates laid over it as
    /// `origin` says; other operations are as they were.
    #[must_use]
    pub fn taking_from(mut self, copy: Arc<Clipboard>, origin: crate::formula::Origin) -> Self {
        if let Edit::Deform(d) = &mut self.edit {
            d.copy = Some(crate::formula::Copied::new(copy, origin));
        }
        self
    }

    /// Repeats a region around an upright axis; `None` for a region without
    /// blocks or fewer than 2 copies.
    pub fn revolve(
        name: impl Into<String>,
        dimension: Dimension,
        from: Region,
        turn: crate::formula::Revolution,
    ) -> Option<Self> {
        if !(2..=crate::formula::REVOLVE_MAX).contains(&turn.count) {
            return None;
        }
        let selection = turn.bounds(&from.bounds()?);
        Some(Self {
            name: name.into(),
            dimension,
            selection,
            region: Region::Box(selection),
            edit: Edit::Revolve { turn, from },
            global_mask: None,
        })
    }

    /// Remakes the grass, dirt and stone of each column of a region as the
    /// ground is; `None` for a region without blocks.
    pub fn naturalize(name: impl Into<String>, dimension: Dimension, region: Region) -> Option<Self> {
        let selection = region.bounds()?;
        Some(Self {
            name: name.into(),
            dimension,
            selection,
            region,
            edit: Edit::Naturalize,
            global_mask: None,
        })
    }

    /// Lays `layers` of the pattern on top of the surface of each column of a
    /// region; `None` for a region without blocks.
    pub fn overlay(
        name: impl Into<String>,
        dimension: Dimension,
        region: Region,
        pattern: Pattern,
        layers: u32,
        mask: Option<Mask>,
    ) -> Option<Self> {
        let b = region.bounds()?;
        let layers = layers.clamp(1, OVERLAY_MAX);
        // The layers on the highest blocks lie above the region.
        let top = b.max[1].saturating_add(i32::try_from(layers).unwrap_or(0));
        let selection = Selection { min: b.min, max: [b.max[0], top, b.max[2]] };
        Some(Self {
            global_mask: None,
            name: name.into(),
            dimension,
            selection,
            region,
            edit: Edit::Overlay { pattern, layers, mask },
        })
    }

    /// Moves a region `by` blocks: `clipboard` must be the copy of exactly
    /// that region ([`Stage::copy_region`]). Where the moved blocks do not
    /// land, the region is set to `leave`; without `include_air` the copy's
    /// air leaves the blocks at its new place as they are. `None` for a
    /// region without blocks.
    pub fn move_region(
        name: impl Into<String>,
        dimension: Dimension,
        from: Region,
        clipboard: Arc<Clipboard>,
        by: [i32; 3],
        include_air: bool,
        leave: Pattern,
    ) -> Option<Self> {
        let b = from.bounds()?;
        let size = clipboard.size().map(|s| i32::try_from(s).unwrap_or(i32::MAX).max(1));
        let at = [b.min[0] + by[0], b.min[1] + by[1], b.min[2] + by[2]];
        let far = [at[0] + size[0] - 1, at[1] + size[1] - 1, at[2] + size[2] - 1];
        let selection = Selection::between(
            [b.min[0].min(at[0]), b.min[1].min(at[1]), b.min[2].min(at[2])],
            [b.max[0].max(far[0]), b.max[1].max(far[1]), b.max[2].max(far[2])],
        );
        let paste =
            Paste { clipboard, transform: Transform::IDENTITY, include_air, biomes: false, at: vec![at] };
        Some(Self {
            global_mask: None,
            name: name.into(),
            dimension,
            selection,
            region: Region::Box(selection),
            edit: Edit::Move { paste, from, leave },
        })
    }

    /// Sets the biome of the cells a region reaches, only where they are one
    /// of `only` when given; `None` for a region without blocks.
    pub fn set_biome(
        name: impl Into<String>,
        dimension: Dimension,
        region: Region,
        biome: &str,
        only: Option<Vec<String>>,
    ) -> Option<Self> {
        let selection = region.bounds()?;
        let only = only.map(|list| list.iter().map(|b| biome_name(b)).collect());
        Some(Self {
            global_mask: None,
            name: name.into(),
            dimension,
            selection,
            region,
            edit: Edit::Biome { biome: biome_name(biome), only },
        })
    }

    /// Clears the blocks of a region and the entities in it; `None` for a region without blocks.
    pub fn cut_region(name: impl Into<String>, dimension: Dimension, region: Region) -> Option<Self> {
        let selection = region.bounds()?;
        Some(Self { name: name.into(), dimension, selection, region, edit: Edit::Cut, global_mask: None })
    }

    /// Clears a box: air for its blocks, and its entities removed.
    pub fn cut(name: impl Into<String>, dimension: Dimension, selection: Selection) -> Self {
        Self {
            name: name.into(),
            dimension,
            selection,
            region: Region::Box(selection),
            edit: Edit::Cut,
            global_mask: None,
        }
    }

    /// Pastes the clipboard, transformed, with its lowest corner at `at`.
    pub fn paste(
        name: impl Into<String>,
        dimension: Dimension,
        at: [i32; 3],
        clipboard: Arc<Clipboard>,
        transform: Transform,
        include_air: bool,
    ) -> Self {
        let size = clipboard.pasted_size(transform).map(|s| i32::try_from(s).unwrap_or(i32::MAX).max(1));
        let far = [at[0] + size[0] - 1, at[1] + size[1] - 1, at[2] + size[2] - 1];
        Self {
            global_mask: None,
            name: name.into(),
            dimension,
            selection: Selection::between(at, far),
            region: Region::Box(Selection::between(at, far)),
            edit: Edit::Paste(Paste { clipboard, transform, include_air, biomes: false, at: vec![at] }),
        }
    }

    /// Pastes the clipboard `count` times, each copy `step` from the one
    /// before, the first at `first`: a stack.
    #[allow(clippy::too_many_arguments)]
    pub fn stack(
        name: impl Into<String>,
        dimension: Dimension,
        first: [i32; 3],
        step: [i32; 3],
        count: u32,
        clipboard: Arc<Clipboard>,
        transform: Transform,
        include_air: bool,
    ) -> Self {
        let size = clipboard.pasted_size(transform).map(|s| i32::try_from(s).unwrap_or(i32::MAX).max(1));
        let at: Vec<[i32; 3]> = (0..count.max(1))
            .map(|i| {
                let i = i32::try_from(i).unwrap_or(i32::MAX);
                [first[0] + step[0] * i, first[1] + step[1] * i, first[2] + step[2] * i]
            })
            .collect();
        let lo = |k: usize| at.iter().map(|a| a[k]).min().unwrap_or(first[k]);
        let hi = |k: usize| at.iter().map(|a| a[k] + size[k] - 1).max().unwrap_or(first[k]);
        let selection = Selection::between([lo(0), lo(1), lo(2)], [hi(0), hi(1), hi(2)]);
        Self {
            global_mask: None,
            name: name.into(),
            dimension,
            selection,
            region: Region::Box(selection),
            edit: Edit::Paste(Paste { clipboard, transform, include_air, biomes: false, at }),
        }
    }

    /// A terrain brush over a region; `None` for a region without blocks.
    /// The region's bounds are the box read, with one block more around
    /// them for the neighbours the brushes look at.
    pub fn terrain(
        name: impl Into<String>,
        dimension: Dimension,
        region: Region,
        terrain: crate::terrain::Terrain,
    ) -> Option<Self> {
        let selection = region.bounds()?;
        Some(Self {
            name: name.into(),
            dimension,
            selection,
            region,
            edit: Edit::Terrain(terrain),
            global_mask: None,
        })
    }

    /// Trees over a region, which may reach beyond it: the operation covers
    /// the region and as far around it as a tree grows.
    pub fn forest(
        name: impl Into<String>,
        dimension: Dimension,
        region: Region,
        kinds: Vec<crate::tree::Kind>,
        density: f64,
        seed: u64,
        single: bool,
    ) -> Option<Self> {
        let Selection { min, max } = region.bounds()?;
        let [side, above, below] = crate::tree::REACH;
        let around = Region::Box(Selection {
            min: [min[0] - side, min[1] - below, min[2] - side],
            max: [max[0] + side, max[1] + above, max[2] + side],
        });
        let forest = crate::tree::Forest { kinds, density, seed, ground: region, single };
        Self::terrain(name, dimension, around, crate::terrain::Terrain::Forest(forest))
    }

    /// The game's features over a region, which may reach beyond it.
    pub fn features(
        name: impl Into<String>,
        dimension: Dimension,
        region: Region,
        kinds: Vec<&'static crate::feature::KindInfo>,
        density: f64,
        seed: u64,
        single: bool,
    ) -> Option<Self> {
        let Selection { min, max } = region.bounds()?;
        let [side, above, below] = crate::feature::REACH;
        let around = Region::Box(Selection {
            min: [min[0] - side, min[1] - below, min[2] - side],
            max: [max[0] + side, max[1] + above, max[2] + side],
        });
        let features = crate::feature::Features { kinds, density, seed, ground: region, single };
        Self::terrain(name, dimension, around, crate::terrain::Terrain::Features(features))
    }

    /// Smooths the ground of a region; `None` for a region without blocks.
    pub fn smooth(
        name: impl Into<String>,
        dimension: Dimension,
        region: Region,
        iterations: u32,
        mask: Option<Mask>,
    ) -> Option<Self> {
        let selection = region.bounds()?;
        Some(Self {
            global_mask: None,
            name: name.into(),
            dimension,
            selection,
            region,
            edit: Edit::Smooth { iterations, mask },
        })
    }
}

/// What an operation changed, or would change.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub name: String,
    /// Blocks whose state changes.
    pub blocks: u64,
    /// Chunks written: those whose blocks change and neighbours asked to fit.
    pub chunks: u64,
    /// Chunks in the selection the game has not generated; they are left alone.
    pub ungenerated: u64,
    /// Chunks in the selection whose part below y 0 the game has still to
    /// make ([`Chunk::awaits_depths`]); the selection reaches there, and
    /// nothing is set there, as the game would put its land over it.
    pub awaiting: u64,
    /// Blocks a world of before 1.13 has not, by name with how many; they
    /// are left out.
    pub absent: BTreeMap<String, u64>,
    /// Entities added or removed.
    pub entities: u64,
    /// Block entities whose data the operation removes, such as a chest
    /// with its contents or a sign with its text, by type
    /// (`minecraft:chest`). Data moved to another block is not counted.
    pub removed: BTreeMap<String, u64>,
    /// Biome cells whose biome changes (columns before 1.15).
    pub biomes: u64,
    /// Chunks deleted, for the game to make anew.
    pub deleted: u64,
    /// Chunks a prune left because players spent long enough in them.
    pub kept: u64,
    pub millis: u64,
}

/// One applied operation in the history.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub summary: Summary,
    /// The chunks it changed, block and entity chunks.
    pub chunks: Vec<ChunkKey>,
    /// Region files it was the first operation to stage chunks from, with
    /// their digest when read: what the commit checks them against.
    regions: BTreeMap<String, Digest>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pending {
    None,
    Apply,
    Undo,
    Redo,
}

/// A world's staged edits; see the module documentation.
#[derive(Debug)]
pub struct Stage {
    dir: PathBuf,
    /// The main world folder, canonical.
    world: PathBuf,
    /// Where each dimension is; region paths are relative to its root.
    layout: Layout,
    world_version: i32,
    /// A world from before 1.13: read as 1.13.2 has it after the
    /// upgrade, at that version.
    flattened: bool,
    /// Which Minecraft such a world is of, where Cubit writes to it: saving
    /// puts changes back in that one's form ([`crate::old_world`]).
    era: Option<Era>,
    applied: usize,
    pending: Pending,
    /// Every recorded operation, applied or undone, oldest first.
    history: Vec<Record>,
    /// For a Bedrock world: the world, its chunks read as Java chunk
    /// documents; read again when its database changed ([`Stage::cache`]).
    bedrock: Option<Mutex<BedrockStore>>,
}

/// A chunk's state at one side of an operation.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Side {
    /// As the world has it on disk.
    Disk,
    /// This NBT document, uncompressed.
    Staged(Vec<u8>),
    /// Deleted, for the game to make anew.
    Gone,
}

impl Stage {
    /// Where a world's stage is kept: in `CUBIT_STAGES`, by default
    /// `%LOCALAPPDATA%\Cubit\stages` on Windows and
    /// `~/.local/share/cubit/stages` elsewhere, in a folder named for the
    /// world's full path.
    pub fn location_for(world: &Path) -> Result<PathBuf> {
        let world = std::fs::canonicalize(world).map_err(|e| Error::io(world, e))?;
        let root = std::env::var_os("CUBIT_STAGES").map(PathBuf::from).unwrap_or_else(|| {
            let home = || {
                std::env::var_os("HOME")
                    .or_else(|| std::env::var_os("USERPROFILE"))
                    .map(PathBuf::from)
                    .unwrap_or_default()
            };
            if cfg!(windows) {
                std::env::var_os("LOCALAPPDATA").map_or_else(home, PathBuf::from).join("Cubit").join("stages")
            } else {
                home().join(".local").join("share").join("cubit").join("stages")
            }
        });
        let name = digest(world.to_string_lossy().as_bytes()).to_hex();
        Ok(root.join(&name[..16]))
    }

    /// Opens the stage in `dir` for `world`, creating it if it is new, and
    /// finishes or rolls back whatever a crash interrupted.
    pub fn open(dir: &Path, world: &Path) -> Result<Self> {
        let world = &std::fs::canonicalize(world).map_err(|e| Error::io(world, e))?;
        if cubit_bedrock::is_bedrock_world(world) {
            return Self::open_with(dir, world, cubit_bedrock::JAVA_DOCUMENT_VERSION, None, true);
        }
        let world_version = data_version(world)?;
        let layout = Layout::of(world)?;
        let flattened = world_version < cubit_chunk::FLATTENING;
        let read_as = if flattened { cubit_datafix::legacy::FLATTENED } else { world_version };
        let mut stage = Self::open_with(dir, world, read_as, Some(layout), false)?;
        stage.flattened = flattened;
        stage.era = crate::old_world::era(world)?;
        Ok(stage)
    }

    /// Which Minecraft of before 1.13 the world is of, where Cubit writes to it.
    pub fn era(&self) -> Option<Era> {
        self.era
    }

    /// Whether the world is of before 1.13: read as 1.13.2 has it.
    pub fn is_flattened(&self) -> bool {
        self.flattened
    }

    /// [`Stage::open`] for a world of `world_version` in `layout`; a Bedrock
    /// world is laid out as a Java world of its documents' version would be.
    fn open_with(
        dir: &Path,
        world: &Path,
        world_version: i32,
        layout: Option<Layout>,
        bedrock: bool,
    ) -> Result<Self> {
        let layout = layout.unwrap_or_else(|| Layout::single(world, world_version));
        let bedrock = if bedrock {
            let opened = cubit_bedrock::World::open(world).map_err(|e| stage_error(e.to_string()))?;
            Some(Mutex::new(BedrockStore::new(Arc::new(opened), &layout)))
        } else {
            None
        };
        if layout.main() != *world {
            return Err(stage_error(format!(
                "{} is a dimension of the server world {}; open that instead",
                world.display(),
                layout.main().display()
            )));
        }
        std::fs::create_dir_all(dir).map_err(|e| Error::io(dir, e))?;
        let mut stage = Self {
            dir: dir.to_owned(),
            world: world.to_owned(),
            layout,
            world_version,
            flattened: false,
            era: None,
            applied: 0,
            pending: Pending::None,
            history: Vec::new(),
            bedrock,
        };
        let meta = dir.join("stage.dat");
        if meta.is_file() {
            stage.read_meta(world)?;
        } else {
            stage.write_meta()?;
        }
        stage.recover()?;
        Ok(stage)
    }

    /// The operations recorded, oldest first; the first [`Stage::applied`]
    /// are in effect, the rest were undone and can be redone.
    pub fn history(&self) -> &[Record] {
        &self.history
    }

    /// Where the world keeps each dimension; [`Stage::changes`] are relative to its root.
    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    /// The folder of an area's region files, relative to the layout's root.
    fn area_folder(&self, area: Area) -> String {
        match area.part {
            Part::Blocks => self.layout.region_folder(area.dimension),
            part => self.layout.folder(area.dimension, part.name()),
        }
    }

    /// The data version of the world the stage edits; a paste must come in
    /// this version ([`crate::clipboard::Clipboard::for_version`]).
    pub fn world_version(&self) -> i32 {
        self.world_version
    }

    /// How many operations of the history are in effect.
    pub fn applied(&self) -> usize {
        self.applied
    }

    /// Whether anything is staged that the world does not have.
    pub fn has_changes(&self) -> bool {
        self.applied > 0
    }

    /// Counts what `op` would change, writing nothing.
    pub fn preview(&self, op: &Operation) -> Result<Summary> {
        self.preview_with(op, &UNWATCHED)
    }

    /// [`Stage::preview`], followed by `progress`, which can stop it.
    pub fn preview_with(&self, op: &Operation, progress: &Progress) -> Result<Summary> {
        self.run(op, None, progress)
    }

    /// Applies `op` to the staged chunks and records it; undone operations
    /// that were waiting to be redone are dropped. An operation that changes
    /// nothing is not recorded and leaves them.
    pub fn apply(&mut self, op: &Operation) -> Result<Summary> {
        self.apply_with(op, &UNWATCHED)
    }

    /// [`Stage::apply`], followed by `progress`, which can stop it. An
    /// operation that fails or is stopped is rolled back: the stage is as it
    /// was before.
    pub fn apply_with(&mut self, op: &Operation, progress: &Progress) -> Result<Summary> {
        self.pending = Pending::Apply;
        self.write_meta()?;
        let next = self.next_dir();
        remove_dir(&next)?;
        let writer = OpWriter { dir: next.clone(), touched: Mutex::default(), regions: Mutex::default() };
        let summary = match self.run(op, Some(&writer), progress) {
            Ok(summary) => summary,
            Err(e) => {
                // Without op.dat, finishing the pending operation rolls it back.
                self.finish_pending(&UNWATCHED)?;
                return Err(e);
            }
        };
        let touched = writer.touched.into_inner().unwrap_or_else(PoisonError::into_inner);
        if touched.is_empty() {
            remove_dir(&next)?;
        } else {
            let record = Record {
                summary: summary.clone(),
                chunks: touched.into_iter().collect(),
                regions: writer.regions.into_inner().unwrap_or_else(PoisonError::into_inner),
            };
            write_nbt(&next.join("op.dat"), record_to_nbt(&record))?;
        }
        self.finish_pending(&UNWATCHED)?;
        Ok(summary)
    }

    /// Undoes the last applied operation; `None` when there is none.
    pub fn undo(&mut self) -> Result<Option<Summary>> {
        self.undo_with(&UNWATCHED)
    }

    /// [`Stage::undo`], counting its chunks in `progress`.
    pub fn undo_with(&mut self, progress: &Progress) -> Result<Option<Summary>> {
        if self.applied == 0 {
            return Ok(None);
        }
        self.pending = Pending::Undo;
        self.write_meta()?;
        self.finish_pending(progress)?;
        Ok(Some(self.history[self.applied].summary.clone()))
    }

    /// Redoes the next undone operation; `None` when there is none.
    pub fn redo(&mut self) -> Result<Option<Summary>> {
        self.redo_with(&UNWATCHED)
    }

    /// [`Stage::redo`], counting its chunks in `progress`.
    pub fn redo_with(&mut self, progress: &Progress) -> Result<Option<Summary>> {
        if self.applied == self.history.len() {
            return Ok(None);
        }
        self.pending = Pending::Redo;
        self.write_meta()?;
        self.finish_pending(progress)?;
        Ok(Some(self.history[self.applied - 1].summary.clone()))
    }

    /// Copies the blocks of `selection` as the stage has them now, staged
    /// edits included, with their block entities. Positions in chunks the
    /// game has not generated, or outside the world's height, are copied as
    /// nothing, which a paste leaves alone. `progress` counts the chunks and
    /// can stop the copy.
    pub fn copy(&self, dimension: Dimension, selection: Selection, progress: &Progress) -> Result<Clipboard> {
        self.copy_region(dimension, &Region::Box(selection), progress)
    }

    /// The lowest and highest heights blocks can be at in the chunk that
    /// holds x, z, as the stage has it: the sections that hold blocks (the
    /// game stores every one of its height since 1.18, so a data pack's
    /// taller or shorter world counts), 0 to 255 before 1.18. `None` where the
    /// game has not generated the chunk.
    pub fn height_range(&self, dimension: Dimension, x: i32, z: i32) -> Result<Option<(i32, i32)>> {
        let regions = self.cache()?;
        let Some(chunk) = self.current_chunk(dimension, x.div_euclid(16), z.div_euclid(16), &regions)? else {
            return Ok(None);
        };
        Ok(chunk_heights(&chunk))
    }

    /// How many of each block a region holds, as the stage has it, staged
    /// edits included ([`crate::distribution`]): blocks of sections a chunk
    /// does not keep are air, positions outside a chunk's heights or in
    /// chunks the game has not generated are empty. One chunk at a time,
    /// each a step of `progress`.
    // A block's place in its section, y then z then x: each 0 to 15 from the chunk's own corner.
    #[allow(clippy::cast_sign_loss)]
    pub fn distribution(
        &self,
        dimension: Dimension,
        region: &Region,
        progress: &Progress,
    ) -> Result<crate::distribution::Distribution> {
        let Some(bounds) = region.bounds() else { return Ok(crate::distribution::Distribution::default()) };
        let regions = self.cache()?;
        let chunks: Vec<(i32, i32)> =
            bounds.chunks().filter(|&(cx, cz)| region.reaches_chunk(cx, cz)).collect();
        progress.begin(chunks.len());
        let air = BlockState::new("minecraft:air");
        let parts = parallel(&chunks, progress, true, |&(cx, cz)| {
            let test = region.chunk_test(cx, cz);
            let (x0, x1) = (bounds.min[0].max(cx * 16), bounds.max[0].min(cx * 16 + 15));
            let (z0, z1) = (bounds.min[2].max(cz * 16), bounds.max[2].min(cz * 16 + 15));
            let mut counts: HashMap<BlockState, u64> = HashMap::new();
            let mut empty = 0u64;
            let chunk = self.current_chunk(dimension, cx, cz, &regions)?;
            let heights = chunk.as_ref().and_then(chunk_heights);
            for y in bounds.min[1]..=bounds.max[1] {
                let inside_world = heights.is_some_and(|(lo, hi)| (lo..=hi).contains(&y));
                let section =
                    chunk.as_ref().filter(|_| inside_world).and_then(|c| c.section(y.div_euclid(16)));
                let blocks = section.and_then(|s| s.blocks.as_ref());
                let mut per_index = blocks.map(|b| vec![0u64; b.palette().len()]);
                let mut air_here = 0u64;
                for z in z0..=z1 {
                    for x in x0..=x1 {
                        if !test.contains([x, y, z]) {
                            continue;
                        }
                        match (&mut per_index, blocks) {
                            (Some(tally), Some(b)) => {
                                let i = (y.rem_euclid(16) as usize) * 256
                                    + ((z - cz * 16) as usize) * 16
                                    + (x - cx * 16) as usize;
                                tally[usize::from(b.indices()[i])] += 1;
                            }
                            _ if inside_world => air_here += 1,
                            _ => empty += 1,
                        }
                    }
                }
                if let (Some(tally), Some(b)) = (per_index, blocks) {
                    for (state, n) in b.palette().iter().zip(tally).filter(|(_, n)| *n > 0) {
                        let saved_by = chunk.as_ref().map_or(self.world_version, Chunk::data_version);
                        let state = if saved_by == self.world_version {
                            state.clone()
                        } else {
                            seen_as(state, saved_by, self.world_version).into_owned()
                        };
                        *counts.entry(state).or_default() += n;
                    }
                }
                if air_here > 0 {
                    *counts.entry(air.clone()).or_default() += air_here;
                }
            }
            Ok((counts, empty))
        })?;
        Ok(crate::distribution::Distribution::from_tallies(parts))
    }

    /// The smallest box holding the region's blocks that `mask` matches, or
    /// with no mask every block but air (WorldEdit's `//trim`), as the stage
    /// has them; `None` when none does. One chunk at a time, each a step of
    /// `progress`.
    // A block's place in its section, y then z then x: each 0 to 15 from the chunk's own corner.
    #[allow(clippy::cast_sign_loss)]
    pub fn trimmed(
        &self,
        dimension: Dimension,
        region: &Region,
        mask: Option<&Mask>,
        progress: &Progress,
    ) -> Result<Option<Selection>> {
        let Some(bounds) = region.bounds() else { return Ok(None) };
        let keeps = |b: &BlockState| match mask {
            Some(m) => m.matches(b),
            None => !matches!(b.name.as_str(), "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air"),
        };
        // A mask that looks around a block or at its position is matched at each one.
        let around = mask.filter(|m| !m.by_state());
        let regions = self.cache()?;
        let chunks: Vec<(i32, i32)> =
            bounds.chunks().filter(|&(cx, cz)| region.reaches_chunk(cx, cz)).collect();
        progress.begin(chunks.len());
        let parts = parallel(&chunks, progress, true, |&(cx, cz)| {
            let mut found: Option<Selection> = None;
            let Some(chunk) = self.current_chunk(dimension, cx, cz, &regions)? else { return Ok(found) };
            let test = region.chunk_test(cx, cz);
            let (x0, x1) = (bounds.min[0].max(cx * 16), bounds.max[0].min(cx * 16 + 15));
            let (z0, z1) = (bounds.min[2].max(cz * 16), bounds.max[2].min(cz * 16 + 15));
            let near = Near::reading(self, dimension, &regions, &chunk);
            let version = chunk.data_version();
            for section in chunk.sections() {
                let Some(blocks) = &section.blocks else { continue };
                let palette: Vec<BlockState> = blocks
                    .palette()
                    .iter()
                    .map(|b| seen_as(b, version, self.world_version).into_owned())
                    .collect();
                let hits: Vec<bool> = if around.is_some() {
                    vec![true; palette.len()]
                } else {
                    palette.iter().map(keeps).collect()
                };
                if !hits.contains(&true) {
                    continue;
                }
                let (y0, y1) = (bounds.min[1].max(section.y * 16), bounds.max[1].min(section.y * 16 + 15));
                for y in y0..=y1 {
                    for z in z0..=z1 {
                        for x in x0..=x1 {
                            let i = (y.rem_euclid(16) as usize) * 256
                                + ((z - cz * 16) as usize) * 16
                                + (x - cx * 16) as usize;
                            let at = usize::from(blocks.indices()[i]);
                            if hits[at]
                                && test.contains([x, y, z])
                                && around.is_none_or(|m| m.matches_at(&near, [x, y, z], &palette[at]))
                            {
                                found = Some(match found {
                                    Some(f) => Selection {
                                        min: [f.min[0].min(x), f.min[1].min(y), f.min[2].min(z)],
                                        max: [f.max[0].max(x), f.max[1].max(y), f.max[2].max(z)],
                                    },
                                    None => Selection::between([x, y, z], [x, y, z]),
                                });
                            }
                        }
                    }
                }
            }
            Ok(found)
        })?;
        Ok(parts.into_iter().flatten().reduce(|a, b| Selection {
            min: [a.min[0].min(b.min[0]), a.min[1].min(b.min[1]), a.min[2].min(b.min[2])],
            max: [a.max[0].max(b.max[0]), a.max[1].max(b.max[1]), a.max[2].max(b.max[2])],
        }))
    }

    /// Copies the blocks of a region, with its bounds as the copy's box:
    /// the positions of the bounds outside the region are copied as
    /// nothing, which a paste leaves alone, as are the entities outside it.
    pub fn copy_region(
        &self,
        dimension: Dimension,
        region: &Region,
        progress: &Progress,
    ) -> Result<Clipboard> {
        self.copy_region_from(dimension, region, &self.cache()?, progress)
    }

    /// [`Stage::copy_region`] with the biome of every position copied
    /// (WorldEdit's `//copy -b`), for a paste that sets them too and for
    /// structure files that hold them.
    pub fn copy_with_biomes(
        &self,
        dimension: Dimension,
        region: &Region,
        progress: &Progress,
    ) -> Result<Clipboard> {
        let clip = self.copy_region(dimension, region, progress)?;
        let biomes = self.copied_biomes(dimension, region, progress)?;
        Ok(clip.with_biomes(biomes))
    }

    /// The biomes of a region's positions, as the game reads them there.
    fn copied_biomes(
        &self,
        dimension: Dimension,
        region: &Region,
        progress: &Progress,
    ) -> Result<Option<CopiedBiomes>> {
        let Some(sel) = region.bounds() else { return Ok(None) };
        let regions = self.cache()?;
        let chunks: Vec<(i32, i32)> = sel.chunks().collect();
        progress.begin(chunks.len());
        // Per chunk, the names found and each position's, with its place in the box.
        type Part = (Vec<String>, Vec<(usize, u16)>);
        let [sx, sz] = [0, 2].map(|k| i64::from(sel.max[k] - sel.min[k] + 1));
        let parts: Vec<Part> = parallel(&chunks, progress, true, |&(cx, cz)| {
            let (mut names, mut cells): Part = Part::default();
            let test = region.chunk_test(cx, cz);
            if test.is_empty() {
                return Ok((names, cells));
            }
            let Some(chunk) = self.current_chunk(dimension, cx, cz, &regions)? else {
                return Ok((names, cells));
            };
            // The overworld of 1.15 to 1.17 is read by column, from its lowest cell.
            let by_column = self.bedrock.is_some() && chunk.awaits_depths()
                || chunk.biome_storage() == Some(cubit_chunk::BiomeStorage::Cells)
                    && dimension == Dimension::Overworld;
            let numbers = cubit_registry::biomes(chunk.data_version());
            let mut last: Option<(cubit_chunk::StoredBiome<'_>, u16)> = None;
            for y in sel.min[1]..=sel.max[1] {
                if !holds_blocks(&chunk, y) {
                    continue;
                }
                let read_at = if by_column { 0 } else { y };
                for z in sel.min[2].max(cz * 16)..=sel.max[2].min(cz * 16 + 15) {
                    for x in sel.min[0].max(cx * 16)..=sel.max[0].min(cx * 16 + 15) {
                        if !test.contains([x, y, z]) {
                            continue;
                        }
                        let Some(stored) = chunk.stored_biome(local(x), read_at, local(z)) else { continue };
                        let i = match last {
                            Some((seen, i)) if seen == stored => i,
                            _ => {
                                let name = match stored {
                                    cubit_chunk::StoredBiome::Name(n) => Some(n),
                                    cubit_chunk::StoredBiome::Id(id) => numbers.name_of(id),
                                };
                                // By the name the world's version has it, where the chunk is of an older one.
                                let name = name
                                    .and_then(|n| same_biome(n, chunk.data_version(), self.world_version));
                                let i = name.map_or(NOTHING, |name| {
                                    let at = names.iter().position(|n| *n == name).unwrap_or_else(|| {
                                        names.push(name);
                                        names.len() - 1
                                    });
                                    u16::try_from(at).unwrap_or(NOTHING)
                                });
                                last = Some((stored, i));
                                i
                            }
                        };
                        if i != NOTHING {
                            let place = (i64::from(y - sel.min[1]) * sz + i64::from(z - sel.min[2])) * sx
                                + i64::from(x - sel.min[0]);
                            cells.push((usize::try_from(place).unwrap_or(0), i));
                        }
                    }
                }
            }
            Ok((names, cells))
        })?;
        let total = usize::try_from(sel.volume()).map_err(|_| stage_error("the box is too large"))?;
        let mut names: Vec<String> = Vec::new();
        let mut indices = vec![NOTHING; total];
        for (part, cells) in parts {
            let map: Vec<u16> = part
                .into_iter()
                .map(|name| {
                    let at = names.iter().position(|n| *n == name).unwrap_or_else(|| {
                        names.push(name);
                        names.len() - 1
                    });
                    u16::try_from(at).unwrap_or(NOTHING)
                })
                .collect();
            for (place, i) in cells {
                indices[place] = map[usize::from(i)];
            }
        }
        Ok(CopiedBiomes::new(names, indices))
    }

    /// [`Stage::copy_region`] through `regions`, for many copies in a row.
    pub(crate) fn copy_region_from(
        &self,
        dimension: Dimension,
        region: &Region,
        regions: &RegionCache,
        progress: &Progress,
    ) -> Result<Clipboard> {
        let selection = region.bounds().ok_or_else(|| stage_error("the selection holds no blocks"))?;
        let volume = selection.volume();
        if volume > MAX_BLOCKS {
            return Err(stage_error(format!(
                "the box holds {volume} blocks; Cubit copies at most {MAX_BLOCKS} at once"
            )));
        }
        let span = |i: usize| u32::try_from(selection.max[i] - selection.min[i] + 1).unwrap_or(0);
        let size = [span(0), span(1), span(2)];
        let chunks: Vec<(i32, i32)> = selection.chunks().collect();
        progress.begin(chunks.len());
        // Each chunk's part of the box, y then z then x, with its own palette.
        type Part = (Vec<BlockState>, Vec<u16>, Vec<([i32; 3], Compound)>, Vec<Compound>);
        let parts: Vec<Part> = parallel(&chunks, progress, true, |&(cx, cz)| {
            let x0 = selection.min[0].max(cx * 16);
            let x1 = selection.max[0].min(cx * 16 + 15);
            let z0 = selection.min[2].max(cz * 16);
            let z1 = selection.max[2].min(cz * 16 + 15);
            let test = region.chunk_test(cx, cz);
            let chunk = if test.is_empty() { None } else { self.current_chunk(dimension, cx, cz, regions)? };
            let Some(chunk) = chunk else {
                let n = (selection.max[1] - selection.min[1] + 1) * (z1 - z0 + 1) * (x1 - x0 + 1);
                return Ok((
                    Vec::new(),
                    vec![NOTHING; usize::try_from(n).unwrap_or(0)],
                    Vec::new(),
                    Vec::new(),
                ));
            };
            let air = BlockState::new("minecraft:air");
            let mut palette: Vec<BlockState> = Vec::new();
            let mut lookup: HashMap<BlockState, u16> = HashMap::new();
            let mut cells = Vec::new();
            for y in selection.min[1]..=selection.max[1] {
                let inside = holds_blocks(&chunk, y);
                for z in z0..=z1 {
                    for x in x0..=x1 {
                        if !inside || !test.contains([x, y, z]) {
                            cells.push(NOTHING);
                            continue;
                        }
                        let state = chunk.block(local(x), y, local(z)).unwrap_or(&air);
                        let state = seen_as(state, chunk.data_version(), self.world_version).into_owned();
                        let next = u16::try_from(palette.len()).unwrap_or(NOTHING);
                        let i = *lookup.entry(state.clone()).or_insert_with(|| {
                            palette.push(state);
                            next
                        });
                        cells.push(i);
                    }
                }
            }
            let entities = chunk
                .block_entities()
                .filter_map(|b| {
                    let (p, data) = seen_data(&b, &chunk, self.world_version)?;
                    test.contains(p).then(|| {
                        ([p[0] - selection.min[0], p[1] - selection.min[1], p[2] - selection.min[2]], data)
                    })
                })
                .collect();
            // Entities whose position is in the box.
            let mut mobs: Vec<Compound> = Vec::new();
            for (list, saved_by) in self.entities_at(dimension, (cx, cz), Some(&chunk), regions)? {
                mobs.extend(
                    list.iter()
                        .filter(|e| in_region(&cubit_chunk::Entity::new(e), region))
                        .map(|e| entity_as(e, saved_by, self.world_version)),
                );
            }
            Ok((palette, cells, entities, mobs))
        })?;
        // One palette for the whole box, in the order of the chunks.
        let mut palette: Vec<BlockState> = Vec::new();
        let mut lookup: HashMap<BlockState, u16> = HashMap::new();
        let total = usize::try_from(volume).map_err(|_| stage_error("the box is too large"))?;
        let mut indices = vec![NOTHING; total];
        let mut block_entities = Vec::new();
        let mut mobs = Vec::new();
        let [sx, _, sz] = size.map(|s| s as usize);
        for (&(cx, cz), (part_palette, cells, entities, part_mobs)) in chunks.iter().zip(parts) {
            mobs.extend(part_mobs);
            let map: Vec<u16> = part_palette
                .into_iter()
                .map(|state| {
                    let next = palette.len();
                    *lookup.entry(state.clone()).or_insert_with(|| {
                        palette.push(state);
                        u16::try_from(next).unwrap_or(NOTHING)
                    })
                })
                .collect();
            let x0 = selection.min[0].max(cx * 16);
            let x1 = selection.max[0].min(cx * 16 + 15);
            let z0 = selection.min[2].max(cz * 16);
            let z1 = selection.max[2].min(cz * 16 + 15);
            let mut cell = cells.into_iter();
            for y in 0..size[1] as usize {
                for z in z0..=z1 {
                    for x in x0..=x1 {
                        let value = cell.next().unwrap_or(NOTHING);
                        let lx = usize::try_from(x - selection.min[0]).unwrap_or(0);
                        let lz = usize::try_from(z - selection.min[2]).unwrap_or(0);
                        indices[(y * sz + lz) * sx + lx] =
                            if value == NOTHING { NOTHING } else { map[usize::from(value)] };
                    }
                }
            }
            block_entities.extend(entities);
        }
        if palette.len() >= usize::from(NOTHING) {
            return Err(stage_error("the box holds more different block states than a copy can"));
        }
        Ok(Clipboard::new(size, palette, indices, block_entities, mobs, selection.min, self.world_version))
    }

    /// The blocks joined to `start` through their faces that are the same
    /// block as it (any state), or with `exact` the same state: what a
    /// magic wand selects. Stops at `limit` blocks; the flag says whether
    /// every joined block was found. Air is never selected.
    pub fn flood(
        &self,
        dimension: Dimension,
        start: [i32; 3],
        exact: bool,
        limit: usize,
    ) -> Result<(HashSet<[i32; 3]>, bool)> {
        self.flood_with(dimension, start, exact, limit, &UNWATCHED)
    }

    /// [`Stage::flood`], counting the blocks found in `progress` (whose
    /// total stays 0: how many there are is known only at the end) and
    /// stopping with [`Error::Cancelled`] when it is cancelled.
    ///
    /// Chunks are read as the flood reaches them, with the unread ones
    /// around them, in parallel; each is kept only as a bit per block
    /// saying whether it is the target, so a flood over thousands of chunks
    /// holds a few megabytes rather than every chunk decoded.
    pub fn flood_with(
        &self,
        dimension: Dimension,
        start: [i32; 3],
        exact: bool,
        limit: usize,
        progress: &Progress,
    ) -> Result<(HashSet<[i32; 3]>, bool)> {
        self.flood_near(dimension, start, exact, None, limit, progress)
    }

    /// [`Stage::flood_with`], going no farther than `reach` blocks from the
    /// start where one is given.
    pub fn flood_near(
        &self,
        dimension: Dimension,
        start: [i32; 3],
        exact: bool,
        reach: Option<f64>,
        limit: usize,
        progress: &Progress,
    ) -> Result<(HashSet<[i32; 3]>, bool)> {
        progress.begin(0);
        let near = |p: [i32; 3]| {
            reach.is_none_or(|r| (0..3).map(|i| f64::from(p[i] - start[i]).powi(2)).sum::<f64>() <= r * r)
        };
        let regions = self.cache()?;
        let chunk_of = |p: [i32; 3]| (p[0].div_euclid(16), p[2].div_euclid(16));
        let first = self.current_chunk(dimension, chunk_of(start).0, chunk_of(start).1, &regions)?;
        let target = first
            .as_ref()
            .and_then(|c| {
                let b = c.block(local(start[0]), start[1], local(start[2]))?;
                (!is_air(b)).then(|| seen_as(b, c.data_version(), self.world_version).into_owned())
            })
            .ok_or_else(|| stage_error("there is no block there to select"))?;
        // Each section of a chunk as the blocks in it that are the target.
        let matching = |chunk: &Chunk| -> Vec<([i32; 3], [u64; 64])> {
            let (cx, cz) = chunk.position();
            let mut out = Vec::new();
            for section in chunk.sections() {
                let Some(blocks) = &section.blocks else { continue };
                let hit: Vec<bool> = blocks
                    .palette()
                    .iter()
                    .map(|b| {
                        b.name == target.name
                            && (!exact || *seen_as(b, chunk.data_version(), self.world_version) == target)
                    })
                    .collect();
                if !hit.contains(&true) {
                    continue;
                }
                let mut bits = [0u64; 64];
                for (i, &index) in blocks.indices().iter().enumerate() {
                    if hit[usize::from(index)] {
                        bits[i / 64] |= 1 << (i % 64);
                    }
                }
                out.push(([cx, section.y, cz], bits));
            }
            out
        };
        let mut targets = BitCubes::default();
        let mut read: HashSet<(i32, i32)> = HashSet::from([chunk_of(start)]);
        for (key, bits) in first.as_ref().map(&matching).unwrap_or_default() {
            targets.put(key, bits);
        }
        drop(first);
        let mut matches = |p: [i32; 3]| -> Result<bool> {
            let key = chunk_of(p);
            if !read.contains(&key) {
                // This chunk and the unread ones around it; one ring at
                // first, so a small selection reads little, two once the
                // flood has spread.
                let r = if read.len() < 9 { 1 } else { 2 };
                let batch: Vec<(i32, i32)> = (-r..=r)
                    .flat_map(|dz| (-r..=r).map(move |dx| (key.0 + dx, key.1 + dz)))
                    .filter(|k| !read.contains(k))
                    .collect();
                let found = parallel(&batch, progress, false, |&(cx, cz)| {
                    Ok(self
                        .current_chunk(dimension, cx, cz, &regions)?
                        .as_ref()
                        .map(&matching)
                        .unwrap_or_default())
                })?;
                for (k, cubes) in batch.into_iter().zip(found) {
                    read.insert(k);
                    for (cube, bits) in cubes {
                        targets.put(cube, bits);
                    }
                }
            }
            Ok(targets.contains(p))
        };
        let mut found = BitCubes::default();
        found.insert(start);
        let mut count = 1usize;
        let mut queue = std::collections::VecDeque::from([start]);
        while let Some(p) = queue.pop_front() {
            for d in [[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]] {
                let n = [p[0] + d[0], p[1] + d[1], p[2] + d[2]];
                if !near(n) || found.contains(n) || !matches(n)? {
                    continue;
                }
                if count >= limit {
                    return Ok((found.into_set(count), false));
                }
                found.insert(n);
                count += 1;
                queue.push_back(n);
                if count.is_multiple_of(4096) {
                    progress.done.store(count as u64, Ordering::Relaxed);
                    if progress.is_cancelled() {
                        return Err(Error::Cancelled);
                    }
                }
            }
        }
        progress.done.store(count as u64, Ordering::Relaxed);
        Ok((found.into_set(count), true))
    }

    /// The air of a hole, from `start` at its top: what WorldEdit's
    /// `//fill` fills, or with `around` its `//fillr`. Nothing above `start`
    /// is taken, nothing more than `depth` blocks down (1 is the start's own
    /// level) and nothing outside the ball of `radius` around it. Without
    /// `around` the hole spreads sideways at the start's level only and
    /// straight down from there; with it every way, under overhangs too.
    /// The flag is false where the hole goes on past the radius.
    pub fn hole(
        &self,
        dimension: Dimension,
        start: [i32; 3],
        hole: Hole,
        progress: &Progress,
    ) -> Result<(HashSet<[i32; 3]>, bool)> {
        let r = i32::try_from(hole.radius.min(HOLE_MAX)).unwrap_or(0);
        let lowest = start[1].saturating_sub(i32::try_from(hole.depth.clamp(1, 4096)).unwrap_or(1) - 1);
        let ball = Selection::between(start.map(|v| v - r), start.map(|v| v + r));
        let ball = Region::Inscribed(ball, crate::region::Inscribed::Ellipsoid);
        let around = Selection::between([start[0] - r, 0, start[2] - r], [start[0] + r, 0, start[2] + r]);
        let regions = self.cache()?;
        let keys: Vec<(i32, i32)> = around.chunks().collect();
        let read = parallel(&keys, progress, true, |&(cx, cz)| {
            Ok(self.current_chunk(dimension, cx, cz, &regions)?.map(|c| ((cx, cz), c)))
        })?;
        let chunks: HashMap<(i32, i32), Chunk> = read.into_iter().flatten().collect();
        // Air within the chunk's heights, a section it does not keep included.
        let open = |p: [i32; 3]| {
            chunks.get(&(p[0].div_euclid(16), p[2].div_euclid(16))).is_some_and(|c| {
                chunk_heights(c).is_some_and(|(low, high)| (low..=high).contains(&p[1]))
                    && c.block(local(p[0]), p[1], local(p[2])).is_none_or(is_air)
            })
        };
        if !open(start) {
            return Err(stage_error("there is no air there for a hole to start from"));
        }
        let (mut found, mut whole) = (HashSet::from([start]), true);
        let mut queue = std::collections::VecDeque::from([start]);
        while let Some(p) = queue.pop_front() {
            for d in [[1, 0, 0], [-1, 0, 0], [0, 0, 1], [0, 0, -1], [0, -1, 0], [0, 1, 0]] {
                let n = [p[0] + d[0], p[1] + d[1], p[2] + d[2]];
                if !(lowest..=start[1]).contains(&n[1]) || found.contains(&n) {
                    continue;
                }
                if !hole.around && d[1] != -1 && (d[1] == 1 || p[1] != start[1]) {
                    continue;
                }
                if !ball.contains(n) {
                    // Past the chunks read, whether it goes on is not known: said as if it did.
                    let known = chunks.contains_key(&(n[0].div_euclid(16), n[2].div_euclid(16)));
                    whole &= known && !open(n);
                    continue;
                }
                if open(n) {
                    found.insert(n);
                    queue.push_back(n);
                }
            }
            if found.len().is_multiple_of(4096) && progress.is_cancelled() {
                return Err(Error::Cancelled);
            }
        }
        Ok((found, whole))
    }

    /// The staged NBT document of a chunk, when it differs from the world's;
    /// what a viewer of the staged world shows.
    pub fn staged_chunk(&self, dimension: Dimension, cx: i32, cz: i32) -> Result<Option<Vec<u8>>> {
        staged_chunk_in(&self.dir, dimension, cx, cz)
    }

    /// The staged NBT document of an entity chunk, when it differs from the world's.
    pub fn staged_entities(&self, dimension: Dimension, cx: i32, cz: i32) -> Result<Option<Vec<u8>>> {
        let path = self.chunk_path(Area::entities(dimension), cx, cz);
        if path.is_file() { read_z(&path).map(Some) } else { Ok(None) }
    }

    /// The changes that write every staged chunk into the world, for a
    /// [`cubit_session::Session`] to commit. Fails when a region file the
    /// game changed since its chunks were staged would be overwritten.
    pub fn changes(&self) -> Result<Vec<Change>> {
        self.changes_with(&mut |_, _| {})
    }

    /// [`Stage::changes`], telling `report` how many region files of how
    /// many it has prepared.
    pub fn changes_with(&self, report: &mut dyn FnMut(usize, usize)) -> Result<Vec<Change>> {
        let mut by_region: BTreeMap<(Area, i32, i32), Vec<StagedChunk>> = BTreeMap::new();
        for area in Area::ALL {
            let dir = self.dir.join("chunks").join(area.name());
            let Ok(entries) = std::fs::read_dir(&dir) else { continue };
            for entry in entries {
                let path = entry.map_err(|e| Error::io(&dir, e))?.path();
                let Some((cx, cz)) = parse_chunk_name(&path) else { continue };
                let gone = path.extension().is_some_and(|e| e == "gone");
                let document = if gone { None } else { Some(read_z(&path)?) };
                by_region
                    .entry((area, cx.div_euclid(32), cz.div_euclid(32)))
                    .or_default()
                    .push((cx, cz, document));
            }
        }
        let regions = self.regions();
        if let Some(era) = self.era {
            self.in_old_form(era, &mut by_region)?;
        }
        let mut changes = Vec::new();
        // Points of interest of deleted block chunks go with them, by their region file.
        let mut poi: BTreeMap<(Dimension, i32, i32), BTreeSet<ChunkIndex>> = BTreeMap::new();
        for (&(area, rx, rz), chunks) in &by_region {
            if area.part == Part::Blocks {
                for &(cx, cz, ref document) in chunks {
                    if document.is_none() {
                        poi.entry((area.dimension, rx, rz)).or_default().insert(chunk_index(cx, cz)?);
                    }
                }
            }
        }
        // Where points of interest are edited too, the deleted chunks' go with those edits.
        poi.retain(|&(dimension, rx, rz), deleted| {
            let Some(staged) = by_region.get_mut(&(Area::poi(dimension), rx, rz)) else { return true };
            let of = |cx: i32, cz: i32| chunk_index(cx, cz).is_ok_and(|i| deleted.contains(&i));
            for (cx, cz, document) in staged.iter_mut() {
                if of(*cx, *cz) {
                    *document = None;
                }
            }
            let here: BTreeSet<(i32, i32)> = staged.iter().map(|(cx, cz, _)| (*cx, *cz)).collect();
            for cx in rx * 32..rx * 32 + 32 {
                for cz in rz * 32..rz * 32 + 32 {
                    if of(cx, cz) && !here.contains(&(cx, cz)) {
                        staged.push((cx, cz, None));
                    }
                }
            }
            false
        });
        let total = by_region.len() + poi.len();
        report(0, total);
        let mut done = 0;
        for ((area, rx, rz), chunks) in by_region {
            let folder = self.area_folder(area);
            let path = format!("{folder}/r.{rx}.{rz}.mca");
            let file = self.layout.root().join(&path);
            // An entity region a paste puts the first entities into may not exist yet.
            let bytes = match cubit_anvil::read_region(&file) {
                Ok(bytes) => Some(bytes),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                Err(e) => return Err(Error::io(&file, e)),
            };
            let read_digest = bytes.as_deref().map_or_else(absent_digest, digest);
            // A region with nothing staged is written for the light of its border alone.
            let staged_from = match regions.get(&path) {
                Some(d) => d,
                None if self.era.is_some() => &read_digest,
                None => return Err(stage_error(format!("{path} has staged chunks but no recorded digest"))),
            };
            if read_digest != *staged_from {
                return Err(stage_error(format!(
                    "{path} changed since its chunks were staged, perhaps in the game; saving would overwrite that"
                )));
            }
            let base = if bytes.is_some() {
                cubit_session::Base::Is(*staged_from)
            } else {
                cubit_session::Base::Absent
            };
            // The same bytes the digest was taken of; an empty or absent file holds no chunks.
            let region = parse_region(&file, bytes.unwrap_or_default())?;
            let mut replaced = BTreeMap::new();
            let mut removed = BTreeSet::new();
            for (cx, cz, document) in chunks {
                let index = chunk_index(cx, cz)?;
                let stored = region.chunk(index).map_err(|e| stage_error(e.to_string()))?;
                let Some(nbt) = document else {
                    // Deleted: out of the region, where it is there at all.
                    if stored.is_some() {
                        removed.insert(index);
                    }
                    continue;
                };
                let replacement = match stored {
                    Some(stored) => {
                        Replacement { nbt, compression: stored.compression, was_external: stored.external }
                    }
                    // Only entity chunks are new to a region; the game writes them with zlib.
                    None if area.part == Part::Entities => {
                        Replacement { nbt, compression: cubit_anvil::Compression::Zlib, was_external: false }
                    }
                    None => return Err(stage_error(format!("chunk {cx}, {cz} is gone from {path}"))),
                };
                replaced.insert(index, replacement);
            }
            if !replaced.is_empty() || !removed.is_empty() {
                changes.extend(rewrite_region(
                    self.layout.root(),
                    &folder,
                    path,
                    base,
                    &region,
                    &replaced,
                    &removed,
                )?);
            }
            done += 1;
            report(done, total);
        }
        for ((dimension, rx, rz), indices) in poi {
            let folder = self.layout.folder(dimension, "poi");
            let path = format!("{folder}/r.{rx}.{rz}.mca");
            let file = self.layout.root().join(&path);
            match cubit_anvil::read_region(&file) {
                Ok(bytes) => {
                    let base = cubit_session::Base::Is(digest(&bytes));
                    let region = parse_region(&file, bytes)?;
                    let removed: BTreeSet<ChunkIndex> =
                        indices.into_iter().filter(|&i| region.chunk(i).ok().flatten().is_some()).collect();
                    if !removed.is_empty() {
                        changes.extend(rewrite_region(
                            self.layout.root(),
                            &folder,
                            path,
                            base,
                            &region,
                            &BTreeMap::new(),
                            &removed,
                        )?);
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(Error::io(&file, e)),
            }
            done += 1;
            report(done, total);
        }
        Ok(changes)
    }

    /// Puts the staged chunks of a world of before 1.13 into the form its
    /// Minecraft stores, the chunks beside them whose light changes with them.
    fn in_old_form(
        &self,
        era: Era,
        by_region: &mut BTreeMap<(Area, i32, i32), Vec<StagedChunk>>,
    ) -> Result<()> {
        let regions = self.cache()?;
        for dimension in Dimension::ALL {
            let area = Area::blocks(dimension);
            let mut staged: Vec<(ChunkPos, Vec<u8>)> = Vec::new();
            let mut gone: BTreeSet<ChunkPos> = BTreeSet::new();
            for (_, chunks) in by_region.iter_mut().filter(|((a, ..), _)| *a == area) {
                for (cx, cz, document) in std::mem::take(chunks) {
                    match document {
                        Some(nbt) => staged.push(((cx, cz), nbt)),
                        None => _ = gone.insert((cx, cz)),
                    }
                }
            }
            if staged.is_empty() && gone.is_empty() {
                continue;
            }
            let folder = self.layout.region_folder(dimension);
            let stored = |(cx, cz): ChunkPos| regions.world_chunk(self.layout.root(), &folder, cx, cz);
            let mut report = cubit_datafix::Report::default();
            let written = crate::old_world::written(era, dimension, &staged, &gone, &stored, &mut report)?;
            let region = |cx: i32, cz: i32| (area, cx.div_euclid(32), cz.div_euclid(32));
            for ((cx, cz), nbt) in written {
                by_region.entry(region(cx, cz)).or_default().push((cx, cz, Some(nbt)));
            }
            for (cx, cz) in gone {
                by_region.entry(region(cx, cz)).or_default().push((cx, cz, None));
            }
        }
        by_region.retain(|_, chunks| !chunks.is_empty());
        Ok(())
    }

    /// The world the stage edits: its main folder.
    pub fn world(&self) -> &Path {
        &self.world
    }

    /// Whether the stage edits a Bedrock world: saved with [`Stage::bedrock_edit`].
    pub fn is_bedrock(&self) -> bool {
        self.bedrock.is_some()
    }

    /// A cache of the world's chunks for one operation. A Java world's
    /// region files are read anew by each; a Bedrock world's database is
    /// read again first where its files changed since it was read, by the
    /// game or by a save, so an operation never starts from the world as it
    /// was.
    pub(crate) fn cache(&self) -> Result<RegionCache> {
        let bedrock = match &self.bedrock {
            None => None,
            Some(store) => {
                let mut store = store.lock().unwrap_or_else(PoisonError::into_inner);
                if store.world.db.changed() {
                    let again =
                        cubit_bedrock::World::open(&self.world).map_err(|e| stage_error(e.to_string()))?;
                    *store = BedrockStore::new(Arc::new(again), &self.layout);
                }
                Some(store.clone())
            }
        };
        Ok(RegionCache { bedrock, ..RegionCache::default() })
    }

    /// What saving writes to a Bedrock world, as `world` is now: each
    /// staged chunk's blocks that differ from the world's, as the Java
    /// states staged, the Bedrock block entities a copy or a move carried
    /// to new places, and each biome that differs ([`cubit_bedrock::World::edit`]), and its entities, kept,
    /// removed and copied ([`cubit_bedrock::World::entity_edit`]), and the
    /// chunks deleted, each whole with its entities
    /// ([`cubit_bedrock::World::delete_chunks`]). Refused where the world's
    /// records of a staged region changed since they were staged (the game
    /// wrote them), and for what Cubit does not write to Bedrock worlds
    /// yet: a Java entity's or block entity's data (a block placed with none
    /// gets the record the game makes for it, with what its Java state
    /// decides of it, [`cubit_bedrock::block_data`]).
    pub fn bedrock_edit(
        &self,
        world: &Arc<cubit_bedrock::World>,
        report: &mut dyn FnMut(usize, usize),
    ) -> Result<BedrockSave> {
        let store = BedrockStore::new(world.clone(), &self.layout);
        let recorded = self.regions();
        let mut staged: Vec<(Area, i32, i32, PathBuf)> = Vec::new();
        for area in Area::ALL {
            let dir = self.dir.join("chunks").join(area.name());
            let Ok(entries) = std::fs::read_dir(&dir) else { continue };
            for entry in entries {
                let path = entry.map_err(|e| Error::io(&dir, e))?.path();
                if let Some((cx, cz)) = parse_chunk_name(&path) {
                    staged.push((area, cx, cz, path));
                }
            }
        }
        staged.sort_by_key(|(area, cx, cz, _)| (area.name(), *cx, *cz));
        let total = staged.len();
        report(0, total);
        let mut digests: BTreeMap<String, Digest> = BTreeMap::new();
        let mut edits = cubit_bedrock::Edits::default();
        let mut entity_chunks: Vec<cubit_bedrock::EntityChunkEdit> = Vec::new();
        // Chunks deleted, and entity chunks emptied by a deletion: a chunk's entities go with it.
        let mut deleted: Vec<(cubit_bedrock::Dimension, i32, i32)> = Vec::new();
        let mut entities_gone: Vec<(cubit_bedrock::Dimension, i32, i32)> = Vec::new();
        for (done, (area, cx, cz, path)) in staged.into_iter().enumerate() {
            let region =
                format!("{}/r.{}.{}.mca", self.area_folder(area), cx.div_euclid(32), cz.div_euclid(32));
            let now = match digests.get(&region) {
                Some(d) => *d,
                None => {
                    let d = store.digest(&region)?;
                    digests.insert(region.clone(), d);
                    d
                }
            };
            let staged_from = recorded
                .get(&region)
                .ok_or_else(|| stage_error(format!("{region} has staged chunks but no recorded digest")))?;
            if now != *staged_from {
                return Err(stage_error(format!(
                    "chunks near {} {} changed since they were staged, perhaps in the game; saving would overwrite that",
                    cx * 16,
                    cz * 16
                )));
            }
            if path.extension().is_some_and(|e| e == "gone") {
                let chunk = (bedrock_dimension(area.dimension), cx, cz);
                if area.part == Part::Entities {
                    entities_gone.push(chunk)
                } else {
                    deleted.push(chunk)
                }
                report(done + 1, total);
                continue;
            }
            let nbt = read_z(&path)?;
            if area.part == Part::Entities {
                let doc = cubit_nbt::from_slice_prefix(&nbt, Flavor::Java)
                    .map_err(|e| stage_error(e.to_string()))?
                    .0;
                let chunk = EntityChunk::from_nbt(doc).map_err(|e| stage_error(e.to_string()))?;
                entity_chunks.push(cubit_bedrock::EntityChunkEdit {
                    dimension: bedrock_dimension(area.dimension),
                    cx,
                    cz,
                    entities: chunk.entities().map(|e| e.nbt().clone()).collect(),
                });
                report(done + 1, total);
                continue;
            }
            let after = decode(&nbt, cx, cz)?;
            let before = match store.document(area.dimension, cx, cz)? {
                Some(doc) => decode(&doc, cx, cz)?,
                None => return Err(stage_error(format!("chunk {cx} {cz} is gone from the world"))),
            };
            bedrock_differences(area.dimension, &before, &after, &mut edits)?;
            report(done + 1, total);
        }
        // An entity chunk gone without its chunk (not made by Delete chunks, which takes both) loses its entities only.
        for (dimension, cx, cz) in entities_gone {
            if !deleted.contains(&(dimension, cx, cz)) {
                entity_chunks.push(cubit_bedrock::EntityChunkEdit {
                    dimension,
                    cx,
                    cz,
                    entities: Vec::new(),
                });
            }
        }
        let mut changes = world.edit(&edits).map_err(|e| stage_error(e.to_string()))?;
        let entities = world.entity_edit(&entity_chunks).map_err(|e| stage_error(e.to_string()))?;
        changes.extend(entities.changes);
        changes.extend(world.delete_chunks(&deleted).map_err(|e| stage_error(e.to_string()))?);
        Ok(BedrockSave { changes, world_start_count: entities.world_start_count })
    }

    /// Saves a Bedrock world's staged edits into its database, as one write
    /// batch: refused while the game has the world open, after a backup of
    /// the whole world folder into `backups`. `report` follows it by phase:
    /// 1 working out the changes, 2 the backup, 3 the write. Returns how
    /// many records it wrote; the stage is left as it is, for the caller to
    /// reset.
    pub fn save_bedrock(
        &self,
        backups: &cubit_session::BackupStore,
        report: &mut dyn FnMut(u8, usize, usize),
    ) -> Result<usize> {
        if !self.is_bedrock() {
            return Err(stage_error("not a Bedrock world"));
        }
        if cubit_bedrock::in_use(&self.world).map_err(|e| stage_error(e.to_string()))? {
            return Err(stage_error("The game has this world open; close it in the game, then save."));
        }
        let mut opened =
            Arc::new(cubit_bedrock::World::open(&self.world).map_err(|e| stage_error(e.to_string()))?);
        let BedrockSave { changes, world_start_count } =
            self.bedrock_edit(&opened, &mut |done, total| report(1, done, total))?;
        backups
            .snapshot_with(
                &cubit_session::WorldFolders::single(&self.world),
                &format!("Before saving {} edit(s) from Cubit", self.applied),
                &mut |done, total| report(2, done, total),
            )
            .map_err(|e| stage_error(e.to_string()))?;
        report(3, 0, 1);
        let world = Arc::get_mut(&mut opened).ok_or_else(|| stage_error("the world is still being read"))?;
        // New entity ids were taken as the game's next load would take them: level.dat first stores
        // one less for that load, so a save cut short after it leaves no id the game could make again.
        if let Some(count) = world_start_count {
            let level = cubit_bedrock::with_world_start_count(&world.level, count)
                .map_err(|e| stage_error(e.to_string()))?;
            world.write_level(level).map_err(|e| stage_error(e.to_string()))?;
        }
        world.db.write(&changes).map_err(|e| stage_error(e.to_string()))?;
        report(3, 1, 1);
        Ok(changes.len())
    }

    /// Whether the world already holds every staged chunk as staged: the
    /// edits were saved, and what stopped Cubit came before it let the stage go.
    pub fn is_saved(&self) -> Result<bool> {
        if !self.has_changes() || self.is_bedrock() {
            return Ok(false);
        }
        let regions = RegionCache::default();
        for area in Area::ALL {
            let dir = self.dir.join("chunks").join(area.name());
            let Ok(entries) = std::fs::read_dir(&dir) else { continue };
            for entry in entries {
                let path = entry.map_err(|e| Error::io(&dir, e))?.path();
                let Some((cx, cz)) = parse_chunk_name(&path) else { continue };
                let gone = path.extension().is_some_and(|e| e == "gone");
                let staged = if gone { None } else { Some(read_z(&path)?) };
                if regions.world_chunk(self.layout.root(), &self.area_folder(area), cx, cz)? != staged {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }

    /// Removes the stage folder: after a commit, or to discard the edits.
    pub fn close(self) -> Result<()> {
        remove_dir(&self.dir)
    }

    /// Empties the stage and keeps it open: after a commit, or to discard
    /// the edits and go on editing.
    pub fn reset(&mut self) -> Result<()> {
        remove_dir(&self.dir)?;
        std::fs::create_dir_all(&self.dir).map_err(|e| Error::io(&self.dir, e))?;
        self.applied = 0;
        self.pending = Pending::None;
        self.history.clear();
        self.write_meta()
    }

    // ----- running operations

    /// Runs `op`. With a writer it stages the result and records each
    /// chunk's before and after; without one it only counts.
    fn run(&self, op: &Operation, writer: Option<&OpWriter>, progress: &Progress) -> Result<Summary> {
        let started = Instant::now();
        let mut summary = Summary { name: op.name.clone(), ..Summary::default() };
        if self.flattened && self.era.is_none() {
            return Err(stage_error(
                "Cubit reads worlds from before 1.2 and does not change them; the game upgrades the world when a later version opens it",
            ));
        }
        if self.bedrock.is_some() {
            bedrock_refusal(op)?;
        } else {
            java_refusal(op)?;
        }
        let regions = self.cache()?;
        let staged_regions = self.regions();
        if matches!(op.edit, Edit::DeleteChunks) {
            self.delete_chunks(op, writer, &regions, &staged_regions, progress, &mut summary)?;
            summary.millis = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
            return Ok(summary);
        }
        if let Edit::SetObject { key, from, data } = &op.edit {
            self.set_object(op, *key, *from, data, writer, &regions, &staged_regions, &mut summary)?;
            summary.millis = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
            return Ok(summary);
        }
        if let Edit::Chunk(edits) = &op.edit {
            self.edit_chunk(op, edits, writer, &regions, &staged_regions, &mut summary)?;
            summary.millis = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
            return Ok(summary);
        }
        if let Edit::Prune { min_inhabited } = op.edit {
            self.prune(op, min_inhabited, writer, &regions, &staged_regions, progress, &mut summary)?;
            summary.millis = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
            return Ok(summary);
        }
        // A formula that looks at the world, or chooses its blocks, is worked out over it first.
        let mut chosen: HashMap<[i32; 3], BlockState> = HashMap::new();
        let worked_out;
        let op = match &op.region {
            Region::Formula(f, within)
                if f.asks() || f.numbered() && matches!(op.edit, Edit::Fill { .. }) =>
            {
                let (region, blocks) = self.formula_plan(op, f, within, &regions, progress)?;
                chosen = blocks;
                worked_out = Operation { region, ..op.clone() };
                &worked_out
            }
            _ => op,
        };
        let chosen = &chosen;
        let sel = op.selection;
        // A paste turns each state of the copy once.
        let pasted: Option<Pasted<'_>> = match &op.edit {
            Edit::Paste(paste) | Edit::Move { paste, .. } | Edit::Restore { paste, .. } => {
                if paste.clipboard.data_version() != self.world_version {
                    return Err(stage_error(format!(
                        "the copy comes from a world of data version {}, this world is {}; Cubit pastes between worlds of one game version",
                        paste.clipboard.data_version(),
                        self.world_version
                    )));
                }
                let states = paste.clipboard.palette().iter().map(|s| paste.transform.state(s)).collect();
                Some((paste, states, paste.clipboard.block_entities()))
            }
            Edit::Fill { .. }
            | Edit::Fluids(_)
            | Edit::Cut
            | Edit::Smooth { .. }
            | Edit::Terrain(_)
            | Edit::Overlay { .. }
            | Edit::Biome { .. }
            | Edit::Hollow { .. }
            | Edit::Deform(_)
            | Edit::Revolve { .. }
            | Edit::Naturalize
            | Edit::DeleteChunks
            | Edit::Prune { .. }
            | Edit::SetObject { .. }
            | Edit::Chunk(_)
            | Edit::Script(_)
            | Edit::RemoveEntities(_) => None,
        };
        // What a script made.
        let made = match &op.edit {
            Edit::Script(made) => Some(made),
            _ => None,
        };
        // A biome edit: what its chunks store for the biome, and which biomes it replaces.
        let biome_edit = match &op.edit {
            Edit::Biome { biome, only } => Some(self.biome_target(biome, only.as_deref())?),
            _ => None,
        };
        // Smoothing: each column's height before and after, worked out first.
        let smoothing = match &op.edit {
            Edit::Smooth { iterations, mask } => {
                Some(self.smooth_plan(op, *iterations, mask.as_ref(), &regions, progress)?)
            }
            _ => None,
        };
        // A terrain brush: what it sets, worked out across the whole region first, by chunk.
        let terrain = match &op.edit {
            Edit::Terrain(t) => Some(self.terrain_plan(op, t, &regions, progress)?),
            Edit::Deform(d) => {
                let asks = d.expr.asks();
                Some(match &d.copy {
                    Some(copy) => self.copied_plan(op, d, &copy.clipboard, &regions, progress)?,
                    None => self.taken_plan(op, &regions, progress, &|p, around, _| {
                        let seen = asks.then_some((around, self.world_version));
                        d.source(p, seen).map(|s| (s, Transform::IDENTITY))
                    })?,
                })
            }
            Edit::Revolve { turn, from } => {
                let turned = |q| Transform::new(crate::transform::Rotation::from_quarters(q), Mirror::None);
                Some(self.taken_plan(op, &regions, progress, &|p, _, solid| {
                    turn.sources(p).find(|(s, _)| from.contains(*s) && solid(*s)).map(|(s, q)| (s, turned(q)))
                })?)
            }
            _ => None,
        };
        // Hollowing: the blocks it replaces, found across the whole region first.
        let hollowed = match &op.edit {
            Edit::Hollow { thickness, .. } => Some(self.hollow_plan(op, *thickness, &regions, progress)?),
            _ => None,
        };
        // The masks of the edit and the global one, those that look into
        // other chunks matched over the box before anything is staged.
        let edit_mask = match &op.edit {
            Edit::Fill { mask: Some(m), .. } | Edit::Overlay { mask: Some(m), .. } => {
                Some(self.ready_mask(op, m, &regions, progress)?)
            }
            _ => None,
        };
        let global_mask = match &op.global_mask {
            Some(m) => Some(self.ready_mask(op, m, &regions, progress)?),
            None => None,
        };
        let air_state = BlockState::new("minecraft:air");
        // The entities a cut or a move takes away.
        let cleared: Option<&Region> = match &op.edit {
            Edit::Cut | Edit::Restore { .. } | Edit::RemoveEntities(_) => Some(&op.region),
            Edit::Move { from, .. } => Some(from),
            Edit::Script(made) if !made.removed.is_empty() => Some(&op.region),
            _ => None,
        };
        let clear_entities = cleared.is_some();
        // Which of the cleared region's entities go: all, but for a removal by kind.
        let taken = |e: &cubit_chunk::Entity<'_>| match &op.edit {
            Edit::RemoveEntities(filter) => filter.removes(e.nbt()),
            Edit::Script(made) => crate::objects::uuid_of(e.nbt()).is_some_and(|u| made.removed.contains(&u)),
            _ => true,
        };
        // A move reads only the chunks it comes from and goes to, not those
        // of the box between them.
        let moved: Option<(Selection, Selection)> = match &op.edit {
            Edit::Move { paste, from, .. } => from.bounds().map(|b| (b, paste_box(paste))),
            _ => None,
        };
        // An overlay looks for each column's surface no higher than the region's top.
        let region_top = op.region.bounds().map_or(sel.max[1], |b| b.max[1]);
        // Before 1.17 entities are kept in the block chunks; since, in their own.
        let entity_files = self.world_version >= ENTITY_FILES;
        // A paste's entities, placed, by the chunk their new position is in.
        let mut placed_entities: HashMap<(i32, i32), Vec<Compound>> = HashMap::new();
        // A restore keeps the UUIDs of the entities it replaces. Bedrock
        // saves give every placed entity an id of its own.
        let kept_uuids = match &op.edit {
            Edit::Restore { .. } if self.bedrock.is_none() => {
                self.uuids_in(op.dimension, &op.region, &regions)?
            }
            _ => HashSet::new(),
        };
        if let Some((paste, ..)) = &pasted {
            let clip = &paste.clipboard;
            for &at in &paste.at {
                let placer = Placer::new(clip.entities(), paste.transform, clip.size(), clip.origin(), at)
                    .keeping(&kept_uuids);
                for e in clip.entities() {
                    let placed = placer.place(e);
                    if let Some(p) = compound_position(&placed) {
                        #[allow(clippy::cast_possible_truncation)]
                        let key = ((p[0] / 16.0).floor() as i32, (p[2] / 16.0).floor() as i32);
                        placed_entities.entry(key).or_default().push(placed);
                    }
                }
            }
        }
        if let Some(made) = made {
            placed_entities.extend(made.added.iter().map(|(at, all)| (*at, all.clone())));
        }
        // A script's work lies in its own chunks, however far apart they are.
        let chunks: Vec<(i32, i32)> = match made {
            Some(made) => made.touched.clone(),
            None => sel.chunks().collect(),
        };
        progress.begin(chunks.len());
        let awaiting = AtomicU64::new(0);
        let absent: Mutex<BTreeMap<String, u64>> = Mutex::default();
        let outcomes = parallel(&chunks, progress, true, |&(cx, cz)| {
            let test = op.region.chunk_test(cx, cz);
            if test.is_empty() && !placed_entities.contains_key(&(cx, cz)) {
                return Ok(Outcome::Unchanged);
            }
            if let Edit::Restore { absent, .. } = &op.edit
                && absent.contains(&(cx, cz))
            {
                return Ok(Outcome::Unchanged);
            }
            if let Some((a, b)) = moved
                && !touches(a, cx, cz)
                && !touches(b, cx, cz)
                && !placed_entities.contains_key(&(cx, cz))
            {
                return Ok(Outcome::Unchanged);
            }
            let from_test = match &op.edit {
                Edit::Move { from, .. } => Some(from.chunk_test(cx, cz)),
                _ => None,
            };
            let Some(mut chunk) =
                self.current_chunk(op.dimension, cx, cz, &regions)?.filter(Chunk::is_finished)
            else {
                return Ok(Outcome::Ungenerated);
            };
            if made.is_none() && chunk.awaits_depths() && sel.min[1] < 0 && !test.is_empty() {
                awaiting.fetch_add(1, Ordering::Relaxed);
            }
            let smoothed = match &smoothing {
                Some(plan) => smooth_targets(&chunk, plan, cx, cz, &test, sel),
                None => Smoothed::default(),
            };
            let terrain_here = terrain.as_ref().and_then(|t| t.get(&(cx, cz)));
            // What naturalizing sets, kept here as the blocks below borrow it.
            let mut naturalized: Vec<([i32; 3], BlockState)> = Vec::new();
            // A fluid edit's blocks, each the block there with its water or lava changed.
            let mut fluid_blocks: Vec<([i32; 3], BlockState)> = Vec::new();
            let mut blocks: Vec<([i32; 3], &BlockState)> = Vec::new();
            let mut entities: Vec<Compound> = Vec::new();
            // Positions given block entity data where the block itself stays.
            let mut same_block: HashSet<[i32; 3]> = HashSet::new();
            for (at, data, same) in smoothed.data {
                entities.push(Clipboard::placed_entity(&data, at));
                if same {
                    same_block.insert(at);
                }
            }
            let x0 = sel.min[0].max(cx * 16);
            let x1 = sel.max[0].min(cx * 16 + 15);
            let z0 = sel.min[2].max(cz * 16);
            let z1 = sel.max[2].min(cz * 16 + 15);
            let air = BlockState::new("minecraft:air");
            let storage = chunk.biome_storage();
            // From 1.15 to 1.17 the game reads the overworld's biomes by
            // column, from each column's lowest cell, whatever the height,
            // and generates every column the same at all heights; a biome
            // edit there changes whole columns. The Nether and the End read
            // their cells by height, as every dimension does from 1.18.
            // So are those of a Bedrock chunk of before 1.18, one for each column.
            let flat = self.bedrock.is_some() && chunk.awaits_depths();
            let by_column = flat
                || storage == Some(cubit_chunk::BiomeStorage::Cells) && op.dimension == Dimension::Overworld;
            let column_layers: Vec<i32> = if flat {
                // Every height a biome is stored for: each block's, or a cell's in a chunk staged by Cubit 0.4.0.
                let step = if storage == Some(cubit_chunk::BiomeStorage::Blocks) { 1 } else { 4 };
                chunk
                    .sections()
                    .iter()
                    .flat_map(|s| (0..16).step_by(step).map(move |n| s.y * 16 + n))
                    .collect()
            } else {
                let layers =
                    chunk.legacy_biomes().map_or(0, |ids| i32::try_from(ids.len() / 16).unwrap_or(0));
                (0..layers).map(|n| n * 4).collect()
            };
            // What one biome covers: the block, the cell or the column.
            let biome_place = |at: [i32; 3]| {
                let place = storage.unwrap_or(cubit_chunk::BiomeStorage::Sections).place(at);
                if by_column { [place[0], 0, place[2]] } else { place }
            };
            let mut biome_cells: HashSet<[i32; 3]> = HashSet::new();
            let mut biome_changes = 0u64;
            // A restore's or paste's biomes by the name the source has them, and as this chunk's version calls them.
            let mut restored_biomes: HashMap<String, Option<String>> = HashMap::new();
            if let Some(made) = made {
                for (_, ([x, y, z], name)) in made.chunks.get(&(cx, cz)).into_iter().flat_map(|c| &c.biomes) {
                    let name = made.biome_names.get(*name as usize).map_or("", String::as_str);
                    let at = [local(*x), local(*z)];
                    let layers = by_column.then_some(column_layers.as_slice());
                    biome_changes += u64::from(set_biome(&mut chunk, at, *y, layers, name));
                }
            }
            // What is worked out beforehand by place needs no look at every block.
            let heights = if made.is_some() { 0..0 } else { sel.min[1]..sel.max[1] + 1 };
            for y in heights {
                if !holds_blocks(&chunk, y) {
                    continue;
                }
                for z in z0..=z1 {
                    for x in x0..=x1 {
                        if !test.contains([x, y, z]) {
                            continue;
                        }
                        match (&op.edit, &pasted) {
                            (Edit::Fill { pattern, .. }, _) => {
                                if let Some(mask) = &edit_mask {
                                    let current = chunk.block(local(x), y, local(z)).unwrap_or(&air);
                                    let current = seen_as(current, chunk.data_version(), self.world_version);
                                    if !mask.matches(&chunk, [x, y, z], &current) {
                                        continue;
                                    }
                                }
                                let block = chosen.get(&[x, y, z]).unwrap_or_else(|| pattern.pick([x, y, z]));
                                blocks.push(([x, y, z], block));
                            }
                            (
                                Edit::Paste(_) | Edit::Move { .. } | Edit::Restore { .. },
                                Some((paste, states, copied)),
                            ) => {
                                // The copy's biomes, each cell from the first of its positions that has one.
                                if paste.biomes
                                    && !biome_cells.contains(&biome_place([x, y, z]))
                                    && let Some(source) = pasted_source(paste, [x, y, z])
                                    && let Some(name) = paste.clipboard.biome(source)
                                {
                                    biome_cells.insert(biome_place([x, y, z]));
                                    if !restored_biomes.contains_key(name) {
                                        let here = self.check_biome(name).ok().and_then(|()| {
                                            same_biome(name, self.world_version, chunk.data_version())
                                        });
                                        restored_biomes.insert(name.to_owned(), here);
                                    }
                                    if let Some(Some(name)) = restored_biomes.get(name) {
                                        let layers = by_column.then_some(column_layers.as_slice());
                                        let set =
                                            set_biome(&mut chunk, [local(x), local(z)], y, layers, name);
                                        biome_changes += u64::from(set);
                                    }
                                }
                                let Some((state, source)) = pasted_block(paste, states, [x, y, z]) else {
                                    // What a move leaves behind.
                                    if let (Edit::Move { leave, .. }, Some(from)) = (&op.edit, &from_test)
                                        && from.contains([x, y, z])
                                    {
                                        blocks.push(([x, y, z], leave.pick([x, y, z])));
                                    }
                                    continue;
                                };
                                blocks.push(([x, y, z], state));
                                // A restore takes the biomes too, each cell once.
                                if let Edit::Restore { biomes: Some(source), .. } = &op.edit
                                    && let Some(from) = source.0.get(&(cx, cz))
                                {
                                    let key = biome_place([x, y, z]);
                                    if biome_cells.insert(key) {
                                        let (lx, lz) = (local(x), local(z));
                                        let read_at = if by_column { 0 } else { y };
                                        let was = biome_of(from, [x, read_at, z]).and_then(|name| {
                                            restored_biomes
                                                .entry(name)
                                                .or_insert_with_key(|name| {
                                                    same_biome(
                                                        name,
                                                        from.data_version(),
                                                        chunk.data_version(),
                                                    )
                                                })
                                                .clone()
                                        });
                                        if let Some(name) = was {
                                            let layers = by_column.then_some(column_layers.as_slice());
                                            let set = set_biome(&mut chunk, [lx, lz], y, layers, &name);
                                            biome_changes += u64::from(set);
                                        }
                                    }
                                }
                                if let Some(data) = copied.get(&source) {
                                    entities.push(Clipboard::placed_entity(
                                        &data_as(data, self.world_version, chunk.data_version()),
                                        [x, y, z],
                                    ));
                                    let state = stored_as(state, self.world_version, chunk.data_version());
                                    let stored = cubit_registry::for_storage(&state, chunk.data_version());
                                    if chunk.block(local(x), y, local(z)) == Some(&stored) {
                                        same_block.insert([x, y, z]);
                                    }
                                }
                            }
                            (Edit::Paste(_) | Edit::Move { .. } | Edit::Restore { .. }, None) => {}
                            (Edit::Cut, _) => blocks.push(([x, y, z], &air_state)),
                            // Smoothing and overlays work column by column, below.
                            (
                                Edit::Smooth { .. }
                                | Edit::Terrain(_)
                                | Edit::Deform(_)
                                | Edit::Revolve { .. }
                                | Edit::Overlay { .. }
                                | Edit::Naturalize
                                | Edit::DeleteChunks
                                | Edit::Prune { .. }
                                | Edit::SetObject { .. }
                                | Edit::Chunk(_)
                                | Edit::Script(_)
                                | Edit::RemoveEntities(_),
                                _,
                            ) => {}
                            (Edit::Fluids(fluids), _) => {
                                let current = chunk.block(local(x), y, local(z)).unwrap_or(&air);
                                let current = seen_as(current, chunk.data_version(), self.world_version);
                                if let Some(next) = fluids.apply(&current) {
                                    fluid_blocks.push(([x, y, z], next));
                                }
                            }
                            (Edit::Hollow { pattern, .. }, _) => {
                                if hollowed.as_ref().is_some_and(|g| g.get([x, y, z])) {
                                    blocks.push(([x, y, z], pattern.pick([x, y, z])));
                                }
                            }
                            (Edit::Biome { .. }, _) => {
                                // Each cell (or column) once, from the first of its blocks the region holds.
                                let Some(target) = &biome_edit else { continue };
                                let key = biome_place([x, y, z]);
                                if !biome_cells.insert(key) {
                                    continue;
                                }
                                let (lx, lz) = (local(x), local(z));
                                // A column's biome is the one the game reads: its lowest cell's.
                                let read_at = if by_column { 0 } else { y };
                                if let Some(only) = &target.only {
                                    let now = match chunk.stored_biome(lx, read_at, lz) {
                                        Some(cubit_chunk::StoredBiome::Name(n)) => Some(n.to_owned()),
                                        Some(cubit_chunk::StoredBiome::Id(id)) => {
                                            cubit_registry::biomes(chunk.data_version())
                                                .name_of(id)
                                                .map(str::to_owned)
                                        }
                                        None => None,
                                    };
                                    if !now.is_some_and(|n| only.contains(&n)) {
                                        continue;
                                    }
                                }
                                let layers = by_column.then_some(column_layers.as_slice());
                                let set = set_biome(&mut chunk, [lx, lz], y, layers, &target.name);
                                biome_changes += u64::from(set);
                            }
                        }
                    }
                }
            }
            blocks.extend(smoothed.blocks.iter().map(|(p, s)| (*p, s)));
            if let Some(planned) = terrain_here {
                for (at, data, same) in &planned.data {
                    let data = data_as(data, self.world_version, chunk.data_version());
                    entities.push(Clipboard::placed_entity(&data, *at));
                    if *same {
                        same_block.insert(*at);
                    }
                }
                blocks.extend(planned.blocks.iter().map(|(p, s)| (*p, s)));
            }
            if let Some(made) = made {
                for (at, (data, same)) in made.chunks.get(&(cx, cz)).into_iter().flat_map(|c| &c.data) {
                    let data = data_as(data, self.world_version, chunk.data_version());
                    entities.push(Clipboard::placed_entity(&data, *at));
                    if *same {
                        same_block.insert(*at);
                    }
                }
                blocks.extend(made.blocks((cx, cz)));
            }
            if let Edit::Overlay { pattern, layers, .. } = &op.edit {
                for z in z0..=z1 {
                    for x in x0..=x1 {
                        let surface = (sel.min[1]..=region_top).rev().find_map(|y| {
                            if !test.contains([x, y, z]) {
                                return None;
                            }
                            let block = chunk.block(local(x), y, local(z)).unwrap_or(&air);
                            (!is_air(block)).then_some((y, block))
                        });
                        let Some((h, block)) = surface else { continue };
                        if edit_mask.as_ref().is_some_and(|m| {
                            !m.matches(
                                &chunk,
                                [x, h, z],
                                &seen_as(block, chunk.data_version(), self.world_version),
                            )
                        }) {
                            continue;
                        }
                        for k in 1..=i32::try_from(*layers).unwrap_or(1) {
                            let y = h + k;
                            if holds_blocks(&chunk, y) {
                                blocks.push(([x, y, z], pattern.pick([x, y, z])));
                            }
                        }
                    }
                }
            }
            blocks.extend(fluid_blocks.iter().map(|(p, s)| (*p, s)));
            if matches!(op.edit, Edit::Naturalize) {
                for z in z0..=z1 {
                    for x in x0..=x1 {
                        naturalize_column(&chunk, &test, [x, z], sel.min[1], region_top, &mut naturalized);
                    }
                }
                blocks.extend(naturalized.iter().map(|(p, s)| (*p, s)));
            }
            // The global mask: blocks only where it matches, and block entity data only with them.
            if let Some(global) = &global_mask {
                let mut held: HashSet<[i32; 3]> = HashSet::new();
                blocks.retain(|(p, _)| {
                    let keep = block_of(&chunk, *p, self.world_version)
                        .is_some_and(|b| global.matches(&chunk, *p, &b));
                    if !keep {
                        held.insert(*p);
                    }
                    keep
                });
                if !held.is_empty() {
                    entities.retain(|e| !entity_position(e).is_some_and(|p| held.contains(&p)));
                }
            }
            let before: Vec<Compound> = chunk.block_entities().map(|b| b.nbt().clone()).collect();
            // Written in the form of the version that saved the chunk: the game upgrades all of it
            // together when it loads the chunk, and reads what is newer than it wrongly.
            let stored: HashMap<&BlockState, BlockState> = if chunk.data_version() == self.world_version {
                HashMap::new()
            } else {
                let states: HashSet<&BlockState> = blocks.iter().map(|(_, s)| *s).collect();
                let as_saved = |s| stored_as(s, self.world_version, chunk.data_version()).into_owned();
                states.into_iter().map(|s| (s, as_saved(s))).collect()
            };
            for (_, s) in &mut blocks {
                if let Some(own) = stored.get(*s) {
                    *s = own;
                }
            }
            if let Some(era) = self.era {
                let mut known: HashMap<&BlockState, bool> = HashMap::new();
                let mut left: BTreeMap<String, u64> = BTreeMap::new();
                let mut without: HashSet<[i32; 3]> = HashSet::new();
                blocks.retain(|(p, s)| {
                    let has = *known.entry(s).or_insert_with(|| era.number(s).is_some());
                    if !has {
                        *left.entry(s.name.to_string()).or_default() += 1;
                        without.insert(*p);
                    }
                    has
                });
                // Nor what such a block holds, which would be the data of what stays there.
                entities.retain(|e| !entity_position(e).is_some_and(|p| without.contains(&p)));
                let mut report = cubit_datafix::Report::default();
                for e in &entities {
                    era.losses(e, false, &mut report);
                }
                for e in placed_entities.get(&(cx, cz)).into_iter().flatten() {
                    era.losses(e, true, &mut report);
                }
                let mut absent = absent.lock().unwrap_or_else(PoisonError::into_inner);
                for (name, n) in left.into_iter().chain(report.lost) {
                    *absent.entry(name).or_default() += n;
                }
            }
            let placed = place_in_chunk(&mut chunk, blocks)?;
            // A pasted block entity's data replaces what the block has; one
            // that differs counts as a change even where the block does not.
            let mut data_changed = 0u64;
            let current: HashMap<[i32; 3], &Compound> =
                chunk.block_entities().filter_map(|b| Some((b.position()?, b.nbt()))).collect();
            let fresh: Vec<Compound> = entities
                .into_iter()
                .filter(|e| {
                    let position = entity_position(e);
                    let same = position.and_then(|p| current.get(&p)).is_some_and(|c| *c == e);
                    if !same && position.is_some_and(|p| same_block.contains(&p)) {
                        data_changed += 1;
                    }
                    !same
                })
                .collect();
            drop(current);
            if !fresh.is_empty() {
                chunk.put_block_entities(fresh).map_err(|e| stage_error(e.to_string()))?;
            }
            let mut entity_changes = 0u64;
            {
                let error = |e: cubit_chunk::ChunkError| stage_error(e.to_string());
                // Also in a world of 1.17 on: a chunk the game has not upgraded keeps its entities itself.
                if let Some(region) = cleared {
                    entity_changes +=
                        chunk.remove_entities(|e| in_region(e, region) && taken(e)).map_err(error)? as u64;
                }
                if !entity_files && let Some(list) = placed_entities.get(&(cx, cz)) {
                    let own = chunk.data_version();
                    let list: Vec<Compound> =
                        list.iter().map(|e| entity_as(e, self.world_version, own)).collect();
                    chunk.push_entities(list.clone()).map_err(error)?;
                    entity_changes += list.len() as u64;
                }
            }
            if placed.changed == 0 && data_changed == 0 && entity_changes == 0 && biome_changes == 0 {
                return Ok(Outcome::Unchanged);
            }
            let (lost, gained) = data_change(before, &chunk);
            self.stage_chunk(writer, op.dimension, &chunk, &regions, &staged_regions)?;
            Ok(Outcome::Changed {
                blocks: placed.changed as u64 + data_changed,
                entities: entity_changes,
                biomes: biome_changes,
                lost,
                gained,
                outside: placed.outside,
            })
        })?;
        summary.awaiting = awaiting.into_inner();
        summary.ungenerated = made.map_or(0, |m| m.ungenerated);
        summary.absent = absent.into_inner().unwrap_or_else(PoisonError::into_inner);
        let mut changed: BTreeSet<(i32, i32)> = BTreeSet::new();
        let mut generated: HashSet<(i32, i32)> = HashSet::new();
        let mut neighbours: BTreeMap<(i32, i32), Vec<[i32; 3]>> = BTreeMap::new();
        // Block entity data that left a chunk, and data that arrived in one:
        // what left and arrived nowhere else is removed.
        let (mut lost, mut gained): (Vec<Compound>, Vec<Compound>) = (Vec::new(), Vec::new());
        for (&(cx, cz), outcome) in chunks.iter().zip(outcomes) {
            if !matches!(outcome, Outcome::Ungenerated) {
                generated.insert((cx, cz));
            }
            match outcome {
                // A script's are told with it: it looks at chunks beside those it changes.
                Outcome::Ungenerated => summary.ungenerated += u64::from(made.is_none()),
                Outcome::Unchanged => {}
                Outcome::Changed { blocks, entities, biomes, lost: l, gained: g, outside } => {
                    summary.blocks += blocks;
                    summary.entities += entities;
                    summary.biomes += biomes;
                    lost.extend(l);
                    gained.extend(g);
                    changed.insert((cx, cz));
                    for p in outside {
                        neighbours.entry((p[0].div_euclid(16), p[2].div_euclid(16))).or_default().push(p);
                    }
                }
            }
        }
        for id in unmatched(lost, gained) {
            *summary.removed.entry(id).or_default() += 1;
        }
        // Neighbours across chunk borders, in a second pass so that a chunk
        // changed above gets its requests on top of its new state. Each
        // chunk's requests are in the order the first pass made them.
        let neighbours: Vec<(ChunkPos, Vec<[i32; 3]>)> = neighbours.into_iter().collect();
        let fitted = parallel(&neighbours, progress, false, |((cx, cz), positions)| {
            // A chunk changed above is read in its new, staged state; during a
            // preview in its old one, which is the same chunk, counted once.
            let Some(mut chunk) = self.neighbour(op.dimension, *cx, *cz, &regions)? else {
                return Ok(false);
            };
            let added = chunk
                .request_shape_updates(positions.iter().copied())
                .map_err(|e| stage_error(e.to_string()))?;
            if added == 0 {
                return Ok(false);
            }
            self.stage_chunk(writer, op.dimension, &chunk, &regions, &staged_regions)?;
            Ok(true)
        })?;
        for ((key, _), fitted) in neighbours.iter().zip(fitted) {
            if fitted {
                changed.insert(*key);
            }
        }
        // Since 1.17 entities change in their own chunks, after the blocks;
        // only where the game has generated the block chunk.
        if entity_files && (clear_entities || !placed_entities.is_empty()) {
            let mut keys: BTreeSet<(i32, i32)> = placed_entities.keys().copied().collect();
            if clear_entities {
                keys.extend(chunks.iter().copied());
            }
            let absent = match &op.edit {
                Edit::Restore { absent, .. } => Some(absent),
                _ => None,
            };
            let keys: Vec<(i32, i32)> = keys
                .into_iter()
                .filter(|k| generated.contains(k) && !absent.is_some_and(|a| a.contains(k)))
                .collect();
            let counts = parallel(&keys, progress, false, |&(cx, cz)| {
                let adding = placed_entities.get(&(cx, cz));
                let existing = self.current_entities(op.dimension, cx, cz, &regions)?;
                if existing.is_none() && adding.is_none() {
                    return Ok(0u64);
                }
                let mut entities = existing.unwrap_or_else(|| EntityChunk::empty(self.world_version, cx, cz));
                let mut n = 0u64;
                if let Some(region) = cleared {
                    n += entities.remove_entities(|e| in_region(e, region) && taken(e)) as u64;
                }
                if let Some(list) = adding {
                    let own = entities.data_version();
                    let list: Vec<Compound> =
                        list.iter().map(|e| entity_as(e, self.world_version, own)).collect();
                    entities.push_entities(list.clone()).map_err(|e| stage_error(e.to_string()))?;
                    n += list.len() as u64;
                }
                if n > 0
                    && let Some(writer) = writer
                {
                    self.stage_entities(writer, op.dimension, &entities, &regions, &staged_regions)?;
                }
                Ok(n)
            })?;
            for (key, n) in keys.iter().zip(counts) {
                if n > 0 {
                    summary.entities += n;
                    changed.insert(*key);
                }
            }
        }
        summary.chunks = changed.len() as u64;
        summary.millis = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        Ok(summary)
    }

    /// What a biome edit writes into this world's chunks, and the biomes it
    /// replaces. Refuses a biome the world's version does not have: a world
    /// before 1.18 stores numbers, so only the version's own biomes have
    /// one; since 1.18 a data pack may add biomes under its own namespace.
    fn biome_target(&self, biome: &str, only: Option<&[String]>) -> Result<BiomeTarget> {
        let table = cubit_registry::biomes(self.world_version);
        let refuse = |b: &str| stage_error(format!("{b} is not a biome of this world's game version"));
        let known = if table.numeric() {
            table.id_of(biome).is_some_and(|b| self.era.is_none_or(|era| era.has_biome(b)))
        } else {
            table.knows(biome) || !biome.starts_with("minecraft:")
        };
        if !known {
            return Err(refuse(biome));
        }
        Ok(BiomeTarget { name: biome.to_owned(), only: only.map(|o| o.iter().cloned().collect()) })
    }

    /// Why a biome cannot be set in this world.
    pub(crate) fn check_biome(&self, biome: &str) -> Result<()> {
        if self.bedrock.is_some() && cubit_registry::bedrock::bedrock_biome(biome).is_none() {
            return Err(stage_error(format!("Bedrock has no biome {biome}")));
        }
        self.biome_target(biome, None).map(|_| ())
    }

    /// Every chunk the world keeps, by dimension and region file.
    pub(crate) fn finished_regions(&self) -> Result<Vec<(Dimension, Vec<RegionChunks>)>> {
        let cache = self.cache()?;
        Dimension::ALL
            .into_iter()
            .map(|d| Ok((d, cache.chunk_positions(self.layout.root(), &self.layout.region_folder(d), d)?)))
            .collect()
    }

    /// The chunk as the stage has it now: staged, else from the world;
    /// `None` when the game has not generated it.
    pub(crate) fn current_chunk(
        &self,
        dimension: Dimension,
        cx: i32,
        cz: i32,
        regions: &RegionCache,
    ) -> Result<Option<Chunk>> {
        if self.is_gone(Area::blocks(dimension), cx, cz) {
            return Ok(None);
        }
        let nbt = match self.staged_chunk(dimension, cx, cz)? {
            Some(nbt) => nbt,
            None => match regions.world_chunk(
                self.layout.root(),
                &self.layout.region_folder(dimension),
                cx,
                cz,
            )? {
                Some(nbt) => nbt,
                None => return Ok(None),
            },
        };
        let chunk = decode(&nbt, cx, cz)?;
        Ok(Some(if self.era.is_some() { chunk.for_staging() } else { chunk }))
    }

    /// A chunk beside a changed one, to be asked to fit its border blocks.
    /// `None` for one the game has not finished making, for one from before 1.13,
    /// which the game fits to its neighbours as it upgrades it, and in a world
    /// from before 1.13, where no block stores what is beside it.
    fn neighbour(
        &self,
        dimension: Dimension,
        cx: i32,
        cz: i32,
        regions: &RegionCache,
    ) -> Result<Option<Chunk>> {
        if self.era.is_some() {
            return Ok(None);
        }
        Ok(self.current_chunk(dimension, cx, cz, regions)?.filter(|c| !c.is_read_only() && c.is_finished()))
    }

    /// A mask made ready for an operation's pass ([`ReadyMask`]): one that
    /// looks into other chunks is matched at every position of the
    /// operation's box now, as the stage has them before the operation.
    fn ready_mask<'m>(
        &self,
        op: &Operation,
        mask: &'m Mask,
        regions: &RegionCache,
        progress: &Progress,
    ) -> Result<ReadyMask<'m>> {
        if mask.reach() == 0 {
            return Ok(ReadyMask { mask, version: self.world_version, planned: None });
        }
        let sel = op.selection;
        let chunks: Vec<(i32, i32)> =
            sel.chunks().filter(|&(cx, cz)| !op.region.chunk_test(cx, cz).is_empty()).collect();
        let planned = parallel(&chunks, progress, false, |&(cx, cz)| {
            let Some(chunk) = self.current_chunk(op.dimension, cx, cz, regions)? else { return Ok(None) };
            let Some((bottom, top)) = chunk_heights(&chunk) else { return Ok(None) };
            let min = [sel.min[0].max(cx * 16), sel.min[1].max(bottom), sel.min[2].max(cz * 16)];
            let max = [sel.max[0].min(cx * 16 + 15), sel.max[1].min(top), sel.max[2].min(cz * 16 + 15)];
            if (0..3).any(|i| min[i] > max[i]) {
                return Ok(None);
            }
            let size = [max[0] - min[0] + 1, max[1] - min[1] + 1, max[2] - min[2] + 1];
            let count = usize::try_from(size[0] * size[1] * size[2]).unwrap_or(0);
            let mut bits = MaskBits { min, size, bits: vec![0u64; count.div_ceil(64)] };
            let view = Near::reading(self, op.dimension, regions, &chunk);
            for y in min[1]..=max[1] {
                for z in min[2]..=max[2] {
                    for x in min[0]..=max[0] {
                        let at = [x, y, z];
                        if block_of(&chunk, at, self.world_version)
                            .is_some_and(|b| mask.matches_at(&view, at, &b))
                            && let Some(i) = bits.index(at)
                        {
                            bits.bits[i / 64] |= 1 << (i % 64);
                        }
                    }
                }
            }
            Ok(Some(((cx, cz), bits)))
        })?;
        Ok(ReadyMask {
            mask,
            version: self.world_version,
            planned: Some(planned.into_iter().flatten().collect()),
        })
    }

    /// Each column of a smoothing's region with ground: its height now and
    /// after smoothing. The height is the highest block in the region that
    /// is not air (and matches the mask when there is one); each pass sets
    /// a column to the average of the columns within two blocks, weighted
    /// by a Gaussian of width one block, as WorldEdit's smoothing does.
    fn smooth_plan(
        &self,
        op: &Operation,
        iterations: u32,
        mask: Option<&Mask>,
        regions: &RegionCache,
        progress: &Progress,
    ) -> Result<HashMap<(i32, i32), (i32, i32)>> {
        let sel = op.selection;
        let chunks: Vec<(i32, i32)> = sel.chunks().collect();
        let air = BlockState::new("minecraft:air");
        let found = parallel(&chunks, progress, false, |&(cx, cz)| {
            let test = op.region.chunk_test(cx, cz);
            let mut out = Vec::new();
            if test.is_empty() {
                return Ok(out);
            }
            let Some(chunk) = self.current_chunk(op.dimension, cx, cz, regions)? else { return Ok(out) };
            let view = Near::reading(self, op.dimension, regions, &chunk);
            for z in sel.min[2].max(cz * 16)..=sel.max[2].min(cz * 16 + 15) {
                for x in sel.min[0].max(cx * 16)..=sel.max[0].min(cx * 16 + 15) {
                    let ground = (sel.min[1]..=sel.max[1]).rev().find(|&y| {
                        if !test.contains([x, y, z]) {
                            return false;
                        }
                        let block = chunk.block(local(x), y, local(z)).unwrap_or(&air);
                        if is_air(block) {
                            return false;
                        }
                        mask.is_none_or(|m| {
                            m.matches_at(
                                &view,
                                [x, y, z],
                                &seen_as(block, chunk.data_version(), self.world_version),
                            )
                        })
                    });
                    if let Some(h) = ground {
                        out.push(((x, z), h));
                    }
                }
            }
            Ok(out)
        })?;
        let old: HashMap<(i32, i32), i32> = found.into_iter().flatten().collect();
        let mut heights: HashMap<(i32, i32), f64> = old.iter().map(|(&k, &h)| (k, f64::from(h))).collect();
        for _ in 0..iterations {
            let next: HashMap<(i32, i32), f64> = heights
                .keys()
                .map(|&(x, z)| {
                    let (mut sum, mut weight) = (0.0, 0.0);
                    for dz in -2..=2 {
                        for dx in -2..=2 {
                            if let Some(h) = heights.get(&(x + dx, z + dz)) {
                                let w = (-f64::from(dx * dx + dz * dz) / 2.0).exp();
                                sum += h * w;
                                weight += w;
                            }
                        }
                    }
                    ((x, z), sum / weight)
                })
                .collect();
            heights = next;
        }
        Ok(old
            .into_iter()
            .map(|(k, h)| {
                #[allow(clippy::cast_possible_truncation)]
                let new = (heights[&k].round() as i32).clamp(sel.min[1], sel.max[1]);
                (k, (h, new))
            })
            .collect())
    }

    /// The blocks hollowing replaces: what is solid in the region read
    /// chunk by chunk, then [`crate::hollow::interior`] over the whole of it.
    /// What a terrain brush sets, by chunk: the box around the region read
    /// (one block more on every side, for neighbours and what lies below
    /// and above), then [`crate::terrain::plan`] on it. A chunk the game has
    /// not made is left out: its blocks count as air and are not set.
    fn terrain_plan(
        &self,
        op: &Operation,
        terrain: &crate::terrain::Terrain,
        regions: &RegionCache,
        progress: &Progress,
    ) -> Result<HashMap<(i32, i32), crate::terrain::Planned>> {
        use crate::terrain::{Blocks, TERRAIN_MAX};
        let sel = op.selection;
        let min = [sel.min[0] - 1, sel.min[1] - 1, sel.min[2] - 1];
        let max = [sel.max[0] + 1, sel.max[1] + 1, sel.max[2] + 1];
        let volume: u64 = (0..3).map(|a| u64::from((max[a] - min[a] + 1).unsigned_abs())).product();
        if volume > TERRAIN_MAX {
            return Err(stage_error(format!(
                "the area and the blocks around it come to {volume}; terrain actions work on at most {TERRAIN_MAX} blocks at once"
            )));
        }
        let wide = Selection { min, max };
        let chunks: Vec<(i32, i32)> = wide.chunks().collect();
        let keep_data = terrain.moves_data();
        // Each chunk's part of the box: its states, which the region holds, its blocks' data.
        type Part = (Vec<([i32; 3], BlockState, bool)>, Vec<([i32; 3], Compound)>);
        let parts: Vec<Part> = parallel(&chunks, progress, false, |&(cx, cz)| {
            let Some(chunk) = self.current_chunk(op.dimension, cx, cz, regions)? else {
                return Ok((Vec::new(), Vec::new()));
            };
            let within = match terrain {
                crate::terrain::Terrain::Forest(f) => &f.ground,
                crate::terrain::Terrain::Features(f) => &f.ground,
                _ => &op.region,
            };
            let test = within.chunk_test(cx, cz);
            let air = BlockState::new("minecraft:air");
            let mut cells = Vec::new();
            for y in min[1]..=max[1] {
                if !holds_blocks(&chunk, y) {
                    continue;
                }
                for z in min[2].max(cz * 16)..=max[2].min(cz * 16 + 15) {
                    for x in min[0].max(cx * 16)..=max[0].min(cx * 16 + 15) {
                        // A section the chunk does not store holds air, as the game reads it.
                        let state =
                            chunk.block(local(x), y, local(z)).cloned().unwrap_or_else(|| air.clone());
                        let state = if chunk.data_version() == self.world_version {
                            state
                        } else {
                            seen_as(&state, chunk.data_version(), self.world_version).into_owned()
                        };
                        cells.push(([x, y, z], state, test.contains([x, y, z])));
                    }
                }
            }
            let data = if keep_data {
                chunk
                    .block_entities()
                    .filter_map(|b| seen_data(&b, &chunk, self.world_version))
                    .filter(|(p, _)| (0..3).all(|a| (min[a]..=max[a]).contains(&p[a])))
                    .collect()
            } else {
                Vec::new()
            };
            Ok((cells, data))
        })?;
        let mut blocks = Blocks::new(min, max, self.world_version);
        for (cells, data) in parts {
            for (p, state, inside) in cells {
                let s = blocks.intern(&state);
                if let Some(i) = blocks.slot(p) {
                    blocks.states[i] = s;
                    blocks.inside[i] = inside;
                    blocks.known[i] = true;
                }
            }
            blocks.data.extend(data);
        }
        let planned = crate::terrain::plan(terrain, &mut blocks);
        let mut by_chunk: HashMap<(i32, i32), crate::terrain::Planned> = HashMap::new();
        for (p, s) in planned.blocks {
            by_chunk.entry((p[0].div_euclid(16), p[2].div_euclid(16))).or_default().blocks.push((p, s));
        }
        for (p, d, same) in planned.data {
            by_chunk.entry((p[0].div_euclid(16), p[2].div_euclid(16))).or_default().data.push((p, d, same));
        }
        Ok(by_chunk)
    }

    /// What an edit sets whose blocks each come from elsewhere, by chunk:
    /// `from` names for a block of the region the one it is taken from and
    /// how that is turned, asking whether a block is there and not air.
    /// Everything is read before anything is staged.
    fn taken_plan(
        &self,
        op: &Operation,
        regions: &RegionCache,
        progress: &Progress,
        from: &TakenFrom<'_>,
    ) -> Result<HashMap<(i32, i32), crate::terrain::Planned>> {
        /// A chunk blocks are taken from, with its blocks' data by position.
        struct Source {
            chunk: Chunk,
            heights: Option<(i32, i32)>,
            data: HashMap<[i32; 3], Compound>,
        }
        /// `None` where the game has not generated the chunk.
        type Found = Option<Arc<Source>>;
        let sel = op.selection;
        Self::within_reach(sel)?;
        // A source may lie anywhere: chunks are read as they are asked for and kept for the others.
        let read: Mutex<HashMap<(i32, i32), Found>> = Mutex::new(HashMap::new());
        let failed: Mutex<Option<Error>> = Mutex::new(None);
        let source = |p: [i32; 3]| -> Found {
            let key = (p[0].div_euclid(16), p[2].div_euclid(16));
            if let Some(found) = read.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&key) {
                return found.clone();
            }
            let made = match self.current_chunk(op.dimension, key.0, key.1, regions) {
                Ok(chunk) => chunk.map(|chunk| {
                    let data = chunk
                        .block_entities()
                        .filter_map(|b| seen_data(&b, &chunk, self.world_version))
                        .collect();
                    Arc::new(Source { heights: chunk_heights(&chunk), data, chunk })
                }),
                Err(e) => {
                    *failed.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(e);
                    None
                }
            };
            read.lock().unwrap_or_else(std::sync::PoisonError::into_inner).entry(key).or_insert(made).clone()
        };
        let air = BlockState::new("minecraft:air");
        let chunks: Vec<(i32, i32)> = sel.chunks().collect();
        let plans = parallel(&chunks, progress, false, |&(cx, cz)| {
            let test = op.region.chunk_test(cx, cz);
            let mut planned = crate::terrain::Planned::default();
            if test.is_empty() {
                return Ok(((cx, cz), planned));
            }
            let Some(here) = source([cx * 16, 0, cz * 16]) else { return Ok(((cx, cz), planned)) };
            // The last chunk taken from: neighbours mostly come from the same one.
            let last: std::cell::RefCell<Option<((i32, i32), Found)>> = std::cell::RefCell::new(None);
            let chunk_of = |p: [i32; 3]| {
                let key = (p[0].div_euclid(16), p[2].div_euclid(16));
                if let Some((k, s)) = &*last.borrow()
                    && *k == key
                {
                    return s.clone();
                }
                let s = source(p);
                *last.borrow_mut() = Some((key, s.clone()));
                s
            };
            let block_at = |s: &Source, p: [i32; 3]| {
                let inside = s.heights.is_some_and(|(lo, hi)| (lo..=hi).contains(&p[1]));
                let block = inside.then(|| s.chunk.block(local(p[0]), p[1], local(p[2]))).flatten();
                block.cloned().unwrap_or_else(|| air.clone())
            };
            let solid = |p: [i32; 3]| chunk_of(p).is_some_and(|s| !is_air(&block_at(&s, p)));
            let version = here.chunk.data_version();
            let near = Near::reading(self, op.dimension, regions, &here.chunk);
            for y in sel.min[1]..=sel.max[1] {
                if progress.is_cancelled() {
                    return Err(Error::Cancelled);
                }
                if !holds_blocks(&here.chunk, y) {
                    continue;
                }
                for z in sel.min[2].max(cz * 16)..=sel.max[2].min(cz * 16 + 15) {
                    for x in sel.min[0].max(cx * 16)..=sel.max[0].min(cx * 16 + 15) {
                        let p = [x, y, z];
                        if !test.contains(p) {
                            continue;
                        }
                        let Some((at, turn)) = from(p, &near, &solid).filter(|(at, _)| *at != p) else {
                            continue;
                        };
                        let Some(there) = chunk_of(at) else { continue };
                        let block = block_at(&there, at);
                        let full = seen_as(&block, there.chunk.data_version(), self.world_version);
                        let state = if turn.is_identity() { full.into_owned() } else { turn.state(&full) };
                        let now = block_at(&here, p);
                        let same = *seen_as(&now, version, self.world_version) == state;
                        let data = there.data.get(&at);
                        if same && data.is_none() {
                            continue;
                        }
                        if let Some(data) = data {
                            planned.data.push((p, data.clone(), same));
                        }
                        if !same {
                            planned.blocks.push((p, state));
                        }
                    }
                }
            }
            Ok(((cx, cz), planned))
        })?;
        match failed.into_inner().unwrap_or_else(std::sync::PoisonError::into_inner) {
            Some(e) => Err(e),
            None => Ok(plans.into_iter().collect()),
        }
    }

    /// Refuses more blocks than are worked on at once.
    fn within_reach(sel: Selection) -> Result<()> {
        let volume: u64 = (0..3).map(|a| u64::from((sel.max[a] - sel.min[a] + 1).unsigned_abs())).product();
        if volume > TAKEN_MAX {
            return Err(stage_error(format!(
                "this reaches {volume} blocks; at most {TAKEN_MAX} are worked on at once"
            )));
        }
        Ok(())
    }

    /// The blocks a formula takes of a region in the world as it is before
    /// the operation, and for a fill those it sets instead of the pattern's.
    fn formula_plan(
        &self,
        op: &Operation,
        formula: &crate::formula::Formula,
        within: &Region,
        regions: &RegionCache,
        progress: &Progress,
    ) -> Result<(Region, HashMap<[i32; 3], BlockState>)> {
        let sel = op.selection;
        Self::within_reach(sel)?;
        let default = |p: [i32; 3]| match &op.edit {
            Edit::Fill { pattern, .. } => {
                Some(cubit_registry::complete(pattern.pick(p), self.world_version).into_owned())
            }
            _ => None,
        };
        let chunks: Vec<(i32, i32)> = sel.chunks().collect();
        let found = parallel(&chunks, progress, false, |&(cx, cz)| {
            let test = within.chunk_test(cx, cz);
            let mut out: Vec<([i32; 3], Option<BlockState>)> = Vec::new();
            if test.is_empty() {
                return Ok(out);
            }
            let Some(chunk) = self.current_chunk(op.dimension, cx, cz, regions)? else { return Ok(out) };
            let near = Near::reading(self, op.dimension, regions, &chunk);
            for y in sel.min[1]..=sel.max[1] {
                if progress.is_cancelled() {
                    return Err(Error::Cancelled);
                }
                for z in sel.min[2].max(cz * 16)..=sel.max[2].min(cz * 16 + 15) {
                    for x in sel.min[0].max(cx * 16)..=sel.max[0].min(cx * 16 + 15) {
                        let p = [x, y, z];
                        if test.contains(p)
                            && let Some(made) = formula.made(p, &near, self.world_version, &default)
                        {
                            out.push((p, made));
                        }
                    }
                }
            }
            Ok(out)
        })?;
        let mut held = HashSet::new();
        let mut chosen = HashMap::new();
        for (p, made) in found.into_iter().flatten() {
            held.insert(p);
            if let Some(block) = made {
                chosen.insert(p, block);
            }
        }
        Ok((Region::Blocks(Arc::new(held)), chosen))
    }

    /// What a deformation of a copy sets, by chunk: beyond the copy is air,
    /// as in WorldEdit.
    fn copied_plan(
        &self,
        op: &Operation,
        deformation: &crate::formula::Deformation,
        copy: &Clipboard,
        regions: &RegionCache,
        progress: &Progress,
    ) -> Result<HashMap<(i32, i32), crate::terrain::Planned>> {
        if copy.data_version() != self.world_version {
            return Err(stage_error("the copy comes from another game version"));
        }
        let sel = op.selection;
        Self::within_reach(sel)?;
        let air = BlockState::new("minecraft:air");
        let data = copy.block_entities();
        let chunks: Vec<(i32, i32)> = sel.chunks().collect();
        let plans = parallel(&chunks, progress, false, |&(cx, cz)| {
            let test = op.region.chunk_test(cx, cz);
            let mut planned = crate::terrain::Planned::default();
            if test.is_empty() {
                return Ok(((cx, cz), planned));
            }
            let Some(chunk) = self.current_chunk(op.dimension, cx, cz, regions)? else {
                return Ok(((cx, cz), planned));
            };
            let near = Near::reading(self, op.dimension, regions, &chunk);
            for y in sel.min[1]..=sel.max[1] {
                if progress.is_cancelled() {
                    return Err(Error::Cancelled);
                }
                if !holds_blocks(&chunk, y) {
                    continue;
                }
                for z in sel.min[2].max(cz * 16)..=sel.max[2].min(cz * 16 + 15) {
                    for x in sel.min[0].max(cx * 16)..=sel.max[0].min(cx * 16 + 15) {
                        let p = [x, y, z];
                        if !test.contains(p) {
                            continue;
                        }
                        let Some(at) = deformation.source(p, Some((&near, self.world_version))) else {
                            continue;
                        };
                        let state = copy.block(at).unwrap_or(&air);
                        let same = block_of(&chunk, p, self.world_version).as_ref() == Some(state);
                        if let Some(data) = data.get(&at) {
                            planned.data.push((p, (*data).clone(), same));
                        }
                        if !same {
                            planned.blocks.push((p, state.clone()));
                        }
                    }
                }
            }
            Ok(((cx, cz), planned))
        })?;
        Ok(plans.into_iter().collect())
    }

    fn hollow_plan(
        &self,
        op: &Operation,
        thickness: u32,
        regions: &RegionCache,
        progress: &Progress,
    ) -> Result<crate::hollow::Grid> {
        use crate::hollow::{Grid, HOLLOW_MAX, interior};
        let sel = op.selection;
        let volume: u64 = (0..3).map(|a| u64::from((sel.max[a] - sel.min[a] + 1).unsigned_abs())).product();
        if volume > HOLLOW_MAX {
            return Err(stage_error(format!(
                "hollowing reaches {volume} blocks; at most {HOLLOW_MAX} are hollowed at once"
            )));
        }
        let inside = Grid::new(sel.min, sel.max);
        let solid = Grid::new(sel.min, sel.max);
        let chunks: Vec<(i32, i32)> = sel.chunks().collect();
        parallel(&chunks, progress, false, |&(cx, cz)| {
            let test = op.region.chunk_test(cx, cz);
            if test.is_empty() {
                return Ok(());
            }
            // A chunk the game has not made is left out: its blocks count as outside.
            let Some(chunk) = self.current_chunk(op.dimension, cx, cz, regions)? else { return Ok(()) };
            for y in sel.min[1]..=sel.max[1] {
                for z in sel.min[2].max(cz * 16)..=sel.max[2].min(cz * 16 + 15) {
                    for x in sel.min[0].max(cx * 16)..=sel.max[0].min(cx * 16 + 15) {
                        if !test.contains([x, y, z]) {
                            continue;
                        }
                        inside.set([x, y, z]);
                        if chunk.block(local(x), y, local(z)).is_some_and(|b| {
                            cubit_registry::collision(b, chunk.data_version()).blocks_movement()
                        }) {
                            solid.set([x, y, z]);
                        }
                    }
                }
            }
            Ok(())
        })?;
        Ok(interior(&inside, &solid, thickness))
    }

    /// Copies a region of the world as `snapshot`, one of its backups in
    /// `backups`, holds it, brought into this world's version's form (the
    /// game may have upgraded the world since): only the files the region
    /// needs are taken out of the backup (a Bedrock world's whole
    /// database), into a folder in the stage that is removed again. Fails
    /// where the backup's version is newer than the world's or before 1.13.
    pub fn copy_from_backup(
        &self,
        backups: &cubit_session::BackupStore,
        snapshot: &cubit_session::Snapshot,
        dimension: Dimension,
        region: &Region,
        progress: &Progress,
    ) -> Result<BackupCopy> {
        let bounds = region.bounds().ok_or_else(|| stage_error("the selection holds no blocks"))?;
        let folders = if self.bedrock.is_some() {
            cubit_session::WorldFolders::single(&self.world)
        } else {
            self.layout.folders().clone()
        };
        // The region files by name: a backup made before the game moved its
        // dimension folders keeps them elsewhere, which its own layout finds.
        let names: HashSet<String> = bounds
            .chunks()
            .filter(|&(cx, cz)| !region.chunk_test(cx, cz).is_empty())
            .map(|(cx, cz)| format!("r.{}.{}.mca", cx.div_euclid(32), cz.div_euclid(32)))
            .collect();
        let bedrock = self.bedrock.is_some();
        let wanted = |path: &str| {
            if bedrock {
                return true;
            }
            let mut parts = path.rsplit('/');
            let (file, parent) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
            file == "level.dat" || (names.contains(file) && (parent == "region" || parent == "entities"))
        };
        let work = self.dir.join("backup-copy");
        remove_dir(&work)?;
        let copied = (|| {
            let root = work.join("world");
            backups.extract(&folders, snapshot, &wanted, &root).map_err(|e| stage_error(e.to_string()))?;
            let main = root.join(&folders.members()[0]);
            if !main.join("level.dat").is_file() {
                return Err(stage_error("the backup holds no level.dat"));
            }
            let old = Stage::open(&work.join("stage"), &main)?;
            if old.world_version > self.world_version {
                return Err(stage_error(format!(
                    "the backup was made by a newer game version (data version {}) than the world's ({})",
                    old.world_version, self.world_version
                )));
            }
            self.copy_out(old, dimension, region, true, progress)
        })();
        remove_dir(&work)?;
        copied
    }

    /// The region as `world` holds it, another world of this world's
    /// version, such as one the game's server generated land in
    /// ([`crate::game_world`]); with `biomes`, its chunks' biomes too. For a
    /// world of before 1.13 it may be of an older version, whose land the
    /// world may be of: both are read in 1.13.2's form.
    pub fn copy_from_world(
        &self,
        world: &Path,
        dimension: Dimension,
        region: &Region,
        biomes: bool,
        progress: &Progress,
    ) -> Result<BackupCopy> {
        let work = self.dir.join("world-copy");
        remove_dir(&work)?;
        let copied = (|| {
            let other = Stage::open(&work.join("stage"), world)?;
            let older = self.flattened && other.flattened && other.world_version < self.world_version;
            if other.world_version != self.world_version && !older {
                return Err(stage_error(format!(
                    "{} is of data version {}, this world of {}",
                    world.display(),
                    other.world_version,
                    self.world_version
                )));
            }
            self.copy_out(other, dimension, region, biomes, progress)
        })();
        remove_dir(&work)?;
        copied
    }

    /// The region as `old` holds it, in this world's form, with the chunks
    /// it has not generated; `old` is closed after.
    fn copy_out(
        &self,
        old: Stage,
        dimension: Dimension,
        region: &Region,
        biomes: bool,
        progress: &Progress,
    ) -> Result<BackupCopy> {
        let bounds = region.bounds().ok_or_else(|| stage_error("the selection holds no blocks"))?;
        let clip = old.copy_region(dimension, region, progress)?;
        let old_regions = old.cache()?;
        let mut absent = Vec::new();
        let mut source = SourceBiomes::default();
        for (cx, cz) in bounds.chunks() {
            if region.chunk_test(cx, cz).is_empty() {
                continue;
            }
            match old.current_chunk(dimension, cx, cz, &old_regions)? {
                None => absent.push((cx, cz)),
                Some(chunk) if biomes => {
                    source.0.insert((cx, cz), chunk);
                }
                Some(_) => {}
            }
        }
        let data_version = old.world_version;
        drop(old_regions);
        old.close()?;
        let (clipboard, translation) = clip.for_world(self.world_version, self.bedrock.is_some(), None);
        let biomes = biomes.then(|| Arc::new(source));
        Ok(BackupCopy { clipboard: Arc::new(clipboard), translation, absent, data_version, biomes })
    }

    /// The block entities and entities of a region as the stage has it now,
    /// staged edits included: block entities by their block, entities by
    /// where they stand; riders count with the entity they ride. Block
    /// entities first, each kind by place.
    pub fn objects(
        &self,
        dimension: Dimension,
        region: &Region,
        progress: &Progress,
    ) -> Result<Vec<crate::objects::ObjectInfo>> {
        use crate::objects::{ObjectKey, info, uuid_of};
        let Some(bounds) = region.bounds() else { return Ok(Vec::new()) };
        let regions = self.cache()?;
        let chunks: Vec<(i32, i32)> =
            bounds.chunks().filter(|&(cx, cz)| !region.chunk_test(cx, cz).is_empty()).collect();
        progress.begin(chunks.len());
        let parts = parallel(&chunks, progress, true, |&(cx, cz)| {
            let mut out = Vec::new();
            let Some(chunk) = self.current_chunk(dimension, cx, cz, &regions)? else { return Ok(out) };
            let dv = chunk.data_version();
            for b in chunk.block_entities() {
                if let Some(p) = b.position().filter(|p| region.contains(*p)) {
                    let block = chunk_block(&chunk, p).map(|s| s.name.as_str());
                    out.push(info(ObjectKey::Block(p), b.nbt(), p.map(f64::from), dv, block));
                }
            }
            for (list, dv) in self.entities_at(dimension, (cx, cz), Some(&chunk), &regions)? {
                for e in &list {
                    let e = cubit_chunk::Entity::new(e);
                    if let (Some(u), Some(p)) = (uuid_of(e.nbt()), e.position())
                        && in_region(&e, region)
                    {
                        out.push(info(ObjectKey::Entity(u), e.nbt(), p, dv, None));
                    }
                }
            }
            Ok(out)
        })?;
        let mut all: Vec<crate::objects::ObjectInfo> = parts.into_iter().flatten().collect();
        all.sort_by(|a, b| {
            let block = |o: &crate::objects::ObjectInfo| matches!(o.key, ObjectKey::Entity(_));
            block(a)
                .cmp(&block(b))
                .then_with(|| a.id.cmp(&b.id))
                .then_with(|| a.position.partial_cmp(&b.position).unwrap_or(std::cmp::Ordering::Equal))
        });
        Ok(all)
    }

    /// The block at `p` as the stage has it now, with every property, and
    /// the data version of its chunk; `None` in a chunk not there and
    /// outside its heights.
    pub fn block_state(&self, dimension: Dimension, p: [i32; 3]) -> Result<Option<(BlockState, i32)>> {
        let regions = self.cache()?;
        let chunk = self.current_chunk(dimension, p[0].div_euclid(16), p[2].div_euclid(16), &regions)?;
        Ok(chunk.as_ref().and_then(|c| Some((block_of(c, p, c.data_version())?, c.data_version()))))
    }

    /// The name of the block at `p` as the stage has it now, such as
    /// `minecraft:chest`; `None` in a chunk not there.
    pub fn block_name(&self, dimension: Dimension, p: [i32; 3]) -> Result<Option<String>> {
        let regions = self.cache()?;
        let chunk = self.current_chunk(dimension, p[0].div_euclid(16), p[2].div_euclid(16), &regions)?;
        Ok(chunk.as_ref().and_then(|c| chunk_block(c, p)).map(|s| s.name.clone()))
    }

    /// One object's data as the stage has it now, with the data version it
    /// is kept at (its chunk's); `None` where it is not there any more. An
    /// entity is looked for in the chunk of `near`, then the chunks around.
    pub fn object(
        &self,
        dimension: Dimension,
        key: crate::objects::ObjectKey,
        near: [i32; 3],
    ) -> Result<Option<(Compound, i32)>> {
        use crate::objects::{ObjectKey, uuid_of};
        let regions = self.cache()?;
        match key {
            ObjectKey::Block(p) => {
                let Some(chunk) =
                    self.current_chunk(dimension, p[0].div_euclid(16), p[2].div_euclid(16), &regions)?
                else {
                    return Ok(None);
                };
                Ok(chunk.block_entity_at(p).map(|b| (b.nbt().clone(), chunk.data_version())))
            }
            ObjectKey::Entity(u) => {
                let (ncx, ncz) = (near[0].div_euclid(16), near[2].div_euclid(16));
                for (dx, dz) in [(0, 0), (-1, 0), (1, 0), (0, -1), (0, 1), (-1, -1), (1, 1), (-1, 1), (1, -1)]
                {
                    let (cx, cz) = (ncx + dx, ncz + dz);
                    let chunk = self.current_chunk(dimension, cx, cz, &regions)?;
                    let found = self
                        .entities_at(dimension, (cx, cz), chunk.as_ref(), &regions)?
                        .into_iter()
                        .find_map(|(list, dv)| Some((list.into_iter().find(|e| uuid_of(e) == Some(u))?, dv)));
                    if found.is_some() {
                        return Ok(found);
                    }
                }
                Ok(None)
            }
        }
    }

    /// How many of each kind removing the region's entities with `filter`
    /// would remove, riders by their own kind.
    pub fn removal_counts(
        &self,
        dimension: Dimension,
        region: &Region,
        filter: &crate::objects::RemoveFilter,
        progress: &Progress,
    ) -> Result<BTreeMap<String, u64>> {
        let Some(bounds) = region.bounds() else { return Ok(BTreeMap::new()) };
        let regions = self.cache()?;
        let chunks: Vec<(i32, i32)> =
            bounds.chunks().filter(|&(cx, cz)| !region.chunk_test(cx, cz).is_empty()).collect();
        progress.begin(chunks.len());
        let parts = parallel(&chunks, progress, true, |&(cx, cz)| {
            let chunk = self.current_chunk(dimension, cx, cz, &regions)?;
            let list: Vec<Compound> = self
                .entities_at(dimension, (cx, cz), chunk.as_ref(), &regions)?
                .into_iter()
                .flat_map(|(list, _)| list)
                .filter(|e| in_region(&cubit_chunk::Entity::new(e), region))
                .collect();
            Ok(crate::objects::removal_counts(list.iter(), filter))
        })?;
        let mut out = BTreeMap::new();
        for part in parts {
            for (k, n) in part {
                *out.entry(k).or_insert(0) += n;
            }
        }
        Ok(out)
    }

    /// Stages one object's new data ([`Edit::SetObject`]).
    #[allow(clippy::too_many_arguments)]
    fn set_object(
        &self,
        op: &Operation,
        key: crate::objects::ObjectKey,
        from: [i32; 3],
        data: &Compound,
        writer: Option<&OpWriter>,
        regions: &RegionCache,
        staged_regions: &BTreeMap<String, Digest>,
        summary: &mut Summary,
    ) -> Result<()> {
        use crate::objects::{ObjectKey, uuid_of};
        let dim = op.dimension;
        let error = |e: cubit_chunk::ChunkError| stage_error(e.to_string());
        match key {
            ObjectKey::Block(p) => {
                let (cx, cz) = (p[0].div_euclid(16), p[2].div_euclid(16));
                let mut chunk = self
                    .current_chunk(dim, cx, cz, regions)?
                    .ok_or_else(|| stage_error("the game has not generated that chunk"))?;
                let was = chunk.block_entity_at(p).ok_or_else(|| {
                    stage_error(format!("there is no block entity at {} {} {} any more", p[0], p[1], p[2]))
                })?;
                if was.id() != data.get_str("id") {
                    return Err(stage_error(
                        "a block entity keeps its kind: change the block for another kind",
                    ));
                }
                if was.nbt() == data {
                    return Ok(());
                }
                let mut data = data.clone();
                for (k, v) in [("x", p[0]), ("y", p[1]), ("z", p[2])] {
                    data.insert(k, Tag::Int(v));
                }
                chunk.replace_block_entity(data).map_err(error)?;
                self.stage_chunk(writer, dim, &chunk, regions, staged_regions)?;
                summary.blocks = 1;
                summary.chunks = 1;
            }
            ObjectKey::Entity(u) => {
                if uuid_of(data) != Some(u) {
                    return Err(stage_error("an entity keeps its UUID"));
                }
                let pos = cubit_chunk_pos(data).ok_or_else(|| stage_error("an entity has a place: Pos"))?;
                let (fcx, fcz) = (from[0].div_euclid(16), from[2].div_euclid(16));
                let same = pos == (fcx, fcz);
                let is_it = |e: &cubit_chunk::Entity<'_>| uuid_of(e.nbt()) == Some(u);
                let gone = || stage_error("that entity is not there any more");
                if !same && self.current_chunk(dim, pos.0, pos.1, regions)?.is_none() {
                    return Err(stage_error("the game has not generated the chunk it would move to"));
                }
                // Since 1.17 in the entity files, but for a chunk the game has not upgraded, which keeps its own.
                let own_file = self
                    .current_entities(dim, fcx, fcz, regions)?
                    .is_some_and(|c| c.entities().any(|e| is_it(&e)));
                if own_file {
                    let mut old = self.current_entities(dim, fcx, fcz, regions)?.ok_or_else(gone)?;
                    if old.entities().find(|e| is_it(e)).is_some_and(|e| e.nbt() == data) {
                        return Ok(());
                    }
                    if same {
                        if !old.replace_entity(is_it, data.clone()) {
                            return Err(gone());
                        }
                    } else {
                        if old.remove_entities(is_it) != 1 {
                            return Err(gone());
                        }
                        let mut new = self
                            .current_entities(dim, pos.0, pos.1, regions)?
                            .unwrap_or_else(|| EntityChunk::empty(self.world_version, pos.0, pos.1));
                        let data = entity_as(data, old.data_version(), new.data_version());
                        new.push_entities(vec![data]).map_err(error)?;
                        if let Some(writer) = writer {
                            self.stage_entities(writer, dim, &new, regions, staged_regions)?;
                        }
                    }
                    if let Some(writer) = writer {
                        self.stage_entities(writer, dim, &old, regions, staged_regions)?;
                    }
                } else {
                    let mut old = self.current_chunk(dim, fcx, fcz, regions)?.ok_or_else(gone)?;
                    if old.entities().find(|e| is_it(e)).is_some_and(|e| e.nbt() == data) {
                        return Ok(());
                    }
                    if same {
                        if !old.replace_entity(is_it, data.clone()).map_err(error)? {
                            return Err(gone());
                        }
                    } else {
                        if old.remove_entities(is_it).map_err(error)? != 1 {
                            return Err(gone());
                        }
                        if self.world_version >= ENTITY_FILES {
                            let mut new = self
                                .current_entities(dim, pos.0, pos.1, regions)?
                                .unwrap_or_else(|| EntityChunk::empty(self.world_version, pos.0, pos.1));
                            let data = entity_as(data, old.data_version(), new.data_version());
                            new.push_entities(vec![data]).map_err(error)?;
                            if let Some(writer) = writer {
                                self.stage_entities(writer, dim, &new, regions, staged_regions)?;
                            }
                        } else {
                            let mut new = self.current_chunk(dim, pos.0, pos.1, regions)?.ok_or_else(gone)?;
                            let data = entity_as(data, old.data_version(), new.data_version());
                            new.push_entities(vec![data]).map_err(error)?;
                            self.stage_chunk(writer, dim, &new, regions, staged_regions)?;
                        }
                    }
                    self.stage_chunk(writer, dim, &old, regions, staged_regions)?;
                }
                summary.entities = 1;
                summary.chunks = if same { 1 } else { 2 };
            }
        }
        Ok(())
    }

    /// One part of a chunk as the stage has it now; `None` where the game keeps none.
    fn current_part(&self, area: Area, cx: i32, cz: i32, regions: &RegionCache) -> Result<Option<Vec<u8>>> {
        if self.is_gone(area, cx, cz) || self.is_gone(Area::blocks(area.dimension), cx, cz) {
            return Ok(None);
        }
        let staged = self.chunk_path(area, cx, cz);
        if staged.is_file() {
            return read_z(&staged).map(Some);
        }
        regions.world_chunk(self.layout.root(), &self.area_folder(area), cx, cz)
    }

    /// The parts of a chunk the game keeps, as the stage has them now.
    pub(crate) fn chunk_parts(
        &self,
        dimension: Dimension,
        (cx, cz): (i32, i32),
        regions: &RegionCache,
    ) -> Result<BTreeMap<Part, NamedTag>> {
        let mut docs = BTreeMap::new();
        // Bedrock keeps its points of interest by village, not by chunk.
        for part in Part::ALL.into_iter().filter(|p| !(self.is_bedrock() && *p == Part::Poi)) {
            if let Some(nbt) = self.current_part(Area { dimension, part }, cx, cz, regions)? {
                let doc = cubit_nbt::from_slice_prefix(&nbt, Flavor::Java)
                    .map_err(|e| stage_error(format!("{} of chunk {cx}, {cz}: {e}", part.name())))?
                    .0;
                docs.insert(part, doc);
            }
        }
        Ok(docs)
    }

    /// Everything stored of one chunk, with the edits staged; `None` where
    /// the game has not generated it. One whose blocks do not read still
    /// shows its tags.
    pub fn chunk_data(&self, dimension: Dimension, cx: i32, cz: i32) -> Result<Option<ChunkData>> {
        let regions = self.cache()?;
        let docs = self.chunk_parts(dimension, (cx, cz), &regions)?;
        let Some(blocks) = docs.get(&Part::Blocks) else { return Ok(None) };
        if let Some(store) = &regions.bedrock {
            return bedrock_chunk_data(&store.world, bedrock_dimension(dimension), (cx, cz), &docs).map(Some);
        }
        let chunk = cubit_datafix::legacy::readable_chunk(blocks.clone());
        // One of before 1.13 is shown in its own form, whatever form the stage has it in.
        let own = match self.era {
            Some(era) => Some(self.stored_form(era, dimension, (cx, cz), blocks.clone(), &regions)?),
            None => None,
        };
        let blocks = own.as_ref().unwrap_or(blocks);
        let mut parts = Vec::new();
        for (&part, doc) in &docs {
            let doc = if part == Part::Blocks { blocks } else { doc };
            let nbt = cubit_nbt::to_vec(doc, Flavor::Java).map_err(|e| stage_error(e.to_string()))?;
            parts.push(PartData {
                part,
                tree: crate::chunk_data::tree(part, doc),
                bytes: compress(&nbt)?.len() as u64,
            });
        }
        Ok(Some(ChunkData {
            parts,
            sections: chunk.as_ref().map(crate::chunk_data::sections).unwrap_or_default(),
            surface: chunk.as_ref().ok().and_then(crate::chunk_data::surface),
            // The version it was saved by: a chunk from before 1.13 is read as 1.13.2's.
            data_version: blocks
                .tag
                .as_compound()
                .and_then(|c| c.get_i64("DataVersion"))
                .and_then(|v| i32::try_from(v).ok())
                .or_else(|| chunk.as_ref().ok().map(Chunk::data_version)),
            damage: chunk.err().map(|e| e.to_string()),
            records: None,
            form: None,
        }))
    }

    /// A chunk of a world from before 1.13 as saving would write it, light aside.
    fn stored_form(
        &self,
        era: Era,
        dimension: Dimension,
        (cx, cz): (i32, i32),
        doc: NamedTag,
        regions: &RegionCache,
    ) -> Result<NamedTag> {
        let stored = || {
            let folder = self.layout.region_folder(dimension);
            let nbt = regions
                .world_chunk(self.layout.root(), &folder, cx, cz)?
                .ok_or_else(|| stage_error(format!("chunk {cx}, {cz} is gone from the world")))?;
            let doc = cubit_nbt::from_slice_prefix(&nbt, Flavor::Java);
            doc.map(|d| d.0).map_err(|e| stage_error(format!("chunk {cx}, {cz}: {e}")))
        };
        crate::old_world::as_stored(doc, stored, era, &mut cubit_datafix::Report::default())
    }

    /// The land from above: for each column of a square of chunks, `radius`
    /// of them to every side of one, its highest block that is not air and
    /// that block's height, row by row from the north-west; the blocks by
    /// their place in the list of names, [`u16::MAX`] where there is none.
    pub fn land(
        &self,
        dimension: Dimension,
        (cx, cz): (i32, i32),
        radius: i32,
    ) -> Result<(Vec<String>, Vec<u16>, Vec<i16>)> {
        let regions = self.cache()?;
        let side = 2 * radius + 1;
        let keys: Vec<(i32, i32)> =
            (0..side * side).map(|i| (cx - radius + i % side, cz - radius + i / side)).collect();
        let tops = parallel(&keys, &Progress::new(), false, |&(x, z)| {
            // One that does not read is left blank, as one not generated.
            Ok(self.current_chunk(dimension, x, z, &regions).ok().flatten().map(|chunk| {
                let mut tops: Vec<Option<(String, i16)>> = vec![None; 256];
                let mut sections: Vec<_> =
                    chunk.sections().iter().filter_map(|s| Some((s.y, s.blocks.as_ref()?))).collect();
                sections.sort_by_key(|(y, _)| std::cmp::Reverse(*y));
                for (sy, blocks) in sections {
                    let air: Vec<bool> = blocks.palette().iter().map(is_air).collect();
                    if air.iter().all(|a| *a) {
                        continue;
                    }
                    for (column, top) in tops.iter_mut().enumerate() {
                        if top.is_some() {
                            continue;
                        }
                        let found =
                            (0..16).rev().find(|y| !air[usize::from(blocks.indices()[y * 256 + column])]);
                        if let Some(y) = found {
                            let height = sy * 16 + i32::try_from(y).unwrap_or(0);
                            *top = Some((
                                blocks.get(y * 256 + column).name.clone(),
                                i16::try_from(height).unwrap_or(0),
                            ));
                        }
                    }
                    if tops.iter().all(Option::is_some) {
                        break;
                    }
                }
                tops
            }))
        })?;
        let width = usize::try_from(side * 16).unwrap_or(0);
        let (mut names, mut index) = (Vec::new(), HashMap::new());
        let (mut blocks, mut heights) = (vec![u16::MAX; width * width], vec![0i16; width * width]);
        for (i, tops) in tops.into_iter().enumerate() {
            let (left, up) = (i % (width / 16) * 16, i / (width / 16) * 16);
            for (column, top) in tops.into_iter().flatten().enumerate() {
                let Some((name, height)) = top else { continue };
                let n = *index.entry(name.clone()).or_insert_with(|| {
                    names.push(name);
                    u16::try_from(names.len() - 1).unwrap_or(u16::MAX)
                });
                let at = (up + column / 16) * width + left + column % 16;
                blocks[at] = n;
                heights[at] = height;
            }
        }
        Ok((names, blocks, heights))
    }

    /// Makes changes to the stored data of one chunk ([`Edit::Chunk`]).
    fn edit_chunk(
        &self,
        op: &Operation,
        edits: &[ChunkEdit],
        writer: Option<&OpWriter>,
        regions: &RegionCache,
        staged_regions: &BTreeMap<String, Digest>,
        summary: &mut Summary,
    ) -> Result<()> {
        let at = (op.selection.min[0].div_euclid(16), op.selection.min[2].div_euclid(16));
        let docs = self.chunk_parts(op.dimension, at, regions)?;
        if !docs.contains_key(&Part::Blocks) {
            return Err(stage_error("the game has not generated that chunk"));
        }
        for e in edits {
            if let ChunkEdit::ReplaceBiome { to, .. } = e {
                self.biome_target(to, None)?;
            }
        }
        let changed = if self.is_bedrock() {
            crate::bedrock_chunk::apply(docs, edits, at)?
        } else if let Some((era, blocks)) = self.era.zip(docs.get(&Part::Blocks)) {
            let old = self.stored_form(era, op.dimension, at, blocks.clone(), regions)?;
            crate::chunk_data::apply_old(&old, edits, at, era)?
        } else {
            crate::chunk_data::apply(docs, edits, at)?
        };
        summary.blocks = changed.blocks;
        summary.biomes = changed.biomes;
        if changed.docs.is_empty() {
            return Ok(());
        }
        summary.chunks = 1;
        let mut beside: BTreeMap<(i32, i32), Vec<[i32; 3]>> = BTreeMap::new();
        for p in changed.outside {
            beside.entry((p[0].div_euclid(16), p[2].div_euclid(16))).or_default().push(p);
        }
        if let Some(writer) = writer {
            for (part, doc) in &changed.docs {
                let nbt = cubit_nbt::to_vec(doc, Flavor::Java).map_err(|e| stage_error(e.to_string()))?;
                let key = (Area { dimension: op.dimension, part: *part }, at.0, at.1);
                self.stage_document(writer, key, &nbt, regions, staged_regions)?;
            }
        }
        for ((cx, cz), mut positions) in beside {
            positions.sort_unstable();
            positions.dedup();
            let Some(mut chunk) = self.neighbour(op.dimension, cx, cz, regions)? else { continue };
            let added = chunk.request_shape_updates(positions).map_err(|e| stage_error(e.to_string()))?;
            if added > 0 {
                summary.chunks += 1;
                self.stage_chunk(writer, op.dimension, &chunk, regions, staged_regions)?;
            }
        }
        Ok(())
    }

    /// The UUIDs of the entities in a region as the stage has it now,
    /// riders included.
    fn uuids_in(
        &self,
        dimension: Dimension,
        region: &Region,
        regions: &RegionCache,
    ) -> Result<HashSet<u128>> {
        let Some(bounds) = region.bounds() else { return Ok(HashSet::new()) };
        let chunks: Vec<(i32, i32)> = bounds.chunks().collect();
        let found = parallel(&chunks, &Progress::new(), false, |&(cx, cz)| {
            let mut out = HashSet::new();
            if region.chunk_test(cx, cz).is_empty() {
                return Ok(out);
            }
            let chunk = self.current_chunk(dimension, cx, cz, regions)?;
            for (list, _) in self.entities_at(dimension, (cx, cz), chunk.as_ref(), regions)? {
                for e in list.iter().filter(|e| in_region(&cubit_chunk::Entity::new(e), region)) {
                    crate::entity::uuids_of(e, &mut out);
                }
            }
            Ok(out)
        })?;
        Ok(found.into_iter().flatten().collect())
    }

    /// The entities of a chunk as the stage has them now, as lists with the
    /// version each is in the form of: those in the chunk itself (before
    /// 1.17, and in one the game has not upgraded since) and those in its
    /// entity chunk.
    fn entities_at(
        &self,
        dimension: Dimension,
        (cx, cz): (i32, i32),
        chunk: Option<&Chunk>,
        regions: &RegionCache,
    ) -> Result<Vec<(Vec<Compound>, i32)>> {
        let mut out = Vec::new();
        if let Some(chunk) = chunk {
            out.push((chunk.entities().map(|e| e.nbt().clone()).collect(), chunk.data_version()));
        }
        if let Some(own) = self.current_entities(dimension, cx, cz, regions)? {
            out.push((own.entities().map(|e| e.nbt().clone()).collect(), own.data_version()));
        }
        Ok(out)
    }

    /// The entity chunk as the stage has it now: staged, else from the
    /// world's entity files; `None` where there is none, and before 1.17,
    /// when entities are kept in the block chunks.
    fn current_entities(
        &self,
        dimension: Dimension,
        cx: i32,
        cz: i32,
        regions: &RegionCache,
    ) -> Result<Option<EntityChunk>> {
        if self.world_version < ENTITY_FILES || self.is_gone(Area::entities(dimension), cx, cz) {
            return Ok(None);
        }
        let nbt = match self.staged_entities(dimension, cx, cz)? {
            Some(nbt) => nbt,
            None => match regions.world_chunk(
                self.layout.root(),
                &self.area_folder(Area::entities(dimension)),
                cx,
                cz,
            )? {
                Some(nbt) => nbt,
                None => return Ok(None),
            },
        };
        let doc = cubit_nbt::from_slice_prefix(&nbt, Flavor::Java).map_err(|e| stage_error(e.to_string()))?.0;
        EntityChunk::from_nbt(doc).map(Some).map_err(|e| stage_error(format!("entity chunk {cx}, {cz}: {e}")))
    }

    /// Writes a chunk's new state into the stage, recording its state before
    /// the operation first. `staged_regions` are the region files operations
    /// in effect staged from already, as [`Stage::regions`] gives them.
    /// Without a writer, a preview, it only checks that the chunk can be
    /// written, so a preview refuses what applying would.
    fn stage_chunk(
        &self,
        writer: Option<&OpWriter>,
        dimension: Dimension,
        chunk: &Chunk,
        regions: &RegionCache,
        staged_regions: &BTreeMap<String, Digest>,
    ) -> Result<()> {
        let (cx, cz) = chunk.position();
        if chunk.is_read_only() {
            return Err(stage_error(format!(
                "{} Cubit shows it but does not change it. {UPGRADE_FIRST}",
                old_chunk(cx, cz)
            )));
        }
        let Some(writer) = writer else { return Ok(()) };
        let encoded = chunk.to_nbt(Encode::Changed).map_err(|e| stage_error(e.to_string()))?;
        let nbt = cubit_nbt::to_vec(&encoded, Flavor::Java).map_err(|e| stage_error(e.to_string()))?;
        self.stage_document(writer, (Area::blocks(dimension), cx, cz), &nbt, regions, staged_regions)
    }

    /// Writes an entity chunk's new state into the stage, as [`Stage::stage_chunk`] does a block chunk.
    fn stage_entities(
        &self,
        writer: &OpWriter,
        dimension: Dimension,
        chunk: &EntityChunk,
        regions: &RegionCache,
        staged_regions: &BTreeMap<String, Digest>,
    ) -> Result<()> {
        let (cx, cz) = chunk.position();
        let nbt = cubit_nbt::to_vec(chunk.nbt(), Flavor::Java).map_err(|e| stage_error(e.to_string()))?;
        self.stage_document(writer, (Area::entities(dimension), cx, cz), &nbt, regions, staged_regions)
    }

    /// Deletes the chunks a region reaches: each one the game has made is
    /// marked gone in the stage, with its entity chunk since 1.17.
    fn delete_chunks(
        &self,
        op: &Operation,
        writer: Option<&OpWriter>,
        regions: &RegionCache,
        staged_regions: &BTreeMap<String, Digest>,
        progress: &Progress,
        summary: &mut Summary,
    ) -> Result<()> {
        let chunks: Vec<(i32, i32)> =
            op.selection.chunks().filter(|&(cx, cz)| !op.region.chunk_test(cx, cz).is_empty()).collect();
        progress.begin(chunks.len());
        let made = parallel(&chunks, progress, true, |&(cx, cz)| {
            // Not decoded: a chunk too old or too broken to read is deleted as any other.
            if self.current_part(Area::blocks(op.dimension), cx, cz, regions)?.is_none() {
                return Ok(false);
            }
            if let Some(writer) = writer {
                self.stage_gone(writer, (Area::blocks(op.dimension), cx, cz), regions, staged_regions)?;
                if self.world_version >= ENTITY_FILES {
                    self.stage_gone(writer, (Area::entities(op.dimension), cx, cz), regions, staged_regions)?;
                }
            }
            Ok(true)
        })?;
        for deleted in made {
            if deleted {
                summary.deleted += 1;
                summary.chunks += 1;
            } else {
                summary.ungenerated += 1;
            }
        }
        Ok(())
    }

    /// Deletes every chunk of a dimension the operation's region does not
    /// reach (and, with `min_inhabited`, that players spent fewer ticks in),
    /// region file by region file: each file is read once, its chunks
    /// marked gone, then let go, keeping only its digest, so a whole
    /// world's prune holds a few region files at a time.
    #[allow(clippy::too_many_arguments)]
    fn prune(
        &self,
        op: &Operation,
        min_inhabited: Option<i64>,
        writer: Option<&OpWriter>,
        regions: &RegionCache,
        staged_regions: &BTreeMap<String, Digest>,
        progress: &Progress,
        summary: &mut Summary,
    ) -> Result<()> {
        if min_inhabited.is_some() && self.bedrock.is_some() {
            return Err(stage_error("Bedrock worlds do not keep how long players spent in a chunk"));
        }
        let folder = self.layout.region_folder(op.dimension);
        let by_region = regions.chunk_positions(self.layout.root(), &folder, op.dimension)?;
        progress.begin(by_region.len());
        let counted = parallel(&by_region, progress, true, |(path, chunks)| {
            let (mut deleted, mut kept) = (0u64, 0u64);
            for &(cx, cz) in chunks {
                if op.region.reaches_chunk(cx, cz) || self.is_gone(Area::blocks(op.dimension), cx, cz) {
                    continue;
                }
                if let Some(min) = min_inhabited {
                    let Some(chunk) = self.current_chunk(op.dimension, cx, cz, regions)? else { continue };
                    if chunk.inhabited_ticks().unwrap_or(0) >= min {
                        kept += 1;
                        continue;
                    }
                }
                if let Some(writer) = writer {
                    self.stage_gone(writer, (Area::blocks(op.dimension), cx, cz), regions, staged_regions)?;
                    if self.world_version >= ENTITY_FILES {
                        self.stage_gone(
                            writer,
                            (Area::entities(op.dimension), cx, cz),
                            regions,
                            staged_regions,
                        )?;
                    }
                }
                deleted += 1;
            }
            regions.release(path);
            if self.world_version >= ENTITY_FILES && self.bedrock.is_none() {
                let entities = path.replacen(&folder, &self.area_folder(Area::entities(op.dimension)), 1);
                regions.release(&entities);
            }
            Ok((deleted, kept))
        })?;
        for (deleted, kept) in counted {
            summary.deleted += deleted;
            summary.chunks += deleted;
            summary.kept += kept;
        }
        Ok(())
    }

    /// Finds the blocks of a dimension the mask matches, as the world is
    /// with its staged edits, within `within` where given: every chunk is
    /// looked through region file by region file (each read once, then let
    /// go), a section only where its palette holds a match. Lists the
    /// [`FIND_MAX`] nearest to `near`, nearest first, and counts them all.
    /// Cancelling ends it with [`Error::Cancelled`].
    pub fn find(
        &self,
        dimension: Dimension,
        mask: &Mask,
        within: Option<&Region>,
        near: [i32; 3],
        progress: &Progress,
    ) -> Result<Found> {
        use std::collections::BinaryHeap;
        let regions = self.cache()?;
        let folder = self.layout.region_folder(dimension);
        let by_region = regions.chunk_positions(self.layout.root(), &folder, dimension)?;
        progress.begin(by_region.len());
        let distance = |p: [i32; 3]| -> i64 { (0..3).map(|i| i64::from(p[i] - near[i]).pow(2)).sum() };
        // A mask that looks around a block or at its position is matched at each one.
        let positional = !mask.by_state();
        let parts = parallel(&by_region, progress, true, |(path, chunks)| {
            // The nearest found here, the farthest on top so it goes first.
            let mut nearest: BinaryHeap<(i64, [i32; 3], u16)> = BinaryHeap::new();
            let mut states: Vec<BlockState> = Vec::new();
            let (mut total, mut searched) = (0u64, 0u64);
            for &(cx, cz) in chunks {
                if within.is_some_and(|r| !r.reaches_chunk(cx, cz)) {
                    continue;
                }
                let Some(chunk) = self.current_chunk(dimension, cx, cz, &regions)? else { continue };
                searched += 1;
                let test = within.map(|r| r.chunk_test(cx, cz));
                let view = Near::reading(self, dimension, &regions, &chunk);
                for section in chunk.sections() {
                    let Some(blocks) = &section.blocks else { continue };
                    let palette: Vec<BlockState> = blocks
                        .palette()
                        .iter()
                        .map(|b| seen_as(b, chunk.data_version(), self.world_version).into_owned())
                        .collect();
                    let hits: Vec<bool> = if positional {
                        vec![true; palette.len()]
                    } else {
                        palette.iter().map(|b| mask.matches(b)).collect()
                    };
                    if !hits.contains(&true) {
                        continue;
                    }
                    for (i, &at) in blocks.indices().iter().enumerate() {
                        if !hits[usize::from(at)] {
                            continue;
                        }
                        let i = i32::try_from(i).unwrap_or(0);
                        let p = [cx * 16 + (i & 15), section.y * 16 + (i >> 8), cz * 16 + ((i >> 4) & 15)];
                        if test.as_ref().is_some_and(|t| !t.contains(p)) {
                            continue;
                        }
                        if positional && !mask.matches_at(&view, p, &palette[usize::from(at)]) {
                            continue;
                        }
                        total += 1;
                        let d = distance(p);
                        if nearest.len() < FIND_MAX || nearest.peek().is_some_and(|(far, ..)| d < *far) {
                            let state = blocks.palette()[usize::from(at)].clone();
                            let s = states.iter().position(|x| *x == state).unwrap_or_else(|| {
                                states.push(state);
                                states.len() - 1
                            });
                            nearest.push((d, p, u16::try_from(s).unwrap_or(0)));
                            if nearest.len() > FIND_MAX {
                                nearest.pop();
                            }
                        }
                    }
                }
            }
            regions.release(path);
            let positions: Vec<(i64, [i32; 3], BlockState)> =
                nearest.into_iter().map(|(d, p, s)| (d, p, states[usize::from(s)].clone())).collect();
            Ok((positions, total, searched))
        })?;
        let mut found = Found::default();
        let mut all: Vec<(i64, [i32; 3], BlockState)> = Vec::new();
        for (positions, total, searched) in parts {
            all.extend(positions);
            found.total += total;
            found.chunks += searched;
        }
        all.sort_by_key(|(d, p, _)| (*d, p[1], p[2], p[0]));
        all.truncate(FIND_MAX);
        found.positions = all.into_iter().map(|(_, p, s)| (p, s)).collect();
        Ok(found)
    }

    /// Marks a chunk deleted in the stage, recording its state before the
    /// operation first, with the digest of its region file.
    fn stage_gone(
        &self,
        writer: &OpWriter,
        key: ChunkKey,
        regions: &RegionCache,
        staged_regions: &BTreeMap<String, Digest>,
    ) -> Result<()> {
        self.record_before(writer, key, regions, staged_regions)?;
        write_side(&writer.dir.join("after"), key, &Side::Gone)?;
        self.put(key, Side::Gone)
    }

    /// The first time an operation touches a chunk: its state before, and
    /// the digest of its region file as the commit will check it.
    fn record_before(
        &self,
        writer: &OpWriter,
        key: ChunkKey,
        regions: &RegionCache,
        staged_regions: &BTreeMap<String, Digest>,
    ) -> Result<()> {
        let (area, cx, cz) = key;
        let first = writer.touched.lock().unwrap_or_else(PoisonError::into_inner).insert(key);
        if first {
            write_side(&writer.dir.join("before"), key, &self.side_now(key)?)?;
            let folder = self.area_folder(area);
            let path = format!("{folder}/r.{}.{}.mca", cx.div_euclid(32), cz.div_euclid(32));
            if !staged_regions.contains_key(&path) {
                let digest = regions.digest(self.layout.root(), &path)?;
                writer.regions.lock().unwrap_or_else(PoisonError::into_inner).entry(path).or_insert(digest);
            }
        }
        Ok(())
    }

    /// Writes a chunk's NBT document into the stage, recording its state
    /// before the operation first, with the digest of its region file.
    fn stage_document(
        &self,
        writer: &OpWriter,
        key: ChunkKey,
        nbt: &[u8],
        regions: &RegionCache,
        staged_regions: &BTreeMap<String, Digest>,
    ) -> Result<()> {
        let (area, cx, cz) = key;
        self.record_before(writer, key, regions, staged_regions)?;
        // The same bytes twice: the operation's "after" and the chunk as staged now.
        let data = compress(nbt)?;
        write_atomic(&side_path(&writer.dir.join("after"), key, "z"), &data)?;
        write_atomic(&self.chunk_path(area, cx, cz), &data)?;
        // A chunk deleted earlier and staged again is no longer gone.
        remove_file(&gone_path_in(&self.dir, area, cx, cz))
    }

    // ----- undo, redo, recovery

    fn finish_pending(&mut self, progress: &Progress) -> Result<()> {
        match self.pending {
            Pending::None => return Ok(()),
            Pending::Apply => {
                let next = self.next_dir();
                let op = next.join("op.dat");
                if op.is_file() {
                    // Complete: drop the redo branch and move it into the history.
                    let record = record_from_nbt(&read_nbt(&op)?)
                        .ok_or_else(|| stage_error(format!("{} is damaged", op.display())))?;
                    let mut n = self.applied + 1;
                    while self.op_dir(n).is_dir() {
                        remove_dir(&self.op_dir(n))?;
                        n += 1;
                    }
                    self.history.truncate(self.applied);
                    let target = self.op_dir(self.applied + 1);
                    std::fs::rename(&next, &target).map_err(|e| Error::io(&target, e))?;
                    self.history.push(record);
                    self.applied += 1;
                } else if next.is_dir() {
                    // Never completed: put back what it had changed.
                    let before = next.join("before");
                    for key in list_sides(&before)? {
                        self.put(key, read_side(&before, key)?)?;
                    }
                    remove_dir(&next)?;
                }
            }
            Pending::Undo => {
                let n = self.applied;
                self.restore(n, "before", progress)?;
                self.applied = n - 1;
            }
            Pending::Redo => {
                let n = self.applied + 1;
                self.restore(n, "after", progress)?;
                self.applied = n;
            }
        }
        self.pending = Pending::None;
        self.write_meta()
    }

    /// Puts the chunks of operation `n` into the state of one side. Running
    /// it again gives the same result, so a crash midway is finished by
    /// running it again.
    fn restore(&self, n: usize, side: &str, progress: &Progress) -> Result<()> {
        let record = &self.history[n - 1];
        progress.begin(record.chunks.len());
        for &key in &record.chunks {
            self.put(key, read_side(&self.op_dir(n).join(side), key)?)?;
            progress.step();
        }
        Ok(())
    }

    /// Sets a chunk's staged state: a staged document, or none (as the world has it).
    fn put(&self, (area, cx, cz): ChunkKey, side: Side) -> Result<()> {
        let path = self.chunk_path(area, cx, cz);
        let gone = gone_path_in(&self.dir, area, cx, cz);
        match side {
            Side::Disk => {
                remove_file(&path)?;
                remove_file(&gone)
            }
            Side::Staged(nbt) => {
                write_z(&path, &nbt)?;
                remove_file(&gone)
            }
            Side::Gone => {
                write_atomic(&gone, &[])?;
                remove_file(&path)
            }
        }
    }

    /// The region files of the staged chunks, with the digest each had when
    /// the first operation in effect read it.
    fn regions(&self) -> BTreeMap<String, Digest> {
        let mut out = BTreeMap::new();
        for record in &self.history[..self.applied] {
            for (path, d) in &record.regions {
                out.entry(path.clone()).or_insert(*d);
            }
        }
        out
    }

    /// Finishes or rolls back whatever a crash interrupted.
    fn recover(&mut self) -> Result<()> {
        self.finish_pending(&UNWATCHED)?;
        // An operation folder left behind without a pending mark (the crash
        // came before the mark was written) holds no changes.
        remove_dir(&self.next_dir())
    }

    // ----- files

    fn op_dir(&self, n: usize) -> PathBuf {
        self.dir.join("ops").join(n.to_string())
    }

    fn next_dir(&self) -> PathBuf {
        self.dir.join("ops").join("next")
    }

    fn chunk_path(&self, area: Area, cx: i32, cz: i32) -> PathBuf {
        chunk_path_in(&self.dir, area, cx, cz)
    }

    /// True when the chunk is deleted in the stage.
    fn is_gone(&self, area: Area, cx: i32, cz: i32) -> bool {
        gone_path_in(&self.dir, area, cx, cz).is_file()
    }

    /// The chunk's state in the stage now.
    fn side_now(&self, (area, cx, cz): ChunkKey) -> Result<Side> {
        if self.is_gone(area, cx, cz) {
            return Ok(Side::Gone);
        }
        let path = self.chunk_path(area, cx, cz);
        Ok(if path.is_file() { Side::Staged(read_z(&path)?) } else { Side::Disk })
    }

    fn write_meta(&self) -> Result<()> {
        let mut root = Compound::new();
        root.insert("Version", Tag::Int(1));
        root.insert("World", Tag::String(self.world.to_string_lossy().as_ref().into()));
        // What staged region paths are relative to: the world folder, or for a server world the folder of its worlds.
        root.insert("Root", Tag::String(self.layout.root().to_string_lossy().as_ref().into()));
        root.insert("Applied", Tag::Int(i32::try_from(self.applied).unwrap_or(i32::MAX)));
        let pending = match self.pending {
            Pending::None => "",
            Pending::Apply => "apply",
            Pending::Undo => "undo",
            Pending::Redo => "redo",
        };
        root.insert("Pending", Tag::String(pending.into()));
        write_nbt(&self.dir.join("stage.dat"), root)
    }

    fn read_meta(&mut self, world: &Path) -> Result<()> {
        let path = self.dir.join("stage.dat");
        let root = read_nbt(&path)?;
        let bad = || stage_error(format!("{} is damaged", path.display()));
        let staged_for = root.get_str("World").ok_or_else(bad)?;
        if std::fs::canonicalize(staged_for).ok().as_deref() != Some(world) {
            return Err(stage_error(format!("this stage belongs to {staged_for}, not {}", world.display())));
        }
        self.applied = usize::try_from(root.get_i64("Applied").ok_or_else(bad)?).map_err(|_| bad())?;
        self.pending = match root.get_str("Pending").unwrap_or("") {
            "apply" => Pending::Apply,
            "undo" => Pending::Undo,
            "redo" => Pending::Redo,
            _ => Pending::None,
        };
        // The history: every complete operation folder in order.
        let mut n = 1;
        loop {
            let op = self.op_dir(n).join("op.dat");
            if !op.is_file() {
                break;
            }
            self.history.push(record_from_nbt(&read_nbt(&op)?).ok_or_else(bad)?);
            n += 1;
        }
        if self.applied > self.history.len() {
            return Err(bad());
        }
        // Stages from before Cubit read a server's dimension folders have no root: the world folder was.
        let staged_root = root.get_str("Root").map_or_else(|| world.to_owned(), PathBuf::from);
        if std::fs::canonicalize(&staged_root).unwrap_or(staged_root) != self.layout.root() {
            if !self.history.is_empty() {
                return Err(stage_error(
                    "these unsaved edits were made before Cubit read this server world's Nether and End folders; \
                     save or discard them with the Cubit they were made with, or discard them here",
                ));
            }
            self.write_meta()?;
        }
        Ok(())
    }
}

/// What a world's stage holds, read without opening it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StagedChanges {
    /// The names of the operations in effect, oldest first; undone ones are left out.
    pub names: Vec<String>,
    /// When the stage last changed.
    pub modified: Option<std::time::SystemTime>,
}

/// The changes staged for `world` in the stage folder `dir` (see
/// [`Stage::location_for`]), read without opening the stage, so nothing is
/// created, recovered or locked: for a library that lists worlds. `None`
/// when nothing is staged that the world does not have. A stage that
/// belongs to another world, or a damaged one, reads as nothing staged.
pub fn staged_changes_in(dir: &Path, world: &Path) -> Option<StagedChanges> {
    let meta = dir.join("stage.dat");
    let root = read_nbt(&meta).ok()?;
    let world = std::fs::canonicalize(world).ok()?;
    if std::fs::canonicalize(root.get_str("World")?).ok()? != world {
        return None;
    }
    let applied = usize::try_from(root.get_i64("Applied")?).ok()?;
    if applied == 0 {
        return None;
    }
    let names = (1..=applied)
        .map(|n| {
            let op = read_nbt(&dir.join("ops").join(n.to_string()).join("op.dat")).ok()?;
            record_from_nbt(&op).map(|r| r.summary.name)
        })
        .collect::<Option<Vec<String>>>()?;
    let modified = std::fs::metadata(&meta).and_then(|m| m.modified()).ok();
    Some(StagedChanges { names, modified })
}

fn chunk_path_in(dir: &Path, area: Area, cx: i32, cz: i32) -> PathBuf {
    dir.join("chunks").join(area.name()).join(format!("c.{cx}.{cz}.z"))
}

/// A chunk's state in a stage, read without opening it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Staged {
    /// The chunk's NBT document, uncompressed.
    Document(Vec<u8>),
    /// Deleted, for the game to make anew.
    Gone,
}

/// The marker of a chunk deleted in the stage, beside where its document would be.
fn gone_path_in(dir: &Path, area: Area, cx: i32, cz: i32) -> PathBuf {
    dir.join("chunks").join(area.name()).join(format!("c.{cx}.{cz}.gone"))
}

/// A chunk's state in the stage folder `dir`, without opening the stage:
/// for a viewer that shows the staged world while the stage is used
/// elsewhere. `None` where the world's own chunk stands.
pub fn staged_in(dir: &Path, dimension: Dimension, cx: i32, cz: i32) -> Result<Option<Staged>> {
    if gone_path_in(dir, Area::blocks(dimension), cx, cz).is_file() {
        return Ok(Some(Staged::Gone));
    }
    Ok(staged_chunk_in(dir, dimension, cx, cz)?.map(Staged::Document))
}

/// A chunk's staged NBT document in the stage folder `dir`, without opening
/// the stage: for a viewer that shows the staged world while the stage is
/// used elsewhere. Staged files are replaced whole, so a read sees the chunk
/// before or after an edit, never half of one.
pub fn staged_chunk_in(dir: &Path, dimension: Dimension, cx: i32, cz: i32) -> Result<Option<Vec<u8>>> {
    let path = chunk_path_in(dir, Area::blocks(dimension), cx, cz);
    match std::fs::read(&path) {
        Ok(data) => cubit_anvil::Compression::Zlib
            .decompress(&data)
            .map(Some)
            .map_err(|e| stage_error(format!("{}: {e}", path.display()))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(Error::io(&path, e)),
    }
}

/// Finishes a save of this world that was stopped in the middle, by a power
/// cut say, and lets its staged edits go as they are in the world then. What
/// the game changed since is kept ([`cubit_session::journal::recover`]).
/// `None` where nothing was interrupted; fails while the game has the world
/// open.
pub fn finish_interrupted_save(world: &Path) -> Result<Option<cubit_session::Recovery>> {
    if cubit_bedrock::is_bedrock_world(world) {
        return Ok(None);
    }
    let layout = Layout::of(world)?;
    let failed = |e: cubit_session::SessionError| stage_error(e.to_string());
    if !cubit_session::journal::needs_recovery(layout.root()).map_err(failed)? {
        return Ok(None);
    }
    let store = cubit_session::BackupStore::new(cubit_session::BackupStore::default_location());
    let recovery = cubit_session::Session::edit_folders(layout.folders(), store).map_err(failed)?.recovery();
    let dir = Stage::location_for(world)?;
    if staged_changes_in(&dir, world).is_some() {
        let stage = Stage::open(&dir, world)?;
        if stage.is_saved()? {
            stage.close()?;
        }
    }
    Ok(Some(recovery))
}

/// The biome at a block of a world, with edits staged and not saved, by
/// name (before 1.18 the version's name for the stored number); `None`
/// where the game has not generated the chunk or it keeps no biome there.
/// Reads only: no stage is opened or made.
pub fn biome_at(world: &Path, dimension: Dimension, [x, y, z]: [i32; 3]) -> Result<Option<String>> {
    let (cx, cz) = (x.div_euclid(16), z.div_euclid(16));
    let bedrock = cubit_bedrock::is_bedrock_world(world);
    let version = if bedrock { cubit_bedrock::JAVA_DOCUMENT_VERSION } else { data_version(world)? };
    let stored = || -> Result<Option<Vec<u8>>> {
        if !bedrock {
            let layout = Layout::of(world)?;
            return RegionCache::default().world_chunk(
                layout.root(),
                &layout.region_folder(dimension),
                cx,
                cz,
            );
        }
        let opened = cubit_bedrock::World::open(world).map_err(|e| stage_error(e.to_string()))?;
        BedrockStore::new(Arc::new(opened), &Layout::single(world, version)).document(dimension, cx, cz)
    };
    let nbt = match staged_in(&Stage::location_for(world)?, dimension, cx, cz)? {
        Some(Staged::Document(nbt)) => nbt,
        Some(Staged::Gone) => return Ok(None),
        None => match stored()? {
            Some(nbt) => nbt,
            None => return Ok(None),
        },
    };
    let chunk = decode(&nbt, cx, cz)?;
    Ok(match chunk.stored_biome(local(x), y, local(z)) {
        Some(cubit_chunk::StoredBiome::Name(n)) => Some(n.to_owned()),
        Some(cubit_chunk::StoredBiome::Id(id)) => {
            cubit_registry::biomes(version).name_of(id).map(str::to_owned)
        }
        None => None,
    })
}

/// A staged chunk's position and NBT document.
/// A staged chunk's position and document; `None` for one deleted.
type StagedChunk = (i32, i32, Option<Vec<u8>>);

/// Records the chunks one operation changes; shared by its threads.
struct OpWriter {
    dir: PathBuf,
    touched: Mutex<BTreeSet<ChunkKey>>,
    /// Region files this operation is the first to stage from, with digests.
    regions: Mutex<BTreeMap<String, Digest>>,
}

/// A chunk's x and z.
pub type ChunkPos = (i32, i32);

/// A region file's path in the world, as the stage names it, with the chunks it holds.
pub(crate) type RegionChunks = (String, Vec<ChunkPos>);

/// A paste being run: the paste, its states turned, and the copied block
/// entities by position.
type Pasted<'a> = (&'a Paste, Vec<BlockState>, HashMap<[i32; 3], &'a Compound>);

/// What the first pass of an operation did to one chunk.
enum Outcome {
    Ungenerated,
    Unchanged,
    /// `lost` and `gained`: block entity data, without its position, that
    /// left the chunk and that arrived in it ([`data_change`]).
    Changed {
        blocks: u64,
        entities: u64,
        biomes: u64,
        lost: Vec<Compound>,
        gained: Vec<Compound>,
        outside: Vec<[i32; 3]>,
    },
}

/// A biome as a world stores it: by name since 1.18, by number before.
struct BiomeTarget {
    name: String,
    only: Option<HashSet<String>>,
}

/// A region file as read once for an operation: absent, or its contents and
/// the digest of those very bytes; or why it could not be read.
type LoadedRegion = std::result::Result<Option<(RegionFile, Digest)>, String>;

/// Region files read during one operation, each read once however many
/// threads ask for it, with the digest of the very bytes its chunks are
/// read from.
#[derive(Default)]
pub(crate) struct RegionCache {
    regions: Mutex<HashMap<String, Arc<OnceLock<LoadedRegion>>>>,
    /// For a Bedrock world, where its chunks are read instead of region files.
    bedrock: Option<BedrockStore>,
    /// Digests of a Bedrock world's regions, each worked out once.
    digests: Mutex<HashMap<String, Digest>>,
}

impl RegionCache {
    fn region(&self, world: &Path, path: &str) -> Result<Arc<OnceLock<LoadedRegion>>> {
        let slot = Arc::clone(
            self.regions.lock().unwrap_or_else(PoisonError::into_inner).entry(path.to_owned()).or_default(),
        );
        // Read outside the map's lock; a second thread asking waits for this read.
        let loaded = slot.get_or_init(|| {
            let file = world.join(path);
            match cubit_anvil::read_region(&file) {
                Ok(bytes) => {
                    let d = digest(&bytes);
                    parse_region(&file, bytes).map(|r| Some((r, d))).map_err(|e| e.to_string())
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
                Err(e) => Err(Error::io(&file, e).to_string()),
            }
        });
        match loaded {
            Ok(_) => Ok(slot),
            Err(e) => Err(stage_error(e.clone())),
        }
    }

    /// The world's stored chunk, decompressed; `None` when not generated.
    fn world_chunk(&self, world: &Path, folder: &str, cx: i32, cz: i32) -> Result<Option<Vec<u8>>> {
        if let Some(store) = &self.bedrock {
            return store.chunk(folder, cx, cz);
        }
        let path = format!("{folder}/r.{}.{}.mca", cx.div_euclid(32), cz.div_euclid(32));
        let slot = self.region(world, &path)?;
        let Some(Ok(Some((region, _)))) = slot.get() else { return Ok(None) };
        let Some(stored) = region.chunk(chunk_index(cx, cz)?).map_err(|e| stage_error(e.to_string()))? else {
            return Ok(None);
        };
        if matches!(stored.compression, cubit_anvil::Compression::Custom | cubit_anvil::Compression::Other(_))
        {
            return Err(stage_error(format!(
                "chunk {cx}, {cz} uses compression {} that Cubit cannot write",
                stored.compression.id()
            )));
        }
        stored.decompress().map(Some).map_err(|e| stage_error(e.to_string()))
    }

    /// The digest of the region file as its chunks were read; for a file
    /// that does not exist, [`absent_digest`].
    fn digest(&self, world: &Path, path: &str) -> Result<Digest> {
        if let Some(store) = &self.bedrock {
            if let Some(d) = self.digests.lock().unwrap_or_else(PoisonError::into_inner).get(path) {
                return Ok(*d);
            }
            let d = store.digest(path)?;
            self.digests.lock().unwrap_or_else(PoisonError::into_inner).insert(path.to_owned(), d);
            return Ok(d);
        }
        // A region let go after its chunks were read keeps its digest.
        if let Some(d) = self.digests.lock().unwrap_or_else(PoisonError::into_inner).get(path) {
            return Ok(*d);
        }
        let slot = self.region(world, path)?;
        match slot.get() {
            Some(Ok(Some((_, d)))) => Ok(*d),
            Some(Ok(None)) => Ok(absent_digest()),
            _ => Err(stage_error(format!("{path} could not be read"))),
        }
    }

    /// Lets a region file read go, keeping its digest: what has been staged
    /// from it is checked against the file as it was read.
    fn release(&self, path: &str) {
        let slot = self.regions.lock().unwrap_or_else(PoisonError::into_inner).remove(path);
        if let Some(Ok(loaded)) = slot.as_ref().and_then(|s| s.get()) {
            let d = loaded.as_ref().map_or_else(absent_digest, |(_, d)| *d);
            self.digests.lock().unwrap_or_else(PoisonError::into_inner).insert(path.to_owned(), d);
        }
    }

    /// The chunks a dimension's folder holds, by region file (its path in
    /// the world, as the stage names it): read from each file's header
    /// alone, a chunk counted where it has sectors; a Bedrock world's from
    /// its database.
    pub(crate) fn chunk_positions(
        &self,
        world: &Path,
        folder: &str,
        dimension: Dimension,
    ) -> Result<Vec<RegionChunks>> {
        let mut by: BTreeMap<String, Vec<ChunkPos>> = BTreeMap::new();
        if let Some(store) = &self.bedrock {
            for (cx, cz) in store.world.chunk_positions(bedrock_dimension(dimension)) {
                by.entry(format!("{folder}/r.{}.{}.mca", cx.div_euclid(32), cz.div_euclid(32)))
                    .or_default()
                    .push((cx, cz));
            }
            return Ok(by.into_iter().collect());
        }
        let dir = world.join(folder);
        for file in cubit_anvil::region_paths(&dir).map_err(|e| Error::io(&dir, e))? {
            let Some((rx, rz)) = cubit_anvil::parse_region_name(&file) else { continue };
            let mut header = [0u8; 4096];
            let read = match std::fs::File::open(&file) {
                Ok(mut f) => {
                    use std::io::Read;
                    f.read(&mut header)
                }
                // Held in an older form.
                Err(_) => cubit_anvil::read_region(&file).map(|bytes| {
                    let n = bytes.len().min(header.len());
                    header[..n].copy_from_slice(&bytes[..n]);
                    n
                }),
            };
            if read.map_err(|e| Error::io(&file, e))? < header.len() {
                continue;
            }
            let chunks: Vec<(i32, i32)> = (0..1024usize)
                .filter(|i| header[i * 4..i * 4 + 4] != [0, 0, 0, 0])
                .map(|i| {
                    (
                        rx * 32 + i32::try_from(i % 32).unwrap_or(0),
                        rz * 32 + i32::try_from(i / 32).unwrap_or(0),
                    )
                })
                .collect();
            if !chunks.is_empty() {
                by.insert(format!("{folder}/r.{rx}.{rz}.mca"), chunks);
            }
        }
        Ok(by.into_iter().collect())
    }
}

/// What saving a Bedrock world's staged edits writes: the database's
/// changes, and the `worldStartCount` to store in `level.dat` first where
/// copies took new entity ids.
#[derive(Debug)]
pub struct BedrockSave {
    pub changes: Vec<cubit_leveldb::Change>,
    pub world_start_count: Option<i64>,
}

/// A Bedrock world a stage edits: its chunks read as Java chunk documents
/// ([`cubit_bedrock::World::java_chunk_document`]) by the folders a Java
/// world of their version keeps them in, so the stage's operations work on
/// them as on a Java world's; its entities as entity chunks
/// ([`cubit_bedrock::World::java_entity_document`]).
#[derive(Clone, Debug)]
struct BedrockStore {
    world: Arc<cubit_bedrock::World>,
    /// Each block and entity folder: its dimension, and whether it holds entities.
    folders: Vec<(String, Dimension, bool)>,
}

fn bedrock_dimension(dimension: Dimension) -> cubit_bedrock::Dimension {
    match dimension {
        Dimension::Overworld => cubit_bedrock::Dimension::OVERWORLD,
        Dimension::Nether => cubit_bedrock::Dimension::NETHER,
        Dimension::End => cubit_bedrock::Dimension::END,
    }
}

impl BedrockStore {
    fn new(world: Arc<cubit_bedrock::World>, layout: &Layout) -> Self {
        let folders = Dimension::ALL
            .into_iter()
            .flat_map(|d| [(layout.region_folder(d), d, false), (layout.folder(d, "entities"), d, true)])
            .collect();
        Self { world, folders }
    }

    fn place(&self, folder: &str) -> Result<(Dimension, bool)> {
        self.folders
            .iter()
            .find(|(f, _, _)| f == folder)
            .map(|(_, d, e)| (*d, *e))
            .ok_or_else(|| stage_error(format!("{folder} is no folder of a Bedrock world's chunks")))
    }

    /// The chunk's Java document; `None` where it is not generated.
    fn document(&self, dimension: Dimension, cx: i32, cz: i32) -> Result<Option<Vec<u8>>> {
        let doc = self
            .world
            .java_chunk_document(bedrock_dimension(dimension), cx, cz)
            .map_err(|e| stage_error(format!("chunk {cx} {cz}: {e}")))?;
        doc.map(|d| cubit_nbt::to_vec(&d, Flavor::Java).map_err(|e| stage_error(e.to_string()))).transpose()
    }

    /// The chunk's entities as a Java entity chunk document; `None` where it has none.
    fn entity_document(&self, dimension: Dimension, cx: i32, cz: i32) -> Result<Option<Vec<u8>>> {
        let doc = self
            .world
            .java_entity_document(bedrock_dimension(dimension), cx, cz, cubit_bedrock::JAVA_DOCUMENT_VERSION)
            .map_err(|e| stage_error(format!("entities of chunk {cx} {cz}: {e}")))?;
        doc.map(|d| cubit_nbt::to_vec(&d, Flavor::Java).map_err(|e| stage_error(e.to_string()))).transpose()
    }

    fn chunk(&self, folder: &str, cx: i32, cz: i32) -> Result<Option<Vec<u8>>> {
        match self.place(folder)? {
            (dimension, true) => self.entity_document(dimension, cx, cz),
            (dimension, false) => self.document(dimension, cx, cz),
        }
    }

    /// The digest of a region's worth of the world, 32 x 32 chunks as a
    /// region file holds them: every record of those chunks, key and value,
    /// in key order. A region of entities: the lists of entities of those
    /// chunks and every entity they name, absent where no chunk has a list.
    fn digest(&self, path: &str) -> Result<Digest> {
        let (folder, file) = path.rsplit_once('/').unwrap_or(("", path));
        let (rx, rz) = cubit_anvil::parse_region_name(Path::new(file))
            .ok_or_else(|| stage_error(format!("{path} is not a region file's name")))?;
        let (dimension, entities) = self.place(folder)?;
        let dimension = bedrock_dimension(dimension);
        let in_region = |d: cubit_bedrock::Dimension, x: i32, z: i32| {
            d == dimension && x.div_euclid(32) == rx && z.div_euclid(32) == rz
        };
        let mut keys: Vec<Vec<u8>> = if entities {
            let lists: Vec<Vec<u8>> = self
                .world
                .db
                .keys()
                .filter(|k| {
                    cubit_bedrock::actors::parse_digp_key(k).is_some_and(|(d, x, z)| in_region(d, x, z))
                })
                .map(<[u8]>::to_vec)
                .collect();
            if lists.is_empty() {
                return Ok(absent_digest());
            }
            let mut all = Vec::new();
            for list in lists {
                let value =
                    self.world.db.get(&list).map_err(|e| stage_error(e.to_string()))?.unwrap_or_default();
                all.extend(value.as_chunks::<8>().0.iter().map(|k| cubit_bedrock::actors::actor_key(*k)));
                all.push(list);
            }
            all
        } else {
            self.world
                .db
                .keys()
                .filter(|k| {
                    cubit_bedrock::ChunkKey::parse(k).is_some_and(|c| in_region(c.dimension, c.x, c.z))
                })
                .map(<[u8]>::to_vec)
                .collect()
        };
        keys.sort();
        let mut all = Vec::new();
        for key in keys {
            let value = self.world.db.get(&key).map_err(|e| stage_error(e.to_string()))?.unwrap_or_default();
            for part in [&key, &value] {
                all.extend_from_slice(&u64::try_from(part.len()).unwrap_or(u64::MAX).to_le_bytes());
                all.extend_from_slice(part);
            }
        }
        Ok(digest(&all))
    }
}

/// Why an operation cannot be done to a Java world: a copy from a Bedrock
/// world holds the data of Bedrock block entities, which Cubit does not
/// convert to Java yet, or Bedrock entities not converted
/// ([`Clipboard::for_world`] converts them).
fn java_refusal(op: &Operation) -> Result<()> {
    if let Edit::Paste(paste) | Edit::Move { paste, .. } | Edit::Restore { paste, .. } = &op.edit {
        let (blocks, entities) = bedrock_data_in(&paste.clipboard);
        if blocks > 0 {
            return Err(stage_error(format!(
                "the copy is from a Bedrock world and holds the data of {blocks} block entities, which Cubit cannot convert to a Java world yet"
            )));
        }
        if entities > 0 {
            return Err(stage_error(format!(
                "the copy holds {entities} Bedrock entities not converted for a Java world"
            )));
        }
    }
    Ok(())
}

/// How many of a clipboard's block entities and entities are Bedrock data
/// carried as it is.
pub fn bedrock_data_in(clipboard: &Clipboard) -> (usize, usize) {
    let blocks = clipboard
        .block_entity_list()
        .iter()
        .filter(|(_, c)| c.get_str("id") == Some(cubit_bedrock::BEDROCK_BLOCK_ENTITY))
        .count();
    let entities = clipboard
        .entities()
        .iter()
        .filter(|e| e.get_str("id") == Some(cubit_bedrock::BEDROCK_ENTITY))
        .count();
    (blocks, entities)
}

/// Why an operation cannot be done to a Bedrock world yet, before it is done.
fn bedrock_refusal(op: &Operation) -> Result<()> {
    match &op.edit {
        Edit::Chunk(edits) => edits.iter().try_for_each(|e| match e {
            ChunkEdit::ReplaceBlock { to, .. } => {
                let to = cubit_registry::complete(to, cubit_bedrock::JAVA_DOCUMENT_VERSION);
                let known = cubit_registry::bedrock::bedrock_state(&to)
                    .is_some_and(|b| cubit_registry::bedrock::in_game(b.name));
                known.then_some(()).ok_or_else(|| stage_error(format!("Bedrock has no {}", to.name)))
            }
            ChunkEdit::ReplaceBiome { to, .. } if cubit_registry::bedrock::bedrock_biome(to).is_none() => {
                Err(stage_error(format!("Bedrock has no biome {to}")))
            }
            _ => Ok(()),
        }),
        Edit::Biome { biome, .. } => match cubit_registry::bedrock::bedrock_biome(biome) {
            Some(_) => Ok(()),
            None => Err(stage_error(format!(
                "Bedrock has no biome {biome}: its End has one biome, minecraft:the_end, and it has no void or biomes of data packs"
            ))),
        },
        Edit::Paste(paste) | Edit::Move { paste, .. } | Edit::Restore { paste, .. } => {
            let clipboard = &paste.clipboard;
            let java_entities = clipboard
                .entities()
                .iter()
                .filter(|e| e.get_str("id") != Some(cubit_bedrock::BEDROCK_ENTITY))
                .count();
            if java_entities > 0 {
                return Err(stage_error(format!(
                    "the copy holds {java_entities} Java entities not converted for a Bedrock world"
                )));
            }
            let java =
                clipboard.block_entity_list().iter().filter(|(_, c)| java_block_entity_data(c)).count();
            if java > 0 {
                return Err(stage_error(format!(
                    "the copy holds the data of {java} block entities from a Java world (such as a chest's items), which Cubit cannot write to Bedrock worlds yet"
                )));
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// Everything stored of one Bedrock chunk, with the edits staged ([`crate::bedrock_chunk`]).
fn bedrock_chunk_data(
    world: &cubit_bedrock::World,
    dimension: cubit_bedrock::Dimension,
    at: (i32, i32),
    docs: &BTreeMap<Part, NamedTag>,
) -> Result<ChunkData> {
    let records = crate::bedrock_chunk::records(world, dimension, at)?;
    let bytes = records.as_ref().map_or([0; 3], |(_, b)| *b);
    let chunk = docs.get(&Part::Blocks).map(|d| Chunk::from_nbt(d.clone()));
    let chunk = chunk.transpose().map_err(|e| stage_error(e.to_string()))?;
    let form = records.as_ref().and_then(|(tree, _)| {
        tree.children.iter().find(|c| c.name == "Version")?.value.as_ref()?.trim_end_matches('b').parse().ok()
    });
    let heights = world.data_3d(dimension, at.0, at.1).ok().flatten().map(|d| d.heights);
    let floor = i32::from(cubit_bedrock::lowest_sub_chunk(dimension)) * 16;
    Ok(ChunkData {
        parts: docs
            .iter()
            .map(|(&part, doc)| {
                let bytes = if part == Part::Blocks { bytes[0] } else { bytes[1] };
                Ok(PartData { part, tree: crate::bedrock_chunk::tree(part, doc)?, bytes })
            })
            .collect::<Result<_>>()?,
        sections: chunk.as_ref().map(crate::chunk_data::sections).unwrap_or_default(),
        damage: None,
        surface: heights.and_then(|h| {
            let top = |v: &i16| floor + i32::from(*v) - 1;
            Some((top(h.iter().min()?), top(h.iter().max()?)))
        }),
        data_version: None,
        records: records.map(|(tree, _)| (tree, bytes[2])),
        form,
    })
}

/// Whether a block entity in a Bedrock world's Java document holds Java
/// data: not a Bedrock block entity carried along, and more than the
/// `{id, x, y, z}` a placed block gets, which the game makes its own of.
fn java_block_entity_data(entity: &Compound) -> bool {
    entity.get_str("id") != Some(cubit_bedrock::BEDROCK_BLOCK_ENTITY)
        && entity
            .iter()
            .any(|(k, _)| !matches!(k.to_string_lossy().as_ref(), "id" | "x" | "y" | "z" | "keepPacked"))
}

/// What a staged chunk of a Bedrock world changes from the world's, added
/// to `edits`: each block that differs, as the staged Java state; each
/// Bedrock block entity that is not where the world has it; each biome that
/// differs, as boxes of blocks. Refused for Java block entity data.
fn bedrock_differences(
    dimension: Dimension,
    before: &Chunk,
    after: &Chunk,
    edits: &mut cubit_bedrock::Edits,
) -> Result<()> {
    let (cx, cz) = after.position();
    let version = cubit_bedrock::JAVA_DOCUMENT_VERSION;
    let bd = bedrock_dimension(dimension);
    for section in after.sections() {
        let y0 = section.y * 16;
        for i in 0..4096usize {
            let (x, z, y) = (i % 16, (i / 16) % 16, i32::try_from(i / 256).unwrap_or(0));
            let (Some(now), was) = (after.block(x, y0 + y, z), before.block(x, y0 + y, z)) else { continue };
            let now = cubit_registry::complete(now, version);
            let changed = was.is_none_or(|w| *cubit_registry::complete(w, version) != *now);
            if changed {
                let at = [
                    cx * 16 + i32::try_from(x).unwrap_or(0),
                    y0 + y,
                    cz * 16 + i32::try_from(z).unwrap_or(0),
                ];
                edits.blocks.push(cubit_bedrock::SetBlock { dimension: bd, at, state: now.into_owned() });
            }
        }
        // Runs of one new biome up each column, each one box. A chunk staged by Cubit 0.4.0 has its biomes in cells
        // of 4 x 4 x 4, each as the world's block at its lowest corner was: a cell that still is changes nothing.
        let side = if after.biome_storage() == Some(cubit_chunk::BiomeStorage::Blocks) { 1 } else { 4 };
        for column in 0..256usize {
            let (x, z) = (column % 16, column / 16);
            let changed = |y: i32| {
                let now = after.biome(x, y0 + y, z)?;
                let was =
                    before.biome(x - x % side, y0 + y - y % i32::try_from(side).unwrap_or(1), z - z % side);
                (now != was.unwrap_or_default()).then_some(now)
            };
            let mut y = 0;
            while y < 16 {
                let Some(now) = changed(y) else {
                    y += 1;
                    continue;
                };
                let end = (y..16).take_while(|y| changed(*y) == Some(now)).last().unwrap_or(y);
                let [x, z] =
                    [cx * 16 + i32::try_from(x).unwrap_or(0), cz * 16 + i32::try_from(z).unwrap_or(0)];
                edits.biomes.push(cubit_bedrock::SetBiome {
                    dimension: bd,
                    from: [x, y0 + y, z],
                    to: [x, y0 + end, z],
                    biome: now.to_owned(),
                });
                y = end + 1;
            }
        }
    }
    for entity in after.block_entities() {
        let data = entity.nbt();
        if java_block_entity_data(data) {
            return Err(stage_error(format!(
                "a {} block entity with data in chunk {cx} {cz}: Cubit cannot write Java block entity data to Bedrock worlds yet",
                data.get_str("id").unwrap_or("(no id)")
            )));
        }
        let (Some(at), Some(bedrock)) = (entity.position(), data.get_compound("bedrock")) else { continue };
        let same =
            before.block_entity_at(at).is_some_and(|b| b.nbt().get_compound("bedrock") == Some(bedrock));
        if !same {
            edits.block_entities.push(cubit_bedrock::PutBlockEntity {
                dimension: bd,
                at,
                data: bedrock.clone(),
            });
        }
    }
    // A block that stays and has lost what it held.
    for entity in before.block_entities().filter(|e| e.nbt().get_compound("bedrock").is_some()) {
        let Some(at) = entity.position() else { continue };
        let kept = after.block_entity_at(at).is_some_and(|b| b.nbt().get_compound("bedrock").is_some());
        let local = |v: i32| usize::try_from(v.rem_euclid(16)).unwrap_or(0);
        let block = |c: &Chunk| {
            let b = c.block(local(at[0]), at[1], local(at[2]))?;
            Some(cubit_registry::complete(b, version).into_owned())
        };
        if !kept && block(before) == block(after) {
            edits.emptied.push((bd, at));
        }
    }
    Ok(())
}

/// Runs `work` on every item on all but one of the machine's cores and returns the
/// results in the order of the items, so that what an operation does never
/// depends on how its threads were scheduled. It stops taking items once
/// one fails or `progress` is cancelled, and reports the failure of the
/// earliest item, or [`Error::Cancelled`]. With `count`, each finished item
/// is a step of `progress`.
pub(crate) fn parallel<T: Sync, R: Send>(
    items: &[T],
    progress: &Progress,
    count: bool,
    work: impl Fn(&T) -> Result<R> + Sync,
) -> Result<Vec<R>> {
    // One core is left to the rest of the program, such as an editor drawing its view.
    let cores = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    let threads = cores.saturating_sub(1).max(1).min(items.len());
    let next = AtomicUsize::new(0);
    let stop = AtomicBool::new(false);
    let worker = || {
        let mut out: Vec<(usize, Result<R>)> = Vec::new();
        while !stop.load(Ordering::Relaxed) {
            if progress.is_cancelled() {
                stop.store(true, Ordering::Relaxed);
                break;
            }
            let i = next.fetch_add(1, Ordering::Relaxed);
            let Some(item) = items.get(i) else { break };
            let result = work(item);
            if result.is_err() {
                stop.store(true, Ordering::Relaxed);
            } else if count {
                progress.step();
            }
            out.push((i, result));
        }
        out
    };
    let parts: Vec<Vec<(usize, Result<R>)>> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..threads).map(|_| scope.spawn(worker)).collect();
        handles
            .into_iter()
            .map(|h| h.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic)))
            .collect()
    });
    let mut slots: Vec<Option<Result<R>>> = std::iter::repeat_with(|| None).take(items.len()).collect();
    for (i, result) in parts.into_iter().flatten() {
        slots[i] = Some(result);
    }
    // The earliest failure wins. Items left untaken without one mean the
    // run was cancelled.
    let mut out = Vec::with_capacity(items.len());
    for slot in slots {
        match slot {
            Some(Ok(r)) => out.push(r),
            Some(Err(e)) => return Err(e),
            None => {}
        }
    }
    if out.len() == items.len() {
        return Ok(out);
    }
    Err(Error::Cancelled)
}

/// What smoothing sets in one chunk: blocks, and the block entity data
/// that moves with them (where it goes, the data, and whether the block
/// there is already that block).
#[derive(Default)]
struct Smoothed {
    blocks: Vec<([i32; 3], BlockState)>,
    data: Vec<([i32; 3], Compound, bool)>,
}

/// The blocks smoothing sets in one chunk: each column of the plan whose
/// height changes is stretched (raised) or shrunk (lowered) between the
/// region's bottom and its new height, its top block kept on top, and
/// cleared above; only blocks in the region change. A block's data, such
/// as a chest's contents, moves with it; where raising repeats a block, the
/// lowest copy gets the data and the others are new, empty ones, so nothing
/// is doubled; where lowering merges blocks, one with data is the one kept.
/// What naturalizing sets in one column: below the column's highest grass,
/// dirt or stone in the region (from `top` down to `bottom`), each of those
/// blocks by its depth: grass, three of dirt, stone. Grass under snow is
/// snowy, as the game makes it.
fn naturalize_column(
    chunk: &Chunk,
    test: &crate::region::ChunkTest,
    [x, z]: [i32; 2],
    bottom: i32,
    top: i32,
    out: &mut Vec<([i32; 3], BlockState)>,
) {
    let name_at = |y: i32| chunk.block(local(x), y, local(z)).map(|b| b.name.as_str());
    let natural = |y: i32| test.contains([x, y, z]) && name_at(y).is_some_and(|n| NATURAL.contains(&n));
    let Some(ground) = (bottom..=top).rev().find(|&y| natural(y)) else { return };
    for y in (bottom..=ground).rev().filter(|&y| natural(y)) {
        let target = match ground - y {
            0 => {
                let snowy = matches!(name_at(y + 1), Some("minecraft:snow" | "minecraft:snow_block"));
                let mut grass = BlockState::new("minecraft:grass_block");
                grass.properties.push(("snowy".to_owned(), snowy.to_string()));
                grass
            }
            1..=3 => BlockState::new("minecraft:dirt"),
            _ => BlockState::new("minecraft:stone"),
        };
        let current =
            chunk.block(local(x), y, local(z)).map(|b| cubit_registry::complete(b, chunk.data_version()));
        if current.as_deref() != Some(&cubit_registry::complete(&target, chunk.data_version())) {
            out.push(([x, y, z], target));
        }
    }
}

fn smooth_targets(
    chunk: &Chunk,
    plan: &HashMap<(i32, i32), (i32, i32)>,
    cx: i32,
    cz: i32,
    test: &crate::region::ChunkTest,
    sel: Selection,
) -> Smoothed {
    let air = BlockState::new("minecraft:air");
    let bottom = sel.min[1];
    let data: HashMap<[i32; 3], &Compound> =
        chunk.block_entities().filter_map(|b| Some((b.position()?, b.nbt()))).collect();
    let mut moved: HashSet<[i32; 3]> = HashSet::new();
    let mut out = Smoothed::default();
    for z in cz * 16..cz * 16 + 16 {
        for x in cx * 16..cx * 16 + 16 {
            let Some(&(old, new)) = plan.get(&(x, z)) else { continue };
            if old == new {
                continue;
            }
            let at = |y: i32| chunk.block(local(x), y, local(z)).cloned().unwrap_or_else(|| air.clone());
            // The row of the old column that block `y` of the new one shows:
            // the top stays on top, the rest are spread evenly below it.
            let sample = |y: i32| {
                if y == new || new == bottom {
                    old
                } else {
                    bottom
                        + i32::try_from(
                            i64::from(y - bottom) * i64::from(old - bottom) / i64::from(new - bottom),
                        )
                        .unwrap_or(0)
                }
            };
            for y in bottom..=new {
                // Lowering, each new block stands for a run of old ones; a
                // block with data in the run, such as a chest, is the one
                // kept, so only runs with two of them lose one.
                let first = sample(y);
                let end = if y == new { first + 1 } else { sample(y + 1) };
                let source = (first..end)
                    .find(|&s| data.contains_key(&[x, s, z]) && !moved.contains(&[x, s, z]))
                    .unwrap_or(first);
                if test.contains([x, y, z]) {
                    let state = at(source);
                    let from = [x, source, z];
                    if let Some(d) = data.get(&from)
                        && moved.insert(from)
                    {
                        out.data.push((
                            [x, y, z],
                            (*d).clone(),
                            chunk.block(local(x), y, local(z)) == Some(&state),
                        ));
                    }
                    out.blocks.push(([x, y, z], state));
                }
            }
            for y in new + 1..=old {
                if test.contains([x, y, z]) {
                    out.blocks.push(([x, y, z], air.clone()));
                }
            }
        }
    }
    out
}

/// A set of blocks as a bit per block of each 16-block cube (a chunk
/// section) holding any, with the last cube asked for kept at hand, since
/// a flood's neighbours are mostly in the same one. A cube's bits are in
/// the order of a section's blocks: y, then z, then x.
#[derive(Default)]
struct BitCubes {
    keys: HashMap<[i32; 3], usize>,
    cubes: Vec<([i32; 3], [u64; 64])>,
    last: Option<([i32; 3], usize)>,
}

impl BitCubes {
    fn locate(p: [i32; 3]) -> ([i32; 3], usize) {
        let key = p.map(|v| v.div_euclid(16));
        let [x, y, z] = p.map(|v| v.rem_euclid(16) as usize);
        (key, (y * 16 + z) * 16 + x)
    }

    /// The index of the cube `key`, added when `add` and absent.
    fn find(&mut self, key: [i32; 3], add: bool) -> Option<usize> {
        if let Some((k, i)) = self.last
            && k == key
        {
            return Some(i);
        }
        let i = match self.keys.get(&key) {
            Some(&i) => i,
            None if add => {
                self.cubes.push((key, [0; 64]));
                self.keys.insert(key, self.cubes.len() - 1);
                self.cubes.len() - 1
            }
            None => return None,
        };
        self.last = Some((key, i));
        Some(i)
    }

    /// Adds the blocks of a whole cube.
    fn put(&mut self, key: [i32; 3], bits: [u64; 64]) {
        if let Some(c) = self.find(key, true) {
            for (w, b) in self.cubes[c].1.iter_mut().zip(bits) {
                *w |= b;
            }
        }
    }

    fn insert(&mut self, p: [i32; 3]) {
        let (key, i) = Self::locate(p);
        if let Some(c) = self.find(key, true) {
            self.cubes[c].1[i / 64] |= 1 << (i % 64);
        }
    }

    fn contains(&mut self, p: [i32; 3]) -> bool {
        let (key, i) = Self::locate(p);
        self.find(key, false).is_some_and(|c| self.cubes[c].1[i / 64] & (1 << (i % 64)) != 0)
    }

    /// The blocks reached, `count` of them.
    // Offsets within a cube are 0 to 15.
    #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
    fn into_set(self, count: usize) -> HashSet<[i32; 3]> {
        let mut out = HashSet::with_capacity(count);
        for (key, bits) in self.cubes {
            for (w, &word) in bits.iter().enumerate() {
                let mut word = word;
                while word != 0 {
                    let i = w * 64 + word.trailing_zeros() as usize;
                    word &= word - 1;
                    let (x, z, y) = (i % 16, i / 16 % 16, i / 256);
                    out.insert([key[0] * 16 + x as i32, key[1] * 16 + y as i32, key[2] * 16 + z as i32]);
                }
            }
        }
        out
    }
}

/// The types of the block entities of `before` whose data `chunk` no
/// longer holds anywhere, by their data apart from position: what an
/// operation removed rather than changed nothing or moved.
/// The block entity data a chunk lost and gained, each without its
/// position: data that is still in the chunk, at the same place or another,
/// is neither.
fn data_change(before: Vec<Compound>, chunk: &Chunk) -> (Vec<Compound>, Vec<Compound>) {
    let unplaced = |c: &Compound| {
        let mut c = c.clone();
        for k in ["x", "y", "z", "keepPacked"] {
            c.remove(k);
        }
        c
    };
    let mut after: Vec<Compound> = chunk.block_entities().map(|b| unplaced(b.nbt())).collect();
    let mut lost = Vec::new();
    for c in &before {
        let key = unplaced(c);
        match after.iter().position(|a| *a == key) {
            Some(i) => {
                after.swap_remove(i);
            }
            None => lost.push(key),
        }
    }
    (lost, after)
}

/// The types of the data lost that was gained nowhere: what an operation
/// removes. Data moved to another chunk, as a move or a paste across a
/// chunk border does, is not removed.
fn unmatched(lost: Vec<Compound>, gained: Vec<Compound>) -> Vec<String> {
    let id = |c: &Compound| c.get_str("id").unwrap_or("unknown").to_owned();
    let mut by_id: HashMap<String, Vec<Compound>> = HashMap::new();
    for g in gained {
        by_id.entry(id(&g)).or_default().push(g);
    }
    let mut out = Vec::new();
    for l in lost {
        let kind = id(&l);
        let found = by_id
            .get_mut(&kind)
            .and_then(|same| same.iter().position(|g| *g == l).map(|i| same.swap_remove(i)));
        if found.is_none() {
            out.push(kind);
        }
    }
    out
}

/// An entity's `Pos`.
fn compound_position(c: &Compound) -> Option<[f64; 3]> {
    let list = c.get_list("Pos")?;
    let mut out = [0.0; 3];
    if list.len() != 3 {
        return None;
    }
    for (slot, t) in out.iter_mut().zip(list.iter()) {
        *slot = match t {
            Tag::Double(v) => *v,
            Tag::Float(v) => f64::from(*v),
            _ => return None,
        };
    }
    Some(out)
}

/// Whether an entity stands in a block of the region.
/// Where in its copy a paste takes what it puts at `p` from: the last copy
/// placed that covers it; `None` outside every copy.
fn pasted_source(paste: &Paste, p: [i32; 3]) -> Option<[i32; 3]> {
    let size = paste.clipboard.pasted_size(paste.transform).map(|s| i32::try_from(s).unwrap_or(i32::MAX));
    let at = paste.at.iter().rev().find(|a| (0..3).all(|k| (a[k]..a[k] + size[k]).contains(&p[k])))?;
    let target = [p[0] - at[0], p[1] - at[1], p[2] - at[2]];
    Some(paste.transform.inverse().in_box(target, paste.clipboard.size()))
}

/// The block a paste puts at `p`, from the last copy that covers it, and
/// where in the copy it comes from; `None` where the paste leaves the block
/// alone (outside every copy, a position copied as nothing, or air without
/// `include_air`).
fn pasted_block<'a>(
    paste: &Paste,
    states: &'a [BlockState],
    p: [i32; 3],
) -> Option<(&'a BlockState, [i32; 3])> {
    let source = pasted_source(paste, p)?;
    let state = &states[paste.clipboard.palette_index(source)?];
    if !paste.include_air && is_air(state) {
        return None;
    }
    Some((state, source))
}

/// The box a paste's copies cover.
fn paste_box(paste: &Paste) -> Selection {
    let size =
        paste.clipboard.pasted_size(paste.transform).map(|s| i32::try_from(s).unwrap_or(i32::MAX).max(1));
    let lo = |k: usize| paste.at.iter().map(|a| a[k]).min().unwrap_or(0);
    let hi = |k: usize| paste.at.iter().map(|a| a[k] + size[k] - 1).max().unwrap_or(0);
    Selection::between([lo(0), lo(1), lo(2)], [hi(0), hi(1), hi(2)])
}

/// The chunk an entity's `Pos` is in.
fn cubit_chunk_pos(c: &Compound) -> Option<(i32, i32)> {
    let p = cubit_chunk::Entity::position_of(c)?;
    #[allow(clippy::cast_possible_truncation)]
    Some(((p[0] / 16.0).floor() as i32, (p[2] / 16.0).floor() as i32))
}

/// The block of a chunk at a world position.
#[allow(clippy::cast_sign_loss)] // rem_euclid(16) is 0 to 15.
fn chunk_block(chunk: &Chunk, p: [i32; 3]) -> Option<&BlockState> {
    chunk.block(p[0].rem_euclid(16) as usize, p[1], p[2].rem_euclid(16) as usize)
}

/// The lowest and highest heights a chunk holds blocks at: 0 to 255 in the
/// `Level` layout (before 1.18), else from its lowest to its highest section
/// with blocks (the game stores every section of its height since 1.18); from
/// 0 where the game has still to make what is below.
pub(crate) fn chunk_heights(chunk: &Chunk) -> Option<(i32, i32)> {
    match chunk.layout() {
        cubit_chunk::Layout::Level => Some((0, 255)),
        cubit_chunk::Layout::Flat => {
            let (lo, hi) = chunk.section_range()?;
            let lo = if chunk.awaits_depths() { lo.max(0) } else { lo };
            Some((lo * 16, hi * 16 + 15))
        }
    }
}

fn in_region(e: &cubit_chunk::Entity<'_>, region: &Region) -> bool {
    #[allow(clippy::cast_possible_truncation)]
    e.position().is_some_and(|p| region.contains(p.map(|v| v.floor() as i32)))
}

/// A block entity's x, y and z.
fn entity_position(c: &Compound) -> Option<[i32; 3]> {
    let int = |k: &str| match c.get(k) {
        Some(Tag::Int(v)) => Some(*v),
        _ => None,
    };
    Some([int("x")?, int("y")?, int("z")?])
}

/// What a stage records for a region file that does not exist: the
/// digest of a text no region file starts with. Saving then requires the
/// file still not to exist.
fn absent_digest() -> Digest {
    digest(b"cubit: no such region file")
}

/// A region file's contents as a region; an empty file (the game leaves
/// some) holds no chunks.
fn parse_region(file: &Path, bytes: Vec<u8>) -> Result<RegionFile> {
    let bytes = if bytes.is_empty() { vec![0; 8192] } else { bytes };
    RegionFile::from_file_bytes(file, bytes).map_err(|e| stage_error(format!("{}: {e}", file.display())))
}

fn local(v: i32) -> usize {
    usize::try_from(v.rem_euclid(16)).unwrap_or(0)
}

fn chunk_index(cx: i32, cz: i32) -> Result<ChunkIndex> {
    let r = |v: i32| usize::try_from(v.rem_euclid(32)).unwrap_or(0);
    ChunkIndex::new(r(cx), r(cz)).ok_or_else(|| stage_error("bad chunk index"))
}

/// Whether the chunk can hold blocks at height `y`: a section with blocks
/// there, or, before 1.18, a height within the build limits where the game
/// leaves all-air sections out. Below 0 only where the game has made that land.
fn holds_blocks(chunk: &Chunk, y: i32) -> bool {
    if y < 0 && chunk.awaits_depths() {
        return false;
    }
    match chunk.layout() {
        cubit_chunk::Layout::Flat => chunk.section(y.div_euclid(16)).is_some_and(|s| s.blocks.is_some()),
        cubit_chunk::Layout::Level => {
            let sy = y.div_euclid(16);
            let with_blocks = || chunk.sections().iter().filter(|s| s.blocks.is_some()).map(|s| s.y);
            (0..=15).contains(&sy)
                || matches!((with_blocks().min(), with_blocks().max()), (Some(lo), Some(hi)) if (lo..=hi).contains(&sy))
        }
    }
}

/// A block chunk as Cubit reads it; one from before 1.13 flattened ([`cubit_datafix::legacy::readable_chunk`]).
fn decode(nbt: &[u8], cx: i32, cz: i32) -> Result<Chunk> {
    let doc = cubit_nbt::from_slice_prefix(nbt, Flavor::Java).map_err(|e| stage_error(e.to_string()))?.0;
    cubit_datafix::legacy::readable_chunk(doc).map_err(|e| stage_error(format!("chunk {cx}, {cz}: {e}")))
}

/// Where a chunk is that the game has not upgraded since before 1.13.
fn old_chunk(cx: i32, cz: i32) -> String {
    format!(
        "The chunk at X {}, Z {} is still as a Minecraft before 1.13 saved it, though the world is newer.",
        cx * 16,
        cz * 16
    )
}

/// How a person gets rid of chunks from before 1.13.
const UPGRADE_FIRST: &str = "Minecraft upgrades every chunk with Edit > Optimize World in its world list (a server with --forceUpgrade); or keep such land out of the selection.";

fn parse_chunk_name(path: &Path) -> Option<(i32, i32)> {
    let name = path.file_name()?.to_str()?;
    let rest = name.strip_prefix("c.")?;
    let rest = rest
        .strip_suffix(".z")
        .or_else(|| rest.strip_suffix(".disk"))
        .or_else(|| rest.strip_suffix(".gone"))?;
    let (x, z) = rest.split_once('.')?;
    Some((x.parse().ok()?, z.parse().ok()?))
}

fn side_path(dir: &Path, (area, cx, cz): ChunkKey, kind: &str) -> PathBuf {
    dir.join(area.name()).join(format!("c.{cx}.{cz}.{kind}"))
}

fn write_side(dir: &Path, key: ChunkKey, side: &Side) -> Result<()> {
    match side {
        Side::Disk => write_atomic(&side_path(dir, key, "disk"), &[]),
        Side::Gone => write_atomic(&side_path(dir, key, "gone"), &[]),
        Side::Staged(nbt) => write_z(&side_path(dir, key, "z"), nbt),
    }
}

fn read_side(dir: &Path, key: ChunkKey) -> Result<Side> {
    if side_path(dir, key, "disk").is_file() {
        return Ok(Side::Disk);
    }
    if side_path(dir, key, "gone").is_file() {
        return Ok(Side::Gone);
    }
    read_z(&side_path(dir, key, "z")).map(Side::Staged)
}

fn list_sides(dir: &Path) -> Result<Vec<ChunkKey>> {
    let mut out = Vec::new();
    for area in Area::ALL {
        let Ok(entries) = std::fs::read_dir(dir.join(area.name())) else { continue };
        for entry in entries.flatten() {
            if let Some((cx, cz)) = parse_chunk_name(&entry.path()) {
                out.push((area, cx, cz));
            }
        }
    }
    Ok(out)
}

/// Writes a file whole or not at all: to a temporary name, then renamed.
fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| Error::io(parent, e))?;
    }
    let temp = path.with_extension("partial");
    std::fs::write(&temp, bytes).map_err(|e| Error::io(&temp, e))?;
    std::fs::rename(&temp, path).map_err(|e| Error::io(path, e))
}

fn compress(nbt: &[u8]) -> Result<Vec<u8>> {
    cubit_anvil::Compression::Zlib.compress(nbt).map_err(|e| stage_error(e.to_string()))
}

fn write_z(path: &Path, nbt: &[u8]) -> Result<()> {
    write_atomic(path, &compress(nbt)?)
}

fn read_z(path: &Path) -> Result<Vec<u8>> {
    let data = std::fs::read(path).map_err(|e| Error::io(path, e))?;
    cubit_anvil::Compression::Zlib
        .decompress(&data)
        .map_err(|e| stage_error(format!("{}: {e}", path.display())))
}

fn write_nbt(path: &Path, root: Compound) -> Result<()> {
    let bytes = cubit_nbt::to_vec(&NamedTag::new(Tag::Compound(root)), Flavor::Java)
        .map_err(|e| stage_error(e.to_string()))?;
    write_atomic(path, &bytes)
}

fn read_nbt(path: &Path) -> Result<Compound> {
    let bytes = std::fs::read(path).map_err(|e| Error::io(path, e))?;
    let doc = cubit_nbt::from_slice_prefix(&bytes, Flavor::Java).map_err(|e| stage_error(e.to_string()))?.0;
    doc.tag.as_compound().cloned().ok_or_else(|| stage_error(format!("{} is damaged", path.display())))
}

/// Removes a file; one that is not there is fine.
fn remove_file(path: &Path) -> Result<()> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(Error::io(path, e)),
    }
}

fn remove_dir(dir: &Path) -> Result<()> {
    match std::fs::remove_dir_all(dir) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(Error::io(dir, e)),
    }
}

fn record_to_nbt(r: &Record) -> Compound {
    let mut c = Compound::new();
    let long = |v: u64| Tag::Long(i64::try_from(v).unwrap_or(i64::MAX));
    c.insert("Name", Tag::String(r.summary.name.as_str().into()));
    c.insert("Blocks", long(r.summary.blocks));
    c.insert("Chunks", long(r.summary.chunks));
    c.insert("Ungenerated", long(r.summary.ungenerated));
    if r.summary.awaiting > 0 {
        c.insert("Awaiting", long(r.summary.awaiting));
    }
    if !r.summary.absent.is_empty() {
        let mut absent = Compound::new();
        for (name, n) in &r.summary.absent {
            absent.insert(name.as_str(), long(*n));
        }
        c.insert("Absent", Tag::Compound(absent));
    }
    c.insert("Entities", long(r.summary.entities));
    if !r.summary.removed.is_empty() {
        let mut removed = Compound::new();
        for (id, n) in &r.summary.removed {
            removed.insert(id.as_str(), long(*n));
        }
        c.insert("Removed", Tag::Compound(removed));
    }
    if r.summary.biomes > 0 {
        c.insert("Biomes", long(r.summary.biomes));
    }
    if r.summary.deleted > 0 {
        c.insert("Deleted", long(r.summary.deleted));
        if r.summary.kept > 0 {
            c.insert("Kept", long(r.summary.kept));
        }
    }
    c.insert("Millis", long(r.summary.millis));
    let mut list = List::empty(TagKind::Compound);
    for (area, cx, cz) in &r.chunks {
        let mut e = Compound::new();
        // A block chunk keeps the dimension's name alone, as stages written before entities read.
        e.insert("D", Tag::String(area.name().as_str().into()));
        e.insert("X", Tag::Int(*cx));
        e.insert("Z", Tag::Int(*cz));
        let _ = list.push(Tag::Compound(e));
    }
    c.insert("Changed", Tag::List(list));
    let mut regions = Compound::new();
    for (path, d) in &r.regions {
        regions.insert(path.as_str(), Tag::String(d.to_hex().as_str().into()));
    }
    c.insert("Regions", Tag::Compound(regions));
    c
}

fn record_from_nbt(c: &Compound) -> Option<Record> {
    let long = |k: &str| c.get_i64(k).and_then(|v| u64::try_from(v).ok());
    let counts = |k: &str| -> BTreeMap<String, u64> {
        c.get(k)
            .and_then(Tag::as_compound)
            .map(|r| {
                r.iter()
                    .filter_map(|(k, v)| Some((k.to_string(), u64::try_from(v.as_i64()?).ok()?)))
                    .collect()
            })
            .unwrap_or_default()
    };
    let summary = Summary {
        name: c.get_str("Name")?.to_owned(),
        blocks: long("Blocks")?,
        chunks: long("Chunks")?,
        ungenerated: long("Ungenerated")?,
        // Absent when none was, and from stages written before they were counted.
        awaiting: long("Awaiting").unwrap_or(0),
        absent: counts("Absent"),
        // Absent from stages written before entities were edited.
        entities: long("Entities").unwrap_or(0),
        // Absent from stages written before removed data was counted, and when none was.
        removed: counts("Removed"),
        // Absent from stages written before biomes were edited, and when none changed.
        biomes: long("Biomes").unwrap_or(0),
        // Absent when no chunk was deleted.
        deleted: long("Deleted").unwrap_or(0),
        // Absent from stages written before pruning, and when a prune kept none.
        kept: long("Kept").unwrap_or(0),
        millis: long("Millis")?,
    };
    let mut chunks = Vec::new();
    for e in c.get_list("Changed")?.iter() {
        let e = e.as_compound()?;
        let x = i32::try_from(e.get_i64("X")?).ok()?;
        let z = i32::try_from(e.get_i64("Z")?).ok()?;
        chunks.push((Area::from_name(e.get_str("D")?)?, x, z));
    }
    let mut regions = BTreeMap::new();
    for (path, d) in c.get_compound("Regions")?.iter() {
        regions.insert(path.to_string(), d.as_str().and_then(Digest::from_hex)?);
    }
    Some(Record { summary, chunks, regions })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bedrock_chunk_staged_by_0_4_0_keeps_the_biomes_within_its_cells() {
        let chunk = |version: i32, biomes: &str| {
            let text = format!(
                r#"{{DataVersion: {version}, xPos: 0, zPos: 0, yPos: 0, Status: "minecraft:full", sections: [{{Y: 0b, block_states: {{palette: [{{Name: "minecraft:stone"}}]}}, biomes: {biomes}}}], block_entities: []}}"#
            );
            let doc = cubit_nbt::snbt::parse(&text).unwrap();
            Chunk::from_nbt(cubit_nbt::NamedTag::new(doc)).unwrap()
        };
        // In the world desert at x 3 of every row, within the first cells; plains elsewhere.
        let row = format!("{}L, ", 0x0008_0008_0008_0008_i64).repeat(64);
        let world = chunk(
            cubit_chunk::BLOCK_BIOMES,
            &format!(
                r#"{{palette: ["minecraft:plains", "minecraft:desert"], data: [L; {}]}}"#,
                row.trim_end_matches(", ")
            ),
        );
        assert_eq!(world.biome(3, 9, 9), Some("minecraft:desert"));
        assert_eq!(world.biome(2, 9, 9), Some("minecraft:plains"));
        // Staged in cells, the second of the lowest layer made desert.
        let staged = chunk(5023, r#"{palette: ["minecraft:plains", "minecraft:desert"], data: [L; 2L]}"#);
        assert_eq!(staged.biome(4, 0, 0), Some("minecraft:desert"));
        let mut edits = cubit_bedrock::Edits::default();
        bedrock_differences(Dimension::Overworld, &world, &staged, &mut edits).unwrap();
        assert!(edits.blocks.is_empty());
        let mut boxes: Vec<_> = edits.biomes.iter().map(|b| (b.from, b.to, b.biome.as_str())).collect();
        boxes.sort_unstable();
        let mut wanted: Vec<_> =
            (4..8).flat_map(|x| (0..4).map(move |z| ([x, 0, z], [x, 3, z], "minecraft:desert"))).collect();
        wanted.sort_unstable();
        assert_eq!(boxes, wanted);
    }
}
