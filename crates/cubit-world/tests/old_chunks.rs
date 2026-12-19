//! A world Minecraft upgraded, whose land nobody has visited since: the game
//! upgrades a chunk only as it loads it, so such a world keeps chunks of every
//! version it was played in. Cubit reads those of 1.12, not older ones, and
//! writes neither: written in part, the game finds them broken and generates
//! the land anew over what was built there.

mod common;

use std::borrow::Cow;
use std::path::Path;
use std::sync::Arc;

use common::{TempDir, compound, list, text, world};
use cubit_anvil::{ChunkIndex, Compression, Region, RegionBuilder, StoredChunk};
use cubit_chunk::{Chunk, Encode};
use cubit_nbt::{Compound, Flavor, List, NamedTag, Tag, TagKind};
use cubit_world::clipboard::Clipboard;
use cubit_world::region::Region as Blocks;
use cubit_world::stage::{Operation, Pattern, Progress, Selection, Stage, Staged, staged_in};
use cubit_world::transform::Transform;
use cubit_world::{Dimension, mask::Mask};

/// A chunk of stone at y 0 to 15 as 1.12 (`Some(1343)`) or 1.8 (`None`) saved it.
fn old_chunk(cx: i32, version: Option<i32>) -> Vec<u8> {
    let section = compound(vec![
        ("Y", Tag::Byte(0)),
        ("Blocks", Tag::ByteArray(vec![1; 4096])),
        ("Data", Tag::ByteArray(vec![0; 2048])),
        ("BlockLight", Tag::ByteArray(vec![0; 2048])),
        ("SkyLight", Tag::ByteArray(vec![0; 2048])),
    ]);
    let level = compound(vec![
        ("xPos", Tag::Int(cx)),
        ("zPos", Tag::Int(0)),
        ("TerrainPopulated", Tag::Byte(1)),
        ("LightPopulated", Tag::Byte(1)),
        ("Sections", list(vec![Tag::Compound(section)])),
        ("TileEntities", Tag::List(List::empty(TagKind::Compound))),
        ("Entities", Tag::List(List::empty(TagKind::Compound))),
        ("Biomes", Tag::ByteArray(vec![1; 256])),
        ("HeightMap", Tag::IntArray(vec![16; 256])),
    ]);
    let mut root = Compound::new();
    if let Some(v) = version {
        root.insert("DataVersion", Tag::Int(v));
    }
    root.insert("Level", Tag::Compound(level));
    cubit_nbt::to_vec(&NamedTag::new(Tag::Compound(root)), Flavor::Java).unwrap()
}

/// The fixture world, its chunk 0, 0 of 1.21.11, with chunk 1, 0 of 1.12 and 2, 0 of 1.8 beside it.
fn mixed(dir: &Path) -> std::path::PathBuf {
    let world = world(dir);
    let path = world.join("region/r.0.0.mca");
    let at = |cx: usize| ChunkIndex::new(cx, 0).unwrap();
    let region = Region::open(&path).unwrap();
    let own = region.chunk(at(0)).unwrap().unwrap().decompress().unwrap();
    let mut builder = RegionBuilder::new();
    for (cx, nbt) in [(0, own.to_vec()), (1, old_chunk(1, Some(1343))), (2, old_chunk(2, None))] {
        let data = Cow::Owned(Compression::Zlib.compress(&nbt).unwrap());
        builder.insert(
            at(cx),
            StoredChunk { compression: Compression::Zlib, external: false, data, timestamp: 0 },
        );
    }
    std::fs::write(&path, builder.build().unwrap().region).unwrap();
    world
}

fn fill(a: [i32; 3], b: [i32; 3], block: &str) -> Operation {
    Operation::fill(
        "Fill",
        Dimension::Overworld,
        Selection::between(a, b),
        Pattern::single(block.parse().unwrap()),
        None,
    )
}

fn paste(clip: Arc<Clipboard>, at: [i32; 3]) -> Operation {
    Operation::paste("Paste", Dimension::Overworld, at, clip, Transform::IDENTITY, true)
}

#[test]
fn chunks_from_before_1_13_are_never_written() {
    let dir = TempDir::new("old-chunks");
    let world = mixed(&dir.0);
    let stage_dir = dir.0.join("stage");
    let mut stage = Stage::open(&stage_dir, &world).unwrap();
    for x in [20, 40] {
        for op in [fill([x, 70, 4], [x + 1, 70, 5], "gold_block"), fill([4, 70, 4], [x, 70, 5], "gold_block")]
        {
            let preview = stage.preview(&op).unwrap_err();
            assert!(
                preview.to_string().contains("Optimize World"),
                "a preview refuses it and says what to do: {preview}"
            );
            assert!(stage.apply(&op).is_err());
        }
    }
    for cx in 0..3 {
        assert_eq!(
            staged_in(&stage_dir, Dimension::Overworld, cx, 0).unwrap(),
            None,
            "nothing is staged of chunk {cx}"
        );
    }
}

#[test]
fn a_chunk_read_from_1_12_refuses_to_be_encoded() {
    let doc = cubit_nbt::from_slice_prefix(&old_chunk(1, Some(1343)), Flavor::Java).unwrap().0;
    let chunk = cubit_datafix::legacy::readable_chunk(doc).unwrap();
    assert!(chunk.is_read_only());
    assert!(chunk.to_nbt(Encode::Changed).is_err() && chunk.to_nbt(Encode::All).is_err());
}

#[test]
fn land_beside_old_chunks_is_edited_and_they_stay() {
    let dir = TempDir::new("old-chunks-beside");
    let world = mixed(&dir.0);
    let stage_dir = dir.0.join("stage");
    let mut stage = Stage::open(&stage_dir, &world).unwrap();
    // Fences on the border, which ask the chunk beside them to fit its blocks.
    stage.apply(&fill([15, 70, 4], [15, 70, 6], "oak_fence")).unwrap();
    assert!(matches!(staged_in(&stage_dir, Dimension::Overworld, 0, 0).unwrap(), Some(Staged::Document(_))));
    assert_eq!(staged_in(&stage_dir, Dimension::Overworld, 1, 0).unwrap(), None);
}

#[test]
fn a_search_and_a_count_read_land_from_before_1_13() {
    let dir = TempDir::new("old-chunks-find");
    let world = mixed(&dir.0);
    let stage = Stage::open(&dir.0.join("stage"), &world).unwrap();
    let stone = Mask::parse("stone", stage.world_version()).unwrap();
    let found = stage.find(Dimension::Overworld, &stone, None, [0, 0, 0], &Progress::new()).unwrap();
    assert_eq!(found.total, 2 * 4096, "the stone of 1.12 and that of 1.8");
    let all = Blocks::Box(Selection::between([32, 0, 0], [40, 10, 10]));
    let counted = stage.distribution(Dimension::Overworld, &all, &Progress::new()).unwrap();
    assert!(counted.counts.iter().any(|(s, n)| s.name == "minecraft:stone" && *n == 9 * 11 * 11));
}

#[test]
fn old_chunks_can_be_deleted() {
    let dir = TempDir::new("old-chunks-delete");
    let world = mixed(&dir.0);
    let stage_dir = dir.0.join("stage");
    let mut stage = Stage::open(&stage_dir, &world).unwrap();
    let area = Blocks::Box(Selection::between([16, 0, 0], [47, 10, 10]));
    let op = Operation::delete_chunks("Delete chunks", Dimension::Overworld, area).unwrap();
    assert_eq!(stage.apply(&op).unwrap().deleted, 2);
    assert_eq!(staged_in(&stage_dir, Dimension::Overworld, 2, 0).unwrap(), Some(Staged::Gone));
}

/// The fixture world, the root of its chunk 0, 0 changed.
fn with_chunk(dir: &Path, change: impl Fn(&mut Compound)) -> std::path::PathBuf {
    let world = world(dir);
    let path = world.join("region/r.0.0.mca");
    let at = ChunkIndex::new(0, 0).unwrap();
    let nbt = Region::open(&path).unwrap().chunk(at).unwrap().unwrap().decompress().unwrap().to_vec();
    let mut doc = cubit_nbt::from_slice_prefix(&nbt, Flavor::Java).unwrap().0;
    change(doc.tag.as_compound_mut().unwrap());
    let nbt = cubit_nbt::to_vec(&doc, Flavor::Java).unwrap();
    let mut builder = RegionBuilder::new();
    let data = Cow::Owned(Compression::Zlib.compress(&nbt).unwrap());
    builder.insert(at, StoredChunk { compression: Compression::Zlib, external: false, data, timestamp: 0 });
    std::fs::write(&path, builder.build().unwrap().region).unwrap();
    world
}

/// Chunk 0, 0 as Optimize World leaves land of before 1.18 until somebody goes
/// there: finished from y 0 up, the part below still to make (tools/gate/depths.mjs).
#[test]
fn land_that_awaits_its_depths_is_edited_from_0_up() {
    let dir = TempDir::new("awaits-depths");
    let world = with_chunk(&dir.0, |root| {
        root.insert("Status", text("minecraft:empty"));
        let before = compound(vec![("target_status", text("minecraft:spawn"))]);
        root.insert("below_zero_retrogen", Tag::Compound(before));
    });
    let stage_dir = dir.0.join("stage");
    let mut stage = Stage::open(&stage_dir, &world).unwrap();
    let done = stage.apply(&fill([4, -2, 4], [4, 70, 4], "gold_block")).unwrap();
    assert!(done.blocks > 0);
    assert_eq!((done.ungenerated, done.awaiting), (0, 1), "edited, and below 0 left alone");
    assert!(stage.height_range(Dimension::Overworld, 4, 4).unwrap().is_some_and(|h| h.0 >= 0));
    let set = |y: i32| {
        cubit_world::edit::set_block(&world, Dimension::Overworld, [8, y, 8], &"gold_block".parse().unwrap())
    };
    assert!(set(-1).unwrap_err().to_string().contains("below y 0"));
    assert!(set(70).is_ok());
}

/// The fixture's chunk 0, 0 as the game leaves land it only began to make.
#[test]
fn land_the_game_only_began_is_left_alone() {
    let dir = TempDir::new("unfinished");
    let world = with_chunk(&dir.0, |root| {
        root.insert("Status", text("minecraft:structure_starts"));
    });
    let stage_dir = dir.0.join("stage");
    let mut stage = Stage::open(&stage_dir, &world).unwrap();
    let done = stage.apply(&fill([4, 70, 4], [5, 70, 5], "gold_block")).unwrap();
    assert_eq!((done.blocks, done.ungenerated), (0, 1));
    assert_eq!(staged_in(&stage_dir, Dimension::Overworld, 0, 0).unwrap(), None);
    let set =
        cubit_world::edit::set_block(&world, Dimension::Overworld, [4, 70, 4], &"stone".parse().unwrap());
    assert!(set.unwrap_err().to_string().contains("not finished"));
}

/// A world of 1.21.11 with chunk 1, 0 as 1.16.5 left it: stone, a chest of 23 diamonds and a pig, both in the chunk.
fn with_1_16_chunk(dir: &Path) -> std::path::PathBuf {
    let world = world(dir);
    let path = world.join("region/r.0.0.mca");
    let at = |cx: usize| ChunkIndex::new(cx, 0).unwrap();
    let own = Region::open(&path).unwrap().chunk(at(0)).unwrap().unwrap().decompress().unwrap().to_vec();
    let named = |n: &str| Tag::Compound(compound(vec![("Name", text(n))]));
    let mut indices = vec![0u16; 4096];
    indices[0] = 1; // x 16, y 64, z 0
    let longs = cubit_chunk::packed::pack(&indices, 4, cubit_chunk::packed::Packing::Aligned).unwrap();
    let section = compound(vec![
        ("Y", Tag::Byte(4)),
        ("Palette", list(vec![named("minecraft:stone"), named("minecraft:chest")])),
        ("BlockStates", Tag::LongArray(longs)),
    ]);
    let diamonds =
        compound(vec![("id", text("minecraft:diamond")), ("Count", Tag::Byte(23)), ("Slot", Tag::Byte(0))]);
    let chest = compound(vec![
        ("id", text("minecraft:chest")),
        ("x", Tag::Int(16)),
        ("y", Tag::Int(64)),
        ("z", Tag::Int(0)),
        ("Items", list(vec![Tag::Compound(diamonds)])),
    ]);
    let pig = common::entity("minecraft:pig", [18.5, 80.0, 2.5], 0.0, 7);
    let level = compound(vec![
        ("xPos", Tag::Int(1)),
        ("zPos", Tag::Int(0)),
        ("Status", text("full")),
        ("Sections", list(vec![Tag::Compound(section)])),
        ("TileEntities", list(vec![Tag::Compound(chest)])),
        ("Entities", list(vec![Tag::Compound(pig)])),
        ("Biomes", Tag::IntArray(vec![1; 1024])),
    ]);
    let root = compound(vec![("DataVersion", Tag::Int(2586)), ("Level", Tag::Compound(level))]);
    let old = cubit_nbt::to_vec(&NamedTag::new(Tag::Compound(root)), Flavor::Java).unwrap();
    let mut builder = RegionBuilder::new();
    for (cx, nbt) in [(0, own), (1, old)] {
        let data = Cow::Owned(Compression::Zlib.compress(&nbt).unwrap());
        builder.insert(
            at(cx),
            StoredChunk { compression: Compression::Zlib, external: false, data, timestamp: 0 },
        );
    }
    std::fs::write(&path, builder.build().unwrap().region).unwrap();
    world
}

#[test]
fn what_an_older_chunk_holds_is_copied_in_the_worlds_form_and_back_in_its_own() {
    let dir = TempDir::new("old-form");
    let world = with_1_16_chunk(&dir.0);
    let stage_dir = dir.0.join("stage");
    let mut stage = Stage::open(&stage_dir, &world).unwrap();
    let copy = |s: &Stage, a, b| {
        Arc::new(s.copy(Dimension::Overworld, Selection::between(a, b), &Progress::new()).unwrap())
    };
    let old = copy(&stage, [16, 64, 0], [20, 90, 4]);
    assert_eq!(old.entities().len(), 1, "the pig the chunk itself keeps");
    stage.apply(&paste(old, [5, 70, 5])).unwrap();
    let new = copy(&stage, [1, 64, 0], [1, 64, 0]);
    stage.apply(&paste(new, [20, 70, 5])).unwrap();
    let item_in = |cx: i32, at: [i32; 3]| {
        let Some(Staged::Document(nbt)) = staged_in(&stage_dir, Dimension::Overworld, cx, 0).unwrap() else {
            panic!("chunk {cx} is staged")
        };
        let chunk = Chunk::from_nbt(cubit_nbt::from_slice_prefix(&nbt, Flavor::Java).unwrap().0).unwrap();
        let items = chunk.block_entity_at(at).unwrap().nbt().get_list("Items").unwrap().clone();
        items.items()[0].as_compound().unwrap().clone()
    };
    let in_new = item_in(0, [5, 70, 5]);
    assert_eq!((in_new.get_i64("count"), in_new.contains_key("Count")), (Some(23), false), "{in_new:?}");
    let in_old = item_in(1, [20, 70, 5]);
    assert_eq!((in_old.get_i64("Count"), in_old.contains_key("count")), (Some(1), false), "{in_old:?}");
}

#[test]
fn entities_an_older_chunk_keeps_are_seen_and_removed() {
    let dir = TempDir::new("old-entities");
    let world = with_1_16_chunk(&dir.0);
    let mut stage = Stage::open(&dir.0.join("stage"), &world).unwrap();
    let area = || Blocks::Box(Selection::between([16, 60, 0], [31, 90, 15]));
    let pigs = |s: &Stage| {
        let all = s.objects(Dimension::Overworld, &area(), &Progress::new()).unwrap();
        all.into_iter().filter(|o| o.id == "minecraft:pig").count()
    };
    assert_eq!(pigs(&stage), 1);
    let cut = Operation::cut_region("Cut", Dimension::Overworld, area()).unwrap();
    assert_eq!(stage.apply(&cut).unwrap().entities, 1);
    assert_eq!(pigs(&stage), 0);
}
