//! Edits that turn into journal changes. Commit them through a
//! [`cubit_session::Session`], which locks the world, backs it up and makes
//! the commit survive a crash.

use std::borrow::Cow;
use std::collections::{BTreeMap, btree_map};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use cubit_anvil::{ChunkIndex, Compression, Region, RegionBuilder, StoredChunk};
use cubit_chunk::{BlockState, Chunk, Encode};
use cubit_nbt::Flavor;
use cubit_session::hash::digest;
use cubit_session::{Base, Change};

use crate::place::place_in_chunk;
use crate::{Dimension, Error, Result, data_version};

fn edit_error(reason: impl Into<String>) -> Error {
    Error::Edit { reason: reason.into() }
}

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
///   ([`Chunk::request_shape_updates`]). 1.13 does not do this for chunks it
///   has finished, and keeps shapes as they were.
///
/// Block entities and stored states follow the game's own rules; see
/// [`place_in_chunk`]. Setting a block to the state it has changes nothing
/// and returns no changes.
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
    let mut outside = Vec::new();
    edits.edit(cx, cz, Need::Generated, |chunk| {
        let placed = place_in_chunk(chunk, [([x, y, z], state)])?;
        outside = placed.outside;
        Ok(placed.changed > 0)
    })?;
    // Neighbours in other chunks are fitted through their own chunks; one the
    // game has not made yet fits itself when it is made.
    let mut by_chunk: BTreeMap<(i32, i32), Vec<[i32; 3]>> = BTreeMap::new();
    for p in outside {
        by_chunk.entry((p[0].div_euclid(16), p[2].div_euclid(16))).or_default().push(p);
    }
    for ((ncx, ncz), positions) in by_chunk {
        edits.edit(ncx, ncz, Need::IfGenerated, |chunk| {
            let added = chunk
                .request_shape_updates(positions)
                .map_err(|e| edit_error(format!("chunk {ncx}, {ncz}: {e}")))?;
            Ok(added > 0)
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
    /// Decoded chunks, by index, with the compression they were stored with,
    /// whether they were stored outside the region, and whether an edit
    /// changed them.
    chunks: BTreeMap<ChunkIndex, (Chunk, Compression, bool, bool)>,
}

impl<'w> RegionEdits<'w> {
    fn new(world: &'w Path, folder: String) -> Self {
        Self { world, folder, regions: BTreeMap::new() }
    }

    /// Applies `change` to chunk `cx`, `cz`; it tells whether it changed the
    /// chunk, and only changed chunks are written. A chunk that does not
    /// exist is an error when `need` is [`Need::Generated`], and is skipped
    /// otherwise.
    fn edit(
        &mut self,
        cx: i32,
        cz: i32,
        need: Need,
        change: impl FnOnce(&mut Chunk) -> Result<bool>,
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
                e.insert((chunk, stored.compression, stored.external, false))
            }
        };
        entry.3 |= change(&mut entry.0)?;
        Ok(())
    }

    /// The region files, and `.mcc` files, the changed chunks are written to.
    fn into_changes(self) -> Result<Vec<Change>> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| u32::try_from(d.as_secs()).unwrap_or(u32::MAX));
        let mut changes = Vec::new();
        for mut edit in self.regions.into_values().flatten() {
            // Chunks read but left as they were keep their stored bytes.
            edit.chunks.retain(|_, (_, _, _, changed)| *changed);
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
            for (&index, (chunk, compression, _, _)) in &edit.chunks {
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
            for (&index, &(_, _, was_external, _)) in &edit.chunks {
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
