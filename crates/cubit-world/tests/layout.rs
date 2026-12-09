//! A server world of the Bukkit family before 26.1, built from the fixture
//! world the way such a server migrates one: the Nether's `DIM-1` and the
//! End's `DIM1` moved into `W_nether/` and `W_the_end/` beside it, each with
//! a copy of `level.dat`.

mod common;

use std::io::Write;
use std::path::{Path, PathBuf};

use common::{TempDir, world};
use cubit_anvil::{ChunkIndex, Region};
use cubit_chunk::{BlockState, Chunk};
use cubit_nbt::{Flavor, NamedTag, Tag};
use cubit_session::{BackupStore, Session};
use cubit_world::stage::{Operation, Pattern, Selection, Stage};
use cubit_world::{Dimension, Layout, read_summary, scan_folder};

/// The fixture world as `<dir>/W`, its region files also as the Nether of
/// `W_nether` and the End of `W_the_end`.
fn server(dir: &Path) -> PathBuf {
    let main = world(dir);
    for (member, folder) in [("W_nether", "DIM-1"), ("W_the_end", "DIM1")] {
        let region = dir.join(member).join(folder).join("region");
        std::fs::create_dir_all(&region).unwrap();
        std::fs::copy(main.join("level.dat"), dir.join(member).join("level.dat")).unwrap();
        for f in std::fs::read_dir(main.join("region")).unwrap() {
            let f = f.unwrap().path();
            std::fs::copy(&f, region.join(f.file_name().unwrap())).unwrap();
        }
    }
    main
}

fn set_data_version(world: &Path, version: i32) {
    let level = common::compound(vec![(
        "Data",
        Tag::Compound(common::compound(vec![("DataVersion", Tag::Int(version))])),
    )]);
    let bytes = cubit_nbt::to_vec(&NamedTag::new(Tag::Compound(level)), Flavor::Java).unwrap();
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    gz.write_all(&bytes).unwrap();
    std::fs::write(world.join("level.dat"), gz.finish().unwrap()).unwrap();
}

fn block_at(region_folder: &Path, [x, y, z]: [i32; 3]) -> String {
    let (cx, cz) = (x.div_euclid(16), z.div_euclid(16));
    let region =
        Region::open(&region_folder.join(format!("r.{}.{}.mca", cx.div_euclid(32), cz.div_euclid(32))))
            .unwrap();
    let index = ChunkIndex::new(
        usize::try_from(cx.rem_euclid(32)).unwrap(),
        usize::try_from(cz.rem_euclid(32)).unwrap(),
    )
    .unwrap();
    let nbt = region.chunk(index).unwrap().unwrap().decompress().unwrap();
    let chunk = Chunk::from_nbt(cubit_nbt::from_slice_prefix(&nbt, Flavor::Java).unwrap().0).unwrap();
    chunk.block(x.rem_euclid(16) as usize, y, z.rem_euclid(16) as usize).unwrap().name.clone()
}

fn canonical(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap()
}

#[test]
fn the_nether_and_end_folders_beside_a_server_world_belong_to_it() {
    let dir = TempDir::new("layout-split");
    let main = canonical(&server(&dir.0));
    let layout = Layout::of(&main).unwrap();
    assert!(layout.is_split());
    assert_eq!(layout.root(), canonical(&dir.0));
    assert_eq!(layout.folders().members(), ["W", "W_nether", "W_the_end"]);
    assert_eq!(layout.region_folder(Dimension::Overworld), "W/region");
    assert_eq!(layout.region_folder(Dimension::Nether), "W_nether/DIM-1/region");
    assert_eq!(layout.folder(Dimension::End, "entities"), "W_the_end/DIM1/entities");
    assert_eq!(layout.from_main("playerdata"), "W/playerdata");

    // Either dimension folder stands for the whole world.
    assert_eq!(Layout::of(&main.with_file_name("W_nether")).unwrap(), layout);
    assert_eq!(Layout::of(&main.with_file_name("W_the_end")).unwrap().main(), main);

    // The library lists it once, with all three dimensions and both folders.
    let found = scan_folder(&dir.0).unwrap();
    assert_eq!(found.len(), 1, "{:?}", found.iter().map(|(p, _)| p).collect::<Vec<_>>());
    let summary = read_summary(&main).unwrap();
    assert!(summary.regions.nether_chunks > 0 && summary.regions.end_chunks > 0, "{:?}", summary.regions);
    assert_eq!(summary.regions.nether_chunks, summary.regions.overworld_chunks);
    assert_eq!(summary.dimension_folders.len(), 2);
    let alone = scan_folder(&main.with_file_name("W_nether")).unwrap();
    assert_eq!(alone[0].0, main, "a dimension folder given alone stands for its world");
}

#[test]
fn a_world_with_its_own_nether_or_from_26_1_is_one_folder() {
    // The main world has Nether regions of its own: the folder beside it is left over, not used.
    let dir = TempDir::new("layout-own");
    let main = server(&dir.0);
    std::fs::create_dir_all(main.join("DIM-1/region")).unwrap();
    std::fs::copy(main.join("region/r.0.0.mca"), main.join("DIM-1/region/r.0.0.mca")).unwrap();
    let layout = Layout::of(&main).unwrap();
    assert_eq!(layout.region_folder(Dimension::Nether), "W/DIM-1/region");
    assert_eq!(layout.region_folder(Dimension::End), "W_the_end/DIM1/region", "the End is still beside it");

    // From 26.1 Paper and Spigot keep the game's layout.
    let dir = TempDir::new("layout-26");
    let main = server(&dir.0);
    set_data_version(&main, cubit_world::DIMENSIONS_FOLDER);
    let layout = Layout::of(&main).unwrap();
    assert!(!layout.is_split());
    assert_eq!(layout.region_folder(Dimension::Nether), "dimensions/minecraft/the_nether/region");
    assert_eq!(scan_folder(&dir.0).unwrap().len(), 3, "each folder is a world of its own then");
}

#[test]
fn edits_in_every_dimension_are_saved_into_their_own_folders_in_one_commit() {
    let dir = TempDir::new("layout-save");
    let main = server(&dir.0);
    let stage_dir = dir.0.join("stage");
    let mut stage = Stage::open(&stage_dir, &main).unwrap();
    let fill = |d: Dimension, block: &str| {
        let state: BlockState = block.parse().unwrap();
        Operation::fill(
            format!("Fill {block}"),
            d,
            Selection::between([5, 70, 5], [6, 70, 6]),
            Pattern::single(state),
            None,
        )
    };
    stage.apply(&fill(Dimension::Overworld, "gold_block")).unwrap();
    stage.apply(&fill(Dimension::Nether, "diamond_block")).unwrap();
    stage.apply(&fill(Dimension::End, "emerald_block")).unwrap();
    let changes = stage.changes().unwrap();
    let mut paths: Vec<_> = changes.iter().map(|c| c.path.as_str()).collect();
    paths.sort_unstable();
    assert_eq!(
        paths,
        ["W/region/r.0.0.mca", "W_nether/DIM-1/region/r.0.0.mca", "W_the_end/DIM1/region/r.0.0.mca"]
    );

    let store = BackupStore::new(dir.0.join("backups"));
    let mut session = Session::edit_folders(stage.layout().folders(), store.clone()).unwrap();
    session.commit(&changes, "Three dimensions").unwrap();
    drop(session);
    stage.close().unwrap();

    assert_eq!(block_at(&main.join("region"), [5, 70, 5]), "minecraft:gold_block");
    assert_eq!(block_at(&dir.0.join("W_nether/DIM-1/region"), [6, 70, 6]), "minecraft:diamond_block");
    assert_eq!(block_at(&dir.0.join("W_the_end/DIM1/region"), [5, 70, 6]), "minecraft:emerald_block");
    assert!(
        !main.join("DIM-1").exists() && !main.join("DIM1").exists(),
        "nothing is written into the main world's own dimension folders"
    );
    let snapshots = store.snapshots(&Layout::of(&main).unwrap().folders().clone()).unwrap();
    assert_eq!(snapshots[0].folders, ["W", "W_nether", "W_the_end"]);
}

#[test]
fn a_dimension_folder_opens_no_stage_and_older_stages_are_kept_apart() {
    let dir = TempDir::new("layout-stage");
    let main = server(&dir.0);
    let err = Stage::open(&dir.0.join("s1"), &main.with_file_name("W_nether")).unwrap_err().to_string();
    assert!(err.contains("is a dimension of the server world"), "{err}");

    // A stage with edits whose region paths were relative to the main folder, as before Cubit read the others.
    let stage_dir = dir.0.join("s2");
    let mut stage = Stage::open(&stage_dir, &main).unwrap();
    let state: BlockState = "stone".parse().unwrap();
    stage
        .apply(&Operation::fill(
            "Fill stone",
            Dimension::Overworld,
            Selection::between([5, 70, 5], [5, 70, 5]),
            Pattern::single(state),
            None,
        ))
        .unwrap();
    drop(stage);
    let meta = stage_dir.join("stage.dat");
    let mut doc = cubit_nbt::from_slice_prefix(&std::fs::read(&meta).unwrap(), Flavor::Java).unwrap().0;
    doc.tag
        .as_compound_mut()
        .unwrap()
        .insert("Root", Tag::String(canonical(&main).to_string_lossy().as_ref().into()));
    std::fs::write(&meta, cubit_nbt::to_vec(&NamedTag::new(doc.tag), Flavor::Java).unwrap()).unwrap();
    let err = Stage::open(&stage_dir, &main).unwrap_err().to_string();
    assert!(err.contains("before Cubit read this server world's Nether and End folders"), "{err}");
}
