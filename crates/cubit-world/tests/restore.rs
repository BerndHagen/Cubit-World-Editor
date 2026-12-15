//! Restoring a region from a backup, on the fixture world: chests with
//! diamonds at x 1 to 3, y 64, z 0 in chunk 0, 0; chunk -1, 0 all air.

mod common;

use common::{TempDir, world};
use cubit_session::{BackupStore, WorldFolders};
use cubit_world::Dimension;
use cubit_world::region::Region;
use cubit_world::stage::{Mask, Operation, Pattern, Progress, Selection, Stage};

fn fill(a: [i32; 3], b: [i32; 3], block: &str) -> Operation {
    Operation::fill(
        block,
        Dimension::Overworld,
        Selection::between(a, b),
        Pattern::single(block.parse().unwrap()),
        None,
    )
}

fn found(stage: &Stage, block: &str) -> Vec<[i32; 3]> {
    let mask = Mask::new(vec![block.parse().unwrap()]);
    let mut at: Vec<[i32; 3]> = stage
        .find(Dimension::Overworld, &mask, None, [0, 0, 0], &Progress::new())
        .unwrap()
        .positions
        .into_iter()
        .map(|(p, _)| p)
        .collect();
    at.sort();
    at
}

#[test]
fn a_region_comes_back_as_the_backup_holds_it_with_its_block_entities() {
    let dir = TempDir::new("restore");
    let world = world(&dir.0);
    let backups = BackupStore::new(dir.0.join("backups"));
    let snapshot = backups.snapshot(&WorldFolders::single(&world), "Before").unwrap();
    let mut stage = Stage::open(&dir.0.join("stage"), &world).unwrap();
    stage.apply(&fill([0, 64, 0], [3, 64, 0], "minecraft:stone")).unwrap();
    assert!(found(&stage, "minecraft:chest").is_empty());

    // Two of the three chests put back; the stone around them stays.
    let region = Region::Box(Selection::between([1, 64, 0], [2, 64, 0]));
    let copy =
        stage.copy_from_backup(&backups, &snapshot, Dimension::Overworld, &region, &Progress::new()).unwrap();
    assert!(copy.absent.is_empty());
    let op = Operation::restore("Restore", Dimension::Overworld, region.clone(), &copy).unwrap();
    let summary = stage.apply(&op).unwrap();
    assert_eq!(summary.blocks, 2);
    assert_eq!(found(&stage, "minecraft:chest"), [[1, 64, 0], [2, 64, 0]]);
    assert_eq!(found(&stage, "minecraft:stone"), [[0, 64, 0], [3, 64, 0]]);
    let now = stage
        .copy(Dimension::Overworld, Selection::between([1, 64, 0], [2, 64, 0]), &Progress::new())
        .unwrap();
    let diamonds = now
        .block_entity_list()
        .iter()
        .filter(|(_, c)| c.get_list("Items").is_some_and(|l| l.len() == 1))
        .count();
    assert_eq!(diamonds, 2, "each chest with its diamond");
    assert!(!dir.0.join("stage").join("backup-copy").exists(), "the files taken out are removed");

    stage.undo().unwrap();
    assert!(found(&stage, "minecraft:chest").is_empty(), "undone, the stone is back");
}

#[test]
fn chunks_the_backup_does_not_have_stay_as_they_are() {
    let dir = TempDir::new("restore-absent");
    let world = world(&dir.0);
    let backups = BackupStore::new(dir.0.join("backups"));
    // A backup from before the game made chunk -1, 0.
    let file = world.join("region").join("r.-1.0.mca");
    let bytes = std::fs::read(&file).unwrap();
    std::fs::remove_file(&file).unwrap();
    let snapshot = backups.snapshot(&WorldFolders::single(&world), "Before").unwrap();
    std::fs::write(&file, bytes).unwrap();

    let mut stage = Stage::open(&dir.0.join("stage"), &world).unwrap();
    stage.apply(&fill([-3, 70, 1], [0, 70, 1], "minecraft:glass")).unwrap();
    let region = Region::Box(Selection::between([-3, 70, 0], [0, 70, 1]));
    let copy =
        stage.copy_from_backup(&backups, &snapshot, Dimension::Overworld, &region, &Progress::new()).unwrap();
    assert_eq!(copy.absent, [(-1, 0)]);
    stage.apply(&Operation::restore("Restore", Dimension::Overworld, region, &copy).unwrap()).unwrap();
    assert_eq!(
        found(&stage, "minecraft:glass"),
        [[-3, 70, 1], [-2, 70, 1], [-1, 70, 1]],
        "chunk 0, 0 is air again"
    );
}

#[test]
fn a_backup_of_a_newer_version_is_refused() {
    let dir = TempDir::new("restore-newer");
    let world = world(&dir.0);
    let backups = BackupStore::new(dir.0.join("backups"));
    let snapshot = backups.snapshot(&WorldFolders::single(&world), "Before").unwrap();
    // The world as an older game wrote it: data version 3953 (1.21).
    let level = common::compound(vec![(
        "Data",
        cubit_nbt::Tag::Compound(common::compound(vec![("DataVersion", cubit_nbt::Tag::Int(3953))])),
    )]);
    let bytes = cubit_nbt::to_vec(
        &cubit_nbt::NamedTag::new(cubit_nbt::Tag::Compound(level)),
        cubit_nbt::Flavor::Java,
    )
    .unwrap();
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    std::io::Write::write_all(&mut gz, &bytes).unwrap();
    std::fs::write(world.join("level.dat"), gz.finish().unwrap()).unwrap();
    let stage = Stage::open(&dir.0.join("stage"), &world).unwrap();
    let region = Region::Box(Selection::between([1, 64, 0], [2, 64, 0]));
    let e = stage
        .copy_from_backup(&backups, &snapshot, Dimension::Overworld, &region, &Progress::new())
        .unwrap_err();
    assert!(e.to_string().contains("newer game version"), "{e}");
}
