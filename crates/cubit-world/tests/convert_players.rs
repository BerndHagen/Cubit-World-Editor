//! Players in a whole-world conversion, on a small world of 1.21.11's form
//! with stone from y 48 to 63. The game's own judgement is
//! `tools/gate/convert-players.mjs`.

mod common;

use std::path::{Path, PathBuf};

use common::{TempDir, compound, entity, list, text, world, write_chunk, write_entities};
use cubit_nbt::{Compound, Flavor, NamedTag, Tag, snbt};
use cubit_world::convert::{Options, Report, Target, convert_world};
use cubit_world::player_data::read_player;
use cubit_world::players::{parse_uuid, read_players};
use cubit_world::stage::Progress;
use cubit_world::world_data::Value;

const HOST: &str = "7c0b1e5a-2d3f-4a6b-8c9d-0e1f2a3b4c55";
const GUEST: &str = "0f6e1c3a-1111-4abc-8def-0123456789ab";
const V1_16_5: i32 = 2586;
const V1_20_6: i32 = 3839;
const V26_3: i32 = 5023;

fn parsed(t: &str) -> Compound {
    match snbt::parse(t).unwrap() {
        Tag::Compound(c) => c,
        _ => panic!("a compound"),
    }
}

fn read(path: &Path) -> Compound {
    let bytes = cubit_world::read_nbt_bytes(path).unwrap();
    cubit_nbt::from_slice_prefix(&bytes, Flavor::Java).unwrap().0.tag.as_compound().unwrap().clone()
}

fn write(path: &Path, c: Compound) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, cubit_nbt::to_vec(&NamedTag::new(Tag::Compound(c)), Flavor::Java).unwrap()).unwrap();
}

/// A player of 1.21.11 at a place, with diamonds and something only that version has.
fn player(uuid: &str, pos: [f64; 3], more: &str) -> Compound {
    let n = parse_uuid(uuid).unwrap();
    let ints: Vec<String> = (0..4)
        .rev()
        .map(|i| u32::try_from((n >> (i * 32)) & 0xFFFF_FFFF).unwrap().cast_signed().to_string())
        .collect();
    parsed(&format!(
        r#"{{DataVersion: 4671, UUID: [I; {}], Pos: [{:?}d, {:?}d, {:?}d], Rotation: [270.0f, 10.0f],
            Dimension: "minecraft:overworld", playerGameType: 0, Health: 7.5f, foodLevel: 11, XpLevel: 3,
            Inventory: [{{Slot: 2b, id: "minecraft:diamond", count: 4}},
                        {{Slot: 9b, id: "minecraft:diamond_spear", count: 1}}],
            equipment: {{head: {{id: "minecraft:iron_helmet", count: 1}}}},
            recipeBook: {{recipes: ["minecraft:chest"]}}, {more}}}"#,
        ints.join(", "),
        pos[0],
        pos[1],
        pos[2],
    ))
}

/// The world, with a host where `host` says so and a guest deep under the stone.
fn source(dir: &Path, host: bool) -> PathBuf {
    let world = world(dir);
    let stone = compound(vec![
        ("Y", Tag::Byte(3)),
        (
            "block_states",
            Tag::Compound(compound(vec![(
                "palette",
                list(vec![Tag::Compound(compound(vec![("Name", text("minecraft:stone"))]))]),
            )])),
        ),
    ]);
    write_chunk(&world, 0, stone, list(vec![]));
    let mut level = read(&world.join("level.dat"));
    let Some(Tag::Compound(data)) = level.get_mut("Data") else { panic!("Data") };
    let first = player(
        HOST,
        [5.5, 64.0, 6.5],
        "respawn: {pos: [I; 4, 64, 4], dimension: \"minecraft:overworld\", forced: 1b}",
    );
    if host {
        data.insert("Player", Tag::Compound(first));
    } else {
        write(&world.join(format!("playerdata/{HOST}.dat")), first);
    }
    write(&world.join("level.dat"), level);
    write(&world.join(format!("playerdata/{GUEST}.dat")), player(GUEST, [8.5, -40.0, 8.5], "Score: 0"));
    world
}

fn convert(source: &Path, out: &Path, target: Target, options: &Options<'_>) -> Report {
    convert_world(source, out, target, options, &Progress::new()).unwrap()
}

fn said(report: &Report, what: &str) -> bool {
    report.notes.iter().any(|n| n.contains(what))
}

#[test]
fn every_player_goes_to_an_older_version_and_the_host_where_it_looks_for_them() {
    let dir = TempDir::new("convert-older");
    let source = source(&dir.0, true);
    let out = dir.0.join("out");
    let report = convert(&source, &out, Target::Java(V1_16_5), &Options::default());
    assert_eq!(report.players, 2);
    let spears = report.lost.iter().find(|(what, _)| what.contains("diamond_spear")).map(|(_, n)| *n);
    assert_eq!(spears, Some(2), "{:?}", report.lost);

    let found = read_players(&out).unwrap();
    let host = found.players.iter().find(|p| p.host).unwrap();
    assert_eq!((host.file.as_str(), host.uuid), ("level.dat", parse_uuid(HOST)));
    assert_eq!(host.position, Some([5.5, 64.0, 6.5]));
    assert!(
        out.join(format!("playerdata/{HOST}.dat")).is_file(),
        "and their own file, as the game writes it"
    );
    let data = read_player(&out, "level.dat").unwrap();
    assert_eq!(data.value("health"), Some(&Value::Float(7.5)));
    let items: Vec<(&str, &str)> = data.items.iter().map(|i| (i.slot.as_str(), i.id.as_str())).collect();
    assert_eq!(items, [("2", "minecraft:diamond"), ("head", "minecraft:iron_helmet")]);
    assert_eq!(data.respawn.unwrap().pos, [4, 64, 4]);
    let level = read(&out.join("level.dat"));
    let stored = level.get_compound("Data").unwrap().get_compound("Player").unwrap();
    assert!(!stored.contains_key("equipment"));
    let learned = stored.get_compound("recipeBook").unwrap().get_list("recipes").unwrap();
    assert_eq!(learned.items(), [text("minecraft:chest")]);
    assert_eq!(stored.get_i64("DataVersion"), Some(i64::from(V1_16_5)));

    // Below y 0 there is nothing in 1.16.5: onto the stone.
    let guest = found.players.iter().find(|p| !p.host).unwrap();
    assert_eq!(guest.position, Some([8.5, 64.0, 8.5]));
    assert!(said(&report, "below what the new world holds"), "{:?}", report.notes);
}

#[test]
fn since_1_18_who_stands_deep_stays_there() {
    let dir = TempDir::new("convert-deep");
    let source = source(&dir.0, false);
    let out = dir.0.join("out");
    let report = convert(&source, &out, Target::Java(V1_20_6), &Options::default());
    let found = read_players(&out).unwrap();
    assert!(found.players.iter().all(|p| !p.host), "a server's world has no host");
    let guest = found.players.iter().find(|p| p.uuid == parse_uuid(GUEST)).unwrap();
    assert_eq!(guest.position, Some([8.5, -40.0, 8.5]));
    assert!(!said(&report, "below what"));
}

#[test]
fn one_player_goes_to_bedrock_and_back_as_the_host() {
    let dir = TempDir::new("convert-bedrock");
    let here = source(&dir.0, true);
    let out = dir.0.join("bedrock");
    let report = convert(&here, &out, Target::Bedrock, &Options::default());
    assert_eq!(report.players, 1);
    assert!(said(&report, "1 more player is not converted"), "{:?}", report.notes);
    let found = cubit_world::bedrock_data::read_players(&out).unwrap().players;
    assert_eq!((found.len(), found[0].host), (1, true));
    let data = cubit_world::bedrock_data::read_player(&out, &found[0].file).unwrap();
    for (key, want) in [("health", 7.5), ("food", 11.0), ("xp_level", 3.0), ("yaw", -90.0), ("pos_y", 64.0)] {
        assert!(
            matches!(data.value(key), Some(Value::Float(v)) if (v - want).abs() < 1e-4),
            "{key}: {:?}",
            data.value(key)
        );
    }
    assert_eq!(data.value("game_mode"), Some(&Value::Int(0)));
    assert_eq!(data.value("instabuild"), Some(&Value::Bool(false)), "the form is a creative player's");
    let items: Vec<(&str, &str, i64)> =
        data.items.iter().map(|i| (i.slot.as_str(), i.id.as_str(), i.count)).collect();
    assert!(items.contains(&("2", "minecraft:diamond", 4)), "{items:?}");
    assert!(items.contains(&("head", "minecraft:iron_helmet", 1)), "{items:?}");
    assert_eq!(data.respawn.as_ref().map(|r| r.pos), Some([4, 64, 4]));

    // Back, beside the Java world that names the account.
    let back = dir.0.join("back");
    let report = convert(&out, &back, Target::Java(V26_3), &Options::default());
    assert!(said(&report, HOST) && said(&report, "the host of the other Java worlds"), "{:?}", report.notes);
    let found = read_players(&back).unwrap().players;
    assert_eq!((found.len(), found[0].host, found[0].uuid), (1, true, parse_uuid(HOST)));
    assert_eq!(found[0].file, format!("players/data/{HOST}.dat"));
    let data = read_player(&back, &found[0].file).unwrap();
    assert_eq!(data.value("health"), Some(&Value::Float(7.5)));
    assert_eq!(data.items.iter().filter(|i| i.id == "minecraft:diamond").map(|i| i.count).sum::<i64>(), 4);

    // In a folder without Java worlds nobody's account is made up.
    let alone = dir.0.join("alone");
    std::fs::create_dir(&alone).unwrap();
    let report = convert(&out, &alone.join("world"), Target::Java(V26_3), &Options::default());
    assert!(said(&report, "no other Java world there has a host"), "{:?}", report.notes);
    let found = read_players(&alone.join("world")).unwrap().players;
    assert!(found[0].host);
    assert!(!read(&alone.join("world").join(&found[0].file)).contains_key("UUID"));
}

#[test]
fn a_server_s_player_goes_to_the_other_edition_only_when_chosen() {
    let dir = TempDir::new("convert-chosen");
    let source = source(&dir.0, false);
    let report = convert(&source, &dir.0.join("nobody"), Target::Bedrock, &Options::default());
    assert_eq!(report.players, 0);
    assert!(said(&report, "nobody was chosen"), "{:?}", report.notes);
    let guest = Options { player: Some(GUEST), ..Options::default() };
    let report = convert(&source, &dir.0.join("guest"), Target::Bedrock, &guest);
    assert_eq!(report.players, 1);
    let found = cubit_world::bedrock_data::read_players(&dir.0.join("guest")).unwrap().players;
    assert!((found[0].position.unwrap()[1] + 40.0).abs() < 1e-4, "{:?}", found[0].position);
    let nobody = Options { player: Some("somebody"), ..Options::default() };
    let wrong = convert_world(&source, &dir.0.join("wrong"), Target::Bedrock, &nobody, &Progress::new());
    assert!(wrong.unwrap_err().to_string().contains("somebody is no player"));
    assert!(!dir.0.join("wrong").exists());
}

/// A world can hold two entities of one UUID, as after a crash: a zombie and
/// its rider twice over, once with the rider's own twin beside them.
#[test]
fn entities_of_one_uuid_all_go_to_bedrock_each_with_an_id_of_its_own() {
    let dir = TempDir::new("convert-twins");
    let here = source(&dir.0, true);
    let mounted = |x: f64| {
        let mut chicken = entity("minecraft:chicken", [x, 64.0, 3.5], 0.0, 21);
        let rider = entity("minecraft:zombie", [x, 64.4, 3.5], 0.0, 22);
        chicken.insert("Passengers", list(vec![Tag::Compound(rider)]));
        chicken
    };
    write_entities(
        &here,
        0,
        vec![mounted(2.5), mounted(6.5), entity("minecraft:zombie", [9.5, 64.0, 3.5], 0.0, 22)],
    );
    let out = dir.0.join("bedrock");
    convert(&here, &out, Target::Bedrock, &Options::default());
    let actors = cubit_bedrock::World::open(&out).unwrap().actors().unwrap().actors;
    let of = |kind: &str| -> Vec<_> {
        actors
            .iter()
            .filter(|a| a.nbt.tag.as_compound().unwrap().get_str("identifier") == Some(kind))
            .collect()
    };
    assert_eq!((of("minecraft:chicken").len(), of("minecraft:zombie").len()), (2, 3));
    let mut ids: Vec<_> = actors.iter().map(|a| a.unique_id().unwrap()).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), 5);
    // Nobody rides two at once.
    let mut riders: Vec<i64> = of("minecraft:chicken")
        .iter()
        .filter_map(|a| a.nbt.tag.as_compound()?.get_list("LinksTag"))
        .flat_map(cubit_nbt::List::iter)
        .filter_map(|l| l.as_compound()?.get_i64("entityID"))
        .collect();
    let all = riders.len();
    riders.sort_unstable();
    riders.dedup();
    assert!(all >= 1 && riders.len() == all, "{riders:?}");
}
