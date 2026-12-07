//! Reads chunks from a world for meshing, with bounded caches of region
//! files and decoded chunks. Safe to share between threads.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use cubit_anvil::{ChunkIndex, Region};
use cubit_chunk::Chunk;

use crate::ViewChunk;

/// How many chunks stay in memory, in their compact view form (tens of KB
/// each). Meshing a column reads it and its eight neighbours, so
/// neighbouring columns share most of their reads.
const CHUNK_CACHE: usize = 2048;
const REGION_CACHE: usize = 32;

/// A bounded cache that forgets the oldest entry first.
struct Bounded<K, V> {
    map: HashMap<K, V>,
    order: VecDeque<K>,
    capacity: usize,
}

impl<K: std::hash::Hash + Eq + Clone, V: Clone> Bounded<K, V> {
    fn new(capacity: usize) -> Self {
        Self { map: HashMap::new(), order: VecDeque::new(), capacity }
    }

    fn get(&self, key: &K) -> Option<V> {
        self.map.get(key).cloned()
    }

    fn remove(&mut self, key: &K) {
        if self.map.remove(key).is_some() {
            self.order.retain(|k| k != key);
        }
    }

    fn clear(&mut self) {
        self.map.clear();
        self.order.clear();
    }

    fn insert(&mut self, key: K, value: V) {
        if self.map.insert(key.clone(), value).is_none() {
            self.order.push_back(key);
            while self.order.len() > self.capacity {
                if let Some(old) = self.order.pop_front() {
                    self.map.remove(&old);
                }
            }
        }
    }
}

type RegionCache = Mutex<Bounded<(i32, i32), Option<Arc<Region>>>>;
type ChunkCache = Mutex<Bounded<(i32, i32), Option<Arc<ViewChunk>>>>;

/// How full a [`WorldSource`]'s caches are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CacheStats {
    pub chunks: usize,
    pub regions: usize,
}

/// Chunks that stand in for the world's own, such as staged edits: the
/// chunk's NBT document, or `None` where the world's own chunk shows.
pub type Overlay = Arc<dyn Fn(i32, i32) -> Option<Vec<u8>> + Send + Sync>;

/// The block chunks of one dimension of a world, seen through an optional
/// [`Overlay`].
pub struct WorldSource {
    folder: PathBuf,
    overlay: Option<Overlay>,
    regions: RegionCache,
    chunks: ChunkCache,
}

impl std::fmt::Debug for WorldSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorldSource").field("folder", &self.folder).finish_non_exhaustive()
    }
}

impl WorldSource {
    /// Reads from a block region folder, such as `<world>/region`.
    pub fn new(region_folder: &Path) -> Self {
        Self {
            folder: region_folder.to_owned(),
            overlay: None,
            regions: Mutex::new(Bounded::new(REGION_CACHE)),
            chunks: Mutex::new(Bounded::new(CHUNK_CACHE)),
        }
    }

    /// Reads from a block region folder, with `overlay` asked first for each chunk.
    pub fn with_overlay(region_folder: &Path, overlay: Overlay) -> Self {
        Self { overlay: Some(overlay), ..Self::new(region_folder) }
    }

    /// Drops cached chunks so they are read again, after they changed.
    pub fn forget(&self, chunks: &[(i32, i32)]) {
        let mut cache = self.chunks.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        for key in chunks {
            cache.remove(key);
        }
    }

    /// Drops every cached chunk and region file, after the world's files changed.
    pub fn forget_all(&self) {
        self.chunks.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clear();
        self.regions.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clear();
    }

    fn region(&self, rx: i32, rz: i32) -> Option<Arc<Region>> {
        if let Some(r) = self.regions.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&(rx, rz))
        {
            return r;
        }
        let path = self.folder.join(format!("r.{rx}.{rz}.mca"));
        let region = Region::open(&path).ok().map(Arc::new);
        self.regions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert((rx, rz), region.clone());
        region
    }

    /// The chunk's blocks and biomes, or `None` when it does not exist or
    /// cannot be read.
    pub fn chunk(&self, cx: i32, cz: i32) -> Option<Arc<ViewChunk>> {
        if let Some(c) = self.chunks.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&(cx, cz))
        {
            return c;
        }
        let decoded = self.read(cx, cz);
        self.chunks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert((cx, cz), decoded.clone());
        decoded
    }

    fn read(&self, cx: i32, cz: i32) -> Option<Arc<ViewChunk>> {
        if let Some(nbt) = self.overlay.as_ref().and_then(|overlay| overlay(cx, cz)) {
            let doc = cubit_nbt::from_slice_prefix(&nbt, cubit_nbt::Flavor::Java).ok()?.0;
            return Chunk::from_nbt(doc).ok().map(|chunk| Arc::new(ViewChunk::new(&chunk)));
        }
        let region = self.region(cx.div_euclid(32), cz.div_euclid(32))?;
        let local = |v: i32| usize::try_from(v.rem_euclid(32)).unwrap_or(0);
        let stored = region.chunk(ChunkIndex::new(local(cx), local(cz))?).ok()??;
        let raw = stored.decompress().ok()?;
        let doc = cubit_nbt::from_slice_prefix(&raw, cubit_nbt::Flavor::Java).ok()?.0;
        Chunk::from_nbt(doc).ok().map(|chunk| Arc::new(ViewChunk::new(&chunk)))
    }

    /// How many chunks and region files the caches hold, for measurements.
    pub fn cache_stats(&self) -> CacheStats {
        CacheStats {
            chunks: (self.chunks.lock().unwrap_or_else(std::sync::PoisonError::into_inner).map.len()),
            regions: (self.regions.lock().unwrap_or_else(std::sync::PoisonError::into_inner).map.len()),
        }
    }

    /// The chunks that exist in the region files of the folder, as chunk
    /// coordinates. Reads only the region headers.
    pub fn chunk_positions(&self) -> Vec<(i32, i32)> {
        let mut out = Vec::new();
        let Ok(entries) = std::fs::read_dir(&self.folder) else { return out };
        for entry in entries.flatten() {
            let path = entry.path();
            let Some((rx, rz)) = cubit_anvil::parse_region_name(&path) else { continue };
            let Some(region) = self.region(rx, rz) else { continue };
            for index in region.chunks() {
                let local = |v: usize| i32::try_from(v).unwrap_or(0);
                out.push((rx * 32 + local(index.x()), rz * 32 + local(index.z())));
            }
        }
        out
    }
}
