//! Expected forms are the game's own, as `tools/gate/datafix.mjs` printed
//! them from the 1.20.6 and 1.21.11 servers' upgrade of 1.19.4 data.

use super::*;

const V1_19_4: i32 = 3337;
const V1_20_6: i32 = 3839;
const V1_21_11: i32 = 4671;

fn compound(pairs: &[(&str, Tag)]) -> Compound {
    let mut c = Compound::new();
    for (k, v) in pairs {
        c.insert(*k, v.clone());
    }
    c
}

fn s(text: &str) -> Tag {
    string(text)
}

fn sword() -> Compound {
    let display =
        compound(&[("Name", s(r#"{"text":"Blade"}"#)), ("Lore", list(vec![s(r#"{"text":"Old"}"#)]))]);
    let ench = compound(&[("id", s("minecraft:sharpness")), ("lvl", Tag::Short(3))]);
    let tag = compound(&[
        ("Damage", Tag::Int(5)),
        ("display", Tag::Compound(display)),
        ("Enchantments", list(vec![Tag::Compound(ench)])),
        ("RepairCost", Tag::Int(2)),
        ("HideFlags", Tag::Int(1)),
        ("cubit_extra", Tag::Byte(1)),
    ]);
    compound(&[("id", s("minecraft:diamond_sword")), ("Count", Tag::Byte(1)), ("tag", Tag::Compound(tag))])
}

fn shulker() -> Compound {
    let apple = compound(&[("Slot", Tag::Byte(0)), ("id", s("minecraft:apple")), ("Count", Tag::Byte(5))]);
    let bet = compound(&[("Items", list(vec![Tag::Compound(apple)]))]);
    compound(&[
        ("id", s("minecraft:shulker_box")),
        ("Count", Tag::Byte(1)),
        ("tag", Tag::Compound(compound(&[("BlockEntityTag", Tag::Compound(bet))]))),
    ])
}

fn components(item: &Compound) -> &Compound {
    item.get_compound("components").expect("components")
}

#[test]
fn an_item_takes_1_20_5_components() {
    let mut item = sword();
    let mut r = Report::default();
    super::item(&mut item, V1_19_4, V1_20_6, &mut r);
    assert_eq!(item.get_i64("count"), Some(1));
    assert!(!item.contains_key("tag") && !item.contains_key("Count"));
    let c = components(&item);
    assert_eq!(c.get_i64("minecraft:damage"), Some(5));
    assert_eq!(c.get_str("minecraft:custom_name"), Some(r#"{"text":"Blade"}"#));
    assert_eq!(c.get_i64("minecraft:repair_cost"), Some(2));
    let e = c.get_compound("minecraft:enchantments").unwrap();
    assert_eq!(e.get_compound("levels").and_then(|l| l.get_i64("minecraft:sharpness")), Some(3));
    assert_eq!(e.get_i64("show_in_tooltip"), Some(0), "HideFlags 1 hides enchantments");
    assert_eq!(
        c.get_compound("minecraft:custom_data").and_then(|d| d.get_i64("cubit_extra")),
        Some(1),
        "unknown tags become custom data"
    );
    assert!(r.lost.is_empty());
}

#[test]
fn an_item_takes_1_21_5_forms() {
    let mut item = sword();
    super::item(&mut item, V1_19_4, V1_21_11, &mut Report::default());
    let c = components(&item);
    assert_eq!(c.get_str("minecraft:custom_name"), Some("Blade"), "text is NBT, a plain text a string");
    assert_eq!(
        c.get_list("minecraft:lore").and_then(|l| l.items().first()).and_then(Tag::as_str),
        Some("Old")
    );
    assert_eq!(
        c.get_compound("minecraft:enchantments").and_then(|e| e.get_i64("minecraft:sharpness")),
        Some(3),
        "no levels wrapper"
    );
    let hidden =
        c.get_compound("minecraft:tooltip_display").and_then(|t| t.get_list("hidden_components")).unwrap();
    assert_eq!(hidden.items().first().and_then(Tag::as_str), Some("minecraft:enchantments"));
}

#[test]
fn nested_items_and_renames() {
    let mut shulker = shulker();
    super::item(&mut shulker, V1_19_4, V1_20_6, &mut Report::default());
    let slot = components(&shulker)
        .get_list("minecraft:container")
        .and_then(|l| l.items().first())
        .and_then(Tag::as_compound)
        .unwrap();
    assert_eq!(slot.get_i64("slot"), Some(0));
    assert_eq!(
        slot.get_compound("item").and_then(|i| i.get_i64("count")),
        Some(5),
        "the apple is converted too"
    );
    let mut scute = compound(&[("id", s("minecraft:scute")), ("Count", Tag::Byte(2))]);
    super::item(&mut scute, V1_19_4, V1_20_6, &mut Report::default());
    assert_eq!(scute.get_str("id"), Some("minecraft:turtle_scute"));
    let mut grass = compound(&[("id", s("minecraft:grass")), ("Count", Tag::Byte(7))]);
    super::item(&mut grass, V1_19_4, V1_20_6, &mut Report::default());
    assert_eq!(grass.get_str("id"), Some("minecraft:short_grass"));
}

#[test]
fn a_sign_gets_two_sides_then_nbt_text() {
    let mut sign =
        compound(&[("id", s("minecraft:sign")), ("Text1", s(r#"{"text":"Hello"}"#)), ("Color", s("red"))]);
    block_entity(&mut sign, V1_19_4, V1_21_11, &mut Report::default());
    let front = sign.get_compound("front_text").unwrap();
    assert_eq!(front.get_str("color"), Some("red"));
    let lines: Vec<&str> = front.get_list("messages").unwrap().iter().filter_map(Tag::as_str).collect();
    assert_eq!(lines, ["Hello", "", "", ""]);
    assert_eq!(sign.get_i64("is_waxed"), Some(0));
    assert_eq!(sign.get("allow_op_features"), None, "only from 26.3 on");
    block_entity(&mut sign, V1_21_11, 5023, &mut Report::default());
    assert_eq!(sign.get_i64("allow_op_features"), Some(1), "as the 26.3 game's SignsOpFlagFix sets it");
    block_entity(&mut sign, 5023, V1_21_11, &mut Report::default());
    assert_eq!(sign.get("allow_op_features"), None);
    // And back: the four lines again, as JSON.
    block_entity(&mut sign, V1_21_11, V1_19_4, &mut Report::default());
    assert_eq!(sign.get_str("Text1"), Some(r#""Hello""#));
    assert_eq!(sign.get_str("Color"), Some("red"));
}

#[test]
fn a_furnace_takes_its_new_names() {
    let mut f = compound(&[
        ("id", s("minecraft:furnace")),
        ("BurnTime", Tag::Short(0)),
        ("CookTime", Tag::Short(5)),
        ("CookTimeTotal", Tag::Short(200)),
    ]);
    block_entity(&mut f, V1_19_4, V1_21_11, &mut Report::default());
    assert_eq!(f.get_i64("cooking_time_spent"), Some(5));
    assert_eq!(f.get_i64("cooking_total_time"), Some(200));
    assert_eq!(f.get_i64("lit_time_remaining"), Some(0));
    assert!(f.contains_key("lit_total_time") && !f.contains_key("BurnTime"));
}

#[test]
fn an_armor_stand_takes_equipment_and_attributes() {
    let helmet = compound(&[
        ("id", s("minecraft:iron_helmet")),
        ("Count", Tag::Byte(1)),
        ("tag", Tag::Compound(compound(&[("Damage", Tag::Int(3))]))),
    ]);
    let stick = compound(&[("id", s("minecraft:stick")), ("Count", Tag::Byte(1))]);
    let empty = || Tag::Compound(Compound::new());
    let attr = compound(&[("Name", s("generic.maxHealth")), ("Base", Tag::Double(15.0))]);
    let mut stand = compound(&[
        ("id", s("minecraft:armor_stand")),
        ("CustomName", s(r#"{"text":"Stand"}"#)),
        ("ArmorItems", list(vec![empty(), empty(), empty(), Tag::Compound(helmet)])),
        ("HandItems", list(vec![Tag::Compound(stick), empty()])),
        ("Attributes", list(vec![Tag::Compound(attr)])),
        ("FallDistance", Tag::Float(0.0)),
    ]);
    entity(&mut stand, 1631, V1_21_11, &mut Report::default());
    let eq = stand.get_compound("equipment").unwrap();
    assert_eq!(eq.get_compound("mainhand").and_then(|m| m.get_str("id")), Some("minecraft:stick"));
    assert_eq!(eq.get_compound("head").map(components).and_then(|c| c.get_i64("minecraft:damage")), Some(3));
    assert_eq!(eq.len(), 2, "empty slots are left out");
    let a = stand.get_list("attributes").and_then(|l| l.items().first()).and_then(Tag::as_compound).unwrap();
    assert_eq!(a.get_str("id"), Some("minecraft:max_health"));
    assert_eq!(stand.get_str("CustomName"), Some("Stand"));
    assert!(matches!(stand.get("fall_distance"), Some(Tag::Double(_))));
    // Back to 1.13.2.
    entity(&mut stand, V1_21_11, 1631, &mut Report::default());
    let a = stand.get_list("Attributes").and_then(|l| l.items().first()).and_then(Tag::as_compound).unwrap();
    assert_eq!(a.get_str("Name"), Some("generic.maxHealth"));
    assert_eq!(stand.get_list("ArmorItems").map(List::len), Some(4));
}

#[test]
fn going_down_names_what_is_lost() {
    let back = compound(&[("messages", list(vec![s("Back"), s(""), s(""), s("")])), ("color", s("black"))]);
    let front = compound(&[("messages", list(vec![s("Front"), s(""), s(""), s("")])), ("color", s("black"))]);
    let mut sign = compound(&[
        ("id", s("minecraft:sign")),
        ("front_text", Tag::Compound(front)),
        ("back_text", Tag::Compound(back)),
    ]);
    let mut r = Report::default();
    block_entity(&mut sign, V1_21_11, V1_19_4, &mut r);
    assert_eq!(r.lost.get("the back of a sign"), Some(&1));
    let mut glow = compound(&[
        ("id", s("minecraft:stick")),
        ("count", Tag::Int(1)),
        ("components", Tag::Compound(compound(&[("minecraft:glider", Tag::Compound(Compound::new()))]))),
    ]);
    let mut r = Report::default();
    super::item(&mut glow, V1_21_11, V1_19_4, &mut r);
    assert_eq!(r.lost.get("minecraft:glider on items"), Some(&1));
    assert_eq!(glow.get_i64("Count"), Some(1));
}

#[test]
fn items_round_trip_down_and_up() {
    let scute = compound(&[("id", s("minecraft:scute")), ("Count", Tag::Byte(2))]);
    for start in [sword(), shulker(), scute] {
        let mut item = start.clone();
        super::item(&mut item, V1_19_4, V1_21_11, &mut Report::default());
        let up = item.clone();
        super::item(&mut item, V1_21_11, V1_19_4, &mut Report::default());
        super::item(&mut item, V1_19_4, V1_21_11, &mut Report::default());
        assert_eq!(item, up);
    }
}

#[test]
fn text_converts_both_ways() {
    assert_eq!(text::to_nbt(&s(r#"{"text":"a"}"#)), s("a"));
    assert_eq!(text::to_nbt(&s("not json")), s("not json"));
    let rich = text::to_nbt(&s(r#"{"text":"a","bold":true,"extra":["b",{"text":"c","color":"red"}]}"#));
    let c = rich.as_compound().unwrap();
    assert_eq!(c.get_i64("bold"), Some(1));
    let extra = c.get_list("extra").unwrap();
    assert_eq!(extra.kind(), cubit_nbt::TagKind::Compound, "a mixed list wraps its plain texts");
    assert_eq!(text::to_json(&s("a")), s(r#""a""#));
    assert_eq!(text::to_nbt(&text::to_json(&rich)), rich);
}

#[test]
fn entities_go_back_past_their_new_names_and_forms() {
    const V1_15_2: i32 = 2230;
    const V1_21_4: i32 = 4189;
    let there_and_back = |mut e: Compound, from: i32, to: i32| {
        let before = e.clone();
        let mut r = Report::default();
        super::entity(&mut e, from, to, &mut r);
        let old = e.clone();
        super::entity(&mut e, to, from, &mut r);
        (old, e == before)
    };
    let value = |v: Tag| Tag::Compound(compound(&[("value", v)]));
    let memories = compound(&[
        ("minecraft:last_slept", value(Tag::Long(21))),
        ("minecraft:golem_detected_recently", value(Tag::Byte(1))),
    ]);
    let villager = compound(&[
        ("id", s("minecraft:villager")),
        ("Brain", Tag::Compound(compound(&[("memories", Tag::Compound(memories))]))),
    ]);
    let (old, _) = there_and_back(villager, V1_19_4, V1_15_2);
    let kept = old.get_compound("Brain").unwrap().get_compound("memories").unwrap();
    assert_eq!((kept.len(), kept.get("minecraft:last_slept")), (1, Some(&Tag::Long(21))));
    let pigman = compound(&[("id", s("minecraft:zombified_piglin"))]);
    let (old, same) = there_and_back(pigman, V1_19_4, V1_15_2);
    assert!(old.get_str("id") == Some("minecraft:zombie_pigman") && same);
    let gold = compound(&[("id", s("minecraft:gold_ingot")), ("Slot", Tag::Byte(0)), ("count", Tag::Int(2))]);
    let item = |id: &str| Tag::Compound(compound(&[("id", s(id)), ("count", Tag::Int(1))]));
    let gear = |slots: &[(&str, &str)]| {
        let items: Vec<(&str, Tag)> = slots.iter().map(|(slot, id)| (*slot, item(id))).collect();
        let sure: Vec<(&str, Tag)> = slots.iter().map(|(slot, _)| (*slot, Tag::Float(2.0))).collect();
        (Tag::Compound(compound(&items)), Tag::Compound(compound(&sure)))
    };
    for (id, slots, chest, kept) in [
        (
            "minecraft:horse",
            &[("saddle", "minecraft:saddle"), ("body", "minecraft:iron_horse_armor")][..],
            false,
            &["SaddleItem", "ArmorItem"][..],
        ),
        ("minecraft:pig", &[("saddle", "minecraft:saddle")], false, &["Saddle"]),
        ("minecraft:llama", &[("body", "minecraft:red_carpet")], true, &["DecorItem", "Items"]),
    ] {
        let (equipment, sure) = gear(slots);
        let mut animal = compound(&[("id", s(id)), ("equipment", equipment), ("drop_chances", sure)]);
        if chest {
            animal.insert("Items", list(vec![Tag::Compound(gold.clone())]));
        }
        let (old, _) = there_and_back(animal.clone(), V1_21_11, V1_19_4);
        assert!(kept.iter().all(|k| old.contains_key(k)), "{id}: {old:?}");
        if let Some(items) = old.get_list("Items") {
            assert_eq!(items.iter().next().and_then(|i| i.as_compound()?.get_i64("Slot")), Some(2));
        }
        let mut back = old;
        super::entity(&mut back, V1_19_4, V1_21_11, &mut Report::default());
        for key in ["equipment", "drop_chances", "Items"] {
            let parts = |c: &Compound| match c.get(key) {
                Some(Tag::Compound(c)) => {
                    let mut all: Vec<_> =
                        c.iter().map(|(k, v)| (k.to_string_lossy().into_owned(), v.clone())).collect();
                    all.sort_by(|a, b| a.0.cmp(&b.0));
                    format!("{all:?}")
                }
                other => format!("{other:?}"),
            };
            assert_eq!(parts(&back), parts(&animal), "{id} {key}");
        }
    }
    let max = compound(&[("id", s("minecraft:max_health")), ("base", Tag::Double(40.0))]);
    let wolf = compound(&[
        ("id", s("minecraft:wolf")),
        ("Health", Tag::Float(30.0)),
        ("attributes", list(vec![Tag::Compound(max)])),
    ]);
    let (old, _) = there_and_back(wolf.clone(), V1_21_11, V1_19_4);
    assert!(matches!(old.get("Health"), Some(Tag::Float(h)) if *h == 15.0), "{old:?}");
    let mut back = old;
    super::entity(&mut back, V1_19_4, V1_21_11, &mut Report::default());
    assert_eq!(
        (back.get("Health"), back.get("attributes")),
        (wolf.get("Health"), wolf.get("attributes")),
        "a tamed wolf has twice the health since 1.20.5"
    );
    let raft = compound(&[("id", s("minecraft:bamboo_chest_raft"))]);
    let (old, same) = there_and_back(raft, V1_21_4, V1_20_6);
    assert!(old.get_str("id") == Some("minecraft:chest_boat") && old.get_str("Type") == Some("bamboo"));
    assert!(same);
}

// The 1.14 steps and the maps, as the 1.14.4, 1.20.6 and 26.3 servers
// upgraded 1.13.2, 1.19.4 and 1.21.11 data in probes (148 villagers, 10
// ocelots, 40 maps) and in `tools/gate/datafix.mjs`.

const V1_13_2: i32 = 1631;
const V1_14_4: i32 = 1976;
const V26_3: i32 = 5009;

fn villager(id: &str, pairs: &[(&str, Tag)], trades: usize) -> Compound {
    let mut c = compound(pairs);
    c.insert("id", s(id));
    if trades > 0 {
        let recipes = (0..trades).map(|_| Tag::Compound(compound(&[("uses", Tag::Int(0))]))).collect();
        c.insert("Offers", Tag::Compound(compound(&[("Recipes", list(recipes))])));
    }
    c
}

fn up(mut c: Compound, from: i32, to: i32) -> Compound {
    entity(&mut c, from, to, &mut Report::default());
    c
}

#[test]
fn villagers_take_1_14_s_profession_level_and_experience() {
    let data = |c: &Compound| {
        let v = c.get_compound("VillagerData").unwrap();
        (
            v.get_str("profession").unwrap().to_owned(),
            v.get_i64("level").unwrap(),
            c.get_i64("Xp"),
            v.get_str("type").map(str::to_owned),
        )
    };
    let int = |v| Tag::Int(v);
    for (p, c, name) in [
        (0, 2, "fisherman"),
        (0, 5, "farmer"),
        (1, 2, "cartographer"),
        (1, 3, "librarian"),
        (3, 3, "toolsmith"),
        (3, 4, "armorer"),
        (4, 2, "leatherworker"),
        (5, 1, "nitwit"),
    ] {
        let v = up(
            villager(
                "minecraft:villager",
                &[("Profession", int(p)), ("Career", int(c)), ("CareerLevel", int(0))],
                0,
            ),
            V1_13_2,
            V1_14_4,
        );
        assert_eq!(data(&v).0, format!("minecraft:{name}"), "profession {p}, career {c}");
        assert!(["Profession", "Career", "CareerLevel", "Riches"].iter().all(|k| !v.contains_key(k)));
    }
    // A level given from 2 on is kept, past 5 too; at 0 or 1, half the trades
    // where that is 2 to 5, else as it was (VillagerRebuildLevelAndXpFix; a
    // 1.3 map's villagers, CareerLevel 0 and two trades, stay at 0 in 26.3).
    for (level, trades, want, xp) in [
        (0, 3, 0, 0),
        (1, 3, 1, 0),
        (1, 4, 2, 10),
        (0, 7, 3, 50),
        (1, 9, 4, 100),
        (0, 11, 5, 150),
        (0, 30, 5, 150),
        (2, 11, 2, 10),
        (6, 0, 6, 150),
    ] {
        let v = up(
            villager(
                "minecraft:villager",
                &[("Profession", int(1)), ("Career", int(1)), ("CareerLevel", int(level))],
                trades,
            ),
            V1_13_2,
            V1_14_4,
        );
        assert_eq!((data(&v).1, data(&v).2), (want, Some(xp)), "level {level}, {trades} trades");
        assert_eq!(data(&v).3.as_deref(), Some("minecraft:plains"));
    }
    // A zombie villager keeps no career: its profession's own.
    let z = up(villager("minecraft:zombie_villager", &[("Profession", int(3))], 0), V1_13_2, V1_14_4);
    assert_eq!(data(&z), ("minecraft:armorer".to_owned(), 1, Some(0), Some("minecraft:plains".to_owned())));
    // And back.
    let mut back = up(
        villager(
            "minecraft:villager",
            &[("Profession", int(1)), ("Career", int(2)), ("CareerLevel", int(3))],
            0,
        ),
        V1_13_2,
        V1_14_4,
    );
    entity(&mut back, V1_14_4, V1_13_2, &mut Report::default());
    assert_eq!(
        [back.get_i64("Profession"), back.get_i64("Career"), back.get_i64("CareerLevel")],
        [Some(1), Some(2), Some(3)]
    );
}

#[test]
fn ocelots_of_a_cat_s_colour_became_cats() {
    let ocelot = |kind: i32| {
        compound(&[
            ("id", s("minecraft:ocelot")),
            ("CatType", Tag::Int(kind)),
            ("OwnerUUID", s("00000001-0000-0002-0000-000300000004")),
            ("Sitting", Tag::Byte(0)),
        ])
    };
    let cat = up(ocelot(2), V1_13_2, V1_14_4);
    assert_eq!(
        (cat.get_str("id"), cat.get_i64("CatType"), cat.get_str("OwnerUUID").is_some()),
        (Some("minecraft:cat"), Some(2), true)
    );
    let wild = up(ocelot(0), V1_13_2, V1_14_4);
    assert_eq!(wild.get_str("id"), Some("minecraft:ocelot"));
    assert!(["CatType", "OwnerUUID", "Sitting"].iter().all(|k| !wild.contains_key(k)));
}

#[test]
fn lore_became_text_and_block_items_name_their_block_entity() {
    let display = compound(&[("Lore", list(vec![s("Old \"one\"")]))]);
    let mut sword = compound(&[
        ("id", s("minecraft:diamond_sword")),
        ("Count", Tag::Byte(1)),
        ("tag", Tag::Compound(compound(&[("display", Tag::Compound(display))]))),
    ]);
    item(&mut sword, V1_13_2, V1_14_4, &mut Report::default());
    let lore = sword
        .get_compound("tag")
        .and_then(|t| t.get_compound("display"))
        .and_then(|d| d.get_list("Lore"))
        .unwrap();
    assert_eq!(lore.items()[0], s(r#"{"text":"Old \"one\""}"#));
    let mut banner = compound(&[
        ("id", s("minecraft:white_banner")),
        ("Count", Tag::Byte(1)),
        (
            "tag",
            Tag::Compound(compound(&[(
                "BlockEntityTag",
                Tag::Compound(compound(&[("Patterns", list(vec![]))])),
            )])),
        ),
    ]);
    item(&mut banner, V1_13_2, V1_14_4, &mut Report::default());
    assert_eq!(
        banner
            .get_compound("tag")
            .and_then(|t| t.get_compound("BlockEntityTag"))
            .and_then(|b| b.get_str("id")),
        Some("minecraft:banner")
    );
    // Back: the text again.
    item(&mut sword, V1_14_4, V1_13_2, &mut Report::default());
    let lore = sword
        .get_compound("tag")
        .and_then(|t| t.get_compound("display"))
        .and_then(|d| d.get_list("Lore"))
        .unwrap();
    assert_eq!(lore.items()[0], s("Old \"one\""));
}

fn explorer_map() -> Compound {
    let deco = |id: &str, kind: i8, rot: f64| {
        Tag::Compound(compound(&[
            ("id", s(id)),
            ("type", Tag::Byte(kind)),
            ("x", Tag::Double(3.0)),
            ("z", Tag::Double(4.0)),
            ("rot", Tag::Double(rot)),
        ]))
    };
    let display =
        compound(&[("MapColor", Tag::Int(5_393_476)), ("Name", s(r#"{"translate":"filled_map.mansion"}"#))]);
    let tag = compound(&[
        ("map", Tag::Int(5)),
        ("display", Tag::Compound(display)),
        ("Decorations", list(vec![deco("o", 7, 90.0), deco("+", 8, 180.0), deco("x", 40, 0.0)])),
    ]);
    compound(&[("id", s("minecraft:filled_map")), ("Count", Tag::Byte(1)), ("tag", Tag::Compound(tag))])
}

#[test]
fn maps_keep_their_decorations_and_explorer_maps_became_their_own_items() {
    let mut map = explorer_map();
    item(&mut map, V1_19_4, V1_20_6, &mut Report::default());
    let c = components(&map);
    let decorations = c.get_compound("minecraft:map_decorations").unwrap();
    let kind = |id: &str| decorations.get_compound(id).and_then(|d| d.get_str("type")).unwrap().to_owned();
    assert_eq!(
        [kind("o"), kind("+"), kind("x")],
        ["player_off_limits", "mansion", "player"],
        "a number past the list is the player's"
    );
    assert_eq!(decorations.get_compound("+").and_then(|d| d.get("rotation")), Some(&Tag::Float(180.0)));
    assert!(
        c.contains_key("minecraft:item_name") && !c.contains_key("minecraft:custom_name"),
        "an explorer map's name is its item name"
    );
    assert_eq!(c.get_i64("minecraft:map_color"), Some(5_393_476));
    // 26.3: the mansion's own item, without its old name or a colour.
    let mut map = explorer_map();
    item(&mut map, V1_19_4, V26_3, &mut Report::default());
    assert_eq!(map.get_str("id"), Some("minecraft:woodland_mansion_map"));
    let c = components(&map);
    assert!(!c.contains_key("minecraft:item_name") && !c.contains_key("minecraft:map_color"));
    // A map of no explorer keeps its id, and loses its colour.
    let mut plain = compound(&[
        ("id", s("minecraft:filled_map")),
        ("Count", Tag::Byte(1)),
        (
            "tag",
            Tag::Compound(compound(&[("display", Tag::Compound(compound(&[("MapColor", Tag::Int(255))])))])),
        ),
    ]);
    item(&mut plain, V1_19_4, V26_3, &mut Report::default());
    assert_eq!(plain.get_str("id"), Some("minecraft:filled_map"));
    assert!(!components(&plain).contains_key("minecraft:map_color"));
    // Back to 1.19.4: a map named as the explorer map, its decorations by number; the colour is lost.
    let mut report = Report::default();
    item(&mut map, V26_3, V1_19_4, &mut report);
    assert_eq!(map.get_str("id"), Some("minecraft:filled_map"));
    let tag = map.get_compound("tag").unwrap();
    assert_eq!(
        tag.get_compound("display").and_then(|d| d.get_str("Name")),
        Some(r#"{"translate":"filled_map.mansion"}"#)
    );
    let numbers: Vec<_> = tag
        .get_list("Decorations")
        .unwrap()
        .iter()
        .filter_map(|d| d.as_compound()?.get_i64("type"))
        .collect();
    assert_eq!(numbers, [7, 8, 0]);
    assert!(report.lost.contains_key("explorer map colour"));
}

// ----- As tools/gate/upgrade.mjs measured them on the 1.18.2 to 26.3 servers.

fn parsed(text: &str) -> Compound {
    match cubit_nbt::snbt::parse(text) {
        Ok(Tag::Compound(c)) => c,
        other => panic!("{other:?}"),
    }
}

/// The data as text, the tags of each compound in order: which came first says nothing.
fn shown(c: &Compound) -> String {
    fn sorted(tag: &Tag) -> Tag {
        match tag {
            Tag::Compound(c) => {
                let mut keys: Vec<_> = c.iter().collect();
                keys.sort_by_key(|(k, _)| k.to_string());
                let mut out = Compound::new();
                for (k, v) in keys {
                    out.insert(k.clone(), sorted(v));
                }
                Tag::Compound(out)
            }
            Tag::List(l) if l.kind() == TagKind::Compound => list(l.iter().map(sorted).collect()),
            other => other.clone(),
        }
    }
    cubit_nbt::snbt::to_snbt(&sorted(&Tag::Compound(c.clone())))
}

/// `old` upgraded must be `new`, and come back as `old`, with nothing lost.
fn both_ways(change: fn(&mut Compound, i32, i32, &mut Report), old: (i32, &str), new: (i32, &str)) {
    let mut data = parsed(old.1);
    let mut r = Report::default();
    change(&mut data, old.0, new.0, &mut r);
    assert_eq!(shown(&data), shown(&parsed(new.1)), "up");
    change(&mut data, new.0, old.0, &mut r);
    assert_eq!(shown(&data), shown(&parsed(old.1)), "down");
    assert!(r.lost.is_empty(), "{:?}", r.lost);
}

#[test]
fn a_spawner_keeps_what_it_spawns() {
    both_ways(
        block_entity,
        (
            2586,
            r#"{id:"minecraft:mob_spawner",SpawnData:{id:"minecraft:zombie"},SpawnPotentials:[{Weight:2,Entity:{id:"minecraft:pig"}}]}"#,
        ),
        (
            2975,
            r#"{id:"minecraft:mob_spawner",SpawnData:{entity:{id:"minecraft:zombie"}},SpawnPotentials:[{weight:2,data:{entity:{id:"minecraft:pig"}}}]}"#,
        ),
    );
}

/// A server's protection signs of 1.4 (the game's lenient parser reads a line
/// in brackets as a list of words, its rewrite of 1.8 on): seen in 1.13.2's
/// form and copied back, each line is as it stood.
#[test]
fn a_line_in_brackets_is_a_list_and_comes_back_in_brackets() {
    for (line, json) in [
        ("[Private]", r#"["Private"]"#),
        ("[26]", r#"["26"]"#),
        ("[5.00,TRUE]", r#"["5.00","TRUE"]"#),
        ("[a,]", r#"{"text":"[a,]"}"#),
        ("[a,b]", r#"["a","b"]"#),
        ("[]", "[]"),
        ("[Buy it]", r#"{"text":"[Buy it]"}"#),
        ("lock your chest", r#"{"text":"lock your chest"}"#),
        ("[", r#"{"text":"["}"#),
        ("null", r#"{"text":""}"#),
    ] {
        assert_eq!(old::strict_text(line), json, "{line}");
        if line != "null" {
            let back = old::bracketed(json).unwrap_or_else(|| before::words(json));
            assert_eq!(back, line);
        }
    }
    // A list of formatted text gives its words.
    let formatted = r#"["",{"text":"Hello","color":"red"}]"#;
    assert_eq!(old::bracketed(formatted), None);
    assert_eq!(before::words(formatted), "Hello");
    // In 26.3's form beside plain lines, and back.
    let mixed =
        text::list_of(vec![text::to_nbt(&s(r#"["Private"]"#)), text::to_nbt(&s(r#"{"text":"Steve"}"#))]);
    let Tag::List(lines) = mixed else { panic!() };
    let json: Vec<_> = lines.iter().map(|l| text::to_json(l).as_str().unwrap().to_owned()).collect();
    assert_eq!(json, [r#"["Private"]"#, r#""Steve""#]);
}

/// As the DataFixer in the 26.3 server's jar makes it (tools/gate/text-fix.mjs):
/// a written book has a title, though it be empty, even without a tag; no
/// pages where it has none; and the text a server's filter left.
#[test]
fn a_written_book_has_the_content_the_game_gives_it() {
    let up = |tag: &str| {
        let mut c = parsed(&format!(r#"{{id:"minecraft:written_book",Count:1b{tag}}}"#));
        item(&mut c, 3700, 5023, &mut Report::default());
        cubit_nbt::snbt::to_snbt(
            c.get_compound("components").unwrap().get("minecraft:written_book_content").unwrap(),
        )
    };
    assert_eq!(up(""), r#"{title: {raw: ""}}"#);
    assert_eq!(up(r#",tag:{pages:[],title:"T"}"#), r#"{title: {raw: "T"}}"#);
    assert_eq!(
        up(r#",tag:{pages:['"a"','"b"'],filtered_pages:{"1":'"c"'},title:"T",filtered_title:"U"}"#),
        r#"{pages: [{raw: "a"}, {raw: "b", filtered: "c"}], title: {raw: "T", filtered: "U"}}"#
    );
}

/// 1.21.5 refuses a whole text over a click it does not take; the game's
/// upgrade drops such a click, and so does Cubit.
#[test]
fn a_click_the_game_no_longer_takes_is_dropped() {
    let click = |action: &str, value: &str| {
        let json = format!(r#"{{"text":"a","clickEvent":{{"action":"{action}","value":"{value}"}}}}"#);
        cubit_nbt::snbt::to_snbt(&text::to_nbt(&s(&json)))
    };
    let with = |event: &str| format!(r#"{{text: "a", click_event: {event}}}"#);
    assert_eq!(click("open_url", "https://a.b/%20"), with(r#"{action: "open_url", url: "https://a.b/%20"}"#));
    assert_eq!(click("change_page", "0"), with(r#"{action: "change_page", page: 1}"#));
    for (action, value) in
        [("open_url", "a.b"), ("open_url", "http://a b"), ("run_command", "§a"), ("change_page", "x")]
    {
        assert_eq!(click(action, value), r#""a""#, "{action} {value}");
    }
}

/// `LegacyHoverEventFix`: an item under the pointer as 1.10 wrote it (the
/// answers kept by a map's command blocks) is words since 1.21.5.
#[test]
fn an_item_hover_of_before_1_16_becomes_words() {
    let old = r#"{"text":"a","hoverEvent":{"value":{"text":"{id:1}"},"action":"show_item"}}"#;
    let Tag::Compound(new) = text::to_nbt(&s(old)) else { panic!() };
    let hover = new.get_compound("hover_event").unwrap();
    assert_eq!(hover.get_str("action"), Some("show_text"));
    assert_eq!(
        hover.get_str("value"),
        Some(r#"Legacy hoverEvent: {"action":"show_item","value":{"text":"{id:1}"}}"#)
    );
}

/// A number in a translation's `with` is shown as one, up and back down.
#[test]
fn numbers_in_text_come_back_as_numbers() {
    let json = r#"{"translate":"a","bold":true,"with":[{"text":"b"},"12"],"hoverEvent":{"action":"show_item","contents":{"id":"stone","count":5}}}"#;
    let back = text::to_json(&text::to_nbt(&s(&json.replace(r#""12""#, "12"))));
    let back = back.as_str().unwrap();
    assert!(
        back.contains(r#""bold":true"#) && back.contains(r#""count":5"#) && back.contains(r#""12""#),
        "{back}"
    );
    assert_eq!(
        text::to_json(&Tag::Compound(parsed("{translate:'a',with:[1b,12b]}"))),
        s(r#"{"translate":"a","with":[1,12]}"#)
    );
}

/// A map of 1.9.4 has spawners of a mob riding another, both armoured: the
/// rider is upgraded as the one it rides.
#[test]
fn the_rider_of_what_a_spawner_makes_is_upgraded_too() {
    let mut spawner = parsed(
        r#"{id:"minecraft:mob_spawner",SpawnData:{id:"minecraft:spider",Passengers:[{id:"minecraft:skeleton",Attributes:[{Name:"generic.maxHealth",Base:40.0d}],ArmorItems:[{},{},{},{id:"minecraft:iron_helmet",Count:1b,tag:{Damage:0}}],HandItems:[{},{}]}]}}"#,
    );
    block_entity(&mut spawner, 1631, 5023, &mut Report::default());
    let spawned = spawner.get_compound("SpawnData").unwrap().get_compound("entity").unwrap();
    let rider = spawned.get_list("Passengers").unwrap().items()[0].as_compound().unwrap();
    let helmet = rider.get_compound("equipment").unwrap().get_compound("head").unwrap();
    assert_eq!((helmet.get_str("id"), helmet.get_i64("count")), (Some("minecraft:iron_helmet"), Some(1)));
    let health = rider.get_list("attributes").unwrap().items()[0].as_compound().unwrap();
    assert_eq!(health.get_str("id"), Some("minecraft:max_health"));
    assert!(!rider.contains_key("ArmorItems") && !rider.contains_key("Attributes"));
}

/// `AbstractArrowPickupFix`, as 26.3 upgraded a real world of 1.2.5: an arrow
/// a skeleton shot (`player` 0) is none to pick up.
#[test]
fn a_skeleton_s_arrow_of_before_1_9_stays_one_nobody_takes() {
    for (player, pickup) in [("player:0b", 0), ("player:1b", 1), ("shake:0b", 1), ("pickup:2b", 2)] {
        let mut arrow = parsed(&format!(r#"{{id:"minecraft:arrow",{player}}}"#));
        entity(&mut arrow, 1631, 5023, &mut Report::default());
        assert_eq!(arrow.get_i64("pickup"), Some(pickup), "{player}");
        assert!(!arrow.contains_key("player"), "{player}");
    }
}

#[test]
fn a_head_keeps_its_face() {
    both_ways(
        block_entity,
        (
            2230,
            r#"{id:"minecraft:skull",Owner:{Name:"Steve",Id:"00000000-0000-0001-0000-0000000000ff",Properties:{textures:[{Value:"eA=="}]}}}"#,
        ),
        (
            5023,
            r#"{id:"minecraft:skull",profile:{name:"Steve",id:[I;0,1,0,255],properties:[{name:"textures",value:"eA=="}]}}"#,
        ),
    );
}

/// As the game's fixes: 1.16 renames its own twelve names (and their old
/// display names), 1.21.2 drops the group of valid identifiers; a mod's
/// `forge.swimSpeed` (Amulet's Forge 1.12.2 test world) stays as it is.
#[test]
fn attribute_names_change_only_as_the_game_s_fixes_change_them() {
    let ids = |names: &[&str], to: i32| {
        let list = names.iter().map(|n| format!(r#"{{Name:"{n}",Base:1.0d}}"#)).collect::<Vec<_>>().join(",");
        let mut c = parsed(&format!(r#"{{id:"minecraft:zombie",Attributes:[{list}]}}"#));
        entity(&mut c, 1343, to, &mut Report::default());
        let (key, name) = if to >= 3839 { ("attributes", "id") } else { ("Attributes", "Name") };
        c.get_list(key)
            .unwrap()
            .iter()
            .filter_map(|a| a.as_compound()?.get_str(name).map(str::to_owned))
            .collect::<Vec<_>>()
    };
    let names = ["forge.swimSpeed", "generic.armor", "Max Health", "generic.attackDamage"];
    assert_eq!(
        ids(&names, 2586),
        [
            "forge.swimSpeed",
            "generic.armor",
            "minecraft:generic.max_health",
            "minecraft:generic.attack_damage"
        ]
    );
    assert_eq!(
        ids(&names, 5023),
        ["forge.swimSpeed", "minecraft:armor", "minecraft:max_health", "minecraft:attack_damage"]
    );
}

/// The game's 1.20.5 fix reads a missing name as "", a valid player name,
/// and drops one that is not (more than 16 letters, or a space).
#[test]
fn a_head_s_profile_names_as_the_game_s_fix_does() {
    let profile = |owner: &str| {
        let mut data = parsed(&format!(r#"{{id:"minecraft:skull",Owner:{owner}}}"#));
        block_entity(&mut data, 2230, 5023, &mut Report::default());
        shown(data.get_compound("profile").unwrap())
    };
    let named = |name: &str| shown(&parsed(&format!(r#"{{name:"{name}",id:[I;0,1,0,255]}}"#)));
    let id = r#"Id:"00000000-0000-0001-0000-0000000000ff""#;
    assert_eq!(profile(&format!("{{{id}}}")), named(""));
    assert_eq!(profile(&format!(r#"{{Name:"Notch",{id}}}"#)), named("Notch"));
    assert_eq!(profile(&format!(r#"{{Name:"two words",{id}}}"#)), shown(&parsed("{id:[I;0,1,0,255]}")));
    assert_eq!(
        profile(&format!(r#"{{Name:"seventeen_letters",{id}}}"#)),
        shown(&parsed("{id:[I;0,1,0,255]}"))
    );
}

#[test]
fn beacons_locks_hives_and_gateways_take_their_names() {
    both_ways(
        block_entity,
        (2586, r#"{id:"minecraft:beacon",Primary:1,Secondary:10}"#),
        (
            3839,
            r#"{id:"minecraft:beacon",primary_effect:"minecraft:speed",secondary_effect:"minecraft:regeneration"}"#,
        ),
    );
    both_ways(
        block_entity,
        (2586, r#"{id:"minecraft:chest",Lock:"key"}"#),
        (5023, r#"{id:"minecraft:chest",lock:{components:{"minecraft:custom_name":"key"}}}"#),
    );
    both_ways(
        block_entity,
        (
            2586,
            r#"{id:"minecraft:beehive",FlowerPos:{X:1,Y:2,Z:3},Bees:[{EntityData:{id:"minecraft:bee"},TicksInHive:10,MinOccupationTicks:600}]}"#,
        ),
        (
            3839,
            r#"{id:"minecraft:beehive",flower_pos:[I;1,2,3],bees:[{entity_data:{id:"minecraft:bee"},ticks_in_hive:10,min_ticks_in_hive:600}]}"#,
        ),
    );
    both_ways(
        block_entity,
        (2586, r#"{id:"minecraft:end_gateway",ExitPortal:{X:5,Y:70,Z:5}}"#),
        (3839, r#"{id:"minecraft:end_gateway",exit_portal:[I;5,70,5]}"#),
    );
}

#[test]
fn an_item_keeps_its_modifiers_rules_effects_and_contents() {
    both_ways(
        item,
        (
            2586,
            r#"{id:"minecraft:iron_sword",Count:1b,tag:{AttributeModifiers:[{AttributeName:"minecraft:generic.max_health",UUID:[I;1,2,3,4],Name:"minecraft:00000001-0000-0002-0000-000300000004",Amount:2.5d,Operation:1,Slot:"mainhand"}],HideFlags:2}}"#,
        ),
        (
            5023,
            r#"{id:"minecraft:iron_sword",count:1,components:{"minecraft:attribute_modifiers":[{type:"minecraft:max_health",amount:2.5d,operation:"add_multiplied_base",slot:"mainhand",id:"minecraft:00000001-0000-0002-0000-000300000004"}],"minecraft:tooltip_display":{hidden_components:["minecraft:attribute_modifiers"]}}}"#,
        ),
    );
    both_ways(
        item,
        (
            2586,
            r#"{id:"minecraft:iron_pickaxe",Count:1b,tag:{CanDestroy:["minecraft:stone","minecraft:oak_log[axis=x]"]}}"#,
        ),
        (
            5023,
            r#"{id:"minecraft:iron_pickaxe",count:1,components:{"minecraft:can_break":[{blocks:"minecraft:stone"},{blocks:"minecraft:oak_log",state:{axis:"x"}}]}}"#,
        ),
    );
    both_ways(
        item,
        (
            2586,
            r#"{id:"minecraft:suspicious_stew",Count:1b,tag:{Effects:[{EffectId:1,EffectDuration:100}]}}"#,
        ),
        (
            5023,
            r#"{id:"minecraft:suspicious_stew",count:1,components:{"minecraft:suspicious_stew_effects":[{id:"minecraft:speed",duration:100}]}}"#,
        ),
    );
    both_ways(
        item,
        (3463, r#"{id:"minecraft:tropical_fish_bucket",Count:1b,tag:{BucketVariantTag:65536}}"#),
        (
            5023,
            r#"{id:"minecraft:tropical_fish_bucket",count:1,components:{"minecraft:bucket_entity_data":{},"minecraft:tropical_fish/pattern":"kob","minecraft:tropical_fish/base_color":"orange","minecraft:tropical_fish/pattern_color":"white"}}"#,
        ),
    );
    both_ways(
        item,
        (
            2586,
            r#"{id:"minecraft:chest",Count:1b,tag:{BlockEntityTag:{LootTable:"minecraft:chests/simple_dungeon",LootTableSeed:5L}}}"#,
        ),
        (
            3839,
            r#"{id:"minecraft:chest",count:1,components:{"minecraft:container_loot":{loot_table:"minecraft:chests/simple_dungeon",seed:5L}}}"#,
        ),
    );
}

#[test]
fn entities_keep_modifiers_places_and_owners() {
    // Two of the bonuses the game rolls for itself are one since 1.21.
    let mut cow = parsed(
        r#"{id:"minecraft:cow",Attributes:[{Name:"generic.followRange",Base:16.0d,Modifiers:[{Name:"Random spawn bonus",Amount:0.25d,Operation:1,UUIDMost:1L,UUIDLeast:2L},{Name:"Random spawn bonus",Amount:0.5d,Operation:1,UUIDMost:3L,UUIDLeast:4L}]}]}"#,
    );
    entity(&mut cow, 1631, 5023, &mut Report::default());
    assert_eq!(
        cow,
        parsed(
            r#"{id:"minecraft:cow",attributes:[{id:"minecraft:follow_range",base:16.0d,modifiers:[{id:"minecraft:random_spawn_bonus",amount:0.75d,operation:"add_multiplied_base"}]}]}"#
        )
    );
    both_ways(
        entity,
        (2230, r#"{id:"minecraft:item",Thrower:{M:4294967298L,L:12884901892L}}"#),
        (5023, r#"{id:"minecraft:item",Thrower:[I;1,2,3,4]}"#),
    );
    both_ways(
        entity,
        (2586, r#"{id:"minecraft:bee",HivePos:{X:1,Y:2,Z:3}}"#),
        (3839, r#"{id:"minecraft:bee",hive_pos:[I;1,2,3]}"#),
    );
    both_ways(
        entity,
        (2586, r#"{id:"minecraft:cat",CatType:7}"#),
        (3839, r#"{id:"minecraft:cat",variant:"minecraft:ragdoll"}"#),
    );
    both_ways(
        entity,
        (
            3839,
            r#"{id:"minecraft:turtle",HomePosX:1,HomePosY:64,HomePosZ:2,TravelPosX:0,TravelPosY:0,TravelPosZ:0,HasEgg:0b}"#,
        ),
        (5023, r#"{id:"minecraft:turtle",home_pos:[I;1,64,2],has_egg:0b}"#),
    );
}

#[test]
fn a_click_on_text_goes_by_its_new_names() {
    both_ways(
        entity,
        (
            4189,
            r#"{id:"minecraft:pig",CustomName:'{"text":"a","clickEvent":{"action":"run_command","value":"/say x"}}'}"#,
        ),
        (
            4671,
            r#"{id:"minecraft:pig",CustomName:{text:"a",click_event:{action:"run_command",command:"/say x"}}}"#,
        ),
    );
}

// ----- From before 1.12 (tools/gate/old-chunks.mjs, the 1.13.2 and 26.3 servers).

#[test]
fn data_of_1_8_reads_as_1_13_2() {
    let entity = |text: &str, version: i32| {
        let mut e = parsed(text);
        old::entity(&mut e, version);
        legacy::entity(&mut e, &mut Report::default());
        e
    };
    let bow = entity(
        r#"{id:"Skeleton",SkeletonType:1b,HealF:7.0f,Health:7s,Equipment:[{id:261s,Damage:0s,Count:1b},{},{},{},{}],DropChances:[0.5f,0.0f,0.0f,0.0f,0.0f]}"#,
        0,
    );
    assert_eq!(bow.get_str("id"), Some("minecraft:wither_skeleton"));
    assert_eq!(bow.get("Health"), Some(&Tag::Float(7.0)));
    assert_eq!(
        bow.get("HandItems"),
        parsed(r#"{i:[{id:"minecraft:bow",Count:1b,tag:{Damage:0}},{}]}"#).get("i")
    );
    assert!(!bow.contains_key("ArmorDropChances") && bow.contains_key("HandDropChances"));
    // Who rode is carried by what was ridden.
    let spider = entity(r#"{id:"Skeleton",Riding:{id:"Spider"}}"#, 0);
    assert_eq!(spider.get_str("id"), Some("minecraft:spider"));
    let rider =
        spider.get_list("Passengers").and_then(|l| l.items().first()).and_then(Tag::as_compound).unwrap();
    assert_eq!(rider.get_str("id"), Some("minecraft:skeleton"));
    // 1.10 knew its horses by number; a horse of 1.12 is one already.
    assert_eq!(entity(r#"{id:"EntityHorse",Type:3}"#, 512).get_str("id"), Some("minecraft:zombie_horse"));
    assert_eq!(entity(r#"{id:"minecraft:horse",Variant:3}"#, 1343).get_str("id"), Some("minecraft:horse"));

    let item = |text: &str, version: i32| {
        let mut i = parsed(text);
        old::item(&mut i, version);
        legacy::item(&mut i, &mut Report::default());
        i
    };
    // A thrown potion of healing, with and without a tag: the 1.13.2 server makes water of the second.
    for tag in ["", ",tag:{k:1b}"] {
        let potion = item(&format!("{{id:373s,Damage:16389s,Count:1b{tag}}}"), 0);
        assert_eq!(potion.get_str("id"), Some("minecraft:splash_potion"));
        assert_eq!(potion.get_compound("tag").and_then(|t| t.get_str("Potion")), Some("minecraft:healing"));
    }
    assert_eq!(
        item(r#"{id:"minecraft:spawn_egg",Damage:50s,Count:1b}"#, 0).get_str("id"),
        Some("minecraft:creeper_spawn_egg")
    );
    assert_eq!(
        item(r#"{id:355s,Damage:0s,Count:1b}"#, 0).get_str("id"),
        Some("minecraft:red_bed"),
        "red was the only bed"
    );
    assert_eq!(
        item(r#"{id:"minecraft:bed",Damage:0s,Count:1b}"#, 1343).get_str("id"),
        Some("minecraft:white_bed")
    );

    let mut sign = parsed(
        r#"{id:"Sign",Text1:"Hello",Text2:"",Text3:"{text:\"lenient\"}",Text4:"{\"text\":\"json\"}"}"#,
    );
    old::block_entity(&mut sign, 0);
    let lines = ["Text1", "Text2", "Text3", "Text4"].map(|k| sign.get_str(k).unwrap_or_default().to_owned());
    assert_eq!(
        lines,
        [r#"{"text":"Hello"}"#, r#"{"text":""}"#, r#"{"text":"lenient"}"#, r#"{"text":"json"}"#]
    );
}

/// What worlds people played in have, and worlds made for tests had not.
#[test]
fn leftovers_of_real_worlds() {
    // Plugins write an attribute without minecraft:.
    let mut spider = parsed(r#"{id:"minecraft:spider",Attributes:[{Name:"generic.max_health",Base:20.0d}]}"#);
    entity(&mut spider, 3700, 5023, &mut Report::default());
    assert_eq!(
        spider,
        parsed(r#"{id:"minecraft:spider",attributes:[{id:"minecraft:max_health",base:20.0d}]}"#)
    );
    // An allay looks as far as others since 1.21.2.
    let mut allay =
        parsed(r#"{id:"minecraft:allay",Attributes:[{Name:"minecraft:generic.follow_range",Base:48.0d}]}"#);
    entity(&mut allay, 3120, 5023, &mut Report::default());
    assert_eq!(
        allay,
        parsed(r#"{id:"minecraft:allay",attributes:[{id:"minecraft:follow_range",base:16.0d}]}"#)
    );
    // A record that stopped keeps how far it got.
    let mut jukebox = parsed(r#"{id:"minecraft:jukebox",IsPlaying:0b,RecordStartTick:0L,TickCount:63L}"#);
    block_entity(&mut jukebox, 3120, 5023, &mut Report::default());
    assert_eq!(jukebox, parsed(r#"{id:"minecraft:jukebox",ticks_since_song_started:63L}"#));
}

#[test]
fn every_renamed_block_is_renamed_as_an_item() {
    for (old, new, before, after) in [
        ("minecraft:sign", "minecraft:oak_sign", 1631, 1976),
        ("minecraft:grass_path", "minecraft:dirt_path", 2586, 2730),
        ("minecraft:grass", "minecraft:short_grass", 3465, 3700),
        ("minecraft:chain", "minecraft:iron_chain", 2586, 5141),
        ("minecraft:chain", "minecraft:iron_chain", 4440, 4556),
    ] {
        for (id, from, to, want) in [(old, before, after, new), (new, after, before, old)] {
            let count = if from >= V1_20_5 { ("count", Tag::Int(3)) } else { ("Count", Tag::Byte(3)) };
            let mut stack = compound(&[("id", s(id)), count]);
            item(&mut stack, from, to, &mut Report::default());
            assert_eq!(stack.get_str("id"), Some(want), "{id} from {from} to {to}");
        }
    }
}

/// Since 1.20.5 a game does away with an item that names what it does not know.
#[test]
fn kinds_an_older_version_lacks_are_taken_out() {
    let of = |components: &str, to: i32| {
        let mut stack =
            parsed(&format!(r#"{{id:"minecraft:iron_helmet",count:1,components:{{{components}}}}}"#));
        let mut report = Report::default();
        item(&mut stack, 5141, to, &mut report);
        (stack.get_compound("components").cloned().unwrap_or_default(), report.lost.len())
    };
    let trim = |material: &str, pattern: &str| {
        format!(r#""minecraft:trim":{{material:"minecraft:{material}",pattern:"minecraft:{pattern}"}}"#)
    };
    for (material, pattern, to, kept) in [
        ("gold", "coast", 3839, true),
        ("gold", "bolt", 3839, false),
        ("gold", "bolt", 3955, true),
        ("resin", "coast", 4082, false),
        ("resin", "coast", 4189, true),
    ] {
        let (c, lost) = of(&trim(material, pattern), to);
        assert_eq!(
            (c.contains_key("minecraft:trim"), lost),
            (kept, usize::from(!kept)),
            "{material} {pattern} {to}"
        );
    }
    let potion = r#""minecraft:potion_contents":{potion:"minecraft:long_freezing"}"#;
    assert_eq!(of(potion, 5023), (parsed(r#"{"minecraft:potion_contents":{potion:"minecraft:water"}}"#), 1));
    assert_eq!(of(potion, 5136).1, 0);
}
