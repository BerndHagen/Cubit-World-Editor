//! The tools' operations on the small fixture world: chunk 0, 0 with chests
//! at x 1 to 3, y 64, z 0, and chunk -1, 0, all air; both store section 4
//! only (y 64 to 79).

mod common;

use std::path::Path;
use std::sync::Arc;

use common::{TempDir, chunk_at, world};
use cubit_chunk::{BlockState, Chunk};
use cubit_nbt::Flavor;
use cubit_world::Dimension;
use cubit_world::region::{BrushShape, Region};
use cubit_world::stage::{Hole, Operation, Pattern, Progress, Selection, Stage};
use cubit_world::transform::Transform;

fn setup(name: &str) -> (TempDir, std::path::PathBuf, Stage) {
    let dir = TempDir::new(name);
    let world = world(&dir.0);
    let stage = Stage::open(&dir.0.join("stage"), &world).unwrap();
    (dir, world, stage)
}

fn staged(stage: &Stage, world: &Path, cx: i32) -> Chunk {
    match stage.staged_chunk(Dimension::Overworld, cx, 0).unwrap() {
        Some(nbt) => Chunk::from_nbt(cubit_nbt::from_slice_prefix(&nbt, Flavor::Java).unwrap().0).unwrap(),
        None => chunk_at(world, cx),
    }
}

fn name(chunk: &Chunk, [x, y, z]: [i32; 3]) -> String {
    chunk
        .block(x.rem_euclid(16) as usize, y, z.rem_euclid(16) as usize)
        .map(|b| b.name.clone())
        .unwrap_or_default()
}

fn stone() -> Pattern {
    Pattern::single(BlockState::new("minecraft:stone"))
}

#[test]
fn a_brush_stroke_and_a_lasso_fill_their_shapes() {
    let (_dir, world, mut stage) = setup("tools-brush");
    // A sphere of radius 1: the block and its six neighbours.
    let brush = Region::Brush { points: vec![[8, 70, 8]], radius: 1.0, shape: BrushShape::Sphere };
    let s = stage
        .apply(&Operation::fill_region("Brush", Dimension::Overworld, brush, stone(), None).unwrap())
        .unwrap();
    assert_eq!(s.blocks, 7);
    // A pencil line across the chunk border, one block wide.
    let pencil =
        Region::Brush { points: vec![[-4, 72, 3], [4, 72, 3]], radius: 0.5, shape: BrushShape::Sphere };
    let s = stage
        .apply(&Operation::fill_region("Pencil", Dimension::Overworld, pencil, stone(), None).unwrap())
        .unwrap();
    assert_eq!((s.blocks, s.chunks), (9, 2));
    // A triangle on the ground, one block tall: its edges and the inside.
    let lasso = Region::Prism { points: vec![[0, 10], [4, 10], [0, 14]], min_y: 74, max_y: 74 };
    let s = stage
        .apply(&Operation::fill_region("Lasso", Dimension::Overworld, lasso, stone(), None).unwrap())
        .unwrap();
    assert_eq!(s.blocks, 15, "5 + 4 + 3 + 2 + 1 columns");
    let c = staged(&stage, &world, 0);
    assert_eq!(name(&c, [0, 74, 14]), "minecraft:stone");
    assert_eq!(name(&c, [4, 74, 14]), "minecraft:air");
}

#[test]
fn a_lasso_copy_leaves_what_is_outside_its_shape() {
    let (_dir, world, mut stage) = setup("tools-lasso-copy");
    stage
        .apply(&Operation::fill(
            "Floor",
            Dimension::Overworld,
            Selection::between([0, 66, 0], [4, 66, 4]),
            stone(),
            None,
        ))
        .unwrap();
    let lasso = Region::Prism { points: vec![[0, 0], [4, 0], [0, 4]], min_y: 66, max_y: 66 };
    let clip = Arc::new(stage.copy_region(Dimension::Overworld, &lasso, &Progress::new()).unwrap());
    assert_eq!(clip.counts(), (15, 15), "only the triangle's blocks");
    stage
        .apply(&Operation::paste("Paste", Dimension::Overworld, [-8, 66, 0], clip, Transform::IDENTITY, true))
        .unwrap();
    let c = staged(&stage, &world, -1);
    assert_eq!(name(&c, [-8, 66, 4]), "minecraft:stone");
    assert_eq!(name(&c, [-4, 66, 4]), "minecraft:air", "outside the triangle nothing was pasted");
}

#[test]
fn a_stack_repeats_the_copy() {
    let (_dir, world, mut stage) = setup("tools-stack");
    let clip = Arc::new(
        stage
            .copy(Dimension::Overworld, Selection::between([0, 64, 0], [4, 65, 2]), &Progress::new())
            .unwrap(),
    );
    let op = Operation::stack(
        "Stack",
        Dimension::Overworld,
        [0, 66, 0],
        [0, 2, 0],
        3,
        clip,
        Transform::IDENTITY,
        true,
    );
    assert_eq!(op.selection, Selection::between([0, 66, 0], [4, 71, 2]));
    let s = stage.apply(&op).unwrap();
    assert_eq!(s.blocks, 9, "three chests in each of three copies");
    let c = staged(&stage, &world, 0);
    for y in [66, 68, 70] {
        assert_eq!(name(&c, [2, y, 0]), "minecraft:chest", "y {y}");
        assert!(c.block_entity_at([2, y, 0]).is_some());
    }
}

#[test]
fn the_wand_selects_the_joined_blocks_of_one_kind() {
    let (_dir, _world, stage) = setup("tools-wand");
    let (blocks, complete) = stage.flood(Dimension::Overworld, [1, 64, 0], false, 1000).unwrap();
    assert!(complete);
    assert_eq!(blocks.len(), 3);
    let (some, complete) = stage.flood(Dimension::Overworld, [1, 64, 0], true, 2).unwrap();
    assert_eq!((some.len(), complete), (2, false));
    assert!(stage.flood(Dimension::Overworld, [8, 70, 8], false, 10).is_err(), "air is not selected");
}

#[test]
fn smoothing_lowers_a_spike_and_raises_its_foot() {
    let (_dir, world, mut stage) = setup("tools-smooth");
    let fill = |a, b| Operation::fill("Stone", Dimension::Overworld, Selection::between(a, b), stone(), None);
    stage.apply(&fill([0, 64, 0], [15, 66, 15])).unwrap();
    stage.apply(&fill([8, 67, 8], [8, 76, 8])).unwrap();
    let region = Region::Box(Selection::between([2, 64, 2], [13, 79, 13]));
    let s =
        stage.apply(&Operation::smooth("Smooth", Dimension::Overworld, region, 2, None).unwrap()).unwrap();
    assert!(s.blocks > 0);
    let c = staged(&stage, &world, 0);
    let height =
        |x: i32, z: i32| (64..=79).rev().find(|&y| name(&c, [x, y, z]) == "minecraft:stone").unwrap();
    assert!(height(8, 8) < 76, "the spike is lower: {}", height(8, 8));
    assert!(height(9, 8) > 66, "its foot is higher: {}", height(9, 8));
    assert_eq!(height(2, 2), 66, "far from it the ground stays");
    // Outside the region nothing changed.
    assert_eq!(height(0, 0), 66);
}

/// Whether the chest at a position holds the fixture's diamond.
fn has_diamond(chunk: &Chunk, at: [i32; 3]) -> bool {
    chunk.block_entity_at(at).is_some_and(|b| b.nbt().get("Items").is_some())
}

#[test]
fn smoothing_moves_a_chest_with_its_contents() {
    let (_dir, world, mut stage) = setup("tools-smooth-chest");
    let chest = Arc::new(
        stage
            .copy(Dimension::Overworld, Selection::between([1, 64, 0], [1, 64, 0]), &Progress::new())
            .unwrap(),
    );
    let fill = |a, b| Operation::fill("Stone", Dimension::Overworld, Selection::between(a, b), stone(), None);
    stage.apply(&fill([0, 64, 0], [15, 66, 15])).unwrap();
    stage.apply(&fill([8, 67, 8], [8, 75, 8])).unwrap();
    // The chest on top of the spike.
    stage
        .apply(&Operation::paste("Chest", Dimension::Overworld, [8, 76, 8], chest, Transform::IDENTITY, true))
        .unwrap();
    assert!(has_diamond(&staged(&stage, &world, 0), [8, 76, 8]));
    let region = Region::Box(Selection::between([2, 64, 2], [13, 79, 13]));
    stage.apply(&Operation::smooth("Smooth", Dimension::Overworld, region, 2, None).unwrap()).unwrap();
    let c = staged(&stage, &world, 0);
    let top = (64..=79).rev().find(|&y| name(&c, [8, y, 8]) != "minecraft:air").unwrap();
    assert!(top < 76, "the spike is lower: {top}");
    assert_eq!(name(&c, [8, top, 8]), "minecraft:chest", "its top block stays on top");
    assert!(has_diamond(&c, [8, top, 8]), "with its diamond");
    assert!(c.block_entity_at([8, 76, 8]).is_none(), "nothing is left where it was");
}

#[test]
fn raising_a_column_gives_a_repeated_chest_its_contents_once() {
    let (_dir, world, mut stage) = setup("tools-smooth-raise");
    let chest = Arc::new(
        stage
            .copy(Dimension::Overworld, Selection::between([1, 64, 0], [1, 64, 0]), &Progress::new())
            .unwrap(),
    );
    let fill = |a, b, block: &str| {
        Operation::fill(
            "Fill",
            Dimension::Overworld,
            Selection::between(a, b),
            Pattern::single(BlockState::new(block)),
            None,
        )
    };
    stage.apply(&fill([0, 64, 0], [15, 66, 15], "minecraft:stone")).unwrap();
    // A dip one block deep, a chest at its bottom: raising stretches the column and repeats the chest.
    stage.apply(&fill([8, 66, 8], [8, 66, 8], "minecraft:air")).unwrap();
    stage
        .apply(&Operation::paste("Chest", Dimension::Overworld, [8, 64, 8], chest, Transform::IDENTITY, true))
        .unwrap();
    let region = Region::Box(Selection::between([2, 64, 2], [13, 79, 13]));
    stage.apply(&Operation::smooth("Smooth", Dimension::Overworld, region, 1, None).unwrap()).unwrap();
    let c = staged(&stage, &world, 0);
    assert_eq!(name(&c, [8, 66, 8]), "minecraft:stone", "the dip is filled");
    let chests: Vec<i32> = (64..=66).filter(|&y| name(&c, [8, y, 8]) == "minecraft:chest").collect();
    assert_eq!(chests, [64, 65], "the chest is repeated");
    assert!(has_diamond(&c, [8, 64, 8]), "the lowest keeps the diamond");
    assert!(
        c.block_entity_at([8, 65, 8]).is_some() && !has_diamond(&c, [8, 65, 8]),
        "the copy is a new, empty chest"
    );
}

#[test]
fn lowering_keeps_a_buried_chest_and_fills_count_the_chests_they_remove() {
    let (_dir, world, mut stage) = setup("tools-smooth-buried");
    let chest = Arc::new(
        stage
            .copy(Dimension::Overworld, Selection::between([1, 64, 0], [1, 64, 0]), &Progress::new())
            .unwrap(),
    );
    let fill = |a, b| Operation::fill("Stone", Dimension::Overworld, Selection::between(a, b), stone(), None);
    // Stone over the fixture's three chests: the summary names them.
    let s = stage.apply(&fill([0, 64, 0], [15, 66, 15])).unwrap();
    assert_eq!(s.removed.into_iter().collect::<Vec<_>>(), [("minecraft:chest".to_owned(), 3)]);
    stage.apply(&fill([8, 67, 8], [8, 76, 8])).unwrap();
    // A chest inside the spike, at a row an even spread of the lowered column skips.
    let s = stage
        .apply(&Operation::paste("Chest", Dimension::Overworld, [8, 71, 8], chest, Transform::IDENTITY, true))
        .unwrap();
    assert!(s.removed.is_empty(), "stone has no data to remove");
    let region = Region::Box(Selection::between([2, 64, 2], [13, 79, 13]));
    let op = Operation::smooth("Smooth", Dimension::Overworld, region, 2, None).unwrap();
    let preview = stage.preview(&op).unwrap();
    let s = stage.apply(&op).unwrap();
    assert_eq!(preview.removed, s.removed);
    assert!(s.removed.is_empty(), "nothing removed: {:?}", s.removed);
    let c = staged(&stage, &world, 0);
    let top = (64..=79).rev().find(|&y| name(&c, [8, y, 8]) != "minecraft:air").unwrap();
    assert!(top < 76, "the spike is lower: {top}");
    let chests: Vec<i32> = (64..=top).filter(|&y| name(&c, [8, y, 8]) == "minecraft:chest").collect();
    assert_eq!(chests.len(), 1, "one chest in the column: {chests:?}");
    assert!(has_diamond(&c, [8, chests[0], 8]), "with its diamond");
    // Undo brings the column back, chest in place.
    stage.undo().unwrap();
    assert!(has_diamond(&staged(&stage, &world, 0), [8, 71, 8]));
}

#[test]
fn a_hole_is_filled_down_or_all_around_never_above_its_start() {
    let (_dir, _world, mut stage) = setup("tools-hole");
    let d = Dimension::Overworld;
    // A solid block of stone with a shaft 2 x 1 x 3 deep from its top (y 74),
    // and a side room off its bottom, across the chunk border at x 0.
    stage
        .apply(&Operation::fill("Stone", d, Selection::between([-6, 68, 2], [8, 74, 10]), stone(), None))
        .unwrap();
    stage.apply(&Operation::cut("Shaft", d, Selection::between([0, 72, 5], [1, 74, 5]))).unwrap();
    stage.apply(&Operation::cut("Room", d, Selection::between([-3, 72, 5], [-1, 73, 5]))).unwrap();
    let hole =
        |start, radius, depth, around| stage.hole(d, start, Hole { radius, depth, around }, &Progress::new());
    let (down, whole) = hole([0, 74, 5], 10, 10, false).unwrap();
    assert_eq!((down.len(), whole), (6, true), "the shaft alone");
    let (around, whole) = hole([0, 74, 5], 10, 10, true).unwrap();
    assert_eq!((around.len(), whole), (12, true), "and the room under the overhang");
    assert!(around.contains(&[-3, 73, 5]));
    assert_eq!(hole([0, 74, 5], 10, 2, true).unwrap().0.len(), 4 + 3, "two levels down");
    // From inside it does not climb above where it starts.
    assert!(hole([0, 73, 5], 10, 10, true).unwrap().0.iter().all(|p| p[1] <= 73));
    let (near, whole) = hole([0, 74, 5], 2, 10, true).unwrap();
    assert!(!near.contains(&[-3, 72, 5]) && !whole, "it goes on past the radius");
    assert!(hole([4, 70, 5], 10, 10, true).is_err(), "stone is no hole");
}
