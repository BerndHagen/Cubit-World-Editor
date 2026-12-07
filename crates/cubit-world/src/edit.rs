//! Edits that turn into journal changes. Commit them through a
//! [`cubit_session::Session`], which locks the world, backs it up and makes
//! the commit survive a crash.

use std::borrow::Cow;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use cubit_anvil::{ChunkIndex, Compression, Region, RegionBuilder, StoredChunk};
use cubit_chunk::{BlockState, Chunk, Encode};
use cubit_nbt::{Compound, Flavor, Tag};
use cubit_registry::PlacedBlockEntity;
use cubit_session::hash::digest;
use cubit_session::{Base, Change};

use crate::{Dimension, Error, Result, data_version};

fn edit_error(reason: impl Into<String>) -> Error {
    Error::Edit { reason: reason.into() }
}

/// Sets one block, returning the changes that write it: the block's region
/// file and, when the chunk is or was too large for it, its `.mcc` file.
///
/// Every other chunk of the region keeps its stored bytes. The edited chunk
/// keeps its compression and every field the chunk model does not change,
/// and is marked for the game to compute its light again. Its height maps are
/// left out, so the game computes them again when it loads the chunk; see
/// [`Chunk::drop_heightmaps`]. Block entities follow the game's own rule:
/// see [`cubit_registry::placed_block_entity`]. Before 1.18 a section that is all air gets
/// blocks first; see [`Chunk::blocks_mut`]. Properties not given take their
/// default from 26.3 on, where the game's registry is known; see
/// [`cubit_registry::for_storage`].
pub fn set_block(
    world: &Path,
    dimension: Dimension,
    [x, y, z]: [i32; 3],
    state: &BlockState,
) -> Result<Vec<Change>> {
    let (cx, cz) = (x.div_euclid(16), z.div_euclid(16));
    let world_version = data_version(world)?
        .ok_or_else(|| edit_error("level.dat has no data version; Cubit edits worlds from 1.13 on"))?;
    let folder = dimension.region_folder(world_version);
    let region_path = format!("{folder}/r.{}.{}.mca", cx.div_euclid(32), cz.div_euclid(32));
    let file = world.join(&region_path);
    let bytes = std::fs::read(&file).map_err(|e| Error::io(&file, e))?;
    let base = Base::Is(digest(&bytes));
    let region = Region::open(&file).map_err(|e| edit_error(e.to_string()))?;
    let local = |v: i32| usize::try_from(v.rem_euclid(32)).unwrap_or(0);
    let index = ChunkIndex::new(local(cx), local(cz)).ok_or_else(|| edit_error("bad chunk index"))?;
    let stored = region
        .chunk(index)
        .map_err(|e| edit_error(e.to_string()))?
        .ok_or_else(|| edit_error(format!("chunk {cx}, {cz} has not been generated")))?;
    if matches!(stored.compression, Compression::Custom | Compression::Other(_)) {
        return Err(edit_error(format!(
            "chunk {cx}, {cz} uses compression {} that Cubit cannot write",
            stored.compression.id()
        )));
    }
    let raw = stored.decompress().map_err(|e| edit_error(e.to_string()))?;
    let doc = cubit_nbt::from_slice_prefix(&raw, Flavor::Java).map_err(|e| edit_error(e.to_string()))?.0;
    let mut chunk = Chunk::from_nbt(doc).map_err(|e| edit_error(format!("chunk {cx}, {cz}: {e}")))?;
    // Since 26.3 the game stores default states by their id alone; write as it does.
    let state = cubit_registry::for_storage(state, chunk.data_version());

    let chunk_error = |e: cubit_chunk::ChunkError| edit_error(format!("chunk {cx}, {cz}: {e}"));
    let at = |v: i32| usize::try_from(v.rem_euclid(16)).unwrap_or(0);
    let previous = chunk.block(at(x), y, at(z)).map(|s| s.name.clone());
    let name = state.name.clone();
    let blocks = chunk.blocks_mut(y).map_err(chunk_error)?;
    blocks.set((at(y) * 16 + at(z)) * 16 + at(x), state);
    chunk.request_relight();
    chunk.drop_heightmaps();

    // Block entities as the game's own setBlock leaves them: a different
    // block loses the old one; a block the game gives one to gets a fresh
    // one where none is stored; the same block in another state keeps it.
    let position = [x, y, z];
    if previous.as_deref() != Some(name.as_str()) {
        chunk.remove_block_entity(position).map_err(chunk_error)?;
    }
    if let PlacedBlockEntity::Of(kind) = cubit_registry::placed_block_entity(chunk.data_version(), &name)
        && chunk.block_entity_at(position).is_none()
    {
        let mut entity = Compound::new();
        entity.insert("id", Tag::String(kind.into()));
        entity.insert("x", Tag::Int(x));
        entity.insert("y", Tag::Int(y));
        entity.insert("z", Tag::Int(z));
        chunk.put_block_entity(entity).map_err(chunk_error)?;
    }

    let encoded = chunk.to_nbt(Encode::Changed).map_err(|e| edit_error(e.to_string()))?;
    let nbt = cubit_nbt::to_vec(&encoded, Flavor::Java).map_err(|e| edit_error(e.to_string()))?;
    let data = stored.compression.compress(&nbt).map_err(|e| edit_error(e.to_string()))?;
    let was_external = stored.external;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u32::try_from(d.as_secs()).unwrap_or(u32::MAX));

    let mut builder = RegionBuilder::new();
    for other in region.chunks() {
        if other == index {
            continue;
        }
        if let Some(chunk) = region.chunk(other).map_err(|e| edit_error(e.to_string()))? {
            builder.insert(other, chunk.into_owned());
        }
    }
    builder.insert(
        index,
        StoredChunk {
            compression: stored.compression,
            external: false,
            data: Cow::Owned(data),
            timestamp: now,
        },
    );
    let built = builder.build().map_err(|e| edit_error(e.to_string()))?;

    let mut changes = vec![Change::write(region_path, base, built.region)];
    let mcc = |i: ChunkIndex| -> Result<String> {
        let name =
            region.external_path(i).and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()));
        name.map(|n| format!("{folder}/{n}")).ok_or_else(|| edit_error("no file name for an external chunk"))
    };
    let mut wrote_external = false;
    for (i, bytes) in built.external {
        let path = mcc(i)?;
        let current =
            cubit_session::journal::base_of(&world.join(&path)).map_err(|e| edit_error(e.to_string()))?;
        wrote_external |= i == index;
        changes.push(Change::write(path, current, bytes));
    }
    // The game deletes the .mcc file of a chunk that fits in the region again.
    if was_external && !wrote_external {
        let path = mcc(index)?;
        let current =
            cubit_session::journal::base_of(&world.join(&path)).map_err(|e| edit_error(e.to_string()))?;
        if current != Base::Absent {
            changes.push(Change::delete(path, current));
        }
    }
    Ok(changes)
}
