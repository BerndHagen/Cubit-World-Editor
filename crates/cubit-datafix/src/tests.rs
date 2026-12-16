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
