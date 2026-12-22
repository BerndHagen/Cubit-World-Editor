//! A Bedrock world's objects edited as the game keeps them.
//!
//! The stage carries each Bedrock record whole under `bedrock` in a
//! wrapper ([`super::bedrock_record`]). An entity's place and facing are
//! the wrapper's `Pos` and `Rotation`, which saving writes into the record
//! (its height offset added, [`cubit_bedrock::World::entity_edit`]); every
//! other change is made to the record:
//!
//! - a name is `CustomName`, plain text (Bedrock keeps no style with it);
//! - a container's stacks are as the game stores them: a block's `Items`
//!   holds the filled slots, each with its `Slot`; an entity's
//!   `ChestItems` (a chest minecart's or boat's, a hopper minecart's) holds
//!   every slot, an empty one as a stack of no item. A new stack is the
//!   game's own fresh one ([`crate::bedrock_data::new_stack`]), and a
//!   stack's name, lore, enchantments and wear change as a player's do;
//! - a sign keeps each side (`FrontText`, `BackText`) as one `Text` of
//!   lines joined by line breaks, its dye as `SignTextColor` (a number per
//!   dye, [`cubit_bedrock::block_entities::SIGN_COLOURS`]; undyed
//!   [`cubit_bedrock::block_entities::UNDYED`]), glowing as
//!   `IgnoreLighting`, and wax as `IsWaxed`. Changing a side's text clears
//!   its `FilteredText`, which players who filter would see instead;
//! - raw changes are made to the record, but not to what makes it the same
//!   object (its kind, unique id, block) or what saving writes from the
//!   wrapper (place, facing, motion, links, owner, leash, storage key).

use cubit_bedrock::block_entities::{SIGN_COLOURS, UNDYED};
use cubit_bedrock::players::{Container, empty_stack, put_sorted, read_stack};
use cubit_nbt::{Compound, List, Tag, TagKind};

use super::equipment::{Gear, check_health};
use super::{DYES, ObjectEdit, Slot, spawner};
use crate::Result;
use crate::bedrock_data::{new_stack, plain, set_stack_count, set_stack_details, shown_stack};
use crate::item_data::{ItemDetails, TextLine};
use crate::world_data::data_error;

/// Where a Bedrock record keeps its container's stacks: the list, how many
/// slots, and whether every slot is kept (an entity's) or only the filled
/// ones (a block's). `None` for a record that holds no slots Cubit edits.
pub fn container(record: &Compound) -> Option<(&'static str, u8, bool)> {
    if let Some(identifier) = cubit_bedrock::old_entities::identifier(record) {
        return match &*identifier {
            "minecraft:chest_minecart" | "minecraft:chest_boat" => Some(("ChestItems", 27, true)),
            "minecraft:hopper_minecart" => Some(("ChestItems", 5, true)),
            _ => None,
        };
    }
    Some(match record.get_str("id")? {
        "Chest" | "Barrel" | "ShulkerBox" => ("Items", 27, false),
        "Hopper" | "BrewingStand" => ("Items", 5, false),
        "Dispenser" | "Dropper" | "Crafter" => ("Items", 9, false),
        "Furnace" | "BlastFurnace" | "Smoker" => ("Items", 3, false),
        _ => return None,
    })
}

/// Whether the record is a sign's, standing, on a wall or hanging.
pub fn is_sign(record: &Compound) -> bool {
    matches!(record.get_str("id"), Some("Sign" | "HangingSign"))
}

/// A stack of a container as the pages show it.
#[derive(Clone, Debug, PartialEq)]
pub struct ShownStack {
    pub slot: u8,
    /// The Java item it is, or its Bedrock id where Java has none.
    pub id: String,
    pub count: i64,
    /// The keys of its extra data.
    pub extra: Vec<String>,
    pub details: ItemDetails,
}

/// The filled slots of a record's container, as the pages show them.
pub fn stacks(record: &Compound) -> Vec<ShownStack> {
    let Some((list, slots, _)) = container(record) else { return Vec::new() };
    record
        .get_list(list)
        .into_iter()
        .flat_map(List::iter)
        .filter_map(Tag::as_compound)
        .filter_map(|s| {
            let slot = u8::try_from(s.get_i64("Slot")?).ok().filter(|n| *n < slots)?;
            let (id, count, extra, details) = shown_stack(read_stack(s)?);
            Some(ShownStack { slot, id, count, extra, details })
        })
        .collect()
}

/// How many slots of a record's container hold a stack.
pub fn filled(record: &Compound) -> usize {
    stacks(record).len()
}

/// A sign side as the pages show it: its four lines, its dye (as Java
/// names dyes, `black` undyed) and whether it glows. `None` where the
/// record keeps no such side.
pub fn sign_side(record: &Compound, back: bool) -> Option<(Vec<String>, String, bool)> {
    let side = record.get_compound(if back { "BackText" } else { "FrontText" })?;
    let mut lines: Vec<String> = side.get_str("Text").unwrap_or("").split('\n').map(str::to_owned).collect();
    lines.resize(4.max(lines.len()), String::new());
    let number = side.get_i64("SignTextColor").and_then(|n| i32::try_from(n).ok()).unwrap_or(UNDYED);
    let dye = if number == UNDYED {
        "black"
    } else {
        SIGN_COLOURS.iter().find(|(_, n)| *n == number).map_or("black", |(c, _)| c)
    };
    Some((lines, dye.to_owned(), side.get_i64("IgnoreLighting") == Some(1)))
}

/// What makes an entity's record the same one, and what saving writes
/// from its wrapper: raw changes leave them as they are.
const ENTITY_KEPT: [&str; 9] = [
    "identifier",
    "UniqueID",
    "Pos",
    "Rotation",
    "Motion",
    "LinksTag",
    "OwnerNew",
    "LeasherID",
    "internalComponents",
];
/// What makes a block entity's record the same one.
const BLOCK_KEPT: [&str; 4] = ["id", "x", "y", "z"];

/// Applies one change to a Bedrock object: its wrapper (place, facing) or
/// its record. Refuses what the game would not keep; the caller keeps the
/// object as it was then.
pub(super) fn apply_one(wrapper: &mut Compound, e: &ObjectEdit, dv: i32, world_version: i32) -> Result<()> {
    if matches!(e, ObjectEdit::Position(_) | ObjectEdit::Rotation(_)) {
        // The wrapper's, which saving writes into the record.
        return super::apply_one(wrapper, e, dv, world_version);
    }
    let entity = wrapper.get_str("id") == Some(cubit_bedrock::BEDROCK_ENTITY);
    let Some(Tag::Compound(record)) = wrapper.get_mut("bedrock") else {
        return Err(data_error("the Bedrock object holds no record"));
    };
    match e {
        ObjectEdit::Position(_) | ObjectEdit::Rotation(_) => unreachable!("the wrapper's, above"),
        ObjectEdit::Name(line) => {
            let text = match line {
                Some(l) => plain(l, "the name")?,
                None => String::new(),
            };
            if text.is_empty() {
                record.remove("CustomName");
            } else {
                put_sorted(record, "CustomName", Tag::String(text.as_str().into()));
            }
        }
        ObjectEdit::SetItem { slot: Slot::Container(slot), id, count } => {
            let (list, all) = slot_of(record, *slot)?;
            let mut stack = new_stack(id, *count)?;
            put_sorted(&mut stack, "Slot", slot_tag(*slot));
            put_stack(record, list, all, *slot, stack)?;
        }
        ObjectEdit::SetItem { slot: Slot::Equipment(g), id, count } => {
            put_gear(record, *g, Some(new_stack(id, *count)?))?;
        }
        ObjectEdit::ItemCount { slot, count } => with_slot(record, *slot, |s| set_stack_count(s, *count))?,
        ObjectEdit::ItemDetails { slot, details } => {
            with_slot(record, *slot, |s| set_stack_details(s, details))?
        }
        ObjectEdit::RemoveItem { slot: Slot::Equipment(g) } => {
            with_slot(record, Slot::Equipment(*g), |_| Ok(()))?;
            put_gear(record, *g, None)?;
        }
        ObjectEdit::Health(h) => set_health(record, *h)?,
        ObjectEdit::SpawnerMob(mob) => spawner::set_bedrock_mob(record, mob)?,
        ObjectEdit::SpawnerValue { key, value } => spawner::set_value(record, *key, *value)?,
        ObjectEdit::RemoveItem { slot: Slot::Container(slot) } => {
            let (list, all) = slot_of(record, *slot)?;
            with_stack(record, *slot, |_| Ok(()))?;
            if all {
                // As the game keeps an empty slot of the list: a stack of no item.
                put_stack(record, list, true, *slot, empty_stack(Container::Inventory, *slot))?;
            } else if let Some(Tag::List(l)) = record.get_mut(list) {
                l.retain(|t| slot_number(t) != Some(i64::from(*slot)));
            }
        }
        ObjectEdit::SignLines { back, lines } => {
            if lines.len() != 4 {
                return Err(data_error("a sign side has four lines"));
            }
            let mut text: Vec<String> =
                lines.iter().enumerate().map(|(i, l)| line_text(l, i)).collect::<Result<Vec<_>>>()?;
            while text.last().is_some_and(String::is_empty) {
                text.pop();
            }
            let side = side_mut(record, *back)?;
            put_sorted(side, "Text", Tag::String(text.join("\n").as_str().into()));
            // Players who filter would see the old text.
            put_sorted(side, "FilteredText", Tag::String("".into()));
        }
        ObjectEdit::SignColor { back, color } => {
            if !DYES.contains(&color.as_str()) {
                return Err(data_error(format!("{color} is not a dye colour")));
            }
            let number = if color == "black" {
                UNDYED
            } else {
                SIGN_COLOURS
                    .iter()
                    .find(|(c, _)| c == color)
                    .map(|(_, n)| *n)
                    .ok_or_else(|| data_error(format!("Bedrock has no sign colour {color}")))?
            };
            put_sorted(side_mut(record, *back)?, "SignTextColor", Tag::Int(number));
        }
        ObjectEdit::SignGlowing { back, glowing } => {
            put_sorted(side_mut(record, *back)?, "IgnoreLighting", Tag::Byte(i8::from(*glowing)));
        }
        ObjectEdit::SignWaxed(waxed) => {
            sign_check(record)?;
            put_sorted(record, "IsWaxed", Tag::Byte(i8::from(*waxed)));
        }
        ObjectEdit::Raw(edits) => {
            let before = record.clone();
            let mut root = Tag::Compound(std::mem::take(record));
            let applied = crate::raw_data::apply_raw_to(&mut root, edits);
            *record = match root {
                Tag::Compound(done) => done,
                _ => return Err(data_error("the record stays a compound")),
            };
            applied?;
            let kept: &[&str] = if entity { &ENTITY_KEPT } else { &BLOCK_KEPT };
            if let Some(key) = kept.iter().find(|k| before.get(k) != record.get(k)) {
                return Err(data_error(if entity && !matches!(*key, "identifier" | "UniqueID") {
                    format!(
                        "{key} is written from the entity's place, facing and links when it is saved: change its place and facing under Edit"
                    )
                } else {
                    format!("{key} is what makes it this object: it cannot change")
                }));
            }
        }
    }
    Ok(())
}

/// One line of a sign as Bedrock keeps it: plain text, no line break.
/// Where Bedrock keeps a slot of what an entity wears and holds: `Armor`
/// (head, chest, legs, feet), `Mainhand` and `Offhand`. A horse's armour
/// is in its chest's slot 1, and the game empties `Armor`'s fifth slot
/// without it: no body slot.
fn gear_place(gear: Gear) -> Option<(&'static str, usize)> {
    Some(match gear {
        Gear::Head => ("Armor", 0),
        Gear::Chest => ("Armor", 1),
        Gear::Legs => ("Armor", 2),
        Gear::Feet => ("Armor", 3),
        Gear::Mainhand => ("Mainhand", 0),
        Gear::Offhand => ("Offhand", 0),
        Gear::Body => return None,
    })
}

/// Whether the record wears and holds things: a living entity's, with
/// health and the lists of its equipment.
pub fn wears(record: &Compound) -> bool {
    health_entry(record).is_some()
        && record.get_list("Armor").is_some()
        && record.get_list("Mainhand").is_some()
}

/// The slots the editor offers, with what each holds.
pub fn gear(record: &Compound) -> Vec<(Gear, Option<ShownStack>)> {
    if !wears(record) {
        return Vec::new();
    }
    Gear::ALL
        .into_iter()
        .filter_map(|g| {
            let (list, i) = gear_place(g)?;
            let shown = record
                .get_list(list)
                .and_then(|l| l.iter().nth(i))
                .and_then(Tag::as_compound)
                .and_then(read_stack)
                .map(|s| {
                    let (id, count, extra, details) = shown_stack(s);
                    ShownStack { slot: 0, id, count, extra, details }
                });
            Some((g, shown))
        })
        .collect()
}

fn put_gear(record: &mut Compound, gear: Gear, stack: Option<Compound>) -> Result<()> {
    if !wears(record) {
        return Err(data_error("it wears and holds nothing"));
    }
    let (list, i) = gear_place(gear).ok_or_else(|| {
        data_error("Bedrock keeps a horse's armour in its chest's slot 1: change it under Raw data")
    })?;
    let Some(Tag::List(l)) = record.get_mut(list) else { return Err(data_error(format!("no {list}"))) };
    let mut item = l.get_mut(i).ok_or_else(|| data_error(format!("{list} has no slot {i}")))?;
    // An empty slot as the game keeps one: an empty compound.
    item.set(Tag::Compound(stack.unwrap_or_default())).map_err(|e| data_error(e.to_string()))?;
    Ok(())
}

/// The health attribute's entry.
fn health_entry(record: &Compound) -> Option<&Compound> {
    record
        .get_list("Attributes")?
        .iter()
        .filter_map(Tag::as_compound)
        .find(|a| a.get_str("Name") == Some("minecraft:health"))
}

fn float(c: &Compound, key: &str) -> Option<f32> {
    match c.get(key)? {
        Tag::Float(f) => Some(*f),
        t => t.as_i64().map(|n| n as f32),
    }
}

/// Its health and the most it has: the health attribute's `Current`
/// (its `Base` where it keeps none, as a new one does) and `Max` (else
/// `DefaultMax`).
pub fn health(record: &Compound) -> Option<(f32, f32)> {
    let a = health_entry(record)?;
    let now = float(a, "Current").or_else(|| float(a, "Base"))?;
    let most = float(a, "Max").or_else(|| float(a, "DefaultMax")).unwrap_or(super::equipment::MOST_HEALTH);
    Some((now, most))
}

fn set_health(record: &mut Compound, value: f32) -> Result<()> {
    let (_, most) = health(record).ok_or_else(|| data_error("it has no health"))?;
    check_health(value, most)?;
    let Some(Tag::List(list)) = record.get_mut("Attributes") else { unreachable!("read above") };
    let i = list
        .iter()
        .position(|a| a.as_compound().and_then(|a| a.get_str("Name")) == Some("minecraft:health"))
        .ok_or_else(|| data_error("it has no health"))?;
    let mut item = list.get_mut(i).ok_or_else(|| data_error("the health went away"))?;
    let a = item.as_compound_mut().ok_or_else(|| data_error("the health is not a compound"))?;
    put_sorted(a, "Current", Tag::Float(value));
    Ok(())
}

/// Runs `change` on the stack in a slot; an empty slot is an error.
fn with_slot(
    record: &mut Compound,
    slot: Slot,
    change: impl FnOnce(&mut Compound) -> Result<()>,
) -> Result<()> {
    match slot {
        Slot::Container(n) => with_stack(record, n, change),
        Slot::Equipment(g) => {
            let (list, i) = gear_place(g).ok_or_else(|| data_error("Bedrock keeps no body slot"))?;
            let gone = || data_error(format!("the {} slot is empty", g.name()));
            let Some(Tag::List(l)) = record.get_mut(list) else { return Err(gone()) };
            let mut item = l.get_mut(i).ok_or_else(gone)?;
            let s = item.as_compound_mut().ok_or_else(gone)?;
            if read_stack(s).is_none() {
                return Err(gone());
            }
            change(s)
        }
    }
}

fn line_text(line: &TextLine, i: usize) -> Result<String> {
    plain(line, &format!("line {}", i + 1))
}

fn sign_check(record: &Compound) -> Result<()> {
    if is_sign(record) {
        Ok(())
    } else {
        Err(data_error(format!("{} is not a sign", record.get_str("id").unwrap_or("this"))))
    }
}

/// A sign side's compound, made as the game makes a new sign's where missing.
fn side_mut(record: &mut Compound, back: bool) -> Result<&mut Compound> {
    sign_check(record)?;
    let key = if back { "BackText" } else { "FrontText" };
    if !matches!(record.get(key), Some(Tag::Compound(_))) {
        let mut side = Compound::new();
        side.insert("FilteredText", Tag::String("".into()));
        side.insert("HideGlowOutline", Tag::Byte(0));
        side.insert("IgnoreLighting", Tag::Byte(0));
        side.insert("PersistFormatting", Tag::Byte(1));
        side.insert("SignTextColor", Tag::Int(UNDYED));
        side.insert("Text", Tag::String("".into()));
        side.insert("TextOwner", Tag::String("".into()));
        put_sorted(record, key, Tag::Compound(side));
    }
    match record.get_mut(key) {
        Some(Tag::Compound(s)) => Ok(s),
        _ => Err(data_error("the sign's side is not a compound")),
    }
}

fn slot_tag(slot: u8) -> Tag {
    Tag::Byte(i8::try_from(slot).unwrap_or(i8::MAX))
}

fn slot_number(t: &Tag) -> Option<i64> {
    t.as_compound().and_then(|s| s.get_i64("Slot"))
}

/// The container's list and whether it keeps every slot, for a slot it has.
fn slot_of(record: &Compound, slot: u8) -> Result<(&'static str, bool)> {
    let (list, slots, all) = container(record).ok_or_else(|| {
        data_error(format!(
            "{} holds no items Cubit edits as slots",
            record.get_str("identifier").or_else(|| record.get_str("id")).unwrap_or("this")
        ))
    })?;
    if slot >= slots {
        return Err(data_error(format!("slot {slot} is not one of its {slots}")));
    }
    Ok((list, all))
}

/// Puts `stack` (with its `Slot`) in a slot of the list, replacing what
/// was there, the list kept in slot order; made where the record has none.
fn put_stack(record: &mut Compound, list: &str, all: bool, slot: u8, stack: Compound) -> Result<()> {
    if !matches!(record.get(list), Some(Tag::List(_))) {
        let items: Vec<Tag> = if all {
            let (_, slots, _) = container(record).unwrap_or((list, 0, all));
            (0..slots).map(|n| Tag::Compound(empty_stack(Container::Inventory, n))).collect()
        } else {
            Vec::new()
        };
        let made = if items.is_empty() {
            List::empty(TagKind::Compound)
        } else {
            List::from_items(items).map_err(|e| data_error(e.to_string()))?
        };
        put_sorted(record, list, Tag::List(made));
    }
    let Some(Tag::List(l)) = record.get_mut(list) else {
        return Err(data_error(format!("{list} is not a list")));
    };
    let at = i64::from(slot);
    match l.iter().position(|t| slot_number(t) == Some(at)) {
        Some(i) => {
            l.get_mut(i)
                .ok_or_else(|| data_error("the slot went away"))?
                .set(Tag::Compound(stack))
                .map_err(|e| data_error(e.to_string()))?;
        }
        None => {
            let i = l.iter().position(|t| slot_number(t).is_some_and(|s| s > at)).unwrap_or(l.len());
            l.insert(i, Tag::Compound(stack)).map_err(|e| data_error(e.to_string()))?;
        }
    }
    Ok(())
}

/// Runs `change` on the stack in a slot; an empty slot is an error, so a
/// stale page cannot change what the game has put there since.
fn with_stack(
    record: &mut Compound,
    slot: u8,
    change: impl FnOnce(&mut Compound) -> Result<()>,
) -> Result<()> {
    let (list, _) = slot_of(record, slot)?;
    let gone = || data_error(format!("slot {slot} is empty"));
    let Some(Tag::List(l)) = record.get_mut(list) else { return Err(gone()) };
    let i = l
        .iter()
        .position(|t| {
            slot_number(t) == Some(i64::from(slot)) && t.as_compound().and_then(read_stack).is_some()
        })
        .ok_or_else(gone)?;
    let mut item = l.get_mut(i).ok_or_else(gone)?;
    change(item.as_compound_mut().ok_or_else(gone)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::objects::apply_edits;

    fn c(snbt: &str) -> Compound {
        match cubit_nbt::snbt::parse(snbt).unwrap() {
            Tag::Compound(c) => c,
            _ => panic!("not a compound"),
        }
    }

    fn record(w: &Compound) -> &Compound {
        w.get_compound("bedrock").unwrap()
    }

    #[test]
    fn a_chest_keeps_its_filled_slots_and_a_minecart_every_slot() {
        let mut chest = c(
            r#"{id:"cubit:bedrock_block_entity",bedrock:{BlockEntityVersion:0,Findable:0b,Items:[],id:"Chest",x:1,y:2,z:3}}"#,
        );
        apply_edits(
            &mut chest,
            &[
                ObjectEdit::SetItem {
                    slot: Slot::Container(4),
                    id: "minecraft:ender_pearl".into(),
                    count: 12,
                },
                ObjectEdit::SetItem { slot: Slot::Container(1), id: "minecraft:stone".into(), count: 3 },
                ObjectEdit::Name(Some(TextLine::plain("Armory"))),
            ],
            0,
            0,
        )
        .unwrap();
        let r = record(&chest);
        let slots: Vec<_> = stacks(r).iter().map(|s| (s.slot, s.id.clone(), s.count)).collect();
        assert_eq!(slots, [(1, "minecraft:stone".into(), 3), (4, "minecraft:ender_pearl".into(), 12)]);
        assert_eq!(r.get_str("CustomName"), Some("Armory"));
        apply_edits(&mut chest, &[ObjectEdit::RemoveItem { slot: Slot::Container(1) }], 0, 0).unwrap();
        assert_eq!(record(&chest).get_list("Items").unwrap().len(), 1, "a block keeps the filled slots");

        let empty: String = (0..27)
            .map(|n| format!(r#"{{Count:0b,Damage:0s,Name:"",Slot:{n}b,WasPickedUp:0b}}"#))
            .collect::<Vec<_>>()
            .join(",");
        let mut cart = c(&format!(
            r#"{{id:"cubit:bedrock_entity",Pos:[0.0d,0.0d,0.0d],bedrock:{{identifier:"minecraft:chest_minecart",ChestItems:[{empty}]}}}}"#
        ));
        assert_eq!(filled(record(&cart)), 0, "27 empty stacks are no stacks");
        apply_edits(
            &mut cart,
            &[ObjectEdit::SetItem { slot: Slot::Container(2), id: "minecraft:diamond".into(), count: 5 }],
            0,
            0,
        )
        .unwrap();
        apply_edits(&mut cart, &[ObjectEdit::ItemCount { slot: Slot::Container(2), count: 7 }], 0, 0)
            .unwrap();
        assert_eq!(record(&cart).get_list("ChestItems").unwrap().len(), 27);
        assert_eq!(stacks(record(&cart))[0].count, 7);
        apply_edits(&mut cart, &[ObjectEdit::RemoveItem { slot: Slot::Container(2) }], 0, 0).unwrap();
        assert_eq!(
            (record(&cart).get_list("ChestItems").unwrap().len(), filled(record(&cart))),
            (27, 0),
            "an entity keeps the slot as an empty stack"
        );
        // Refused, the object as it was: a slot past the cart, an empty slot, a styled name.
        let before = cart.clone();
        for bad in [
            ObjectEdit::SetItem { slot: Slot::Container(27), id: "minecraft:stone".into(), count: 1 },
            ObjectEdit::ItemCount { slot: Slot::Container(3), count: 1 },
            ObjectEdit::Name(Some(TextLine {
                text: "Red".into(),
                color: Some("red".into()),
                bold: false,
                italic: false,
            })),
        ] {
            assert!(apply_edits(&mut cart, &[bad], 0, 0).is_err());
            assert_eq!(cart, before);
        }
    }

    #[test]
    fn a_sign_keeps_its_sides_as_the_game_does() {
        let mut sign = c(
            r#"{id:"cubit:bedrock_block_entity",bedrock:{BackText:{FilteredText:"",HideGlowOutline:0b,IgnoreLighting:0b,PersistFormatting:1b,SignTextColor:-16777216,Text:"",TextOwner:""},BlockEntityVersion:0,FrontText:{FilteredText:"old",HideGlowOutline:0b,IgnoreLighting:0b,PersistFormatting:1b,SignTextColor:-16777216,Text:"",TextOwner:""},IsWaxed:0b,id:"Sign",x:0,y:0,z:0}}"#,
        );
        let lines = |a: &str, b: &str| {
            vec![TextLine::plain(a), TextLine::plain(b), TextLine::plain(""), TextLine::plain("")]
        };
        apply_edits(
            &mut sign,
            &[
                ObjectEdit::SignLines { back: false, lines: lines("Hello", "there") },
                ObjectEdit::SignColor { back: false, color: "red".into() },
                ObjectEdit::SignGlowing { back: true, glowing: true },
                ObjectEdit::SignWaxed(true),
            ],
            0,
            0,
        )
        .unwrap();
        let r = record(&sign);
        let front = r.get_compound("FrontText").unwrap();
        assert_eq!((front.get_str("Text"), front.get_str("FilteredText")), (Some("Hello\nthere"), Some("")));
        assert_eq!(
            sign_side(r, false).unwrap(),
            (vec!["Hello".into(), "there".into(), String::new(), String::new()], "red".into(), false)
        );
        assert!(sign_side(r, true).unwrap().2, "the back glows");
        assert_eq!(r.get("IsWaxed"), Some(&Tag::Byte(1)));
        assert!(
            apply_edits(&mut sign, &[ObjectEdit::SignColor { back: false, color: "teal".into() }], 0, 0)
                .is_err()
        );
    }

    #[test]
    fn raw_changes_leave_what_makes_it_the_object() {
        use crate::raw_data::RawEdit;
        let mut cow = c(
            r#"{id:"cubit:bedrock_entity",Pos:[1.0d,2.0d,3.0d],bedrock:{identifier:"minecraft:cow",UniqueID:-5L,Pos:[1.0f,2.0f,3.0f],Variant:0}}"#,
        );
        let set = |path: &str, v: &str| {
            let value = cubit_nbt::snbt::parse(v).unwrap();
            ObjectEdit::Raw(vec![RawEdit::Set { file: String::new(), path: vec![path.into()], value }])
        };
        apply_edits(&mut cow, &[set("Variant", "2")], 0, 0).unwrap();
        assert_eq!(record(&cow).get("Variant"), Some(&Tag::Int(2)));
        for (key, value) in
            [("identifier", r#""minecraft:pig""#), ("UniqueID", "-6L"), ("Pos", "[0.0f,0.0f,0.0f]")]
        {
            let before = cow.clone();
            assert!(apply_edits(&mut cow, &[set(key, value)], 0, 0).is_err(), "{key}");
            assert_eq!(cow, before);
        }
        // A place is the wrapper's, which saving writes into the record.
        apply_edits(&mut cow, &[ObjectEdit::Position([5.0, 6.0, 7.0])], 0, 0).unwrap();
        assert_eq!(cubit_nbt::snbt::to_snbt(cow.get("Pos").unwrap()), "[5.0d, 6.0d, 7.0d]");
    }
}
