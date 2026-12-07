//! Edits that turn into journal changes. Commit them through a
//! [`cubit_session::Session`], which locks the world, backs it up and makes
//! the commit survive a crash.

use std::borrow::Cow;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use cubit_anvil::{ChunkIndex, Compression, Region, RegionBuilder, StoredChunk};
use cubit_chunk::{BlockState, Chunk, Encode};
use cubit_nbt::Flavor;
use cubit_session::hash::digest;
use cubit_session::{Base, Change};

use crate::{Error, Result};

/// One of the game's three dimensions, by where its block regions are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Dimension {
    Overworld,
    Nether,
    End,
}

impl Dimension {
    /// The block region folder inside a world, with `/` between folders.
    pub fn region_folder(self) -> &'static str {
        match self {
            Self::Overworld => "region",
            Self::Nether => "DIM-1/region",
            Self::End => "DIM1/region",
        }
    }
}

fn edit_error(reason: impl Into<String>) -> Error {
    Error::Edit { reason: reason.into() }
}

/// Sets one block, returning the changes that write it: the block's region
/// file and, when the chunk is or was too large for it, its `.mcc` file.
///
/// Every other chunk of the region keeps its stored bytes. The edited chunk
/// keeps its compression and every field the chunk model does not change,
/// and is marked for the game to compute its light again. Height maps are
/// not updated yet.
pub fn set_block(
    world: &Path,
    dimension: Dimension,
    [x, y, z]: [i32; 3],
    state: &BlockState,
) -> Result<Vec<Change>> {
    let (cx, cz) = (x.div_euclid(16), z.div_euclid(16));
    let region_path =
        format!("{}/r.{}.{}.mca", dimension.region_folder(), cx.div_euclid(32), cz.div_euclid(32));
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

    let section = chunk
        .section_mut(y.div_euclid(16))
        .ok_or_else(|| edit_error(format!("chunk {cx}, {cz} has no section at height {y}")))?;
    let blocks = section
        .blocks
        .as_mut()
        .ok_or_else(|| edit_error(format!("chunk {cx}, {cz} stores no blocks at height {y}")))?;
    let at = |v: i32| usize::try_from(v.rem_euclid(16)).unwrap_or(0);
    blocks.set((at(y) * 16 + at(z)) * 16 + at(x), state.clone());
    chunk.request_relight();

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
    let folder = dimension.region_folder();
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
