//! `set_block` on a small 1.21.11 world: block entities follow the game's
//! own rule for placing a block.

use std::borrow::Cow;
use std::io::Write;
use std::path::{Path, PathBuf};

use cubit_anvil::{ChunkIndex, Compression, Region, RegionBuilder, StoredChunk};
use cubit_chunk::packed::{Packing, pack};
use cubit_chunk::{BlockState, Chunk};
use cubit_nbt::{Compound, Flavor, List, NamedTag, Tag};
use cubit_session::{Change, Contents};
use cubit_world::Dimension;
use cubit_world::edit::set_block;
use flate2::write::GzEncoder;

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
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

fn compound(entries: Vec<(&str, Tag)>) -> Compound {
    let mut c = Compound::new();
    for (k, v) in entries {
        c.insert(k, v);
    }
    c
}

fn text(s: &str) -> Tag {
    Tag::String(s.into())
}

fn list(items: Vec<Tag>) -> Tag {
    Tag::List(List::from_items(items).unwrap())
}

fn chest_entity(x: i32, with_diamond: bool) -> Tag {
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
fn world(dir: &Path) -> PathBuf {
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
    let chunk = compound(vec![
        ("DataVersion", Tag::Int(4671)),
        ("xPos", Tag::Int(0)),
        ("zPos", Tag::Int(0)),
        ("yPos", Tag::Int(-4)),
        ("Status", text("minecraft:full")),
        ("isLightOn", Tag::Byte(1)),
        ("sections", list(vec![Tag::Compound(section)])),
        ("block_entities", list((1..=3).map(|x| chest_entity(x, true)).collect())),
        ("Heightmaps", Tag::Compound(Compound::new())),
    ]);
    let nbt = cubit_nbt::to_vec(&NamedTag::new(Tag::Compound(chunk)), Flavor::Java).unwrap();
    let mut builder = RegionBuilder::new();
    builder.insert(
        ChunkIndex::new(0, 0).unwrap(),
        StoredChunk {
            compression: Compression::Zlib,
            external: false,
            data: Cow::Owned(Compression::Zlib.compress(&nbt).unwrap()),
            timestamp: 0,
        },
    );
    std::fs::write(world.join("region/r.0.0.mca"), builder.build().unwrap().region).unwrap();
    world
}

/// Writes the changes as a session would commit them.
fn apply(world: &Path, changes: Vec<Change>) {
    for change in changes {
        match change.contents {
            Some(Contents::Bytes(bytes)) => std::fs::write(world.join(&change.path), bytes).unwrap(),
            other => panic!("unexpected change {other:?}"),
        }
    }
}

fn set(world: &Path, x: i32, block: &str) {
    let state: BlockState = block.parse().unwrap();
    apply(world, set_block(world, Dimension::Overworld, [x, 64, 0], &state).unwrap());
}

fn chunk(world: &Path) -> Chunk {
    let region = Region::open(&world.join("region/r.0.0.mca")).unwrap();
    let stored = region.chunk(ChunkIndex::new(0, 0).unwrap()).unwrap().unwrap();
    Chunk::from_nbt(cubit_nbt::from_slice_prefix(&stored.decompress().unwrap(), Flavor::Java).unwrap().0)
        .unwrap()
}

/// The block entity at x (y 64, z 0): its id and whether it holds items.
fn entity(chunk: &Chunk, x: i32) -> Option<(String, bool)> {
    chunk.block_entity_at([x, 64, 0]).map(|b| (b.id().unwrap().to_owned(), b.nbt().contains_key("Items")))
}

#[test]
fn block_entities_follow_the_games_rule_for_placing_blocks() {
    let dir = TempDir::new("block-entities");
    let world = world(&dir.0);

    // Another block: the chest's data goes with it.
    set(&world, 1, "stone");
    // Another block with a block entity of its own: a fresh one of its type.
    set(&world, 2, "furnace");
    // The same block in another state keeps its data.
    set(&world, 3, "chest[facing=east]");
    // A block placed on air gets the block entity the game would create.
    set(&world, 5, "chest");
    // ... and keeps that one when its state changes.
    set(&world, 5, "chest[facing=west]");
    // A block no table knows, such as a mod's, is left to the game.
    set(&world, 6, "mymod:crate");

    let c = chunk(&world);
    assert_eq!(entity(&c, 1), None);
    assert_eq!(entity(&c, 2), Some(("minecraft:furnace".into(), false)));
    assert_eq!(entity(&c, 3), Some(("minecraft:chest".into(), true)));
    assert_eq!(entity(&c, 5), Some(("minecraft:chest".into(), false)));
    assert_eq!(entity(&c, 6), None);
    assert_eq!(c.block_entities().count(), 3, "one per position");
    assert_eq!(c.block(3, 64, 0).unwrap().property("facing"), Some("east"));
}
