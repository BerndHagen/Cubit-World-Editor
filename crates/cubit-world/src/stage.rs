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

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::time::Instant;

use cubit_anvil::{ChunkIndex, Region};
use cubit_chunk::{BlockState, Chunk, Encode};
use cubit_nbt::{Compound, Flavor, List, NamedTag, Tag, TagKind};
use cubit_session::Change;
use cubit_session::hash::{Digest, digest};

use crate::edit::{Replacement, rewrite_region};
use crate::place::place_in_chunk;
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

/// What an operation does to the blocks of a selection.
#[derive(Clone, Debug, PartialEq)]
pub struct Operation {
    /// Shown in the history, such as "Replace stone".
    pub name: String,
    pub dimension: Dimension,
    pub selection: Selection,
    pub pattern: Pattern,
    /// Only blocks matching this change; all blocks without one.
    pub mask: Option<Mask>,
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
        self.run(op, None)
    }

    /// Applies `op` to the staged chunks and records it; undone operations
    /// that were waiting to be redone are dropped. An operation that changes
    /// nothing is not recorded and leaves them.
    pub fn apply(&mut self, op: &Operation) -> Result<Summary> {
        self.pending = Pending::Apply;
        self.write_meta()?;
        let next = self.next_dir();
        remove_dir(&next)?;
        let mut writer = OpWriter { dir: next.clone(), touched: BTreeSet::new(), regions: BTreeMap::new() };
        let summary = self.run(op, Some(&mut writer))?;
        if writer.touched.is_empty() {
            remove_dir(&next)?;
        } else {
            let record = Record {
                summary: summary.clone(),
                chunks: writer.touched.into_iter().collect(),
                regions: writer.regions,
            };
            write_nbt(&next.join("op.dat"), record_to_nbt(&record))?;
        }
        self.finish_pending()?;
        Ok(summary)
    }

    /// Undoes the last applied operation; `None` when there is none.
    pub fn undo(&mut self) -> Result<Option<Summary>> {
        if self.applied == 0 {
            return Ok(None);
        }
        self.pending = Pending::Undo;
        self.write_meta()?;
        self.finish_pending()?;
        Ok(Some(self.history[self.applied].summary.clone()))
    }

    /// Redoes the next undone operation; `None` when there is none.
    pub fn redo(&mut self) -> Result<Option<Summary>> {
        if self.applied == self.history.len() {
            return Ok(None);
        }
        self.pending = Pending::Redo;
        self.write_meta()?;
        self.finish_pending()?;
        Ok(Some(self.history[self.applied - 1].summary.clone()))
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
    fn run(&self, op: &Operation, mut writer: Option<&mut OpWriter>) -> Result<Summary> {
        let started = Instant::now();
        let mut summary = Summary { name: op.name.clone(), ..Summary::default() };
        let mut regions = RegionCache::default();
        let mut changed: BTreeSet<(i32, i32)> = BTreeSet::new();
        let mut neighbours: BTreeMap<(i32, i32), Vec<[i32; 3]>> = BTreeMap::new();
        let sel = op.selection;
        for (cx, cz) in sel.chunks() {
            let Some(mut chunk) = self.current_chunk(op.dimension, cx, cz, &mut regions)? else {
                summary.ungenerated += 1;
                continue;
            };
            let mut blocks: Vec<([i32; 3], &BlockState)> = Vec::new();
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
                        let current = chunk.block(local(x), y, local(z));
                        if let Some(mask) = &op.mask {
                            let current = current.unwrap_or(&air);
                            let current = cubit_registry::complete(current, chunk.data_version());
                            if !mask.matches(&current) {
                                continue;
                            }
                        }
                        blocks.push(([x, y, z], op.pattern.pick([x, y, z])));
                    }
                }
            }
            let placed = place_in_chunk(&mut chunk, blocks)?;
            if placed.changed == 0 {
                continue;
            }
            summary.blocks += placed.changed as u64;
            changed.insert((cx, cz));
            for p in placed.outside {
                neighbours.entry((p[0].div_euclid(16), p[2].div_euclid(16))).or_default().push(p);
            }
            if let Some(writer) = writer.as_deref_mut() {
                self.stage_chunk(writer, op.dimension, &chunk, &mut regions)?;
            }
        }
        // Neighbours across chunk borders, in a second pass so that a chunk
        // changed above gets its requests on top of its new state.
        for ((cx, cz), positions) in neighbours {
            // A chunk changed above is read in its new, staged state; during a
            // preview in its old one, which is the same chunk, counted once.
            let Some(mut chunk) = self.current_chunk(op.dimension, cx, cz, &mut regions)? else {
                continue;
            };
            let added = chunk.request_shape_updates(positions).map_err(|e| stage_error(e.to_string()))?;
            if added == 0 {
                continue;
            }
            changed.insert((cx, cz));
            if let Some(writer) = writer.as_deref_mut() {
                self.stage_chunk(writer, op.dimension, &chunk, &mut regions)?;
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
        regions: &mut RegionCache,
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
    /// the operation first.
    fn stage_chunk(
        &self,
        writer: &mut OpWriter,
        dimension: Dimension,
        chunk: &Chunk,
        regions: &mut RegionCache,
    ) -> Result<()> {
        let (cx, cz) = chunk.position();
        let key = (dimension, cx, cz);
        let current = self.chunk_path(dimension, cx, cz);
        if writer.touched.insert(key) {
            let before = if current.is_file() { Side::Staged(read_z(&current)?) } else { Side::Disk };
            write_side(&writer.dir.join("before"), key, &before)?;
            // The digest the commit will check: the region as it is now, read
            // by the first operation in effect to stage from it.
            let folder = dimension.region_folder(self.world_version);
            let path = format!("{folder}/r.{}.{}.mca", cx.div_euclid(32), cz.div_euclid(32));
            if !self.regions().contains_key(&path) && !writer.regions.contains_key(&path) {
                let digest = regions.digest(&self.world, &path)?;
                writer.regions.insert(path, digest);
            }
        }
        let encoded = chunk.to_nbt(Encode::Changed).map_err(|e| stage_error(e.to_string()))?;
        let nbt = cubit_nbt::to_vec(&encoded, Flavor::Java).map_err(|e| stage_error(e.to_string()))?;
        write_side(&writer.dir.join("after"), key, &Side::Staged(nbt.clone()))?;
        write_z(&current, &nbt)
    }

    // ----- undo, redo, recovery

    fn finish_pending(&mut self) -> Result<()> {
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
                self.restore(n, "before")?;
                self.applied = n - 1;
            }
            Pending::Redo => {
                let n = self.applied + 1;
                self.restore(n, "after")?;
                self.applied = n;
            }
        }
        self.pending = Pending::None;
        self.write_meta()
    }

    /// Puts the chunks of operation `n` into the state of one side. Running
    /// it again gives the same result, so a crash midway is finished by
    /// running it again.
    fn restore(&self, n: usize, side: &str) -> Result<()> {
        let record = &self.history[n - 1];
        for &key in &record.chunks {
            self.put(key, read_side(&self.op_dir(n).join(side), key)?)?;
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
        self.finish_pending()?;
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

/// Records the chunks one operation changes.
struct OpWriter {
    dir: PathBuf,
    touched: BTreeSet<(Dimension, i32, i32)>,
    /// Region files this operation is the first to stage from, with digests.
    regions: BTreeMap<String, Digest>,
}

/// Region files read during one operation, each with the digest of the
/// very bytes its chunks are read from.
#[derive(Default)]
struct RegionCache {
    regions: HashMap<String, Option<(Region, Digest)>>,
}

impl RegionCache {
    fn region(&mut self, world: &Path, path: &str) -> Result<Option<&(Region, Digest)>> {
        if !self.regions.contains_key(path) {
            let file = world.join(path);
            let region = match std::fs::read(&file) {
                Ok(bytes) => {
                    let d = digest(&bytes);
                    Some((Region::from_file_bytes(&file, bytes).map_err(|e| stage_error(e.to_string()))?, d))
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                Err(e) => return Err(Error::io(&file, e)),
            };
            self.regions.insert(path.to_owned(), region);
        }
        Ok(self.regions.get(path).and_then(Option::as_ref))
    }

    /// The world's stored chunk, decompressed; `None` when not generated.
    fn world_chunk(&mut self, world: &Path, folder: &str, cx: i32, cz: i32) -> Result<Option<Vec<u8>>> {
        let path = format!("{folder}/r.{}.{}.mca", cx.div_euclid(32), cz.div_euclid(32));
        let Some((region, _)) = self.region(world, &path)? else { return Ok(None) };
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
    fn digest(&mut self, world: &Path, path: &str) -> Result<Digest> {
        self.region(world, path)?.map(|(_, d)| *d).ok_or_else(|| stage_error(format!("{path} is gone")))
    }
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

fn write_z(path: &Path, nbt: &[u8]) -> Result<()> {
    let data = cubit_anvil::Compression::Zlib.compress(nbt).map_err(|e| stage_error(e.to_string()))?;
    write_atomic(path, &data)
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
