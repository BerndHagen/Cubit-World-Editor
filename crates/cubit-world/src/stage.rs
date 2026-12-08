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

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Instant;

use cubit_anvil::{ChunkIndex, Region};
use cubit_chunk::{BlockState, Chunk, Encode};
use cubit_nbt::{Compound, Flavor, List, NamedTag, Tag, TagKind};
use cubit_session::Change;
use cubit_session::hash::{Digest, digest};

use crate::clipboard::{Clipboard, MAX_BLOCKS, NOTHING, is_air};
use crate::edit::{Replacement, rewrite_region};
use crate::place::place_in_chunk;
use crate::transform::Transform;
use crate::{Dimension, Error, Result, data_version};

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

    fn pick(&self, [x, y, z]: [i32; 3]) -> &BlockState {
        if self.entries.len() == 1 {
            return &self.entries[0].0;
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
        for (state, weight) in &self.entries {
            if point < u64::from(*weight) {
                return state;
            }
            point -= u64::from(*weight);
        }
        &self.entries[self.entries.len() - 1].0
    }
}

/// Which blocks an operation may change: a block matches an entry with its
/// name and every property the entry gives, so `oak_log` matches every log
/// and `oak_log[axis=x]` only those lying east to west.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mask {
    states: Vec<BlockState>,
}

impl Mask {
    pub fn new(states: Vec<BlockState>) -> Self {
        Self { states }
    }

    fn matches(&self, block: &BlockState) -> bool {
        self.states.iter().any(|m| {
            m.name == block.name && m.properties.iter().all(|(k, v)| block.property(k) == Some(v.as_str()))
        })
    }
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

    fn begin(&self, total: usize) {
        self.done.store(0, Ordering::Relaxed);
        self.total.store(total as u64, Ordering::Relaxed);
    }

    fn step(&self) {
        self.done.fetch_add(1, Ordering::Relaxed);
    }
}

/// Nothing follows the operation.
static UNWATCHED: Progress =
    Progress { done: AtomicU64::new(0), total: AtomicU64::new(0), cancelled: AtomicBool::new(false) };

/// What an operation does to the blocks of a selection.
#[derive(Clone, Debug, PartialEq)]
pub struct Operation {
    /// Shown in the history, such as "Replace stone".
    pub name: String,
    pub dimension: Dimension,
    /// The blocks it may change: the box filled, or the box pasted into.
    pub selection: Selection,
    pub edit: Edit,
}

/// How an operation changes its selection.
#[derive(Clone, Debug, PartialEq)]
pub enum Edit {
    /// Every block set to the pattern, only where the mask matches when
    /// there is one.
    Fill { pattern: Pattern, mask: Option<Mask> },
    /// Copied blocks, turned and mirrored, with their block entities.
    Paste(Paste),
}

/// Copied blocks placed with their lowest corner at the selection's.
#[derive(Clone, Debug, PartialEq)]
pub struct Paste {
    pub clipboard: Arc<Clipboard>,
    pub transform: Transform,
    /// Whether the copy's air replaces what is there; without, it leaves it.
    pub include_air: bool,
}

impl Operation {
    pub fn fill(
        name: impl Into<String>,
        dimension: Dimension,
        selection: Selection,
        pattern: Pattern,
        mask: Option<Mask>,
    ) -> Self {
        Self { name: name.into(), dimension, selection, edit: Edit::Fill { pattern, mask } }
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
            name: name.into(),
            dimension,
            selection: Selection::between(at, far),
            edit: Edit::Paste(Paste { clipboard, transform, include_air }),
        }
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
    pub millis: u64,
}

/// One applied operation in the history.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub summary: Summary,
    /// The chunks it changed.
    pub chunks: Vec<(Dimension, i32, i32)>,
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
    world: PathBuf,
    world_version: i32,
    applied: usize,
    pending: Pending,
    /// Every recorded operation, applied or undone, oldest first.
    history: Vec<Record>,
}

/// A chunk's state at one side of an operation.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Side {
    /// As the world has it on disk.
    Disk,
    /// This NBT document, uncompressed.
    Staged(Vec<u8>),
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
        let world_version = data_version(world)?
            .ok_or_else(|| stage_error("level.dat has no data version; Cubit edits worlds from 1.13 on"))?;
        std::fs::create_dir_all(dir).map_err(|e| Error::io(dir, e))?;
        let mut stage = Self {
            dir: dir.to_owned(),
            world: world.to_owned(),
            world_version,
            applied: 0,
            pending: Pending::None,
            history: Vec::new(),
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
        let volume = selection.volume();
        if volume > MAX_BLOCKS {
            return Err(stage_error(format!(
                "the box holds {volume} blocks; Cubit copies at most {MAX_BLOCKS} at once"
            )));
        }
        let span = |i: usize| u32::try_from(selection.max[i] - selection.min[i] + 1).unwrap_or(0);
        let size = [span(0), span(1), span(2)];
        let regions = RegionCache::default();
        let chunks: Vec<(i32, i32)> = selection.chunks().collect();
        progress.begin(chunks.len());
        // Each chunk's part of the box, y then z then x, with its own palette.
        type Part = (Vec<BlockState>, Vec<u16>, Vec<([i32; 3], Compound)>);
        let parts: Vec<Part> = parallel(&chunks, progress, true, |&(cx, cz)| {
            let x0 = selection.min[0].max(cx * 16);
            let x1 = selection.max[0].min(cx * 16 + 15);
            let z0 = selection.min[2].max(cz * 16);
            let z1 = selection.max[2].min(cz * 16 + 15);
            let Some(chunk) = self.current_chunk(dimension, cx, cz, &regions)? else {
                let n = (selection.max[1] - selection.min[1] + 1) * (z1 - z0 + 1) * (x1 - x0 + 1);
                return Ok((Vec::new(), vec![NOTHING; usize::try_from(n).unwrap_or(0)], Vec::new()));
            };
            let air = BlockState::new("minecraft:air");
            let mut palette: Vec<BlockState> = Vec::new();
            let mut lookup: HashMap<BlockState, u16> = HashMap::new();
            let mut cells = Vec::new();
            for y in selection.min[1]..=selection.max[1] {
                let inside = holds_blocks(&chunk, y);
                for z in z0..=z1 {
                    for x in x0..=x1 {
                        if !inside {
                            cells.push(NOTHING);
                            continue;
                        }
                        let state = chunk.block(local(x), y, local(z)).unwrap_or(&air);
                        let state = cubit_registry::complete(state, chunk.data_version()).into_owned();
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
                    let p = b.position()?;
                    let inside = (0..3).all(|i| (selection.min[i]..=selection.max[i]).contains(&p[i]));
                    inside.then(|| {
                        (
                            [p[0] - selection.min[0], p[1] - selection.min[1], p[2] - selection.min[2]],
                            b.nbt().clone(),
                        )
                    })
                })
                .collect();
            Ok((palette, cells, entities))
        })?;
        // One palette for the whole box, in the order of the chunks.
        let mut palette: Vec<BlockState> = Vec::new();
        let mut lookup: HashMap<BlockState, u16> = HashMap::new();
        let total = usize::try_from(volume).map_err(|_| stage_error("the box is too large"))?;
        let mut indices = vec![NOTHING; total];
        let mut block_entities = Vec::new();
        let [sx, _, sz] = size.map(|s| s as usize);
        for (&(cx, cz), (part_palette, cells, entities)) in chunks.iter().zip(parts) {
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
        Ok(Clipboard::new(size, palette, indices, block_entities, self.world_version))
    }

    /// The staged NBT document of a chunk, when it differs from the world's;
    /// what a viewer of the staged world shows.
    pub fn staged_chunk(&self, dimension: Dimension, cx: i32, cz: i32) -> Result<Option<Vec<u8>>> {
        staged_chunk_in(&self.dir, dimension, cx, cz)
    }

    /// The changes that write every staged chunk into the world, for a
    /// [`cubit_session::Session`] to commit. Fails when a region file the
    /// game changed since its chunks were staged would be overwritten.
    pub fn changes(&self) -> Result<Vec<Change>> {
        let mut by_region: BTreeMap<(Dimension, i32, i32), Vec<StagedChunk>> = BTreeMap::new();
        for dimension in Dimension::ALL {
            let dir = self.dir.join("chunks").join(dimension.name());
            let Ok(entries) = std::fs::read_dir(&dir) else { continue };
            for entry in entries {
                let path = entry.map_err(|e| Error::io(&dir, e))?.path();
                let Some((cx, cz)) = parse_chunk_name(&path) else { continue };
                by_region.entry((dimension, cx.div_euclid(32), cz.div_euclid(32))).or_default().push((
                    cx,
                    cz,
                    read_z(&path)?,
                ));
            }
        }
        let mut changes = Vec::new();
        for ((dimension, rx, rz), chunks) in by_region {
            let folder = dimension.region_folder(self.world_version);
            let path = format!("{folder}/r.{rx}.{rz}.mca");
            let file = self.world.join(&path);
            let bytes = std::fs::read(&file).map_err(|e| Error::io(&file, e))?;
            let read_digest = digest(&bytes);
            let regions = self.regions();
            let staged_from = regions
                .get(&path)
                .ok_or_else(|| stage_error(format!("{path} has staged chunks but no recorded digest")))?;
            if read_digest != *staged_from {
                return Err(stage_error(format!(
                    "{path} changed since its chunks were staged, perhaps in the game; saving would overwrite that"
                )));
            }
            // The same bytes the digest was taken of.
            let region = Region::from_file_bytes(&file, bytes).map_err(|e| stage_error(e.to_string()))?;
            let mut replaced = BTreeMap::new();
            for (cx, cz, nbt) in chunks {
                let index = chunk_index(cx, cz)?;
                let stored = region
                    .chunk(index)
                    .map_err(|e| stage_error(e.to_string()))?
                    .ok_or_else(|| stage_error(format!("chunk {cx}, {cz} is gone from {path}")))?;
                replaced.insert(
                    index,
                    Replacement { nbt, compression: stored.compression, was_external: stored.external },
                );
            }
            changes.extend(rewrite_region(
                &self.world,
                &folder,
                path,
                cubit_session::Base::Is(*staged_from),
                &region,
                &replaced,
            )?);
        }
        Ok(changes)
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
        let regions = RegionCache::default();
        let staged_regions = self.regions();
        let sel = op.selection;
        // A paste turns each state of the copy once.
        let pasted: Option<Pasted<'_>> = match &op.edit {
            Edit::Paste(paste) => {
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
            Edit::Fill { .. } => None,
        };
        let chunks: Vec<(i32, i32)> = sel.chunks().collect();
        progress.begin(chunks.len());
        let outcomes = parallel(&chunks, progress, true, |&(cx, cz)| {
            let Some(mut chunk) = self.current_chunk(op.dimension, cx, cz, &regions)? else {
                return Ok(Outcome::Ungenerated);
            };
            let mut blocks: Vec<([i32; 3], &BlockState)> = Vec::new();
            let mut entities: Vec<Compound> = Vec::new();
            // Positions given block entity data where the block itself stays.
            let mut same_block: HashSet<[i32; 3]> = HashSet::new();
            let x0 = sel.min[0].max(cx * 16);
            let x1 = sel.max[0].min(cx * 16 + 15);
            let z0 = sel.min[2].max(cz * 16);
            let z1 = sel.max[2].min(cz * 16 + 15);
            let air = BlockState::new("minecraft:air");
            for y in sel.min[1]..=sel.max[1] {
                if !holds_blocks(&chunk, y) {
                    continue;
                }
                for z in z0..=z1 {
                    for x in x0..=x1 {
                        match (&op.edit, &pasted) {
                            (Edit::Fill { pattern, mask }, _) => {
                                if let Some(mask) = mask {
                                    let current = chunk.block(local(x), y, local(z)).unwrap_or(&air);
                                    let current = cubit_registry::complete(current, chunk.data_version());
                                    if !mask.matches(&current) {
                                        continue;
                                    }
                                }
                                blocks.push(([x, y, z], pattern.pick([x, y, z])));
                            }
                            (Edit::Paste(_), Some((paste, states, copied))) => {
                                let target = [x - sel.min[0], y - sel.min[1], z - sel.min[2]];
                                let source = paste.transform.inverse().in_box(target, paste.clipboard.size());
                                let Some(i) = paste.clipboard.palette_index(source) else { continue };
                                let state = &states[i];
                                if !paste.include_air && is_air(state) {
                                    continue;
                                }
                                blocks.push(([x, y, z], state));
                                if let Some(data) = copied.get(&source) {
                                    entities.push(Clipboard::placed_entity(data, [x, y, z]));
                                    let stored = cubit_registry::for_storage(state, chunk.data_version());
                                    if chunk.block(local(x), y, local(z)) == Some(&stored) {
                                        same_block.insert([x, y, z]);
                                    }
                                }
                            }
                            (Edit::Paste(_), None) => {}
                        }
                    }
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
            if placed.changed == 0 && data_changed == 0 {
                return Ok(Outcome::Unchanged);
            }
            if let Some(writer) = writer {
                self.stage_chunk(writer, op.dimension, &chunk, &regions, &staged_regions)?;
            }
            Ok(Outcome::Changed { blocks: placed.changed as u64 + data_changed, outside: placed.outside })
        })?;
        let mut changed: BTreeSet<(i32, i32)> = BTreeSet::new();
        let mut neighbours: BTreeMap<(i32, i32), Vec<[i32; 3]>> = BTreeMap::new();
        for (&(cx, cz), outcome) in chunks.iter().zip(outcomes) {
            match outcome {
                Outcome::Ungenerated => summary.ungenerated += 1,
                Outcome::Unchanged => {}
                Outcome::Changed { blocks, outside } => {
                    summary.blocks += blocks;
                    changed.insert((cx, cz));
                    for p in outside {
                        neighbours.entry((p[0].div_euclid(16), p[2].div_euclid(16))).or_default().push(p);
                    }
                }
            }
        }
        // Neighbours across chunk borders, in a second pass so that a chunk
        // changed above gets its requests on top of its new state. Each
        // chunk's requests are in the order the first pass made them.
        let neighbours: Vec<(ChunkPos, Vec<[i32; 3]>)> = neighbours.into_iter().collect();
        let fitted = parallel(&neighbours, progress, false, |((cx, cz), positions)| {
            // A chunk changed above is read in its new, staged state; during a
            // preview in its old one, which is the same chunk, counted once.
            let Some(mut chunk) = self.current_chunk(op.dimension, *cx, *cz, &regions)? else {
                return Ok(false);
            };
            let added = chunk
                .request_shape_updates(positions.iter().copied())
                .map_err(|e| stage_error(e.to_string()))?;
            if added == 0 {
                return Ok(false);
            }
            if let Some(writer) = writer {
                self.stage_chunk(writer, op.dimension, &chunk, &regions, &staged_regions)?;
            }
            Ok(true)
        })?;
        for ((key, _), fitted) in neighbours.iter().zip(fitted) {
            if fitted {
                changed.insert(*key);
            }
        }
        summary.chunks = changed.len() as u64;
        summary.millis = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        Ok(summary)
    }

    /// The chunk as the stage has it now: staged, else from the world;
    /// `None` when the game has not generated it.
    fn current_chunk(
        &self,
        dimension: Dimension,
        cx: i32,
        cz: i32,
        regions: &RegionCache,
    ) -> Result<Option<Chunk>> {
        let nbt = match self.staged_chunk(dimension, cx, cz)? {
            Some(nbt) => nbt,
            None => match regions.world_chunk(
                &self.world,
                &dimension.region_folder(self.world_version),
                cx,
                cz,
            )? {
                Some(nbt) => nbt,
                None => return Ok(None),
            },
        };
        decode(&nbt, cx, cz).map(Some)
    }

    /// Writes a chunk's new state into the stage, recording its state before
    /// the operation first. `staged_regions` are the region files operations
    /// in effect staged from already, as [`Stage::regions`] gives them.
    fn stage_chunk(
        &self,
        writer: &OpWriter,
        dimension: Dimension,
        chunk: &Chunk,
        regions: &RegionCache,
        staged_regions: &BTreeMap<String, Digest>,
    ) -> Result<()> {
        let (cx, cz) = chunk.position();
        let key = (dimension, cx, cz);
        let current = self.chunk_path(dimension, cx, cz);
        let first = writer.touched.lock().unwrap_or_else(PoisonError::into_inner).insert(key);
        if first {
            let before = if current.is_file() { Side::Staged(read_z(&current)?) } else { Side::Disk };
            write_side(&writer.dir.join("before"), key, &before)?;
            // The digest the commit will check: the region as it is now, read
            // by the first operation in effect to stage from it.
            let folder = dimension.region_folder(self.world_version);
            let path = format!("{folder}/r.{}.{}.mca", cx.div_euclid(32), cz.div_euclid(32));
            if !staged_regions.contains_key(&path) {
                let digest = regions.digest(&self.world, &path)?;
                writer.regions.lock().unwrap_or_else(PoisonError::into_inner).entry(path).or_insert(digest);
            }
        }
        let encoded = chunk.to_nbt(Encode::Changed).map_err(|e| stage_error(e.to_string()))?;
        let nbt = cubit_nbt::to_vec(&encoded, Flavor::Java).map_err(|e| stage_error(e.to_string()))?;
        // The same bytes twice: the operation's "after" and the chunk as staged now.
        let data = compress(&nbt)?;
        write_atomic(&side_path(&writer.dir.join("after"), key, false), &data)?;
        write_atomic(&current, &data)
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
    fn put(&self, (dimension, cx, cz): (Dimension, i32, i32), side: Side) -> Result<()> {
        let path = self.chunk_path(dimension, cx, cz);
        match side {
            Side::Disk => match std::fs::remove_file(&path) {
                Ok(()) => Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(e) => Err(Error::io(&path, e)),
            },
            Side::Staged(nbt) => write_z(&path, &nbt),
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

    fn chunk_path(&self, dimension: Dimension, cx: i32, cz: i32) -> PathBuf {
        chunk_path_in(&self.dir, dimension, cx, cz)
    }

    fn write_meta(&self) -> Result<()> {
        let mut root = Compound::new();
        root.insert("Version", Tag::Int(1));
        root.insert("World", Tag::String(self.world.to_string_lossy().as_ref().into()));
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
        Ok(())
    }
}

fn chunk_path_in(dir: &Path, dimension: Dimension, cx: i32, cz: i32) -> PathBuf {
    dir.join("chunks").join(dimension.name()).join(format!("c.{cx}.{cz}.z"))
}

/// A chunk's staged NBT document in the stage folder `dir`, without opening
/// the stage: for a viewer that shows the staged world while the stage is
/// used elsewhere. Staged files are replaced whole, so a read sees the chunk
/// before or after an edit, never half of one.
pub fn staged_chunk_in(dir: &Path, dimension: Dimension, cx: i32, cz: i32) -> Result<Option<Vec<u8>>> {
    let path = chunk_path_in(dir, dimension, cx, cz);
    match std::fs::read(&path) {
        Ok(data) => cubit_anvil::Compression::Zlib
            .decompress(&data)
            .map(Some)
            .map_err(|e| stage_error(format!("{}: {e}", path.display()))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(Error::io(&path, e)),
    }
}

/// A staged chunk's position and NBT document.
type StagedChunk = (i32, i32, Vec<u8>);

/// Records the chunks one operation changes; shared by its threads.
struct OpWriter {
    dir: PathBuf,
    touched: Mutex<BTreeSet<(Dimension, i32, i32)>>,
    /// Region files this operation is the first to stage from, with digests.
    regions: Mutex<BTreeMap<String, Digest>>,
}

/// A chunk's x and z.
type ChunkPos = (i32, i32);

/// A paste being run: the paste, its states turned, and the copied block
/// entities by position.
type Pasted<'a> = (&'a Paste, Vec<BlockState>, HashMap<[i32; 3], &'a Compound>);

/// What the first pass of an operation did to one chunk.
enum Outcome {
    Ungenerated,
    Unchanged,
    Changed { blocks: u64, outside: Vec<[i32; 3]> },
}

/// A region file as read once for an operation: absent, or its contents and
/// the digest of those very bytes; or why it could not be read.
type LoadedRegion = std::result::Result<Option<(Region, Digest)>, String>;

/// Region files read during one operation, each read once however many
/// threads ask for it, with the digest of the very bytes its chunks are
/// read from.
#[derive(Default)]
struct RegionCache {
    regions: Mutex<HashMap<String, Arc<OnceLock<LoadedRegion>>>>,
}

impl RegionCache {
    fn region(&self, world: &Path, path: &str) -> Result<Arc<OnceLock<LoadedRegion>>> {
        let slot = Arc::clone(
            self.regions.lock().unwrap_or_else(PoisonError::into_inner).entry(path.to_owned()).or_default(),
        );
        // Read outside the map's lock; a second thread asking waits for this read.
        let loaded = slot.get_or_init(|| {
            let file = world.join(path);
            match std::fs::read(&file) {
                Ok(bytes) => {
                    let d = digest(&bytes);
                    Region::from_file_bytes(&file, bytes).map(|r| Some((r, d))).map_err(|e| e.to_string())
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

    /// The digest of the region file as its chunks were read.
    fn digest(&self, world: &Path, path: &str) -> Result<Digest> {
        let slot = self.region(world, path)?;
        match slot.get() {
            Some(Ok(Some((_, d)))) => Ok(*d),
            _ => Err(stage_error(format!("{path} is gone"))),
        }
    }
}

/// Runs `work` on every item on all but one of the machine's cores and returns the
/// results in the order of the items, so that what an operation does never
/// depends on how its threads were scheduled. It stops taking items once
/// one fails or `progress` is cancelled, and reports the failure of the
/// earliest item, or [`Error::Cancelled`]. With `count`, each finished item
/// is a step of `progress`.
fn parallel<T: Sync, R: Send>(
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

/// A block entity's x, y and z.
fn entity_position(c: &Compound) -> Option<[i32; 3]> {
    let int = |k: &str| match c.get(k) {
        Some(Tag::Int(v)) => Some(*v),
        _ => None,
    };
    Some([int("x")?, int("y")?, int("z")?])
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
/// leaves all-air sections out.
fn holds_blocks(chunk: &Chunk, y: i32) -> bool {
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

fn decode(nbt: &[u8], cx: i32, cz: i32) -> Result<Chunk> {
    let doc = cubit_nbt::from_slice_prefix(nbt, Flavor::Java).map_err(|e| stage_error(e.to_string()))?.0;
    Chunk::from_nbt(doc).map_err(|e| stage_error(format!("chunk {cx}, {cz}: {e}")))
}

fn parse_chunk_name(path: &Path) -> Option<(i32, i32)> {
    let name = path.file_name()?.to_str()?;
    let rest = name.strip_prefix("c.")?;
    let rest = rest.strip_suffix(".z").or_else(|| rest.strip_suffix(".disk"))?;
    let (x, z) = rest.split_once('.')?;
    Some((x.parse().ok()?, z.parse().ok()?))
}

fn side_path(dir: &Path, (dimension, cx, cz): (Dimension, i32, i32), disk: bool) -> PathBuf {
    dir.join(dimension.name()).join(format!("c.{cx}.{cz}.{}", if disk { "disk" } else { "z" }))
}

fn write_side(dir: &Path, key: (Dimension, i32, i32), side: &Side) -> Result<()> {
    match side {
        Side::Disk => write_atomic(&side_path(dir, key, true), &[]),
        Side::Staged(nbt) => write_z(&side_path(dir, key, false), nbt),
    }
}

fn read_side(dir: &Path, key: (Dimension, i32, i32)) -> Result<Side> {
    if side_path(dir, key, true).is_file() {
        return Ok(Side::Disk);
    }
    read_z(&side_path(dir, key, false)).map(Side::Staged)
}

fn list_sides(dir: &Path) -> Result<Vec<(Dimension, i32, i32)>> {
    let mut out = Vec::new();
    for dimension in Dimension::ALL {
        let Ok(entries) = std::fs::read_dir(dir.join(dimension.name())) else { continue };
        for entry in entries.flatten() {
            if let Some((cx, cz)) = parse_chunk_name(&entry.path()) {
                out.push((dimension, cx, cz));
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
    c.insert("Millis", long(r.summary.millis));
    let mut list = List::empty(TagKind::Compound);
    for (dimension, cx, cz) in &r.chunks {
        let mut e = Compound::new();
        e.insert("D", Tag::String(dimension.name().into()));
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
    let summary = Summary {
        name: c.get_str("Name")?.to_owned(),
        blocks: long("Blocks")?,
        chunks: long("Chunks")?,
        ungenerated: long("Ungenerated")?,
        millis: long("Millis")?,
    };
    let mut chunks = Vec::new();
    for e in c.get_list("Changed")?.iter() {
        let e = e.as_compound()?;
        let x = i32::try_from(e.get_i64("X")?).ok()?;
        let z = i32::try_from(e.get_i64("Z")?).ok()?;
        chunks.push((Dimension::from_name(e.get_str("D")?)?, x, z));
    }
    let mut regions = BTreeMap::new();
    for (path, d) in c.get_compound("Regions")?.iter() {
        regions.insert(path.to_string(), d.as_str().and_then(Digest::from_hex)?);
    }
    Some(Record { summary, chunks, regions })
}
