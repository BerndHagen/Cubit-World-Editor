//! Finding blocks in a stage, on the fixture world: chests at x 1 to 3,
//! y 64, z 0 in chunk 0, 0; chunk -1, 0 all air.

mod common;

use common::{TempDir, world};
use cubit_world::Dimension;
use cubit_world::region::Region;
use cubit_world::stage::{Mask, Operation, Pattern, Progress, Selection, Stage};

fn mask(text: &str) -> Mask {
    Mask::new(vec![text.parse().unwrap()])
}

#[test]
fn blocks_are_found_nearest_first_counted_and_kept_within() {
    let dir = TempDir::new("find");
    let world = world(&dir.0);
    let stage = Stage::open(&dir.0.join("stage"), &world).unwrap();
    let found = stage
        .find(Dimension::Overworld, &mask("minecraft:chest"), None, [5, 64, 0], &Progress::new())
        .unwrap();
    assert_eq!((found.total, found.chunks), (3, 2));
    let at: Vec<[i32; 3]> = found.positions.iter().map(|(p, _)| *p).collect();
    assert_eq!(at, [[3, 64, 0], [2, 64, 0], [1, 64, 0]], "nearest to x 5 first");
    assert_eq!(found.positions[0].1.name, "minecraft:chest");
    // A state in the mask narrows it; a region keeps it within.
    assert_eq!(
        stage
            .find(
                Dimension::Overworld,
                &mask("minecraft:chest[facing=south]"),
                None,
                [0, 0, 0],
                &Progress::new()
            )
            .unwrap()
            .total,
        0
    );
    let within = Region::Box(Selection::between([0, 0, 0], [2, 100, 0]));
    let found = stage
        .find(Dimension::Overworld, &mask("minecraft:chest"), Some(&within), [0, 0, 0], &Progress::new())
        .unwrap();
    assert_eq!((found.total, found.chunks), (2, 1));
}

#[test]
fn staged_edits_are_searched_as_they_stand() {
    let dir = TempDir::new("find-staged");
    let world = world(&dir.0);
    let mut stage = Stage::open(&dir.0.join("stage"), &world).unwrap();
    let glass = Operation::fill(
        "Glass",
        Dimension::Overworld,
        Selection::between([-3, 70, 1], [-2, 70, 1]),
        Pattern::single("glass".parse().unwrap()),
        None,
    );
    stage.apply(&glass).unwrap();
    let found = stage
        .find(Dimension::Overworld, &mask("minecraft:glass"), None, [0, 0, 0], &Progress::new())
        .unwrap();
    assert_eq!(found.total, 2, "the glass staged in chunk -1, 0");
    stage.undo().unwrap();
    assert_eq!(
        stage
            .find(Dimension::Overworld, &mask("minecraft:glass"), None, [0, 0, 0], &Progress::new())
            .unwrap()
            .total,
        0
    );
}
