//! Reading and writing a world's settings and game rules in both forms:
//! everything in level.dat (here as 1.16.5 keeps it) and level.dat with the
//! files of 26.1 on in data/minecraft.

mod common;

use std::io::Write;
use std::path::Path;

use common::{TempDir, compound};
use cubit_nbt::{Compound, Flavor, NamedTag, Tag};
use cubit_session::Contents;
use cubit_world::world_data::{DataEdit, Value, read_world_data, world_data_changes};

fn gz_write(path: &Path, root: Compound) {
    let bytes = cubit_nbt::to_vec(&NamedTag::new(Tag::Compound(root)), Flavor::Java).unwrap();
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    gz.write_all(&bytes).unwrap();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, gz.finish().unwrap()).unwrap();
}

fn text(s: &str) -> Tag {
    Tag::String(s.into())
}

/// Writes what the changes say, as a commit would; paths are relative to the world here.
fn commit(world: &Path, changes: Vec<cubit_session::Change>) {
    for c in changes {
        match c.contents {
            Some(Contents::Bytes(b)) => std::fs::write(world.join(&c.path), b).unwrap(),
            other => panic!("unexpected {other:?}"),
        }
    }
}

fn old_world(dir: &Path) -> std::path::PathBuf {
    let world = dir.join("Old");
    let rules = compound(vec![("keepInventory", text("false")), ("randomTickSpeed", text("3"))]);
    let data = compound(vec![
        ("DataVersion", Tag::Int(2586)),
        ("LevelName", text("Old world")),
        ("GameType", Tag::Int(1)),
        ("Difficulty", Tag::Byte(2)),
        ("hardcore", Tag::Byte(0)),
        ("DifficultyLocked", Tag::Byte(0)),
        ("allowCommands", Tag::Byte(1)),
        ("SpawnX", Tag::Int(-96)),
        ("SpawnY", Tag::Int(42)),
        ("SpawnZ", Tag::Int(-64)),
        ("SpawnAngle", Tag::Float(0.0)),
        ("DayTime", Tag::Long(6414)),
        ("Time", Tag::Long(6414)),
        ("raining", Tag::Byte(0)),
        ("rainTime", Tag::Int(125_916)),
        ("WanderingTraderSpawnChance", Tag::Int(25)),
        ("GameRules", Tag::Compound(rules)),
        ("WorldGenSettings", Tag::Compound(compound(vec![("seed", Tag::Long(2_932_759_748_092_453_813))]))),
    ]);
    gz_write(&world.join("level.dat"), compound(vec![("Data", Tag::Compound(data))]));
    world
}

fn new_world(dir: &Path) -> std::path::PathBuf {
    let world = dir.join("New");
    let data = compound(vec![
        ("DataVersion", Tag::Int(5023)),
        ("LevelName", text("level-26.3")),
        ("GameType", Tag::Int(0)),
        ("allowCommands", Tag::Byte(0)),
        (
            "difficulty_settings",
            Tag::Compound(compound(vec![
                ("difficulty", text("easy")),
                ("hardcore", Tag::Byte(0)),
                ("locked", Tag::Byte(0)),
            ])),
        ),
        (
            "spawn",
            Tag::Compound(compound(vec![
                ("pos", Tag::IntArray(vec![0, 64, 0])),
                ("yaw", Tag::Float(0.0)),
                ("pitch", Tag::Float(0.0)),
                ("dimension", text("minecraft:overworld")),
            ])),
        ),
    ]);
    gz_write(&world.join("level.dat"), compound(vec![("Data", Tag::Compound(data))]));
    let in_data = |c: Compound| compound(vec![("data", Tag::Compound(c)), ("DataVersion", Tag::Int(5023))]);
    gz_write(
        &world.join("data/minecraft/game_rules.dat"),
        in_data(compound(vec![
            ("minecraft:keep_inventory", Tag::Byte(0)),
            ("minecraft:random_tick_speed", Tag::Int(3)),
        ])),
    );
    gz_write(
        &world.join("data/minecraft/weather.dat"),
        in_data(compound(vec![("raining", Tag::Byte(0)), ("rain_time", Tag::Int(14_992))])),
    );
    let clock = |t: i64| Tag::Compound(compound(vec![("total_ticks", Tag::Long(t))]));
    gz_write(
        &world.join("data/minecraft/world_clocks.dat"),
        in_data(compound(vec![("minecraft:overworld", clock(1199)), ("minecraft:the_end", clock(1199))])),
    );
    world
}

#[test]
fn level_dat_alone_reads_and_writes_in_its_own_form() {
    let dir = TempDir::new("data-old");
    let world = old_world(&dir.0);
    let data = read_world_data(&world).unwrap();
    let get = |d: &cubit_world::world_data::WorldData, k: &str| d.setting(k).unwrap().value.clone();
    assert_eq!(get(&data, "difficulty"), Value::Text("normal".into()));
    assert_eq!(get(&data, "spawn_x"), Value::Int(-96));
    assert_eq!(get(&data, "seed"), Value::Int(2_932_759_748_092_453_813));
    assert_eq!(data.rules_file, "level.dat");
    let keep = data.rules.iter().find(|r| r.id == "keepInventory").unwrap();
    assert_eq!(
        (keep.value.clone(), keep.stored, keep.info.unwrap().name),
        (Value::Bool(false), true, "Keep inventory after death")
    );
    let unstored = data.rules.iter().find(|r| r.id == "doDaylightCycle").unwrap();
    assert!(!unstored.stored && unstored.value == Value::Bool(true), "a rule the file lacks has its default");

    let edits = [
        DataEdit::Setting { key: "game_mode".into(), value: Value::Int(0) },
        DataEdit::Setting { key: "difficulty".into(), value: Value::Text("hard".into()) },
        DataEdit::Setting { key: "spawn_z".into(), value: Value::Int(10) },
        DataEdit::Setting { key: "day_time".into(), value: Value::Int(18000) },
        DataEdit::Rule { id: "keepInventory".into(), value: Value::Bool(true) },
        DataEdit::Rule { id: "doDaylightCycle".into(), value: Value::Bool(false) },
    ];
    let changes = world_data_changes(&world, &edits).unwrap();
    assert_eq!(
        changes.iter().map(|c| c.path.as_str()).collect::<Vec<_>>(),
        ["level.dat"],
        "one file, written once"
    );
    commit(&world, changes);
    let after = read_world_data(&world).unwrap();
    assert_eq!(get(&after, "game_mode"), Value::Int(0));
    assert_eq!(get(&after, "difficulty"), Value::Text("hard".into()));
    assert_eq!(get(&after, "spawn_z"), Value::Int(10));
    assert_eq!(get(&after, "day_time"), Value::Int(18000));
    assert_eq!(get(&after, "name"), Value::Text("Old world".into()), "what was not edited stays");
    let rule = |id: &str| after.rules.iter().find(|r| r.id == id).unwrap().clone();
    assert_eq!(rule("keepInventory").value, Value::Bool(true));
    assert!(rule("doDaylightCycle").stored, "a rule set is written");
    // Stored as the game stores them before 1.21.11: text.
    let raw = cubit_world::read_nbt_bytes(&world.join("level.dat")).unwrap();
    let doc = cubit_nbt::from_slice_prefix(&raw, Flavor::Java).unwrap().0;
    let rules =
        doc.tag.as_compound().unwrap().get_compound("Data").unwrap().get_compound("GameRules").unwrap();
    assert_eq!(rules.get_str("keepInventory"), Some("true"));
    assert_eq!(
        doc.tag.as_compound().unwrap().get_compound("Data").unwrap().get("Difficulty"),
        Some(&Tag::Byte(3))
    );

    // The seed and the time played are shown, not changed.
    assert!(
        world_data_changes(&world, &[DataEdit::Setting { key: "seed".into(), value: Value::Int(1) }])
            .is_err()
    );
}

#[test]
fn the_files_of_26_1_are_found_and_written_each_once() {
    let dir = TempDir::new("data-new");
    let world = new_world(&dir.0);
    let data = read_world_data(&world).unwrap();
    assert_eq!(data.rules_file, "data/minecraft/game_rules.dat");
    assert_eq!(data.setting("day_time").unwrap().file, "data/minecraft/world_clocks.dat");
    assert_eq!(data.setting("raining").unwrap().file, "data/minecraft/weather.dat");
    assert_eq!(data.setting("spawn_y").unwrap().value, Value::Int(64));
    assert!(data.setting("trader_chance").is_none(), "26.1 keeps no wandering trader values in these files");
    let edits = [
        DataEdit::Setting { key: "difficulty".into(), value: Value::Text("hard".into()) },
        DataEdit::Setting { key: "spawn_y".into(), value: Value::Int(70) },
        DataEdit::Setting { key: "day_time".into(), value: Value::Int(6000) },
        DataEdit::Setting { key: "raining".into(), value: Value::Bool(true) },
        DataEdit::Rule { id: "minecraft:keep_inventory".into(), value: Value::Bool(true) },
        DataEdit::Rule { id: "minecraft:random_tick_speed".into(), value: Value::Int(10) },
    ];
    let changes = world_data_changes(&world, &edits).unwrap();
    let mut paths: Vec<_> = changes.iter().map(|c| c.path.clone()).collect();
    paths.sort();
    assert_eq!(
        paths,
        [
            "data/minecraft/game_rules.dat",
            "data/minecraft/weather.dat",
            "data/minecraft/world_clocks.dat",
            "level.dat"
        ]
    );
    commit(&world, changes);
    let after = read_world_data(&world).unwrap();
    assert_eq!(after.setting("difficulty").unwrap().value, Value::Text("hard".into()));
    assert_eq!(after.setting("spawn_y").unwrap().value, Value::Int(70));
    assert_eq!(after.setting("day_time").unwrap().value, Value::Int(6000));
    assert_eq!(after.setting("raining").unwrap().value, Value::Bool(true));
    let rule = |id: &str| after.rules.iter().find(|r| r.id == id).unwrap().value.clone();
    assert_eq!(rule("minecraft:keep_inventory"), Value::Bool(true));
    assert_eq!(rule("minecraft:random_tick_speed"), Value::Int(10));
    // The End's clock is its own and stays.
    let raw = cubit_world::read_nbt_bytes(&world.join("data/minecraft/world_clocks.dat")).unwrap();
    let doc = cubit_nbt::from_slice_prefix(&raw, Flavor::Java).unwrap().0;
    let end = doc
        .tag
        .as_compound()
        .unwrap()
        .get_compound("data")
        .unwrap()
        .get_compound("minecraft:the_end")
        .unwrap();
    assert_eq!(end.get_i64("total_ticks"), Some(1199));
    assert!(
        std::fs::read(world.join("level.dat")).unwrap().starts_with(&[0x1F, 0x8B]),
        "still gzip, as the game writes it"
    );
}
