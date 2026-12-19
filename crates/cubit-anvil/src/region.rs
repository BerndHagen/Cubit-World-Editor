use std::borrow::Cow;
use std::fmt;
use std::path::{Path, PathBuf};

use crate::{CHUNKS_PER_REGION, Compression, Error, REGION_CHUNKS, Result, SECTOR_BYTES};

const HEADER_BYTES: usize = 2 * SECTOR_BYTES;
const EXTERNAL_FLAG: u8 = 0x80;

/// A chunk's position inside its region, 0..32 on each axis.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ChunkIndex(u16);

impl ChunkIndex {
    /// The index for local chunk coordinates, each 0..32.
    pub fn new(x: usize, z: usize) -> Option<Self> {
        (x < REGION_CHUNKS && z < REGION_CHUNKS)
            .then(|| Self(u16::try_from(x + z * REGION_CHUNKS).unwrap_or(0)))
    }

    /// The index for a header slot, 0..1024.
    pub fn from_slot(slot: usize) -> Option<Self> {
        (slot < CHUNKS_PER_REGION).then(|| Self(u16::try_from(slot).unwrap_or(0)))
    }

    /// All 1024 indices in header order.
    pub fn all() -> impl Iterator<Item = Self> {
        (0..CHUNKS_PER_REGION).filter_map(Self::from_slot)
    }

    /// The header slot, 0..1024.
    pub fn slot(self) -> usize {
        usize::from(self.0)
    }

    /// Local x, 0..32.
    pub fn x(self) -> usize {
        self.slot() % REGION_CHUNKS
    }

    /// Local z, 0..32.
    pub fn z(self) -> usize {
        self.slot() / REGION_CHUNKS
    }
}

impl fmt::Debug for ChunkIndex {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ChunkIndex({}, {})", self.x(), self.z())
    }
}

impl fmt::Display for ChunkIndex {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "({}, {})", self.x(), self.z())
    }
}

/// A chunk exactly as stored: its compression, its compressed bytes and its timestamp.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredChunk<'a> {
    /// How `data` is compressed.
    pub compression: Compression,
    /// True when the data lives in a `.mcc` file instead of the region.
    pub external: bool,
    /// The compressed bytes.
    pub data: Cow<'a, [u8]>,
    /// Last save time, in seconds since the Unix epoch.
    pub timestamp: u32,
}

impl StoredChunk<'_> {
    /// The chunk's uncompressed NBT bytes.
    pub fn decompress(&self) -> Result<Vec<u8>> {
        self.compression.decompress(&self.data)
    }

    /// A copy that owns its bytes.
    pub fn into_owned(self) -> StoredChunk<'static> {
        StoredChunk {
            compression: self.compression,
            external: self.external,
            data: Cow::Owned(self.data.into_owned()),
            timestamp: self.timestamp,
        }
    }
}

/// A region file held in memory.
#[derive(Clone)]
pub struct Region {
    bytes: Vec<u8>,
    stored_len: usize,
    folder: Option<PathBuf>,
    coords: Option<(i32, i32)>,
}

impl fmt::Debug for Region {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Region")
            .field("stored_len", &self.stored_len)
            .field("folder", &self.folder)
            .field("coords", &self.coords)
            .finish()
    }
}

/// Parses `r.<x>.<z>.mca` into region coordinates.
pub fn parse_region_name(path: &Path) -> Option<(i32, i32)> {
    let name = path.file_name()?.to_str()?;
    let mut parts = name.strip_prefix("r.")?.strip_suffix(".mca")?.split('.');
    let x = parts.next()?.parse().ok()?;
    let z = parts.next()?.parse().ok()?;
    parts.next().is_none().then_some((x, z))
}

impl Region {
    /// Reads a region file, or the older form that holds its chunks
    /// ([`crate::read_region`]). External chunks are looked up next to it.
    pub fn open(path: &Path) -> Result<Self> {
        let bytes =
            crate::read_region(path).map_err(|source| Error::Io { path: Some(path.to_owned()), source })?;
        Self::from_file_bytes(path, bytes)
    }

    /// A region file's bytes, already read from `path`: external chunks are
    /// looked up next to it. For a caller that must know the exact bytes the
    /// chunks came from, for example to check later that the file is unchanged.
    pub fn from_file_bytes(path: &Path, bytes: Vec<u8>) -> Result<Self> {
        let coords = parse_region_name(path).ok_or_else(|| Error::BadFileName { path: path.to_owned() })?;
        let mut region = Self::from_bytes(bytes)?;
        region.folder = path.parent().map(Path::to_owned);
        region.coords = Some(coords);
        Ok(region)
    }

    /// Wraps region bytes. External chunks cannot be read from a region made this way.
    ///
    /// Like the game, a file shorter than the 8 KiB header is read as if the
    /// missing header bytes were zero: the game itself creates empty region
    /// files, for example for points of interest. See [`Region::stored_len`].
    pub fn from_bytes(mut bytes: Vec<u8>) -> Result<Self> {
        let stored_len = bytes.len();
        if bytes.len() < HEADER_BYTES {
            bytes.resize(HEADER_BYTES, 0);
        }
        Ok(Self { bytes, stored_len, folder: None, coords: None })
    }

    /// The file's length on disk. Zero for an empty region file; between 1
    /// and 8191 when the header was cut short.
    pub fn stored_len(&self) -> usize {
        self.stored_len
    }

    /// True when the file is not empty but shorter than its header.
    pub fn header_truncated(&self) -> bool {
        self.stored_len > 0 && self.stored_len < HEADER_BYTES
    }

    /// The region coordinates from the file name, when opened from a file.
    pub fn coords(&self) -> Option<(i32, i32)> {
        self.coords
    }

    fn be_u32(&self, at: usize) -> u32 {
        let mut b = [0u8; 4];
        b.copy_from_slice(&self.bytes[at..at + 4]);
        u32::from_be_bytes(b)
    }

    fn location(&self, chunk: ChunkIndex) -> (u32, u8) {
        let entry = self.be_u32(chunk.slot() * 4);
        (entry >> 8, entry.to_be_bytes()[3])
    }

    /// The chunk's last save time, in seconds since the Unix epoch.
    pub fn timestamp(&self, chunk: ChunkIndex) -> u32 {
        self.be_u32(SECTOR_BYTES + chunk.slot() * 4)
    }

    /// True when the header lists the chunk.
    pub fn contains(&self, chunk: ChunkIndex) -> bool {
        self.location(chunk) != (0, 0)
    }

    /// The chunks the header lists, in header order.
    pub fn chunks(&self) -> impl Iterator<Item = ChunkIndex> + '_ {
        ChunkIndex::all().filter(|&c| self.contains(c))
    }

    /// The chunk's stored bytes, or `None` when the region does not contain it.
    pub fn chunk(&self, chunk: ChunkIndex) -> Result<Option<StoredChunk<'_>>> {
        let (offset, sectors) = self.location(chunk);
        if (offset, sectors) == (0, 0) {
            return Ok(None);
        }
        let bad_location = || Error::BadLocation { chunk, offset, sectors };
        let start = usize::try_from(offset).map_err(|_| bad_location())? * SECTOR_BYTES;
        if offset < 2 || sectors == 0 || start + 5 > self.bytes.len() {
            return Err(bad_location());
        }
        let length = self.be_u32(start);
        let declared = usize::try_from(length).map_err(|_| Error::BadLength { chunk, length })?;
        let capacity = usize::from(sectors) * SECTOR_BYTES - 4;
        if declared == 0 || declared > capacity || start + 4 + declared > self.bytes.len() {
            return Err(Error::BadLength { chunk, length });
        }
        let kind = self.bytes[start + 4];
        let compression = Compression::from_id(kind & !EXTERNAL_FLAG);
        let timestamp = self.timestamp(chunk);
        if kind & EXTERNAL_FLAG != 0 {
            let data = self.read_external(chunk)?;
            return Ok(Some(StoredChunk { compression, external: true, data: Cow::Owned(data), timestamp }));
        }
        let data = Cow::Borrowed(&self.bytes[start + 5..start + 4 + declared]);
        Ok(Some(StoredChunk { compression, external: false, data, timestamp }))
    }

    /// The path of the chunk's `.mcc` file, when the region came from a file.
    pub fn external_path(&self, chunk: ChunkIndex) -> Option<PathBuf> {
        let (rx, rz) = self.coords?;
        let local = |n: usize| i32::try_from(n).unwrap_or(0);
        let x = rx * 32 + local(chunk.x());
        let z = rz * 32 + local(chunk.z());
        Some(self.folder.as_ref()?.join(format!("c.{x}.{z}.mcc")))
    }

    fn read_external(&self, chunk: ChunkIndex) -> Result<Vec<u8>> {
        let path = self.external_path(chunk).ok_or(Error::ExternalWithoutFolder { chunk })?;
        std::fs::read(&path).map_err(|source| Error::Io { path: Some(path), source })
    }
}
