//! A Bedrock world folder: `level.dat`, `levelname.txt` and the `db` database.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use cubit_leveldb::Db;
use cubit_nbt::{Flavor, NamedTag};

use crate::data_2d::Data2d;
use crate::data_3d::Data3d;
use crate::key::{ChunkKey, Dimension, tag};
use crate::sub_chunk::SubChunk;

/// What went wrong with a Bedrock world.
#[derive(Debug)]
pub enum Error {
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    Db(cubit_leveldb::Error),
    /// A file or record that does not read, with where and why.
    Corrupt {
        what: String,
        reason: String,
    },
    /// An edit Cubit will not write, and why; nothing was changed.
    Refused {
        reason: String,
    },
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io { path, source } => write!(f, "{}: {source}", path.display()),
            Self::Db(e) => write!(f, "{e}"),
            Self::Corrupt { what, reason } => write!(f, "{what}: {reason}"),
            Self::Refused { reason } => write!(f, "{reason}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<cubit_leveldb::Error> for Error {
    fn from(e: cubit_leveldb::Error) -> Self {
        Self::Db(e)
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// Whether a folder is a Bedrock world: a `level.dat` and a `db` database.
pub fn is_bedrock_world(folder: &Path) -> bool {
    folder.join("level.dat").is_file() && folder.join("db").join("CURRENT").is_file()
}

/// `level.dat`: an eight-byte header (the storage version and the NBT's
/// length, both 32-bit little-endian) and little-endian NBT.
#[derive(Clone, Debug, PartialEq)]
pub struct LevelDat {
    pub storage_version: i32,
    pub nbt: NamedTag,
}

impl LevelDat {
    pub fn read(bytes: &[u8]) -> std::result::Result<Self, String> {
        if bytes.len() < 8 {
            return Err("shorter than its header".to_owned());
        }
        let storage_version = i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        let len = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
        if len != bytes.len() - 8 {
            return Err(format!("the header says {len} bytes of NBT, the file holds {}", bytes.len() - 8));
        }
        let nbt = cubit_nbt::from_slice(&bytes[8..], Flavor::Bedrock).map_err(|e| e.to_string())?;
        Ok(Self { storage_version, nbt })
    }

    pub fn write(&self) -> std::result::Result<Vec<u8>, cubit_nbt::Error> {
        let body = cubit_nbt::to_vec(&self.nbt, Flavor::Bedrock)?;
        let mut out = Vec::with_capacity(body.len() + 8);
        out.extend_from_slice(&self.storage_version.to_le_bytes());
        out.extend_from_slice(&u32::try_from(body.len()).unwrap_or(u32::MAX).to_le_bytes());
        out.extend_from_slice(&body);
        Ok(out)
    }
}

/// Whether the game has a Bedrock world open: see [`cubit_leveldb::Db::in_use`].
pub fn in_use(folder: &Path) -> Result<bool> {
    Ok(Db::in_use(&folder.join("db"))?)
}

/// The game mode of `level.dat`'s `GameType`, as Bedrock numbers them.
pub fn game_mode_label(game_type: i64) -> Option<&'static str> {
    match game_type {
        0 => Some("Survival"),
        1 => Some("Creative"),
        2 => Some("Adventure"),
        5 => Some("Default"),
        6 => Some("Spectator"),
        _ => None,
    }
}

/// The lowest sub-chunk of a dimension, as y index, in worlds since 1.18:
/// the Overworld from y -64, the Nether and End from 0.
pub fn lowest_sub_chunk(dimension: Dimension) -> i8 {
    if dimension == Dimension::OVERWORLD { -4 } else { 0 }
}

/// A chunk's block entity record: its bytes, and each block entity in it
/// as today's game has it ([`crate::old_block_entities`]) with the span of
/// its bytes.
#[derive(Clone, Debug)]
pub struct BlockEntities {
    pub bytes: Vec<u8>,
    pub entities: Vec<(NamedTag, std::ops::Range<usize>)>,
}

/// The block a block entity names, by its `x`, `y` and `z`.
pub fn position_of(entity: &NamedTag) -> Option<[i64; 3]> {
    let c = entity.tag.as_compound()?;
    Some([c.get_i64("x")?, c.get_i64("y")?, c.get_i64("z")?])
}

/// The highest sub-chunk of a dimension, as y index: the Overworld up to
/// y 319, the Nether to 127, the End to 255.
pub fn highest_sub_chunk(dimension: Dimension) -> i8 {
    match dimension {
        Dimension::OVERWORLD => 19,
        Dimension::NETHER => 7,
        _ => 15,
    }
}

/// What a Bedrock world is, for the library and `cubit info`.
#[derive(Clone, Debug, Default)]
pub struct Summary {
    pub name: String,
    pub storage_version: i32,
    /// `lastOpenedWithVersion`, such as `1.26.70.3`.
    pub version: Option<String>,
    pub game_mode: Option<i64>,
    pub hardcore: bool,
    /// When the world was last played, in seconds since the Unix epoch.
    pub last_played: Option<i64>,
    /// `world_icon.jpeg`, the picture the game shows in its world list.
    pub icon: Option<PathBuf>,
    pub seed: Option<i64>,
    pub spawn: Option<[i64; 3]>,
    /// Generated chunks by dimension, counted by their version records.
    pub chunks: BTreeMap<Dimension, usize>,
    pub sub_chunks: usize,
    pub keys: usize,
    pub size_bytes: u64,
}

/// A Bedrock world, opened for reading.
#[derive(Debug)]
pub struct World {
    pub folder: PathBuf,
    pub level: LevelDat,
    pub db: Db,
}

/// An empty database for a new world, in its `db` folder.
pub fn db_create(dir: &Path) -> Result<()> {
    Db::create(dir)?;
    Ok(())
}

impl World {
    pub fn open(folder: &Path) -> Result<Self> {
        let path = folder.join("level.dat");
        let bytes = std::fs::read(&path).map_err(|source| Error::Io { path: path.clone(), source })?;
        let level = LevelDat::read(&bytes)
            .map_err(|reason| Error::Corrupt { what: path.display().to_string(), reason })?;
        let db = Db::open(&folder.join("db"))?;
        Ok(Self { folder: folder.to_path_buf(), level, db })
    }

    /// Replaces the world's `level.dat` with `level`, whole or not at all:
    /// written beside it, then moved over it.
    pub fn write_level(&mut self, level: LevelDat) -> Result<()> {
        let bytes = level.write().map_err(|e| Error::Refused { reason: e.to_string() })?;
        let path = self.folder.join("level.dat");
        let partial = self.folder.join(".level.dat.cubit-part");
        std::fs::write(&partial, bytes).map_err(|source| Error::Io { path: partial.clone(), source })?;
        std::fs::rename(&partial, &path).map_err(|source| Error::Io { path: path.clone(), source })?;
        self.level = level;
        Ok(())
    }

    pub fn summary(&self) -> Summary {
        let root = self.level.nbt.tag.as_compound();
        let get = |k: &str| root.and_then(|r| r.get_i64(k));
        let name = std::fs::read_to_string(self.folder.join("levelname.txt"))
            .ok()
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .or_else(|| root.and_then(|r| r.get_str("LevelName")).map(str::to_owned))
            .unwrap_or_else(|| {
                self.folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
            });
        let version = root.and_then(|r| r.get_list("lastOpenedWithVersion")).map(|l| {
            l.iter().filter_map(cubit_nbt::Tag::as_i64).map(|v| v.to_string()).collect::<Vec<_>>().join(".")
        });
        let mut chunks: BTreeMap<Dimension, BTreeSet<(i32, i32)>> = BTreeMap::new();
        let mut sub_chunks = 0;
        for k in self.db.keys().filter_map(ChunkKey::parse) {
            if k.marks_generated_chunk() {
                chunks.entry(k.dimension).or_default().insert((k.x, k.z));
            }
            if k.tag == tag::SUB_CHUNK {
                sub_chunks += 1;
            }
        }
        let size_bytes = folder_size(&self.folder);
        Summary {
            name,
            storage_version: self.level.storage_version,
            version,
            game_mode: get("GameType"),
            hardcore: get("IsHardcore").is_some_and(|v| v != 0),
            last_played: get("LastPlayed"),
            icon: Some(self.folder.join("world_icon.jpeg")).filter(|p| p.is_file()),
            seed: get("RandomSeed"),
            spawn: match (get("SpawnX"), get("SpawnY"), get("SpawnZ")) {
                (Some(x), Some(y), Some(z)) => Some([x, y, z]),
                _ => None,
            },
            chunks: chunks.into_iter().map(|(d, s)| (d, s.len())).collect(),
            sub_chunks,
            keys: self.db.len(),
            size_bytes,
        }
    }

    /// The sub-chunk holding block y, read; `None` where the world has none
    /// (all air, or a chunk not generated).
    pub fn sub_chunk(&self, dimension: Dimension, cx: i32, cz: i32, sy: i8) -> Result<Option<SubChunk>> {
        let key = ChunkKey::sub_chunk(dimension, cx, cz, sy);
        let read = match self.db.get(&key.to_bytes())? {
            Some(bytes) => SubChunk::read(&bytes).map(Some),
            None => match self.terrain(dimension, cx, cz)? {
                Some(bytes) if (0..8).contains(&sy) => SubChunk::of_terrain(&bytes, sy),
                _ => return Ok(None),
            },
        };
        read.map_err(|e| Error::Corrupt {
            what: format!("sub-chunk {cx} {sy} {cz} of the {}", dimension.name()),
            reason: e.to_string(),
        })
    }

    /// The block states at a block: one per layer, the first the block itself.
    /// Empty where the world holds no sub-chunk there; `Ok(None)` where the
    /// chunk does not exist.
    pub fn blocks_at(&self, dimension: Dimension, [x, y, z]: [i32; 3]) -> Result<Option<Vec<NamedTag>>> {
        let (cx, cz) = (x.div_euclid(16), z.div_euclid(16));
        if !self.has_chunk(dimension, cx, cz) {
            return Ok(None);
        }
        let Ok(sy) = i8::try_from(y.div_euclid(16)) else { return Ok(Some(Vec::new())) };
        let Some(sub) = self.sub_chunk(dimension, cx, cz, sy)? else { return Ok(Some(Vec::new())) };
        let local = |v: i32| v.rem_euclid(16) as usize;
        Ok(Some(sub.layers.iter().filter_map(|l| l.state(local(x), local(y), local(z)).cloned()).collect()))
    }

    /// The bits per block and palette size of each layer of the sub-chunk holding a block.
    pub fn storage_at(&self, dimension: Dimension, [x, y, z]: [i32; 3]) -> Result<Vec<(u8, usize)>> {
        let Ok(sy) = i8::try_from(y.div_euclid(16)) else { return Ok(Vec::new()) };
        Ok(self
            .sub_chunk(dimension, x.div_euclid(16), z.div_euclid(16), sy)?
            .map(|s| s.layers.iter().map(|l| (l.bits, l.palette.len())).collect())
            .unwrap_or_default())
    }

    /// A chunk's one record of blocks of before 1.0; `None` for any later chunk.
    pub(crate) fn terrain(&self, dimension: Dimension, cx: i32, cz: i32) -> Result<Option<Vec<u8>>> {
        let key = ChunkKey::new(dimension, cx, cz, tag::LEGACY_TERRAIN).to_bytes();
        if self.db.contains(&key) { Ok(self.db.get(&key)?) } else { Ok(None) }
    }

    /// Whether the game has the chunk (a version record, or the one record
    /// of a chunk of before 1.0).
    pub fn has_chunk(&self, dimension: Dimension, cx: i32, cz: i32) -> bool {
        [tag::VERSION, tag::LEGACY_VERSION, tag::LEGACY_TERRAIN]
            .into_iter()
            .any(|t| self.db.contains(&ChunkKey::new(dimension, cx, cz, t).to_bytes()))
    }

    /// Whether a chunk is as a version before 1.18 left it, in the Overworld
    /// from y 0 up: today's game makes the land below when it loads the chunk.
    pub fn is_shallow(&self, dimension: Dimension, cx: i32, cz: i32) -> bool {
        self.has_chunk(dimension, cx, cz)
            && !self.db.contains(&ChunkKey::new(dimension, cx, cz, tag::DATA_3D).to_bytes())
    }

    /// The heights and biomes of a chunk of before 1.18.
    pub fn data_2d(&self, dimension: Dimension, cx: i32, cz: i32) -> Result<Option<Data2d>> {
        for (t, coloured) in [(tag::DATA_2D, false), (tag::DATA_2D_LEGACY, true)] {
            let Some(bytes) = self.db.get(&ChunkKey::new(dimension, cx, cz, t).to_bytes())? else { continue };
            return Data2d::read(&bytes, coloured)
                .map(Some)
                .map_err(|reason| Error::Corrupt { what: format!("Data2D of chunk {cx} {cz}"), reason });
        }
        let Some(terrain) = self.terrain(dimension, cx, cz)? else { return Ok(None) };
        // Its heights are bytes there, with the biomes and their colours after them.
        let at = terrain.len().saturating_sub(256 + 1024);
        let mut record: Vec<u8> = terrain[at..].iter().take(256).flat_map(|h| [*h, 0]).collect();
        record.extend_from_slice(&terrain[(at + 256).min(terrain.len())..]);
        Data2d::read(&record, true)
            .map(Some)
            .map_err(|reason| Error::Corrupt { what: format!("the terrain of chunk {cx} {cz}"), reason })
    }

    /// A chunk's `Data3D` record, or what one of before 1.18 holds as one.
    pub fn data_3d(&self, dimension: Dimension, cx: i32, cz: i32) -> Result<Option<Data3d>> {
        let key = ChunkKey::new(dimension, cx, cz, tag::DATA_3D);
        let Some(bytes) = self.db.get(&key.to_bytes())? else {
            return Ok(self.data_2d(dimension, cx, cz)?.map(|d| d.to_3d(dimension)));
        };
        Data3d::read(&bytes)
            .map(Some)
            .map_err(|reason| Error::Corrupt { what: format!("Data3D of chunk {cx} {cz}"), reason })
    }

    /// The world spawn as a block, its height found where `level.dat` says
    /// "on the ground" (y 32767): the height the spawn's chunk stores for the
    /// column. `None` when the spawn is on the ground of a chunk the game
    /// has not made yet, or `level.dat` names no spawn.
    pub fn spawn(&self) -> Option<[i32; 3]> {
        let [x, y, z] = self.summary_spawn()?;
        let (x, z) = (i32::try_from(x).ok()?, i32::try_from(z).ok()?);
        if y != 32767 {
            return Some([x, i32::try_from(y).ok()?, z]);
        }
        Some([x, self.height_at(Dimension::OVERWORLD, x, z).ok()??, z])
    }

    fn summary_spawn(&self) -> Option<[i64; 3]> {
        let root = self.level.nbt.tag.as_compound()?;
        Some([root.get_i64("SpawnX")?, root.get_i64("SpawnY")?, root.get_i64("SpawnZ")?])
    }

    /// A chunk's block entity record; `None` where the chunk has none.
    pub fn block_entities(&self, dimension: Dimension, cx: i32, cz: i32) -> Result<Option<BlockEntities>> {
        let key = ChunkKey::new(dimension, cx, cz, tag::BLOCK_ENTITY);
        let Some(bytes) = self.db.get(&key.to_bytes())? else { return Ok(None) };
        let mut entities = Vec::new();
        let mut at = 0;
        while at < bytes.len() {
            let (entity, used) =
                cubit_nbt::from_slice_prefix(&bytes[at..], Flavor::Bedrock).map_err(|e| Error::Corrupt {
                    what: format!("block entities of chunk {cx} {cz}"),
                    reason: e.to_string(),
                })?;
            // In today's form; an untouched one keeps its bytes when the record is written.
            let today = entity.tag.as_compound().map(crate::old_block_entities::today);
            let entity = match today {
                Some(std::borrow::Cow::Owned(c)) => {
                    NamedTag { name: entity.name, tag: cubit_nbt::Tag::Compound(c) }
                }
                _ => entity,
            };
            entities.push((entity, at..at + used));
            at += used;
        }
        Ok(Some(BlockEntities { bytes, entities }))
    }

    /// The block entity at a block, by the position it names.
    pub fn block_entity_at(&self, dimension: Dimension, [x, y, z]: [i32; 3]) -> Result<Option<NamedTag>> {
        let Some(BlockEntities { entities, .. }) =
            self.block_entities(dimension, x.div_euclid(16), z.div_euclid(16))?
        else {
            return Ok(None);
        };
        Ok(entities.into_iter().map(|(e, _)| e).find(|e| position_of(e) == Some([x, y, z].map(i64::from))))
    }

    /// The height the chunk stores for the column at block `x`, `z`: the y
    /// just above the highest block the game counts there (it leaves out
    /// blocks light passes through, such as grass and snow layers), or the
    /// dimension's lowest y where none counts. `None` without a `Data3D`.
    pub fn height_at(&self, dimension: Dimension, x: i32, z: i32) -> Result<Option<i32>> {
        let Some(d) = self.data_3d(dimension, x.div_euclid(16), z.div_euclid(16))? else { return Ok(None) };
        let local = |v: i32| v.rem_euclid(16).unsigned_abs() as usize;
        Ok(Some(i32::from(lowest_sub_chunk(dimension)) * 16 + i32::from(d.height(local(x), local(z)))))
    }

    /// The biome number at a block.
    pub fn biome_at(&self, dimension: Dimension, [x, y, z]: [i32; 3]) -> Result<Option<u32>> {
        let Some(d) = self.data_3d(dimension, x.div_euclid(16), z.div_euclid(16))? else { return Ok(None) };
        let sub = y.div_euclid(16) - i32::from(lowest_sub_chunk(dimension));
        let Ok(sub) = usize::try_from(sub) else { return Ok(None) };
        let local = |v: i32| v.rem_euclid(16) as usize;
        Ok(d.biome(sub, local(x), local(y), local(z)))
    }
}

fn folder_size(dir: &Path) -> u64 {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| match e.file_type() {
            Ok(t) if t.is_dir() => folder_size(&e.path()),
            Ok(_) => e.metadata().map_or(0, |m| m.len()),
            Err(_) => 0,
        })
        .sum()
}
