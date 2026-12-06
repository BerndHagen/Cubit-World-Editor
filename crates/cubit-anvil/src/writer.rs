use std::collections::BTreeMap;

use crate::region::StoredChunk;
use crate::{CHUNKS_PER_REGION, ChunkIndex, Error, Result, SECTOR_BYTES};

/// The most sectors one chunk can occupy in the region file. Larger chunks go to `.mcc` files.
const MAX_INLINE_SECTORS: usize = 255;
const MAX_SECTORS: usize = (1 << 24) - 1;

/// Assembles a region file from stored chunks.
///
/// Chunks are written with exactly the bytes they are given. Sectors are
/// packed in header order with no gaps.
#[derive(Debug, Default)]
pub struct RegionBuilder {
    chunks: BTreeMap<ChunkIndex, StoredChunk<'static>>,
}

/// The output of [`RegionBuilder::build`].
#[derive(Debug)]
pub struct BuiltRegion {
    /// The `.mca` file contents.
    pub region: Vec<u8>,
    /// Chunks too large for the region, with the bytes for their `.mcc` files.
    pub external: Vec<(ChunkIndex, Vec<u8>)>,
}

impl RegionBuilder {
    /// An empty builder.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets a chunk, replacing any earlier one at the same index.
    pub fn insert(&mut self, index: ChunkIndex, chunk: StoredChunk<'static>) {
        self.chunks.insert(index, chunk);
    }

    /// Removes a chunk.
    pub fn remove(&mut self, index: ChunkIndex) -> Option<StoredChunk<'static>> {
        self.chunks.remove(&index)
    }

    /// Writes the region.
    ///
    /// A chunk goes to a `.mcc` file when it was external before or when it
    /// does not fit in 255 sectors, matching the game's rule.
    pub fn build(&self) -> Result<BuiltRegion> {
        let mut region = vec![0u8; 2 * SECTOR_BYTES];
        let mut external = Vec::new();
        for (&index, chunk) in &self.chunks {
            let inline_sectors = (chunk.data.len() + 5).div_ceil(SECTOR_BYTES);
            let goes_external = chunk.external || inline_sectors > MAX_INLINE_SECTORS;
            let kind = chunk.compression.id() | if goes_external { 0x80 } else { 0 };
            let payload: &[u8] = if goes_external { &[] } else { &chunk.data };

            let offset = region.len() / SECTOR_BYTES;
            let length = u32::try_from(payload.len() + 1).map_err(|_| Error::RegionTooLarge)?;
            region.extend_from_slice(&length.to_be_bytes());
            region.push(kind);
            region.extend_from_slice(payload);
            region.resize(region.len().div_ceil(SECTOR_BYTES) * SECTOR_BYTES, 0);
            let sectors = region.len() / SECTOR_BYTES - offset;
            if region.len() / SECTOR_BYTES > MAX_SECTORS {
                return Err(Error::RegionTooLarge);
            }

            let offset = u32::try_from(offset).map_err(|_| Error::RegionTooLarge)?;
            let sectors = u32::try_from(sectors).map_err(|_| Error::RegionTooLarge)?;
            let location = (offset << 8) | sectors;
            region[index.slot() * 4..index.slot() * 4 + 4].copy_from_slice(&location.to_be_bytes());
            let ts = SECTOR_BYTES + index.slot() * 4;
            region[ts..ts + 4].copy_from_slice(&chunk.timestamp.to_be_bytes());
            if goes_external {
                external.push((index, chunk.data.to_vec()));
            }
        }
        debug_assert!(self.chunks.len() <= CHUNKS_PER_REGION);
        Ok(BuiltRegion { region, external })
    }
}
