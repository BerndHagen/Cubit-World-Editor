//! A Bedrock world edited through a stage, as the app edits it, and saved
//! into its database: against a copy of the corpus's server-made Bedrock
//! world (tools/corpus; skipped where the corpus is not there).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use cubit_chunk::BlockState;
use cubit_world::Dimension;
use cubit_world::region::Region;
use cubit_world::stage::{Operation, Pattern, Progress, Selection, Stage};

fn corpus_world() -> Option<PathBuf> {
    let corpus = std::env::var_os("CUBIT_CORPUS").map(PathBuf::from).or_else(|| {
        std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Cubit").join("corpus"))
    })?;
    Some(corpus.join("bedrock").join("worlds").join("1.26.70")).filter(|w| w.is_dir())
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let target = to.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            copy_dir(&e.path(), &target);
        } else {
            std::fs::copy(e.path(), target).unwrap();
        }
    }
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("cubit-bedrock-stage-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// A chest of the world with its loot still to come (its loot table and seed, as the game keeps it until opened), and its block entity.
fn a_chest(world: &cubit_bedrock::World) -> ([i32; 3], cubit_nbt::Compound) {
    for (cx, cz) in world.chunk_positions(cubit_bedrock::Dimension::OVERWORLD) {
        let Some(b) = world.block_entities(cubit_bedrock::Dimension::OVERWORLD, cx, cz).unwrap() else {
            continue;
        };
        for (e, _) in b.entities {
            let c = e.tag.as_compound().unwrap();
            if c.get_str("id") == Some("Chest") && c.get("LootTable").is_some() {
                let p = cubit_bedrock::world::position_of(&e).unwrap().map(|v| i32::try_from(v).unwrap());
                return (p, c.clone());
            }
        }
    }
    panic!("no chest with a loot table in the corpus world");
}

#[test]
fn a_bedrock_world_is_edited_in_a_stage_and_saved_into_its_database() {
    let Some(source) = corpus_world() else {
        eprintln!("no Bedrock world in the corpus; skipped");
        return;
    };
    let world_dir = scratch("world");
    let stage_dir = scratch("stage");
    copy_dir(&source, &world_dir);
    let (chest, chest_data) = a_chest(&cubit_bedrock::World::open(&world_dir).unwrap());
    let mut stage = Stage::open(&stage_dir, &world_dir).unwrap();
    assert!(stage.is_bedrock());
    assert_eq!(stage.world_version(), cubit_bedrock::JAVA_DOCUMENT_VERSION);

    // A box of gold above the chest, then the chest and the blocks around it moved 3 blocks east.
    let [x, y, z] = chest;
    let gold = Selection::between([x - 2, y + 4, z - 2], [x + 2, y + 6, z + 2]);
    let fill = Operation::fill(
        "Fill",
        Dimension::Overworld,
        gold,
        Pattern::single(BlockState::new("minecraft:gold_block")),
        None,
    );
    let filled = stage.apply(&fill).unwrap();
    assert_eq!(filled.blocks, 75);
    let around = Region::Box(Selection::between([x - 1, y - 1, z - 1], [x + 1, y + 1, z + 1]));
    let copy = Arc::new(stage.copy_region(Dimension::Overworld, &around, &Progress::new()).unwrap());
    assert_eq!(copy.block_entity_count(), 1, "the chest's block entity rides along");
    let moving = Operation::move_region(
        "Move",
        Dimension::Overworld,
        around,
        copy,
        [3, 0, 0],
        true,
        Pattern::single(BlockState::new("minecraft:air")),
    )
    .unwrap();
    stage.apply(&moving).unwrap();
    // What Cubit cannot write yet is refused before it is done.
    let biome =
        Operation::set_biome("Biome", Dimension::Overworld, Region::Box(gold), "desert", None).unwrap();
    let refused = stage.apply(&biome).unwrap_err().to_string();
    assert!(refused.contains("biomes"), "{refused}");
    assert_eq!(stage.applied(), 2);

    // Saved: the world's database, as the editor saves it.
    let mut world = cubit_bedrock::World::open(&world_dir).unwrap();
    let changes = {
        let shared = Arc::new(cubit_bedrock::World::open(&world_dir).unwrap());
        stage.bedrock_edit(&shared, &mut |_, _| {}).unwrap()
    };
    assert!(!changes.is_empty());
    world.db.write(&changes).unwrap();
    // The writer holds the database's LOCK until it is dropped, as the editor's save does.
    drop(world);
    stage.reset().unwrap();

    let world = cubit_bedrock::World::open(&world_dir).unwrap();
    let java = |at: [i32; 3]| {
        let doc = world
            .java_chunk_document(
                cubit_bedrock::Dimension::OVERWORLD,
                at[0].div_euclid(16),
                at[2].div_euclid(16),
            )
            .unwrap()
            .unwrap();
        let chunk = cubit_chunk::Chunk::from_nbt(doc).unwrap();
        chunk.block(at[0].rem_euclid(16) as usize, at[1], at[2].rem_euclid(16) as usize).unwrap().name.clone()
    };
    assert_eq!(java([x, y + 5, z]), "minecraft:gold_block");
    assert_eq!(java([x + 3, y, z]), "minecraft:chest", "the chest moved");
    assert_eq!(java(chest), "minecraft:air", "and left air behind");
    let moved = world
        .block_entity_at(cubit_bedrock::Dimension::OVERWORLD, [x + 3, y, z])
        .unwrap()
        .expect("its block entity moved with it");
    let mut expected = chest_data.clone();
    expected.insert("x", cubit_nbt::Tag::Int(x + 3));
    assert_eq!(
        moved.tag.as_compound().unwrap(),
        &expected,
        "with its loot table and seed, only its position changed"
    );
    assert!(
        world.block_entity_at(cubit_bedrock::Dimension::OVERWORLD, chest).unwrap().is_none(),
        "none left behind"
    );
    // Every record still reads and writes back byte for byte.
    let report = cubit_bedrock::verify(&world);
    assert!(report.failures.is_empty(), "{:?}", report.failures.first());

    // The same stage, as the app keeps it open after a save: the next edit
    // starts from the world as saved, not as it was when the stage opened,
    // and saves without being taken for a change made in the game.
    let diamond = Selection::between([x - 2, y + 5, z - 2], [x + 2, y + 5, z + 2]);
    stage
        .apply(&Operation::fill(
            "Fill",
            Dimension::Overworld,
            diamond,
            Pattern::single(BlockState::new("minecraft:diamond_block")),
            Some(cubit_world::stage::Mask::new(vec![BlockState::new("minecraft:gold_block")])),
        ))
        .map(|s| assert_eq!(s.blocks, 25, "the gold saved before is there to replace"))
        .unwrap();
    drop(world);
    let changes = {
        let shared = Arc::new(cubit_bedrock::World::open(&world_dir).unwrap());
        stage.bedrock_edit(&shared, &mut |_, _| {}).expect("a second save in the same stage")
    };
    let mut world = cubit_bedrock::World::open(&world_dir).unwrap();
    world.db.write(&changes).unwrap();
    stage.reset().unwrap();
    let world = cubit_bedrock::World::open(&world_dir).unwrap();
    let block = |at: [i32; 3]| {
        let doc = world
            .java_chunk_document(
                cubit_bedrock::Dimension::OVERWORLD,
                at[0].div_euclid(16),
                at[2].div_euclid(16),
            )
            .unwrap()
            .unwrap();
        let chunk = cubit_chunk::Chunk::from_nbt(doc).unwrap();
        chunk.block(at[0].rem_euclid(16) as usize, at[1], at[2].rem_euclid(16) as usize).unwrap().name.clone()
    };
    assert_eq!(block([x, y + 5, z]), "minecraft:diamond_block");
    assert_eq!(block([x, y + 4, z]), "minecraft:gold_block", "the first save's gold below is kept");

    let _ = std::fs::remove_dir_all(&world_dir);
    let _ = std::fs::remove_dir_all(&stage_dir);
}
