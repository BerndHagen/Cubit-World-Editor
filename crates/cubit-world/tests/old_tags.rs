//! Tags of chunks from before 1.13 changed in the world's own form.

use common::{TempDir, compound, list};
use cubit_anvil::{ChunkIndex, Region as RegionFile};
use cubit_nbt::{Compound, Flavor, NamedTag, Tag};
use cubit_world::Dimension;
use cubit_world::chunk_data::{ChunkEdit, Part};
use cubit_world::raw_data::RawEdit;
use cubit_world::stage::{Operation, Pattern, Selection, Stage};

mod common;

/// A world of 1.7 with one chunk: stone below, a sign, a modded tag nobody knows.
fn world(dir: &std::path::Path) -> std::path::PathBuf {
    let world = dir.join("world");
    std::fs::create_dir_all(world.join("region")).unwrap();
    let write = |c: Compound| cubit_nbt::to_vec(&NamedTag::new(Tag::Compound(c)), Flavor::Java).unwrap();
    let data = compound(vec![
        ("version", Tag::Int(19133)),
        ("GameRules", Tag::Compound(Compound::new())),
        ("SpawnX", Tag::Int(0)),
        ("SpawnY", Tag::Int(64)),
        ("SpawnZ", Tag::Int(0)),
    ]);
    std::fs::write(world.join("level.dat"), write(compound(vec![("Data", Tag::Compound(data))]))).unwrap();
    let mut blocks = vec![1i8; 4096];
    blocks[4095] = 63;
    let section = compound(vec![
        ("Y", Tag::Byte(0)),
        ("Blocks", Tag::ByteArray(blocks)),
        ("Data", Tag::ByteArray(vec![0; 2048])),
        ("BlockLight", Tag::ByteArray(vec![0; 2048])),
        ("SkyLight", Tag::ByteArray(vec![0; 2048])),
    ]);
    let line = |n: u8, t: &str| (format!("Text{n}"), Tag::String(t.into()));
    let mut sign = compound(vec![
        ("id", Tag::String("Sign".into())),
        ("x", Tag::Int(15)),
        ("y", Tag::Int(15)),
        ("z", Tag::Int(15)),
    ]);
    for (k, v) in [line(1, "[Private]"), line(2, "Steve"), line(3, ""), line(4, "")] {
        sign.insert(k.as_str(), v);
    }
    let level = compound(vec![
        ("xPos", Tag::Int(0)),
        ("zPos", Tag::Int(0)),
        ("LightPopulated", Tag::Byte(1)),
        ("TerrainPopulated", Tag::Byte(1)),
        ("InhabitedTime", Tag::Long(5)),
        ("SomeMod", Tag::Compound(compound(vec![("kept", Tag::Int(7))]))),
        ("HeightMap", Tag::IntArray(vec![16; 256])),
        ("Biomes", Tag::ByteArray(vec![1; 256])),
        ("Sections", list(vec![Tag::Compound(section)])),
        ("Entities", Tag::List(cubit_nbt::List::empty(cubit_nbt::TagKind::End))),
        ("TileEntities", list(vec![Tag::Compound(sign)])),
    ]);
    let nbt = write(compound(vec![("Level", Tag::Compound(level))]));
    let sectors = (nbt.len() + 5).div_ceil(4096);
    let mut region = vec![0u8; (2 + sectors) * 4096];
    region[2..4].copy_from_slice(&[2, u8::try_from(sectors).unwrap()]);
    region[8192..8196].copy_from_slice(&u32::try_from(nbt.len() + 1).unwrap().to_be_bytes());
    region[8196] = 3;
    region[8197..8197 + nbt.len()].copy_from_slice(&nbt);
    std::fs::write(world.join("region/r.0.0.mca"), region).unwrap();
    world
}

fn level(world: &std::path::Path) -> Compound {
    let region = RegionFile::open(&world.join("region/r.0.0.mca")).unwrap();
    let nbt = region.chunk(ChunkIndex::new(0, 0).unwrap()).unwrap().unwrap().decompress().unwrap();
    let doc = cubit_nbt::from_slice_prefix(&nbt, Flavor::Java).unwrap().0;
    let root = doc.tag.as_compound().unwrap();
    assert_eq!(root.len(), 1, "nothing of the stage's own is written: {root:?}");
    root.get_compound("Level").unwrap().clone()
}

fn set(path: &[&str], snbt: &str) -> ChunkEdit {
    ChunkEdit::Raw(
        Part::Blocks,
        RawEdit::Set {
            file: String::new(),
            path: path.iter().map(|s| (*s).to_owned()).collect(),
            value: cubit_nbt::snbt::parse(snbt).unwrap(),
        },
    )
}

fn chunk_edit(edits: Vec<ChunkEdit>) -> Operation {
    Operation::chunk_data("Chunk 0 0", Dimension::Overworld, (0, 0), edits)
}

#[test]
fn tags_are_changed_as_stored_and_later_blocks_keep_them() {
    let dir = TempDir::new("old-tags");
    let world = world(&dir.0);
    let before = level(&world);
    let mut stage = Stage::open(&dir.0.join("stage"), &world).unwrap();
    let shown = |stage: &Stage| {
        format!("{:?}", stage.chunk_data(Dimension::Overworld, 0, 0).unwrap().unwrap().parts[0].tree)
    };
    assert!(shown(&stage).contains("[Private]") && !shown(&stage).contains("front_text"));

    let sign = ["Level", "TileEntities", "0", "Text2"];
    stage
        .apply(&chunk_edit(vec![set(&["Level", "InhabitedTime"], "72000L"), set(&sign, "\"Alex\"")]))
        .unwrap();
    assert!(shown(&stage).contains("72000") && shown(&stage).contains("Alex"));
    // A block after it, and tags again after that.
    let glass = Operation::fill(
        "Fill",
        Dimension::Overworld,
        Selection::between([3, 5, 3], [3, 5, 3]),
        Pattern::single("minecraft:glass".parse().unwrap()),
        None,
    );
    stage.apply(&glass).unwrap();
    stage.apply(&chunk_edit(vec![set(&["Level", "SomeMod", "kept"], "8")])).unwrap();
    assert!(shown(&stage).contains("SomeMod") && !shown(&stage).contains("cubit:stored"));

    // Refused: what holds the chunk together, its packed blocks, and parts it has not.
    for path in
        [vec!["Level", "xPos"], vec!["Level", "Sections", "0", "Y"], vec!["Level", "Sections", "0", "Blocks"]]
    {
        assert!(stage.apply(&chunk_edit(vec![set(&path, "1")])).is_err(), "{path:?}");
    }
    let state = |s: &str| cubit_chunk::BlockState::new(s);
    let replace = |from: &str, to: &str| {
        chunk_edit(vec![ChunkEdit::ReplaceBlock { section: 0, from: state(from), to: state(to) }])
    };
    let refused = stage.apply(&replace("minecraft:stone", "minecraft:kelp_plant")).unwrap_err().to_string();
    assert!(refused.contains("1.7 has no minecraft:kelp_plant"), "{refused}");
    // Undone and done again.
    stage.undo().unwrap();
    assert!(shown(&stage).contains("72000"));
    stage.redo().unwrap();
    stage.apply(&replace("minecraft:glass", "minecraft:gold_block")).unwrap();

    common::apply(&world, stage.changes().unwrap());
    let after = level(&world);
    assert_eq!(after.get_i64("InhabitedTime"), Some(72000));
    assert_eq!(after.get_compound("SomeMod").unwrap().get_i64("kept"), Some(8));
    let of = |l: &Compound| l.get_list("TileEntities").unwrap().items()[0].as_compound().unwrap().clone();
    let mut sign = of(&before);
    sign.insert("Text2", Tag::String("Alex".into()));
    assert_eq!(of(&after), sign, "the rest of the sign as stored");
    let blocks = |l: &Compound| match l.get_list("Sections").unwrap().items()[0]
        .as_compound()
        .unwrap()
        .get("Blocks")
    {
        Some(Tag::ByteArray(b)) => b.clone(),
        _ => panic!(),
    };
    let mut wanted = blocks(&before);
    wanted[5 * 256 + 3 * 16 + 3] = 41;
    assert_eq!(blocks(&after), wanted);
    stage.close().unwrap();
}
