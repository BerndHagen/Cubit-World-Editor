//! Edits that turn into journal changes. Commit them through a
//! [`cubit_session::Session`], which locks the world, backs it up and makes
//! the commit survive a crash.

use std::borrow::Cow;
use std::collections::{BTreeMap, btree_map};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use cubit_anvil::{ChunkIndex, Compression, Region, RegionBuilder, StoredChunk};
use cubit_chunk::{BlockState, Chunk, ChunkError, Encode};
use cubit_nbt::{Compound, Flavor, Tag};
use cubit_registry::PlacedBlockEntity;
use cubit_session::hash::digest;
use cubit_session::{Base, Change};

use crate::{Dimension, Error, Result, data_version};

fn edit_error(reason: impl Into<String>) -> Error {
    Error::Edit { reason: reason.into() }
}

/// The block itself and its six neighbours.
const AROUND: [[i32; 3]; 7] =
    [[0, 0, 0], [1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]];

/// Sets one block, returning the changes that write it: the region files of
/// the chunks it changes and, when a chunk is or was too large for its
/// region, its `.mcc` file.
///
/// Every other chunk keeps its stored bytes. A changed chunk keeps its
/// compression and every field the chunk model does not change. The game is
/// asked to bring the edited chunk up to date when it loads it, the way it
/// does after placing a block itself:
///
/// - light is computed again ([`Chunk::request_relight`]);
/// - height maps are left out, so the game computes them
///   ([`Chunk::drop_heightmaps`]);
/// - the block and its six neighbours, in this chunk or the next, are fitted
///   to each other: fences connect, a chest leaves its partner
///   ([`Chunk::request_shape_update`]). 1.13 does not do this for chunks it
///   has finished, and keeps shapes as they were.
///
/// Block entities follow the game's own rule; see
/// [`cubit_registry::placed_block_entity`]. Before 1.18 a section that is
/// all air gets blocks first; see [`Chunk::blocks_mut`]. Properties not
/// given take their default from 26.3 on, where the game's registry is
/// known; see [`cubit_registry::for_storage`].
pub fn set_block(
    world: &Path,
    dimension: Dimension,
    [x, y, z]: [i32; 3],
    state: &BlockState,
) -> Result<Vec<Change>> {
    let (cx, cz) = (x.div_euclid(16), z.div_euclid(16));
    let world_version = data_version(world)?
        .ok_or_else(|| edit_error("level.dat has no data version; Cubit edits worlds from 1.13 on"))?;
    let mut edits = RegionEdits::new(world, dimension.region_folder(world_version));

    edits.edit(cx, cz, Need::Generated, |chunk| {
        // Since 26.3 the game stores default states by their id alone; write as it does.
        let state = cubit_registry::for_storage(state, chunk.data_version());
        let at = |v: i32| usize::try_from(v.rem_euclid(16)).unwrap_or(0);
        let previous = chunk.block(at(x), y, at(z)).map(|s| s.name.clone());
        let name = state.name.clone();
        chunk.blocks_mut(y)?.set((at(y) * 16 + at(z)) * 16 + at(x), state);
        chunk.request_relight();
        chunk.drop_heightmaps();

        // Block entities as the game's own setBlock leaves them: a different
        // block loses the old one; a block the game gives one to gets a fresh
        // one where none is stored; the same block in another state keeps it.
        let position = [x, y, z];
        if previous.as_deref() != Some(name.as_str()) {
            chunk.remove_block_entity(position)?;
        }
        if let PlacedBlockEntity::Of(kind) = cubit_registry::placed_block_entity(chunk.data_version(), &name)
            && chunk.block_entity_at(position).is_none()
        {
            let mut entity = Compound::new();
            entity.insert("id", Tag::String(kind.into()));
            entity.insert("x", Tag::Int(x));
            entity.insert("y", Tag::Int(y));
            entity.insert("z", Tag::Int(z));
            chunk.put_block_entity(entity)?;
        }
        Ok(())
    })?;

    // Shapes: the block and its neighbours, each listed in its own chunk.
    let mut by_chunk: BTreeMap<(i32, i32), Vec<[i32; 3]>> = BTreeMap::new();
    for [dx, dy, dz] in AROUND {
        let p = [x + dx, y + dy, z + dz];
        by_chunk.entry((p[0].div_euclid(16), p[2].div_euclid(16))).or_default().push(p);
    }
    for ((ncx, ncz), positions) in by_chunk {
        // A neighbouring chunk the game has not made yet fits itself when it is made.
        let need = if (ncx, ncz) == (cx, cz) { Need::Generated } else { Need::IfGenerated };
        edits.edit(ncx, ncz, need, |chunk| {
            for p in &positions {
                match chunk.request_shape_update(*p) {
                    Ok(()) | Err(ChunkError::OutsideBuildHeight { .. }) => {}
                    Err(e) => return Err(e),
                }
            }
            Ok(())
        })?;
    }
    edits.into_changes()
}

/// Whether a chunk must exist for an edit.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Need {
    Generated,
    IfGenerated,
}

/// Chunks of one dimension changed in memory, by region, written as whole
/// region files at the end. A chunk is decoded once however many edits it gets.
struct RegionEdits<'w> {
    world: &'w Path,
    folder: String,
    regions: BTreeMap<(i32, i32), Option<RegionEdit>>,
}

struct RegionEdit {
    path: String,
    base: Base,
    region: Region,
    /// Decoded chunks, by index, with the compression they were stored with
    /// and whether they were stored outside the region.
    chunks: BTreeMap<ChunkIndex, (Chunk, Compression, bool)>,
}

impl<'w> RegionEdits<'w> {
    fn new(world: &'w Path, folder: String) -> Self {
        Self { world, folder, regions: BTreeMap::new() }
    }

    /// Applies `change` to chunk `cx`, `cz`. A chunk that does not exist is an
    /// error when `need` is [`Need::Generated`], and is skipped otherwise.
    fn edit(
        &mut self,
        cx: i32,
        cz: i32,
        need: Need,
        change: impl FnOnce(&mut Chunk) -> std::result::Result<(), ChunkError>,
    ) -> Result<()> {
        let missing = || edit_error(format!("chunk {cx}, {cz} has not been generated"));
        let (rx, rz) = (cx.div_euclid(32), cz.div_euclid(32));
        let region = match self.regions.entry((rx, rz)) {
            btree_map::Entry::Occupied(e) => e.into_mut(),
            btree_map::Entry::Vacant(e) => {
                let path = format!("{}/r.{rx}.{rz}.mca", self.folder);
                let file = self.world.join(&path);
                let opened = match std::fs::read(&file) {
                    Ok(bytes) => Some(RegionEdit {
                        base: Base::Is(digest(&bytes)),
                        region: Region::open(&file).map_err(|e| edit_error(e.to_string()))?,
                        path,
                        chunks: BTreeMap::new(),
                    }),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                    Err(e) => return Err(Error::io(&file, e)),
                };
                e.insert(opened)
            }
        };
        let Some(region) = region else {
            return if need == Need::Generated { Err(missing()) } else { Ok(()) };
        };
        let local = |v: i32| usize::try_from(v.rem_euclid(32)).unwrap_or(0);
        let index = ChunkIndex::new(local(cx), local(cz)).ok_or_else(|| edit_error("bad chunk index"))?;
        let entry = match region.chunks.entry(index) {
            btree_map::Entry::Occupied(e) => e.into_mut(),
            btree_map::Entry::Vacant(e) => {
                let Some(stored) = region.region.chunk(index).map_err(|e| edit_error(e.to_string()))? else {
                    return if need == Need::Generated { Err(missing()) } else { Ok(()) };
                };
                if matches!(stored.compression, Compression::Custom | Compression::Other(_)) {
                    return Err(edit_error(format!(
                        "chunk {cx}, {cz} uses compression {} that Cubit cannot write",
                        stored.compression.id()
                    )));
                }
                let raw = stored.decompress().map_err(|e| edit_error(e.to_string()))?;
                let doc = cubit_nbt::from_slice_prefix(&raw, Flavor::Java)
                    .map_err(|e| edit_error(e.to_string()))?
                    .0;
                let chunk = Chunk::from_nbt(doc).map_err(|e| edit_error(format!("chunk {cx}, {cz}: {e}")))?;
                e.insert((chunk, stored.compression, stored.external))
            }
        };
        change(&mut entry.0).map_err(|e| edit_error(format!("chunk {cx}, {cz}: {e}")))
    }

    /// The region files, and `.mcc` files, the changed chunks are written to.
    fn into_changes(self) -> Result<Vec<Change>> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| u32::try_from(d.as_secs()).unwrap_or(u32::MAX));
        let mut changes = Vec::new();
        for edit in self.regions.into_values().flatten() {
            if edit.chunks.is_empty() {
                continue;
            }
            let mut builder = RegionBuilder::new();
            for other in edit.region.chunks() {
                if edit.chunks.contains_key(&other) {
                    continue;
                }
                if let Some(chunk) = edit.region.chunk(other).map_err(|e| edit_error(e.to_string()))? {
                    builder.insert(other, chunk.into_owned());
                }
            }
            for (&index, (chunk, compression, _)) in &edit.chunks {
                let encoded = chunk.to_nbt(Encode::Changed).map_err(|e| edit_error(e.to_string()))?;
                let nbt = cubit_nbt::to_vec(&encoded, Flavor::Java).map_err(|e| edit_error(e.to_string()))?;
                let data = compression.compress(&nbt).map_err(|e| edit_error(e.to_string()))?;
                builder.insert(
                    index,
                    StoredChunk {
                        compression: *compression,
                        external: false,
                        data: Cow::Owned(data),
                        timestamp: now,
                    },
                );
            }
            let built = builder.build().map_err(|e| edit_error(e.to_string()))?;
            changes.push(Change::write(edit.path, edit.base, built.region));

            let mcc = |i: ChunkIndex| -> Result<String> {
                let name = edit
                    .region
                    .external_path(i)
                    .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()));
                name.map(|n| format!("{}/{n}", self.folder))
                    .ok_or_else(|| edit_error("no file name for an external chunk"))
            };
            let mut written = Vec::new();
            for (i, bytes) in built.external {
                let path = mcc(i)?;
                let current = cubit_session::journal::base_of(&self.world.join(&path))
                    .map_err(|e| edit_error(e.to_string()))?;
                written.push(i);
                changes.push(Change::write(path, current, bytes));
            }
            // The game deletes the .mcc file of a chunk that fits in the region again.
            for (&index, &(_, _, was_external)) in &edit.chunks {
                if was_external && !written.contains(&index) {
                    let path = mcc(index)?;
                    let current = cubit_session::journal::base_of(&self.world.join(&path))
                        .map_err(|e| edit_error(e.to_string()))?;
                    if current != Base::Absent {
                        changes.push(Change::delete(path, current));
                    }
                }
            }
        }
        Ok(changes)
    }
}
