//! A Bedrock world's entities copied, moved and cleared through a stage, as
//! the app edits them, and saved into its database: against a copy of the
//! corpus's server-made Bedrock world (tools/corpus; skipped where the
//! corpus is not there). `tools/gate/bedrock-entity-edit.mjs` has the game
//! judge the same.

mod common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use cubit_bedrock::{Actor, Dimension as BedrockDimension};
use cubit_world::Dimension;
use cubit_world::region::Region;
use cubit_world::stage::{Operation, Pattern, Progress, Selection, Stage};
use cubit_world::transform::Transform;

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
    let dir = std::env::temp_dir().join(format!("cubit-bedrock-entities-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn block_of(a: &Actor) -> [i32; 3] {
    #[allow(clippy::cast_possible_truncation)]
    a.feet().unwrap().map(|v| v.floor() as i32)
}

fn world_start_count(world: &cubit_bedrock::World) -> i64 {
    world.level.nbt.tag.as_compound().unwrap().get_i64("worldStartCount").unwrap()
}

/// Saves the stage as the editor does: level.dat first where new ids were taken, then the database.
fn save(stage: &Stage, world_dir: &Path) {
    let shared = Arc::new(cubit_bedrock::World::open(world_dir).unwrap());
    let saved = stage.bedrock_edit(&shared, &mut |_, _| {}).unwrap();
    drop(shared);
    let mut world = cubit_bedrock::World::open(world_dir).unwrap();
    if let Some(count) = saved.world_start_count {
        let level = cubit_bedrock::with_world_start_count(&world.level, count).unwrap();
        std::fs::write(world_dir.join("level.dat"), level.write().unwrap()).unwrap();
    }
    world.db.write(&saved.changes).unwrap();
}

#[test]
fn bedrock_entities_are_copied_moved_and_cleared_and_saved() {
    let Some(source) = corpus_world() else {
        eprintln!("no Bedrock world in the corpus; skipped");
        return;
    };
    let root = scratch("edit");
    let world_dir = root.join("world");
    copy_dir(&source, &world_dir);
    let world = cubit_bedrock::World::open(&world_dir).unwrap();
    let all = world.actors().unwrap().actors;
    let count_before = world_start_count(&world);
    let carts: Vec<&Actor> =
        all.iter().filter(|a| a.identifier().as_deref() == Some("minecraft:chest_minecart")).collect();
    assert!(carts.len() >= 3, "the corpus world has chest minecarts");
    let (copied, moved) = (carts[0], carts[1]);
    // Only the chosen entity in each box.
    let alone = |a: &Actor| {
        let b = block_of(a);
        !all.iter().filter(|o| o.unique_id() != a.unique_id()).any(|o| {
            let p = block_of(o);
            (0..3).all(|i| (p[i] - b[i]).abs() <= 1)
        })
    };
    let item = all
        .iter()
        .find(|a| a.identifier().as_deref() == Some("minecraft:item") && alone(a))
        .expect("an item lies alone in the corpus world");
    let lone = |a: &Actor| {
        assert!(alone(a), "{:?} has company", a.identifier());
        block_of(a)
    };
    let (c, m, i) = (lone(copied), lone(moved), lone(item));
    drop(world);

    let stage_dir = root.join("stage");
    let mut stage = Stage::open(&stage_dir, &world_dir).unwrap();
    let progress = Progress::new();
    let around = |b: [i32; 3]| {
        Region::Box(Selection::between([b[0] - 1, b[1], b[2] - 1], [b[0] + 1, b[1] + 1, b[2] + 1]))
    };
    // A copy, pasted 3 blocks up: the cart stays and its copy stands above it.
    let clip = Arc::new(stage.copy_region(Dimension::Overworld, &around(c), &progress).unwrap());
    assert_eq!(clip.entity_count(), 1);
    assert_eq!(clip.entities()[0].get_str("id"), Some(cubit_bedrock::BEDROCK_ENTITY));
    let at = [c[0] - 1, c[1] + 3, c[2] - 1];
    // A Java world takes the copy with its entity converted, not as Bedrock carries it.
    let java_root = common::TempDir::new("bedrock-entities-java");
    let java = common::world(&java_root.0);
    let mut java_stage = Stage::open(&java_root.0.join("stage"), &java).unwrap();
    let into_java =
        Operation::paste("Paste", Dimension::Overworld, [0, 64, 0], clip.clone(), Transform::IDENTITY, true);
    let refused = java_stage.apply(&into_java).unwrap_err().to_string();
    assert!(refused.contains("not converted"), "{refused}");
    assert_eq!(cubit_world::stage::bedrock_data_in(&clip).1, 1);
    let (converted, translation) = clip.for_world(java_stage.world_version(), false, None);
    assert_eq!(converted.entities()[0].get_str("id"), Some("minecraft:chest_minecart"));
    assert_eq!(translation.converted, 1);
    let into_java = Operation::paste(
        "Paste",
        Dimension::Overworld,
        [0, 64, 0],
        Arc::new(converted),
        Transform::IDENTITY,
        true,
    );
    java_stage.apply(&into_java).unwrap();
    java_stage.close().unwrap();
    stage
        .apply(&Operation::paste("Paste", Dimension::Overworld, at, clip, Transform::IDENTITY, true))
        .unwrap();
    // A move 2 blocks up.
    let clip = Arc::new(stage.copy_region(Dimension::Overworld, &around(m), &progress).unwrap());
    let moving = Operation::move_region(
        "Move",
        Dimension::Overworld,
        around(m),
        clip,
        [0, 2, 0],
        true,
        Pattern::single(cubit_chunk::BlockState::new("minecraft:air")),
    )
    .unwrap();
    stage.apply(&moving).unwrap();
    // The item cleared.
    stage.apply(&Operation::cut_region("Cut", Dimension::Overworld, around(i)).unwrap()).unwrap();
    save(&stage, &world_dir);

    let world = cubit_bedrock::World::open(&world_dir).unwrap();
    let after = world.actors().unwrap();
    assert!(after.missing.is_empty());
    let by_id: BTreeMap<i64, &Actor> = after.actors.iter().map(|a| (a.unique_id().unwrap(), a)).collect();
    assert_eq!(after.actors.len(), all.len() + 1 - 1, "a copy added, an item cleared, a cart moved");
    assert!(by_id.contains_key(&copied.unique_id().unwrap()), "the copied cart stays");
    assert!(!by_id.contains_key(&moved.unique_id().unwrap()), "the moved cart has a new id");
    assert!(!by_id.contains_key(&item.unique_id().unwrap()), "the item is gone");
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let high = i64::from(count_before as u32 as i32);
    let new: Vec<&&Actor> = by_id.iter().filter(|(id, _)| *id >> 32 == high).map(|(_, a)| a).collect();
    assert_eq!(new.len(), 2, "two new ids, taken from worldStartCount {count_before}");
    assert_eq!(world_start_count(&world), count_before - 1);
    let lifted = |a: &Actor, by: f64| {
        new.iter().any(|n| {
            let (p, q) = (a.feet().unwrap(), n.feet().unwrap());
            n.identifier() == a.identifier()
                && (p[0] - q[0]).abs() < 1e-3
                && (p[1] + by - q[1]).abs() < 1e-3
                && (p[2] - q[2]).abs() < 1e-3
        })
    };
    assert!(lifted(copied, 3.0), "the copy stands 3 above the cart");
    assert!(lifted(moved, 2.0), "the moved cart stands 2 higher");
    for n in &new {
        assert_eq!(
            n.storage_key_in_data(),
            Some(cubit_bedrock::actors::storage_key_of(n.unique_id().unwrap()))
        );
        // Its stored Pos is the game's height above its feet.
        let (feet, pos) = (n.feet().unwrap(), n.position().unwrap());
        assert!((pos[1] - feet[1] - 0.35).abs() < 1e-4, "{pos:?} {feet:?}");
    }
    let report = cubit_bedrock::verify(&world);
    assert!(report.ok(), "{:?}", report.failures);
    assert!(!report.unread.contains_key(cubit_bedrock::verify::UNLISTED_ENTITIES));
    // The list of the copy's chunk names it.
    let n = new[0];
    let list = world.actor_list(BedrockDimension::OVERWORLD, n.chunk.0, n.chunk.1).unwrap().unwrap();
    assert!(list.contains(&cubit_bedrock::actors::storage_key_of(n.unique_id().unwrap())));
    drop(world);
    stage.close().unwrap();
    std::fs::remove_dir_all(&root).unwrap();
}

/// As a world of 1.20.41 had it: a chunk's list names an entity no record
/// holds; the game drops the name as it loads the chunk.
#[test]
fn a_listed_entity_without_a_record_is_noted_and_its_chunk_edited() {
    let Some(source) = corpus_world() else {
        eprintln!("no Bedrock world in the corpus; skipped");
        return;
    };
    let root = scratch("dangling");
    let world_dir = root.join("world");
    copy_dir(&source, &world_dir);
    let mut world = cubit_bedrock::World::open(&world_dir).unwrap();
    let overworld = BedrockDimension::OVERWORLD;
    let home = world.actors().unwrap().actors.iter().find(|a| a.dimension == overworld).unwrap().chunk;
    let mut list = world.actor_list(overworld, home.0, home.1).unwrap().unwrap_or_default();
    let missing = [0x00, 0x00, 0x00, 0x68, 0x00, 0x00, 0x15, 0x09];
    list.push(missing);
    let digp = cubit_bedrock::actors::digp_key(overworld, home.0, home.1);
    world.db.write(&[cubit_leveldb::Change::Put(digp, list.concat())]).unwrap();
    let report = cubit_bedrock::verify(&world);
    assert!(report.ok(), "{:?}", report.failures);
    assert_eq!(report.unread.get(cubit_bedrock::verify::LISTED_WITHOUT_RECORD), Some(&1));
    let there = world.actors().unwrap().actors.len();
    drop(world);

    let mut stage = Stage::open(&root.join("stage"), &world_dir).unwrap();
    let source = format!("world.summon({}, 100, {}, 'armor_stand');", home.0 * 16 + 8, home.1 * 16 + 8);
    let input = cubit_world::script::ScriptInput { source: &source, settings: &[], seed: 1, name: "Stand" };
    let region = Region::Box(Selection::between([0, 100, 0], [0, 100, 0]));
    let run = stage.run_script(&input, Dimension::Overworld, &region, &Progress::new()).unwrap();
    stage.apply(&run.operation.unwrap()).unwrap();
    save(&stage, &world_dir);
    let world = cubit_bedrock::World::open(&world_dir).unwrap();
    assert_eq!(world.actors().unwrap().actors.len(), there + 1);
    assert!(cubit_bedrock::verify(&world).ok());
    drop(world);
    stage.close().unwrap();
    std::fs::remove_dir_all(&root).unwrap();
}

/// As a real world of 1.21.130 has it: the game left an arrow's key in the
/// lists of chunks it flew through.
#[test]
fn an_entity_in_two_chunks_lists_is_sound_and_saved_once() {
    let Some(source) = corpus_world() else {
        eprintln!("no Bedrock world in the corpus; skipped");
        return;
    };
    let root = scratch("twice");
    let world_dir = root.join("world");
    copy_dir(&source, &world_dir);
    let mut world = cubit_bedrock::World::open(&world_dir).unwrap();
    let all = world.actors().unwrap().actors;
    let overworld = BedrockDimension::OVERWORLD;
    let a = all.iter().find(|a| a.dimension == overworld).unwrap();
    let (id, home) = (a.unique_id().unwrap(), a.chunk);
    let key = cubit_bedrock::actors::storage_key_of(id);
    let beside = [(1, 0), (-1, 0), (0, 1), (0, -1)]
        .map(|(x, z)| (home.0 + x, home.1 + z))
        .into_iter()
        .find(|(x, z)| world.java_entity_document(overworld, *x, *z, 1).is_ok_and(|d| d.is_some()))
        .unwrap();
    let mut list = world.actor_list(overworld, beside.0, beside.1).unwrap().unwrap_or_default();
    list.push(key);
    let digp = cubit_bedrock::actors::digp_key(overworld, beside.0, beside.1);
    world.db.write(&[cubit_leveldb::Change::Put(digp, list.concat())]).unwrap();
    let report = cubit_bedrock::verify(&world);
    assert!(report.ok(), "{:?}", report.failures);
    let there = all.len();
    drop(world);

    let mut stage = Stage::open(&root.join("stage"), &world_dir).unwrap();
    let source: String = [home, beside]
        .iter()
        .map(|(x, z)| format!("world.summon({}, 100, {}, 'armor_stand');", x * 16 + 8, z * 16 + 8))
        .collect();
    let input = cubit_world::script::ScriptInput { source: &source, settings: &[], seed: 1, name: "Stands" };
    let region = Region::Box(Selection::between([0, 100, 0], [0, 100, 0]));
    let run = stage.run_script(&input, Dimension::Overworld, &region, &Progress::new()).unwrap();
    stage.apply(&run.operation.unwrap()).unwrap();
    save(&stage, &world_dir);
    let world = cubit_bedrock::World::open(&world_dir).unwrap();
    let after = world.actors().unwrap().actors;
    assert_eq!(after.iter().filter(|a| a.unique_id() == Some(id)).count(), 1, "once again");
    assert_eq!(after.len(), there + 2);
    assert!(cubit_bedrock::verify(&world).ok());
    drop(world);
    stage.close().unwrap();
    std::fs::remove_dir_all(&root).unwrap();
}
