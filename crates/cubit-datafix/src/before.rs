//! Items, block entities and entities of 1.13.2's form put back into that
//! of a Minecraft before 1.13: [`crate::legacy`] and then [`crate::old`] the
//! other way. What such a Minecraft does not have, or cannot say, is left
//! out and named in the report.
//!
//! Upgrading the result again must give what went in, as far as that
//! Minecraft has it: the tests do so, and `tools/gate/old-edit.mjs` has
//! servers of 1.7 to 1.12 load it.

use std::collections::HashMap;
use std::sync::OnceLock;

use cubit_nbt::{Compound, List, Tag, TagKind};

use crate::legacy::{self, ITEM_RENAMES_1474, ITEM_RENAMES_1490};
use crate::numeric::Era;
use crate::{Report, string};

/// The tables of [`legacy`] the other way round.
struct Back {
    /// An item's name in 1.13.2's table, and its old name with its damage.
    items: HashMap<&'static str, (&'static str, i64)>,
    /// An item's number before 1.8, by its old name.
    numbers: HashMap<&'static str, i64>,
    renamed_items: HashMap<&'static str, &'static str>,
    renamed_entities: HashMap<&'static str, &'static str>,
    /// Names of before 1.11.
    entities: HashMap<&'static str, &'static str>,
    block_entities: HashMap<&'static str, &'static str>,
    enchantments: HashMap<&'static str, i64>,
    spawn_eggs: HashMap<&'static str, &'static str>,
    /// Potions and spawn eggs by damage before 1.9.
    potions: HashMap<&'static str, i64>,
    eggs: HashMap<&'static str, i64>,
}

fn back() -> &'static Back {
    static B: OnceLock<Back> = OnceLock::new();
    B.get_or_init(|| {
        let t = legacy::tables();
        fn turned(m: &HashMap<&'static str, &'static str>) -> HashMap<&'static str, &'static str> {
            m.iter().map(|(a, b)| (*b, *a)).collect()
        }
        let mut items: HashMap<&'static str, (&'static str, i64)> = HashMap::new();
        for (key, new) in &t.flatten {
            let Some((old, damage)) = key.rsplit_once('.') else { continue };
            let Ok(damage) = damage.parse::<i64>() else { continue };
            // Of several the lowest damage, by name where two items became one.
            let here = (old, damage);
            items
                .entry(new)
                .and_modify(|at| {
                    if (here.1, here.0) < (at.1, at.0) {
                        *at = here;
                    }
                })
                .or_insert(here);
        }
        let (potions, eggs) = crate::old::by_damage();
        Back {
            items,
            numbers: t.items.iter().map(|(n, name)| (*name, *n)).collect(),
            renamed_items: turned(&t.rename_item),
            renamed_entities: turned(&t.rename_entity),
            entities: turned(&t.entities),
            block_entities: turned(&t.block_entities),
            enchantments: t.enchantments.iter().map(|(n, name)| (*name, *n)).collect(),
            spawn_eggs: turned(&t.spawn_eggs),
            potions,
            eggs,
        }
    })
}

fn list(items: Vec<Tag>) -> Tag {
    crate::list(items)
}

fn int(c: &Compound, key: &str) -> i64 {
    c.get_i64(key).unwrap_or(0)
}

fn byte(n: i64) -> Tag {
    Tag::Byte(i8::try_from(n).unwrap_or(0))
}

fn short(n: i64) -> Tag {
    Tag::Short(i16::try_from(n).unwrap_or(0))
}

/// The words of a text component, as a name was kept before 1.13 and a
/// sign's line before 1.8.
pub(crate) fn words(json: &str) -> String {
    fn all(json: &cubit_json::Json, out: &mut String) {
        match json {
            cubit_json::Json::String(s) => out.push_str(s),
            cubit_json::Json::Array(parts) => parts.iter().for_each(|p| all(p, out)),
            cubit_json::Json::Object(_) => {
                for key in ["text", "translate"] {
                    if let Some(s) = json.get(key).and_then(cubit_json::Json::as_str) {
                        out.push_str(s);
                    }
                }
                if let Some(extra) = json.get("extra") {
                    all(extra, out);
                }
            }
            _ => {}
        }
    }
    let Ok(parsed) = cubit_json::parse(json.as_bytes()) else { return json.to_owned() };
    let mut out = String::new();
    all(&parsed, &mut out);
    out
}

/// The name given to a container or an entity, in words, or left out and
/// reported where the era has none yet.
fn given_name(c: &mut Compound, era: Era, since: u8, report: &mut Report) {
    plain_name(c, "CustomName");
    let named = c.get_str("CustomName").is_some_and(|n| !n.is_empty());
    if !era.since(since) && c.remove("CustomName").is_some() && named {
        let id = c.get_str("id").unwrap_or_default();
        report.lose(format!("name of a {id} (Minecraft {} does not have it)", era.name()));
    }
}

/// The Minecraft (its second number) a block entity came with.
fn block_entity_since(id: &str) -> u8 {
    match id {
        "ender_chest" => 3,
        "beacon" | "skull" | "command_block" => 4,
        "comparator" | "daylight_detector" | "hopper" | "dropper" => 5,
        "flower_pot" => 7,
        "banner" => 8,
        "structure_block" | "end_gateway" => 9,
        "shulker_box" => 11,
        "bed" => 12,
        "conduit" => 13,
        _ => 2,
    }
}

fn plain_name(c: &mut Compound, key: &str) {
    if let Some(name) = c.get_str(key).map(words) {
        c.insert(key, string(name));
    }
}

// ----- Items

/// The Minecraft (its second number) an item came with, by its old name and
/// damage; `None` for one none before 1.13 had.
fn item_since(name: &str, damage: i64) -> Option<u8> {
    let path = name.strip_prefix("minecraft:")?;
    match path {
        "prismarine_shard"
        | "prismarine_crystals"
        | "rabbit"
        | "cooked_rabbit"
        | "rabbit_stew"
        | "rabbit_foot"
        | "rabbit_hide"
        | "armor_stand"
        | "mutton"
        | "cooked_mutton"
        | "banner"
        | "spruce_door"
        | "birch_door"
        | "jungle_door"
        | "acacia_door"
        | "dark_oak_door" => return Some(8),
        "end_crystal"
        | "chorus_fruit"
        | "chorus_fruit_popped"
        | "beetroot"
        | "beetroot_seeds"
        | "beetroot_soup"
        | "dragon_breath"
        | "splash_potion"
        | "spectral_arrow"
        | "tipped_arrow"
        | "lingering_potion"
        | "shield"
        | "elytra"
        | "spruce_boat"
        | "birch_boat"
        | "jungle_boat"
        | "acacia_boat"
        | "dark_oak_boat" => return Some(9),
        "totem_of_undying" | "shulker_shell" | "iron_nugget" => return Some(11),
        "knowledge_book" => return Some(12),
        _ => {}
    }
    if let Some(number) = back().numbers.get(name).copied().filter(|n| *n > 255) {
        return Some(match number {
            386..=388 => 3,
            389..=403 => 4,
            404..=408 => 5,
            417..=421 => 6,
            422 => 7,
            _ => 2,
        });
    }
    let id = u16::try_from(*legacy::tables().falling.get(name)?).ok()?;
    let meta = u16::try_from(damage).ok().filter(|d| *d < 16).unwrap_or(0);
    Some(crate::numeric::block_since(id << 4 | meta))
}

/// The number of an item before 1.8, by its name since.
pub(crate) fn item_number(name: &str) -> Option<i64> {
    let blocks = &legacy::tables().falling;
    back().numbers.get(name).or_else(|| blocks.get(name)).copied()
}

/// Puts an item stack of 1.13.2 into the era's form; false, and left as it
/// is, where the era has no such item.
pub(crate) fn item(it: &mut Compound, era: Era, report: &mut Report) -> bool {
    let b = back();
    let Some(new) = it.get_str("id").map(str::to_owned) else { return false };
    let mut tag = it.get_compound("tag").cloned();
    let mut id: &str = &new;
    let mut egg = None;
    if let Some(old) = b.renamed_items.get(id) {
        id = old;
    }
    if let Some((from, _)) = ITEM_RENAMES_1490.iter().find(|(_, to)| *to == id) {
        id = from;
    }
    if let Some((from, _)) = ITEM_RENAMES_1474.iter().find(|(_, to)| *to == id) {
        id = from;
    }
    let mut damage = 0;
    if let Some(kind) = b.spawn_eggs.get(id) {
        egg = Some(*kind);
        id = "minecraft:spawn_egg";
    } else if let Some((old, d)) = b.items.get(id) {
        (id, damage) = (*old, *d);
    }
    if let Some(t) = tag.as_mut() {
        if id == "minecraft:filled_map"
            && let Some(map) = t.remove("map")
        {
            damage = map.as_i64().unwrap_or(0);
        }
        if let Some(d) = t.remove("Damage") {
            damage = d.as_i64().unwrap_or(0);
        }
    }
    let Some(since) = item_since(id, damage) else {
        report.lose(format!("{new} (no Minecraft before 1.13 has it)"));
        return false;
    };
    // A potion of before 1.9 is one item, thrown or not.
    let thrown = id == "minecraft:splash_potion" && !era.since(9);
    if !era.since(since) && !thrown {
        report.lose(format!("{new} (Minecraft {} does not have it)", era.name()));
        return false;
    }
    let mut id = id.to_owned();
    if id == "minecraft:bed" && !era.since(12) {
        // Red was the only one, and its number white's since.
        if damage != 14 {
            report.lose("the colour of a bed");
        }
        damage = 0;
    }
    if let Some(kind) = egg {
        let t = tag.get_or_insert_with(Compound::new);
        let mut e = t.get_compound("EntityTag").cloned().unwrap_or_default();
        if e.get_str("id").is_none() {
            e.insert("id", string(kind));
        }
        t.insert("EntityTag", Tag::Compound(e));
    }
    if let Some(t) = tag.as_mut() {
        tag_parts(t, &id, era, report);
    }
    if !era.since(9) {
        potions_and_eggs(&mut id, &mut damage, &mut tag, report);
    }
    match era.since(8) {
        true => _ = it.insert("id", string(&id)),
        false => match item_number(&id) {
            Some(n) => _ = it.insert("id", short(n)),
            None => {
                report.lose(format!("{new} (Minecraft {} does not have it)", era.name()));
                return false;
            }
        },
    }
    it.insert("Damage", short(damage));
    match tag.filter(|t| !t.is_empty()) {
        Some(t) => _ = it.insert("tag", Tag::Compound(t)),
        None => _ = it.remove("tag"),
    }
    true
}

/// The parts of an item's tag: names as words, enchantments by number, the
/// blocks it works on by their old names, what its block and entity hold.
fn tag_parts(t: &mut Compound, id: &str, era: Era, report: &mut Report) {
    if let Some(Tag::Compound(mut display)) = t.get("display").cloned() {
        plain_name(&mut display, "Name");
        t.insert("display", Tag::Compound(display));
    }
    for (from, to) in [("Enchantments", "ench"), ("StoredEnchantments", "StoredEnchantments")] {
        let Some(Tag::List(all)) = t.remove(from) else { continue };
        let mut numbered = Vec::new();
        for e in all.iter().filter_map(Tag::as_compound) {
            let name = e.get_str("id").unwrap_or_default();
            // Those of the trident came with 1.13; frost walker and mending with 1.9, the curses with 1.11.
            let number = back().enchantments.get(name).copied().filter(|n| match n {
                65..=68 => false,
                9 | 70 => era.since(9),
                10 | 22 | 71 => era.since(11),
                8 => era.since(8),
                61 | 62 => era.since(7),
                _ => true,
            });
            match number {
                Some(n) => {
                    let mut e = e.clone();
                    e.insert("id", short(n));
                    numbered.push(Tag::Compound(e));
                }
                None => report.lose(format!("the enchantment {name}")),
            }
        }
        if !numbered.is_empty() {
            t.insert(to, list(numbered));
        }
    }
    for key in ["CanDestroy", "CanPlaceOn"] {
        if let Some(Tag::List(blocks)) = t.get(key).cloned() {
            let names: Vec<Tag> =
                blocks.iter().filter_map(Tag::as_str).map(|n| string(old_block(n))).collect();
            t.insert(key, list(names));
        }
    }
    if !era.since(8)
        && id == "minecraft:written_book"
        && let Some(Tag::List(pages)) = t.get("pages").cloned()
    {
        t.insert("pages", list(pages.iter().filter_map(Tag::as_str).map(|p| string(words(p))).collect()));
    }
    if let Some(Tag::Compound(mut held)) = t.remove("BlockEntityTag") {
        legacy::name_block_entity(&mut held, id);
        if block_entity(&mut held, era, report) {
            // A banner's colour is its damage.
            if id == "minecraft:banner" {
                held.remove("Base");
            }
            t.insert("BlockEntityTag", Tag::Compound(held));
        }
    }
    if let Some(Tag::Compound(mut e)) = t.remove("EntityTag")
        && entity(&mut e, era, report)
    {
        t.insert("EntityTag", Tag::Compound(e));
    }
}

/// The old name of a block, by its number.
fn old_block(name: &str) -> String {
    let full = if name.contains(':') { name.to_owned() } else { format!("minecraft:{name}") };
    let state =
        cubit_registry::complete(&cubit_chunk::BlockState::new(&full), legacy::FLATTENED).into_owned();
    let Some(number) = Era::NEWEST.number(&state) else { return full };
    block_name(number >> 4).map_or(full, str::to_owned)
}

fn block_name(id: u16) -> Option<&'static str> {
    legacy::tables().falling.iter().filter(|(_, n)| **n == i64::from(id)).map(|(name, _)| *name).min()
}

/// Before 1.9 a potion and a spawn egg were what their damage said.
fn potions_and_eggs(id: &mut String, damage: &mut i64, tag: &mut Option<Compound>, report: &mut Report) {
    if matches!(id.as_str(), "minecraft:potion" | "minecraft:splash_potion") {
        let kind = tag.as_mut().and_then(|t| t.remove("Potion"));
        let kind = kind.as_ref().and_then(Tag::as_str).unwrap_or("minecraft:water").to_owned();
        *damage = match back().potions.get(kind.as_str()) {
            Some(n) => *n,
            None => {
                if !matches!(kind.as_str(), "minecraft:water" | "minecraft:empty") {
                    report.lose(format!("the potion {kind}"));
                }
                0
            }
        };
        // What tells a thrown one from one to drink; plain water is neither.
        if *damage & 0x3f != 0 {
            *damage |= if id == "minecraft:splash_potion" { 0x4000 } else { 0x2000 };
        }
        "minecraft:potion".clone_into(id);
    } else if id == "minecraft:spawn_egg" {
        let kind = tag.as_mut().and_then(|t| t.remove("EntityTag"));
        let kind = kind.as_ref().and_then(Tag::as_compound).and_then(|e| e.get_str("id").map(str::to_owned));
        let new = kind.as_deref().map(|k| legacy::tables().entities.get(k).copied().unwrap_or(k).to_owned());
        *damage = new.and_then(|k| back().eggs.get(k.as_str()).copied()).unwrap_or_else(|| {
            report.lose("what a spawn egg spawns");
            90
        });
    }
}

/// Every item stack inside a compound; those the era does not have go.
fn items_in(c: &mut Compound, era: Era, report: &mut Report) {
    fn one(tag: &Tag, era: Era, report: &mut Report) -> Option<Tag> {
        match tag {
            Tag::Compound(c) if c.contains_key("id") && c.contains_key("Count") => {
                let mut c = c.clone();
                item(&mut c, era, report).then_some(Tag::Compound(c))
            }
            Tag::Compound(c) => {
                let mut c = c.clone();
                items_in(&mut c, era, report);
                Some(Tag::Compound(c))
            }
            Tag::List(l) if matches!(l.kind(), TagKind::Compound | TagKind::List) => {
                let slots = l.iter().any(|t| t.as_compound().is_some_and(|c| c.contains_key("Slot")));
                let items = l.iter().filter_map(|t| {
                    // Where the place in the list says whose it is, nothing stands in for what is gone.
                    one(t, era, report).or_else(|| (!slots).then(|| Tag::Compound(Compound::new())))
                });
                let items: Vec<Tag> = items.collect();
                Some(Tag::List(if items.is_empty() {
                    List::empty(TagKind::Compound)
                } else {
                    List::from_items(items).unwrap_or_else(|_| l.clone())
                }))
            }
            other => Some(other.clone()),
        }
    }
    let mut out = Compound::new();
    for (k, v) in c.iter() {
        if matches!(
            k.as_str(),
            Some("Passengers" | "Riding" | "SpawnData" | "SpawnPotentials" | "TileEntityData")
        ) {
            out.insert(k.clone(), v.clone());
        } else if let Some(v) = one(v, era, report) {
            out.insert(k.clone(), v);
        }
    }
    *c = out;
}

// ----- Block entities

/// The name of a kind of block entity in this era.
pub(crate) fn block_entity_id(era: Era, id: &str) -> String {
    let id = if id == "minecraft:trapped_chest" { "minecraft:chest" } else { id };
    if era.since(11) {
        return id.to_owned();
    }
    back().block_entities.get(id).map_or_else(|| id.to_owned(), |old| (*old).to_owned())
}

/// Puts a block entity of 1.13.2 into the era's form; false where the era has none such.
pub(crate) fn block_entity(c: &mut Compound, era: Era, report: &mut Report) -> bool {
    let id = c.get_str("id").unwrap_or_default().to_owned();
    c.remove("keepPacked");
    match id.as_str() {
        _ if !era.since(block_entity_since(id.strip_prefix("minecraft:").unwrap_or(&id))) => return false,
        "minecraft:banner" => {
            for (key, inner) in [("Base", false), ("Patterns", true)] {
                match c.get(key).cloned() {
                    Some(Tag::List(patterns)) if inner => {
                        let turned = patterns.iter().filter_map(Tag::as_compound).map(|p| {
                            let mut p = p.clone();
                            let colour = 15 - int(&p, "Color");
                            p.insert("Color", Tag::Int(i32::try_from(colour).unwrap_or(0)));
                            Tag::Compound(p)
                        });
                        c.insert(key, list(turned.collect()));
                    }
                    Some(n) if !inner => {
                        c.insert(key, Tag::Int(15 - i32::try_from(n.as_i64().unwrap_or(0)).unwrap_or(0)));
                    }
                    _ => {}
                }
            }
        }
        "minecraft:piston" => {
            if let Some(Tag::Compound(state)) = c.remove("blockState") {
                let number = number_of(&state).unwrap_or(0);
                c.insert("blockId", Tag::Int(i32::from(number >> 4)));
                c.insert("blockData", Tag::Int(i32::from(number & 15)));
            }
        }
        "minecraft:sign" if !era.since(8) => {
            for key in ["Text1", "Text2", "Text3", "Text4"] {
                if let Some(line) =
                    c.get_str(key).map(|t| crate::old::bracketed(t).unwrap_or_else(|| words(t)))
                {
                    c.insert(key, string(line));
                }
            }
        }
        "minecraft:mob_spawner" => spawner(c, era, report),
        _ => {}
    }
    items_in(c, era, report);
    if id == "minecraft:jukebox" {
        match c.get("RecordItem").and_then(Tag::as_compound).and_then(|r| r.get_str("id").map(str::to_owned))
        {
            Some(name) => {
                let n = item_number(&name).unwrap_or(0);
                c.insert("Record", Tag::Int(i32::try_from(n).unwrap_or(0)));
            }
            None => _ = c.remove("Record"),
        }
    }
    given_name(c, era, 5, report);
    c.insert("id", string(block_entity_id(era, &id)));
    true
}

/// The number of a block an entity or a block entity keeps as a state.
fn number_of(state: &Compound) -> Option<u16> {
    let mut s = cubit_chunk::BlockState::new(state.get_str("Name")?);
    if let Some(p) = state.get_compound("Properties") {
        s.properties = p.iter().filter_map(|(k, v)| Some((k.as_str()?.into(), v.as_str()?.into()))).collect();
    }
    let s = cubit_registry::complete(&s, legacy::FLATTENED);
    Era::NEWEST.number(&s)
}

fn spawner(c: &mut Compound, era: Era, report: &mut Report) {
    if let Some(Tag::Compound(mut e)) = c.remove("SpawnData")
        && entity(&mut e, era, report)
    {
        if era.since(9) {
            c.insert("SpawnData", Tag::Compound(e));
        } else {
            if let Some(id) = e.remove("id") {
                c.insert("EntityId", id);
            }
            if !e.is_empty() {
                c.insert("SpawnData", Tag::Compound(e));
            }
        }
    }
    if let Some(Tag::List(all)) = c.remove("SpawnPotentials") {
        let mut choices = Vec::new();
        for p in all.iter().filter_map(Tag::as_compound) {
            let mut p = p.clone();
            let Some(Tag::Compound(mut e)) = p.remove("Entity") else { continue };
            if !entity(&mut e, era, report) {
                continue;
            }
            if era.since(9) {
                p.insert("Entity", Tag::Compound(e));
            } else {
                p.insert("Type", e.remove("id").unwrap_or_else(|| string("Pig")));
                p.insert("Properties", Tag::Compound(e));
            }
            choices.push(Tag::Compound(p));
        }
        if !choices.is_empty() {
            c.insert("SpawnPotentials", list(choices));
        }
    }
}

// ----- Entities

/// The Minecraft (its second number) a kind of entity came with, by its 1.13 name.
fn entity_since(path: &str) -> u8 {
    match path {
        "bat" | "witch" | "wither" | "wither_skeleton" | "wither_skull" | "item_frame"
        | "firework_rocket" => 4,
        "tnt_minecart" | "hopper_minecart" | "spawner_minecart" => 5,
        "horse" | "donkey" | "mule" | "skeleton_horse" | "zombie_horse" | "leash_knot" => 6,
        "command_block_minecart" => 7,
        "rabbit" | "guardian" | "elder_guardian" | "endermite" | "armor_stand" => 8,
        "shulker" | "shulker_bullet" | "area_effect_cloud" | "dragon_fireball" | "spectral_arrow" => 9,
        "polar_bear" | "husk" | "stray" => 10,
        "llama" | "llama_spit" | "vex" | "evoker" | "evoker_fangs" | "vindicator" => 11,
        "parrot" | "illusioner" => 12,
        "cod" | "salmon" | "pufferfish" | "tropical_fish" | "squid_spawn" | "dolphin" | "turtle"
        | "drowned" | "phantom" | "trident" => u8::MAX,
        _ => 2,
    }
}

/// Puts an entity of 1.13.2 into the era's form, its riders with it; false
/// where the era has none such.
pub(crate) fn entity(e: &mut Compound, era: Era, report: &mut Report) -> bool {
    let new = e.get_str("id").unwrap_or_default().to_owned();
    let path = new.strip_prefix("minecraft:").unwrap_or(&new).to_owned();
    if !era.since(entity_since(&path)) {
        report.lose(format!("{new} (Minecraft {} does not have it)", era.name()));
        return false;
    }
    blocks_by_number(e, &path, era);
    match path.as_str() {
        "wolf" => {
            if let Some(n) = e.get_i64("CollarColor") {
                e.insert("CollarColor", byte(15 - n));
            }
        }
        // Before 1.9 whether a player shot it says whether one may take it.
        "arrow" if !era.since(9) => {
            if let Some(p) = e.remove("pickup") {
                e.insert("player", Tag::Byte(i8::from(p.as_i64() == Some(1))));
            }
        }
        "item_frame" => {
            if let Some(n) = e.get_i64("Facing") {
                e.insert(
                    "Facing",
                    byte(match n {
                        3 => 0,
                        4 => 1,
                        5 => 3,
                        _ => 2,
                    }),
                );
            }
        }
        "painting" => {
            if let Some(m) = e.get_str("Motive") {
                let m = m.strip_prefix("minecraft:").unwrap_or(m);
                e.insert("Motive", string(motive(m)));
            }
        }
        "shulker" if e.get_i64("Color") == Some(16) => _ = e.insert("Color", Tag::Byte(10)),
        "spawner_minecart" => spawner(e, era, report),
        _ => {}
    }
    if let Some(Tag::Compound(mut held)) = e.remove("TileEntityData")
        && block_entity(&mut held, era, report)
    {
        e.insert("TileEntityData", Tag::Compound(held));
    }
    items_in(e, era, report);
    given_name(e, era, 6, report);
    kinds_by_number(e, &path, era);
    if !era.since(9) {
        before_1_9(e, &path, era);
    }
    riders(e, era, report);
    true
}

/// The entity's name in this era, and what a number told of its kind.
fn kinds_by_number(e: &mut Compound, path: &str, era: Era) {
    let name = |id: &str| -> String {
        let full = format!("minecraft:{id}");
        let old = back().renamed_entities.get(full.as_str()).copied().unwrap_or(full.as_str()).to_owned();
        if era.since(11) { old } else { back().entities.get(old.as_str()).map_or(old, |o| (*o).to_owned()) }
    };
    if era.since(11) {
        e.insert("id", string(name(path)));
        return;
    }
    let mut number = |key: &str, n: Tag| _ = e.insert(key, n);
    let of = match path {
        "elder_guardian" => {
            number("Elder", Tag::Byte(1));
            "guardian"
        }
        "wither_skeleton" => {
            number("SkeletonType", Tag::Byte(1));
            "skeleton"
        }
        "stray" => {
            number("SkeletonType", Tag::Byte(2));
            "skeleton"
        }
        "husk" => {
            number("ZombieType", Tag::Int(6));
            "zombie"
        }
        "zombie_villager" => {
            let job = int(e, "Profession").clamp(0, 4);
            e.remove("Profession");
            if era.since(10) {
                e.insert("ZombieType", Tag::Int(i32::try_from(job + 1).unwrap_or(1)));
            } else {
                e.insert("IsVillager", Tag::Byte(1));
                e.insert("VillagerProfession", Tag::Int(i32::try_from(job).unwrap_or(0)));
            }
            "zombie"
        }
        "horse" | "donkey" | "mule" | "zombie_horse" | "skeleton_horse" => {
            let kind = ["horse", "donkey", "mule", "zombie_horse", "skeleton_horse"];
            let n = kind.iter().position(|k| *k == path).unwrap_or(0);
            number("Type", Tag::Int(i32::try_from(n).unwrap_or(0)));
            e.insert("id", string("EntityHorse"));
            return;
        }
        other => other,
    };
    e.insert("id", string(name(of)));
}

/// Blocks an entity holds, by name since 1.8 and by number before.
fn blocks_by_number(e: &mut Compound, path: &str, era: Era) {
    let mut put = |from: &str, to: &str, data: Option<&str>, always_number: bool, wide: bool| {
        let Some(Tag::Compound(state)) = e.remove(from) else { return };
        let number = number_of(&state).unwrap_or(0);
        let id = match block_name(number >> 4) {
            Some(name) if era.since(8) && !always_number => string(name),
            _ if wide => Tag::Int(i32::from(number >> 4)),
            _ => short(i64::from(number >> 4)),
        };
        e.insert(to, id);
        if let Some(data) = data {
            let n = i32::from(number & 15);
            e.insert(
                data,
                match data {
                    "DisplayData" => Tag::Int(n),
                    "carriedData" => short(i64::from(n)),
                    _ => byte(i64::from(n)),
                },
            );
        }
    };
    match path {
        "falling_block" if era.since(8) => put("BlockState", "Block", Some("Data"), false, true),
        "falling_block" => put("BlockState", "TileID", Some("Data"), false, true),
        "enderman" => put("carriedBlockState", "carried", Some("carriedData"), true, false),
        "arrow" | "spectral_arrow" => put("inBlockState", "inTile", Some("inData"), false, false),
        _ if path.ends_with("minecart") => {
            put("DisplayState", "DisplayTile", Some("DisplayData"), false, true)
        }
        _ => {}
    }
}

/// A painting's name as it was written before 1.13.
fn motive(name: &str) -> String {
    const OWN: [(&str, &str); 4] = [
        ("burning_skull", "BurningSkull"),
        ("donkey_kong", "DonkeyKong"),
        ("skull_and_roses", "SkullAndRoses"),
        ("alban", "Alban"),
    ];
    if let Some((_, old)) = OWN.iter().find(|(n, _)| *n == name) {
        return (*old).to_owned();
    }
    let mut c = name.chars();
    c.next().map_or_else(String::new, |first| first.to_ascii_uppercase().to_string() + c.as_str())
}

/// Equipment in one list, health kept twice, a saddle as a flag.
fn before_1_9(e: &mut Compound, path: &str, era: Era) {
    if !era.since(7) {
        // Those games do not load a chunk whose entity lacks one; structure files often leave them out.
        let short_of = |e: &Compound, key: &str, n: usize| e.get_list(key).is_none_or(|l| l.len() < n);
        if short_of(e, "Motion", 3) {
            e.insert("Motion", list(vec![Tag::Double(0.0); 3]));
        }
        if short_of(e, "Rotation", 2) {
            e.insert("Rotation", list(vec![Tag::Float(0.0); 2]));
        }
    }
    let lists = |e: &mut Compound, keys: [&str; 2]| -> Option<Vec<Tag>> {
        let [hands, armour] =
            keys.map(|k| e.remove(k).and_then(|t| if let Tag::List(l) = t { Some(l) } else { None }));
        (hands.is_some() || armour.is_some()).then(|| {
            let mut all: Vec<Tag> = hands.iter().flat_map(|l| l.iter().take(1).cloned()).collect();
            let nothing = match armour.as_ref().and_then(|l| l.iter().next()) {
                Some(Tag::Float(_)) => Tag::Float(0.085),
                _ => Tag::Compound(Compound::new()),
            };
            if all.is_empty() {
                all.push(nothing.clone());
            }
            all.extend(armour.iter().flat_map(|l| l.iter().take(4).cloned()));
            all.resize(5, nothing);
            all
        })
    };
    if let Some(worn) = lists(e, ["HandItems", "ArmorItems"]) {
        e.insert("Equipment", list(worn));
    }
    if let Some(chances) = lists(e, ["HandDropChances", "ArmorDropChances"]) {
        e.insert("DropChances", list(chances));
    }
    if let Some(Tag::Float(health)) = e.get("Health") {
        let health = *health;
        #[allow(clippy::cast_possible_truncation)] // A few hundred at most.
        let whole = short(health.ceil() as i64);
        if era.since(6) {
            e.insert("HealF", Tag::Float(health));
        }
        e.insert("Health", whole);
    }
    if matches!(path, "horse" | "donkey" | "mule" | "zombie_horse" | "skeleton_horse") && !era.since(8) {
        e.insert("Saddle", Tag::Byte(i8::from(e.contains_key("SaddleItem"))));
    }
    // Up to 1.7 a frame and a painting were kept by the block behind them.
    if matches!(path, "item_frame" | "painting") && !era.since(8) {
        let facing = int(e, "Facing").rem_euclid(4);
        let [dx, dz] = [[0, 1], [-1, 0], [0, -1], [1, 0]][usize::try_from(facing).unwrap_or(0)];
        for (key, by) in [("TileX", dx), ("TileZ", dz)] {
            let v = int(e, key) - by;
            e.insert(key, Tag::Int(i32::try_from(v).unwrap_or(0)));
        }
        e.remove("Facing");
        e.insert("Direction", byte(facing));
        if let Some(turn) = e.get_i64("ItemRotation") {
            e.insert("ItemRotation", byte(turn / 2));
        }
    }
}

/// Riders: in a list of what they ride since 1.9, before holding what they ride.
fn riders(e: &mut Compound, era: Era, report: &mut Report) {
    let Some(Tag::List(all)) = e.remove("Passengers") else { return };
    let mut converted: Vec<Compound> = Vec::new();
    for r in all.iter().filter_map(Tag::as_compound) {
        let mut r = r.clone();
        if entity(&mut r, era, report) {
            converted.push(r);
        }
    }
    if era.since(9) {
        if !converted.is_empty() {
            e.insert("Passengers", list(converted.into_iter().map(Tag::Compound).collect()));
        }
        return;
    }
    if converted.len() > 1 {
        report.lose("more than one rider");
    }
    if let Some(mut rider) = converted.into_iter().next() {
        // The lowest of those it may already carry rides this one.
        fn under(rider: &mut Compound, vehicle: Compound) {
            match rider.get_mut("Riding") {
                Some(Tag::Compound(next)) => under(next, vehicle),
                _ => _ = rider.insert("Riding", Tag::Compound(vehicle)),
            }
        }
        under(&mut rider, std::mem::take(e));
        *e = rider;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::old;

    fn snbt(s: &str) -> Compound {
        match cubit_nbt::snbt::parse(s) {
            Ok(Tag::Compound(c)) => c,
            other => panic!("{s}: {other:?}"),
        }
    }

    fn sorted(c: &Compound) -> String {
        let mut keys: Vec<String> = c.iter().map(|(k, _)| k.to_string()).collect();
        keys.sort();
        let parts = keys.iter().map(|k| {
            let v = c.get(k.as_str()).unwrap();
            let text = match v {
                Tag::Compound(c) => sorted(c),
                Tag::List(l) => {
                    format!(
                        "[{}]",
                        l.iter()
                            .map(|t| t.as_compound().map_or_else(|| cubit_nbt::snbt::to_snbt(t), sorted))
                            .collect::<Vec<_>>()
                            .join(",")
                    )
                }
                other => cubit_nbt::snbt::to_snbt(other),
            };
            format!("{k}:{text}")
        });
        format!("{{{}}}", parts.collect::<Vec<_>>().join(","))
    }

    /// The data version a chunk of the era would say.
    fn version(era: Era) -> i32 {
        [0, 0, 0, 0, 0, 0, 0, 0, 0, 184, 512, 922, 1343][usize::from(era.minor())]
    }

    /// What is put into an era's form and upgraded again is what it was.
    #[test]
    fn data_goes_back_and_comes_again() {
        let items = [
            r#"{id:"minecraft:red_wool",Count:3b}"#,
            r#"{id:"minecraft:iron_sword",Count:1b,tag:{Damage:7,display:{Name:'{"text":"Blade"}'},Enchantments:[{id:"minecraft:sharpness",lvl:3s}]}}"#,
            r#"{id:"minecraft:splash_potion",Count:1b,tag:{Potion:"minecraft:healing"}}"#,
            r#"{id:"minecraft:potion",Count:1b,tag:{Potion:"minecraft:long_night_vision"}}"#,
            r#"{id:"minecraft:creeper_spawn_egg",Count:1b,tag:{EntityTag:{id:"minecraft:creeper"}}}"#,
            r#"{id:"minecraft:filled_map",Count:1b,tag:{map:5}}"#,
            r#"{id:"minecraft:red_bed",Count:1b}"#,
            r#"{id:"minecraft:lapis_lazuli",Count:9b}"#,
            r#"{id:"minecraft:charcoal",Count:2b}"#,
            r#"{id:"minecraft:melon_slice",Count:2b}"#,
            r#"{id:"minecraft:wither_skeleton_skull",Count:1b}"#,
        ];
        for minor in [7, 8, 9, 10, 11, 12] {
            let era = Era::test(minor);
            for text in items {
                let was = snbt(text);
                let mut it = was.clone();
                let mut r = Report::default();
                assert!(item(&mut it, era, &mut r) && r.lost.is_empty(), "1.{minor}: {text}: {:?}", r.lost);
                let there = sorted(&it);
                old::item(&mut it, version(era));
                legacy::item(&mut it, &mut Report::default());
                assert_eq!(sorted(&it), sorted(&was), "1.{minor} by way of {there}");
            }
        }
        let entities = [
            r#"{id:"minecraft:pig",Health:7.0f,CustomName:'{"text":"Bob"}'}"#,
            r#"{id:"minecraft:wither_skeleton",Health:20.0f,HandItems:[{id:"minecraft:bow",Count:1b,tag:{Damage:1}},{}],ArmorItems:[{},{},{},{id:"minecraft:iron_helmet",Count:1b,tag:{Damage:0}}]}"#,
            r#"{id:"minecraft:spider",Health:16.0f,Passengers:[{id:"minecraft:skeleton",Health:20.0f}]}"#,
            r#"{id:"minecraft:donkey",Health:20.0f,Tame:1b}"#,
            r#"{id:"minecraft:painting",Motive:"minecraft:skull_and_roses",Facing:1b,TileX:5,TileY:6,TileZ:7}"#,
            r#"{id:"minecraft:item_frame",Facing:4b,ItemRotation:2b,TileX:5,TileY:6,TileZ:7,Item:{id:"minecraft:red_wool",Count:1b}}"#,
            r#"{id:"minecraft:falling_block",BlockState:{Name:"minecraft:red_sand"}}"#,
            r#"{id:"minecraft:chest_minecart",Items:[{id:"minecraft:stone",Count:1b,Slot:3b}]}"#,
            r#"{id:"minecraft:wolf",Health:8.0f,CollarColor:14b}"#,
        ];
        // Numbers and empties an upgrade leaves behind or adds.
        let same = |c: &Compound| {
            let mut c = c.clone();
            for key in ["SkeletonType", "Type", "Saddle"] {
                c.remove(key);
            }
            sorted(&c).replace(r#",HandDropChances:[0.085f,0.0f]"#, "")
        };
        for minor in [7, 8, 9, 10, 11, 12] {
            let era = Era::test(minor);
            for text in entities {
                let was = snbt(text);
                let mut e = was.clone();
                let mut r = Report::default();
                assert!(entity(&mut e, era, &mut r) && r.lost.is_empty(), "1.{minor}: {text}: {:?}", r.lost);
                let there = sorted(&e);
                old::entity(&mut e, version(era));
                legacy::entity(&mut e, &mut Report::default());
                assert_eq!(same(&e), same(&was), "1.{minor} by way of {there}");
            }
        }
    }

    #[test]
    fn what_an_era_lacks_is_named() {
        let mut r = Report::default();
        let mut chest = snbt(
            r#"{id:"minecraft:chest",Items:[{id:"minecraft:trident",Count:1b,Slot:0b},{id:"minecraft:shield",Count:1b,Slot:1b},{id:"minecraft:apple",Count:1b,Slot:2b}]}"#,
        );
        assert!(block_entity(&mut chest, Era::test(8), &mut r));
        assert_eq!(chest.get_str("id"), Some("Chest"));
        assert_eq!(chest.get_list("Items").map(List::len), Some(1));
        assert_eq!(r.lost.len(), 2, "{:?}", r.lost);
        assert!(!entity(&mut snbt(r#"{id:"minecraft:shulker"}"#), Era::test(8), &mut r));
    }
}
