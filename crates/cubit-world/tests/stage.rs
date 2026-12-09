//! Staged editing on the small fixture world: chunk 0, 0 with chests at x 1
//! to 3 (y 64, z 0), and chunk -1, 0, all air; both store section 4 only
//! (y 64 to 79).

mod common;

use std::path::{Path, PathBuf};

use common::{TempDir, apply, chunk_at, world};
use cubit_chunk::{BlockState, Chunk};
use cubit_nbt::{Flavor, NamedTag, Tag};
use cubit_world::Dimension;
use cubit_world::stage::{Mask, Operation, Pattern, Selection, Stage, staged_changes_in};

fn state(s: &str) -> BlockState {
    s.parse().unwrap()
}

fn fill(name: &str, a: [i32; 3], b: [i32; 3], pattern: Pattern, mask: Option<Mask>) -> Operation {
    Operation::fill(name, Dimension::Overworld, Selection::between(a, b), pattern, mask)
}

fn stone_box() -> Operation {
    fill("Fill stone", [0, 64, 0], [4, 65, 2], Pattern::single(state("stone")), None)
}

/// The chunk as the stage shows it: staged, else the world's.
fn staged(stage: &Stage, world: &Path, cx: i32) -> Chunk {
    match stage.staged_chunk(Dimension::Overworld, cx, 0).unwrap() {
        Some(nbt) => Chunk::from_nbt(cubit_nbt::from_slice_prefix(&nbt, Flavor::Java).unwrap().0).unwrap(),
        None => chunk_at(world, cx),
    }
}

fn name_at(chunk: &Chunk, x: i32, y: i32, z: i32) -> String {
    chunk.block(x.rem_euclid(16) as usize, y, z.rem_euclid(16) as usize).unwrap().name.clone()
}

fn region_bytes(world: &Path) -> Vec<Vec<u8>> {
    ["region/r.0.0.mca", "region/r.-1.0.mca"].iter().map(|p| std::fs::read(world.join(p)).unwrap()).collect()
}

fn setup(name: &str) -> (TempDir, PathBuf, PathBuf) {
    let dir = TempDir::new(name);
    let world = world(&dir.0);
    let stage = dir.0.join("stage");
    (dir, world, stage)
}

#[test]
fn operations_are_staged_not_written_and_the_preview_counts_what_applying_does() {
    let (_dir, world, stage_dir) = setup("stage-apply");
    let before = region_bytes(&world);
    let mut stage = Stage::open(&stage_dir, &world).unwrap();
    let op = stone_box();
    let preview = stage.preview(&op).unwrap();
    assert_eq!(stage.staged_chunk(Dimension::Overworld, 0, 0).unwrap(), None, "a preview writes nothing");
    let applied = stage.apply(&op).unwrap();
    // 5 x 2 x 3 blocks, all changed: air and the three chests become stone.
    assert_eq!((preview.blocks, applied.blocks), (30, 30));
    // Chunk 0, 0 changes; chunk -1, 0 is asked to fit the neighbours at x -1.
    assert_eq!((preview.chunks, applied.chunks), (2, 2));
    assert_eq!(region_bytes(&world), before, "the world is untouched");
    let c = staged(&stage, &world, 0);
    assert_eq!(name_at(&c, 4, 65, 2), "minecraft:stone");
    assert_eq!(name_at(&c, 1, 64, 0), "minecraft:stone");
    assert!(c.block_entity_at([1, 64, 0]).is_none(), "the chest's data went with it");
    assert_eq!(name_at(&c, 5, 64, 0), "minecraft:air");
    assert!(stage.has_changes());
}

#[test]
fn undo_and_redo_survive_reopening_the_stage() {
    let (_dir, world, stage_dir) = setup("stage-undo");
    {
        let mut stage = Stage::open(&stage_dir, &world).unwrap();
        stage.apply(&stone_box()).unwrap();
        stage.apply(&fill("Glass", [6, 64, 6], [7, 64, 7], Pattern::single(state("glass")), None)).unwrap();
    }
    let mut stage = Stage::open(&stage_dir, &world).unwrap();
    assert_eq!((stage.history().len(), stage.applied()), (2, 2));
    assert_eq!(stage.history()[1].summary.name, "Glass");
    assert_eq!(stage.undo().unwrap().unwrap().name, "Glass");
    let c = staged(&stage, &world, 0);
    assert_eq!(
        (name_at(&c, 6, 64, 6), name_at(&c, 0, 64, 0)),
        ("minecraft:air".into(), "minecraft:stone".into())
    );
    drop(stage);

    let mut stage = Stage::open(&stage_dir, &world).unwrap();
    assert_eq!((stage.history().len(), stage.applied()), (2, 1), "the undone operation waits to be redone");
    assert_eq!(stage.redo().unwrap().unwrap().name, "Glass");
    assert_eq!(name_at(&staged(&stage, &world, 0), 6, 64, 6), "minecraft:glass");
    assert!(stage.redo().unwrap().is_none());
    stage.undo().unwrap();
    stage.undo().unwrap();
    assert!(stage.undo().unwrap().is_none());
    // Everything undone: nothing staged, the world's own chunks show.
    assert_eq!(stage.staged_chunk(Dimension::Overworld, 0, 0).unwrap(), None);
    assert_eq!(stage.staged_chunk(Dimension::Overworld, -1, 0).unwrap(), None);
    assert!(!stage.has_changes());
}

#[test]
fn a_new_operation_drops_the_redo_branch_and_one_that_changes_nothing_does_not() {
    let (_dir, world, stage_dir) = setup("stage-branch");
    let mut stage = Stage::open(&stage_dir, &world).unwrap();
    stage.apply(&stone_box()).unwrap();
    stage.undo().unwrap();
    // Air on air changes nothing: not recorded, and the redo stays.
    let nothing =
        stage.apply(&fill("Air", [8, 70, 8], [9, 70, 9], Pattern::single(state("air")), None)).unwrap();
    assert_eq!((nothing.blocks, nothing.chunks), (0, 0));
    assert_eq!((stage.history().len(), stage.applied()), (1, 0));
    stage.apply(&fill("Glass", [6, 64, 6], [6, 64, 6], Pattern::single(state("glass")), None)).unwrap();
    assert_eq!((stage.history().len(), stage.applied()), (1, 1));
    assert_eq!(stage.history()[0].summary.name, "Glass");
    assert!(stage.redo().unwrap().is_none());
    assert!(!stage_dir.join("ops/2").exists());
}

#[test]
fn masks_choose_the_blocks_and_patterns_choose_the_same_way_every_time() {
    let (_dir, world, stage_dir) = setup("stage-mask");
    let mut stage = Stage::open(&stage_dir, &world).unwrap();
    // Only the chests become barrels.
    let replace = fill(
        "Replace chests",
        [0, 64, 0],
        [15, 64, 15],
        Pattern::single(state("barrel")),
        Some(Mask::new(vec![state("chest")])),
    );
    assert_eq!(stage.apply(&replace).unwrap().blocks, 3);
    let c = staged(&stage, &world, 0);
    assert_eq!(name_at(&c, 2, 64, 0), "minecraft:barrel");
    assert_eq!(
        c.block_entity_at([2, 64, 0]).and_then(|b| b.id().map(str::to_owned)),
        Some("minecraft:barrel".into())
    );
    assert_eq!(name_at(&c, 4, 64, 0), "minecraft:air");
    // A mask with a property matches only blocks that have it.
    let facing_east = fill(
        "East",
        [0, 64, 0],
        [15, 64, 15],
        Pattern::single(state("stone")),
        Some(Mask::new(vec![state("barrel[facing=east]")])),
    );
    assert_eq!(stage.preview(&facing_east).unwrap().blocks, 0);

    // Half stone, half glass over a 16 x 16 layer, the same on every run and in preview.
    let pattern = Pattern::weighted(vec![(state("stone"), 1), (state("glass"), 1)]).unwrap();
    let layer = fill("Mix", [0, 66, 0], [15, 66, 15], pattern, None);
    let preview = stage.preview(&layer).unwrap();
    assert_eq!(stage.apply(&layer).unwrap().blocks, preview.blocks);
    let c = staged(&stage, &world, 0);
    let stones = (0..16)
        .flat_map(|x| (0..16).map(move |z| (x, z)))
        .filter(|&(x, z)| name_at(&c, x, 66, z) == "minecraft:stone")
        .count();
    assert!((96..=160).contains(&stones), "{stones} of 256 are stone");
    let (_dir2, world2, stage_dir2) = setup("stage-mask-again");
    let mut again = Stage::open(&stage_dir2, &world2).unwrap();
    again.apply(&layer).unwrap();
    let c2 = staged(&again, &world2, 0);
    assert!((0..16).all(|x| (0..16).all(|z| name_at(&c, x, 66, z) == name_at(&c2, x, 66, z))));
    assert!(Pattern::weighted(vec![(state("stone"), 0)]).is_err());
}

/// Rewrites one field of stage.dat, as a crash at that moment would leave it.
fn set_meta(stage_dir: &Path, key: &str, tag: Tag) {
    let path = stage_dir.join("stage.dat");
    let mut doc = cubit_nbt::from_slice_prefix(&std::fs::read(&path).unwrap(), Flavor::Java).unwrap().0;
    doc.tag.as_compound_mut().unwrap().insert(key, tag);
    std::fs::write(&path, cubit_nbt::to_vec(&NamedTag::new(doc.tag), Flavor::Java).unwrap()).unwrap();
}

#[test]
fn a_crash_leaves_the_stage_as_before_or_after_each_step() {
    let (_dir, world, stage_dir) = setup("stage-crash");
    {
        let mut stage = Stage::open(&stage_dir, &world).unwrap();
        stage.apply(&stone_box()).unwrap();
    }
    let chunk_file = stage_dir.join("chunks/overworld/c.0.0.z");
    let after_op1 = std::fs::read(&chunk_file).unwrap();

    // An operation cut off midway: chunk 0, 0 half written, chunk -1, 0 new.
    let next = stage_dir.join("ops/next/before/overworld");
    std::fs::create_dir_all(&next).unwrap();
    std::fs::copy(&chunk_file, next.join("c.0.0.z")).unwrap();
    std::fs::write(&chunk_file, b"torn").unwrap();
    std::fs::write(next.join("c.5.5.disk"), b"").unwrap();
    std::fs::write(stage_dir.join("chunks/overworld/c.5.5.z"), b"torn").unwrap();
    set_meta(&stage_dir, "Pending", Tag::String("apply".into()));
    let stage = Stage::open(&stage_dir, &world).unwrap();
    assert_eq!(std::fs::read(&chunk_file).unwrap(), after_op1, "rolled back");
    assert!(!stage_dir.join("chunks/overworld/c.5.5.z").exists());
    assert!(!stage_dir.join("ops/next").exists());
    assert_eq!(stage.applied(), 1);
    drop(stage);

    // An operation complete but not yet moved into the history.
    let mut stage = Stage::open(&stage_dir, &world).unwrap();
    stage.apply(&fill("Glass", [6, 64, 6], [6, 64, 6], Pattern::single(state("glass")), None)).unwrap();
    drop(stage);
    std::fs::rename(stage_dir.join("ops/2"), stage_dir.join("ops/next")).unwrap();
    set_meta(&stage_dir, "Applied", Tag::Int(1));
    set_meta(&stage_dir, "Pending", Tag::String("apply".into()));
    let mut stage = Stage::open(&stage_dir, &world).unwrap();
    assert_eq!((stage.history().len(), stage.applied()), (2, 2), "completed");
    assert_eq!(name_at(&staged(&stage, &world, 0), 6, 64, 6), "minecraft:glass");

    // An undo cut off midway is finished.
    stage.undo().unwrap();
    stage.redo().unwrap();
    drop(stage);
    set_meta(&stage_dir, "Pending", Tag::String("undo".into()));
    let stage = Stage::open(&stage_dir, &world).unwrap();
    assert_eq!(stage.applied(), 1);
    assert_eq!(name_at(&staged(&stage, &world, 0), 6, 64, 6), "minecraft:air");
}

#[test]
fn saving_writes_the_staged_chunks_and_refuses_when_the_game_changed_the_region() {
    let (_dir, world, stage_dir) = setup("stage-save");
    let mut stage = Stage::open(&stage_dir, &world).unwrap();
    stage.apply(&stone_box()).unwrap();
    apply(&world, stage.changes().unwrap());
    let c = chunk_at(&world, 0);
    assert_eq!(name_at(&c, 4, 65, 2), "minecraft:stone");
    assert!(c.block_entity_at([1, 64, 0]).is_none());
    stage.close().unwrap();
    assert!(!stage_dir.exists());

    // Staged, then the game writes the region: saving must not overwrite that.
    let mut stage = Stage::open(&stage_dir, &world).unwrap();
    stage.apply(&fill("Glass", [6, 64, 6], [6, 64, 6], Pattern::single(state("glass")), None)).unwrap();
    let game =
        cubit_world::edit::set_block(&world, Dimension::Overworld, [9, 64, 9], &state("gold_block")).unwrap();
    apply(&world, game);
    let err = stage.changes().unwrap_err().to_string();
    assert!(err.contains("changed since its chunks were staged"), "{err}");
}

#[test]
fn a_stage_belongs_to_its_world() {
    let (_dir, world, stage_dir) = setup("stage-owner");
    Stage::open(&stage_dir, &world).unwrap();
    let (_other, other_world, _) = setup("stage-owner-other");
    assert!(Stage::open(&stage_dir, &other_world).unwrap_err().to_string().contains("belongs to"));
}

#[test]
fn reset_empties_the_stage_and_keeps_it_usable() {
    let (_dir, world, stage_dir) = setup("stage-reset");
    let mut stage = Stage::open(&stage_dir, &world).unwrap();
    stage.apply(&stone_box()).unwrap();
    stage.reset().unwrap();
    assert_eq!((stage.history().len(), stage.applied()), (0, 0));
    assert_eq!(stage.staged_chunk(Dimension::Overworld, 0, 0).unwrap(), None);
    assert!(stage.undo().unwrap().is_none());
    // It goes on working, and reopens empty.
    stage.apply(&fill("Glass", [6, 64, 6], [6, 64, 6], Pattern::single(state("glass")), None)).unwrap();
    drop(stage);
    let stage = Stage::open(&stage_dir, &world).unwrap();
    assert_eq!((stage.history().len(), stage.applied()), (1, 1));
    assert_eq!(stage.history()[0].summary.name, "Glass");
}

#[test]
fn progress_counts_the_chunks_and_a_cancel_changes_nothing() {
    use cubit_world::stage::Progress;
    let (_dir, world, stage_dir) = setup("stage-progress");
    let mut stage = Stage::open(&stage_dir, &world).unwrap();
    let across = fill("Across", [-2, 64, 0], [4, 64, 0], Pattern::single(state("glass")), None);

    let progress = Progress::new();
    let applied = stage.apply_with(&across, &progress).unwrap();
    assert_eq!((progress.done(), progress.total()), (2, 2), "both chunks of the box are counted");
    assert_eq!(applied.blocks, 7);
    let staged_before = stage.staged_chunk(Dimension::Overworld, 0, 0).unwrap();

    let cancelled = Progress::new();
    cancelled.cancel();
    let op = fill("Stone", [-2, 64, 0], [4, 65, 2], Pattern::single(state("stone")), None);
    assert!(matches!(stage.preview_with(&op, &cancelled), Err(cubit_world::Error::Cancelled)));
    assert!(matches!(stage.apply_with(&op, &cancelled), Err(cubit_world::Error::Cancelled)));
    assert_eq!((stage.history().len(), stage.applied()), (1, 1), "a cancelled operation is not recorded");
    assert_eq!(stage.staged_chunk(Dimension::Overworld, 0, 0).unwrap(), staged_before);
    assert!(!stage_dir.join("ops/next").exists());
    // The stage goes on as before.
    assert_eq!(stage.undo().unwrap().unwrap().name, "Across");
    assert_eq!(stage.staged_chunk(Dimension::Overworld, 0, 0).unwrap(), None);
}

#[test]
fn an_operation_that_fails_midway_is_rolled_back_and_the_next_one_starts_clean() {
    let (_dir, world, stage_dir) = setup("stage-fail");
    let mut stage = Stage::open(&stage_dir, &world).unwrap();
    stage.apply(&fill("Across", [-2, 64, 0], [4, 64, 0], Pattern::single(state("glass")), None)).unwrap();
    let staged_before = stage.staged_chunk(Dimension::Overworld, 0, 0).unwrap();
    assert!(staged_before.is_some());
    // Damage chunk -1, 0 as staged: an operation in chunk 0, 0 stages it,
    // then fails when it asks chunk -1, 0 to fit the neighbours at x -1.
    let damaged = stage_dir.join("chunks/overworld/c.-1.0.z");
    assert!(damaged.is_file());
    let good = std::fs::read(&damaged).unwrap();
    std::fs::write(&damaged, b"not zlib").unwrap();
    let op = stone_box();
    let err = stage.apply(&op).unwrap_err();
    assert!(!matches!(err, cubit_world::Error::Cancelled), "{err}");
    assert_eq!((stage.history().len(), stage.applied()), (1, 1));
    assert_eq!(stage.staged_chunk(Dimension::Overworld, 0, 0).unwrap(), staged_before, "rolled back");
    assert!(!stage_dir.join("ops/next").exists());

    // Repaired, the same operation applies and undoes to the state before it.
    std::fs::write(&damaged, good).unwrap();
    stage.apply(&op).unwrap();
    assert_eq!(name_at(&staged(&stage, &world, 0), 0, 65, 2), "minecraft:stone");
    stage.undo().unwrap();
    assert_eq!(stage.staged_chunk(Dimension::Overworld, 0, 0).unwrap(), staged_before);
}

#[test]
fn a_library_reads_what_is_staged_without_opening_the_stage() {
    let (dir, world, stage_dir) = setup("stage-peek");
    assert_eq!(staged_changes_in(&stage_dir, &world), None, "no stage yet");
    assert!(!stage_dir.exists(), "reading creates nothing");
    {
        let mut stage = Stage::open(&stage_dir, &world).unwrap();
        stage.apply(&stone_box()).unwrap();
        stage.apply(&fill("Glass", [6, 64, 6], [7, 64, 7], Pattern::single(state("glass")), None)).unwrap();
        stage.undo().unwrap();
    }
    let peek = staged_changes_in(&stage_dir, &world).unwrap();
    assert_eq!(peek.names, vec!["Fill stone".to_owned()], "the undone operation is not counted");
    assert!(peek.modified.is_some());
    // Another world's stage is not this one's.
    let other = world.with_file_name("Other");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::copy(world.join("level.dat"), other.join("level.dat")).unwrap();
    assert_eq!(staged_changes_in(&stage_dir, &other), None);
    // Everything undone: nothing staged.
    Stage::open(&stage_dir, &world).unwrap().undo().unwrap();
    assert_eq!(staged_changes_in(&stage_dir, &world), None);
    drop(dir);
}
