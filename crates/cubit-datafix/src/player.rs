//! What a player's data needs besides an entity's: the armour and the off
//! hand, which the inventory held before 1.21.5; the dimension, a number
//! before 1.16; and the entities a player carries (the vehicle ridden, the
//! parrots on the shoulders, ender pearls in flight).
//!
//! The respawn point and where the files lie are `cubit-world`'s, which
//! reads and writes both in every form.

use cubit_nbt::{Compound, Tag};

use crate::steps::{V1_16, V1_21_5};
use crate::{Report, Span, convert_entity, list, steps, string, walk_compound};

/// The armour and off-hand slots by name, with their number in `Inventory` before 1.21.5.
const EQUIPMENT: [(&str, i8); 5] =
    [("feet", 100), ("legs", 101), ("chest", 102), ("head", 103), ("offhand", -106)];

/// The dimensions by name and by their number before 1.16.
const DIMENSIONS: [(&str, i32); 3] =
    [("minecraft:overworld", 0), ("minecraft:the_nether", -1), ("minecraft:the_end", 1)];

/// Keys that hold entities: none of their items may be converted with the
/// player's own, as [`convert_entity`] has done it.
const ENTITIES: [&str; 4] = ["RootVehicle", "ShoulderEntityLeft", "ShoulderEntityRight", "ender_pearls"];

/// Converts a player's data from data version `from` to `to`.
pub fn player(data: &mut Compound, from: i32, to: i32, report: &mut Report) {
    if from == to {
        return;
    }
    let before = data.clone();
    let span = Span { from, to };
    // Names of recipes; nothing in it changes form.
    let book = data.remove("recipeBook");
    let mut carried = Vec::new();
    for key in ENTITIES {
        if let Some(mut tag) = data.remove(key) {
            match &mut tag {
                Tag::Compound(c) if key == "RootVehicle" => {
                    // Which of the vehicle's riders' seats is theirs.
                    if span.up(V1_16) {
                        steps::uuid_up(c, "Attach");
                    } else if span.down(V1_16) {
                        steps::uuid_down(c, "Attach");
                    }
                    if let Some(Tag::Compound(vehicle)) = c.get_mut("Entity") {
                        convert_entity(vehicle, span, report);
                    }
                }
                Tag::Compound(c) => convert_entity(c, span, report),
                Tag::List(l) => {
                    let pearls = l.iter().filter_map(Tag::as_compound).cloned().map(|mut c| {
                        convert_entity(&mut c, span, report);
                        Tag::Compound(c)
                    });
                    tag = list(pearls.collect());
                }
                _ => {}
            }
            carried.push((key, tag));
        }
    }
    walk_compound(data, span, report);
    if span.up(V1_16) {
        dimension_up(data);
    }
    if span.down(V1_21_5) {
        inventory_down(data);
    }
    steps::entity(data, span, report);
    if span.down(V1_16) {
        dimension_down(data);
    }
    if span.up(V1_21_5) {
        inventory_up(data);
    }
    for (key, tag) in carried.into_iter().chain(book.map(|b| ("recipeBook", b))) {
        data.insert(key, tag);
    }
    if *data != before {
        report.changed += 1;
    }
}

fn dimension_up(data: &mut Compound) {
    let number = data.get("Dimension").and_then(Tag::as_i64);
    if let Some((name, _)) = DIMENSIONS.iter().find(|(_, n)| Some(i64::from(*n)) == number) {
        data.insert("Dimension", string(name));
    }
}

fn dimension_down(data: &mut Compound) {
    let Some(name) = data.get_str("Dimension") else { return };
    let number = DIMENSIONS.iter().find(|(d, _)| *d == name).map_or(0, |(_, n)| *n);
    data.insert("Dimension", Tag::Int(number));
}

/// 1.21.5 took armour and the off hand out of `Inventory` into `equipment`,
/// and named where the player entered the Nether by a list.
fn inventory_up(data: &mut Compound) {
    if let Some(Tag::List(l)) = data.get("Inventory") {
        let (mut kept, mut equipment) = (Vec::new(), Compound::new());
        for item in l.iter() {
            let slot = item.as_compound().and_then(|c| c.get_i64("Slot"));
            match EQUIPMENT.iter().find(|(_, n)| Some(i64::from(*n)) == slot) {
                Some((name, _)) => {
                    let mut c = item.as_compound().cloned().unwrap_or_default();
                    c.remove("Slot");
                    equipment.insert(*name, Tag::Compound(c));
                }
                None => kept.push(item.clone()),
            }
        }
        data.insert("Inventory", list(kept));
        if !equipment.is_empty() {
            data.insert("equipment", Tag::Compound(equipment));
        }
    }
    if let Some(Tag::Compound(c)) = data.remove("enteredNetherPosition") {
        let at = ["x", "y", "z"].iter().filter_map(|k| c.get(k).cloned()).collect::<Vec<_>>();
        if at.len() == 3 {
            data.insert("entered_nether_pos", list(at));
        }
    }
}

fn inventory_down(data: &mut Compound) {
    if let Some(Tag::Compound(equipment)) = data.remove("equipment") {
        let mut items: Vec<Tag> =
            data.get_list("Inventory").into_iter().flat_map(|l| l.iter().cloned()).collect();
        for (name, slot) in EQUIPMENT {
            if let Some(stack) = equipment.get_compound(name).filter(|c| !c.is_empty()) {
                let mut c = stack.clone();
                c.insert("Slot", Tag::Byte(slot));
                items.push(Tag::Compound(c));
            }
        }
        data.insert("Inventory", list(items));
    }
    if let Some(Tag::List(at)) = data.remove("entered_nether_pos")
        && at.len() == 3
    {
        let mut c = Compound::new();
        for (key, v) in ["x", "y", "z"].into_iter().zip(at.iter()) {
            c.insert(key, v.clone());
        }
        data.insert("enteredNetherPosition", Tag::Compound(c));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const V1_15_2: i32 = 2230;
    const V1_18_2: i32 = 2975;
    const V26_3: i32 = 5023;

    fn snbt(text: &str) -> Compound {
        match cubit_nbt::snbt::parse(text).unwrap() {
            Tag::Compound(c) => c,
            _ => panic!("a compound"),
        }
    }

    fn shown(c: &Compound) -> String {
        cubit_nbt::snbt::to_snbt(&Tag::Compound(c.clone()))
    }

    const HOST: &str = r#"{
        UUID: [I; 1, 2, 3, 4], Dimension: "minecraft:the_nether", fall_distance: 0.0d,
        Inventory: [{Slot: 3b, id: "minecraft:diamond_sword", count: 1, components: {"minecraft:damage": 5}}],
        equipment: {head: {id: "minecraft:iron_helmet", count: 1}, offhand: {id: "minecraft:shield", count: 1}},
        EnderItems: [{Slot: 4b, id: "minecraft:emerald", count: 3}],
        attributes: [{id: "minecraft:movement_speed", base: 0.1d}, {id: "minecraft:bounciness", base: 0.0d}],
        active_effects: [{id: "minecraft:speed", duration: 200, amplifier: 1b, show_icon: 1b}],
        RootVehicle: {Attach: [I; 5, 6, 7, 8], Entity: {id: "minecraft:horse", Tame: 1b, Owner: [I; 1, 2, 3, 4],
            equipment: {saddle: {id: "minecraft:saddle", count: 1}}}},
        recipeBook: {recipes: ["minecraft:chest"]}
    }"#;

    #[test]
    fn a_player_goes_back_to_the_form_of_before_1_16_and_up_again() {
        let mut p = snbt(HOST);
        let mut r = Report::default();
        player(&mut p, V26_3, V1_15_2, &mut r);
        let text = shown(&p);
        assert!(text.contains("Dimension: -1"), "{text}");
        let slots: Vec<i64> = p
            .get_list("Inventory")
            .unwrap()
            .iter()
            .filter_map(|t| t.as_compound()?.get_i64("Slot"))
            .collect();
        assert_eq!(slots, [3, 103, -106]);
        assert!(!p.contains_key("equipment") && !p.contains_key("ArmorItems"), "{text}");
        assert!(text.contains("Count: 1b") && text.contains("tag: {Damage: 5}"), "{text}");
        assert!(text.contains("ActiveEffects: [{Id: 1b"), "{text}");
        assert!(text.contains("SaddleItem: {"), "{text}");
        assert!(text.contains("generic.movementSpeed") && !text.contains("bounciness"), "{text}");
        let uuid = "00000001-0000-0002-0000-000300000004";
        assert!(text.contains(&format!("OwnerUUID: \"{uuid}\"")), "the horse keeps its owner: {text}");
        assert!(text.contains("AttachMost: ") && !text.contains("Attach: "), "{text}");
        assert!(p.contains_key("UUIDMost") && !p.contains_key("UUID"));
        assert!(r.lost.is_empty(), "{:?}", r.lost);

        player(&mut p, V1_15_2, V26_3, &mut r);
        let text = shown(&p);
        for part in [
            "Dimension: \"minecraft:the_nether\"",
            "UUID: [I; 1, 2, 3, 4]",
            "Attach: [I; 5, 6, 7, 8]",
            "Owner: [I; 1, 2, 3, 4]",
            "minecraft:speed",
        ] {
            assert!(text.contains(part), "{part} in {text}");
        }
        let equipment = p.get_compound("equipment").unwrap();
        assert_eq!(
            equipment.get_compound("head").and_then(|c| c.get_str("id")),
            Some("minecraft:iron_helmet")
        );
        assert_eq!(p.get_list("Inventory").unwrap().len(), 1);
    }

    #[test]
    fn what_an_older_version_has_not_is_named() {
        let mut p = snbt(
            r#"{active_effects: [{id: "minecraft:infested", duration: 9}, {id: "minecraft:haste", duration: -1}],
                attributes: [{id: "minecraft:scale", base: 2.0d}, {id: "minecraft:max_health", base: 40.0d}]}"#,
        );
        let mut r = Report::default();
        player(&mut p, V26_3, V1_18_2, &mut r);
        let lost: Vec<&str> = r.lost.keys().map(String::as_str).collect();
        assert_eq!(lost, ["attribute minecraft:scale", "effect minecraft:infested"]);
        let text = shown(&p);
        assert!(text.contains("minecraft:generic.max_health") && !text.contains("scale"), "{text}");
        assert!(text.contains("Duration: 2147483647"), "an endless effect runs as long as it can: {text}");
    }
}
