//! A small 1.21.11 world for edit tests, and helpers to read it back.
#![allow(dead_code, reason = "each test file uses its own share of these")]

use std::borrow::Cow;
use std::io::Write;
use std::path::{Path, PathBuf};

use cubit_anvil::{ChunkIndex, Compression, Region, RegionBuilder, StoredChunk};
use cubit_chunk::Chunk;
use cubit_chunk::packed::{Packing, pack};
use cubit_nbt::{Compound, Flavor, List, NamedTag, Tag};
use cubit_session::{Change, Contents};
use flate2::write::GzEncoder;

pub struct TempDir(pub PathBuf);

impl TempDir {
    pub fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("cubit-world-edit-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn compound(entries: Vec<(&str, Tag)>) -> Compound {
    let mut c = Compound::new();
    for (k, v) in entries {
        c.insert(k, v);
    }
    c
}

pub fn text(s: &str) -> Tag {
    Tag::String(s.into())
}

pub fn list(items: Vec<Tag>) -> Tag {
    Tag::List(List::from_items(items).unwrap())
}

pub fn chest_entity(x: i32, with_diamond: bool) -> Tag {
    let mut c = compound(vec![
        ("id", text("minecraft:chest")),
        ("x", Tag::Int(x)),
        ("y", Tag::Int(64)),
        ("z", Tag::Int(0)),
    ]);
    if with_diamond {
        let diamond =
            compound(vec![("Slot", Tag::Byte(0)), ("id", text("minecraft:diamond")), ("count", Tag::Int(1))]);
        c.insert("Items", list(vec![Tag::Compound(diamond)]));
    }
    Tag::Compound(c)
}

/// A 1.21.11 world whose chunk 0, 0 has chests with diamonds at x 1, 2 and 3
/// (y 64, z 0), in section 4; every other section is left out, as only the
/// edited one matters here.
pub fn world(dir: &Path) -> PathBuf {
    let world = dir.join("W");
    let level = compound(vec![("Data", Tag::Compound(compound(vec![("DataVersion", Tag::Int(4671))])))]);
    let bytes = cubit_nbt::to_vec(&NamedTag::new(Tag::Compound(level)), Flavor::Java).unwrap();
    let mut gz = GzEncoder::new(Vec::new(), flate2::Compression::default());
    gz.write_all(&bytes).unwrap();
    std::fs::create_dir_all(world.join("region")).unwrap();
    std::fs::write(world.join("level.dat"), gz.finish().unwrap()).unwrap();

    let mut indices = vec![0u16; 4096];
    indices[1..=3].fill(1); // x 1 to 3 at y 64, z 0
    let chest_state = compound(vec![
        (
            "Properties",
            Tag::Compound(compound(vec![
                ("facing", text("north")),
                ("type", text("single")),
                ("waterlogged", text("false")),
            ])),
        ),
        ("Name", text("minecraft:chest")),
    ]);
    let section = compound(vec![
        ("Y", Tag::Byte(4)),
        (
            "block_states",
            Tag::Compound(compound(vec![
                (
                    "palette",
                    list(vec![
                        Tag::Compound(compound(vec![("Name", text("minecraft:air"))])),
                        Tag::Compound(chest_state),
                    ]),
                ),
                ("data", Tag::LongArray(pack(&indices, 4, Packing::Aligned).unwrap())),
            ])),
        ),
    ]);
    write_chunk(&world, 0, section, list((1..=3).map(|x| chest_entity(x, true)).collect()));
    // Its western neighbour, all air, in the next region file.
    let air = compound(vec![
        ("Y", Tag::Byte(4)),
        (
            "block_states",
            Tag::Compound(compound(vec![(
                "palette",
                list(vec![Tag::Compound(compound(vec![("Name", text("minecraft:air"))]))]),
            )])),
        ),
    ]);
    write_chunk(&world, -1, air, Tag::List(List::empty(cubit_nbt::TagKind::End)));
    world
}

/// Writes chunk `cx`, 0 with one section, alone in its region file; a
/// section without biomes gets plains.
pub fn write_chunk(world: &Path, cx: i32, mut section: Compound, block_entities: Tag) {
    if !section.contains_key("biomes") {
        let plains = compound(vec![("palette", list(vec![text("minecraft:plains")]))]);
        section.insert("biomes", Tag::Compound(plains));
    }
    let chunk = compound(vec![
        ("DataVersion", Tag::Int(4671)),
        ("xPos", Tag::Int(cx)),
        ("zPos", Tag::Int(0)),
        ("yPos", Tag::Int(-4)),
        ("Status", text("minecraft:full")),
        ("isLightOn", Tag::Byte(1)),
        ("sections", list(vec![Tag::Compound(section)])),
        ("block_entities", block_entities),
        ("Heightmaps", Tag::Compound(Compound::new())),
    ]);
    let nbt = cubit_nbt::to_vec(&NamedTag::new(Tag::Compound(chunk)), Flavor::Java).unwrap();
    let mut builder = RegionBuilder::new();
    builder.insert(
        ChunkIndex::new(usize::try_from(cx.rem_euclid(32)).unwrap(), 0).unwrap(),
        StoredChunk {
            compression: Compression::Zlib,
            external: false,
            data: Cow::Owned(Compression::Zlib.compress(&nbt).unwrap()),
            timestamp: 0,
        },
    );
    let path = world.join(format!("region/r.{}.0.mca", cx.div_euclid(32)));
    std::fs::write(path, builder.build().unwrap().region).unwrap();
}

/// Writes the changes as a session would commit them.
pub fn apply(world: &Path, changes: Vec<Change>) {
    for change in changes {
        match change.contents {
            Some(Contents::Bytes(bytes)) => std::fs::write(world.join(&change.path), bytes).unwrap(),
            other => panic!("unexpected change {other:?}"),
        }
    }
}

pub fn chunk_at(world: &Path, cx: i32) -> Chunk {
    let region = Region::open(&world.join(format!("region/r.{}.0.mca", cx.div_euclid(32)))).unwrap();
    let index = ChunkIndex::new(usize::try_from(cx.rem_euclid(32)).unwrap(), 0).unwrap();
    let stored = region.chunk(index).unwrap().unwrap();
    Chunk::from_nbt(cubit_nbt::from_slice_prefix(&stored.decompress().unwrap(), Flavor::Java).unwrap().0)
        .unwrap()
}

/// An entity's data: its type, position, a yaw and a UUID.
pub fn entity(id: &str, pos: [f64; 3], yaw: f32, uuid: i32) -> Compound {
    compound(vec![
        ("id", text(id)),
        ("Pos", list(pos.iter().map(|&v| Tag::Double(v)).collect())),
        ("Rotation", list(vec![Tag::Float(yaw), Tag::Float(0.0)])),
        ("UUID", Tag::IntArray(vec![uuid, uuid, uuid, uuid])),
    ])
}

/// Writes the entity chunk `cx`, 0 with these entities, alone in its region file in `entities/`.
pub fn write_entities(world: &Path, cx: i32, entities: Vec<Compound>) {
    let chunk = compound(vec![
        ("DataVersion", Tag::Int(4671)),
        ("Position", Tag::IntArray(vec![cx, 0])),
        ("Entities", list(entities.into_iter().map(Tag::Compound).collect())),
    ]);
    let nbt = cubit_nbt::to_vec(&NamedTag::new(Tag::Compound(chunk)), Flavor::Java).unwrap();
    let mut builder = RegionBuilder::new();
    builder.insert(
        ChunkIndex::new(usize::try_from(cx.rem_euclid(32)).unwrap(), 0).unwrap(),
        StoredChunk {
            compression: Compression::Zlib,
            external: false,
            data: Cow::Owned(Compression::Zlib.compress(&nbt).unwrap()),
            timestamp: 0,
        },
    );
    std::fs::create_dir_all(world.join("entities")).unwrap();
    std::fs::write(
        world.join(format!("entities/r.{}.0.mca", cx.div_euclid(32))),
        builder.build().unwrap().region,
    )
    .unwrap();
}

/// The entities the world's entity file has for chunk `cx`, 0, if any.
pub fn entities_at(world: &Path, cx: i32) -> Option<Vec<Compound>> {
    let region = Region::open(&world.join(format!("entities/r.{}.0.mca", cx.div_euclid(32)))).ok()?;
    let index = ChunkIndex::new(usize::try_from(cx.rem_euclid(32)).unwrap(), 0).unwrap();
    let stored = region.chunk(index).unwrap()?;
    let doc = cubit_nbt::from_slice_prefix(&stored.decompress().unwrap(), Flavor::Java).unwrap().0;
    let chunk = cubit_chunk::EntityChunk::from_nbt(doc).unwrap();
    Some(chunk.entities().map(|e| e.nbt().clone()).collect())
}
