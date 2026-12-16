//! Deleting chunks in a stage, on the fixture world: chunk 0, 0 (the only
//! chunk of r.0.0.mca) and chunk -1, 0 (of r.-1.0.mca).

mod common;

use common::{TempDir, world};
use cubit_session::{Change, Contents};
use cubit_world::Dimension;
use cubit_world::region::Region;
use cubit_world::stage::{Operation, Pattern, Selection, Stage, Staged, staged_in};

fn delete(a: [i32; 3], b: [i32; 3]) -> Operation {
    Operation::delete_chunks("Delete chunks", Dimension::Overworld, Region::Box(Selection::between(a, b)))
        .unwrap()
}

/// Writes and deletes what the changes say, as a commit would.
fn commit(world: &std::path::Path, changes: Vec<Change>) {
    for c in changes {
        match c.contents {
            Some(Contents::Bytes(b)) => std::fs::write(world.join(&c.path), b).unwrap(),
            None => std::fs::remove_file(world.join(&c.path)).unwrap(),
            other => panic!("unexpected {other:?}"),
        }
    }
}

#[test]
fn a_deleted_chunk_is_gone_until_undone_and_saving_removes_it() {
    let dir = TempDir::new("delete-chunks");
    let world = world(&dir.0);
    let stage_dir = dir.0.join("stage");
    let mut stage = Stage::open(&stage_dir, &world).unwrap();

    // The box reaches chunks 0, 0 and 1, 0; the game made only the first.
    let op = delete([2, 60, 2], [20, 70, 4]);
    let preview = stage.preview(&op).unwrap();
    assert_eq!((preview.deleted, preview.ungenerated), (1, 1));
    assert_eq!(staged_in(&stage_dir, Dimension::Overworld, 0, 0).unwrap(), None, "a preview deletes nothing");

    let applied = stage.apply(&op).unwrap();
    assert_eq!(applied.deleted, 1);
    assert_eq!(staged_in(&stage_dir, Dimension::Overworld, 0, 0).unwrap(), Some(Staged::Gone));
    // An operation on the deleted chunk finds nothing there.
    let fill = Operation::fill(
        "Glass",
        Dimension::Overworld,
        Selection::between([1, 64, 1], [2, 64, 2]),
        Pattern::single("glass".parse().unwrap()),
        None,
    );
    assert_eq!(stage.preview(&fill).unwrap().ungenerated, 1);

    stage.undo().unwrap();
    assert_eq!(
        staged_in(&stage_dir, Dimension::Overworld, 0, 0).unwrap(),
        None,
        "undone, the world's chunk stands"
    );
    stage.redo().unwrap();
    assert_eq!(staged_in(&stage_dir, Dimension::Overworld, 0, 0).unwrap(), Some(Staged::Gone));

    // Reopened, it is still gone; saved, its region file goes, as it held nothing else.
    drop(stage);
    let stage = Stage::open(&stage_dir, &world).unwrap();
    let changes = stage.changes().unwrap();
    let paths: Vec<_> = changes.iter().map(|c| (c.path.clone(), c.contents.is_some())).collect();
    assert_eq!(paths, [("region/r.0.0.mca".to_owned(), false)]);
    commit(&world, changes);
    assert!(!world.join("region/r.0.0.mca").exists());
    assert!(world.join("region/r.-1.0.mca").exists(), "the other region stays");
}

/// A chunk edited and then deleted comes back on undo as the edit left it,
/// not as the world on disk has it, and undoing the edit too leaves nothing staged.
#[test]
fn undoing_a_delete_brings_back_the_chunk_with_its_staged_edits() {
    let dir = TempDir::new("delete-edited");
    let world = world(&dir.0);
    let stage_dir = dir.0.join("stage");
    let mut stage = Stage::open(&stage_dir, &world).unwrap();

    let glass = Operation::fill(
        "Glass",
        Dimension::Overworld,
        Selection::between([1, 64, 1], [2, 64, 2]),
        Pattern::single("glass".parse().unwrap()),
        None,
    );
    stage.apply(&glass).unwrap();
    let Some(Staged::Document(edited)) = staged_in(&stage_dir, Dimension::Overworld, 0, 0).unwrap() else {
        panic!("the fill stages the chunk");
    };

    assert_eq!(stage.apply(&delete([2, 60, 2], [4, 70, 4])).unwrap().deleted, 1);
    assert_eq!(staged_in(&stage_dir, Dimension::Overworld, 0, 0).unwrap(), Some(Staged::Gone));

    stage.undo().unwrap();
    assert_eq!(
        staged_in(&stage_dir, Dimension::Overworld, 0, 0).unwrap(),
        Some(Staged::Document(edited)),
        "undone, the chunk is back byte for byte as the fill left it"
    );
    stage.undo().unwrap();
    assert_eq!(
        staged_in(&stage_dir, Dimension::Overworld, 0, 0).unwrap(),
        None,
        "both undone, nothing is staged"
    );
    assert!(stage.changes().unwrap().is_empty(), "and saving would write nothing");
}

#[test]
fn chunks_of_two_regions_are_deleted_from_both() {
    let dir = TempDir::new("delete-two");
    let world = world(&dir.0);
    let mut stage = Stage::open(&dir.0.join("stage"), &world).unwrap();
    let summary = stage.apply(&delete([-20, 64, 0], [5, 64, 0])).unwrap();
    assert_eq!(summary.deleted, 2);
    let mut paths: Vec<_> =
        stage.changes().unwrap().into_iter().map(|c| (c.path, c.contents.is_some())).collect();
    paths.sort();
    assert_eq!(paths, [("region/r.-1.0.mca".to_owned(), false), ("region/r.0.0.mca".to_owned(), false)]);
}

fn prune(a: [i32; 3], b: [i32; 3], min_inhabited: Option<i64>) -> Operation {
    Operation::prune("Prune", Dimension::Overworld, Region::Box(Selection::between(a, b)), min_inhabited)
        .unwrap()
}

#[test]
fn pruning_deletes_every_chunk_outside_what_it_keeps() {
    let dir = TempDir::new("prune");
    let world = world(&dir.0);
    let stage_dir = dir.0.join("stage");
    let mut stage = Stage::open(&stage_dir, &world).unwrap();

    // Keeping a box in chunk 0, 0: chunk -1, 0 goes, wherever it is.
    let summary = stage.apply(&prune([2, 60, 2], [4, 70, 4], None)).unwrap();
    assert_eq!((summary.deleted, summary.kept), (1, 0));
    assert_eq!(staged_in(&stage_dir, Dimension::Overworld, -1, 0).unwrap(), Some(Staged::Gone));
    assert_eq!(staged_in(&stage_dir, Dimension::Overworld, 0, 0).unwrap(), None, "the kept chunk stands");
    let paths: Vec<_> =
        stage.changes().unwrap().into_iter().map(|c| (c.path, c.contents.is_some())).collect();
    assert_eq!(paths, [("region/r.-1.0.mca".to_owned(), false)]);
    // Pruning again finds nothing more to delete: the deleted chunk is gone already.
    assert_eq!(stage.preview(&prune([2, 60, 2], [4, 70, 4], None)).unwrap().deleted, 0);
    stage.undo().unwrap();
    assert_eq!(staged_in(&stage_dir, Dimension::Overworld, -1, 0).unwrap(), None, "undone, it stands");
}

#[test]
fn pruning_keeps_chunks_players_spent_long_enough_in() {
    let dir = TempDir::new("prune-inhabited");
    let world = world(&dir.0);
    let stage = Stage::open(&dir.0.join("stage"), &world).unwrap();
    // Every chunk has spent at least no time inhabited: none goes.
    let all = stage.preview(&prune([2, 60, 2], [4, 70, 4], Some(0))).unwrap();
    assert_eq!((all.deleted, all.kept), (0, 1));
    // No chunk was inhabited this long: the one outside goes.
    let none = stage.preview(&prune([2, 60, 2], [4, 70, 4], Some(i64::MAX))).unwrap();
    assert_eq!((none.deleted, none.kept), (1, 0));
}
