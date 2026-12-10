//! Hollowing and naturalizing, staged on the small fixture world (chunk
//! 0, 0 stores section 4 only: y 64 to 79).

mod common;

use common::{TempDir, world};
use cubit_chunk::{BlockState, Chunk};
use cubit_nbt::Flavor;
use cubit_world::Dimension;
use cubit_world::region::Region;
use cubit_world::stage::{Operation, Pattern, Selection, Stage};

fn state(s: &str) -> BlockState {
    s.parse().unwrap()
}

fn box_of(a: [i32; 3], b: [i32; 3]) -> Region {
    Region::Box(Selection::between(a, b))
}

fn name_at(stage: &Stage, [x, y, z]: [i32; 3]) -> String {
    let nbt = stage.staged_chunk(Dimension::Overworld, 0, 0).unwrap().unwrap();
    let chunk = Chunk::from_nbt(cubit_nbt::from_slice_prefix(&nbt, Flavor::Java).unwrap().0).unwrap();
    let local = |v: i32| usize::try_from(v.rem_euclid(16)).unwrap();
    let b = chunk.block(local(x), y, local(z)).unwrap();
    if b.properties.is_empty() || b.name != "minecraft:grass_block" {
        b.name.clone()
    } else {
        format!("{}[snowy={}]", b.name, b.property("snowy").unwrap_or("?"))
    }
}

#[test]
fn hollowing_keeps_the_shell_and_empties_what_it_encloses() {
    let dir = TempDir::new("terrain-hollow");
    let world = world(&dir.0);
    let mut stage = Stage::open(&dir.0.join("stage"), &world).unwrap();
    let cube = Operation::fill(
        "Stone cube",
        Dimension::Overworld,
        Selection::between([6, 65, 6], [10, 69, 10]),
        Pattern::single(state("stone")),
        None,
    );
    stage.apply(&cube).unwrap();

    // The region reaches beyond the cube, so the air around it is outside.
    let op = Operation::hollow(
        "Hollow",
        Dimension::Overworld,
        box_of([5, 64, 5], [11, 70, 11]),
        1,
        Pattern::single(state("air")),
    )
    .unwrap();
    let preview = stage.preview(&op).unwrap();
    assert_eq!(preview.blocks, 27, "the 3 x 3 x 3 inside");
    stage.apply(&op).unwrap();
    assert_eq!(name_at(&stage, [8, 67, 8]), "minecraft:air");
    assert_eq!(name_at(&stage, [6, 67, 8]), "minecraft:stone", "the wall stays");
    assert_eq!(name_at(&stage, [8, 69, 8]), "minecraft:stone", "the roof stays");

    // Hollowing again changes nothing: the inside is air now, enclosed and replaced by air.
    assert_eq!(stage.preview(&op).unwrap().blocks, 0);
    // Filling it with glass instead: the enclosed air becomes glass, the shell stays.
    let glass = Operation::hollow(
        "Hollow glass",
        Dimension::Overworld,
        box_of([5, 64, 5], [11, 70, 11]),
        1,
        Pattern::single(state("glass")),
    )
    .unwrap();
    assert_eq!(stage.preview(&glass).unwrap().blocks, 27);
}

#[test]
fn naturalizing_lays_grass_then_three_of_dirt_then_stone() {
    let dir = TempDir::new("terrain-naturalize");
    let world = world(&dir.0);
    let mut stage = Stage::open(&dir.0.join("stage"), &world).unwrap();
    stage
        .apply(&Operation::fill(
            "Stone",
            Dimension::Overworld,
            Selection::between([6, 64, 6], [8, 72, 8]),
            Pattern::single(state("stone")),
            None,
        ))
        .unwrap();
    // A glass block on one column: it stays and does not count as ground.
    stage
        .apply(&Operation::fill(
            "Glass",
            Dimension::Overworld,
            Selection::between([7, 73, 7], [7, 73, 7]),
            Pattern::single(state("glass")),
            None,
        ))
        .unwrap();
    // Snow on another: the grass under it is snowy.
    stage
        .apply(&Operation::fill(
            "Snow",
            Dimension::Overworld,
            Selection::between([6, 73, 6], [6, 73, 6]),
            Pattern::single(state("snow")),
            None,
        ))
        .unwrap();
    let op =
        Operation::naturalize("Naturalize", Dimension::Overworld, box_of([6, 64, 6], [8, 75, 8])).unwrap();
    let preview = stage.preview(&op).unwrap();
    assert_eq!(preview.blocks, 9 * 4, "each of 9 columns: one grass, three dirt");
    stage.apply(&op).unwrap();
    assert_eq!(name_at(&stage, [7, 72, 7]), "minecraft:grass_block[snowy=false]");
    assert_eq!(name_at(&stage, [7, 73, 7]), "minecraft:glass");
    assert_eq!(name_at(&stage, [6, 72, 6]), "minecraft:grass_block[snowy=true]");
    for y in 69..=71 {
        assert_eq!(name_at(&stage, [8, y, 8]), "minecraft:dirt");
    }
    assert_eq!(name_at(&stage, [8, 68, 8]), "minecraft:stone");
    assert_eq!(stage.preview(&op).unwrap().blocks, 0, "naturalizing again changes nothing");
}
