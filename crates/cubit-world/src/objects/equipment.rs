//! What a Java living entity wears and holds, and its health, as the game
//! keeps them at the chunk's data version.
//!
//! - From 4301 (1.21.5, the game's `EquipmentFormatFix`) one `equipment`
//!   compound names each filled slot: `head`, `chest`, `legs`, `feet`,
//!   `body`, `mainhand`, `offhand`; an empty one is left out.
//! - Before, `HandItems` holds the main and off hand and `ArmorItems` the
//!   feet, legs, chest and head, an empty slot as `{}`; from 3808 (1.20.5,
//!   `HorseBodyArmorItemFix`) the body's armour is `body_armor_item`, left
//!   out when empty. Before 3808 a horse keeps its armour as `ArmorItem`,
//!   and as its chest's armour too (`ArmorItems`' third), which the game
//!   sets from it; a llama and a trader llama keep their carpet as
//!   `DecorItem`; no other kind has a body slot.
//! - Before 3808 the game takes on a horse's body only horse armour,
//!   dropping anything else as it loads the horse, so Cubit refuses
//!   anything else there. A llama's `DecorItem`, and any body from 3808 on,
//!   keeps whatever it is given (each server asked with `/data merge`,
//!   1.16.5 to 26.3), so Cubit does too.
//! - Health is `Health`, a float; the most an entity has is its max_health
//!   attribute where its record keeps one (a horse's, rolled when it was
//!   made: `Attributes` by `Name` before 1.20.5, `attributes` by `id`
//!   since), else its type's default ([`cubit_registry::entity`]). The game
//!   clamps a larger health to that most when it loads the entity, so
//!   Cubit refuses one.

use cubit_nbt::{Compound, List, Tag, TagKind};

use crate::Result;
use crate::world_data::data_error;

/// The first data version keeping one `equipment` compound.
pub const EQUIPMENT_FORM: i32 = 4301;
/// The first data version keeping a body's armour as `body_armor_item`.
pub const BODY_FORM: i32 = 3808;
/// The most health the game lets an entity have (its max_health attribute's limit).
pub const MOST_HEALTH: f32 = 1024.0;

/// A slot of what an entity wears and holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Gear {
    Head,
    Chest,
    Legs,
    Feet,
    Body,
    Mainhand,
    Offhand,
}

impl Gear {
    pub const ALL: [Gear; 7] =
        [Gear::Head, Gear::Chest, Gear::Legs, Gear::Feet, Gear::Body, Gear::Mainhand, Gear::Offhand];

    /// As the game names the slot in `equipment`: `head`, `mainhand`.
    pub fn name(self) -> &'static str {
        match self {
            Gear::Head => "head",
            Gear::Chest => "chest",
            Gear::Legs => "legs",
            Gear::Feet => "feet",
            Gear::Body => "body",
            Gear::Mainhand => "mainhand",
            Gear::Offhand => "offhand",
        }
    }

    pub fn from_name(name: &str) -> Option<Gear> {
        Gear::ALL.into_iter().find(|g| g.name() == name)
    }
}

/// Kinds that wear something on their body: a horse's armour, a llama's
/// carpet, a wolf's or a nautilus's armour, a happy ghast's harness.
const BODY_KINDS: [&str; 7] = [
    "minecraft:horse",
    "minecraft:llama",
    "minecraft:trader_llama",
    "minecraft:wolf",
    "minecraft:happy_ghast",
    "minecraft:nautilus",
    "minecraft:zombie_nautilus",
];

const HORSE: &str = "minecraft:horse";
const LLAMAS: [&str; 2] = ["minecraft:llama", "minecraft:trader_llama"];

/// Refuses on a horse's body before 3808 anything but horse armour, which
/// the game drops as it loads the horse.
fn body_check(id: &str, item: &str, dv: i32) -> Result<()> {
    if id == HORSE && dv < BODY_FORM && !item.trim_start_matches("minecraft:").ends_with("_horse_armor") {
        return Err(data_error(format!("before 1.20.5 a horse wears only horse armour, not {item}")));
    }
    Ok(())
}

/// Where a slot is kept at a data version.
enum Place {
    Equipment(&'static str),
    List(&'static str, usize, usize),
    Key(&'static str),
}

fn place(gear: Gear, dv: i32, id: &str) -> Option<Place> {
    if dv >= EQUIPMENT_FORM {
        return Some(Place::Equipment(gear.name()));
    }
    Some(match gear {
        Gear::Mainhand => Place::List("HandItems", 0, 2),
        Gear::Offhand => Place::List("HandItems", 1, 2),
        Gear::Feet => Place::List("ArmorItems", 0, 4),
        Gear::Legs => Place::List("ArmorItems", 1, 4),
        Gear::Chest => Place::List("ArmorItems", 2, 4),
        Gear::Head => Place::List("ArmorItems", 3, 4),
        Gear::Body if dv >= BODY_FORM => Place::Key("body_armor_item"),
        // The game's HorseBodyArmorItemFix names these.
        Gear::Body if id == HORSE => Place::Key("ArmorItem"),
        Gear::Body if LLAMAS.contains(&id) => Place::Key("DecorItem"),
        Gear::Body => return None,
    })
}

/// Whether an entity of `id` wears and holds things: a living one, not a player.
pub fn wears(id: &str, world_version: i32) -> bool {
    id != "minecraft:player" && cubit_registry::entity(world_version, id).is_some_and(|e| e.living)
}

/// A stack of something, not an empty slot.
fn filled(t: &Tag) -> Option<&Compound> {
    t.as_compound().filter(|s| s.get_str("id").is_some_and(|i| i != "minecraft:air"))
}

fn stack(c: &Compound, gear: Gear, dv: i32) -> Option<&Compound> {
    match place(gear, dv, c.get_str("id").unwrap_or(""))? {
        Place::Equipment(k) => c.get_compound("equipment")?.get(k).and_then(filled),
        Place::List(list, i, _) => c.get_list(list)?.iter().nth(i).and_then(filled),
        Place::Key(k) => c.get(k).and_then(filled),
    }
}

/// The slots the editor offers an entity of `id`, with what each holds:
/// the hands and the armour, and the body where its kind wears something
/// there or it holds something. Before 3808 a horse's chest is the game's
/// copy of its body armour, set again as it loads: not offered.
pub fn slots<'c>(c: &'c Compound, id: &str, dv: i32) -> Vec<(Gear, Option<&'c Compound>)> {
    Gear::ALL
        .into_iter()
        .filter(|g| place(*g, dv, id).is_some())
        .filter(|g| !(*g == Gear::Chest && id == HORSE && dv < BODY_FORM))
        .map(|g| (g, stack(c, g, dv)))
        .filter(|(g, s)| *g != Gear::Body || s.is_some() || BODY_KINDS.contains(&id))
        .collect()
}

/// Puts `stack` (a stack without a slot) in a slot, or empties it with `None`.
pub fn put(c: &mut Compound, gear: Gear, dv: i32, stack: Option<Compound>) -> Result<()> {
    let id = c.get_str("id").unwrap_or("").to_owned();
    let place = place(gear, dv, &id).ok_or_else(|| {
        data_error(format!("before 1.20.5 {id} has no body slot: only a horse and llamas do"))
    })?;
    if gear == Gear::Body
        && let Some(s) = &stack
    {
        body_check(&id, s.get_str("id").unwrap_or(""), dv)?;
    }
    // Before 3808 a horse wears its armour on its chest too, as the game sets it from ArmorItem.
    if gear == Gear::Body && dv < BODY_FORM && id == HORSE {
        put_at(c, Place::List("ArmorItems", 2, 4), stack.clone())?;
    }
    put_at(c, place, stack)
}

fn put_at(c: &mut Compound, place: Place, stack: Option<Compound>) -> Result<()> {
    match place {
        Place::Equipment(k) => {
            if !matches!(c.get("equipment"), Some(Tag::Compound(_))) {
                c.insert("equipment", Tag::Compound(Compound::new()));
            }
            let Some(Tag::Compound(e)) = c.get_mut("equipment") else { unreachable!("made above") };
            match stack {
                Some(s) => {
                    e.insert(k, Tag::Compound(s));
                }
                None => {
                    e.remove(k);
                }
            }
            if e.is_empty() {
                c.remove("equipment");
            }
        }
        Place::List(list, i, size) => {
            if !matches!(c.get(list), Some(Tag::List(_))) {
                let mut l = List::empty(TagKind::Compound);
                for _ in 0..size {
                    l.push(Tag::Compound(Compound::new())).map_err(|e| data_error(e.to_string()))?;
                }
                c.insert(list, Tag::List(l));
            }
            let Some(Tag::List(l)) = c.get_mut(list) else { unreachable!("made above") };
            let mut item = l.get_mut(i).ok_or_else(|| data_error(format!("{list} holds no slot {i}")))?;
            item.set(Tag::Compound(stack.unwrap_or_default())).map_err(|e| data_error(e.to_string()))?;
        }
        Place::Key(k) => match stack {
            Some(s) => {
                c.insert(k, Tag::Compound(s));
            }
            None => {
                c.remove(k);
            }
        },
    }
    Ok(())
}

/// Runs `change` on the stack in a slot; an empty slot is an error.
pub fn with_stack(
    c: &mut Compound,
    gear: Gear,
    dv: i32,
    change: impl FnOnce(&mut Compound) -> Result<()>,
) -> Result<()> {
    let mut s = stack(c, gear, dv)
        .cloned()
        .ok_or_else(|| data_error(format!("the {} slot is empty", gear.name())))?;
    change(&mut s)?;
    put(c, gear, dv, Some(s))
}

/// Whether a slot holds something.
pub fn holds(c: &Compound, gear: Gear, dv: i32) -> bool {
    stack(c, gear, dv).is_some()
}

/// Its health, where it keeps one.
pub fn health(c: &Compound) -> Option<f32> {
    match c.get("Health")? {
        Tag::Float(f) => Some(*f),
        t => t.as_i64().map(|n| n as f32),
    }
}

/// The most health it has: its own max_health attribute, else its type's.
pub fn max_health(c: &Compound, id: &str, world_version: i32) -> Option<f32> {
    const NAMES: [&str; 3] = ["generic.maxHealth", "minecraft:generic.max_health", "minecraft:max_health"];
    let own = ["Attributes", "attributes"]
        .iter()
        .filter_map(|k| c.get_list(k))
        .flat_map(List::iter)
        .filter_map(Tag::as_compound)
        .find(|a| a.get_str("Name").or_else(|| a.get_str("id")).is_some_and(|n| NAMES.contains(&n)))
        // The game keeps the attribute as a double and health as a float.
        .and_then(
            #[allow(clippy::cast_possible_truncation)]
            |a| match a.get("Base").or_else(|| a.get("base")) {
                Some(Tag::Double(d)) => Some(*d as f32),
                Some(Tag::Float(f)) => Some(*f),
                _ => None,
            },
        );
    own.or_else(|| cubit_registry::entity(world_version, id).and_then(|e| e.max_health))
}

/// Sets its health: more than 0 (0 is dead), at most its most.
pub fn set_health(c: &mut Compound, value: f32, world_version: i32) -> Result<()> {
    let id = c.get_str("id").unwrap_or("").to_owned();
    if !wears(&id, world_version) || !c.contains_key("Health") {
        return Err(data_error(format!("{id} has no health")));
    }
    let most = max_health(c, &id, world_version).unwrap_or(MOST_HEALTH);
    check_health(value, most)?;
    c.insert("Health", Tag::Float(value));
    Ok(())
}

/// More than 0, at most `most`.
pub(super) fn check_health(value: f32, most: f32) -> Result<()> {
    if !value.is_finite() || value <= 0.0 || value > most {
        return Err(data_error(format!("health is more than 0 and at most {most}, not {value}")));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(snbt: &str) -> Compound {
        match cubit_nbt::snbt::parse(snbt).unwrap() {
            Tag::Compound(c) => c,
            _ => panic!("not a compound"),
        }
    }

    fn armor() -> Compound {
        c(r#"{id:"minecraft:diamond_horse_armor",Count:1b}"#)
    }

    #[test]
    fn a_body_where_each_version_keeps_it() {
        // 1.19.4: a horse's ArmorItem, and its chest's copy; a llama's DecorItem.
        let mut horse = c(r#"{id:"minecraft:horse",ArmorItems:[{},{},{},{}],HandItems:[{},{}]}"#);
        put(&mut horse, Gear::Body, 3337, Some(armor())).unwrap();
        assert_eq!(
            horse.get_compound("ArmorItem").and_then(|s| s.get_str("id")),
            Some("minecraft:diamond_horse_armor")
        );
        let chest = horse
            .get_list("ArmorItems")
            .unwrap()
            .iter()
            .nth(2)
            .and_then(Tag::as_compound)
            .and_then(|s| s.get_str("id"));
        assert_eq!(chest, Some("minecraft:diamond_horse_armor"), "the chest's copy, as the game keeps it");
        assert!(holds(&horse, Gear::Body, 3337));
        let offered: Vec<_> = slots(&horse, "minecraft:horse", 3337).into_iter().map(|(g, _)| g).collect();
        assert!(offered.contains(&Gear::Body) && !offered.contains(&Gear::Chest), "{offered:?}");
        put(&mut horse, Gear::Body, 3337, None).unwrap();
        assert!(!horse.contains_key("ArmorItem") && !holds(&horse, Gear::Chest, 3337), "taken off both");
        let mut llama = c(r#"{id:"minecraft:llama"}"#);
        put(&mut llama, Gear::Body, 2586, Some(c(r#"{id:"minecraft:red_carpet",Count:1b}"#))).unwrap();
        assert!(llama.contains_key("DecorItem") && !llama.contains_key("ArmorItems"));
        // 1.20.5 on: body_armor_item; 1.21.5 on: equipment.body.
        let mut later = c(r#"{id:"minecraft:horse"}"#);
        put(&mut later, Gear::Body, 3839, Some(armor())).unwrap();
        assert!(later.contains_key("body_armor_item") && !later.contains_key("ArmorItem"));
        let mut newest = c(r#"{id:"minecraft:horse"}"#);
        put(&mut newest, Gear::Body, 4671, Some(armor())).unwrap();
        assert!(newest.get_compound("equipment").unwrap().contains_key("body"));
    }

    #[test]
    fn only_an_old_horse_drops_what_is_not_horse_armour() {
        // As each server answered: 1.16.5 and 1.19.4 drop it on a horse and keep it on a llama; 1.20.6 on keep both.
        let helmet = c(r#"{id:"minecraft:diamond_helmet",Count:1b}"#);
        let on = |id: &str, dv: i32| {
            put(&mut c(&format!(r#"{{id:"{id}"}}"#)), Gear::Body, dv, Some(helmet.clone()))
        };
        assert!(on("minecraft:horse", 3337).is_err());
        assert!(on("minecraft:llama", 3337).is_ok());
        for dv in [3839, 4671] {
            assert!(on("minecraft:horse", dv).is_ok() && on("minecraft:llama", dv).is_ok(), "{dv}");
        }
        // Before 1.20.5 only a horse and llamas have a body; a wolf has none.
        assert!(put(&mut c(r#"{id:"minecraft:wolf"}"#), Gear::Body, 3337, Some(armor())).is_err());
        assert!(
            slots(&c(r#"{id:"minecraft:wolf"}"#), "minecraft:wolf", 3337)
                .iter()
                .all(|(g, _)| *g != Gear::Body)
        );
    }
}
