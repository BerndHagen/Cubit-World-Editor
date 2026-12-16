//! The stored data of a chunk in a stage, on the fixture world: chests with
//! a diamond at x 1 to 3, y 64, z 0 in chunk 0, 0, the rest of section 4 air.

mod common;

use std::borrow::Cow;
use std::path::Path;

use common::{TempDir, chunk_at, compound, entities_at, entity, list, text, world, write_entities};
use cubit_anvil::{ChunkIndex, Compression, Region as RegionFile, RegionBuilder, StoredChunk};
use cubit_nbt::{Flavor, NamedTag, Tag, snbt};
use cubit_session::Contents;
use cubit_world::Dimension;
use cubit_world::chunk_data::{ChunkEdit, Part};
use cubit_world::raw_data::{RawEdit, RawNode};
use cubit_world::region::Region;
use cubit_world::stage::{Operation, Selection, Stage};

const HERE: Dimension = Dimension::Overworld;

fn path(p: &str) -> Vec<String> {
    p.split('/').filter(|s| !s.is_empty()).map(str::to_owned).collect()
}

fn set(part: Part, p: &str, value: &str) -> ChunkEdit {
    ChunkEdit::Raw(
        part,
        RawEdit::Set { file: String::new(), path: path(p), value: snbt::parse(value).unwrap() },
    )
}

fn add(part: Part, p: &str, key: Option<&str>, value: &str) -> ChunkEdit {
    let key = key.map(str::to_owned);
    ChunkEdit::Raw(
        part,
        RawEdit::Add { file: String::new(), path: path(p), key, value: snbt::parse(value).unwrap() },
    )
}

fn remove(part: Part, p: &str) -> ChunkEdit {
    ChunkEdit::Raw(part, RawEdit::Remove { file: String::new(), path: path(p) })
}

fn edit(edits: Vec<ChunkEdit>) -> Operation {
    Operation::chunk_data("Chunk 0 0", HERE, (0, 0), edits)
}

fn node<'n>(root: &'n RawNode, p: &str) -> &'n RawNode {
    path(p).iter().fold(root, |n, part| n.children.iter().find(|c| c.name == *part).unwrap())
}

fn write_poi(world: &Path) {
    let record = compound(vec![
        ("type", text("minecraft:home")),
        ("pos", Tag::IntArray(vec![5, 64, 5])),
        ("free_tickets", Tag::Int(1)),
    ]);
    let section = compound(vec![("Valid", Tag::Byte(1)), ("Records", list(vec![Tag::Compound(record)]))]);
    let doc = compound(vec![
        ("DataVersion", Tag::Int(4671)),
        ("Sections", Tag::Compound(compound(vec![("4", Tag::Compound(section))]))),
    ]);
    let nbt = cubit_nbt::to_vec(&NamedTag::new(Tag::Compound(doc)), Flavor::Java).unwrap();
    let mut builder = RegionBuilder::new();
    for x in 0..2 {
        builder.insert(
            ChunkIndex::new(x, 0).unwrap(),
            StoredChunk {
                compression: Compression::Zlib,
                external: false,
                data: Cow::Owned(Compression::Zlib.compress(&nbt).unwrap()),
                timestamp: 0,
            },
        );
    }
    std::fs::create_dir_all(world.join("poi")).unwrap();
    std::fs::write(world.join("poi/r.0.0.mca"), builder.build().unwrap().region).unwrap();
}

fn poi_at(world: &Path, x: usize) -> Option<String> {
    let region = RegionFile::open(&world.join("poi/r.0.0.mca")).ok()?;
    let stored = region.chunk(ChunkIndex::new(x, 0).unwrap()).unwrap()?;
    let doc = cubit_nbt::from_slice_prefix(&stored.decompress().unwrap(), Flavor::Java).unwrap().0;
    Some(snbt::to_snbt(&doc.tag))
}

fn commit(world: &Path, stage: &Stage) {
    let changes = stage.changes().unwrap();
    let mut paths: Vec<_> = changes.iter().map(|c| c.path.clone()).collect();
    paths.sort();
    paths.dedup();
    assert_eq!(paths.len(), changes.len(), "each file is written once");
    for c in changes {
        match c.contents {
            Some(Contents::Bytes(b)) => std::fs::write(world.join(&c.path), b).unwrap(),
            None => std::fs::remove_file(world.join(&c.path)).unwrap(),
            other => panic!("unexpected {other:?}"),
        }
    }
}

#[test]
fn a_chunk_shows_its_parts_its_kinds_and_what_is_fixed() {
    let dir = TempDir::new("chunk-data-shown");
    let world = world(&dir.0);
    write_entities(&world, 0, vec![entity("minecraft:pig", [4.5, 65.0, 5.5], 0.0, 1)]);
    write_poi(&world);
    let stage = Stage::open(&dir.0.join("stage"), &world).unwrap();
    let data = stage.chunk_data(HERE, 0, 0).unwrap().unwrap();
    assert_eq!(data.parts.iter().map(|p| p.part).collect::<Vec<_>>(), Part::ALL);
    assert!(data.parts.iter().all(|p| p.bytes > 20) && data.damage.is_none());
    let blocks = &data.parts[0].tree;
    let known = |p: &str| node(blocks, p).known.as_ref().map(cubit_world::raw_data::Known::code);
    assert_eq!(known("xPos").as_deref(), Some("fixed"));
    assert_eq!(known("sections/0/Y").as_deref(), Some("fixed"));
    assert_eq!(known("sections/0/block_states").as_deref(), Some("blocks"));
    assert_eq!(known("sections/0/biomes").as_deref(), Some("biomes"));
    assert_eq!(known("Status"), None);
    let [section] = data.sections.as_slice() else { panic!("{:?}", data.sections) };
    assert_eq!(section.y, 4);
    let told: Vec<(String, u32)> = section.blocks.iter().map(|(s, n)| (s.name.clone(), *n)).collect();
    assert_eq!(told, [("minecraft:air".to_owned(), 4093), ("minecraft:chest".to_owned(), 3)]);
    assert_eq!(section.biomes, [("minecraft:plains".to_owned(), 64)]);
    assert!(stage.chunk_data(HERE, 9, 9).unwrap().is_none(), "not generated");

    let (names, tops, heights) = stage.land(HERE, (0, 0), 1).unwrap();
    assert_eq!(names, ["minecraft:chest"]);
    let at = |x: usize, z: usize| (16 + z) * 48 + 16 + x;
    assert_eq!((tops[at(1, 0)], heights[at(1, 0)]), (0, 64));
    assert_eq!(tops.iter().filter(|t| **t != u16::MAX).count(), 3);
}

#[test]
fn tags_of_all_three_parts_change_as_one_step_and_come_back() {
    let dir = TempDir::new("chunk-data-edit");
    let world = world(&dir.0);
    write_entities(&world, 0, vec![entity("minecraft:pig", [4.5, 65.0, 5.5], 0.0, 1)]);
    write_poi(&world);
    let mut stage = Stage::open(&dir.0.join("stage"), &world).unwrap();
    let before = stage.chunk_data(HERE, 0, 0).unwrap().unwrap();
    let summary = stage
        .apply(&edit(vec![
            add(Part::Blocks, "", Some("InhabitedTime"), "72000L"),
            set(Part::Blocks, "isLightOn", "0b"),
            set(Part::Entities, "Entities/0/id", "\"minecraft:cow\""),
            set(Part::Poi, "Sections/4/Records/0/free_tickets", "0"),
        ]))
        .unwrap();
    assert_eq!((summary.chunks, summary.blocks), (1, 0));
    let after = stage.chunk_data(HERE, 0, 0).unwrap().unwrap();
    assert_eq!(node(&after.parts[0].tree, "InhabitedTime").value.as_deref(), Some("72000L"));
    assert_eq!(node(&after.parts[2].tree, "Sections/4/Records/0/free_tickets").value.as_deref(), Some("0"));

    commit(&world, &stage);
    assert_eq!(chunk_at(&world, 0).inhabited_ticks(), Some(72_000));
    assert_eq!(entities_at(&world, 0).unwrap()[0].get_str("id"), Some("minecraft:cow"));
    assert!(poi_at(&world, 0).unwrap().contains("free_tickets: 0"));
    assert!(poi_at(&world, 1).unwrap().contains("free_tickets: 1"), "its neighbour as it was");

    // On a fresh copy: undone, the stage has nothing left to write.
    let dir = TempDir::new("chunk-data-undo");
    let world = common::world(&dir.0);
    write_poi(&world);
    let mut stage = Stage::open(&dir.0.join("stage"), &world).unwrap();
    stage.apply(&edit(vec![remove(Part::Poi, "Sections/4"), remove(Part::Blocks, "Status")])).unwrap();
    assert!(stage.has_changes());
    stage.undo().unwrap();
    let undone = stage.chunk_data(HERE, 0, 0).unwrap().unwrap();
    assert_eq!(undone.parts[0].tree, before.parts[0].tree);
    assert!(stage.changes().unwrap().is_empty());
}

#[test]
fn a_kind_of_block_and_a_biome_are_replaced_in_their_section() {
    let dir = TempDir::new("chunk-data-replace");
    let world = world(&dir.0);
    let mut stage = Stage::open(&dir.0.join("stage"), &world).unwrap();
    let chest = stage.chunk_data(HERE, 0, 0).unwrap().unwrap().sections[0].blocks[1].0.clone();
    let op = edit(vec![
        ChunkEdit::ReplaceBlock { section: 4, from: chest, to: "minecraft:stone".parse().unwrap() },
        ChunkEdit::ReplaceBiome {
            section: 4,
            from: "minecraft:plains".into(),
            to: "minecraft:desert".into(),
        },
    ]);
    let summary = stage.apply(&op).unwrap();
    assert_eq!((summary.blocks, summary.biomes), (3, 64));
    commit(&world, &stage);
    let chunk = chunk_at(&world, 0);
    assert_eq!(chunk.block(2, 64, 0).unwrap().name, "minecraft:stone");
    assert_eq!(chunk.block_entities().count(), 0, "the chests' data went with them");
    assert_eq!(chunk.biome(8, 70, 8), Some("minecraft:desert"));
    let mut stage = Stage::open(&dir.0.join("stage2"), &world).unwrap();
    assert!(stage.apply(&op).is_err(), "there is no such chest any more");
    let wrong = edit(vec![ChunkEdit::ReplaceBiome {
        section: 4,
        from: "minecraft:desert".into(),
        to: "minecraft:nowhere".into(),
    }]);
    assert!(stage.apply(&wrong).is_err(), "no biome of the game's");
    let stone = stage.chunk_data(HERE, 0, 0).unwrap().unwrap().sections[0].blocks[1].0.clone();
    for (why, to) in [
        ("no block", "minecraft:stnoe"),
        ("no such property", "minecraft:oak_log[open=true]"),
        ("no such value", "minecraft:oak_log[axis=w]"),
    ] {
        let op =
            edit(vec![ChunkEdit::ReplaceBlock { section: 4, from: stone.clone(), to: to.parse().unwrap() }]);
        let result = stage.apply(&op);
        assert!(result.is_err(), "{why}: {result:?}");
    }
    let to = "minecraft:oak_log[axis=x]".parse().unwrap();
    stage.apply(&edit(vec![ChunkEdit::ReplaceBlock { section: 4, from: stone, to }])).unwrap();
}

#[test]
fn what_would_break_the_chunk_is_refused_and_nothing_is_staged() {
    let dir = TempDir::new("chunk-data-refused");
    let world = world(&dir.0);
    let mut stage = Stage::open(&dir.0.join("stage"), &world).unwrap();
    for (why, e) in [
        ("its place", set(Part::Blocks, "xPos", "5")),
        ("its version", set(Part::Blocks, "DataVersion", "1")),
        ("its sections", remove(Part::Blocks, "sections")),
        ("one section", remove(Part::Blocks, "sections/0")),
        ("a new section", add(Part::Blocks, "sections", None, "{Y: 5b}")),
        ("a section's height", set(Part::Blocks, "sections/0/Y", "3b")),
        ("packed blocks", remove(Part::Blocks, "sections/0/block_states/data")),
        ("a palette entry", add(Part::Blocks, "sections/0/block_states/palette", None, "{Name: \"a:b\"}")),
        ("the whole", set(Part::Blocks, "", "{}")),
        ("a list of text", set(Part::Blocks, "block_entities", "[\"a\"]")),
        ("heights that are none", set(Part::Blocks, "Heightmaps", "{WORLD_SURFACE: [L; 1L]}")),
        ("points it has not", set(Part::Poi, "Sections", "{}")),
    ] {
        let result = stage.apply(&edit(vec![set(Part::Blocks, "isLightOn", "0b"), e]));
        assert!(result.is_err(), "{why}: {result:?}");
        assert!(!stage.has_changes(), "{why}");
    }
    // Light arrays may be added to and taken from a section.
    stage.apply(&edit(vec![add(Part::Blocks, "sections/0", Some("SkyLight"), "[B; 1b]")])).unwrap();
    stage.apply(&edit(vec![remove(Part::Blocks, "sections/0/SkyLight")])).unwrap();
}

#[test]
fn deleting_a_chunk_takes_its_edited_points_of_interest_along() {
    let dir = TempDir::new("chunk-data-gone");
    let world = world(&dir.0);
    write_poi(&world);
    let mut stage = Stage::open(&dir.0.join("stage"), &world).unwrap();
    stage.apply(&edit(vec![set(Part::Poi, "Sections/4/Valid", "0b")])).unwrap();
    let here = Region::Box(Selection::between([0, 0, 0], [15, 100, 15]));
    stage.apply(&Operation::delete_chunks("Delete", HERE, here).unwrap()).unwrap();
    assert!(stage.chunk_data(HERE, 0, 0).unwrap().is_none());
    commit(&world, &stage);
    assert_eq!(poi_at(&world, 0), None);
    assert!(poi_at(&world, 1).is_some(), "the other chunk's stay");
}
