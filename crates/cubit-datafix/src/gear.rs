//! The parts of items that have forms of their own in each version:
//! attribute modifiers (entities' too), the blocks an item works on in
//! adventure mode, effects, stews, fish in buckets, hives, pots and locks.
//!
//! Every form is the game's own, measured by `tools/gate/upgrade.mjs`.

use cubit_nbt::{Compound, Tag};

use crate::held::{
    bees_down, bees_up, lock_down, lock_text, lock_up, owner_id_down, owner_id_up, sides_down, sides_up,
};
use crate::steps::{
    attribute_grouped, attribute_name_down, attribute_name_up, attribute_ungrouped, components_mut,
    effect_down, effect_id, effect_number, effect_up, uuid_down, uuid_ints, uuid_of, uuid_text, uuid_up,
};
use crate::{Report, list, string, text};

/// Dyes by the number a shield's and a banner's colour has.
const DYES: [&str; 16] = [
    "white",
    "orange",
    "magenta",
    "light_blue",
    "yellow",
    "lime",
    "pink",
    "gray",
    "light_gray",
    "cyan",
    "purple",
    "blue",
    "brown",
    "green",
    "red",
    "black",
];

/// A list of compounds with each changed, those `f` gives up left out.
fn mapped(tag: &Tag, mut f: impl FnMut(&Compound) -> Option<Compound>) -> Tag {
    let Tag::List(l) = tag else { return list(Vec::new()) };
    list(l.iter().filter_map(Tag::as_compound).filter_map(&mut f).map(Tag::Compound).collect())
}

// ----- Attribute modifiers

/// What a modifier does, by its number before 1.20.5 (items) and 1.21 (entities).
const OPERATIONS: [&str; 3] = ["add_value", "add_multiplied_base", "add_multiplied_total"];

/// The game's own modifiers by the UUID they had before 1.21, and their name
/// since (`data/modifiers.txt`, as the 26.3 server upgrades each).
fn known_modifiers() -> impl Iterator<Item = (u128, &'static str)> {
    include_str!("../data/modifiers.txt").lines().filter(|l| !l.starts_with('#')).filter_map(|l| {
        let (uuid, name) = l.split_once('\t')?;
        Some((u128::from_str_radix(&uuid.replace('-', ""), 16).ok()?, name))
    })
}

fn modifier_id(uuid: u128) -> String {
    let known = known_modifiers().find(|(n, _)| *n == uuid).map(|(_, name)| name.to_owned());
    known.unwrap_or_else(|| format!("minecraft:{}", uuid_text(uuid)))
}

/// A UUID for a modifier named `id`: the game's own, the one the name is, or one made of the name.
fn modifier_uuid(id: &str) -> u128 {
    if let Some((n, _)) = known_modifiers().find(|(_, name)| *name == id) {
        return n;
    }
    let path = id.split_once(':').map_or(id, |(_, p)| p);
    if path.len() == 36
        && let Ok(n) = u128::from_str_radix(&path.replace('-', ""), 16)
    {
        return n;
    }
    // FNV-1a over the name: the same name is the same modifier.
    id.bytes().fold(0x6c62_272e_07bb_0142_62b8_2175_6295_c58d, |h: u128, b| {
        (h ^ u128::from(b)).wrapping_mul(0x0100_0000_0000_0000_0000_013b)
    })
}

fn operation_up(n: Option<i64>) -> Tag {
    string(OPERATIONS[usize::try_from(n.unwrap_or(0)).ok().filter(|n| *n < 3).unwrap_or(0)])
}

fn operation_down(name: Option<&str>) -> Tag {
    let n = OPERATIONS.iter().position(|o| Some(*o) == name).unwrap_or(0);
    Tag::Int(i32::try_from(n).unwrap_or(0))
}

fn amount(m: &Compound, key: &str) -> Tag {
    m.get(key).cloned().unwrap_or(Tag::Double(0.0))
}

/// Modifiers the game gave a UUID of its own each time, known by their `Name` before 1.21.
const BY_NAME: [(&str, &str); 5] = [
    ("Random spawn bonus", "minecraft:random_spawn_bonus"),
    ("Random zombie-spawn bonus", "minecraft:zombie_random_spawn_bonus"),
    ("Leader zombie bonus", "minecraft:leader_zombie_bonus"),
    ("Zombie reinforcement callee charge", "minecraft:reinforcement_callee_charge"),
    ("Zombie reinforcement caller charge", "minecraft:reinforcement_caller_charge"),
];

/// 1.21: an entity's `[{UUID, Name, Amount, Operation}]` as `[{id, amount, operation}]`.
/// Two that take the same id become one of both amounts.
pub(crate) fn entity_modifiers_up(modifiers: &Tag) -> Tag {
    let Tag::List(modifiers) = modifiers else { return list(Vec::new()) };
    let mut out: Vec<(String, f64, Tag)> = Vec::new();
    for m in modifiers.iter().filter_map(Tag::as_compound) {
        let named =
            BY_NAME.iter().find(|(n, _)| m.get_str("Name") == Some(n)).map(|(_, id)| (*id).to_owned());
        let Some(id) = named.or_else(|| uuid_of(m.get("UUID")).map(modifier_id)) else { continue };
        let amount = m.get("Amount").and_then(Tag::as_f64).unwrap_or(0.0);
        match out.iter_mut().find(|(known, ..)| *known == id) {
            Some((_, sum, _)) => *sum += amount,
            None => out.push((id, amount, operation_up(m.get_i64("Operation")))),
        }
    }
    let out = out.into_iter().map(|(id, amount, operation)| {
        let mut c = Compound::new();
        c.insert("id", string(id));
        c.insert("amount", Tag::Double(amount));
        c.insert("operation", operation);
        Tag::Compound(c)
    });
    list(out.collect())
}

pub(crate) fn entity_modifiers_down(modifiers: &Tag) -> Tag {
    mapped(modifiers, |m| {
        let id = m.get_str("id")?;
        let mut c = Compound::new();
        c.insert("UUID", uuid_ints(modifier_uuid(id)));
        c.insert("Name", string(BY_NAME.iter().find(|(_, i)| *i == id).map_or(id, |(n, _)| n)));
        c.insert("Amount", amount(m, "amount"));
        c.insert("Operation", operation_down(m.get_str("operation")));
        Some(c)
    })
}

/// Changes how the modifiers of an entity's attributes keep their UUID, before 1.21.
fn entity_modifier_uuids(data: &mut Compound, way: fn(&mut Compound, &str)) {
    let Some(attributes) = data.get("Attributes").cloned() else { return };
    let attributes = mapped(&attributes, |a| {
        let mut a = a.clone();
        if let Some(m) = a.get("Modifiers").cloned() {
            let m = mapped(&m, |m| {
                let mut m = m.clone();
                way(&mut m, "UUID");
                Some(m)
            });
            a.insert("Modifiers", m);
        }
        Some(a)
    });
    data.insert("Attributes", attributes);
}

pub(crate) fn entity_modifiers_1_16_up(data: &mut Compound, _: &mut Report) {
    entity_modifier_uuids(data, uuid_up);
}

pub(crate) fn entity_modifiers_1_16_down(data: &mut Compound, _: &mut Report) {
    entity_modifier_uuids(data, uuid_down);
}

// ----- 1.16

fn tag_mut(item: &mut Compound) -> Option<&mut Compound> {
    match item.get_mut("tag") {
        Some(Tag::Compound(t)) => Some(t),
        _ => None,
    }
}

fn item_modifiers(tag: &mut Compound, uuid: fn(&mut Compound, &str), name: fn(&str) -> String) {
    if let Some(m) = tag.get("AttributeModifiers").cloned() {
        let m = mapped(&m, |m| {
            let mut m = m.clone();
            uuid(&mut m, "UUID");
            if let Some(name) = m.get_str("AttributeName").map(name) {
                m.insert("AttributeName", string(name));
            }
            Some(m)
        });
        tag.insert("AttributeModifiers", m);
    }
}

/// A head's owner and attribute modifiers: UUIDs as ints, attribute names in snake case.
pub(crate) fn item_1_16_up(item: &mut Compound, _: &mut Report) {
    if let Some(tag) = tag_mut(item) {
        owner_id_up(tag);
        item_modifiers(tag, uuid_up, attribute_name_up);
    }
}

pub(crate) fn item_1_16_down(item: &mut Compound, _: &mut Report) {
    if let Some(tag) = tag_mut(item) {
        owner_id_down(tag);
        item_modifiers(tag, uuid_down, attribute_name_down);
    }
}

// ----- 1.20.2

fn is_stew(item: &Compound) -> bool {
    item.get_str("id") == Some("minecraft:suspicious_stew")
}

/// Effects of potions and stews by name.
pub(crate) fn item_1_20_2_up(item: &mut Compound, report: &mut Report) {
    let stew = is_stew(item);
    let Some(tag) = tag_mut(item) else { return };
    if let Some(e) = tag.remove("CustomPotionEffects") {
        tag.insert("custom_potion_effects", mapped(&e, |e| effect_up(e, report)));
    }
    if stew && let Some(e) = tag.remove("Effects") {
        let e = mapped(&e, |e| {
            let mut c = Compound::new();
            c.insert("id", string(effect_id(e.get_i64("EffectId")?)?));
            if let Some(d) = e.get("EffectDuration") {
                c.insert("duration", d.clone());
            }
            Some(c)
        });
        tag.insert("effects", e);
    }
}

pub(crate) fn item_1_20_2_down(item: &mut Compound, report: &mut Report) {
    let stew = is_stew(item);
    let Some(tag) = tag_mut(item) else { return };
    if let Some(e) = tag.remove("custom_potion_effects") {
        tag.insert("CustomPotionEffects", mapped(&e, |e| effect_down(e, report)));
    }
    if stew && let Some(e) = tag.remove("effects") {
        let e = mapped(&e, |e| {
            let mut c = Compound::new();
            c.insert("EffectId", Tag::Int(effect_number(e.get_str("id")?)?));
            // What a stew's effect lasts when it does not say.
            c.insert("EffectDuration", e.get("duration").cloned().unwrap_or(Tag::Int(160)));
            Some(c)
        });
        tag.insert("Effects", e);
    }
}

// ----- 1.20.5: tags into components

/// What a mob in a bucket keeps of itself, at the top of the bucket's tag before 1.20.5.
const IN_BUCKET: [&str; 10] = [
    "NoAI",
    "Silent",
    "NoGravity",
    "Glowing",
    "Invulnerable",
    "Health",
    "Age",
    "Variant",
    "HuntingCooldown",
    "BucketVariantTag",
];

const MOB_BUCKETS: [&str; 6] = [
    "minecraft:pufferfish_bucket",
    "minecraft:salmon_bucket",
    "minecraft:cod_bucket",
    "minecraft:tropical_fish_bucket",
    "minecraft:axolotl_bucket",
    "minecraft:tadpole_bucket",
];

/// The adventure mode lists: before 1.20.5, since, and their bit of `HideFlags`.
const ADVENTURE: [(&str, &str, i64); 2] =
    [("CanDestroy", "can_break", 8), ("CanPlaceOn", "can_place_on", 16)];

fn shown(c: &mut Compound, hidden: bool) {
    if hidden {
        c.insert("show_in_tooltip", Tag::Byte(0));
    }
}

/// Moves the parts of `tag` this file knows into components. `hide` is `HideFlags`.
pub(crate) fn into_components(id: &str, tag: &mut Compound, hide: i64, c: &mut Compound) {
    if let Some(m) = tag.remove("AttributeModifiers") {
        let modifiers = mapped(&m, |m| {
            let mut out = Compound::new();
            out.insert("type", m.get("AttributeName")?.clone());
            out.insert("uuid", m.get("UUID")?.clone());
            out.insert("name", m.get("Name").cloned().unwrap_or_else(|| string("")));
            out.insert("amount", amount(m, "Amount"));
            out.insert("operation", operation_up(m.get_i64("Operation")));
            if let Some(slot) = m.get("Slot") {
                out.insert("slot", slot.clone());
            }
            Some(out)
        });
        let mut all = Compound::new();
        all.insert("modifiers", modifiers);
        shown(&mut all, hide & 2 != 0);
        c.insert("minecraft:attribute_modifiers", Tag::Compound(all));
    }
    for (key, name, bit) in ADVENTURE {
        if let Some(Tag::List(blocks)) = tag.remove(key) {
            let mut all = Compound::new();
            all.insert("predicates", list(blocks.iter().filter_map(block_predicate).collect()));
            shown(&mut all, hide & bit != 0);
            c.insert(format!("minecraft:{name}").as_str(), Tag::Compound(all));
        }
    }
    if let Some(e) = tag.remove("custom_potion_effects") {
        let mut p = c.get_compound("minecraft:potion_contents").cloned().unwrap_or_default();
        p.insert("custom_effects", e);
        c.insert("minecraft:potion_contents", Tag::Compound(p));
    }
    if id == "minecraft:suspicious_stew"
        && let Some(e) = tag.remove("effects")
    {
        c.insert("minecraft:suspicious_stew_effects", e);
    }
    if let Some(r) = tag.remove("Recipes") {
        c.insert("minecraft:recipes", r);
    }
    if let Some(s) = tag.remove("BlockStateTag") {
        c.insert("minecraft:block_state", s);
    }
    if MOB_BUCKETS.contains(&id) {
        let mut kept = Compound::new();
        for key in IN_BUCKET {
            if let Some(v) = tag.remove(key) {
                kept.insert(key, v);
            }
        }
        if !kept.is_empty() {
            c.insert("minecraft:bucket_entity_data", Tag::Compound(kept));
        }
    }
}

/// `minecraft:oak_log[axis=x]{nbt}` as `{blocks, state, nbt}`.
fn block_predicate(tag: &Tag) -> Option<Tag> {
    let text = tag.as_str()?;
    let (block, nbt) = text.split_once('{').map_or((text, None), |(b, n)| (b, Some(format!("{{{n}"))));
    let (name, state) = block.split_once('[').map_or((block, ""), |(n, s)| (n, s.trim_end_matches(']')));
    let mut c = Compound::new();
    c.insert("blocks", string(name));
    if !state.is_empty() {
        let mut properties = Compound::new();
        for (k, v) in state.split(',').filter_map(|p| p.split_once('=')) {
            properties.insert(k.trim(), string(v.trim()));
        }
        c.insert("state", Tag::Compound(properties));
    }
    if let Some(nbt) = nbt {
        c.insert("nbt", string(nbt));
    }
    Some(Tag::Compound(c))
}

/// [`block_predicate`] the other way: one text per block it names.
fn predicate_blocks(p: &Compound, report: &mut Report) -> Vec<Tag> {
    let names: Vec<String> = match p.get("blocks") {
        Some(Tag::List(l)) => l.iter().filter_map(|t| t.as_str().map(str::to_owned)).collect(),
        Some(t) => t.as_str().map(str::to_owned).into_iter().collect(),
        None => Vec::new(),
    };
    let state: Vec<String> = p
        .get_compound("state")
        .map(|s| s.iter().filter_map(|(k, v)| Some(format!("{}={}", k.as_str()?, v.as_str()?))).collect())
        .unwrap_or_default();
    let state = if state.is_empty() { String::new() } else { format!("[{}]", state.join(",")) };
    let nbt = p.get_str("nbt").unwrap_or_default();
    if names.is_empty() {
        report.lose("an adventure mode rule without blocks");
    }
    names.iter().map(|n| string(format!("{n}{state}{nbt}"))).collect()
}

/// Takes a component this file knows back into `tag`; false for any other.
pub(crate) fn from_component(
    (id, name): (&str, &str),
    value: &Tag,
    tag: &mut Compound,
    hide: &mut i64,
    report: &mut Report,
) -> bool {
    let hidden = value.as_compound().and_then(|c| c.get_i64("show_in_tooltip")) == Some(0);
    match (name, value) {
        ("attribute_modifiers", Tag::Compound(all)) => {
            let modifiers = all.get("modifiers").cloned().unwrap_or_else(|| list(Vec::new()));
            let modifiers = mapped(&modifiers, |m| {
                let mut out = Compound::new();
                out.insert("AttributeName", m.get("type")?.clone());
                out.insert("UUID", m.get("uuid")?.clone());
                out.insert("Name", m.get("name").cloned().unwrap_or_else(|| string("")));
                out.insert("Amount", amount(m, "amount"));
                out.insert("Operation", operation_down(m.get_str("operation")));
                match m.get_str("slot") {
                    None | Some("any") => {}
                    Some(slot @ ("mainhand" | "offhand" | "feet" | "legs" | "chest" | "head")) => {
                        out.insert("Slot", string(slot));
                    }
                    Some(slot) => report.lose(format!("an attribute modifier for the slots {slot}")),
                }
                Some(out)
            });
            tag.insert("AttributeModifiers", modifiers);
            if hidden {
                *hide |= 2;
            }
        }
        ("can_break" | "can_place_on", Tag::Compound(all)) => {
            let rules: Vec<Compound> = match all.get_list("predicates") {
                Some(l) => l.iter().filter_map(Tag::as_compound).cloned().collect(),
                None => vec![all.clone()],
            };
            let blocks = rules.iter().flat_map(|p| predicate_blocks(p, report)).collect();
            if let Some((key, _, bit)) = ADVENTURE.iter().find(|(_, n, _)| *n == name) {
                tag.insert(*key, list(blocks));
                if hidden {
                    *hide |= bit;
                }
            }
        }
        ("suspicious_stew_effects", e) => _ = tag.insert("effects", e.clone()),
        ("recipes", r) => _ = tag.insert("Recipes", r.clone()),
        ("block_state", s) => _ = tag.insert("BlockStateTag", s.clone()),
        ("bucket_entity_data", Tag::Compound(kept)) if MOB_BUCKETS.contains(&id) => {
            for (k, v) in kept.iter() {
                tag.insert(k.clone(), v.clone());
            }
        }
        _ => return false,
    }
    true
}

/// Components that are parts of an item's `BlockEntityTag` before 1.20.5
/// ([`block_data_from_components`]).
pub(crate) const BLOCK_DATA: [&str; 5] =
    ["base_color", "container_loot", "pot_decorations", "note_block_sound", "bees"];

/// Parts of the block data that only changed their place.
const MOVED: [(&str, &str); 2] = [("sherds", "pot_decorations"), ("note_block_sound", "note_block_sound")];

/// The parts of an item's block data that have components of their own.
pub(crate) fn block_data_into_components(bet: &mut Compound, c: &mut Compound) {
    if let Some(colour) = bet.remove("Base").and_then(|t| usize::try_from(t.as_i64()?).ok()) {
        c.insert("minecraft:base_color", string(DYES[colour.min(15)]));
    }
    if let Some(table) = bet.remove("LootTable") {
        let mut loot = Compound::new();
        loot.insert("loot_table", table);
        if let Some(seed) = bet.remove("LootTableSeed").filter(|s| s.as_i64() != Some(0)) {
            loot.insert("seed", seed);
        }
        c.insert("minecraft:container_loot", Tag::Compound(loot));
    }
    if let Some(bees) = bet.remove("Bees") {
        c.insert("minecraft:bees", bees_up(&bees));
    }
    for (key, name) in MOVED {
        if let Some(v) = bet.remove(key) {
            c.insert(format!("minecraft:{name}").as_str(), v);
        }
    }
}

/// [`block_data_into_components`] the other way.
pub(crate) fn block_data_from_components(components: &Compound, bet: &mut Compound) {
    let colour = components.get_str("minecraft:base_color");
    if let Some(n) = colour.and_then(|d| DYES.iter().position(|x| *x == d)) {
        bet.insert("Base", Tag::Int(i32::try_from(n).unwrap_or(0)));
    }
    if let Some(loot) = components.get_compound("minecraft:container_loot") {
        for (name, key) in [("loot_table", "LootTable"), ("seed", "LootTableSeed")] {
            if let Some(v) = loot.get(name) {
                bet.insert(key, v.clone());
            }
        }
    }
    for (key, name) in MOVED {
        if let Some(v) = components.get(format!("minecraft:{name}").as_str()) {
            bet.insert(key, v.clone());
        }
    }
    if let Some(bees) = components.get("minecraft:bees") {
        bet.insert("Bees", bees_down(bees));
    }
}

// ----- 1.21, 1.21.2 and 1.21.5: components

fn map_modifiers(item: &mut Compound, f: impl FnMut(&Compound) -> Option<Compound>) {
    if let Some(Tag::Compound(all)) =
        components_mut(item).and_then(|c| c.get_mut("minecraft:attribute_modifiers"))
        && let Some(m) = all.get("modifiers").cloned()
    {
        all.insert("modifiers", mapped(&m, f));
    }
}

/// 1.21: a modifier by its name alone.
pub(crate) fn item_1_21_up(item: &mut Compound, _: &mut Report) {
    map_modifiers(item, |m| {
        let mut m = m.clone();
        m.remove("name");
        if let Some(n) = uuid_of(m.remove("uuid").as_ref()) {
            m.insert("id", string(modifier_id(n)));
        }
        Some(m)
    });
}

pub(crate) fn item_1_21_down(item: &mut Compound, _: &mut Report) {
    map_modifiers(item, |m| {
        let mut m = m.clone();
        let id = m.remove("id")?.as_str()?.to_owned();
        m.insert("uuid", uuid_ints(modifier_uuid(&id)));
        m.insert("name", string(id));
        Some(m)
    });
}

fn modifier_types(item: &mut Compound, name: fn(&str) -> String) {
    map_modifiers(item, |m| {
        let mut m = m.clone();
        let name = name(m.get_str("type")?);
        m.insert("type", string(name));
        Some(m)
    });
}

/// 1.21.2: attribute names without their group, a lock as an item predicate.
pub(crate) fn item_1_21_2_up(item: &mut Compound, _: &mut Report) {
    modifier_types(item, attribute_ungrouped);
    if let Some(c) = components_mut(item)
        && let Some(lock) = c.remove("minecraft:lock").and_then(|l| lock_up(&l))
    {
        c.insert("minecraft:lock", lock);
    }
}

pub(crate) fn item_1_21_2_down(item: &mut Compound, report: &mut Report) {
    modifier_types(item, attribute_grouped);
    if let Some(c) = components_mut(item)
        && let Some(lock) = c.remove("minecraft:lock")
    {
        match lock_down(&lock) {
            Some(lock) => _ = c.insert("minecraft:lock", lock),
            None => report.lose("a lock that asks for more than an item's name"),
        }
    }
}

const POT: &str = "minecraft:pot_decorations";

/// 26.3: a pot's sides by name.
pub(crate) fn pot_item_up(item: &mut Compound, _: &mut Report) {
    if let Some(c) = components_mut(item)
        && let Some(sides) = c.get(POT).map(|s| sides_up(Some(s)))
    {
        c.insert(POT, sides);
    }
}

pub(crate) fn pot_item_down(item: &mut Compound, _: &mut Report) {
    if let Some(c) = components_mut(item)
        && let Some(sides) = c.get(POT).map(sides_down)
    {
        c.insert(POT, sides);
    }
}

/// Shapes of tropical fish by the low half of their number, which is size and pattern.
const FISH: [(i32, &str); 12] = [
    (0, "kob"),
    (256, "sunstreak"),
    (512, "snooper"),
    (768, "dasher"),
    (1024, "brinely"),
    (1280, "spotty"),
    (1, "flopper"),
    (257, "stripey"),
    (513, "glitter"),
    (769, "blockfish"),
    (1025, "betty"),
    (1281, "clayfish"),
];
const FISH_PARTS: [&str; 3] = [
    "minecraft:tropical_fish/pattern",
    "minecraft:tropical_fish/base_color",
    "minecraft:tropical_fish/pattern_color",
];

/// The axolotls in a bucket by their number before 1.21.5.
const AXOLOTLS: [&str; 5] = ["lucy", "wild", "gold", "cyan", "blue"];
const AXOLOTL: &str = "minecraft:axolotl/variant";

/// Components that are a list of their own since 1.21.5, and the key it was under.
const UNWRAPPED: [(&str, &str); 3] = [
    ("minecraft:attribute_modifiers", "modifiers"),
    ("minecraft:can_break", "predicates"),
    ("minecraft:can_place_on", "predicates"),
];

/// 1.21.5: lists of modifiers and of adventure mode rules on their own (what
/// hid them is in `tooltip_display`), a bucketed fish's look in components.
/// Runs once `show_in_tooltip` has been read.
pub(crate) fn item_1_21_5_up(id: &str, c: &mut Compound) {
    if id == "minecraft:axolotl_bucket"
        && let Some(Tag::Compound(kept)) = c.get_mut("minecraft:bucket_entity_data")
        && let Some(n) = kept.remove("Variant").and_then(|t| usize::try_from(t.as_i64()?).ok())
    {
        c.insert(AXOLOTL, string(AXOLOTLS.get(n).copied().unwrap_or("lucy")));
    }
    for (key, inner) in UNWRAPPED {
        if let Some(Tag::Compound(all)) = c.get(key).cloned() {
            c.insert(key, all.get(inner).cloned().unwrap_or_else(|| list(vec![Tag::Compound(all)])));
        }
    }
    lock_text(c.get_mut("minecraft:lock"), text::to_nbt);
    if let Some(Tag::Compound(kept)) = c.get_mut("minecraft:bucket_entity_data")
        && let Some(n) = kept.remove("BucketVariantTag").and_then(|t| i32::try_from(t.as_i64()?).ok())
    {
        let shape = FISH.iter().find(|(k, _)| *k == n & 0xffff).map_or("kob", |(_, s)| s);
        let dye = |shift: i32| DYES[usize::try_from((n >> shift) & 0xff).unwrap_or(0).min(15)];
        for (key, value) in FISH_PARTS.iter().zip([shape, dye(16), dye(24)]) {
            c.insert(*key, string(value));
        }
    }
}

pub(crate) fn item_1_21_5_down(c: &mut Compound) {
    if let Some(kind) = c.remove(AXOLOTL) {
        let n = AXOLOTLS.iter().position(|a| Some(*a) == kind.as_str()).unwrap_or(0);
        let mut kept = c.get_compound("minecraft:bucket_entity_data").cloned().unwrap_or_default();
        kept.insert("Variant", Tag::Int(i32::try_from(n).unwrap_or(0)));
        c.insert("minecraft:bucket_entity_data", Tag::Compound(kept));
    }
    for (key, inner) in UNWRAPPED {
        if let Some(l @ Tag::List(_)) = c.get(key).cloned() {
            let mut all = Compound::new();
            all.insert(inner, l);
            c.insert(key, Tag::Compound(all));
        }
    }
    lock_text(c.get_mut("minecraft:lock"), text::to_json);
    let [shape, base, pattern] = FISH_PARTS.map(|k| c.remove(k).and_then(|t| t.as_str().map(str::to_owned)));
    if let Some(shape) = shape {
        let dye = |d: Option<String>| {
            let n = d.and_then(|d| DYES.iter().position(|x| *x == d)).unwrap_or(0);
            i32::try_from(n).unwrap_or(0)
        };
        let n = FISH.iter().find(|(_, s)| *s == shape).map_or(0, |(k, _)| *k);
        let mut kept = c.get_compound("minecraft:bucket_entity_data").cloned().unwrap_or_default();
        kept.insert("BucketVariantTag", Tag::Int(n | (dye(base) << 16) | (dye(pattern) << 24)));
        c.insert("minecraft:bucket_entity_data", Tag::Compound(kept));
    }
}
