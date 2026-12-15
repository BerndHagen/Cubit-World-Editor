//! Counting and trimming in a stage, on the fixture world: chunks 0 and -1
//! keep one section each, y 64 to 79; chests at x 1 to 3, y 64, z 0 in
//! chunk 0, the rest air.

mod common;

use common::{TempDir, world};
use cubit_chunk::BlockState;
use cubit_world::Dimension;
use cubit_world::region::Region;
use cubit_world::stage::{Mask, Operation, Pattern, Progress, Selection, Stage};

fn count_of(d: &cubit_world::distribution::Distribution, name: &str) -> u64 {
    d.by_block().counts.iter().find(|(s, _)| s.name == name).map_or(0, |(_, n)| *n)
}

#[test]
fn blocks_are_counted_and_heights_without_a_section_are_empty() {
    let dir = TempDir::new("count");
    let world = world(&dir.0);
    let stage = Stage::open(&dir.0.join("stage"), &world).unwrap();
    // 32 x 18 x 16: y 80 and 81 are above every section the chunks keep.
    let area = Region::Box(Selection::between([-16, 64, 0], [15, 81, 15]));
    let d = stage.distribution(Dimension::Overworld, &area, &Progress::new()).unwrap();
    assert_eq!((count_of(&d, "minecraft:chest"), count_of(&d, "minecraft:air")), (3, 32 * 16 * 16 - 3));
    assert_eq!((d.empty, d.total), (32 * 2 * 16, 32 * 18 * 16));
    // A chunk the game has not generated holds no block.
    let far = Region::Box(Selection::between([100, 64, 100], [101, 64, 101]));
    let none = stage.distribution(Dimension::Overworld, &far, &Progress::new()).unwrap();
    assert_eq!((none.blocks(), none.empty), (0, 4));
    // The copy of the chests and the air beside them.
    let copy = stage
        .copy(Dimension::Overworld, Selection::between([0, 64, 0], [3, 64, 0]), &Progress::new())
        .unwrap();
    let c = copy.distribution();
    assert_eq!((count_of(&c, "minecraft:chest"), count_of(&c, "minecraft:air"), c.empty), (3, 1, 0));
}

#[test]
fn trimming_keeps_the_smallest_box_of_what_the_mask_matches() {
    let dir = TempDir::new("trim");
    let world = world(&dir.0);
    let mut stage = Stage::open(&dir.0.join("stage"), &world).unwrap();
    stage
        .apply(&Operation::fill(
            "Stone",
            Dimension::Overworld,
            Selection::between([-10, 70, 2], [-9, 71, 4]),
            Pattern::single(BlockState::new("minecraft:stone")),
            None,
        ))
        .unwrap();
    let area = Region::Box(Selection::between([-16, 60, 0], [15, 90, 15]));
    let trim = |region: &Region, mask: Option<&Mask>| {
        stage.trimmed(Dimension::Overworld, region, mask, &Progress::new()).unwrap()
    };
    // Every block but air: the chests and the staged stone.
    assert_eq!(trim(&area, None), Some(Selection::between([-10, 64, 0], [3, 71, 4])));
    // Only the chests.
    let chests = Mask::new(vec![BlockState::new("minecraft:chest")]);
    assert_eq!(trim(&area, Some(&chests)), Some(Selection::between([1, 64, 0], [3, 64, 0])));
    // A lasso over chunk -1 alone: the stone.
    let lasso = Region::Prism { points: vec![[-16, 0], [-1, 0], [-1, 15], [-16, 15]], min_y: 60, max_y: 90 };
    assert_eq!(trim(&lasso, None), Some(Selection::between([-10, 70, 2], [-9, 71, 4])));
    // Only air: nothing to keep.
    assert_eq!(trim(&Region::Box(Selection::between([10, 75, 10], [12, 77, 12])), None), None);
}
