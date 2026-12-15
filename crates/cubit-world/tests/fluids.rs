//! Draining and settling water and lava in a stage, on the fixture world
//! (chunk 0 keeps the section y 64 to 79).

mod common;

use common::{TempDir, world};
use cubit_chunk::BlockState;
use cubit_world::Dimension;
use cubit_world::region::Region;
use cubit_world::stage::{FluidAction, Fluids, Operation, Pattern, Progress, Selection, Stage};

fn state(name: &str, props: &[(&str, &str)]) -> BlockState {
    BlockState {
        name: name.to_owned(),
        properties: props.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect(),
    }
}

fn put(stage: &mut Stage, at: [i32; 3], block: BlockState) {
    stage
        .apply(&Operation::fill(
            "Put",
            Dimension::Overworld,
            Selection::between(at, at),
            Pattern::single(block),
            None,
        ))
        .unwrap();
}

fn at(stage: &Stage, p: [i32; 3]) -> String {
    let copy = stage.copy(Dimension::Overworld, Selection::between(p, p), &Progress::new()).unwrap();
    copy.block([0, 0, 0]).map(ToString::to_string).unwrap_or_default()
}

/// The fixture with, in a row at y 70, z 5: flowing water, a lava source,
/// kelp, a waterlogged slab, a bubble column, and stone.
fn scene(dir: &TempDir) -> Stage {
    let world = world(&dir.0);
    let mut stage = Stage::open(&dir.0.join("stage"), &world).unwrap();
    put(&mut stage, [2, 70, 5], state("minecraft:water", &[("level", "3")]));
    put(&mut stage, [3, 70, 5], state("minecraft:lava", &[("level", "0")]));
    put(&mut stage, [4, 70, 5], state("minecraft:kelp", &[("age", "5")]));
    put(&mut stage, [5, 70, 5], state("minecraft:oak_slab", &[("type", "bottom"), ("waterlogged", "true")]));
    put(&mut stage, [6, 70, 5], state("minecraft:bubble_column", &[("drag", "true")]));
    put(&mut stage, [7, 70, 5], state("minecraft:lava", &[("level", "6")]));
    stage
}

fn row() -> Region {
    Region::Box(Selection::between([0, 70, 5], [8, 70, 5]))
}

#[test]
fn draining_takes_water_and_what_holds_it_and_dries_waterlogged_blocks() {
    let dir = TempDir::new("fluids-drain");
    let mut stage = scene(&dir);
    let drain = Fluids { action: FluidAction::Drain { waterlogged: true }, water: true, lava: false };
    let summary =
        stage.apply(&Operation::fluids("Drain", Dimension::Overworld, row(), drain).unwrap()).unwrap();
    assert_eq!(summary.blocks, 4, "water, kelp, the slab's water, the bubble column");
    assert_eq!(at(&stage, [2, 70, 5]), "minecraft:air");
    assert!(at(&stage, [3, 70, 5]).starts_with("minecraft:lava"), "lava left: only water drained");
    assert_eq!(at(&stage, [4, 70, 5]), "minecraft:air");
    assert!(at(&stage, [5, 70, 5]).contains("waterlogged=false"), "{}", at(&stage, [5, 70, 5]));
    assert_eq!(at(&stage, [6, 70, 5]), "minecraft:air");
    // Lava too, without drying: both lava blocks go, nothing else changes.
    let lava = Fluids { action: FluidAction::Drain { waterlogged: false }, water: false, lava: true };
    let summary =
        stage.apply(&Operation::fluids("Drain lava", Dimension::Overworld, row(), lava).unwrap()).unwrap();
    assert_eq!(summary.blocks, 2);
    assert_eq!(
        (at(&stage, [3, 70, 5]), at(&stage, [7, 70, 5])),
        ("minecraft:air".to_owned(), "minecraft:air".to_owned())
    );
}

#[test]
fn settling_makes_flowing_fluids_sources_and_leaves_the_rest() {
    let dir = TempDir::new("fluids-settle");
    let mut stage = scene(&dir);
    let settle = Fluids { action: FluidAction::Settle, water: true, lava: true };
    let summary =
        stage.apply(&Operation::fluids("Settle", Dimension::Overworld, row(), settle).unwrap()).unwrap();
    assert_eq!(summary.blocks, 2, "the flowing water and the flowing lava; the lava source already is one");
    assert!(at(&stage, [2, 70, 5]).contains("level=0"), "{}", at(&stage, [2, 70, 5]));
    assert!(at(&stage, [7, 70, 5]).contains("level=0"), "{}", at(&stage, [7, 70, 5]));
    assert!(at(&stage, [4, 70, 5]).starts_with("minecraft:kelp"), "kelp stays");
}
