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

/// What a chunk's file says about it, apart from its blocks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChunkFacts {
    pub data_version: i32,
    /// How far the game generated it, such as `minecraft:full`.
    pub status: Option<String>,
    /// Ticks players have spent near it, all together.
    pub inhabited_ticks: Option<i64>,
    /// Game time in ticks when it was last saved.
    pub last_update: Option<i64>,
    /// Seconds since the Unix epoch when the game last wrote it, from the
    /// region file's header; `None` for a staged chunk.
    pub written: Option<u32>,
    /// Its size in the region file, compressed; `None` for a staged chunk.
    pub stored_bytes: Option<usize>,
    /// Such as `zlib`; `None` for a staged chunk.
    pub compression: Option<String>,
    /// Kept in its own `.mcc` file, too large for the region file.
    pub external: bool,
    /// Changed by edits not saved yet: the facts are of the staged chunk.
    pub staged: bool,
    pub sections: usize,
    pub block_entities: usize,
}

/// What stands in for a chunk of the world, such as a staged edit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Staged {
    /// The chunk's NBT document.
    Document(Vec<u8>),
    /// No chunk: it is deleted, for the game to make anew.
    Gone,
}

/// Chunks that stand in for the world's own, such as staged edits; `None`
/// where the world's own chunk shows.
pub type Overlay = Arc<dyn Fn(i32, i32) -> Option<Staged> + Send + Sync>;

/// The block chunks of one dimension of a world, seen through an optional
/// [`Overlay`].
pub struct WorldSource {
    folder: PathBuf,
    /// A Bedrock world's dimension, read instead of region files.
    /// Reopened when the world's files changed, as its database keeps an index of them.
    bedrock: Option<(Mutex<Arc<cubit_bedrock::World>>, cubit_bedrock::Dimension)>,
    overlay: Option<Overlay>,
    regions: RegionCache,
    /// Chunks as stored; `chunks` holds them with their joins worked out.
    stored: ChunkCache,
    chunks: ChunkCache,
    /// A world of before 1.13, whose chunks the stage keeps in 1.13.2's form.
    flattened: bool,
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
            bedrock: None,
            overlay: None,
            regions: Mutex::new(Bounded::new(REGION_CACHE)),
            stored: Mutex::new(Bounded::new(CHUNK_CACHE)),
            chunks: Mutex::new(Bounded::new(CHUNK_CACHE)),
            flattened: false,
        }
    }

    /// Reads from a block region folder, with `overlay` asked first for each chunk.
    pub fn with_overlay(region_folder: &Path, overlay: Overlay) -> Self {
        Self { overlay: Some(overlay), ..Self::new(region_folder) }
    }

    /// Reads a dimension of a Bedrock world, its blocks and biomes read as
    /// Java's ([`cubit_bedrock::java`]).
    pub fn bedrock(world: Arc<cubit_bedrock::World>, dimension: cubit_bedrock::Dimension) -> Self {
        Self {
            folder: world.folder.clone(),
            bedrock: Some((Mutex::new(world), dimension)),
            ..Self::new(Path::new(""))
        }
    }

    /// [`WorldSource::bedrock`], with `overlay` asked first for each chunk:
    /// staged chunks, as Java chunk documents.
    pub fn bedrock_with_overlay(
        world: Arc<cubit_bedrock::World>,
        dimension: cubit_bedrock::Dimension,
        overlay: Overlay,
    ) -> Self {
        Self { overlay: Some(overlay), ..Self::bedrock(world, dimension) }
    }

    /// Says the world is of before 1.13: its chunks, staged ones too, say
    /// nothing of how their blocks join ([`ViewChunk::settled`]).
    #[must_use]
    pub fn flattened(mut self, flattened: bool) -> Self {
        self.flattened = flattened;
        self
    }

    /// The Bedrock world read, as now opened.
    fn bedrock_world(&self) -> Option<(Arc<cubit_bedrock::World>, cubit_bedrock::Dimension)> {
        self.bedrock
            .as_ref()
            .map(|(w, d)| (w.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone(), *d))
    }

    /// Whether this reads a Bedrock world.
    pub fn is_bedrock(&self) -> bool {
        self.bedrock.is_some()
    }

    /// Drops cached chunks so they are read again, after they changed.
    pub fn forget(&self, chunks: &[(i32, i32)]) {
        let mut stored = self.stored.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut cache = self.chunks.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        for &(cx, cz) in chunks {
            stored.remove(&(cx, cz));
            // Those beside take their joins from it.
            for (dx, dz) in (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
                cache.remove(&(cx + dx, cz + dz));
            }
        }
    }

    /// Drops every cached chunk and region file, after the world's files
    /// changed; a Bedrock world is opened again where its database changed.
    pub fn forget_all(&self) {
        if let Some((world, _)) = &self.bedrock {
            let mut world = world.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            // Unchanged, its index still says where every record is (a discard changes only the stage).
            // Where it cannot be read again now, it is tried again at the next call, as it stays changed.
            if world.db.changed()
                && let Ok(again) = cubit_bedrock::World::open(&self.folder)
            {
                *world = Arc::new(again);
            }
        }
        self.chunks.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clear();
        self.stored.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clear();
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
    /// The shapes of blocks that join others are those the game gives them,
    /// also where the world does not store them ([`ViewChunk::settled`]).
    pub fn chunk(&self, cx: i32, cz: i32) -> Option<Arc<ViewChunk>> {
        if let Some(c) = self.chunks.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&(cx, cz))
        {
            return c;
        }
        let stored = self.stored_chunk(cx, cz);
        let settled = match &stored {
            Some(c) if c.leaves_joins_unsaid() => {
                let near: [Option<Arc<ViewChunk>>; 9] = std::array::from_fn(|i| {
                    self.stored_chunk(cx + (i as i32 % 3) - 1, cz + (i as i32 / 3) - 1)
                });
                Some(Arc::new(c.settled(cx, cz, &near)))
            }
            other => other.clone(),
        };
        self.chunks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert((cx, cz), settled.clone());
        settled
    }

    /// The chunk as stored, or `None` when it does not exist or cannot be read.
    fn stored_chunk(&self, cx: i32, cz: i32) -> Option<Arc<ViewChunk>> {
        if let Some(c) = self.stored.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&(cx, cz))
        {
            return c;
        }
        let decoded = self.read(cx, cz);
        self.stored
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert((cx, cz), decoded.clone());
        decoded
    }

    /// What the chunk's file says about it; `None` when it does not exist
    /// or cannot be read.
    pub fn facts(&self, cx: i32, cz: i32) -> Option<ChunkFacts> {
        let of = |chunk: &Chunk| ChunkFacts {
            data_version: chunk.data_version(),
            status: chunk.status().map(str::to_owned),
            inhabited_ticks: chunk.inhabited_ticks(),
            last_update: chunk.last_update(),
            written: None,
            stored_bytes: None,
            compression: None,
            external: false,
            staged: false,
            sections: chunk.sections().iter().filter(|s| s.blocks.is_some()).count(),
            block_entities: chunk.block_entities().count(),
        };
        match self.overlay.as_ref().and_then(|overlay| overlay(cx, cz)) {
            Some(Staged::Document(nbt)) => {
                let doc = cubit_nbt::from_slice_prefix(&nbt, cubit_nbt::Flavor::Java).ok()?.0;
                // A staged Bedrock chunk is a Java document of Cubit's making: its version is not the world's.
                return Chunk::from_nbt(doc).ok().map(|chunk| ChunkFacts {
                    staged: true,
                    data_version: if self.bedrock.is_some() { 0 } else { chunk.data_version() },
                    status: if self.bedrock.is_some() { None } else { chunk.status().map(str::to_owned) },
                    ..of(&chunk)
                });
            }
            Some(Staged::Gone) => return None,
            None => {}
        }
        if let Some((world, dimension)) = self.bedrock_world() {
            // Bedrock chunks have no data version, status or region file; their sections are their sub-chunks.
            let sections = world.java_sections(dimension, cx, cz).ok()??;
            let entities = world
                .db
                .get(
                    &cubit_bedrock::ChunkKey::new(dimension, cx, cz, cubit_bedrock::tag::BLOCK_ENTITY)
                        .to_bytes(),
                )
                .ok()
                .flatten()
                .map_or(0, |v| count_nbt(&v));
            return Some(ChunkFacts {
                data_version: 0,
                status: None,
                inhabited_ticks: None,
                last_update: None,
                written: None,
                stored_bytes: None,
                compression: None,
                external: false,
                staged: false,
                sections: sections.len(),
                block_entities: entities,
            });
        }
        let region = self.region(cx.div_euclid(32), cz.div_euclid(32))?;
        let local = |v: i32| usize::try_from(v.rem_euclid(32)).unwrap_or(0);
        let index = ChunkIndex::new(local(cx), local(cz))?;
        let stored = region.chunk(index).ok()??;
        let raw = stored.decompress().ok()?;
        let doc = cubit_nbt::from_slice_prefix(&raw, cubit_nbt::Flavor::Java).ok()?.0;
        // A chunk from before 1.13 is read flattened; its facts say the version it was saved by.
        let saved_by =
            doc.tag.as_compound().and_then(|c| c.get_i64("DataVersion")).and_then(|v| i32::try_from(v).ok());
        let chunk = cubit_datafix::legacy::readable_chunk(doc).ok()?;
        Some(ChunkFacts {
            data_version: saved_by.unwrap_or_else(|| chunk.data_version()),
            written: Some(region.timestamp(index)).filter(|&t| t > 0),
            stored_bytes: Some(stored.data.len()),
            compression: Some(format!("{:?}", stored.compression).to_lowercase()),
            external: stored.external,
            ..of(&chunk)
        })
    }

    fn read(&self, cx: i32, cz: i32) -> Option<Arc<ViewChunk>> {
        match self.overlay.as_ref().and_then(|overlay| overlay(cx, cz)) {
            Some(Staged::Document(nbt)) => {
                let doc = cubit_nbt::from_slice_prefix(&nbt, cubit_nbt::Flavor::Java).ok()?.0;
                let chunk = Chunk::from_nbt(doc).ok()?;
                let view = ViewChunk::new(&chunk);
                // A staged Bedrock chunk no longer says which blocks Bedrock kept the joins of: those that join nothing.
                let view = if self.flattened {
                    view.unsaid(crate::view::FLATTENED, |s| cubit_registry::joins::joins(&s.name))
                } else if self.bedrock.is_some() {
                    view.unsaid(crate::view::BEDROCK, joins_nothing)
                } else {
                    view
                };
                return Some(Arc::new(view));
            }
            Some(Staged::Gone) => return None,
            None => {}
        }
        if let Some((world, dimension)) = self.bedrock_world() {
            return world
                .java_sections(dimension, cx, cz)
                .ok()?
                .map(|s| Arc::new(ViewChunk::from_bedrock(s)));
        }
        let region = self.region(cx.div_euclid(32), cz.div_euclid(32))?;
        let local = |v: i32| usize::try_from(v.rem_euclid(32)).unwrap_or(0);
        let stored = region.chunk(ChunkIndex::new(local(cx), local(cz))?).ok()??;
        let raw = stored.decompress().ok()?;
        let doc = cubit_nbt::from_slice_prefix(&raw, cubit_nbt::Flavor::Java).ok()?.0;
        let old = doc
            .tag
            .as_compound()
            .and_then(|c| c.get_i64("DataVersion"))
            .is_none_or(|v| v < i64::from(cubit_chunk::FLATTENING));
        let chunk = cubit_datafix::legacy::readable_chunk(doc).ok()?;
        let view = ViewChunk::new(&chunk);
        if old || self.flattened {
            return Some(Arc::new(
                view.unsaid(crate::view::FLATTENED, |s| cubit_registry::joins::joins(&s.name)),
            ));
        }
        Some(Arc::new(view))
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
        if let Some((world, dimension)) = self.bedrock_world() {
            return world.chunk_positions(dimension);
        }
        let mut out = Vec::new();
        for path in cubit_anvil::region_paths(&self.folder).unwrap_or_default() {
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

/// A block that joins, joined to nothing: as Cubit reads a Bedrock block whose joins the world left unsaid.
fn joins_nothing(s: &cubit_chunk::BlockState) -> bool {
    cubit_registry::joins::joins(&s.name)
        && s.properties.iter().all(|(k, v)| {
            !matches!(k.as_str(), "north" | "east" | "south" | "west" | "shape")
                || matches!(v.as_str(), "false" | "none" | "straight")
        })
}

/// How many little-endian NBT compounds follow one another, as Bedrock keeps a chunk's block entities.
fn count_nbt(bytes: &[u8]) -> usize {
    let mut at = 0;
    let mut n = 0;
    while let Some(rest) = bytes.get(at..).filter(|r| !r.is_empty()) {
        let Ok((_, used)) = cubit_nbt::from_slice_prefix(rest, cubit_nbt::Flavor::Bedrock) else { break };
        at += used;
        n += 1;
    }
    n
}

#[cfg(test)]
mod tests {
    use std::borrow::Cow;

    use cubit_anvil::{Compression, RegionBuilder, StoredChunk};
    use cubit_nbt::{Compound, Flavor, List, NamedTag, Tag};

    use super::*;

    fn chunk_nbt(cx: i32, stone_at: Option<usize>) -> Vec<u8> {
        let mut c = Compound::new();
        let palette: Vec<Tag> = ["minecraft:air", "minecraft:stone"]
            .iter()
            .map(|n| {
                let mut s = Compound::new();
                s.insert("Name", Tag::String((*n).into()));
                Tag::Compound(s)
            })
            .collect();
        let mut states = Compound::new();
        let mut indices = vec![0u16; 4096];
        if let Some(i) = stone_at {
            indices[i] = 1;
            states.insert("palette", Tag::List(List::from_items(palette).unwrap()));
            states.insert(
                "data",
                Tag::LongArray(
                    cubit_chunk::packed::pack(&indices, 4, cubit_chunk::packed::Packing::Aligned).unwrap(),
                ),
            );
        } else {
            states.insert("palette", Tag::List(List::from_items(palette[..1].to_vec()).unwrap()));
        }
        let mut section = Compound::new();
        section.insert("Y", Tag::Byte(4));
        section.insert("block_states", Tag::Compound(states));
        for (k, v) in [
            ("DataVersion", Tag::Int(4671)),
            ("xPos", Tag::Int(cx)),
            ("zPos", Tag::Int(0)),
            ("yPos", Tag::Int(-4)),
            ("Status", Tag::String("minecraft:full".into())),
            ("InhabitedTime", Tag::Long(1200)),
            ("LastUpdate", Tag::Long(99_000)),
            ("sections", Tag::List(List::from_items(vec![Tag::Compound(section)]).unwrap())),
            ("block_entities", Tag::List(List::empty(cubit_nbt::TagKind::End))),
            ("Heightmaps", Tag::Compound(Compound::new())),
        ] {
            c.insert(k, v);
        }
        cubit_nbt::to_vec(&NamedTag::new(Tag::Compound(c)), Flavor::Java).unwrap()
    }

    #[test]
    fn facts_come_from_the_chunk_and_its_region_header_or_the_overlay() {
        let dir = std::env::temp_dir().join(format!("cubit-mesh-facts-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let data = Compression::Zlib.compress(&chunk_nbt(0, Some((5 * 16 + 2) * 16 + 3))).unwrap();
        let stored_len = data.len();
        let mut builder = RegionBuilder::new();
        builder.insert(
            ChunkIndex::new(0, 0).unwrap(),
            StoredChunk {
                compression: Compression::Zlib,
                external: false,
                data: Cow::Owned(data),
                timestamp: 1_700_000_000,
            },
        );
        std::fs::write(dir.join("r.0.0.mca"), builder.build().unwrap().region).unwrap();

        let source = WorldSource::new(&dir);
        let f = source.facts(0, 0).unwrap();
        assert_eq!(f.status.as_deref(), Some("minecraft:full"));
        assert_eq!((f.inhabited_ticks, f.last_update), (Some(1200), Some(99_000)));
        assert_eq!(
            (f.written, f.stored_bytes, f.compression.as_deref()),
            (Some(1_700_000_000), Some(stored_len), Some("zlib"))
        );
        assert!(!f.staged);
        assert_eq!(source.chunk(0, 0).unwrap().top(3, 2), Some(64 + 5), "the stone is the column's top");
        assert!(source.facts(1, 0).is_none(), "not generated");

        // A staged chunk stands in for the world's.
        let overlay: Overlay = Arc::new(|cx, _| (cx == 0).then(|| Staged::Document(chunk_nbt(0, None))));
        let staged = WorldSource::with_overlay(&dir, overlay);
        let f = staged.facts(0, 0).unwrap();
        assert!(f.staged && f.written.is_none() && f.stored_bytes.is_none());
        assert_eq!(staged.chunk(0, 0).unwrap().top(3, 2), None, "all air once staged");
        // A chunk deleted in the stage is not there, though the world has it.
        let gone: Overlay = Arc::new(|_, _| Some(Staged::Gone));
        let deleted = WorldSource::with_overlay(&dir, gone);
        assert!(deleted.chunk(0, 0).is_none() && deleted.facts(0, 0).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
