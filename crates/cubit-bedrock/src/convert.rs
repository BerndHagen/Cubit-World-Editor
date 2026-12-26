//! Entities and item stacks converted between the editions: a Bedrock
//! entity, as the stage carries it ([`crate::BEDROCK_ENTITY`]), to a Java
//! entity in the form of Java [`cubit_registry::bedrock::JAVA_VERSION`],
//! and a Java entity of that form to a new Bedrock entity, carried the same
//! way, for [`World::entity_edit`](crate::World::entity_edit) to give an id
//! of its own.
//!
//! The type is the table's ([`cubit_registry::bedrock::entity_of_java`]):
//! most types have the same id, a few another (a villager is
//! `villager_v2`), and a Java boat of a wood is a Bedrock `boat` of that
//! `Variant`. A Bedrock entity is made from the record the game stored for
//! a new one of its type, so it has the component groups (`definitions`)
//! the game gives it; a type the game makes none of on its own (a
//! projectile) is not converted to Bedrock. Both ways go:
//!
//! - where it stands, its motion and how it is turned (Bedrock stores some
//!   types above their feet; [`crate::World::entity_edit`] adds that);
//! - its name (Java's styles as Bedrock's codes, [`crate::text`]) and
//!   whether it is always shown (which Bedrock keeps and does not do), its tags, its health (Bedrock's the `Current` of its
//!   health attribute, within the type's most), its air, whether it stays
//!   (`PersistenceRequired`, Bedrock's `Persistent`);
//! - what it wears and holds: Java's `equipment` (head, chest, legs, feet,
//!   body, main hand, off hand), Bedrock's `Armor`, `Mainhand` and
//!   `Offhand`;
//! - an item on the ground: its stack, age and health.
//!
//! Item stacks go by the item table ([`cubit_registry::bedrock::item`]):
//! the item (a bed of colour 14 is Java's red bed), the count, the name,
//! the lore, the enchantments and the wear, and what else sets it apart
//! ([`crate::item_data`]: a potion's kind, a banner's patterns). Riders are the caller's: Java
//! nests them in `Passengers`, Bedrock links separate entities.
//!
//! A painting is made from nothing ([`crate::paintings`]); effects go by
//! [`crate::effects`], what fills a chest cart as it is first opened by
//! its loot table's name. An entity's look and age (a cat's coat, a sheep's wool, a horse's
//! markings, a pig's climate, a young one) go by [`crate::looks`]; its state
//! (tamed and whose, saddled, a chest and its items, a villager's
//! profession, level and trades, a slime's size) by [`crate::states`], a
//! tamed animal given to the player [`Pets::owner`] names.
//!
//! What either keeps that the other cannot hold, or that Cubit does not
//! convert, is named in `left_out`, so a paste can say so.

use cubit_nbt::{Compound, List, Tag, TagKind};
use cubit_registry::bedrock as table;

use crate::entity_edit::{BEDROCK_ENTITY, ENTITY_REFS};
use crate::item_data;
use crate::map_marks;
use crate::old_entities;
use crate::paintings::JAVA_PAINTING;
use crate::states::Owner;
use crate::text::{ITEM_NAME, LORE, PLAIN, bedrock_text};

/// Tamed animals in a conversion: the player to give them to, and how many
/// were found.
#[derive(Debug, Default, Clone, Copy)]
pub struct Pets {
    /// A player of the world converted into; `None` leaves an animal that
    /// needs an owner wild.
    pub owner: Option<Owner>,
    /// Tamed animals converted so far.
    pub tamed: usize,
}

/// The Java equipment slots and where Bedrock keeps each: a list and an index.
const EQUIPMENT: [(&str, &str, usize); 7] = [
    ("head", "Armor", 0),
    ("chest", "Armor", 1),
    ("legs", "Armor", 2),
    ("feet", "Armor", 3),
    ("body", "Armor", 4),
    ("mainhand", "Mainhand", 0),
    ("offhand", "Offhand", 0),
];

/// Bedrock fields that hold what Cubit does not convert yet, named when
/// they say more than a new entity's.
const BEDROCK_UNCONVERTED: [&str; 14] = [
    "Variant",
    "MarkVariant",
    "Color",
    "Color2",
    "IsBaby",
    "IsTamed",
    "Saddled",
    "Chested",
    "IsAngry",
    "Sheared",
    "Offers",
    "ChestItems",
    "Pose",
    "OwnerNew",
];

/// Java fields Cubit converts, carries otherwise, or leaves for the game
/// to work out again (falling, standing on the ground, a portal's
/// cooldown, being hurt).
const JAVA_HANDLED: [&str; 29] = [
    "active_effects",
    "LootTable",
    "LootTableSeed",
    "id",
    "Pos",
    "Motion",
    "Rotation",
    "UUID",
    "CustomName",
    "CustomNameVisible",
    "Tags",
    "Health",
    "Air",
    "PersistenceRequired",
    "equipment",
    "Item",
    "Age",
    "Passengers",
    "FallDistance",
    "fall_distance",
    "OnGround",
    "PortalCooldown",
    "HurtTime",
    "HurtByTimestamp",
    "DeathTime",
    "Fire",
    "Brain",
    "attributes",
    "drop_chances",
];

fn three(c: &Compound, key: &str) -> Option<[f64; 3]> {
    let list = c.get_list(key)?;
    let mut out = [0.0; 3];
    let mut items = list.iter();
    for v in &mut out {
        *v = match items.next()? {
            Tag::Float(f) => f64::from(*f),
            Tag::Double(d) => *d,
            _ => return None,
        };
    }
    Some(out)
}

fn doubles(values: [f64; 3]) -> Tag {
    Tag::List(List::from_items(values.map(Tag::Double).to_vec()).unwrap_or(List::empty(TagKind::Double)))
}

fn strings(items: &[String]) -> Tag {
    if items.is_empty() {
        return Tag::List(List::empty(TagKind::String));
    }
    Tag::List(
        List::from_items(items.iter().map(|s| Tag::String(s.as_str().into())).collect())
            .unwrap_or(List::empty(TagKind::String)),
    )
}

fn string_list(c: &Compound, key: &str) -> Vec<String> {
    c.get_list(key).into_iter().flat_map(List::iter).filter_map(Tag::as_str).map(str::to_owned).collect()
}

/// The plain text of a Java text component (since 1.21.5 NBT: a string, a
/// compound with `text` and `extra`, or a list), and whether it held more
/// than plain text (a style, a translation).
pub fn plain_text(t: &Tag) -> (String, bool) {
    match t {
        Tag::String(s) => (s.to_string_lossy().into_owned(), false),
        Tag::Compound(c) => {
            let mut text = c.get_str("text").unwrap_or_default().to_owned();
            let mut styled = c.iter().any(|(k, _)| !matches!(k.to_string_lossy().as_ref(), "text" | "extra"));
            for part in c.get_list("extra").into_iter().flat_map(List::iter) {
                let (more, s) = plain_text(part);
                text.push_str(&more);
                styled |= s;
            }
            (text, styled)
        }
        Tag::List(l) => {
            let mut text = String::new();
            let mut styled = false;
            for part in l.iter() {
                let (more, s) = plain_text(part);
                text.push_str(&more);
                styled |= s;
            }
            (text, styled)
        }
        _ => (String::new(), true),
    }
}

// ----- Item stacks

/// A Bedrock item stack as a Java stack; `None` for an empty slot or an
/// item Java has not (named in `left_out`).
pub fn java_stack(b: &Compound, left_out: &mut Vec<String>) -> Option<Compound> {
    let b = &*crate::old_items::stack(b);
    let name = b.get_str("Name").filter(|n| !n.is_empty())?;
    let count = b.get_i64("Count").unwrap_or(1);
    if count <= 0 {
        return None;
    }
    let number = b.get_i64("Damage").unwrap_or(0);
    let Some(java) = table::item(name, number).and_then(|i| i.java) else {
        left_out.push(format!("item {name}, which Java has not"));
        return None;
    };
    let mut components = Compound::new();
    let mut java = item_data::java_kind(java, number, &mut components, left_out);
    if let Some(tag) = b.get_compound("tag") {
        for (k, v) in tag.iter() {
            match (k.to_string_lossy().as_ref(), v) {
                ("display", Tag::Compound(d)) => {
                    if let Some(n) = d.get_str("Name") {
                        components.insert("minecraft:custom_name", Tag::String(n.into()));
                    }
                    let lore = string_list(d, "Lore");
                    if !lore.is_empty() {
                        components.insert("minecraft:lore", strings(&lore));
                    }
                    for (dk, _) in
                        d.iter().filter(|(dk, _)| !matches!(dk.to_string_lossy().as_ref(), "Name" | "Lore"))
                    {
                        left_out.push(format!("item display.{}", dk.to_string_lossy()));
                    }
                }
                ("ench", Tag::List(list)) => {
                    let mut levels = Compound::new();
                    for e in list.iter().filter_map(Tag::as_compound) {
                        let (Some(n), Some(lvl)) = (e.get_i64("id"), e.get_i64("lvl")) else { continue };
                        match i16::try_from(n).ok().and_then(table::enchantment) {
                            Some(en) => {
                                levels.insert(
                                    table::java_enchantment(&en).as_str(),
                                    Tag::Int(i32::try_from(lvl).unwrap_or(1)),
                                );
                            }
                            None => left_out.push(format!("enchantment number {n}")),
                        }
                    }
                    if !levels.is_empty() {
                        let key = if java == "minecraft:enchanted_book" {
                            "minecraft:stored_enchantments"
                        } else {
                            "minecraft:enchantments"
                        };
                        components.insert(key, Tag::Compound(levels));
                    }
                }
                ("Damage", d) => {
                    if let Some(n) = d.as_i64().filter(|n| *n != 0) {
                        components.insert("minecraft:damage", Tag::Int(i32::try_from(n).unwrap_or(0)));
                    }
                }
                // A shulker box's contents.
                ("Items", Tag::List(items)) => {
                    let slots: Vec<Tag> = items
                        .iter()
                        .filter_map(Tag::as_compound)
                        .filter_map(|i| {
                            let slot = i.get_i64("Slot")?;
                            let item = java_stack(i, left_out)?;
                            let mut c = Compound::new();
                            c.insert("slot", Tag::Int(i32::try_from(slot).ok()?));
                            c.insert("item", Tag::Compound(item));
                            Some(Tag::Compound(c))
                        })
                        .collect();
                    if let Ok(l) = List::from_items(slots) {
                        components.insert("minecraft:container", Tag::List(l));
                    }
                }
                // A book's pages, and a signed one's title, author and generation.
                ("pages", Tag::List(pages)) => {
                    let texts: Vec<String> = pages
                        .iter()
                        .filter_map(Tag::as_compound)
                        .map(|p| p.get_str("text").unwrap_or_default().to_owned())
                        .collect();
                    let raw = |t: Tag| {
                        let mut c = Compound::new();
                        c.insert("raw", t);
                        Tag::Compound(c)
                    };
                    let pages = |texts: &[String]| {
                        Tag::List(
                            List::from_items(
                                texts.iter().map(|t| raw(Tag::String(t.as_str().into()))).collect(),
                            )
                            .unwrap_or(List::empty(TagKind::Compound)),
                        )
                    };
                    if java == "minecraft:written_book" {
                        let mut book = Compound::new();
                        book.insert("pages", pages(&texts));
                        book.insert(
                            "title",
                            raw(Tag::String(tag.get_str("title").unwrap_or_default().into())),
                        );
                        book.insert("author", Tag::String(tag.get_str("author").unwrap_or_default().into()));
                        book.insert(
                            "generation",
                            Tag::Int(i32::try_from(tag.get_i64("generation").unwrap_or(0)).unwrap_or(0)),
                        );
                        book.insert("resolved", Tag::Byte(1));
                        components.insert("minecraft:written_book_content", Tag::Compound(book));
                    } else {
                        let mut book = Compound::new();
                        book.insert("pages", pages(&texts));
                        components.insert("minecraft:writable_book_content", Tag::Compound(book));
                    }
                }
                // Which map it shows, by Bedrock's id: whoever brings the item into a world numbers it.
                ("map_uuid", Tag::Long(id)) => {
                    components.insert("minecraft:map_id", Tag::Long(*id));
                }
                // Of a map: whether players are drawn on it, and what the game does as it is first held.
                (other, _) if other.starts_with("map_") => {}
                ("title" | "author" | "generation" | "xuid" | "id", _) if tag.contains_key("pages") => {}
                (other, _) if item_data::java_component(&mut java, other, tag, &mut components, left_out) => {
                }
                (other, _) => left_out.push(format!("item tag {other}")),
            }
        }
    }
    let mut out = Compound::new();
    out.insert("id", Tag::String(java.into()));
    out.insert("count", Tag::Int(i32::try_from(count).unwrap_or(1)));
    if !components.is_empty() {
        out.insert("components", Tag::Compound(components));
    }
    Some(out)
}

/// How far apart the Bedrock ids of Java's maps are: a map takes one for
/// each of its five scales.
pub const MAP_IDS: i64 = 5;

/// A Java stack (of the form of Java 26.4.1) as a Bedrock stack, the item a
/// new stack of it as the game stores one; `None` for an item Bedrock has
/// not (named in `left_out`).
pub fn bedrock_stack(j: &Compound, left_out: &mut Vec<String>) -> Option<Compound> {
    let id = j.get_str("id")?;
    if id == "minecraft:air" {
        return None;
    }
    let Some(item) = table::item_of_shown(item_data::plain_item(id)) else {
        left_out.push(format!("item {id}, which Bedrock has not"));
        return None;
    };
    let Ok(Tag::Compound(mut out)) = cubit_nbt::snbt::parse(item.stack) else { return None };
    let count = j.get_i64("count").or_else(|| j.get_i64("Count")).unwrap_or(1).clamp(1, 127);
    crate::players::put_sorted(&mut out, "Count", Tag::Byte(i8::try_from(count).unwrap_or(1)));
    let mut tag = Compound::new();
    let mut display = Compound::new();
    let mut damage = None;
    if let Some(components) = j.get_compound("components") {
        for (k, v) in components.iter() {
            match k.to_string_lossy().as_ref() {
                "minecraft:custom_name" => {
                    let (text, lost) = bedrock_text(v, ITEM_NAME);
                    if lost {
                        left_out.push("the style of an item's name".to_owned());
                    }
                    crate::players::put_sorted(&mut display, "Name", Tag::String(text.as_str().into()));
                }
                "minecraft:lore" => {
                    let lines: Vec<(String, bool)> = match v {
                        Tag::List(l) => l.iter().map(|t| bedrock_text(t, LORE)).collect(),
                        _ => Vec::new(),
                    };
                    if lines.iter().any(|(_, lost)| *lost) {
                        left_out.push("the style of an item's lore".to_owned());
                    }
                    let lines: Vec<String> = lines.into_iter().map(|(text, _)| text).collect();
                    if !lines.is_empty() {
                        crate::players::put_sorted(&mut display, "Lore", strings(&lines));
                    }
                }
                "minecraft:enchantments" | "minecraft:stored_enchantments" => {
                    let levels = match v {
                        Tag::Compound(c) => c.get_compound("levels").unwrap_or(c).clone(),
                        _ => Compound::new(),
                    };
                    let mut list = Vec::new();
                    for (name, lvl) in levels.iter() {
                        let name = name.to_string_lossy();
                        match table::enchantment_of_java(&name) {
                            Some(e) => {
                                let mut x = Compound::new();
                                x.insert("id", Tag::Short(e.number));
                                x.insert(
                                    "lvl",
                                    Tag::Short(i16::try_from(lvl.as_i64().unwrap_or(1)).unwrap_or(1)),
                                );
                                list.push(Tag::Compound(x));
                            }
                            None => left_out.push(format!("enchantment {name}, which Bedrock has not")),
                        }
                    }
                    if !list.is_empty()
                        && let Ok(l) = List::from_items(list)
                    {
                        tag.insert("ench", Tag::List(l));
                    }
                }
                "minecraft:damage" => {
                    if let Some(n) = v.as_i64() {
                        tag.insert("Damage", Tag::Int(i32::try_from(n).unwrap_or(0)));
                    }
                }
                // A shulker box's contents.
                "minecraft:container" => {
                    let items: Vec<Tag> = match v {
                        Tag::List(l) => l
                            .iter()
                            .filter_map(Tag::as_compound)
                            .filter_map(|c| {
                                let mut stack = bedrock_stack(c.get_compound("item")?, left_out)?;
                                crate::players::put_sorted(
                                    &mut stack,
                                    "Slot",
                                    Tag::Byte(i8::try_from(c.get_i64("slot")?).ok()?),
                                );
                                Some(Tag::Compound(stack))
                            })
                            .collect(),
                        _ => Vec::new(),
                    };
                    if let Ok(l) = List::from_items(items) {
                        tag.insert("Items", Tag::List(l));
                    }
                }
                // A book's pages (each its raw text), and a signed one's title, author and generation.
                "minecraft:writable_book_content" | "minecraft:written_book_content" => {
                    let Tag::Compound(book) = v else { continue };
                    let raw = |t: &Tag| match t {
                        Tag::Compound(c) if c.contains_key("raw") => c.get("raw").cloned(),
                        other => Some(other.clone()),
                    };
                    let mut styled = false;
                    let pages: Vec<Tag> = book
                        .get_list("pages")
                        .into_iter()
                        .flat_map(List::iter)
                        .filter_map(raw)
                        .map(|t| {
                            let (text, lost) = bedrock_text(&t, PLAIN);
                            styled |= lost;
                            let mut page = Compound::new();
                            page.insert("photoname", Tag::String("".into()));
                            page.insert("text", Tag::String(text.as_str().into()));
                            Tag::Compound(page)
                        })
                        .collect();
                    if styled {
                        left_out.push("the style of a book's text".to_owned());
                    }
                    if let Ok(l) = List::from_items(pages) {
                        tag.insert("pages", Tag::List(l));
                    }
                    if k.to_string_lossy() == "minecraft:written_book_content" {
                        let title =
                            book.get("title").and_then(raw).map(|t| plain_text(&t).0).unwrap_or_default();
                        tag.insert("title", Tag::String(title.as_str().into()));
                        tag.insert("author", Tag::String(book.get_str("author").unwrap_or_default().into()));
                        tag.insert(
                            "generation",
                            Tag::Int(i32::try_from(book.get_i64("generation").unwrap_or(0)).unwrap_or(0)),
                        );
                    }
                }
                // Which map it shows, as an id [`MAP_IDS`] apart: whoever brings the item into a world settles it.
                "minecraft:map_id" => {
                    if let Some(n) = v.as_i64() {
                        tag.insert("map_display_players", Tag::Byte(1));
                        tag.insert("map_uuid", Tag::Long(n * MAP_IDS + 1));
                    }
                }
                // What it marks, which Bedrock keeps with the map.
                "minecraft:map_decorations" => _ = tag.insert(map_marks::MARKS, v.clone()),
                "minecraft:item_name" if map_marks::is_kind_name(id, v) => {}
                other => {
                    let key = other.strip_prefix("minecraft:").unwrap_or(other);
                    if !item_data::bedrock_component(id, key, v, &mut tag, &mut damage, left_out) {
                        left_out.push(format!("item component {other}"));
                    }
                }
            }
        }
    }
    let name = j.get_compound("components").and_then(|c| c.get("minecraft:item_name"));
    if let Some(n) = damage.or_else(|| map_marks::number(id, name)) {
        crate::players::put_sorted(&mut out, "Damage", Tag::Short(n));
    }
    if !display.is_empty() {
        tag.insert("display", Tag::Compound(display));
    }
    if !tag.is_empty() {
        // In the order of their names, as the game writes them.
        let mut sorted = Compound::new();
        let mut keys: Vec<String> = tag.iter().map(|(k, _)| k.to_string_lossy().into_owned()).collect();
        keys.sort();
        for k in keys {
            if let Some(v) = tag.get(&k) {
                sorted.insert(k.as_str(), v.clone());
            }
        }
        crate::players::put_sorted(&mut out, "tag", Tag::Compound(sorted));
    }
    Some(out)
}

// ----- Entities

fn health_attribute(c: &Compound) -> Option<&Compound> {
    c.get_list("Attributes")?
        .iter()
        .filter_map(Tag::as_compound)
        .find(|a| a.get_str("Name") == Some("minecraft:health"))
}

/// A carried Bedrock entity ([`BEDROCK_ENTITY`]) as a Java entity of the
/// form of Java 26.4.1, its riders left to the caller; `None` for a type
/// Java has not (named in `left_out`).
pub fn java_entity(wrapper: &Compound, left_out: &mut Vec<String>) -> Option<Compound> {
    java_entity_for(wrapper, &mut Pets::default(), left_out)
}

/// [`java_entity`], a tamed one given to the Java player `pets` names.
pub fn java_entity_for(wrapper: &Compound, pets: &mut Pets, left_out: &mut Vec<String>) -> Option<Compound> {
    let b = &*old_entities::named(wrapper.get_compound("bedrock")?);
    let identifier = b.get_str("identifier").unwrap_or_default();
    let Some(java) = table::entity_of_bedrock(identifier, b.get_i64("Variant")).and_then(|t| t.java) else {
        left_out.push(format!("entity {identifier}, which Java has not"));
        return None;
    };
    let mut j = Compound::new();
    j.insert("id", Tag::String(java.into()));
    for key in ["Pos", "Motion", "Rotation", "UUID"] {
        if let Some(v) = wrapper.get(key) {
            j.insert(key, v.clone());
        }
    }
    if java == JAVA_PAINTING && !crate::paintings::to_java(b, &mut j, three(wrapper, "Pos")?, left_out) {
        return None;
    }
    if let Some(name) = b.get_str("CustomName") {
        j.insert("CustomName", Tag::String(name.into()));
    }
    if let Some(v) = b.get_i64("CustomNameVisible") {
        j.insert("CustomNameVisible", Tag::Byte(i8::from(v != 0)));
    }
    let tags = string_list(b, "Tags");
    if !tags.is_empty() {
        j.insert("Tags", strings(&tags));
    }
    if identifier == "minecraft:item" {
        // An item without a stack Java has is not converted.
        let stack = b.get_compound("Item").and_then(|s| java_stack(s, left_out))?;
        j.insert("Item", Tag::Compound(stack));
        if let Some(age) = b.get_i64("Age") {
            j.insert("Age", Tag::Short(i16::try_from(age).unwrap_or(0)));
        }
        if let Some(h) = b.get_i64("Health") {
            j.insert("Health", Tag::Short(i16::try_from(h).unwrap_or(5)));
        }
    } else if let Some(h) = health_attribute(b) {
        let current = h.get("Current").or_else(|| h.get("Base")).and_then(|t| match t {
            Tag::Float(f) => Some(*f),
            _ => None,
        });
        if let Some(f) = current {
            j.insert("Health", Tag::Float(f));
        }
    }
    if let Some(air) = b.get_i64("Air") {
        j.insert("Air", Tag::Short(i16::try_from(air).unwrap_or(300)));
    }
    if b.get_i64("Persistent") == Some(1) && health_attribute(b).is_some() {
        j.insert("PersistenceRequired", Tag::Byte(1));
    }
    if java == "minecraft:command_block_minecart" {
        let command = b.get_str("Command").unwrap_or_default();
        if !command.is_empty() {
            left_out.push("a command block's command, kept as written for Bedrock".to_owned());
        }
        j.insert("Command", Tag::String(command.into()));
    }
    crate::effects::to_java(b, &mut j, left_out);
    crate::loot::to_java(b, &mut j);
    let mut equipment = Compound::new();
    for (slot, list, index) in EQUIPMENT {
        if let Some(stack) = b
            .get_list(list)
            .and_then(|l| l.items().get(index))
            .and_then(Tag::as_compound)
            .and_then(|s| java_stack(s, left_out))
        {
            equipment.insert(slot, Tag::Compound(stack));
        }
    }
    let (stated, tamed) = crate::states::to_java(java, b, &mut j, &mut equipment, pets.owner, left_out);
    pets.tamed += tamed;
    if !equipment.is_empty() {
        j.insert("equipment", Tag::Compound(equipment));
    }
    let mut looked = crate::looks::to_java(java, b, &mut j, left_out);
    looked.extend(stated);
    let fresh = table::entity_of_bedrock(identifier, b.get_i64("Variant"))
        .and_then(|t| t.record)
        .and_then(|r| cubit_nbt::snbt::parse(r).ok());
    let fresh = fresh.as_ref().and_then(Tag::as_compound);
    for key in BEDROCK_UNCONVERTED {
        if looked.contains(&key) {
            continue;
        }
        let Some(v) = b.get(key) else { continue };
        // A boat's wood is its type; an owner of none, or what a new one has, says nothing.
        if (key == "Variant"
            && table::entity_of_bedrock(identifier, b.get_i64("Variant"))
                .is_some_and(|t| t.variant.is_some()))
            || (key == "OwnerNew" && v.as_i64() == Some(-1))
            || fresh.and_then(|f| f.get(key)).map_or_else(|| says_nothing(v), |f| f == v)
        {
            continue;
        }
        left_out.push(format!("{java} {key}"));
    }
    Some(j)
}

/// A Java entity of the form of Java 26.4.1, its `Passengers` left to the
/// caller, as a new Bedrock entity carried for the stage
/// ([`BEDROCK_ENTITY`]), made from the record the game stores for a new
/// one of its type; `None` for a type Bedrock has not or one the game
/// makes none of on its own (named in `left_out`).
pub fn bedrock_entity(j: &Compound, left_out: &mut Vec<String>) -> Option<Compound> {
    bedrock_entity_for(j, &mut Pets::default(), left_out)
}

/// [`bedrock_entity`], a tamed one given to the Bedrock player `pets` names.
pub fn bedrock_entity_for(j: &Compound, pets: &mut Pets, left_out: &mut Vec<String>) -> Option<Compound> {
    let id = j.get_str("id").unwrap_or_default();
    let Some(t) = table::entity_of_java(id).filter(|t| t.bedrock.is_some()) else {
        left_out.push(format!("entity {id}, which Bedrock has not"));
        return None;
    };
    if id == JAVA_PAINTING {
        let (mut b, rotation) = crate::paintings::to_bedrock(j, left_out)?;
        crate::players::put_sorted(&mut b, "Tags", strings(&string_list(j, "Tags")));
        let mut w = carried(j, b, left_out)?;
        w.insert("Rotation", rotation);
        return Some(w);
    }
    // A young one from the game's new young one of the type, where it has young.
    // A villager of its profession and a slime of its size from the game's own; a young one from its young one.
    let template = crate::states::template(id, j).or(if crate::looks::java_is_young(id, j) {
        t.young.or(t.record)
    } else {
        t.record
    });
    let Some(Ok(Tag::Compound(mut b))) = template.map(cubit_nbt::snbt::parse) else {
        left_out.push(format!("entity {id}, which Bedrock makes only as it flies or happens"));
        return None;
    };
    // What belongs to the one the game made: its id, place, target and fire.
    for key in ["UniqueID", "Pos", "Rotation", "Motion", "internalComponents", "HurtTime", "TargetID"] {
        b.remove(key);
    }
    // A trader keeps the game's trades for what Java's do not say (the tiers above a villager's).
    if !matches!(id, "minecraft:villager" | "minecraft:wandering_trader") {
        b.remove("Offers");
    }
    for key in ["LeasherID", "OwnerNew"] {
        if b.contains_key(key) {
            b.insert(key, Tag::Long(-1));
        }
    }
    // Its state before its health, which a tamed one's attributes would otherwise reset.
    pets.tamed += crate::states::to_bedrock(id, j, &mut b, pets.owner, left_out);
    if let Some(v) = t.variant {
        crate::players::put_sorted(&mut b, "Variant", Tag::Int(v));
    }
    let mut handled_name = false;
    if let Some(name) = j.get("CustomName") {
        let (text, lost) = bedrock_text(name, PLAIN);
        if lost {
            left_out.push(format!("{id} CustomName's style"));
        }
        crate::players::put_sorted(&mut b, "CustomName", Tag::String(text.as_str().into()));
        handled_name = true;
    }
    if let Some(v) = j.get_i64("CustomNameVisible") {
        // Bedrock keeps it, and yet shows a mob's or stand's name only to who points at it.
        if v != 0 && j.contains_key("CustomName") {
            left_out.push(format!("{id} name seen from afar"));
        }
        crate::players::put_sorted(&mut b, "CustomNameVisible", Tag::Byte(i8::from(v != 0)));
    } else if handled_name {
        crate::players::put_sorted(&mut b, "CustomNameVisible", Tag::Byte(0));
    }
    crate::players::put_sorted(&mut b, "Tags", strings(&string_list(j, "Tags")));
    if id == "minecraft:item" {
        // An item without a stack Bedrock has is not converted.
        let stack = j.get_compound("Item").and_then(|s| bedrock_stack(s, left_out))?;
        b.insert("Item", Tag::Compound(stack));
        if let Some(age) = j.get_i64("Age") {
            b.insert("Age", Tag::Short(i16::try_from(age).unwrap_or(0)));
        }
        if let Some(h) = j.get_i64("Health") {
            b.insert("Health", Tag::Short(i16::try_from(h).unwrap_or(5)));
        }
    } else if let Some(health) = j.get("Health").and_then(|t| match t {
        Tag::Float(f) => Some(*f),
        _ => None,
    }) && let Some(Tag::List(list)) = b.get_mut("Attributes")
        && let Some(i) = list
            .iter()
            .position(|a| a.as_compound().and_then(|a| a.get_str("Name")) == Some("minecraft:health"))
        && let Some(mut item) = list.get_mut(i)
        && let Some(a) = item.as_compound_mut()
    {
        let most = match a.get("DefaultMax") {
            Some(Tag::Float(f)) => *f,
            _ => f32::MAX,
        };
        if health > most {
            left_out.push(format!("{id} health above Bedrock's {most}"));
        }
        crate::players::put_sorted(a, "Current", Tag::Float(health.min(most)));
    }
    if let Some(air) = j.get_i64("Air")
        && b.contains_key("Air")
    {
        b.insert("Air", Tag::Short(i16::try_from(air).unwrap_or(300)));
    }
    if b.contains_key("Persistent") {
        b.insert("Persistent", Tag::Byte(i8::from(j.get_i64("PersistenceRequired") == Some(1))));
    }
    if let Some(equipment) = j.get_compound("equipment") {
        for (slot, stack) in equipment.iter() {
            let slot = slot.to_string_lossy();
            // A saddle is the entity's state (crate::states).
            if slot == "saddle" {
                continue;
            }
            let Some((_, list, index)) = EQUIPMENT.iter().find(|(s, ..)| *s == slot) else {
                left_out.push(format!("{id} equipment {slot}"));
                continue;
            };
            let Some(stack) = stack.as_compound().and_then(|s| bedrock_stack(s, left_out)) else { continue };
            if let Some(Tag::List(l)) = b.get_mut(list)
                && let Some(mut item) = l.get_mut(*index)
            {
                let _ = item.set(Tag::Compound(stack));
            } else {
                left_out.push(format!("{id} equipment {slot}"));
            }
        }
    }
    if j.get_i64("Fire").is_some_and(|f| f > 0) {
        left_out.push(format!("{id} Fire"));
    }
    let commands = id == "minecraft:command_block_minecart";
    if commands {
        let command =
            crate::block_entities::command_to_bedrock(j.get_str("Command").unwrap_or_default(), left_out);
        b.insert("Command", Tag::String(command.as_str().into()));
    }
    crate::looks::to_bedrock(id, j, &mut b, left_out);
    crate::effects::to_bedrock(j, &mut b, left_out);
    crate::loot::to_bedrock(j, &mut b, left_out);
    let mut look = crate::looks::java_keys(id);
    look.extend(crate::states::java_keys(id));
    // A collar says something only on a tamed one (one with an owner).
    let untamed = !j.contains_key("Owner");
    // A field is named only where it says something: not nothing, no, or none.
    for (k, v) in j.iter() {
        let k = k.to_string_lossy();
        if !JAVA_HANDLED.contains(&k.as_ref())
            && !look.contains(&k.as_ref())
            && !(k == "CollarColor" && untamed)
            && !(commands
                && matches!(
                    k.as_ref(),
                    "Command"
                        | "LastOutput"
                        | "TrackOutput"
                        | "SuccessCount"
                        | "UpdateLastExecution"
                        | "LastExecution"
                ))
            && !(k == "Invisible" && id == "minecraft:armor_stand")
            && !says_nothing(v)
        {
            left_out.push(format!("{id} {k}"));
        }
    }
    carried(j, b, left_out)
}

/// The Bedrock record `b` of the Java entity `j`, carried for the stage
/// where that one stands; `None` where it does not say.
fn carried(j: &Compound, b: Compound, left_out: &mut Vec<String>) -> Option<Compound> {
    let Some(pos) = three(j, "Pos") else {
        left_out.push(format!("entity {} without a position", j.get_str("id").unwrap_or_default()));
        return None;
    };
    let mut w = Compound::new();
    w.insert("id", Tag::String(BEDROCK_ENTITY.into()));
    w.insert("Pos", doubles(pos));
    if let Some(m) = three(j, "Motion") {
        w.insert("Motion", doubles(m));
    }
    if let Some(r) = j.get("Rotation") {
        w.insert("Rotation", r.clone());
    }
    w.insert("UUID", j.get("UUID").cloned().unwrap_or(Tag::IntArray(vec![0, 0, 0, 0])));
    // Its owner, a player, named among its references as a copy names them, so saving keeps it.
    if let Some(owner) = b.get_i64("OwnerNew").filter(|o| *o != -1) {
        let mut refs = Compound::new();
        refs.insert("OwnerNew", Tag::IntArray(crate::entity_edit::uuid_of_unique_id(owner).to_vec()));
        w.insert(ENTITY_REFS, Tag::Compound(refs));
    }
    w.insert("bedrock", Tag::Compound(b));
    Some(w)
}

/// Whether a value says nothing: zero, false, empty.
fn says_nothing(v: &Tag) -> bool {
    match v {
        Tag::Float(f) => *f == 0.0,
        Tag::Double(d) => *d == 0.0,
        Tag::String(s) => s.to_string_lossy().is_empty(),
        Tag::List(l) => l.is_empty(),
        Tag::Compound(c) => c.is_empty() || c.iter().all(|(_, v)| says_nothing(v)),
        t => t.as_i64() == Some(0),
    }
}

/// A carried entity's riders, by UUID, in its `LinksTag`'s order.
pub fn rider_uuids(wrapper: &Compound) -> Vec<Vec<i32>> {
    wrapper
        .get_compound(ENTITY_REFS)
        .and_then(|r| r.get_list("Links"))
        .into_iter()
        .flat_map(List::iter)
        .filter_map(|t| match t {
            Tag::IntArray(u) => Some(u.clone()),
            _ => None,
        })
        .collect()
}

/// The groups a carried Bedrock entity has (its `+` definitions).
fn active_groups(b: &Compound) -> Vec<&str> {
    b.get_list("definitions")
        .into_iter()
        .flat_map(List::iter)
        .filter_map(Tag::as_str)
        .filter_map(|d| d.strip_prefix('+'))
        .collect()
}

/// The riders of the carried `vehicle` the game would not seat on it, as
/// its definitions and theirs say: past its seats, or of no family that
/// may sit (a grown zombie on a pig, which seats only a baby zombie).
pub fn unseated(vehicle: &Compound, riders: &[&Compound]) -> Vec<String> {
    let identifier_of = |w: &Compound| {
        w.get_compound("bedrock").and_then(old_entities::identifier).unwrap_or_default().into_owned()
    };
    let Some(v) = vehicle.get_compound("bedrock") else { return Vec::new() };
    let vehicle_id = identifier_of(vehicle);
    let seats = table::entity_seats(&vehicle_id, &active_groups(v));
    riders
        .iter()
        .enumerate()
        .filter_map(|(n, r)| {
            let rider_id = identifier_of(r);
            let fits = seats.is_some_and(|(count, families)| {
                let theirs = r
                    .get_compound("bedrock")
                    .map(|b| table::entity_families(&rider_id, &active_groups(b)))
                    .unwrap_or_default();
                u32::try_from(n).is_ok_and(|n| n < count)
                    && (families.is_empty() || families.iter().any(|f| theirs.contains(f)))
            });
            (!fits).then(|| format!("{rider_id}'s seat on {vehicle_id}, which Bedrock does not give (the rider stands beside it)"))
        })
        .collect()
}

/// Makes the carried entity `vehicle` carry `riders` (their UUIDs), as a
/// Bedrock vehicle names its riders in `LinksTag`.
pub fn set_riders(vehicle: &mut Compound, riders: &[Vec<i32>]) {
    if riders.is_empty() {
        return;
    }
    let links: Vec<Tag> = riders
        .iter()
        .enumerate()
        .map(|(n, _)| {
            let mut l = Compound::new();
            l.insert("entityID", Tag::Long(-1));
            l.insert("linkID", Tag::Int(i32::try_from(n).unwrap_or(0)));
            Tag::Compound(l)
        })
        .collect();
    let uuids: Vec<Tag> = riders.iter().map(|u| Tag::IntArray(u.clone())).collect();
    if let Some(Tag::Compound(b)) = vehicle.get_mut("bedrock")
        && let Ok(l) = List::from_items(links)
    {
        crate::players::put_sorted(b, "LinksTag", Tag::List(l));
    }
    let mut refs = vehicle.get_compound(ENTITY_REFS).cloned().unwrap_or_default();
    if let Ok(l) = List::from_items(uuids) {
        refs.insert("Links", Tag::List(l));
    }
    vehicle.insert(ENTITY_REFS, Tag::Compound(refs));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snbt(s: &str) -> Compound {
        match cubit_nbt::snbt::parse(s).unwrap() {
            Tag::Compound(c) => c,
            _ => unreachable!(),
        }
    }

    fn show(c: &Compound) -> String {
        cubit_nbt::snbt::to_snbt(&Tag::Compound(c.clone()))
    }

    #[test]
    fn stacks_go_both_ways_with_their_name_lore_enchantments_and_wear() {
        let mut lost = Vec::new();
        let java = snbt(
            r#"{id: "minecraft:diamond_sword", count: 1, components: {"minecraft:custom_name": {text: "Blade", color: "red"}, "minecraft:lore": ["One", "Two"], "minecraft:enchantments": {"minecraft:sharpness": 4, "minecraft:vanishing_curse": 1}, "minecraft:damage": 12}}"#,
        );
        let b = bedrock_stack(&java, &mut lost).unwrap();
        assert_eq!(
            show(&b),
            r#"{Count: 1b, Damage: 0s, Name: "minecraft:diamond_sword", WasPickedUp: 0b, tag: {Damage: 12, display: {Lore: ["One", "Two"], Name: "§r§c§oBlade"}, ench: [{id: 9s, lvl: 4s}, {id: 28s, lvl: 1s}]}}"#
        );
        assert!(lost.is_empty(), "{lost:?}");
        let mut lost = Vec::new();
        let back = java_stack(&b, &mut lost).unwrap();
        assert!(lost.is_empty(), "{lost:?}");
        assert_eq!(
            show(&back),
            r#"{id: "minecraft:diamond_sword", count: 1, components: {"minecraft:damage": 12, "minecraft:custom_name": "§r§c§oBlade", "minecraft:lore": ["One", "Two"], "minecraft:enchantments": {"minecraft:sharpness": 4, "minecraft:vanishing_curse": 1}}}"#
        );
        // A bed's colour is its item; a block item gets the game's block state.
        let bed = bedrock_stack(&snbt(r#"{id: "minecraft:red_bed", count: 1}"#), &mut lost).unwrap();
        assert_eq!(show(&bed), r#"{Count: 1b, Damage: 14s, Name: "minecraft:bed", WasPickedUp: 0b}"#);
        let log = bedrock_stack(&snbt(r#"{id: "minecraft:oak_log", count: 64}"#), &mut lost).unwrap();
        assert!(show(&log).starts_with(r#"{Block: {name: "minecraft:oak_log""#), "{}", show(&log));
        assert_eq!(java_stack(&bed, &mut lost).unwrap().get_str("id"), Some("minecraft:red_bed"));
        let mut lost = Vec::new();
        assert!(bedrock_stack(&snbt(r#"{id: "minecraft:debug_stick", count: 1}"#), &mut lost).is_none());
        assert_eq!(lost, ["item minecraft:debug_stick, which Bedrock has not"]);
    }

    #[test]
    fn a_java_mob_becomes_a_new_bedrock_one_and_back() {
        let mut lost = Vec::new();
        let java = snbt(
            r#"{id: "minecraft:zombie", Pos: [10.5d, 64.0d, -3.25d], Motion: [0.0d, 0.0d, 0.0d], Rotation: [90.0f, 0.0f], UUID: [I; 1, 2, 3, 4], CustomName: "Bob", CustomNameVisible: 1b, Tags: ["a", "b"], Health: 7.5f, PersistenceRequired: 1b, equipment: {head: {id: "minecraft:iron_helmet", count: 1}, mainhand: {id: "minecraft:iron_sword", count: 1}}, IsBaby: 1b, AbsorptionAmount: 0.0f, LeftHanded: 0b}"#,
        );
        let w = bedrock_entity(&java, &mut lost).unwrap();
        assert_eq!(w.get_str("id"), Some(BEDROCK_ENTITY));
        let b = w.get_compound("bedrock").unwrap();
        assert_eq!(b.get_str("identifier"), Some("minecraft:zombie"));
        assert_eq!(b.get_str("CustomName"), Some("Bob"));
        assert_eq!(b.get_i64("Persistent"), Some(1));
        assert!(b.get("UniqueID").is_none() && b.get("Pos").is_none(), "the made one's id and place go");
        assert!(show(b).contains(r#"Current: 7.5f"#), "{}", show(b));
        assert!(
            show(b).contains(r#"Armor: [{Count: 1b, Damage: 0s, Name: "minecraft:iron_helmet""#),
            "{}",
            show(b)
        );
        assert!(
            show(b).contains(r#"Mainhand: [{Count: 1b, Damage: 0s, Name: "minecraft:iron_sword""#),
            "{}",
            show(b)
        );
        assert_eq!(lost, ["minecraft:zombie name seen from afar"]);
        assert_eq!(b.get_i64("IsBaby"), Some(1), "a young zombie is the game's young one");
        assert!(show(b).contains(r#""+minecraft:zombie_baby""#), "{}", show(b));
        let mut lost = Vec::new();
        let back = java_entity(&w, &mut lost).unwrap();
        assert_eq!(back.get_str("id"), Some("minecraft:zombie"));
        assert_eq!(back.get_str("CustomName"), Some("Bob"));
        assert!(show(&back).contains(r#"Health: 7.5f"#), "{}", show(&back));
        assert!(show(&back).contains(r#"equipment: {head: {id: "minecraft:iron_helmet", count: 1}, mainhand: {id: "minecraft:iron_sword", count: 1}}"#), "{}", show(&back));
        assert_eq!(back.get_i64("IsBaby"), Some(1));
    }

    fn tag(t: &Tag) -> String {
        cubit_nbt::snbt::to_snbt(t)
    }

    fn defs_of(b: &Compound) -> String {
        cubit_nbt::snbt::to_snbt(b.get("definitions").unwrap())
    }

    /// A Java entity converted to Bedrock and back, with what each named.
    fn there_and_back(java: &str) -> (Compound, Compound) {
        let mut lost = Vec::new();
        let w = bedrock_entity(&snbt(java), &mut lost).unwrap();
        assert!(lost.is_empty(), "{java}: {lost:?}");
        let back = java_entity(&w, &mut lost).unwrap();
        assert!(lost.is_empty(), "{java} back: {lost:?}");
        (w.get_compound("bedrock").unwrap().clone(), back)
    }

    #[test]
    fn looks_and_ages_go_both_ways() {
        let (b, back) = there_and_back(
            r#"{id: "minecraft:cat", Pos: [0.0d, 64.0d, 0.0d], variant: "minecraft:all_black", sound_variant: "minecraft:royal", CollarColor: 14b, Age: -12000}"#,
        );
        let defs = defs_of(&b);
        assert!(
            defs.contains(r#""+minecraft:cat_black""#) && defs.contains(r#""+minecraft:cat_baby""#),
            "{defs}"
        );
        assert!(!defs.contains("siamese"), "the new one's coat goes: {defs}");
        assert_eq!(
            (b.get_i64("Variant"), b.get_i64("IsBaby"), b.get_i64("Age")),
            (Some(9), Some(1), Some(-12000))
        );
        assert!(show(&b).contains(r#""minecraft:sound_variant": "royal""#), "{}", show(&b));
        assert_eq!(back.get_str("variant"), Some("minecraft:all_black"));
        assert_eq!(back.get_str("sound_variant"), Some("minecraft:royal"));
        assert_eq!(back.get_i64("Age"), Some(-12000));

        let (b, back) = there_and_back(r#"{id: "minecraft:horse", Pos: [0.0d, 64.0d, 0.0d], Variant: 513}"#);
        assert_eq!((b.get_i64("Variant"), b.get_i64("MarkVariant")), (Some(1), Some(2)));
        assert!(defs_of(&b).contains("+minecraft:markings_white_fields"));
        assert_eq!(back.get_i64("Variant"), Some(513));

        // Kob, orange, white pattern; and a large one with every byte set.
        for v in [65536, 1 | 3 << 8 | 14 << 16 | 4 << 24] {
            let (b, back) = there_and_back(&format!(
                r#"{{id: "minecraft:tropical_fish", Pos: [0.0d, 64.0d, 0.0d], Variant: {v}}}"#
            ));
            assert_eq!(back.get_i64("Variant"), Some(v), "{}", show(&b));
            assert!(!defs_of(&b).contains("pattern_cyan"), "{}", show(&b));
        }

        // Lime wool no group sets: stored over the group the new one has, as on a sheep the game dyed.
        let (b, back) = there_and_back(r#"{id: "minecraft:sheep", Pos: [0.0d, 64.0d, 0.0d], Color: 5b}"#);
        assert_eq!(b.get_i64("Color"), Some(5));
        assert!(defs_of(&b).contains("+minecraft:sheep_white"), "{}", defs_of(&b));
        assert_eq!(back.get_i64("Color"), Some(5));
        // A young one too keeps the colour group the new young one has.
        let (b, back) =
            there_and_back(r#"{id: "minecraft:sheep", Pos: [0.0d, 64.0d, 0.0d], Color: 5b, Age: -24000}"#);
        assert_eq!((b.get_i64("Color"), b.get_i64("IsBaby")), (Some(5), Some(1)));
        assert_eq!(
            defs_of(&b).matches("+minecraft:sheep_").count(),
            3,
            "baby, dyeable and one colour: {}",
            defs_of(&b)
        );
        assert_eq!(back.get_i64("Color"), Some(5));
        let (b, _) = there_and_back(r#"{id: "minecraft:sheep", Pos: [0.0d, 64.0d, 0.0d], Color: 0b}"#);
        assert_eq!(b.get("Color"), None, "white, 0, is not stored, as the game does");

        let (b, back) = there_and_back(
            r#"{id: "minecraft:pig", Pos: [0.0d, 64.0d, 0.0d], variant: "minecraft:warm", sound_variant: "minecraft:classic"}"#,
        );
        assert!(
            show(&b).contains(
                r#"properties: {"minecraft:climate_variant": "warm", "minecraft:sound_variant": "default"}"#
            ),
            "{}",
            show(&b)
        );
        assert_eq!(
            (back.get_str("variant"), back.get_str("sound_variant")),
            (Some("minecraft:warm"), Some("minecraft:classic"))
        );

        let (b, back) =
            there_and_back(r#"{id: "minecraft:salmon", Pos: [0.0d, 64.0d, 0.0d], type: "large"}"#);
        assert!(defs_of(&b).contains("+scale_large") && !show(&b).contains("scale_normal"));
        assert_eq!(back.get_str("type"), Some("large"));

        let (b, back) = there_and_back(r#"{id: "minecraft:axolotl", Pos: [0.0d, 64.0d, 0.0d], Variant: 1}"#);
        assert_eq!(b.get_i64("Variant"), Some(3), "Java's wild is Bedrock's 3");
        assert_eq!(back.get_i64("Variant"), Some(1));

        let (b, back) = there_and_back(
            r#"{id: "minecraft:panda", Pos: [0.0d, 64.0d, 0.0d], MainGene: "weak", HiddenGene: "weak"}"#,
        );
        assert_eq!(b.get_i64("Variant"), Some(5));
        assert!(show(&b).contains("GeneArray: [{HiddenAllele: 4, MainAllele: 4}]"), "{}", show(&b));
        assert_eq!((back.get_str("MainGene"), back.get_str("HiddenGene")), (Some("weak"), Some("weak")));

        let (b, back) = there_and_back(
            r#"{id: "minecraft:goat", Pos: [0.0d, 64.0d, 0.0d], IsScreamingGoat: 1b, HasLeftHorn: 1b, HasRightHorn: 1b}"#,
        );
        let defs = defs_of(&b);
        assert!(
            defs.contains("+goat_screamer") && defs.contains("+ram_screamer") && !defs.contains("_default"),
            "{defs}"
        );
        assert_eq!(back.get_i64("IsScreamingGoat"), Some(1));

        let (b, back) = there_and_back(r#"{id: "minecraft:shulker", Pos: [0.0d, 64.0d, 0.0d], Color: 5b}"#);
        assert_eq!(b.get_i64("Variant"), Some(10), "lime");
        assert_eq!(back.get_i64("Color"), Some(5));

        // A killer bunny Bedrock has not; a horse young.
        let mut lost = Vec::new();
        let _ = bedrock_entity(
            &snbt(r#"{id: "minecraft:rabbit", Pos: [0.0d, 64.0d, 0.0d], RabbitType: 99}"#),
            &mut lost,
        );
        assert_eq!(lost, ["minecraft:rabbit RabbitType 99"]);
        let (b, _) = there_and_back(
            r#"{id: "minecraft:horse", Pos: [0.0d, 64.0d, 0.0d], Age: -24000, AgeLocked: 1b, Variant: 3}"#,
        );
        assert_eq!(
            (b.get_i64("IsBaby"), b.get_i64("GrowthPaused"), b.get_i64("Variant")),
            (Some(1), Some(1), Some(3))
        );
    }

    #[test]
    fn tamed_animals_go_to_the_chosen_player_or_stay_wild() {
        let wolf = snbt(
            r#"{id: "minecraft:wolf", Pos: [0.0d, 64.0d, 0.0d], Owner: [I; 1, 2, 3, 4], CollarColor: 3b, Sitting: 1b}"#,
        );
        let mut pets = Pets { owner: Some(Owner::Bedrock(-77)), tamed: 0 };
        let mut lost = Vec::new();
        let w = bedrock_entity_for(&wolf, &mut pets, &mut lost).unwrap();
        assert!(lost.is_empty(), "{lost:?}");
        let b = w.get_compound("bedrock").unwrap();
        assert_eq!(
            (b.get_i64("IsTamed"), b.get_i64("OwnerNew"), b.get_i64("Color"), b.get_i64("Sitting")),
            (Some(1), Some(-77), Some(3), Some(1))
        );
        let defs = defs_of(b);
        assert!(
            defs.contains(r#""+minecraft:wolf_tame""#) && defs.contains(r#""-minecraft:wolf_wild""#),
            "{defs}"
        );
        assert_eq!(pets.tamed, 1);
        let refs = w.get_compound(ENTITY_REFS).unwrap();
        assert!(
            matches!(refs.get("OwnerNew"), Some(Tag::IntArray(u)) if *u == crate::entity_edit::uuid_of_unique_id(-77).to_vec()),
            "the owner is a reference saving keeps"
        );
        // Back, to a Java player.
        let mut back_pets = Pets { owner: Some(Owner::Java([5, 6, 7, 8])), tamed: 0 };
        let back = java_entity_for(&w, &mut back_pets, &mut lost).unwrap();
        assert!(lost.is_empty(), "{lost:?}");
        assert!(
            show(&back).contains("Owner: [I; 5, 6, 7, 8]") && back.get_i64("CollarColor") == Some(3),
            "{}",
            show(&back)
        );
        // Without a player: wild, and named.
        let mut lost = Vec::new();
        let w = bedrock_entity(&wolf, &mut lost).unwrap();
        assert_eq!(w.get_compound("bedrock").unwrap().get("IsTamed"), None);
        assert_eq!(lost, ["minecraft:wolf owner (no player chosen; left wild)"]);
    }

    #[test]
    fn saddles_chests_and_their_items_are_where_each_game_keeps_them() {
        let (b, back) = there_and_back(
            r#"{id: "minecraft:donkey", Pos: [0.0d, 64.0d, 0.0d], Tame: 1b, ChestedHorse: 1b, equipment: {saddle: {id: "minecraft:saddle", count: 1}}, Items: [{Slot: 0b, id: "minecraft:apple", count: 3}, {Slot: 14b, id: "minecraft:diamond", count: 2}]}"#,
        );
        assert_eq!(
            (b.get_i64("IsTamed"), b.get_i64("Chested"), b.get_i64("Saddled")),
            (Some(1), Some(1), Some(1))
        );
        let items = tag(b.get("ChestItems").unwrap());
        assert!(items.contains(r#"Name: "minecraft:saddle", Slot: 0b"#), "{items}");
        assert!(
            items.contains(r#"Name: "minecraft:apple", Slot: 1b"#)
                && items.contains(r#"Name: "minecraft:diamond", Slot: 15b"#),
            "{items}"
        );
        assert!(show(&back).contains(r#"Items: [{id: "minecraft:apple", count: 3, Slot: 0b}, {id: "minecraft:diamond", count: 2, Slot: 14b}]"#), "{}", show(&back));
        assert!(
            show(&back).contains(r#"saddle: {id: "minecraft:saddle", count: 1}"#)
                && back.get_i64("Tame") == Some(1),
            "{}",
            show(&back)
        );

        let (b, back) = there_and_back(
            r#"{id: "minecraft:horse", Pos: [0.0d, 64.0d, 0.0d], Tame: 1b, equipment: {saddle: {id: "minecraft:saddle", count: 1}, body: {id: "minecraft:iron_horse_armor", count: 1}}}"#,
        );
        let items = tag(b.get("ChestItems").unwrap());
        assert!(
            items.contains(r#"Name: "minecraft:saddle", Slot: 0b"#)
                && items.contains(r#"Name: "minecraft:iron_horse_armor", Slot: 1b"#),
            "{items}"
        );
        assert!(
            show(&back).contains(r#"body: {id: "minecraft:iron_horse_armor", count: 1}"#)
                && back.get("Items").is_none(),
            "{}",
            show(&back)
        );

        let (b, back) = there_and_back(
            r#"{id: "minecraft:pig", Pos: [0.0d, 64.0d, 0.0d], equipment: {saddle: {id: "minecraft:saddle", count: 1}}}"#,
        );
        assert_eq!(b.get_i64("Saddled"), Some(1));
        assert!(defs_of(&b).contains("+minecraft:pig_saddled"));
        assert!(show(&back).contains(r#"saddle: {id: "minecraft:saddle", count: 1}"#));

        let (b, back) = there_and_back(
            r#"{id: "minecraft:llama", Pos: [0.0d, 64.0d, 0.0d], Tame: 1b, ChestedHorse: 1b, Strength: 3, equipment: {body: {id: "minecraft:red_carpet", count: 1}}, Items: [{Slot: 0b, id: "minecraft:apple", count: 1}]}"#,
        );
        assert!(
            defs_of(&b).contains("+minecraft:strength_3") && !defs_of(&b).contains("+minecraft:strength_1"),
            "{}",
            defs_of(&b)
        );
        assert!(tag(b.get("ChestItems").unwrap()).contains(r#"Name: "minecraft:red_carpet", Slot: 0b"#));
        assert_eq!(back.get_i64("Strength"), Some(3));
        assert!(show(&back).contains(r#"body: {id: "minecraft:red_carpet", count: 1}"#), "{}", show(&back));

        let (b, back) = there_and_back(
            r#"{id: "minecraft:chest_minecart", Pos: [0.0d, 64.0d, 0.0d], Items: [{Slot: 3b, id: "minecraft:apple", count: 5}]}"#,
        );
        assert!(tag(b.get("ChestItems").unwrap()).contains(r#"Name: "minecraft:apple", Slot: 3b"#));
        assert!(
            show(&back).contains(r#"Items: [{id: "minecraft:apple", count: 5, Slot: 3b}]"#),
            "{}",
            show(&back)
        );
    }

    #[test]
    fn villagers_keep_profession_biome_level_and_trades_slimes_their_size_goats_their_horns() {
        let (b, back) = there_and_back(
            r#"{id: "minecraft:villager", Pos: [0.0d, 64.0d, 0.0d], VillagerData: {profession: "minecraft:librarian", level: 2, type: "minecraft:taiga"}, Xp: 12, Offers: {Recipes: [{buy: {id: "minecraft:paper", count: 24}, sell: {id: "minecraft:emerald", count: 1}, maxUses: 16, uses: 3, xp: 2, rewardExp: 1b, priceMultiplier: 0.05f, demand: 0, specialPrice: 0}, {buy: {id: "minecraft:emerald", count: 9}, buyB: {id: "minecraft:book", count: 1}, sell: {id: "minecraft:bookshelf", count: 1}, maxUses: 12, uses: 0, xp: 1, rewardExp: 1b, priceMultiplier: 0.05f, demand: 0, specialPrice: 0}, {buy: {id: "minecraft:book", count: 4}, sell: {id: "minecraft:emerald", count: 1}, maxUses: 12, uses: 0, xp: 10, rewardExp: 1b, priceMultiplier: 0.05f, demand: 0, specialPrice: 0}]}}"#,
        );
        assert_eq!(
            (
                b.get_i64("Variant"),
                b.get_i64("MarkVariant"),
                b.get_i64("TradeTier"),
                b.get_i64("TradeExperience")
            ),
            (Some(5), Some(6), Some(1), Some(12))
        );
        assert!(
            defs_of(&b).contains("+librarian") && defs_of(&b).contains("+taiga_villager"),
            "{}",
            defs_of(&b)
        );
        let recipes = tag(b.get_compound("Offers").unwrap().get("Recipes").unwrap());
        assert!(
            recipes.starts_with(r#"[{buyA: {Count: 24b, Damage: 32767s, Name: "minecraft:paper""#),
            "{recipes}"
        );
        assert!(recipes.contains("tier: 1"), "the third is of level 2: {recipes}");
        assert!(recipes.contains("tier: 4"), "the tiers above are the game's own: {recipes}");
        let data = tag(back.get("VillagerData").unwrap());
        assert_eq!(data, r#"{level: 2, profession: "minecraft:librarian", type: "minecraft:taiga"}"#);
        let offers = tag(back.get("Offers").unwrap());
        assert_eq!(offers.matches("buy: ").count(), 3, "only the unlocked trades: {offers}");
        assert!(
            offers.contains(r#"buyB: {id: "minecraft:book", count: 1}"#) && offers.contains("uses: 3"),
            "{offers}"
        );

        let (b, back) = there_and_back(r#"{id: "minecraft:slime", Pos: [0.0d, 64.0d, 0.0d], Size: 1}"#);
        assert_eq!((b.get_i64("Size"), b.get_i64("Variant")), (Some(2), Some(2)));
        assert!(show(&b).contains("Base: 4.0f"), "a medium slime's health: {}", show(&b));
        assert_eq!(back.get_i64("Size"), Some(1));

        let (b, back) = there_and_back(
            r#"{id: "minecraft:goat", Pos: [0.0d, 64.0d, 0.0d], HasLeftHorn: 0b, HasRightHorn: 1b}"#,
        );
        assert_eq!(b.get_i64("GoatHornCount"), Some(1));
        assert_eq!((back.get_i64("HasLeftHorn"), back.get_i64("HasRightHorn")), (Some(1), Some(0)));
    }

    #[test]
    fn riders_bedrock_would_not_seat_are_named() {
        let carried = |java: &str| bedrock_entity(&snbt(java), &mut Vec::new()).unwrap();
        let at = r#"Pos: [0.0d, 64.0d, 0.0d]"#;
        let pig = carried(&format!(r#"{{id: "minecraft:pig", {at}}}"#));
        let zombie = carried(&format!(r#"{{id: "minecraft:zombie", {at}}}"#));
        let baby = carried(&format!(r#"{{id: "minecraft:zombie", {at}, IsBaby: 1b}}"#));
        let chicken = carried(&format!(r#"{{id: "minecraft:chicken", {at}}}"#));
        let horse = carried(&format!(r#"{{id: "minecraft:skeleton_horse", {at}}}"#));
        let skeleton = carried(&format!(r#"{{id: "minecraft:skeleton", {at}}}"#));
        assert_eq!(
            unseated(&pig, &[&zombie]),
            [
                "minecraft:zombie's seat on minecraft:pig, which Bedrock does not give (the rider stands beside it)"
            ]
        );
        assert!(unseated(&chicken, &[&baby]).is_empty(), "a chicken jockey");
        assert!(unseated(&horse, &[&skeleton]).is_empty());
        assert_eq!(unseated(&horse, &[&skeleton, &zombie]).len(), 1, "one seat");
        assert_eq!(unseated(&skeleton, &[&zombie]).len(), 1, "a skeleton seats none");
    }

    #[test]
    fn a_boat_is_bedrock_s_boat_of_its_wood_and_types_bedrock_lacks_are_named() {
        let mut lost = Vec::new();
        let boat =
            bedrock_entity(&snbt(r#"{id: "minecraft:cherry_boat", Pos: [0.0d, 64.0d, 0.0d]}"#), &mut lost)
                .unwrap();
        let b = boat.get_compound("bedrock").unwrap();
        assert_eq!((b.get_str("identifier"), b.get_i64("Variant")), (Some("minecraft:boat"), Some(8)));
        assert_eq!(java_entity(&boat, &mut lost).unwrap().get_str("id"), Some("minecraft:cherry_boat"));
        assert!(lost.is_empty(), "{lost:?}");
        assert!(
            bedrock_entity(&snbt(r#"{id: "minecraft:marker", Pos: [0.0d, 64.0d, 0.0d]}"#), &mut lost)
                .is_none()
        );
        assert!(
            bedrock_entity(&snbt(r#"{id: "minecraft:snowball", Pos: [0.0d, 64.0d, 0.0d]}"#), &mut lost)
                .is_none()
        );
        assert_eq!(lost.len(), 2, "{lost:?}");
    }
}
