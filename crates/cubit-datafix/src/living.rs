//! Entities, in the form of each version: the steps of those kinds whose
//! own tags changed. Equipment, attributes, owners and names, which many
//! kinds have, are in [`crate::steps`].
//!
//! Every form is the game's own, measured by `tools/gate/upgrade.mjs`.

use cubit_nbt::{Compound, Tag};

use crate::held::{place_down, place_up, rename};
use crate::steps::{
    components_mut, effect_down, effect_up, uuid_down, uuid_ints, uuid_of, uuid_text, uuid_up,
};
use crate::{Report, list, string};

/// First data version of 1.20.3, which named a lit TNT's fuse anew.
pub(crate) const V1_20_3: i32 = 3698;

fn kind(data: &Compound) -> &str {
    data.get_str("id").and_then(|i| i.strip_prefix("minecraft:")).unwrap_or_default()
}

// ----- 1.16

/// A thrown potion's item under the name every thrown item has.
pub(crate) fn thrown_potion_up(data: &mut Compound, _: &mut Report) {
    if kind(data) == "potion" {
        rename(data, "Potion", "Item");
    }
}

pub(crate) fn thrown_potion_down(data: &mut Compound, _: &mut Report) {
    if kind(data) == "potion" {
        rename(data, "Item", "Potion");
    }
}

/// Who threw an item or shot what flies, by the kinds that kept it as
/// `{M, L}` (the first two names before 1.16 and since) and as two longs.
const THROWN: [(&str, &str, &[&str]); 4] = [
    ("Owner", "Owner", &["item", "shulker_bullet"]),
    ("Thrower", "Thrower", &["item"]),
    ("Target", "Target", &["shulker_bullet"]),
    (
        "owner",
        "Owner",
        &[
            "egg",
            "ender_pearl",
            "experience_bottle",
            "snowball",
            "potion",
            "splash_potion",
            "lingering_potion",
        ],
    ),
];
const SHOT: [&str; 5] = ["arrow", "spectral_arrow", "trident", "area_effect_cloud", "evoker_fangs"];

/// Whom a thing belongs to, whom an animal loves and who holds its lead, as four ints.
pub(crate) fn owners_up(data: &mut Compound, _: &mut Report) {
    uuid_up(data, "LoveCause");
    uuid_up(data, "ConversionPlayer");
    if SHOT.contains(&kind(data)) {
        uuid_up(data, "OwnerUUID");
        rename(data, "OwnerUUID", "Owner");
    }
    if let Some(Tag::Compound(leash)) = data.get_mut("Leash") {
        uuid_up(leash, "UUID");
    }
    for (old, new, kinds) in THROWN {
        if kinds.contains(&kind(data))
            && let Some(Tag::Compound(mut c)) = data.get(old).cloned()
        {
            data.remove(old);
            rename(&mut c, "M", "Most");
            rename(&mut c, "L", "Least");
            uuid_up(&mut c, "");
            if let Some(uuid) = c.remove("") {
                data.insert(new, uuid);
            }
        }
    }
}

pub(crate) fn owners_down(data: &mut Compound, _: &mut Report) {
    uuid_down(data, "LoveCause");
    uuid_down(data, "ConversionPlayer");
    if SHOT.contains(&kind(data)) {
        rename(data, "Owner", "OwnerUUID");
        uuid_down(data, "OwnerUUID");
    }
    if let Some(Tag::Compound(leash)) = data.get_mut("Leash") {
        uuid_down(leash, "UUID");
    }
    for (old, new, kinds) in THROWN {
        if kinds.contains(&kind(data))
            && let Some(uuid) = data.remove(new)
        {
            let mut c = Compound::new();
            c.insert("", uuid);
            uuid_down(&mut c, "");
            rename(&mut c, "Most", "M");
            rename(&mut c, "Least", "L");
            data.insert(old, Tag::Compound(c));
        }
    }
}

/// Which way a shulker looks is counted from the other side.
pub(crate) fn shulker_up(data: &mut Compound, _: &mut Report) {
    turn_shulker(data, -180.0);
}

pub(crate) fn shulker_down(data: &mut Compound, _: &mut Report) {
    turn_shulker(data, 180.0);
}

fn turn_shulker(data: &mut Compound, by: f32) {
    if kind(data) == "shulker"
        && let Some(Tag::List(r)) = data.get("Rotation")
        && let [Tag::Float(yaw), Tag::Float(pitch)] = r.iter().cloned().collect::<Vec<_>>()[..]
    {
        data.insert("Rotation", list(vec![Tag::Float(yaw + by), Tag::Float(pitch)]));
    }
}

/// Those a fox trusts, in a list of UUIDs.
pub(crate) fn fox_up(data: &mut Compound, _: &mut Report) {
    if kind(data) == "fox"
        && let Some(Tag::List(l)) = data.remove("TrustedUUIDs")
    {
        let trusted = l.iter().filter_map(|t| match t {
            Tag::String(s) => {
                u128::from_str_radix(&s.to_string_lossy().replace('-', ""), 16).ok().map(uuid_ints)
            }
            Tag::Compound(c) => {
                let mut c = c.clone();
                rename(&mut c, "M", "Most");
                rename(&mut c, "L", "Least");
                uuid_up(&mut c, "");
                c.remove("")
            }
            _ => None,
        });
        data.insert("Trusted", list(trusted.collect()));
    }
}

pub(crate) fn fox_down(data: &mut Compound, _: &mut Report) {
    if kind(data) == "fox"
        && let Some(Tag::List(l)) = data.remove("Trusted")
    {
        let trusted = l.iter().filter_map(|t| uuid_of(Some(t))).map(|n| string(uuid_text(n)));
        data.insert("TrustedUUIDs", list(trusted.collect()));
    }
}

// ----- 1.19: looks by name

/// The cats by `CatType`.
const CATS: [&str; 11] = [
    "tabby",
    "black",
    "red",
    "siamese",
    "british_shorthair",
    "calico",
    "persian",
    "ragdoll",
    "white",
    "jellie",
    "all_black",
];

pub(crate) fn variants_up(data: &mut Compound, _: &mut Report) {
    match kind(data) {
        "cat" => {
            if let Some(n) = data.remove("CatType").and_then(|t| usize::try_from(t.as_i64()?).ok()) {
                let name = CATS.get(n).copied().unwrap_or("tabby");
                data.insert("variant", string(format!("minecraft:{name}")));
            }
        }
        "painting" => {
            rename(data, "Motive", "variant");
            rename(data, "Facing", "facing");
        }
        // Every goat had both.
        "goat" => {
            for horn in ["HasLeftHorn", "HasRightHorn"] {
                if !data.contains_key(horn) {
                    data.insert(horn, Tag::Byte(1));
                }
            }
        }
        _ => {}
    }
}

pub(crate) fn variants_down(data: &mut Compound, _: &mut Report) {
    match kind(data) {
        "cat" => {
            if let Some(v) = data.remove("variant") {
                let name = v.as_str().map(|s| s.trim_start_matches("minecraft:")).unwrap_or_default();
                let n = CATS.iter().position(|c| *c == name).unwrap_or(0);
                data.insert("CatType", Tag::Int(i32::try_from(n).unwrap_or(0)));
            }
        }
        "painting" => {
            rename(data, "variant", "Motive");
            rename(data, "facing", "Facing");
        }
        "goat" => {
            data.remove("HasLeftHorn");
            data.remove("HasRightHorn");
        }
        _ => {}
    }
}

// ----- 1.20.2: effects by name

/// The effects of a cloud, an arrow and a brown mooshroom.
pub(crate) fn effects_by_name_up(data: &mut Compound, report: &mut Report) {
    for (from, to) in [("Effects", "effects"), ("CustomPotionEffects", "custom_potion_effects")] {
        if matches!(kind(data), "area_effect_cloud" | "arrow")
            && let Some(Tag::List(l)) = data.remove(from)
        {
            let l = l.iter().filter_map(|e| effect_up(e.as_compound()?, report)).map(Tag::Compound).collect();
            data.insert(to, list(l));
        }
    }
    if kind(data) == "mooshroom"
        && let Some(id) = data.remove("EffectId")
    {
        let mut e = Compound::new();
        e.insert("Id", id);
        if let Some(mut e) = effect_up(&e, report) {
            if let Some(d) = data.remove("EffectDuration") {
                e.insert("duration", d);
            }
            data.insert("stew_effects", list(vec![Tag::Compound(e)]));
        }
    }
}

pub(crate) fn effects_by_name_down(data: &mut Compound, report: &mut Report) {
    for (from, to) in [("effects", "Effects"), ("custom_potion_effects", "CustomPotionEffects")] {
        if matches!(kind(data), "area_effect_cloud" | "arrow")
            && let Some(Tag::List(l)) = data.remove(from)
        {
            let l =
                l.iter().filter_map(|e| effect_down(e.as_compound()?, report)).map(Tag::Compound).collect();
            data.insert(to, list(l));
        }
    }
    if kind(data) == "mooshroom"
        && let Some(Tag::List(l)) = data.remove("stew_effects")
        && let Some(e) = l.iter().next().and_then(Tag::as_compound).and_then(|e| effect_down(e, report))
    {
        for (from, to) in [("Id", "EffectId"), ("Duration", "EffectDuration")] {
            if let Some(v) = e.get(from) {
                data.insert(to, v.clone());
            }
        }
    }
}

// ----- 1.20.3

pub(crate) fn tnt_up(data: &mut Compound, _: &mut Report) {
    if kind(data) == "tnt" {
        rename(data, "Fuse", "fuse");
        let mut block = Compound::new();
        block.insert("Name", string("minecraft:tnt"));
        data.insert("block_state", Tag::Compound(block));
    }
}

pub(crate) fn tnt_down(data: &mut Compound, report: &mut Report) {
    if kind(data) == "tnt" {
        rename(data, "fuse", "Fuse");
        let block = data.remove("block_state");
        let name = block.as_ref().and_then(|b| b.as_compound()?.get_str("Name"));
        if name.is_some_and(|n| n != "minecraft:tnt") {
            report.lose("the block a lit TNT looks like");
        }
    }
}

// ----- 1.20.5: places as ints, what projectiles are

/// Places by their name before 1.20.5 and since, and whose they are (any entity's when none).
const PLACES: [(&str, &str, &[&str]); 6] = [
    ("HivePos", "hive_pos", &["bee"]),
    ("FlowerPos", "flower_pos", &["bee"]),
    ("BeamTarget", "beam_target", &["end_crystal"]),
    ("WanderTarget", "wander_target", &["wandering_trader"]),
    ("PatrolTarget", "patrol_target", &[]),
    ("Leash", "leash", &[]),
];

fn places(data: &mut Compound, way: fn(&mut Compound, &str, &str)) {
    for (old, new, kinds) in PLACES {
        if kinds.is_empty() || kinds.contains(&kind(data)) {
            way(data, old, new);
        }
    }
}

/// An item with nothing but its kind, as 1.20.5 writes one.
fn plain_item(id: &str) -> Compound {
    let mut item = Compound::new();
    item.insert("id", string(id));
    item.insert("count", Tag::Int(1));
    item
}

/// What a cloud's or an arrow's potion is made of, before 1.20.5 and since.
const POTION: [(&str, &str); 3] =
    [("Potion", "potion"), ("custom_potion_effects", "custom_effects"), ("Color", "custom_color")];

pub(crate) fn entity_1_20_5_up(data: &mut Compound, _: &mut Report) {
    places(data, place_up);
    // Tied to somebody, not to a fence.
    rename(data, "Leash", "leash");
    match kind(data) {
        "trident" => rename(data, "Trident", "item"),
        "arrow" if !data.contains_key("item") => {
            let mut contents = Compound::new();
            for (old, new) in POTION {
                if let Some(v) = data.remove(old) {
                    contents.insert(new, v);
                }
            }
            let mut item =
                plain_item(if contents.is_empty() { "minecraft:arrow" } else { "minecraft:tipped_arrow" });
            if !contents.is_empty() {
                let mut c = Compound::new();
                c.insert("minecraft:potion_contents", Tag::Compound(contents));
                item.insert("components", Tag::Compound(c));
            }
            data.insert("item", Tag::Compound(item));
        }
        "spectral_arrow" if !data.contains_key("item") => {
            data.insert("item", Tag::Compound(plain_item("minecraft:spectral_arrow")));
        }
        "area_effect_cloud" => {
            let mut contents = Compound::new();
            for (old, new) in [("Potion", "potion"), ("effects", "custom_effects"), ("Color", "custom_color")]
            {
                if let Some(v) = data.remove(old) {
                    contents.insert(new, v);
                }
            }
            if !contents.is_empty() {
                data.insert("potion_contents", Tag::Compound(contents));
            }
            if let Some(name) = data.get_str("Particle").map(str::to_owned) {
                let mut p = Compound::new();
                p.insert("type", string(name));
                data.insert("Particle", Tag::Compound(p));
            }
        }
        _ => {}
    }
    // A player may take one that does not say otherwise; before 1.9 it said so in `player`
    // (`AbstractArrowPickupFix`), 0 for a skeleton's.
    if matches!(kind(data), "arrow" | "spectral_arrow") && !data.contains_key("pickup") {
        let players = data.get_i64("player").is_none_or(|p| p != 0);
        data.insert("pickup", Tag::Byte(i8::from(players)));
        data.remove("player");
    }
    // An offer's second price says nothing where there is none.
    offers(data, |offer| {
        let none = offer.get_compound("buyB").is_some_and(|b| {
            b.is_empty() || b.get_str("id") == Some("minecraft:air") || b.get_i64("count") == Some(0)
        });
        if none {
            offer.remove("buyB");
        }
    });
}

pub(crate) fn entity_1_20_5_down(data: &mut Compound, report: &mut Report) {
    places(data, place_down);
    rename(data, "leash", "Leash");
    match kind(data) {
        "trident" => rename(data, "item", "Trident"),
        "arrow" => {
            if let Some(Tag::Compound(mut item)) = data.remove("item")
                && let Some(Tag::Compound(contents)) =
                    components_mut(&mut item).and_then(|c| c.remove("minecraft:potion_contents"))
            {
                for (old, new) in POTION {
                    if let Some(v) = contents.get(new) {
                        data.insert(old, v.clone());
                    }
                }
            }
        }
        "spectral_arrow" => _ = data.remove("item"),
        "area_effect_cloud" => {
            if let Some(Tag::Compound(contents)) = data.remove("potion_contents") {
                for (old, new) in
                    [("Potion", "potion"), ("effects", "custom_effects"), ("Color", "custom_color")]
                {
                    if let Some(v) = contents.get(new) {
                        data.insert(old, v.clone());
                    }
                }
            }
            if let Some(Tag::Compound(p)) = data.get("Particle").cloned() {
                data.remove("Particle");
                match p.get("type") {
                    Some(name) if p.len() == 1 => _ = data.insert("Particle", name.clone()),
                    _ => report.lose("a cloud's particle"),
                }
            }
        }
        _ => {}
    }
    offers(data, |offer| {
        if !offer.contains_key("buyB") {
            let mut none = Compound::new();
            none.insert("id", string("minecraft:air"));
            none.insert("Count", Tag::Byte(0));
            offer.insert("buyB", Tag::Compound(none));
        }
    });
}

fn offers(data: &mut Compound, change: impl Fn(&mut Compound)) {
    if let Some(Tag::Compound(all)) = data.get_mut("Offers")
        && let Some(Tag::List(recipes)) = all.get("Recipes").cloned()
    {
        let recipes = recipes.iter().map(|r| {
            let mut r = r.clone();
            if let Tag::Compound(r) = &mut r {
                change(r);
            }
            r
        });
        all.insert("Recipes", list(recipes.collect()));
    }
}

// ----- 1.21.5: places and sizes of single kinds

/// 1.21.2: kinds that look for a target as far as others, and a salmon's size.
const FOLLOWS: [(&str, f64, f64); 5] = [
    ("allay", 48.0, 16.0),
    ("bee", 48.0, 16.0),
    ("llama", 40.0, 16.0),
    ("villager", 48.0, 16.0),
    ("piglin_brute", 16.0, 12.0),
];

pub(crate) fn entity_1_21_2_up(data: &mut Compound, _: &mut Report) {
    if kind(data) == "salmon" && !data.contains_key("type") {
        data.insert("type", string("medium"));
    }
    if let Some((_, from, to)) = FOLLOWS.iter().find(|(k, ..)| *k == kind(data)).copied() {
        follow_range(data, ["attributes", "id", "base", "minecraft:follow_range"], from, to);
    }
}

/// How far a mob looks for a target, where it is what its kind had: `keys`
/// name the list of attributes, an attribute's name and base, and this one.
fn follow_range(data: &mut Compound, keys: [&str; 4], from: f64, to: f64) {
    let [all, name, base, follow] = keys;
    if let Some(Tag::List(attributes)) = data.get(all).cloned() {
        let attributes = attributes.iter().map(|a| {
            let mut a = a.clone();
            if let Tag::Compound(c) = &mut a
                && c.get_str(name) == Some(follow)
                && c.get(base).and_then(Tag::as_f64) == Some(from)
            {
                c.insert(base, Tag::Double(to));
            }
            a
        });
        data.insert(all, list(attributes.collect()));
    }
}

/// 1.16 had villagers look three times as far.
const VILLAGER: [&str; 4] = ["Attributes", "Name", "Base", "minecraft:generic.follow_range"];

pub(crate) fn villager_1_16_up(data: &mut Compound, _: &mut Report) {
    if kind(data) == "villager" {
        follow_range(data, VILLAGER, 16.0, 48.0);
    }
}

pub(crate) fn villager_1_16_down(data: &mut Compound, _: &mut Report) {
    if kind(data) == "villager" {
        follow_range(data, VILLAGER, 48.0, 16.0);
    }
}

pub(crate) fn entity_1_21_2_down(data: &mut Compound, report: &mut Report) {
    if kind(data) == "salmon"
        && data.remove("type").is_some_and(|t| t.as_str().is_some_and(|s| s != "medium"))
    {
        report.lose("the size of a salmon");
    }
}

/// Three numbers of one kind of entity (any's when none) that became a place.
const CORNERS: [(&str, [&str; 3], &str); 4] = [
    ("", ["SleepingX", "SleepingY", "SleepingZ"], "sleeping_pos"),
    ("phantom", ["AX", "AY", "AZ"], "anchor_pos"),
    ("turtle", ["HomePosX", "HomePosY", "HomePosZ"], "home_pos"),
    ("vex", ["BoundX", "BoundY", "BoundZ"], "bound_pos"),
];

const RENAMED: [(&str, &str, &str); 3] =
    [("phantom", "Size", "size"), ("turtle", "HasEgg", "has_egg"), ("vex", "LifeTicks", "life_ticks")];

pub(crate) fn places_1_21_5_up(data: &mut Compound, _: &mut Report) {
    for (_, keys, new) in
        CORNERS.iter().filter(|(k, ..)| k.is_empty() || *k == kind(data)).copied().collect::<Vec<_>>()
    {
        if let [Some(x), Some(y), Some(z)] =
            keys.map(|k| data.remove(k).and_then(|t| i32::try_from(t.as_i64()?).ok()))
        {
            data.insert(new, Tag::IntArray(vec![x, y, z]));
        }
    }
    for (_, old, new) in RENAMED.iter().filter(|(k, ..)| *k == kind(data)).copied().collect::<Vec<_>>() {
        rename(data, old, new);
    }
    if kind(data) == "turtle" {
        for key in ["TravelPosX", "TravelPosY", "TravelPosZ"] {
            data.remove(key);
        }
    }
    if kind(data) == "area_effect_cloud" {
        data.insert("potion_duration_scale", Tag::Float(0.25));
    }
}

pub(crate) fn places_1_21_5_down(data: &mut Compound, _: &mut Report) {
    for (_, keys, new) in
        CORNERS.iter().filter(|(k, ..)| k.is_empty() || *k == kind(data)).copied().collect::<Vec<_>>()
    {
        if let Some(Tag::IntArray(p)) = data.remove(new)
            && p.len() == 3
        {
            for (key, v) in keys.iter().zip(p) {
                data.insert(*key, Tag::Int(v));
            }
        }
    }
    for (_, old, new) in RENAMED.iter().filter(|(k, ..)| *k == kind(data)).copied().collect::<Vec<_>>() {
        rename(data, new, old);
    }
    if kind(data) == "turtle" {
        for key in ["TravelPosX", "TravelPosY", "TravelPosZ"] {
            data.insert(key, Tag::Int(0));
        }
    }
    if kind(data) == "area_effect_cloud" {
        data.remove("potion_duration_scale");
    }
}

// ----- 1.21.6 and 26.1

pub(crate) fn cloud_particle_up(data: &mut Compound, _: &mut Report) {
    if kind(data) == "area_effect_cloud" {
        rename(data, "Particle", "custom_particle");
    }
}

pub(crate) fn cloud_particle_down(data: &mut Compound, _: &mut Report) {
    if kind(data) == "area_effect_cloud" {
        rename(data, "custom_particle", "Particle");
    }
}

/// A villager whose trade is settled, so it keeps its looks in another biome.
pub(crate) fn villager_26_1_up(data: &mut Compound, _: &mut Report) {
    if matches!(kind(data), "villager" | "zombie_villager") {
        data.insert("VillagerDataFinalized", Tag::Byte(1));
    }
}

pub(crate) fn villager_26_1_down(data: &mut Compound, _: &mut Report) {
    data.remove("VillagerDataFinalized");
}
