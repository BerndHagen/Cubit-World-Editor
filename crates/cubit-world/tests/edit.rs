//! `set_block` on a small 1.21.11 world: block entities follow the game's
//! own rule for placing a block.

mod common;

use std::path::Path;

use common::{TempDir, apply, chunk_at, world};
use cubit_chunk::{BlockState, Chunk};
use cubit_nbt::Tag;
use cubit_world::Dimension;
use cubit_world::edit::set_block;

fn set(world: &Path, x: i32, block: &str) {
    let state: BlockState = block.parse().unwrap();
    apply(world, set_block(world, Dimension::Overworld, [x, 64, 0], &state).unwrap());
}

fn chunk(world: &Path) -> Chunk {
    chunk_at(world, 0)
}

/// The positions a chunk asks the game to fit, as stored in PostProcessing,
/// in world coordinates (the fixture's lowest section is -4).
fn shape_updates(chunk: &Chunk) -> Vec<[i32; 3]> {
    let root = chunk.nbt().tag.as_compound().unwrap();
    let Some(lists) = root.get_list("PostProcessing") else { return Vec::new() };
    let (cx, cz) = chunk.position();
    let mut out = Vec::new();
    for (i, entries) in lists.iter().enumerate() {
        let Tag::List(entries) = entries else { panic!("{entries:?}") };
        for e in entries.iter() {
            let Tag::Short(p) = e else { panic!("{e:?}") };
            let p = i32::from(*p);
            let section = i32::try_from(i).unwrap() - 4;
            out.push([cx * 16 + (p & 15), section * 16 + (p >> 4 & 15), cz * 16 + (p >> 8 & 15)]);
        }
    }
    out.sort_unstable();
    out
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

#[test]
fn the_game_is_asked_to_fit_the_block_and_its_neighbours_across_chunk_and_region_borders() {
    let dir = TempDir::new("shapes");
    let world = world(&dir.0);
    // x 0 is the chunk's western edge: its western neighbour is chunk -1, in region -1.
    let state: BlockState = "oak_fence".parse().unwrap();
    let changes = set_block(&world, Dimension::Overworld, [0, 64, 5], &state).unwrap();
    let mut paths: Vec<&str> = changes.iter().map(|c| c.path.as_str()).collect();
    paths.sort_unstable();
    assert_eq!(paths, ["region/r.-1.0.mca", "region/r.0.0.mca"]);
    apply(&world, changes);
    assert_eq!(
        shape_updates(&chunk(&world)),
        [[0, 63, 5], [0, 64, 4], [0, 64, 5], [0, 64, 6], [0, 65, 5], [1, 64, 5]]
    );
    assert_eq!(shape_updates(&chunk_at(&world, -1)), [[-1, 64, 5]]);
    // The neighbour's blocks are untouched; only the request was added.
    assert_eq!(chunk_at(&world, -1).block(15, 64, 5).unwrap().name, "minecraft:air");

    // Setting it again lists nothing twice.
    apply(&world, set_block(&world, Dimension::Overworld, [0, 64, 5], &state).unwrap());
    assert_eq!(shape_updates(&chunk(&world)).len(), 6);
    assert_eq!(shape_updates(&chunk_at(&world, -1)).len(), 1);

    // z 0 is the northern edge; chunk 0, -1 was never generated, which is no error.
    let changes = set_block(&world, Dimension::Overworld, [8, 64, 0], &state).unwrap();
    assert_eq!(changes.iter().map(|c| c.path.as_str()).collect::<Vec<_>>(), ["region/r.0.0.mca"]);
}

#[test]
fn a_block_given_by_its_id_is_stored_with_every_property_as_the_game_writes_it() {
    let dir = TempDir::new("full-states");
    let world = world(&dir.0);

    // A pattern names blocks by id; before 26.3 the game stores every property.
    set(&world, 7, "oak_log");
    set(&world, 8, "oak_stairs[facing=east]");
    set(&world, 9, "stone");

    let c = chunk(&world);
    assert_eq!(c.block(7, 64, 0).unwrap(), &"minecraft:oak_log[axis=y]".parse::<BlockState>().unwrap());
    let stairs = c.block(8, 64, 0).unwrap();
    assert_eq!(
        (
            stairs.property("facing"),
            stairs.property("half"),
            stairs.property("shape"),
            stairs.properties.len()
        ),
        (Some("east"), Some("bottom"), Some("straight"), 4)
    );
    assert_eq!(c.block(9, 64, 0).unwrap(), &"minecraft:stone".parse::<BlockState>().unwrap());
}
