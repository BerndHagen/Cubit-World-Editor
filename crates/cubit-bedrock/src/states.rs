//! What an entity is in, beyond its look, converted between the editions:
//! tamed and whose, saddled, carrying a chest and what is in it, a
//! villager's profession, biome, level, experience, trades and pockets, a
//! slime's size, a goat's horns.
//!
//! Bedrock puts an entity in a state by an event of its definition, which
//! adds and removes component groups (the record keeps each as `+group` or
//! `-group`), and keeps a few values with them (`IsTamed`, `Saddled`,
//! `Chested`). Cubit applies the event as the game does
//! ([`cubit_registry::bedrock::entity_event`]: the groups from the game's
//! definition, the values from what the game stored for one it gave the
//! event). A villager of a profession and a slime of a size are made from
//! the record the game stored for a new one of them
//! ([`cubit_registry::bedrock::entity_state_record`]), as the profession
//! comes with its schedule and a size with its health.
//!
//! Where things are, as both games keep them: a horse's, donkey's or mule's
//! saddle is Java's `equipment.saddle` and Bedrock's inventory slot 0, a
//! horse's armour Java's `equipment.body` and Bedrock's slot 1, a llama's
//! carpet Java's `equipment.body` and Bedrock's slot 0, so a donkey's or
//! llama's chest is Java's slots 0 to 14 and Bedrock's 1 to 15; a pig's,
//! strider's or camel's saddle Bedrock keeps as `Saddled` alone. A chest
//! minecart's or chest boat's slots are the same in both. A villager's
//! trades: Java keeps those it has unlocked, two a level; Bedrock keeps all
//! five tiers, unlocked by `TradeTier`, so a Java villager's trades are its
//! tiers so far, and the tiers above come from the game's own villager of
//! the profession.
//!
//! The world does not say which player of one edition is which of the
//! other, so a tamed animal is given to the player the paste names
//! ([`Owner`]); without one, an animal that needs an owner (a wolf, a cat,
//! a parrot) is left wild and named.

use cubit_nbt::{Compound, List, Tag, TagKind};
use cubit_registry::bedrock as table;

use crate::convert::{bedrock_stack, java_stack};
use crate::looks::{component_of, definitions, set_component, set_definitions};
use crate::players::put_sorted;

/// The player of the world pasted into whom tamed animals are given.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Owner {
    /// A Java player's UUID.
    Java([i32; 4]),
    /// A Bedrock player's unique id (its record's `UniqueID`).
    Bedrock(i64),
}

/// Java types that are tame only with an owner (`Owner`).
const OWNED: &[&str] = &["minecraft:wolf", "minecraft:cat", "minecraft:parrot"];
/// Java types tame by `Tame`, with or without an owner.
const TAMED_BY_FLAG: &[&str] = &[
    "minecraft:horse",
    "minecraft:donkey",
    "minecraft:mule",
    "minecraft:llama",
    "minecraft:trader_llama",
    "minecraft:zombie_horse",
    "minecraft:skeleton_horse",
    "minecraft:camel",
];
/// Types whose saddle Bedrock keeps in inventory slot 0, their chest after it.
const SADDLE_IN_SLOT_0: &[&str] = &[
    "minecraft:horse",
    "minecraft:donkey",
    "minecraft:mule",
    "minecraft:zombie_horse",
    "minecraft:skeleton_horse",
];
/// Types whose armour Bedrock keeps in inventory slot 1 (and loads from
/// there: armour only on the body is taken off), without a chest.
const ARMOUR_IN_SLOT_1: &[&str] = &["minecraft:horse", "minecraft:zombie_horse", "minecraft:skeleton_horse"];
const LLAMAS: &[&str] = &["minecraft:llama", "minecraft:trader_llama"];
/// Entities that are a container, the same slots in both editions.
fn is_container(java_type: &str) -> bool {
    java_type.ends_with("_chest_boat")
        || java_type.ends_with("_chest_raft")
        || matches!(java_type, "minecraft:chest_minecart" | "minecraft:hopper_minecart")
}

/// Bedrock's villager professions by `Variant`.
const PROFESSIONS: [&str; 15] = [
    "none",
    "farmer",
    "fisherman",
    "shepherd",
    "fletcher",
    "librarian",
    "cartographer",
    "cleric",
    "armorer",
    "weaponsmith",
    "toolsmith",
    "butcher",
    "leatherworker",
    "mason",
    "nitwit",
];
/// The professions of `villager` and `zombie_villager`, the kinds before
/// 1.11, by `Variant`: five looks, each of several professions of which
/// `definitions` name one.
const OLD_PROFESSIONS: [&str; 5] = ["farmer", "librarian", "cleric", "armorer", "butcher"];

/// The profession of a villager of the kinds before 1.11.
fn old_profession(b: &Compound, variant: Option<usize>) -> Option<&'static str> {
    let named = definitions(b).into_iter().find_map(|d| {
        let group = d.strip_prefix('+')?;
        PROFESSIONS[1..].iter().find(|p| **p == id_name(group)).copied()
    });
    named.or_else(|| OLD_PROFESSIONS.get(variant?).copied())
}

/// Bedrock's villager biomes by `MarkVariant`.
const VILLAGER_BIOMES: [&str; 7] = ["plains", "desert", "jungle", "savanna", "snow", "swamp", "taiga"];

fn id_name(s: &str) -> &str {
    s.strip_prefix("minecraft:").unwrap_or(s)
}

// ----- Bedrock records

/// Puts the record `b` of `identifier` in `state` as the game's event does:
/// each group it removes kept as `-group`, each it adds as `+group`, and
/// the values the game stores with them. False where the type has no such
/// event.
fn apply_event(b: &mut Compound, identifier: &str, state: &str) -> bool {
    let Some(e) = table::entity_event(identifier, state) else { return false };
    let mut defs = definitions(b);
    for g in &e.remove {
        let (on, off) = (format!("+{g}"), format!("-{g}"));
        match defs.iter().position(|d| *d == on) {
            Some(i) => defs[i] = off,
            None if !defs.contains(&off) => defs.push(off),
            None => {}
        }
    }
    for g in &e.add {
        let (on, off) = (format!("+{g}"), format!("-{g}"));
        match defs.iter().position(|d| *d == off) {
            Some(i) => defs[i] = on,
            None if !defs.contains(&on) => defs.push(on),
            None => {}
        }
    }
    set_definitions(b, &defs);
    if let Ok(Tag::Compound(set)) = cubit_nbt::snbt::parse(e.set) {
        for (k, v) in set.iter() {
            put_sorted(b, &k.to_string_lossy(), v.clone());
        }
    }
    true
}

/// An empty inventory slot as the game stores one.
fn empty_slot(slot: u8) -> Compound {
    let mut c = Compound::new();
    c.insert("Count", Tag::Byte(0));
    c.insert("Damage", Tag::Short(0));
    c.insert("Name", Tag::String("".into()));
    c.insert("Slot", Tag::Byte(i8::try_from(slot).unwrap_or(0)));
    c.insert("WasPickedUp", Tag::Byte(0));
    c
}

/// Puts `stack` (a Bedrock stack) into slot `slot` of `ChestItems`, the
/// list grown with empty slots as far as it needs.
fn put_chest_slot(b: &mut Compound, slot: u8, stack: Compound) {
    let mut items: Vec<Compound> = b
        .get_list("ChestItems")
        .into_iter()
        .flat_map(List::iter)
        .filter_map(Tag::as_compound)
        .cloned()
        .collect();
    while items.len() <= usize::from(slot) {
        items.push(empty_slot(u8::try_from(items.len()).unwrap_or(u8::MAX)));
    }
    let mut stack = stack;
    put_sorted(&mut stack, "Slot", Tag::Byte(i8::try_from(slot).unwrap_or(0)));
    items[usize::from(slot)] = stack;
    let list = List::from_items(items.into_iter().map(Tag::Compound).collect())
        .unwrap_or(List::empty(TagKind::Compound));
    put_sorted(b, "ChestItems", Tag::List(list));
}

/// The stacks of `ChestItems` that hold something, by slot.
fn chest_slots(b: &Compound) -> Vec<(u8, &Compound)> {
    b.get_list("ChestItems")
        .into_iter()
        .flat_map(List::iter)
        .filter_map(Tag::as_compound)
        .filter(|s| s.get_str("Name").is_some_and(|n| !n.is_empty()) && s.get_i64("Count").unwrap_or(0) > 0)
        .filter_map(|s| Some((u8::try_from(s.get_i64("Slot")?).ok()?, s)))
        .collect()
}

fn swap_group(b: &mut Compound, prefix: &str, to: &str) {
    let mut defs: Vec<String> =
        definitions(b).into_iter().filter(|d| !d.starts_with(&format!("+{prefix}"))).collect();
    defs.push(format!("+{to}"));
    set_definitions(b, &defs);
}

// ----- Java to Bedrock

/// The record a Java entity is made from where its state calls for one of
/// its own: a grown villager of its profession, a slime of its size.
pub fn template(java_type: &str, j: &Compound) -> Option<&'static str> {
    match java_type {
        "minecraft:villager" if !crate::looks::java_is_young(java_type, j) => {
            let p =
                j.get_compound("VillagerData").and_then(|d| d.get_str("profession")).map_or("none", id_name);
            table::entity_state_record(
                "minecraft:villager_v2",
                &format!("profession:{}", if p == "none" { "unskilled" } else { p }),
            )
        }
        "minecraft:slime" | "minecraft:magma_cube" => {
            let size = j.get_i64("Size")? + 1;
            table::entity_state_record(table::entity_of_java(java_type)?.bedrock?, &format!("size:{size}"))
        }
        _ => None,
    }
}

/// The Java fields this module converts, for a type.
pub fn java_keys(java_type: &str) -> Vec<&'static str> {
    let mut keys = vec!["Owner", "Tame", "CollarColor", "Sitting", "ChestedHorse", "Items", "Strength"];
    match java_type {
        "minecraft:villager" | "minecraft:zombie_villager" => {
            keys.extend(["VillagerData", "Xp", "Offers", "Inventory"])
        }
        "minecraft:wandering_trader" => keys.extend(["Offers", "Inventory"]),
        "minecraft:slime" | "minecraft:magma_cube" => keys.push("Size"),
        "minecraft:goat" => keys.extend(["HasLeftHorn", "HasRightHorn"]),
        _ => {}
    }
    keys
}

/// Gives the Bedrock record `b` the state of the Java entity `j`. Returns
/// how many tamed animals it found (for the paste to offer a player).
pub fn to_bedrock(
    java_type: &str,
    j: &Compound,
    b: &mut Compound,
    owner: Option<Owner>,
    left_out: &mut Vec<String>,
) -> usize {
    let identifier = b.get_str("identifier").unwrap_or_default().to_owned();
    let mut tamed = 0;
    // Tamed, and whose.
    let has_owner = j.contains_key("Owner");
    let flagged = TAMED_BY_FLAG.contains(&java_type) && j.get_i64("Tame") == Some(1);
    if (OWNED.contains(&java_type) && has_owner) || flagged {
        tamed = 1;
        let to = match owner {
            Some(Owner::Bedrock(id)) if has_owner => Some(id),
            _ => None,
        };
        if to.is_none() && has_owner {
            left_out.push(if flagged {
                format!("{java_type} owner (no player chosen; tame without one)")
            } else {
                format!("{java_type} owner (no player chosen; left wild)")
            });
        }
        if (to.is_some() || flagged) && apply_event(b, &identifier, "tamed") {
            put_sorted(b, "OwnerNew", Tag::Long(to.unwrap_or(-1)));
            if let Some(c) = j.get_i64("CollarColor").filter(|_| b.contains_key("Color")) {
                put_sorted(b, "Color", Tag::Byte(i8::try_from(c).unwrap_or(14)));
            }
        } else if to.is_some() || flagged {
            left_out.push(format!("{java_type} tamed, which Bedrock's {identifier} cannot be"));
        }
    }
    if j.get_i64("Sitting") == Some(1) && b.contains_key("Sitting") {
        b.insert("Sitting", Tag::Byte(1));
    }
    // The saddle.
    let equipment = j.get_compound("equipment");
    if let Some(saddle) = equipment.and_then(|e| e.get_compound("saddle")) {
        if apply_event(b, &identifier, "saddled") {
            if SADDLE_IN_SLOT_0.contains(&java_type)
                && let Some(stack) = bedrock_stack(saddle, left_out)
            {
                put_chest_slot(b, 0, stack);
            }
        } else {
            left_out.push(format!("{java_type} saddle"));
        }
    }
    // A llama's carpet in slot 0, a horse's armour in slot 1, as well as on its body.
    let body_slot = if LLAMAS.contains(&java_type) {
        Some(0)
    } else if ARMOUR_IN_SLOT_1.contains(&java_type) {
        Some(1)
    } else {
        None
    };
    if let Some(slot) = body_slot
        && let Some(stack) =
            equipment.and_then(|e| e.get_compound("body")).and_then(|s| bedrock_stack(s, left_out))
    {
        put_chest_slot(b, slot, stack);
    }
    if LLAMAS.contains(&java_type)
        && let Some(n) = j.get_i64("Strength").filter(|n| (1..=5).contains(n))
    {
        swap_group(b, "minecraft:strength_", &format!("minecraft:strength_{n}"));
    }
    // A chest, and what is in it.
    let chested = j.get_i64("ChestedHorse") == Some(1);
    if chested && !apply_event(b, &identifier, "chested") {
        left_out.push(format!("{java_type} chest"));
    }
    let shift = if ARMOUR_IN_SLOT_1.contains(&java_type) {
        None
    } else if SADDLE_IN_SLOT_0.contains(&java_type) || LLAMAS.contains(&java_type) {
        Some(1)
    } else if is_container(java_type) {
        Some(0)
    } else {
        None
    };
    for item in j.get_list("Items").into_iter().flat_map(List::iter).filter_map(Tag::as_compound) {
        let (Some(slot), Some(shift)) = (item.get_i64("Slot"), shift) else {
            left_out.push(format!("{java_type} Items"));
            break;
        };
        if let Some(stack) = bedrock_stack(item, left_out)
            && let Ok(at) = u8::try_from(slot + shift)
        {
            put_chest_slot(b, at, stack);
        }
    }
    // A villager's pockets: Java's list in order, Bedrock's slots from 0.
    for (n, item) in
        j.get_list("Inventory").into_iter().flat_map(List::iter).filter_map(Tag::as_compound).enumerate()
    {
        if let Some(stack) = bedrock_stack(item, left_out) {
            put_chest_slot(b, u8::try_from(n).unwrap_or(u8::MAX), stack);
        }
    }
    match java_type {
        "minecraft:villager" => villager_to_bedrock(j, b, left_out),
        "minecraft:zombie_villager" => {
            let p =
                j.get_compound("VillagerData").and_then(|d| d.get_str("profession")).map_or("none", id_name);
            if p != "none" {
                left_out.push(format!("{java_type} profession {p}"));
            }
            villager_biome_to_bedrock(j, b, &identifier, left_out);
        }
        "minecraft:wandering_trader" => {
            if let Some(recipes) = j.get_compound("Offers").and_then(|o| o.get_list("Recipes")) {
                let list: Vec<Tag> = recipes
                    .iter()
                    .filter_map(Tag::as_compound)
                    .filter_map(|r| bedrock_recipe(r, 0, left_out))
                    .map(Tag::Compound)
                    .collect();
                let mut offers = b.get_compound("Offers").cloned().unwrap_or_default();
                offers.insert(
                    "Recipes",
                    Tag::List(List::from_items(list).unwrap_or(List::empty(TagKind::Compound))),
                );
                put_sorted(b, "Offers", Tag::Compound(offers));
            }
        }
        "minecraft:slime" | "minecraft:magma_cube" => {
            if let Some(size) = j.get_i64("Size")
                && b.get_i64("Size") != Some(size + 1)
            {
                left_out.push(format!("{java_type} Size {size}"));
            }
        }
        "minecraft:goat" => {
            let horns = [j.get_i64("HasLeftHorn"), j.get_i64("HasRightHorn")]
                .iter()
                .filter(|h| **h != Some(0))
                .count();
            if b.contains_key("GoatHornCount") {
                b.insert("GoatHornCount", Tag::Int(i32::try_from(horns).unwrap_or(2)));
            }
        }
        _ => {}
    }
    tamed
}

fn villager_biome_to_bedrock(j: &Compound, b: &mut Compound, identifier: &str, left_out: &mut Vec<String>) {
    let Some(t) = j.get_compound("VillagerData").and_then(|d| d.get_str("type")).map(id_name) else { return };
    match VILLAGER_BIOMES.iter().position(|v| *v == t) {
        Some(n) => set_component(b, identifier, "mark_variant", f64::from(u8::try_from(n).unwrap_or(0))),
        None => left_out.push(format!("villager type {t}")),
    }
}

fn villager_to_bedrock(j: &Compound, b: &mut Compound, left_out: &mut Vec<String>) {
    let data = j.get_compound("VillagerData");
    villager_biome_to_bedrock(j, b, "minecraft:villager_v2", left_out);
    if crate::looks::java_is_young("minecraft:villager", j) {
        return;
    }
    let p = data.and_then(|d| d.get_str("profession")).map_or("none", id_name);
    if !PROFESSIONS.contains(&p) {
        left_out.push(format!("villager profession {p}"));
    }
    let level = data.and_then(|d| d.get_i64("level")).unwrap_or(1).clamp(1, 5);
    b.insert("TradeTier", Tag::Int(i32::try_from(level - 1).unwrap_or(0)));
    if let Some(xp) = j.get_i64("Xp") {
        b.insert("TradeExperience", Tag::Int(i32::try_from(xp).unwrap_or(0)));
    }
    // Java's trades, two a level, are the tiers so far; the tiers above stay the game's own villager's.
    let Some(recipes) = j.get_compound("Offers").and_then(|o| o.get_list("Recipes")) else { return };
    let mut list: Vec<Tag> = recipes
        .iter()
        .filter_map(Tag::as_compound)
        .enumerate()
        .filter_map(|(n, r)| {
            let tier = i32::try_from(n / 2).unwrap_or(0).min(i32::try_from(level - 1).unwrap_or(0));
            bedrock_recipe(r, tier, left_out)
        })
        .map(Tag::Compound)
        .collect();
    let mut offers = b.get_compound("Offers").cloned().unwrap_or_default();
    let above = offers
        .get_list("Recipes")
        .into_iter()
        .flat_map(List::iter)
        .filter(|r| r.as_compound().and_then(|r| r.get_i64("tier")).unwrap_or(0) > level - 1)
        .cloned();
    list.extend(above);
    offers.insert("Recipes", Tag::List(List::from_items(list).unwrap_or(List::empty(TagKind::Compound))));
    put_sorted(b, "Offers", Tag::Compound(offers));
}

/// A Java trade as Bedrock's, of tier `tier`.
fn bedrock_recipe(r: &Compound, tier: i32, left_out: &mut Vec<String>) -> Option<Compound> {
    // What is paid is any of the item: Bedrock's data 32767, as the game writes it.
    let cost = |c: &Compound, left_out: &mut Vec<String>| {
        bedrock_stack(c, left_out).map(|mut s| {
            if s.get_i64("Damage") == Some(0) {
                s.insert("Damage", Tag::Short(32767));
            }
            s
        })
    };
    let buy = r.get_compound("buy")?;
    let mut out = Compound::new();
    let a = cost(buy, left_out)?;
    out.insert("buyA", Tag::Compound(a));
    let b = r.get_compound("buyB").filter(|b| b.get_str("id").is_some_and(|i| i != "minecraft:air"));
    let b_count = match b.and_then(|b| cost(b, left_out)) {
        Some(stack) => {
            out.insert("buyB", Tag::Compound(stack));
            b.and_then(|b| b.get_i64("count")).unwrap_or(1)
        }
        None => 0,
    };
    let int = |k: &str, d: i64| Tag::Int(i32::try_from(r.get_i64(k).unwrap_or(d)).unwrap_or(0));
    out.insert("buyCountA", Tag::Int(i32::try_from(buy.get_i64("count").unwrap_or(1)).unwrap_or(1)));
    out.insert("buyCountB", Tag::Int(i32::try_from(b_count).unwrap_or(0)));
    out.insert("demand", int("demand", 0));
    out.insert("maxUses", int("maxUses", 12));
    let multiplier = match r.get("priceMultiplier") {
        Some(Tag::Float(f)) => *f,
        _ => 0.0,
    };
    out.insert("priceMultiplierA", Tag::Float(multiplier));
    out.insert("priceMultiplierB", Tag::Float(if b_count > 0 { multiplier } else { 0.0 }));
    out.insert("rewardExp", Tag::Byte(i8::from(r.get_i64("rewardExp").unwrap_or(1) != 0)));
    out.insert("sell", Tag::Compound(bedrock_stack(r.get_compound("sell")?, left_out)?));
    out.insert("tier", Tag::Int(tier));
    out.insert("traderExp", int("xp", 1));
    out.insert("uses", int("uses", 0));
    Some(out)
}

// ----- Bedrock to Java

/// Gives the Java entity `j` the state of the Bedrock record `b`; `equipment`
/// is the entity's Java equipment, added to. Returns the Bedrock fields it
/// converted and how many tamed animals it found.
pub fn to_java(
    java_type: &str,
    b: &Compound,
    j: &mut Compound,
    equipment: &mut Compound,
    owner: Option<Owner>,
    left_out: &mut Vec<String>,
) -> (Vec<&'static str>, usize) {
    let identifier = b.get_str("identifier").unwrap_or_default();
    let mut handled = vec![
        "IsTamed",
        "OwnerNew",
        "Saddled",
        "Chested",
        "ChestItems",
        "Sitting",
        "Offers",
        "TradeTier",
        "TradeExperience",
        "GoatHornCount",
        "Size",
    ];
    let mut tamed = 0;
    if b.get_i64("IsTamed") == Some(1) {
        tamed = 1;
        let to = match owner {
            Some(Owner::Java(uuid)) => Some(uuid),
            _ => None,
        };
        let ownerless = OWNED.contains(&java_type) && to.is_none();
        if ownerless {
            left_out.push(format!("{java_type} owner (no player chosen; left wild)"));
        } else {
            if let Some(uuid) = to {
                j.insert("Owner", Tag::IntArray(uuid.to_vec()));
            } else if b.get_i64("OwnerNew").is_some_and(|o| o != -1) {
                left_out.push(format!("{java_type} owner (no player chosen; tame without one)"));
            }
            if TAMED_BY_FLAG.contains(&java_type) {
                j.insert("Tame", Tag::Byte(1));
            }
            if OWNED.contains(&java_type) && java_type != "minecraft:parrot" {
                if let Some(c) = b.get_i64("Color") {
                    j.insert("CollarColor", Tag::Byte(i8::try_from(c).unwrap_or(14)));
                }
                handled.push("Color");
            }
        }
    }
    if b.get_i64("Sitting") == Some(1) {
        j.insert("Sitting", Tag::Byte(1));
    }
    let slots = chest_slots(b);
    if b.get_i64("Saddled") == Some(1) {
        let saddle = slots
            .iter()
            .find(|(s, _)| *s == 0 && SADDLE_IN_SLOT_0.contains(&java_type))
            .and_then(|(_, s)| java_stack(s, left_out))
            .unwrap_or_else(|| {
                let mut s = Compound::new();
                s.insert("id", Tag::String("minecraft:saddle".into()));
                s.insert("count", Tag::Int(1));
                s
            });
        equipment.insert("saddle", Tag::Compound(saddle));
    }
    if ARMOUR_IN_SLOT_1.contains(&java_type)
        && let Some((_, armour)) = slots.iter().find(|(s, _)| *s == 1)
        && let Some(stack) = java_stack(armour, left_out)
    {
        equipment.insert("body", Tag::Compound(stack));
    }
    if LLAMAS.contains(&java_type) {
        if let Some((_, carpet)) = slots.iter().find(|(s, _)| *s == 0)
            && let Some(stack) = java_stack(carpet, left_out)
        {
            equipment.insert("body", Tag::Compound(stack));
        }
        if let Some(n) = definitions(b)
            .iter()
            .find_map(|d| d.strip_prefix("+minecraft:strength_").and_then(|n| n.parse::<i32>().ok()))
        {
            j.insert("Strength", Tag::Int(n));
        }
    }
    if b.get_i64("Chested") == Some(1) {
        j.insert("ChestedHorse", Tag::Byte(1));
    }
    let shift: Option<u8> = if ARMOUR_IN_SLOT_1.contains(&java_type) {
        // A saddle and armour, no chest.
        Some(u8::MAX)
    } else if SADDLE_IN_SLOT_0.contains(&java_type) || LLAMAS.contains(&java_type) {
        Some(1)
    } else if is_container(java_type) {
        Some(0)
    } else {
        None
    };
    match (shift, java_type) {
        (Some(shift), _) => {
            let items: Vec<Tag> = slots
                .iter()
                .filter(|(s, _)| *s >= shift)
                .filter_map(|(s, stack)| {
                    let mut j = java_stack(stack, left_out)?;
                    j.insert("Slot", Tag::Byte(i8::try_from(s - shift).ok()?));
                    Some(Tag::Compound(j))
                })
                .collect();
            if !items.is_empty() {
                j.insert(
                    "Items",
                    Tag::List(List::from_items(items).unwrap_or(List::empty(TagKind::Compound))),
                );
            }
        }
        (None, "minecraft:villager" | "minecraft:wandering_trader") => {
            let items: Vec<Tag> =
                slots.iter().filter_map(|(_, s)| java_stack(s, left_out)).map(Tag::Compound).collect();
            if !items.is_empty() {
                j.insert(
                    "Inventory",
                    Tag::List(List::from_items(items).unwrap_or(List::empty(TagKind::Compound))),
                );
            }
        }
        _ => {
            if !slots.is_empty() {
                left_out.push(format!("{java_type} inventory"));
            }
        }
    }
    match java_type {
        "minecraft:villager" | "minecraft:zombie_villager" => {
            let mut data = Compound::new();
            // A component's value as a place in a list; a negative or fractional one is none.
            let place = |c: &str| {
                let v = component_of(b, identifier, c);
                (v >= 0.0 && v.fract() == 0.0).then(|| format!("{v}").parse::<usize>().ok()).flatten()
            };
            let profession = if matches!(identifier, "minecraft:villager" | "minecraft:zombie_villager") {
                old_profession(b, place("variant")).unwrap_or("none")
            } else if java_type == "minecraft:villager" {
                place("variant").and_then(|n| PROFESSIONS.get(n)).copied().unwrap_or("none")
            } else {
                "none"
            };
            let biome =
                place("mark_variant").and_then(|n| VILLAGER_BIOMES.get(n)).copied().unwrap_or("plains");
            let tier = b.get_i64("TradeTier").unwrap_or(0);
            data.insert("level", Tag::Int(i32::try_from(tier + 1).unwrap_or(1)));
            data.insert("profession", Tag::String(format!("minecraft:{profession}").as_str().into()));
            data.insert("type", Tag::String(format!("minecraft:{biome}").as_str().into()));
            j.insert("VillagerData", Tag::Compound(data));
            handled.extend(["Variant", "MarkVariant", "SkinID"]);
            if let Some(xp) = b.get_i64("TradeExperience") {
                j.insert("Xp", Tag::Int(i32::try_from(xp).unwrap_or(0)));
            }
            java_offers(b, j, tier, left_out);
        }
        "minecraft:wandering_trader" => java_offers(b, j, i64::MAX, left_out),
        "minecraft:slime" | "minecraft:magma_cube" => {
            if let Some(size) = b.get_i64("Size") {
                j.insert("Size", Tag::Int(i32::try_from(size - 1).unwrap_or(0)));
            }
            handled.push("Variant");
        }
        "minecraft:goat" => {
            let horns = b.get_i64("GoatHornCount").unwrap_or(2);
            // Bedrock counts the horns without saying which: one left is the left.
            j.insert("HasLeftHorn", Tag::Byte(i8::from(horns >= 1)));
            j.insert("HasRightHorn", Tag::Byte(i8::from(horns >= 2)));
        }
        _ => {}
    }
    (handled, tamed)
}

/// Bedrock's unlocked trades (tier up to `tier`) as Java's `Offers`.
fn java_offers(b: &Compound, j: &mut Compound, tier: i64, left_out: &mut Vec<String>) {
    let Some(recipes) = b.get_compound("Offers").and_then(|o| o.get_list("Recipes")) else { return };
    let list: Vec<Tag> = recipes
        .iter()
        .filter_map(Tag::as_compound)
        .filter(|r| r.get_i64("tier").unwrap_or(0) <= tier)
        .filter_map(|r| java_recipe(r, left_out))
        .map(Tag::Compound)
        .collect();
    let mut offers = Compound::new();
    offers.insert("Recipes", Tag::List(List::from_items(list).unwrap_or(List::empty(TagKind::Compound))));
    j.insert("Offers", Tag::Compound(offers));
}

/// A Bedrock trade as Java's.
fn java_recipe(r: &Compound, left_out: &mut Vec<String>) -> Option<Compound> {
    let cost = |s: &Compound, count: Option<i64>, left_out: &mut Vec<String>| {
        // Any of the item (data 32767) is the item.
        let mut s = s.clone();
        if s.get_i64("Damage") == Some(32767) {
            s.insert("Damage", Tag::Short(0));
        }
        let mut c = java_stack(&s, left_out)?;
        if let Some(n) = count.filter(|n| *n > 0) {
            c.insert("count", Tag::Int(i32::try_from(n).unwrap_or(1)));
        }
        Some(c)
    };
    let mut out = Compound::new();
    out.insert("buy", Tag::Compound(cost(r.get_compound("buyA")?, r.get_i64("buyCountA"), left_out)?));
    if let Some(b) = r.get_compound("buyB").filter(|b| b.get_str("Name").is_some_and(|n| !n.is_empty()))
        && let Some(stack) = cost(b, r.get_i64("buyCountB"), left_out)
    {
        out.insert("buyB", Tag::Compound(stack));
    }
    out.insert("sell", Tag::Compound(java_stack(r.get_compound("sell")?, left_out)?));
    let int = |k: &str, d: i64| Tag::Int(i32::try_from(r.get_i64(k).unwrap_or(d)).unwrap_or(0));
    out.insert("maxUses", int("maxUses", 12));
    out.insert("uses", int("uses", 0));
    out.insert("xp", int("traderExp", 1));
    out.insert("rewardExp", Tag::Byte(i8::from(r.get_i64("rewardExp").unwrap_or(1) != 0)));
    out.insert(
        "priceMultiplier",
        Tag::Float(match r.get("priceMultiplierA") {
            Some(Tag::Float(f)) => *f,
            _ => 0.05,
        }),
    );
    out.insert("demand", int("demand", 0));
    out.insert("specialPrice", Tag::Int(0));
    Some(out)
}
