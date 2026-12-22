//! The steps, each at the first release that stores data its way. A world
//! or file between releases (a snapshot) is treated as the release before.

use cubit_nbt::{Compound, Tag};

use crate::gear::{self, entity_modifiers_down, entity_modifiers_up};
use crate::held::{self, V1_18};
use crate::living::{self, V1_20_3};
use crate::{Report, Span, list, string, text};

/// First data versions of releases that changed how data is stored.
pub const V1_14: i32 = 1952;
pub const V1_16: i32 = 2566;
pub const V1_19: i32 = 3105;
pub const V1_19_4: i32 = 3337;
pub const V1_20: i32 = 3463;
/// The schema of 1.20.2's snapshots that named effects.
pub const V1_20_2: i32 = 3568;
pub const V1_20_5: i32 = 3837;
pub const V1_21: i32 = 3953;
pub const V1_21_2: i32 = 4080;
pub const V1_21_4: i32 = 4189;
pub const V1_21_5: i32 = 4325;
pub const V1_21_6: i32 = 4435;
pub const V1_21_11: i32 = 4671;
pub const V26_1: i32 = 4774;
pub const V26_2: i32 = 4903;
/// The 26.3 snapshot whose DataFixer (`SignsOpFlagFix`) marks every sign it
/// upgrades as allowed to use operator features.
pub const V26_3_SIGN_OPS: i32 = 5002;
/// The first version that stores default block states by name alone (`cubit_chunk::ID_PALETTE`).
pub const V26_3: i32 = 5009;
/// The first version with potions of freezing.
pub const V26_4: i32 = 5136;

/// Items renamed by a release, other than blocks (whose renames the block
/// registry knows): old id, new id, the release's data version.
const ITEM_RENAMES: [(&str, &str, i32); 7] = [
    ("minecraft:stone_slab", "minecraft:smooth_stone_slab", V1_14),
    ("minecraft:cactus_green", "minecraft:green_dye", V1_14),
    ("minecraft:rose_red", "minecraft:red_dye", V1_14),
    ("minecraft:dandelion_yellow", "minecraft:yellow_dye", V1_14),
    ("minecraft:zombie_pigman_spawn_egg", "minecraft:zombified_piglin_spawn_egg", V1_16),
    ("minecraft:scute", "minecraft:turtle_scute", V1_20_5),
    ("minecraft:sweeping", "minecraft:sweeping_edge", V1_20_5),
];

/// Every rename with its release, oldest first: the item renames above and
/// each block rename at the first block table with the new name but not the old.
fn renames() -> Vec<(&'static str, &'static str, i32)> {
    let mut all: Vec<(&str, &str, i32)> =
        ITEM_RENAMES.iter().filter(|r| !r.0.contains("sweeping")).copied().collect();
    let tables: Vec<i32> = cubit_registry::table_versions().collect();
    for (old, new) in cubit_registry::RENAMES {
        if let Some(&at) =
            tables.iter().find(|&&v| cubit_registry::knows(v, new) && !cubit_registry::knows(v, old))
        {
            all.push((old, new, at));
        }
    }
    all.sort_by_key(|r| r.2);
    all
}

fn rename(id: &str, span: Span) -> Option<String> {
    let mut id = id.to_owned();
    let mut changed = false;
    let all = renames();
    if span.from < span.to {
        for (old, new, at) in &all {
            if span.up(*at) && id == *old {
                id = (*new).to_owned();
                changed = true;
            }
        }
    } else {
        for (old, new, at) in all.iter().rev() {
            if span.down(*at) && id == *new {
                id = (*old).to_owned();
                changed = true;
            }
        }
    }
    changed.then_some(id)
}

/// An enchantment's id in the target version.
fn enchantment_id(id: &str, span: Span) -> String {
    let (old, new, at) = ITEM_RENAMES[6];
    if span.up(at) && id == old {
        new.to_owned()
    } else if span.down(at) && id == new {
        old.to_owned()
    } else {
        id.to_owned()
    }
}

// ----- running the steps ----------------------------------------------------

/// A step: the release it came with, how to go up past it, how to go down.
type Step = (i32, fn(&mut Compound, &mut Report), fn(&mut Compound, &mut Report));

fn run(data: &mut Compound, span: Span, report: &mut Report, steps: &[Step]) {
    if span.from < span.to {
        for (at, up, _) in steps {
            if span.up(*at) {
                up(data, report);
            }
        }
    } else {
        for (at, _, down) in steps.iter().rev() {
            if span.down(*at) {
                down(data, report);
            }
        }
    }
}

// ----- block entities ------------------------------------------------------

pub(crate) fn block_entity(data: &mut Compound, span: Span, report: &mut Report) {
    run(
        data,
        span,
        report,
        &[
            (V1_14, held::loot_up, held::loot_down),
            (V1_16, held::block_1_16_up, held::block_1_16_down),
            (V1_18, held::spawner_up, held::spawner_down),
            (V1_20, sign_up, sign_down),
            (V1_20, drop_listener, drop_listener),
            (V1_20_2, held::beacon_up, held::beacon_down),
            (V1_20_5, banner_up, banner_down),
            (V1_20_5, held::block_1_20_5_up, held::block_1_20_5_down),
            (V1_21, held::jukebox_up, held::jukebox_down),
            (V1_21_2, held::block_lock_up, held::block_lock_down),
            (V1_21_4, furnace_up, furnace_down),
            (V1_21_5, block_entity_text_up, block_entity_text_down),
            (V26_3_SIGN_OPS, sign_ops_up, sign_ops_down),
            (V26_3, held::pot_up, held::pot_down),
            (V26_3, state_names_up, state_names_down),
        ],
    );
}

/// The game sets `allow_op_features` on every sign and hanging sign written
/// before it, so their click commands keep working as they did.
fn sign_ops_up(data: &mut Compound, _: &mut Report) {
    if is_sign(data) {
        data.insert("allow_op_features", Tag::Byte(1));
    }
}

/// Older versions have no such flag; their signs behave as with it.
fn sign_ops_down(data: &mut Compound, _: &mut Report) {
    if is_sign(data) {
        data.remove("allow_op_features");
    }
}

fn is_sign(data: &Compound) -> bool {
    matches!(data.get_str("id"), Some("minecraft:sign" | "minecraft:hanging_sign"))
}

fn sign_up(data: &mut Compound, _: &mut Report) {
    if is_sign(data) {
        sign_sides(data);
    }
}

fn sign_down(data: &mut Compound, report: &mut Report) {
    if is_sign(data) {
        sign_lines(data, report);
    }
}

fn banner_up(data: &mut Compound, _: &mut Report) {
    if data.get_str("id") == Some("minecraft:banner")
        && let Some(Tag::List(p)) = data.remove("Patterns")
    {
        data.insert("patterns", list(p.iter().filter_map(Tag::as_compound).map(pattern_up).collect()));
    }
}

fn banner_down(data: &mut Compound, report: &mut Report) {
    if data.get_str("id") == Some("minecraft:banner")
        && let Some(Tag::List(p)) = data.remove("patterns")
    {
        data.insert(
            "Patterns",
            list(p.iter().filter_map(Tag::as_compound).filter_map(|c| pattern_down(c, report)).collect()),
        );
    }
}

/// Furnaces, smokers and blast furnaces, whose fields 1.21.4 renamed.
const FURNACE_FIELDS: [(&str, &str); 3] = [
    ("BurnTime", "lit_time_remaining"),
    ("CookTime", "cooking_time_spent"),
    ("CookTimeTotal", "cooking_total_time"),
];

pub(crate) fn is_furnace(data: &Compound) -> bool {
    matches!(data.get_str("id"), Some("minecraft:furnace" | "minecraft:smoker" | "minecraft:blast_furnace"))
}

fn furnace_up(data: &mut Compound, _: &mut Report) {
    if !is_furnace(data) {
        return;
    }
    for (old, new) in FURNACE_FIELDS {
        if let Some(v) = data.remove(old) {
            data.insert(new, v);
        }
    }
    // The fuel's full burn time was not stored before; the game takes what is left.
    if !data.contains_key("lit_total_time")
        && let Some(left) = data.get("lit_time_remaining").cloned()
    {
        data.insert("lit_total_time", left);
    }
}

fn furnace_down(data: &mut Compound, _: &mut Report) {
    if !is_furnace(data) {
        return;
    }
    for (old, new) in FURNACE_FIELDS {
        if let Some(v) = data.remove(new) {
            data.insert(old, v);
        }
    }
    data.remove("lit_total_time");
}

/// 1.21.5: names and sign text as NBT text components.
fn block_entity_text_up(data: &mut Compound, _: &mut Report) {
    map_text(data, "CustomName", text::to_nbt);
    map_text(data, "LastOutput", text::to_nbt);
    held::lock_text(data.get_mut("lock"), text::to_nbt);
    for side in ["front_text", "back_text"] {
        if let Some(Tag::Compound(s)) = data.get_mut(side) {
            for key in ["messages", "filtered_messages"] {
                map_text_list(s, key, text::to_nbt);
            }
        }
    }
}

fn block_entity_text_down(data: &mut Compound, _: &mut Report) {
    map_text(data, "CustomName", text::to_json);
    map_text(data, "LastOutput", text::to_json);
    held::lock_text(data.get_mut("lock"), text::to_json);
    for side in ["front_text", "back_text"] {
        if let Some(Tag::Compound(s)) = data.get_mut(side) {
            for key in ["messages", "filtered_messages"] {
                map_text_list(s, key, text::to_json);
            }
        }
    }
}

fn map_text(c: &mut Compound, key: &str, f: fn(&Tag) -> Tag) {
    if let Some(v) = c.get(key) {
        let v = f(v);
        c.insert(key, v);
    }
}

fn map_text_list(c: &mut Compound, key: &str, f: fn(&Tag) -> Tag) {
    if let Some(Tag::List(l)) = c.get(key) {
        let items: Vec<Tag> = l.iter().map(f).collect();
        c.insert(key, text::list_of(items));
    }
}

// ----- entities -------------------------------------------------------------

pub(crate) fn entity(data: &mut Compound, span: Span, report: &mut Report) {
    if span.to < span.from {
        attributes_of(data, span, report);
    }
    run(
        data,
        span,
        report,
        &[
            (V1_14, villager_1_14_up, villager_1_14_down),
            (V1_14, cat_1_14_up, cat_1_14_down),
            (V1_16, entity_1_16_up, entity_1_16_down),
            (V1_16, uuids_up, uuids_down),
            (V1_16, gear::entity_modifiers_1_16_up, gear::entity_modifiers_1_16_down),
            (V1_16, living::villager_1_16_up, living::villager_1_16_down),
            (V1_16, living::owners_up, living::owners_down),
            (V1_16, living::fox_up, living::fox_down),
            (V1_16, living::shulker_up, living::shulker_down),
            (V1_16, living::thrown_potion_up, living::thrown_potion_down),
            (V1_18, held::spawner_up, held::spawner_down),
            (V1_19, living::variants_up, living::variants_down),
            (V1_19, keep, darkness_down),
            (V1_19_4, keep, endless_down),
            (V1_20, drop_listener, drop_listener),
            (V1_20_2, effects_up, effects_down),
            (V1_20_2, living::effects_by_name_up, living::effects_by_name_down),
            (V1_20_3, living::tnt_up, living::tnt_down),
            (V1_20_5, jump_strength_up, jump_strength_down),
            (V1_20_5, keep, effects_1_20_5_down),
            (V1_20_5, animal_gear_up, animal_gear_down),
            (V1_20_5, wolf_health_up, wolf_health_down),
            (V1_20_5, living::entity_1_20_5_up, living::entity_1_20_5_down),
            (V1_21, attributes_up, attributes_down),
            (V1_21_2, attribute_prefix_up, attribute_prefix_down),
            (V1_21_2, boat_up, boat_down),
            (V1_21_2, living::entity_1_21_2_up, living::entity_1_21_2_down),
            (V1_21_5, entity_1_21_5_up, entity_1_21_5_down),
            (V1_21_5, potion_up, potion_down),
            (V1_21_5, living::places_1_21_5_up, living::places_1_21_5_down),
            (V1_21_6, living::cloud_particle_up, living::cloud_particle_down),
            (V1_21_11, keep, effects_1_21_11_down),
            (V26_1, living::villager_26_1_up, living::villager_26_1_down),
            (V26_3, state_names_up, state_names_down),
        ],
    );
}

/// Attributes that came after 1.16, by their name since 1.21.2: the first
/// data version with them, and what most entities have, which an entity of
/// an older version has without saying so.
const ATTRIBUTES_SINCE: [(&str, i32, f64); 28] = [
    ("max_absorption", V1_20_2, 0.0),
    ("block_break_speed", V1_20_5, 1.0),
    ("block_interaction_range", V1_20_5, 4.5),
    ("entity_interaction_range", V1_20_5, 3.0),
    ("fall_damage_multiplier", V1_20_5, 1.0),
    ("gravity", V1_20_5, 0.08),
    ("safe_fall_distance", V1_20_5, 3.0),
    ("scale", V1_20_5, 1.0),
    ("step_height", V1_20_5, 0.6),
    ("burning_time", V1_21, 1.0),
    ("explosion_knockback_resistance", V1_21, 0.0),
    ("mining_efficiency", V1_21, 0.0),
    ("movement_efficiency", V1_21, 0.0),
    ("oxygen_bonus", V1_21, 0.0),
    ("sneaking_speed", V1_21, 0.3),
    ("submerged_mining_speed", V1_21, 0.2),
    ("sweeping_damage_ratio", V1_21, 0.0),
    ("water_movement_efficiency", V1_21, 0.0),
    ("tempt_range", V1_21_2, 10.0),
    ("camera_distance", V1_21_6, 4.0),
    ("waypoint_transmit_range", V1_21_6, 60_000_000.0),
    ("waypoint_receive_range", V1_21_6, 60_000_000.0),
    ("air_drag_modifier", V26_2, 1.0),
    ("below_name_distance", V26_2, 10.0),
    ("bounciness", V26_2, 0.0),
    ("friction_modifier", V26_2, 1.0),
    ("name_tag_distance", V26_2, 64.0),
    // Before 1.20.5 only a horse had one: see `HORSES`.
    ("jump_strength", V1_20_5, 0.42),
];

/// Those that had a jump strength before 1.20.5, as `horse.jump_strength`.
const HORSES: [&str; 5] = [
    "minecraft:donkey",
    "minecraft:horse",
    "minecraft:mule",
    "minecraft:skeleton_horse",
    "minecraft:zombie_horse",
];

/// Takes out the attributes the target version does not have, which it
/// would warn of; each is named where it says more than most entities have.
fn attributes_of(data: &mut Compound, span: Span, report: &mut Report) {
    let horse = data.get_str("id").is_some_and(|id| HORSES.contains(&id));
    for (key, name_key, base_key) in [("Attributes", "Name", "Base"), ("attributes", "id", "base")] {
        let Some(attrs) = data.get_list(key) else { continue };
        let newer = |a: &Tag| -> Option<(String, bool)> {
            let a = a.as_compound()?;
            let name = a.get_str(name_key)?;
            let plain = name.trim_start_matches("minecraft:");
            let short = ["generic.", "player.", "zombie."].iter().find_map(|g| plain.strip_prefix(g));
            let (_, _, usual) = ATTRIBUTES_SINCE
                .iter()
                .find(|(n, since, _)| (*n == plain || Some(*n) == short) && span.down(*since))?;
            if plain.ends_with("jump_strength") && horse {
                return None;
            }
            let base = match a.get(base_key) {
                Some(Tag::Double(d)) => *d,
                Some(Tag::Float(f)) => f64::from(*f),
                _ => *usual,
            };
            Some((format!("minecraft:{}", short.unwrap_or(plain)), (base - usual).abs() > 1e-6))
        };
        let mut kept = Vec::with_capacity(attrs.len());
        for a in attrs.iter() {
            match newer(a) {
                None => kept.push(a.clone()),
                Some((name, said)) if said => report.lose(format!("attribute {name}")),
                Some(_) => {}
            }
        }
        data.insert(key, list(kept));
    }
}

/// Effects by the number each had before 1.20.2, the first being 1.
const EFFECTS: [&str; 33] = [
    "speed",
    "slowness",
    "haste",
    "mining_fatigue",
    "strength",
    "instant_health",
    "instant_damage",
    "jump_boost",
    "nausea",
    "regeneration",
    "resistance",
    "fire_resistance",
    "water_breathing",
    "invisibility",
    "blindness",
    "night_vision",
    "hunger",
    "weakness",
    "poison",
    "wither",
    "health_boost",
    "absorption",
    "saturation",
    "glowing",
    "levitation",
    "luck",
    "unluck",
    "slow_falling",
    "conduit_power",
    "dolphins_grace",
    "bad_omen",
    "hero_of_the_village",
    "darkness",
];
/// Effects of 1.20.5.
const EFFECTS_1_20_5: [&str; 6] =
    ["trial_omen", "raid_omen", "wind_charged", "weaving", "oozing", "infested"];

const EFFECT_KEYS: [(&str, &str); 6] = [
    ("Amplifier", "amplifier"),
    ("Duration", "duration"),
    ("Ambient", "ambient"),
    ("ShowParticles", "show_particles"),
    ("ShowIcon", "show_icon"),
    ("HiddenEffect", "hidden_effect"),
];

/// 1.20.2 named effects, and their fields in snake case.
fn effects_up(data: &mut Compound, report: &mut Report) {
    let Some(Tag::List(effects)) = data.remove("ActiveEffects") else { return };
    let converted: Vec<Tag> =
        effects.iter().filter_map(|e| effect_up(e.as_compound()?, report)).map(Tag::Compound).collect();
    if !converted.is_empty() {
        data.insert("active_effects", list(converted));
    }
}

/// The effect numbered `n` before 1.20.2, by name.
pub(crate) fn effect_id(n: i64) -> Option<String> {
    let name = EFFECTS.get(usize::try_from(n - 1).ok()?)?;
    Some(format!("minecraft:{name}"))
}

/// [`effect_id`] the other way.
pub(crate) fn effect_number(id: &str) -> Option<i32> {
    let name = id.strip_prefix("minecraft:").unwrap_or(id);
    i32::try_from(EFFECTS.iter().position(|n| *n == name)? + 1).ok()
}

pub(crate) fn effect_up(e: &Compound, report: &mut Report) -> Option<Compound> {
    let number = e.get_i64("Id").unwrap_or(0);
    let name = usize::try_from(number - 1).ok().and_then(|i| EFFECTS.get(i));
    let Some(name) = name else {
        report.lose(format!("effect number {number}"));
        return None;
    };
    let mut c = Compound::new();
    c.insert("id", string(format!("minecraft:{name}")));
    for (old, new) in EFFECT_KEYS {
        match e.get(old) {
            Some(Tag::Compound(hidden)) => {
                if let Some(h) = effect_up(hidden, report) {
                    c.insert(new, Tag::Compound(h));
                }
            }
            Some(v) => {
                c.insert(new, v.clone());
            }
            None => {}
        }
    }
    Some(c)
}

fn effects_down(data: &mut Compound, report: &mut Report) {
    let Some(Tag::List(effects)) = data.remove("active_effects") else { return };
    let converted: Vec<Tag> =
        effects.iter().filter_map(|e| effect_down(e.as_compound()?, report)).map(Tag::Compound).collect();
    if !converted.is_empty() {
        data.insert("ActiveEffects", list(converted));
    }
}

pub(crate) fn effect_down(e: &Compound, report: &mut Report) -> Option<Compound> {
    let id = e.get_str("id").unwrap_or_default();
    let place = EFFECTS.iter().position(|n| id.strip_prefix("minecraft:") == Some(n));
    let Some(number) = place.and_then(|i| i8::try_from(i + 1).ok()) else {
        report.lose(format!("effect {id}"));
        return None;
    };
    let mut c = Compound::new();
    c.insert("Id", Tag::Byte(number));
    // What the newer form leaves out where it is the usual.
    for (key, usual) in [
        ("Amplifier", Tag::Byte(0)),
        ("Duration", Tag::Int(0)),
        ("Ambient", Tag::Byte(0)),
        ("ShowParticles", Tag::Byte(1)),
        ("ShowIcon", Tag::Byte(1)),
    ] {
        c.insert(key, usual);
    }
    for (old, new) in EFFECT_KEYS {
        match e.get(new) {
            Some(Tag::Compound(hidden)) => {
                if let Some(h) = effect_down(hidden, report) {
                    c.insert(old, Tag::Compound(h));
                }
            }
            Some(v) => {
                c.insert(old, v.clone());
            }
            None => {}
        }
    }
    Some(c)
}

/// Takes the effects `newer` names out of `active_effects`.
fn drop_effects(data: &mut Compound, report: &mut Report, newer: &[&str]) {
    let Some(Tag::List(effects)) = data.get("active_effects") else { return };
    let mut kept = Vec::with_capacity(effects.len());
    for e in effects.iter() {
        let id = e.as_compound().and_then(|c| c.get_str("id")).unwrap_or_default();
        if newer.contains(&id.trim_start_matches("minecraft:")) {
            report.lose(format!("effect {id}"));
        } else {
            kept.push(e.clone());
        }
    }
    data.insert("active_effects", list(kept));
}

fn effects_1_20_5_down(data: &mut Compound, report: &mut Report) {
    drop_effects(data, report, &EFFECTS_1_20_5);
}

fn effects_1_21_11_down(data: &mut Compound, report: &mut Report) {
    drop_effects(data, report, &["breath_of_the_nautilus"]);
}

/// 1.19 brought darkness.
fn darkness_down(data: &mut Compound, report: &mut Report) {
    let Some(Tag::List(effects)) = data.get("ActiveEffects") else { return };
    let dark = |e: &Tag| e.as_compound().and_then(|c| c.get_i64("Id")) == Some(33);
    if effects.iter().any(dark) {
        report.lose("effect minecraft:darkness");
        let kept = effects.iter().filter(|e| !dark(e)).cloned().collect();
        data.insert("ActiveEffects", list(kept));
    }
}

/// Since 1.19.4 an effect without end lasts -1; before, as long as a number can say.
fn endless_down(data: &mut Compound, _: &mut Report) {
    let Some(Tag::List(effects)) = data.get("ActiveEffects") else { return };
    let timed = effects
        .iter()
        .map(|e| {
            let mut e = e.clone();
            if let Tag::Compound(c) = &mut e
                && c.get_i64("Duration") == Some(-1)
            {
                c.insert("Duration", Tag::Int(i32::MAX));
            }
            e
        })
        .collect();
    data.insert("ActiveEffects", list(timed));
}

/// Animals whose owner is `OwnerUUID`, text, before 1.16 and `Owner` since.
const OWNED: [&str; 11] = [
    "minecraft:cat",
    "minecraft:donkey",
    "minecraft:horse",
    "minecraft:llama",
    "minecraft:mule",
    "minecraft:ocelot",
    "minecraft:parrot",
    "minecraft:skeleton_horse",
    "minecraft:trader_llama",
    "minecraft:wolf",
    "minecraft:zombie_horse",
];

/// The four ints of a UUID, most significant first, as one number.
pub(crate) fn uuid_of(t: Option<&Tag>) -> Option<u128> {
    match t? {
        Tag::IntArray(v) if v.len() == 4 => {
            Some(v.iter().fold(0, |n, w| (n << 32) | u128::from(w.cast_unsigned())))
        }
        _ => None,
    }
}

/// A UUID as text.
pub(crate) fn uuid_text(n: u128) -> String {
    let h = format!("{n:032x}");
    format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..])
}

/// A UUID as four ints, as 1.16 keeps one.
#[allow(clippy::cast_possible_truncation)] // The words of the number are the point.
pub(crate) fn uuid_ints(n: u128) -> Tag {
    Tag::IntArray([96, 64, 32, 0].map(|shift| ((n >> shift) as u32).cast_signed()).to_vec())
}

/// `<key>Most` and `<key>Least`, two longs, as `key`, four ints.
pub(crate) fn uuid_up(data: &mut Compound, key: &str) {
    let halves = [format!("{key}Most"), format!("{key}Least")];
    let [Some(most), Some(least)] = [0, 1].map(|i| data.get_i64(&halves[i])) else { return };
    for half in &halves {
        data.remove(half);
    }
    // Nobody.
    if most == 0 && least == 0 {
        return;
    }
    data.insert(key, uuid_ints((u128::from(most.cast_unsigned()) << 64) | u128::from(least.cast_unsigned())));
}

/// [`uuid_up`] the other way.
pub(crate) fn uuid_down(data: &mut Compound, key: &str) {
    let Some(n) = uuid_of(data.get(key)) else { return };
    data.remove(key);
    #[allow(clippy::cast_possible_truncation)]
    let half = |shift: u32| Tag::Long(((n >> shift) as u64).cast_signed());
    data.insert(format!("{key}Most").as_str(), half(64));
    data.insert(format!("{key}Least").as_str(), half(0));
}

/// 1.16 keeps UUIDs as four ints: an entity's own, two longs before, and its owner's, text before.
fn uuids_up(data: &mut Compound, _: &mut Report) {
    uuid_up(data, "UUID");
    if let Some(text) = data.get_str("OwnerUUID").map(str::to_owned) {
        data.remove("OwnerUUID");
        if let Ok(n) = u128::from_str_radix(&text.replace('-', ""), 16) {
            data.insert("Owner", uuid_ints(n));
        }
    }
}

fn uuids_down(data: &mut Compound, _: &mut Report) {
    uuid_down(data, "UUID");
    let owned = data.get_str("id").is_some_and(|id| OWNED.contains(&id));
    if let Some(n) = uuid_of(data.get("Owner")).filter(|_| owned) {
        data.remove("Owner");
        data.insert("OwnerUUID", string(uuid_text(n)));
    }
}

fn map_attribute_names(data: &mut Compound, list_key: &str, name_key: &str, f: fn(&str) -> String) {
    if let Some(Tag::List(attrs)) = data.get(list_key).cloned() {
        let renamed = attrs
            .iter()
            .map(|a| match a {
                Tag::Compound(c) => {
                    let mut c = c.clone();
                    if let Some(name) = c.get_str(name_key).map(str::to_owned) {
                        c.insert(name_key, string(f(&name)));
                    }
                    Tag::Compound(c)
                }
                other => other.clone(),
            })
            .collect();
        data.insert(list_key, list(renamed));
    }
}

/// 1.16 named attributes in snake case under the `minecraft` namespace.
fn attribute_names_up(data: &mut Compound, _: &mut Report) {
    map_attribute_names(data, "Attributes", "Name", attribute_name_up);
}

/// The names 1.16's `AttributesRenameLegacy` renames (`DataFixers`, schema
/// 2523), the old display names among them. Any other name, a mod's
/// `forge.swimSpeed` or `generic.armor` with no capital, stays as it is.
const ATTRIBUTE_RENAMES_1_16: [(&str, &str); 18] = [
    ("generic.maxHealth", "minecraft:generic.max_health"),
    ("Max Health", "minecraft:generic.max_health"),
    ("zombie.spawnReinforcements", "minecraft:zombie.spawn_reinforcements"),
    ("Spawn Reinforcements Chance", "minecraft:zombie.spawn_reinforcements"),
    ("horse.jumpStrength", "minecraft:horse.jump_strength"),
    ("Jump Strength", "minecraft:horse.jump_strength"),
    ("generic.followRange", "minecraft:generic.follow_range"),
    ("Follow Range", "minecraft:generic.follow_range"),
    ("generic.knockbackResistance", "minecraft:generic.knockback_resistance"),
    ("Knockback Resistance", "minecraft:generic.knockback_resistance"),
    ("generic.movementSpeed", "minecraft:generic.movement_speed"),
    ("Movement Speed", "minecraft:generic.movement_speed"),
    ("generic.flyingSpeed", "minecraft:generic.flying_speed"),
    ("Flying Speed", "minecraft:generic.flying_speed"),
    ("generic.attackDamage", "minecraft:generic.attack_damage"),
    ("generic.attackKnockback", "minecraft:generic.attack_knockback"),
    ("generic.attackSpeed", "minecraft:generic.attack_speed"),
    ("generic.armorToughness", "minecraft:generic.armor_toughness"),
];

/// Whether the game's `Identifier.tryParse` takes `id`: a namespace of
/// `a-z0-9_.-` before an optional colon, a path of those and `/`.
fn is_identifier(id: &str) -> bool {
    let (namespace, path) = id.split_once(':').unwrap_or(("minecraft", id));
    let fits = |s: &str, slash: bool| {
        s.chars().all(|c| matches!(c, 'a'..='z' | '0'..='9' | '_' | '.' | '-') || (slash && c == '/'))
    };
    fits(namespace, false) && fits(path, true)
}

/// A name as 1.16's game renames it ([`ATTRIBUTE_RENAMES_1_16`]).
pub(crate) fn attribute_name_up(name: &str) -> String {
    ATTRIBUTE_RENAMES_1_16.iter().find(|(old, _)| *old == name).map_or(name, |(_, new)| new).to_owned()
}

fn attribute_names_down(data: &mut Compound, _: &mut Report) {
    map_attribute_names(data, "Attributes", "Name", attribute_name_down);
}

/// [`attribute_name_up`] the other way.
pub(crate) fn attribute_name_down(name: &str) -> String {
    let Some(rest) = name.strip_prefix("minecraft:") else { return name.to_owned() };
    let mut out = String::new();
    let mut upper = false;
    for c in rest.chars() {
        if c == '_' {
            upper = true;
        } else if upper {
            out.push(c.to_ascii_uppercase());
            upper = false;
        } else {
            out.push(c);
        }
    }
    out
}

/// 1.16: attribute names, the zombified piglin's name, and each memory of a
/// mob (a villager's bed and workplace) under `value`.
fn entity_1_16_up(data: &mut Compound, report: &mut Report) {
    attribute_names_up(data, report);
    if data.get_str("id") == Some("minecraft:zombie_pigman") {
        data.insert("id", string("minecraft:zombified_piglin"));
    }
    map_memories(data, |_, memory| {
        let mut c = Compound::new();
        c.insert("value", memory.clone());
        Some(Tag::Compound(c))
    });
}

fn entity_1_16_down(data: &mut Compound, report: &mut Report) {
    attribute_names_down(data, report);
    if data.get_str("id") == Some("minecraft:zombified_piglin") {
        data.insert("id", string("minecraft:zombie_pigman"));
    }
    // A memory the game does not know stops it from loading the mob.
    const KNOWN: [&str; 6] =
        ["home", "job_site", "meeting_point", "last_slept", "last_woken", "last_worked_at_poi"];
    map_memories(data, |name, memory| {
        let known = name.strip_prefix("minecraft:").is_some_and(|n| KNOWN.contains(&n));
        memory.as_compound().filter(|_| known).and_then(|c| c.get("value")).cloned()
    });
    // Before 1.16 the game warns of an attack damage on a mob that does not attack;
    // one that does has its usual one without.
    if let Some(Tag::List(attrs)) = data.get("Attributes").cloned() {
        let damage =
            |a: &Tag| a.as_compound().and_then(|c| c.get_str("Name")) == Some("generic.attackDamage");
        data.insert("Attributes", list(attrs.iter().filter(|a| !damage(a)).cloned().collect()));
    }
}

fn map_memories(data: &mut Compound, f: impl Fn(&str, &Tag) -> Option<Tag>) {
    let Some(Tag::Compound(brain)) = data.get_mut("Brain") else { return };
    let Some(Tag::Compound(memories)) = brain.get_mut("memories") else { return };
    let mut out = Compound::new();
    for (k, v) in memories.iter() {
        if let Some(v) = f(&k.to_string_lossy(), v) {
            out.insert(k.clone(), v);
        }
    }
    *memories = out;
}

/// 1.20 stores what a sculk block, a warden or an allay is listening to in
/// another form; it lasts a moment, and the game starts it anew.
fn drop_listener(data: &mut Compound, _: &mut Report) {
    data.remove("listener");
}

/// Nothing to change: the version reads the older form.
fn keep(_: &mut Compound, _: &mut Report) {}

/// Where entities and block entities keep a block.
const STATES: [&str; 6] =
    ["BlockState", "carriedBlockState", "block_state", "DisplayState", "inBlockState", "blockState"];

/// 26.3 writes a block's `Name` and `Properties` as `id` and `properties`.
fn state_names_up(data: &mut Compound, _: &mut Report) {
    for key in STATES {
        if let Some(Tag::Compound(c)) = data.get_mut(key) {
            held::rename(c, "Name", "id");
            held::rename(c, "Properties", "properties");
        }
    }
}

/// Since 26.3 a block in its default state may be its name alone.
fn state_names_down(data: &mut Compound, _: &mut Report) {
    for key in STATES {
        if let Some(name) = data.get_str(key).map(str::to_owned) {
            let mut c = Compound::new();
            c.insert("Name", string(name));
            data.insert(key, Tag::Compound(c));
        } else if let Some(Tag::Compound(c)) = data.get_mut(key) {
            held::rename(c, "id", "Name");
            held::rename(c, "properties", "Properties");
        }
    }
}

/// Boats before 1.21.2 are one kind, their wood a `Type`.
fn boat_up(data: &mut Compound, _: &mut Report) {
    let chest = match data.get_str("id") {
        Some("minecraft:boat") => "",
        Some("minecraft:chest_boat") => "chest_",
        _ => return,
    };
    let wood = data.get_str("Type").unwrap_or("oak").to_owned();
    data.remove("Type");
    let hull = if wood == "bamboo" { "raft" } else { "boat" };
    data.insert("id", string(format!("minecraft:{wood}_{chest}{hull}")));
}

fn boat_down(data: &mut Compound, _: &mut Report) {
    let Some(id) = data.get_str("id").and_then(|i| i.strip_prefix("minecraft:")) else { return };
    let Some(rest) = id.strip_suffix("_boat").or_else(|| id.strip_suffix("_raft")) else { return };
    let (wood, kind) = match rest.strip_suffix("_chest") {
        Some(wood) => (wood, "minecraft:chest_boat"),
        None => (rest, "minecraft:boat"),
    };
    // Woods newer than the split sail on as birch.
    let wood = if matches!(wood, "pale_oak" | "poplar") { "birch" } else { wood }.to_owned();
    data.insert("Type", string(wood));
    data.insert("id", string(kind));
}

/// 1.21.5 made a thrown potion two kinds, splash and lingering.
fn potion_up(data: &mut Compound, _: &mut Report) {
    if data.get_str("id") == Some("minecraft:potion") {
        let lingers =
            data.get_compound("Item").and_then(|i| i.get_str("id")) == Some("minecraft:lingering_potion");
        data.insert(
            "id",
            string(if lingers { "minecraft:lingering_potion" } else { "minecraft:splash_potion" }),
        );
    }
}

fn potion_down(data: &mut Compound, _: &mut Report) {
    if matches!(data.get_str("id"), Some("minecraft:splash_potion" | "minecraft:lingering_potion")) {
        data.insert("id", string("minecraft:potion"));
    }
}

/// 1.20.5 gave every living entity a jump strength, which only horses had.
fn jump_strength_up(data: &mut Compound, _: &mut Report) {
    map_attribute_names(data, "Attributes", "Name", |name| {
        name.replace("minecraft:horse.jump_strength", "minecraft:generic.jump_strength")
    });
}

fn jump_strength_down(data: &mut Compound, _: &mut Report) {
    map_attribute_names(data, "Attributes", "Name", |name| {
        name.replace("minecraft:generic.jump_strength", "minecraft:horse.jump_strength")
    });
}

/// Where an animal's armour or carpet was before 1.20.5 named it `body_armor_item`.
fn body_key(data: &Compound) -> Option<&'static str> {
    match data.get_str("id")? {
        "minecraft:horse" => Some("ArmorItem"),
        "minecraft:llama" | "minecraft:trader_llama" => Some("DecorItem"),
        _ => None,
    }
}

/// Moves the slots of a donkey's or llama's chest by `by`: before 1.20.5 they began at 2.
fn move_chest(data: &mut Compound, by: i8) {
    const CHESTED: [&str; 4] =
        ["minecraft:donkey", "minecraft:llama", "minecraft:mule", "minecraft:trader_llama"];
    if !data.get_str("id").is_some_and(|id| CHESTED.contains(&id)) {
        return;
    }
    let Some(Tag::List(items)) = data.get("Items") else { return };
    let moved = items
        .iter()
        .map(|item| {
            let mut item = item.clone();
            if let Tag::Compound(c) = &mut item
                && let Some(Tag::Byte(slot)) = c.get("Slot")
            {
                let slot = slot.saturating_add(by);
                c.insert("Slot", Tag::Byte(slot));
            }
            item
        })
        .collect();
    data.insert("Items", list(moved));
}

/// 1.20.5 gave a horse's armour and a llama's carpet one name, and counts the slots of a chest from 0.
fn animal_gear_up(data: &mut Compound, _: &mut Report) {
    move_chest(data, -2);
    if let Some(item) = body_key(data).and_then(|key| data.remove(key)) {
        data.insert("body_armor_item", item);
        data.insert("body_armor_drop_chance", Tag::Float(2.0));
        // It was kept a second time where others wear their chestplate.
        for (key, none) in
            [("ArmorItems", Tag::Compound(Compound::new())), ("ArmorDropChances", Tag::Float(DEFAULT_DROP))]
        {
            if let Some(Tag::List(l)) = data.get_mut(key)
                && let Some(mut chest) = l.get_mut(2)
            {
                let _ = chest.set(none);
            }
        }
    }
}

fn animal_gear_down(data: &mut Compound, report: &mut Report) {
    move_chest(data, 2);
    data.remove("body_armor_drop_chance");
    let Some(item) = data.remove("body_armor_item") else { return };
    match body_key(data) {
        Some(key) => {
            data.insert(key, item);
        }
        None => report.lose("armor of an animal that wears none before 1.20.5"),
    }
}

/// 1.20.5 doubled the health of a tamed wolf, from 20 to 40.
fn wolf_health_up(data: &mut Compound, _: &mut Report) {
    wolf_health(data, 20.0, 40.0);
}

fn wolf_health_down(data: &mut Compound, _: &mut Report) {
    wolf_health(data, 40.0, 20.0);
}

fn wolf_health(data: &mut Compound, from: f64, to: f64) {
    if data.get_str("id") != Some("minecraft:wolf") {
        return;
    }
    let Some(Tag::List(attrs)) = data.get("Attributes") else { return };
    let mut found = false;
    let attrs = attrs
        .iter()
        .map(|a| {
            let mut a = a.clone();
            if let Tag::Compound(c) = &mut a
                && c.get_str("Name") == Some("minecraft:generic.max_health")
                && matches!(c.get("Base"), Some(Tag::Double(b)) if (b - from).abs() < 1e-6)
            {
                c.insert("Base", Tag::Double(to));
                found = true;
            }
            a
        })
        .collect();
    if !found {
        return;
    }
    data.insert("Attributes", list(attrs));
    if let Some(Tag::Float(health)) = data.get("Health") {
        // Twice or half.
        let health = if to > from { health * 2.0 } else { health / 2.0 };
        data.insert("Health", Tag::Float(health));
    }
}

/// 1.21: `Attributes [{Name, Base}]` became `attributes [{id, base}]`.
fn attributes_up(data: &mut Compound, _: &mut Report) {
    let Some(Tag::List(attrs)) = data.remove("Attributes") else { return };
    let converted = attrs
        .iter()
        .filter_map(Tag::as_compound)
        .map(|a| {
            let mut c = Compound::new();
            if let Some(n) = a.get("Name") {
                c.insert("id", n.clone());
            }
            if let Some(b) = a.get("Base") {
                c.insert("base", b.clone());
            }
            if let Some(m) = a.get("Modifiers") {
                c.insert("modifiers", entity_modifiers_up(m));
            }
            Tag::Compound(c)
        })
        .collect();
    data.insert("attributes", list(converted));
}

fn attributes_down(data: &mut Compound, _: &mut Report) {
    let Some(Tag::List(attrs)) = data.remove("attributes") else { return };
    let converted = attrs
        .iter()
        .filter_map(Tag::as_compound)
        .map(|a| {
            let mut c = Compound::new();
            if let Some(n) = a.get("id") {
                c.insert("Name", n.clone());
            }
            if let Some(b) = a.get("base") {
                c.insert("Base", b.clone());
            }
            if let Some(m) = a.get("modifiers") {
                c.insert("Modifiers", entity_modifiers_down(m));
            }
            Tag::Compound(c)
        })
        .collect();
    data.insert("Attributes", list(converted));
}

/// 1.21.2 dropped the group from attribute names: `generic.max_health` is `max_health`.
fn attribute_prefix_up(data: &mut Compound, _: &mut Report) {
    map_attribute_names(data, "attributes", "id", attribute_ungrouped);
}

/// `minecraft:generic.max_health` as `minecraft:max_health`, as the game's
/// `AttributeIdPrefixFix`: a name that is no valid identifier (a mod's
/// `forge.swimSpeed`) stays as it is.
pub(crate) fn attribute_ungrouped(id: &str) -> String {
    if !is_identifier(id) {
        return id.to_owned();
    }
    // Plugins write names without minecraft:, which the game reads as with it.
    let plain = id.strip_prefix("minecraft:").unwrap_or(id);
    for group in ["generic.", "player.", "zombie.", "horse."] {
        if let Some(rest) = plain.strip_prefix(group) {
            return format!("minecraft:{rest}");
        }
    }
    id.to_owned()
}

fn attribute_prefix_down(data: &mut Compound, _: &mut Report) {
    map_attribute_names(data, "attributes", "id", attribute_grouped);
}

/// [`attribute_ungrouped`] the other way.
pub(crate) fn attribute_grouped(id: &str) -> String {
    let Some(rest) = id.strip_prefix("minecraft:") else { return id.to_owned() };
    let group = match rest {
        "block_interaction_range"
        | "entity_interaction_range"
        | "block_break_speed"
        | "mining_efficiency"
        | "sneaking_speed"
        | "submerged_mining_speed"
        | "sweeping_damage_ratio" => "player.",
        "spawn_reinforcements" => "zombie.",
        _ if rest.contains('.') => "",
        _ => "generic.",
    };
    format!("minecraft:{group}{rest}")
}

/// Equipment slots, as 1.21.5 names them, in the old lists' order.
const ARMOR: [&str; 4] = ["feet", "legs", "chest", "head"];
const HANDS: [&str; 2] = ["mainhand", "offhand"];
/// The drop chance the game leaves out, as 1.21.5 does.
const DEFAULT_DROP: f32 = 0.085;

/// 1.21.5: names as NBT text, equipment by slot, fall distance as a double,
/// a hanging entity's block as `block_pos`.
fn entity_1_21_5_up(data: &mut Compound, _: &mut Report) {
    map_text(data, "CustomName", text::to_nbt);
    // What a text display shows.
    map_text(data, "text", text::to_nbt);
    let mut equipment = Compound::new();
    let mut chances = Compound::new();
    // A saddle, an item or a flag before, always drops.
    let flagged = matches!(data.get_str("id"), Some("minecraft:pig" | "minecraft:strider"));
    let flag = if flagged { data.remove("Saddle") } else { None };
    let saddle = match (data.remove("SaddleItem"), flag) {
        (Some(Tag::Compound(item)), _) if !item.is_empty() => Some(item),
        (_, Some(Tag::Byte(1))) => {
            let mut item = Compound::new();
            item.insert("id", string("minecraft:saddle"));
            item.insert("count", Tag::Int(1));
            Some(item)
        }
        _ => None,
    };
    if let Some(saddle) = saddle {
        equipment.insert("saddle", Tag::Compound(saddle));
        chances.insert("saddle", Tag::Float(2.0));
    }
    for (items_key, chances_key, slots) in
        [("ArmorItems", "ArmorDropChances", &ARMOR[..]), ("HandItems", "HandDropChances", &HANDS[..])]
    {
        let items = data.remove(items_key);
        let drops = data.remove(chances_key);
        if let Some(Tag::List(items)) = items {
            for (slot, item) in slots.iter().zip(items.iter()) {
                if let Some(c) = item.as_compound().filter(|c| !c.is_empty()) {
                    equipment.insert(*slot, Tag::Compound(c.clone()));
                }
            }
        }
        if let Some(Tag::List(drops)) = drops {
            for (slot, d) in slots.iter().zip(drops.iter()) {
                if let Tag::Float(f) = d
                    && (*f - DEFAULT_DROP).abs() > f32::EPSILON
                {
                    chances.insert(*slot, Tag::Float(*f));
                }
            }
        }
    }
    if let Some(body) =
        data.remove("body_armor_item").filter(|b| b.as_compound().is_some_and(|c| !c.is_empty()))
    {
        equipment.insert("body", body);
    }
    if let Some(Tag::Float(f)) = data.remove("body_armor_drop_chance")
        && (f - DEFAULT_DROP).abs() > f32::EPSILON
    {
        chances.insert("body", Tag::Float(f));
    }
    if !equipment.is_empty() {
        data.insert("equipment", Tag::Compound(equipment));
    }
    if !chances.is_empty() {
        data.insert("drop_chances", Tag::Compound(chances));
    }
    if let Some(f) = data.remove("FallDistance") {
        let d = match f {
            Tag::Float(f) => f64::from(f),
            Tag::Double(d) => d,
            _ => 0.0,
        };
        data.insert("fall_distance", Tag::Double(d));
    }
    let tile = ["TileX", "TileY", "TileZ"].map(|k| data.get_i64(k).and_then(|v| i32::try_from(v).ok()));
    if let [Some(x), Some(y), Some(z)] = tile {
        for k in ["TileX", "TileY", "TileZ"] {
            data.remove(k);
        }
        data.insert("block_pos", Tag::IntArray(vec![x, y, z]));
    }
}

fn entity_1_21_5_down(data: &mut Compound, _: &mut Report) {
    map_text(data, "CustomName", text::to_json);
    map_text(data, "text", text::to_json);
    let equipment = data.remove("equipment").and_then(|t| t.as_compound().cloned()).unwrap_or_default();
    let chances = data.remove("drop_chances").and_then(|t| t.as_compound().cloned()).unwrap_or_default();
    let has_equipment = !equipment.is_empty();
    for (items_key, chances_key, slots) in
        [("ArmorItems", "ArmorDropChances", &ARMOR[..]), ("HandItems", "HandDropChances", &HANDS[..])]
    {
        if has_equipment {
            let items = slots
                .iter()
                .map(|s| equipment.get(s).cloned().unwrap_or_else(|| Tag::Compound(Compound::new())))
                .collect();
            data.insert(items_key, list(items));
        }
        if !chances.is_empty() {
            let drops =
                slots.iter().map(|s| chances.get(s).cloned().unwrap_or(Tag::Float(DEFAULT_DROP))).collect();
            data.insert(chances_key, list(drops));
        }
    }
    if let Some(body) = equipment.get("body") {
        data.insert("body_armor_item", body.clone());
    }
    if let Some(saddle) = equipment.get("saddle") {
        if matches!(data.get_str("id"), Some("minecraft:pig" | "minecraft:strider")) {
            data.insert("Saddle", Tag::Byte(1));
        } else {
            data.insert("SaddleItem", saddle.clone());
        }
    }
    if let Some(Tag::Double(d)) = data.remove("fall_distance") {
        // Fall distances are a few hundred blocks at most.
        #[allow(clippy::cast_possible_truncation)]
        let f = d as f32;
        data.insert("FallDistance", Tag::Float(f));
    }
    if let Some(Tag::IntArray(p)) = data.remove("block_pos")
        && p.len() == 3
    {
        data.insert("TileX", Tag::Int(p[0]));
        data.insert("TileY", Tag::Int(p[1]));
        data.insert("TileZ", Tag::Int(p[2]));
    }
}

// ----- 1.14 entities: villager data and cats ---------------------------------

/// 1.13's professions and careers as 1.14 names them: each career of a
/// profession, the profession's own first (taken for any other career and
/// for zombie villagers, which keep no career). Measured on the 1.14.4
/// server's upgrade of each pair.
const PROFESSIONS: [(i64, &[&str]); 6] = [
    (0, &["farmer", "farmer", "fisherman", "shepherd", "fletcher"]),
    (1, &["librarian", "librarian", "cartographer"]),
    (2, &["cleric"]),
    (3, &["armorer", "armorer", "weaponsmith", "toolsmith"]),
    (4, &["butcher", "butcher", "leatherworker"]),
    (5, &["nitwit"]),
];

/// The experience at which a villager of each level starts, as 1.14 rebuilds it; 150 from level 5 on.
const LEVEL_XP: [i64; 5] = [0, 10, 50, 100, 150];

fn is_villager(data: &Compound) -> bool {
    matches!(data.get_str("id"), Some("minecraft:villager" | "minecraft:zombie_villager"))
}

/// 1.14: `Profession`, `Career` and `CareerLevel` became `VillagerData`
/// (profession by name, level, type of the plains); a level not given is
/// half the number of trades, 1 to 5; the experience is the level's start.
fn villager_1_14_up(data: &mut Compound, _: &mut Report) {
    if !is_villager(data) || data.contains_key("VillagerData") {
        return;
    }
    let profession = data.remove("Profession").and_then(|t| t.as_i64()).unwrap_or(0);
    let career = data.remove("Career").and_then(|t| t.as_i64()).unwrap_or(0);
    let career_level = data.remove("CareerLevel").and_then(|t| t.as_i64()).unwrap_or(1);
    data.remove("Riches");
    let name = PROFESSIONS.iter().find(|(p, _)| *p == profession).map_or("none", |(_, careers)| {
        usize::try_from(career).ok().and_then(|c| careers.get(c)).copied().unwrap_or(careers[0])
    });
    // As the game's VillagerRebuildLevelAndXpFix: a level of 0 or 1 rises to
    // one for every two trades it offers, at most 5, where that is above 1;
    // otherwise it stays, 0 included.
    let trades = data
        .get_compound("Offers")
        .and_then(|o| o.get_list("Recipes"))
        .map_or(0, |r| i64::try_from(r.len()).unwrap_or(i64::MAX));
    let rebuilt = (trades / 2).clamp(1, 5);
    let level = if matches!(career_level, 0 | 1) && rebuilt > 1 { rebuilt } else { career_level };
    let mut villager_data = Compound::new();
    villager_data.insert("profession", string(format!("minecraft:{name}")));
    villager_data.insert("level", Tag::Int(i32::try_from(level).unwrap_or(i32::MAX)));
    villager_data.insert("type", string("minecraft:plains"));
    data.insert("VillagerData", Tag::Compound(villager_data));
    if !data.contains_key("Xp") {
        let at = usize::try_from(level - 1).unwrap_or(0).min(LEVEL_XP.len() - 1);
        data.insert("Xp", Tag::Int(i32::try_from(LEVEL_XP[at]).unwrap_or(0)));
    }
}

/// Back to 1.13: the profession and career of the name, the level as the
/// career's; what 1.13 cannot say (a villager without a profession, the
/// type of another biome) is reported.
fn villager_1_14_down(data: &mut Compound, report: &mut Report) {
    if !is_villager(data) {
        return;
    }
    let Some(Tag::Compound(v)) = data.remove("VillagerData") else { return };
    data.remove("Xp");
    let name =
        v.get_str("profession").unwrap_or("minecraft:none").trim_start_matches("minecraft:").to_owned();
    let found = PROFESSIONS.iter().find_map(|(p, careers)| {
        let c = careers
            .iter()
            .skip(1)
            .position(|c| *c == name)
            .map(|i| i + 1)
            .or_else(|| (careers[0] == name).then_some(1))?;
        Some((*p, c))
    });
    let (profession, career) = found.unwrap_or_else(|| {
        report.lose(format!("villager profession {name}"));
        (0, 0)
    });
    if v.get_str("type").is_some_and(|t| t != "minecraft:plains") {
        report.lose("villager type".to_owned());
    }
    data.insert("Profession", Tag::Int(i32::try_from(profession).unwrap_or(0)));
    if data.get_str("id") == Some("minecraft:villager") {
        data.insert("Career", Tag::Int(i32::try_from(career).unwrap_or(0)));
        data.insert("CareerLevel", Tag::Int(i32::try_from(v.get_i64("level").unwrap_or(1)).unwrap_or(1)));
    }
}

/// 1.14: an ocelot of a cat's colour (CatType 1 to 3) became a cat, with
/// its owner; one of type 0 stays an ocelot, without type, owner or seat.
fn cat_1_14_up(data: &mut Compound, _: &mut Report) {
    if data.get_str("id") != Some("minecraft:ocelot") {
        return;
    }
    if data.get_i64("CatType").unwrap_or(0) > 0 {
        data.insert("id", string("minecraft:cat"));
    } else {
        for key in ["CatType", "OwnerUUID", "Sitting"] {
            data.remove(key);
        }
    }
}

/// Back to 1.13: a cat is an ocelot of its type; 1.13 has types 1 to 3 only.
fn cat_1_14_down(data: &mut Compound, report: &mut Report) {
    match data.get_str("id") {
        Some("minecraft:cat") => {
            data.insert("id", string("minecraft:ocelot"));
            let kind = data.get_i64("CatType").unwrap_or(1);
            if !(1..=3).contains(&kind) {
                report.lose(format!("cat type {kind}"));
                data.insert("CatType", Tag::Int(1));
            }
            data.remove("CollarColor");
        }
        Some("minecraft:ocelot") => {
            data.remove("Trusting");
        }
        _ => {}
    }
}

// ----- items ----------------------------------------------------------------

/// 1.14: lore lines became text components (plain text as `{"text": ...}`),
/// and a block's item data (`BlockEntityTag`) names its block entity.
fn item_1_14_up(item: &mut Compound, _: &mut Report) {
    let id = item.get_str("id").unwrap_or_default().to_owned();
    let Some(Tag::Compound(tag)) = item.get_mut("tag") else { return };
    if let Some(Tag::Compound(display)) = tag.get_mut("display")
        && let Some(Tag::List(lore)) = display.get("Lore")
    {
        let lines = lore
            .items()
            .iter()
            .map(|l| match l {
                Tag::String(s) => {
                    let text = s.as_str().unwrap_or_default().to_owned();
                    string(
                        cubit_json::Json::Object(vec![("text".to_owned(), cubit_json::Json::String(text))])
                            .to_string(),
                    )
                }
                other => other.clone(),
            })
            .collect();
        display.insert("Lore", list(lines));
    }
    if let Some(Tag::Compound(be)) = tag.get_mut("BlockEntityTag")
        && !be.contains_key("id")
        && let cubit_registry::PlacedBlockEntity::Of(kind) = cubit_registry::placed_block_entity(V1_14, &id)
    {
        be.insert("id", string(kind));
    }
}

/// Back to 1.13: lore lines as their plain text; formatting is reported.
fn item_1_14_down(item: &mut Compound, report: &mut Report) {
    let Some(Tag::Compound(tag)) = item.get_mut("tag") else { return };
    let Some(Tag::Compound(display)) = tag.get_mut("display") else { return };
    let Some(Tag::List(lore)) = display.get("Lore") else { return };
    let lines = lore
        .items()
        .iter()
        .map(|l| {
            let Tag::String(s) = l else { return l.clone() };
            let raw = s.as_str().unwrap_or_default();
            match cubit_json::parse(raw.as_bytes()) {
                Ok(json) => {
                    let (text, plain) = plain_text(&json);
                    if !plain {
                        report.lose("lore formatting".to_owned());
                    }
                    string(text)
                }
                Err(_) => string(raw),
            }
        })
        .collect();
    display.insert("Lore", list(lines));
}

/// A text component's words, and whether it said nothing but them.
fn plain_text(json: &cubit_json::Json) -> (String, bool) {
    use cubit_json::Json;
    match json {
        Json::String(s) => (s.clone(), true),
        Json::Array(parts) => {
            parts.iter().map(plain_text).fold((String::new(), true), |(t, p), (u, q)| (t + &u, p && q))
        }
        Json::Object(fields) => {
            let mut text = json.get("text").and_then(Json::as_str).unwrap_or_default().to_owned();
            let mut plain = fields.iter().all(|(k, _)| k == "text" || k == "extra");
            if let Some(Json::Array(extra)) = json.get("extra") {
                for e in extra {
                    let (t, p) = plain_text(e);
                    text += &t;
                    plain &= p;
                }
            }
            (text, plain)
        }
        other => (other.to_string(), false),
    }
}

pub(crate) fn item(item: &mut Compound, span: Span, report: &mut Report) {
    if span.from < span.to
        && let Some(id) = item.get_str("id").and_then(|id| rename(id, span))
    {
        item.insert("id", string(id));
    }
    run(
        item,
        span,
        report,
        &[
            (V1_14, item_1_14_up, item_1_14_down),
            (V1_16, gear::item_1_16_up, gear::item_1_16_down),
            (V1_20_2, gear::item_1_20_2_up, gear::item_1_20_2_down),
            (V1_20_5, componentize, decomponentize),
            (V1_21, gear::item_1_21_up, gear::item_1_21_down),
            (V1_21_2, gear::item_1_21_2_up, gear::item_1_21_2_down),
            (V1_21, nothing, trims_1_21_down),
            (V1_21_4, nothing, trims_1_21_4_down),
            (V1_21_4, model_data_up, model_data_down),
            (V1_21_5, item_1_21_5_up, item_1_21_5_down),
            (V26_3, explorer_maps_up, explorer_maps_down),
            (V26_3, gear::pot_item_up, gear::pot_item_down),
            (V26_4, nothing, freezing_down),
        ],
    );
    if span.from > span.to
        && let Some(id) = item.get_str("id").and_then(|id| rename(id, span))
    {
        item.insert("id", string(id));
    }
    rename_enchantments(item, span);
}

pub(crate) fn components_mut(item: &mut Compound) -> Option<&mut Compound> {
    match item.get_mut("components") {
        Some(Tag::Compound(c)) => Some(c),
        _ => None,
    }
}

fn nothing(_: &mut Compound, _: &mut Report) {}

/// Takes out an armour trim whose material or pattern the older game lacks:
/// since 1.20.5 it does away with an item that names one it does not know.
fn trim_without(item: &mut Compound, unknown: &[&str], report: &mut Report) {
    let Some(c) = components_mut(item) else { return };
    let named = |k: &str| {
        let name = c.get_compound("minecraft:trim")?.get_str(k)?;
        let name = name.trim_start_matches("minecraft:");
        unknown.contains(&name).then(|| name.to_owned())
    };
    if let Some(name) = named("pattern").or_else(|| named("material")) {
        c.remove("minecraft:trim");
        report.lose(format!("armor trim {name}"));
    }
}

fn trims_1_21_down(item: &mut Compound, report: &mut Report) {
    trim_without(item, &["bolt", "flow"], report);
}

fn trims_1_21_4_down(item: &mut Compound, report: &mut Report) {
    trim_without(item, &["resin"], report);
}

/// Before 26.4 there was no potion of freezing: water, as the game has it for one it does not know.
fn freezing_down(item: &mut Compound, report: &mut Report) {
    let Some(c) = components_mut(item) else { return };
    if let Some(Tag::Compound(p)) = c.get_mut("minecraft:potion_contents")
        && let Some(name) = p.get_str("potion").map(str::to_owned)
        && name.contains("freezing")
    {
        p.insert("potion", string("minecraft:water"));
        report.lose(format!("potion {name}"));
    }
}

/// 1.21.4: a custom model number became a list of floats.
fn model_data_up(item: &mut Compound, _: &mut Report) {
    if let Some(c) = components_mut(item)
        && let Some(n) = c.get_i64("minecraft:custom_model_data")
    {
        let mut m = Compound::new();
        // Model numbers are small whole numbers.
        #[allow(clippy::cast_precision_loss)]
        let f = n as f32;
        m.insert("floats", list(vec![Tag::Float(f)]));
        c.insert("minecraft:custom_model_data", Tag::Compound(m));
    }
}

fn model_data_down(item: &mut Compound, report: &mut Report) {
    if let Some(c) = components_mut(item)
        && let Some(Tag::Compound(m)) = c.remove("minecraft:custom_model_data")
    {
        match m.get_list("floats").and_then(|f| f.items().first().cloned()) {
            Some(Tag::Float(f)) if m.len() == 1 => {
                // Back to the whole number it came from.
                #[allow(clippy::cast_possible_truncation)]
                let n = f.round() as i32;
                c.insert("minecraft:custom_model_data", Tag::Int(n));
            }
            _ => report.lose("custom model data beyond one number"),
        }
    }
}

/// Components `hide_additional_tooltip` hid before 1.21.5, which hides them by name since.
const ADDITIONAL: [&str; 17] = [
    "banner_patterns",
    "bees",
    "block_entity_data",
    "block_state",
    "bundle_contents",
    "charged_projectiles",
    "container",
    "container_loot",
    "firework_explosion",
    "fireworks",
    "instrument",
    "map_id",
    "painting/variant",
    "pot_decorations",
    "potion_contents",
    "tropical_fish/pattern",
    "written_book_content",
];

/// Components that had `show_in_tooltip` before 1.21.5.
const SHOWABLE: [&str; 9] = [
    "dyed_color",
    "unbreakable",
    "enchantments",
    "stored_enchantments",
    "trim",
    "attribute_modifiers",
    "can_break",
    "can_place_on",
    "jukebox_playable",
];

/// 1.21.5: text as NBT, enchantments without `levels`, what the tooltip
/// hides in `tooltip_display`, dyed colour as a number.
fn item_1_21_5_up(item: &mut Compound, _: &mut Report) {
    let id = item.get_str("id").unwrap_or_default().to_owned();
    let Some(c) = components_mut(item) else { return };
    map_text(c, "minecraft:custom_name", text::to_nbt);
    map_text(c, "minecraft:item_name", text::to_nbt);
    map_text_list(c, "minecraft:lore", text::to_nbt);
    if let Some(Tag::Compound(book)) = c.get_mut("minecraft:written_book_content")
        && let Some(Tag::List(pages)) = book.get("pages").cloned()
    {
        let pages = pages
            .iter()
            .map(|p| match p {
                Tag::Compound(page) => {
                    let mut page = page.clone();
                    map_text(&mut page, "raw", text::to_nbt);
                    map_text(&mut page, "filtered", text::to_nbt);
                    Tag::Compound(page)
                }
                other => text::to_nbt(other),
            })
            .collect();
        book.insert("pages", list(pages));
    }
    let mut hidden: Vec<String> = Vec::new();
    for name in SHOWABLE {
        let key = format!("minecraft:{name}");
        if let Some(Tag::Compound(v)) = c.get_mut(&key)
            && let Some(show) = v.remove("show_in_tooltip")
            && show.as_i64() == Some(0)
        {
            hidden.push(key.clone());
        }
    }
    for key in ["minecraft:enchantments", "minecraft:stored_enchantments"] {
        if let Some(Tag::Compound(e)) = c.get(key).cloned()
            && let Some(levels) = e.get("levels")
        {
            c.insert(key, levels.clone());
        }
    }
    if let Some(Tag::Compound(d)) = c.get("minecraft:dyed_color").cloned()
        && let Some(rgb) = d.get("rgb")
    {
        c.insert("minecraft:dyed_color", rgb.clone());
    }
    gear::item_1_21_5_up(&id, c);
    if c.remove("minecraft:hide_additional_tooltip").is_some() {
        hidden.extend(ADDITIONAL.iter().map(|n| format!("minecraft:{n}")).filter(|k| c.contains_key(k)));
    }
    let hide_all = c.remove("minecraft:hide_tooltip").is_some();
    if !hidden.is_empty() || hide_all {
        let mut t = Compound::new();
        if hide_all {
            t.insert("hide_tooltip", Tag::Byte(1));
        }
        if !hidden.is_empty() {
            t.insert("hidden_components", list(hidden.into_iter().map(string).collect()));
        }
        c.insert("minecraft:tooltip_display", Tag::Compound(t));
    }
}

fn item_1_21_5_down(item: &mut Compound, report: &mut Report) {
    let Some(c) = components_mut(item) else { return };
    gear::item_1_21_5_down(c);
    map_text(c, "minecraft:custom_name", text::to_json);
    map_text(c, "minecraft:item_name", text::to_json);
    map_text_list(c, "minecraft:lore", text::to_json);
    if let Some(Tag::Compound(book)) = c.get_mut("minecraft:written_book_content")
        && let Some(Tag::List(pages)) = book.get("pages").cloned()
    {
        let pages = pages
            .iter()
            .map(|p| match p {
                Tag::Compound(page) if page.contains_key("raw") => {
                    let mut page = page.clone();
                    map_text(&mut page, "raw", text::to_json);
                    map_text(&mut page, "filtered", text::to_json);
                    Tag::Compound(page)
                }
                other => {
                    let mut page = Compound::new();
                    page.insert("raw", text::to_json(other));
                    Tag::Compound(page)
                }
            })
            .collect();
        book.insert("pages", list(pages));
    }
    for key in ["minecraft:enchantments", "minecraft:stored_enchantments"] {
        if let Some(Tag::Compound(levels)) = c.get(key).cloned() {
            let mut e = Compound::new();
            e.insert("levels", Tag::Compound(levels));
            c.insert(key, Tag::Compound(e));
        }
    }
    if let Some(rgb) = c.get("minecraft:dyed_color").filter(|t| t.as_i64().is_some()).cloned() {
        let mut d = Compound::new();
        d.insert("rgb", rgb);
        c.insert("minecraft:dyed_color", Tag::Compound(d));
    }
    if let Some(Tag::Compound(t)) = c.remove("minecraft:tooltip_display") {
        if t.get_i64("hide_tooltip").unwrap_or(0) != 0 {
            c.insert("minecraft:hide_tooltip", Tag::Compound(Compound::new()));
        }
        let hidden: Vec<String> = t
            .get_list("hidden_components")
            .map(|l| l.iter().filter_map(|x| x.as_str().map(str::to_owned)).collect())
            .unwrap_or_default();
        let mut additional = false;
        for key in hidden {
            let name = key.strip_prefix("minecraft:").unwrap_or(&key);
            if SHOWABLE.contains(&name) {
                if let Some(Tag::Compound(v)) = c.get_mut(&key) {
                    v.insert("show_in_tooltip", Tag::Byte(0));
                }
            } else if ADDITIONAL.contains(&name) {
                additional = true;
            } else {
                report.lose(format!("hiding {key} in the tooltip"));
            }
        }
        if additional {
            c.insert("minecraft:hide_additional_tooltip", Tag::Compound(Compound::new()));
        }
    }
}

fn rename_enchantments(item: &mut Compound, span: Span) {
    let fix = |levels: &Compound| {
        let mut out = Compound::new();
        for (k, v) in levels.iter() {
            out.insert(enchantment_id(k.as_str().unwrap_or_default(), span), v.clone());
        }
        out
    };
    if let Some(c) = components_mut(item) {
        for key in ["minecraft:enchantments", "minecraft:stored_enchantments"] {
            match c.get(key).cloned() {
                Some(Tag::Compound(e)) if e.contains_key("levels") => {
                    if let Some(Tag::Compound(levels)) = e.get("levels") {
                        let mut e = e.clone();
                        e.insert("levels", Tag::Compound(fix(levels)));
                        c.insert(key, Tag::Compound(e));
                    }
                }
                Some(Tag::Compound(levels)) => {
                    c.insert(key, Tag::Compound(fix(&levels)));
                }
                _ => {}
            }
        }
    }
}

/// 1.20: the four lines and colour of a sign became its front, with an empty back.
fn sign_sides(data: &mut Compound) {
    let empty = || string(r#""""#);
    let side = |messages: Vec<Tag>, color: &str, glowing: bool| {
        let mut c = Compound::new();
        c.insert("messages", list(messages));
        c.insert("color", string(color));
        c.insert("has_glowing_text", Tag::Byte(i8::from(glowing)));
        Tag::Compound(c)
    };
    let lines: Vec<Tag> = (1..=4)
        .map(|i| data.remove(&format!("Text{i}")).filter(|t| t.as_str().is_some()).unwrap_or_else(empty))
        .collect();
    let color =
        data.remove("Color").and_then(|t| t.as_str().map(str::to_owned)).unwrap_or_else(|| "black".into());
    let glowing = data.remove("GlowingText").and_then(|t| t.as_i64()).unwrap_or(0) != 0;
    for k in ["FilteredText1", "FilteredText2", "FilteredText3", "FilteredText4"] {
        data.remove(k);
    }
    data.insert("front_text", side(lines, &color, glowing));
    data.insert("back_text", side(vec![empty(), empty(), empty(), empty()], "black", false));
    data.insert("is_waxed", Tag::Byte(0));
}

/// Back to four lines: the front's; a back with text is lost.
fn sign_lines(data: &mut Compound, report: &mut Report) {
    let front = data.remove("front_text").and_then(|t| t.as_compound().cloned()).unwrap_or_default();
    if let Some(back) = data.remove("back_text").and_then(|t| t.as_compound().cloned()) {
        let blank = back.get_list("messages").is_none_or(|m| m.iter().all(text::is_empty));
        if !blank {
            report.lose("the back of a sign");
        }
    }
    if data.remove("is_waxed").and_then(|t| t.as_i64()).unwrap_or(0) != 0 {
        report.lose("a sign's wax");
    }
    let messages: Vec<Tag> = front.get_list("messages").map(|m| m.items().to_vec()).unwrap_or_default();
    for i in 0..4 {
        let line = messages.get(i).cloned().unwrap_or_else(|| string(r#""""#));
        data.insert(format!("Text{}", i + 1), line);
    }
    data.insert("Color", string(front.get_str("color").unwrap_or("black")));
    if front.get_i64("has_glowing_text").unwrap_or(0) != 0 {
        data.insert("GlowingText", Tag::Byte(1));
    }
}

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

/// Banner pattern codes before 1.20.5 and the names they became.
const PATTERNS: [(&str, &str); 43] = [
    ("b", "base"),
    ("bl", "square_bottom_left"),
    ("br", "square_bottom_right"),
    ("tl", "square_top_left"),
    ("tr", "square_top_right"),
    ("bs", "stripe_bottom"),
    ("ts", "stripe_top"),
    ("ls", "stripe_left"),
    ("rs", "stripe_right"),
    ("cs", "stripe_center"),
    ("ms", "stripe_middle"),
    ("drs", "stripe_downright"),
    ("dls", "stripe_downleft"),
    ("ss", "small_stripes"),
    ("cr", "cross"),
    ("sc", "straight_cross"),
    ("bt", "triangle_bottom"),
    ("tt", "triangle_top"),
    ("bts", "triangles_bottom"),
    ("tts", "triangles_top"),
    ("ld", "diagonal_left"),
    ("rd", "diagonal_up_right"),
    ("lud", "diagonal_up_left"),
    ("rud", "diagonal_right"),
    ("mc", "circle"),
    ("mr", "rhombus"),
    ("vh", "half_vertical"),
    ("hh", "half_horizontal"),
    ("vhr", "half_vertical_right"),
    ("hhb", "half_horizontal_bottom"),
    ("bo", "border"),
    ("cbo", "curly_border"),
    ("gra", "gradient"),
    ("gru", "gradient_up"),
    ("bri", "bricks"),
    ("glb", "globe"),
    ("cre", "creeper"),
    ("sku", "skull"),
    ("flo", "flower"),
    ("moj", "mojang"),
    ("pig", "piglin"),
    ("flw", "flow"),
    ("gus", "guster"),
];

fn pattern_up(c: &Compound) -> Tag {
    let code = c.get_str("Pattern").unwrap_or("b");
    let name = PATTERNS.iter().find(|(k, _)| *k == code).map_or(code, |(_, v)| v);
    let color = c
        .get_i64("Color")
        .and_then(|i| usize::try_from(i).ok())
        .and_then(|i| DYES.get(i))
        .copied()
        .unwrap_or("white");
    let mut out = Compound::new();
    out.insert("pattern", string(format!("minecraft:{name}")));
    out.insert("color", string(color));
    Tag::Compound(out)
}

fn pattern_down(c: &Compound, report: &mut Report) -> Option<Tag> {
    let name = c.get_str("pattern").unwrap_or_default().trim_start_matches("minecraft:");
    let Some((code, _)) = PATTERNS.iter().find(|(_, v)| *v == name) else {
        report.lose(format!("banner pattern {name}"));
        return None;
    };
    let color = DYES.iter().position(|d| Some(*d) == c.get_str("color")).unwrap_or(0);
    let mut out = Compound::new();
    out.insert("Pattern", string(code));
    out.insert("Color", Tag::Int(i32::try_from(color).unwrap_or(0)));
    Some(Tag::Compound(out))
}

const SHAPES: [&str; 5] = ["small_ball", "large_ball", "star", "creeper", "burst"];

fn explosion_up(c: &Compound) -> Tag {
    let mut out = Compound::new();
    let shape = c
        .get_i64("Type")
        .and_then(|i| usize::try_from(i).ok())
        .and_then(|i| SHAPES.get(i))
        .copied()
        .unwrap_or("small_ball");
    out.insert("shape", string(shape));
    if let Some(t) = c.get("Colors") {
        out.insert("colors", t.clone());
    }
    if let Some(t) = c.get("FadeColors") {
        out.insert("fade_colors", t.clone());
    }
    if c.get_i64("Trail").unwrap_or(0) != 0 {
        out.insert("has_trail", Tag::Byte(1));
    }
    if c.get_i64("Flicker").unwrap_or(0) != 0 {
        out.insert("has_twinkle", Tag::Byte(1));
    }
    Tag::Compound(out)
}

fn explosion_down(c: &Compound) -> Tag {
    let mut out = Compound::new();
    let shape = SHAPES.iter().position(|s| Some(*s) == c.get_str("shape")).unwrap_or(0);
    out.insert("Type", Tag::Byte(i8::try_from(shape).unwrap_or(0)));
    if let Some(t) = c.get("colors") {
        out.insert("Colors", t.clone());
    }
    if let Some(t) = c.get("fade_colors") {
        out.insert("FadeColors", t.clone());
    }
    if c.get_i64("has_trail").unwrap_or(0) != 0 {
        out.insert("Trail", Tag::Byte(1));
    }
    if c.get_i64("has_twinkle").unwrap_or(0) != 0 {
        out.insert("Flicker", Tag::Byte(1));
    }
    Tag::Compound(out)
}

/// `{levels: {id: level}}` from `[{id, lvl}]`, hidden from the tooltip when asked.
fn enchantments_up(list: &cubit_nbt::List, hidden: bool) -> Tag {
    let mut levels = Compound::new();
    for e in list.iter().filter_map(Tag::as_compound) {
        if let Some(id) = e.get_str("id") {
            let lvl = i32::try_from(e.get_i64("lvl").unwrap_or(1)).unwrap_or(1);
            levels.insert(id, Tag::Int(lvl));
        }
    }
    let mut out = Compound::new();
    out.insert("levels", Tag::Compound(levels));
    if hidden {
        out.insert("show_in_tooltip", Tag::Byte(0));
    }
    Tag::Compound(out)
}

fn enchantments_down(c: &Compound) -> (Tag, bool) {
    let mut items = Vec::new();
    if let Some(levels) = c.get_compound("levels") {
        for (k, v) in levels.iter() {
            let mut e = Compound::new();
            e.insert("id", Tag::String(k.clone()));
            e.insert("lvl", Tag::Short(i16::try_from(v.as_i64().unwrap_or(1)).unwrap_or(1)));
            items.push(Tag::Compound(e));
        }
    }
    (list(items), c.get_i64("show_in_tooltip") == Some(0))
}

/// A text of a book since 1.20.5, with what a server's filter left of it.
fn filtered(text: &Tag, filtered: Option<Tag>) -> Tag {
    let mut c = Compound::new();
    c.insert("raw", text.clone());
    if let Some(f) = filtered.filter(|t| t.as_str().is_some()) {
        c.insert("filtered", f);
    }
    Tag::Compound(c)
}

/// The pages of a book of before 1.20.5, taken out of its `tag` in the form
/// since; `None` where it has none. Its `filtered_pages` hold the filtered
/// text of some of them by number.
fn book_pages(tag: &mut Compound) -> Option<Tag> {
    let pages = tag.remove("pages");
    let by_number = tag.remove("filtered_pages");
    let by_number = by_number.as_ref().and_then(Tag::as_compound);
    let Some(Tag::List(pages)) = pages.filter(|p| matches!(p, Tag::List(l) if !l.is_empty())) else {
        return None;
    };
    let page =
        |(n, p): (usize, &Tag)| filtered(p, by_number.and_then(|f| f.get(n.to_string().as_str())).cloned());
    Some(list(pages.iter().enumerate().map(page).collect()))
}

/// The block entity type an item's block makes, for `block_entity_data`.
pub(crate) fn block_entity_of(item_id: &str) -> Option<&'static str> {
    match cubit_registry::placed_block_entity(i32::MAX, item_id) {
        cubit_registry::PlacedBlockEntity::Of(kind) => Some(kind),
        _ => None,
    }
}

/// The entity an item makes, for `entity_data`.
pub(crate) fn entity_of(item_id: &str) -> Option<String> {
    let path = item_id.strip_prefix("minecraft:")?;
    let kind = match path {
        "armor_stand" | "item_frame" | "glow_item_frame" | "painting" => path,
        _ => path.strip_suffix("_spawn_egg")?,
    };
    Some(format!("minecraft:{kind}"))
}

/// A map's decorations by their number before 1.20.5 and their name since
/// (a number past the list is the player's, as the game reads it).
const MAP_DECORATIONS: [&str; 34] = [
    "player",
    "frame",
    "red_marker",
    "blue_marker",
    "target_x",
    "target_point",
    "player_off_map",
    "player_off_limits",
    "mansion",
    "monument",
    "banner_white",
    "banner_orange",
    "banner_magenta",
    "banner_light_blue",
    "banner_yellow",
    "banner_lime",
    "banner_pink",
    "banner_gray",
    "banner_light_gray",
    "banner_cyan",
    "banner_purple",
    "banner_blue",
    "banner_brown",
    "banner_green",
    "banner_red",
    "banner_black",
    "red_x",
    "village_desert",
    "village_plains",
    "village_savanna",
    "village_snowy",
    "village_taiga",
    "jungle_temple",
    "swamp_hut",
];

/// The explorer maps: the decoration that marks one, the name a map of it
/// had before 26.3 (an item name), and the item it is since 26.3.
const EXPLORER_MAPS: [(&str, &str, &str); 11] = [
    ("mansion", "filled_map.mansion", "minecraft:woodland_mansion_map"),
    ("monument", "filled_map.monument", "minecraft:ocean_monument_map"),
    ("red_x", "filled_map.buried_treasure", "minecraft:buried_treasure_map"),
    ("village_desert", "filled_map.village_desert", "minecraft:desert_village_map"),
    ("village_plains", "filled_map.village_plains", "minecraft:plains_village_map"),
    ("village_savanna", "filled_map.village_savanna", "minecraft:savanna_village_map"),
    ("village_snowy", "filled_map.village_snowy", "minecraft:snowy_village_map"),
    ("village_taiga", "filled_map.village_taiga", "minecraft:taiga_village_map"),
    ("jungle_temple", "filled_map.explorer_jungle", "minecraft:jungle_pyramid_map"),
    ("swamp_hut", "filled_map.explorer_swamp", "minecraft:swamp_hut_map"),
    ("trial_chambers", "filled_map.trial_chambers", "minecraft:buried_trial_chambers_map"),
];

/// The translation key of a name in text component JSON, as items stored names before 1.20.5.
fn translate_key(name: &Tag) -> Option<String> {
    let Tag::String(s) = name else { return None };
    let json = cubit_json::parse(s.as_str()?.as_bytes()).ok()?;
    json.get("translate").and_then(cubit_json::Json::as_str).map(str::to_owned)
}

/// 1.20.5: a map's `Decorations` list became `map_decorations`, by id.
fn decorations_up(list: &cubit_nbt::List) -> Tag {
    let mut out = Compound::new();
    for d in list.iter().filter_map(Tag::as_compound) {
        let Some(id) = d.get_str("id") else { continue };
        let kind = d
            .get_i64("type")
            .and_then(|t| usize::try_from(t).ok())
            .and_then(|t| MAP_DECORATIONS.get(t))
            .unwrap_or(&"player");
        let mut e = Compound::new();
        e.insert("type", string(kind));
        e.insert("x", Tag::Double(d.get("x").and_then(Tag::as_f64).unwrap_or(0.0)));
        e.insert("z", Tag::Double(d.get("z").and_then(Tag::as_f64).unwrap_or(0.0)));
        // Rotations are whole degrees and halves.
        #[allow(clippy::cast_possible_truncation)]
        e.insert("rotation", Tag::Float(d.get("rot").and_then(Tag::as_f64).unwrap_or(0.0) as f32));
        out.insert(id, Tag::Compound(e));
    }
    Tag::Compound(out)
}

/// Back to the `Decorations` list; a decoration 1.20.4 has no number for is reported.
fn decorations_down(c: &Compound, report: &mut Report) -> Tag {
    let mut items = Vec::new();
    for (id, d) in c.iter() {
        let Some(d) = d.as_compound() else { continue };
        let name = d.get_str("type").unwrap_or("minecraft:player").trim_start_matches("minecraft:");
        let Some(n) = MAP_DECORATIONS.iter().position(|k| *k == name) else {
            report.lose(format!("map decoration {name}"));
            continue;
        };
        let mut e = Compound::new();
        e.insert("id", Tag::String(id.clone()));
        e.insert("type", Tag::Byte(i8::try_from(n).unwrap_or(0)));
        e.insert("x", Tag::Double(d.get("x").and_then(Tag::as_f64).unwrap_or(0.0)));
        e.insert("z", Tag::Double(d.get("z").and_then(Tag::as_f64).unwrap_or(0.0)));
        e.insert("rot", Tag::Double(d.get("rotation").and_then(Tag::as_f64).unwrap_or(0.0)));
        items.push(Tag::Compound(e));
    }
    list(items)
}

/// 26.3: an explorer map (one with a colour or an item name) became the
/// item of its first explorer decoration, without the old name; no map keeps
/// a colour any more.
fn explorer_maps_up(item: &mut Compound, _: &mut Report) {
    if item.get_str("id") != Some("minecraft:filled_map") {
        return;
    }
    let Some(Tag::Compound(c)) = item.get_mut("components") else { return };
    let marked = c.contains_key("minecraft:map_color") || c.contains_key("minecraft:item_name");
    c.remove("minecraft:map_color");
    if !marked {
        return;
    }
    let found = c.get_compound("minecraft:map_decorations").and_then(|d| {
        d.iter().find_map(|(_, e)| {
            let kind = e.as_compound()?.get_str("type")?.trim_start_matches("minecraft:");
            EXPLORER_MAPS.iter().find(|(k, _, _)| *k == kind)
        })
    });
    let Some((_, key, to)) = found else { return };
    let named_so = c
        .get_compound("minecraft:item_name")
        .is_some_and(|n| n.len() == 1 && n.get_str("translate") == Some(*key));
    if named_so {
        c.remove("minecraft:item_name");
    }
    item.insert("id", string(to));
}

/// The explorer maps 26.3 added with what they mark: the item, the
/// decoration, and the name it is to have where the game knows neither.
const NEW_EXPLORER_MAPS: [(&str, &str, &str); 5] = [
    ("minecraft:abandoned_camp_map", "abandoned_camp", "Abandoned Camp Map"),
    ("minecraft:buried_ancient_city_map", "ancient_city", "Buried Ancient City Map"),
    ("minecraft:buried_mineshaft_map", "mineshaft", "Buried Mineshaft Map"),
    ("minecraft:desert_pyramid_map", "desert_pyramid", "Desert Pyramid Map"),
    ("minecraft:warm_ocean_ruins_map", "ocean_ruin_warm", "Warm Ocean Ruins Map"),
];

/// Takes from an item what 26.3 first could mark on a map: a game before
/// that does not read an item with a mark it does not know. An explorer map
/// 26.3 added stays the map it shows, by its name in English.
fn new_marks_down(item: &mut Compound, report: &mut Report) {
    let id = item.get_str("id").unwrap_or_default().to_owned();
    let new = NEW_EXPLORER_MAPS.iter().find(|(k, _, _)| *k == id);
    if new.is_some() {
        item.insert("id", string("minecraft:filled_map"));
    }
    if let Some((_, _, name)) = new
        && !matches!(item.get("components"), Some(Tag::Compound(_)))
    {
        let mut c = Compound::new();
        c.insert("minecraft:item_name", string(name));
        item.insert("components", Tag::Compound(c));
        return;
    }
    let Some(Tag::Compound(c)) = item.get_mut("components") else { return };
    if let Some((_, _, name)) = new {
        let given = c.get("minecraft:item_name");
        let by_kind = given.and_then(Tag::as_compound).and_then(|n| n.get_str("translate"));
        if given.is_none() || by_kind.is_some_and(|k| k.starts_with("filled_map.")) {
            c.insert("minecraft:item_name", string(name));
        }
    }
    let Some(Tag::Compound(marks)) = c.get_mut("minecraft:map_decorations") else { return };
    let newer: Vec<String> = marks
        .iter()
        .filter_map(|(id, m)| {
            let kind = m.as_compound()?.get_str("type")?.trim_start_matches("minecraft:");
            NEW_EXPLORER_MAPS
                .iter()
                .any(|(_, k, _)| *k == kind)
                .then(|| (id.to_string_lossy().into_owned(), kind.to_owned()))
        })
        .map(|(id, kind)| {
            report.lose(format!("map decoration {kind}"));
            id
        })
        .collect();
    for id in &newer {
        marks.remove(id);
    }
    if marks.is_empty() {
        c.remove("minecraft:map_decorations");
    }
}

/// Back before 26.3: a map again, named as the explorer map it is; its colour is lost.
fn explorer_maps_down(item: &mut Compound, report: &mut Report) {
    new_marks_down(item, report);
    let id = item.get_str("id").unwrap_or_default().to_owned();
    let Some((_, key, _)) = EXPLORER_MAPS.iter().find(|(_, _, to)| *to == id) else { return };
    item.insert("id", string("minecraft:filled_map"));
    if !matches!(item.get("components"), Some(Tag::Compound(_))) {
        item.insert("components", Tag::Compound(Compound::new()));
    }
    let Some(Tag::Compound(c)) = item.get_mut("components") else { return };
    if !c.contains_key("minecraft:item_name") {
        let mut name = Compound::new();
        name.insert("translate", string(*key));
        c.insert("minecraft:item_name", Tag::Compound(name));
    }
    report.lose("explorer map colour".to_owned());
}

/// 1.20.5: `{id, Count, tag}` became `{id, count, components}`.
fn componentize(item: &mut Compound, _: &mut Report) {
    let id = item.get_str("id").unwrap_or_default().to_owned();
    let count = item.remove("Count").and_then(|t| t.as_i64()).unwrap_or(1);
    item.insert("count", Tag::Int(i32::try_from(count).unwrap_or(1)));
    let mut tag = match item.remove("tag") {
        Some(Tag::Compound(tag)) => tag,
        // A written book has its content, a title of nothing, even without a tag.
        _ if id == "minecraft:written_book" => Compound::new(),
        _ => return,
    };
    let mut c = Compound::new();
    let hide = tag.remove("HideFlags").and_then(|t| t.as_i64()).unwrap_or(0);
    let hidden = |bit: i64| hide & bit != 0;
    let put = |c: &mut Compound, k: &str, v: Tag| {
        c.insert(format!("minecraft:{k}"), v);
    };
    if let Some(Tag::Compound(mut display)) = tag.remove("display") {
        if let Some(name) = display.remove("Name") {
            // An explorer map's own name became its item name.
            let explorer = id == "minecraft:filled_map"
                && translate_key(&name).is_some_and(|k| EXPLORER_MAPS.iter().any(|(_, key, _)| *key == k));
            put(&mut c, if explorer { "item_name" } else { "custom_name" }, name);
        }
        if let Some(lore) = display.remove("Lore") {
            put(&mut c, "lore", lore);
        }
        if let Some(color) = display.remove("color") {
            let mut d = Compound::new();
            d.insert("rgb", color);
            if hidden(64) {
                d.insert("show_in_tooltip", Tag::Byte(0));
            }
            put(&mut c, "dyed_color", Tag::Compound(d));
        }
        if let Some(color) = display.remove("MapColor") {
            put(&mut c, "map_color", color);
        }
        if !display.is_empty() {
            tag.insert("display", Tag::Compound(display));
        }
    }
    if let Some(d) = tag.remove("Damage").and_then(|t| t.as_i64()).filter(|&d| d != 0) {
        put(&mut c, "damage", Tag::Int(i32::try_from(d).unwrap_or(0)));
    }
    if let Some(r) = tag.remove("RepairCost").and_then(|t| t.as_i64()).filter(|&r| r != 0) {
        put(&mut c, "repair_cost", Tag::Int(i32::try_from(r).unwrap_or(0)));
    }
    if tag.remove("Unbreakable").and_then(|t| t.as_i64()).unwrap_or(0) != 0 {
        let mut u = Compound::new();
        if hidden(4) {
            u.insert("show_in_tooltip", Tag::Byte(0));
        }
        put(&mut c, "unbreakable", Tag::Compound(u));
    }
    if let Some(Tag::List(e)) = tag.remove("Enchantments") {
        put(&mut c, "enchantments", enchantments_up(&e, hidden(1)));
    }
    if let Some(Tag::List(e)) = tag.remove("StoredEnchantments") {
        put(&mut c, "stored_enchantments", enchantments_up(&e, hidden(32)));
    }
    if let Some(m) = tag.remove("CustomModelData") {
        put(&mut c, "custom_model_data", m);
    }
    let potion = tag.remove("Potion");
    let potion_color = tag.remove("CustomPotionColor");
    if potion.is_some() || potion_color.is_some() {
        let mut p = Compound::new();
        if let Some(potion) = potion {
            p.insert("potion", potion);
        }
        if let Some(color) = potion_color {
            p.insert("custom_color", color);
        }
        put(&mut c, "potion_contents", Tag::Compound(p));
    }
    if id == "minecraft:written_book" {
        let mut b = Compound::new();
        if let Some(pages) = book_pages(&mut tag) {
            b.insert("pages", pages);
        }
        let title = tag.remove("title").filter(|t| t.as_str().is_some()).unwrap_or_else(|| string(""));
        b.insert("title", filtered(&title, tag.remove("filtered_title")));
        if let Some(author) = tag.remove("author") {
            b.insert("author", author);
        }
        if let Some(g) = tag.remove("generation").filter(|g| g.as_i64() != Some(0)) {
            b.insert("generation", Tag::Int(i32::try_from(g.as_i64().unwrap_or(0)).unwrap_or(0)));
        }
        if tag.remove("resolved").and_then(|t| t.as_i64()).unwrap_or(0) != 0 {
            b.insert("resolved", Tag::Byte(1));
        }
        put(&mut c, "written_book_content", Tag::Compound(b));
    } else if id == "minecraft:writable_book"
        && let Some(pages) = book_pages(&mut tag)
    {
        let mut b = Compound::new();
        b.insert("pages", pages);
        put(&mut c, "writable_book_content", Tag::Compound(b));
    }
    if let Some(Tag::Compound(f)) = tag.remove("Fireworks") {
        let mut out = Compound::new();
        out.insert("flight_duration", Tag::Byte(i8::try_from(f.get_i64("Flight").unwrap_or(0)).unwrap_or(0)));
        if let Some(e) = f.get_list("Explosions") {
            out.insert("explosions", list(e.iter().filter_map(Tag::as_compound).map(explosion_up).collect()));
        }
        put(&mut c, "fireworks", Tag::Compound(out));
    }
    if let Some(Tag::Compound(e)) = tag.remove("Explosion") {
        put(&mut c, "firework_explosion", explosion_up(&e));
    }
    if let Some(Tag::Compound(mut bet)) = tag.remove("BlockEntityTag") {
        if let Some(Tag::List(items)) = bet.remove("Items") {
            let slots = items
                .iter()
                .filter_map(Tag::as_compound)
                .map(|it| {
                    let mut it = it.clone();
                    let slot = it.remove("Slot").and_then(|t| t.as_i64()).unwrap_or(0);
                    let mut entry = Compound::new();
                    entry.insert("slot", Tag::Int(i32::try_from(slot).unwrap_or(0)));
                    entry.insert("item", Tag::Compound(it));
                    Tag::Compound(entry)
                })
                .collect();
            put(&mut c, "container", list(slots));
        }
        if let Some(Tag::List(p)) = bet.remove("Patterns") {
            put(
                &mut c,
                "banner_patterns",
                list(p.iter().filter_map(Tag::as_compound).map(pattern_up).collect()),
            );
        }
        gear::block_data_into_components(&mut bet, &mut c);
        if let Some(lock) = bet.remove("Lock").filter(|l| l.as_str().is_some_and(|s| !s.is_empty())) {
            put(&mut c, "lock", lock);
        }
        bet.remove("id");
        if !bet.is_empty() {
            if let Some(kind) = block_entity_of(&id) {
                bet.insert("id", string(kind));
            }
            put(&mut c, "block_entity_data", Tag::Compound(bet));
        }
    }
    if let Some(m) = tag.remove("map") {
        put(&mut c, "map_id", m);
    }
    if let Some(owner) = tag.remove("SkullOwner") {
        put(&mut c, "profile", profile_up(&owner));
    }
    if let Some(Tag::Compound(mut e)) = tag.remove("EntityTag") {
        if !e.contains_key("id")
            && let Some(kind) = entity_of(&id)
        {
            e.insert("id", string(kind));
        }
        put(&mut c, "entity_data", Tag::Compound(e));
    }
    if let Some(Tag::Compound(trim)) = tag.remove("Trim") {
        let mut t = trim.clone();
        if hidden(128) {
            t.insert("show_in_tooltip", Tag::Byte(0));
        }
        put(&mut c, "trim", Tag::Compound(t));
    }
    tag.remove("Charged");
    if let Some(Tag::List(p)) = tag.remove("ChargedProjectiles") {
        put(&mut c, "charged_projectiles", Tag::List(p));
    }
    if id == "minecraft:bundle"
        && let Some(Tag::List(items)) = tag.remove("Items")
    {
        put(&mut c, "bundle_contents", Tag::List(items));
    }
    let lodestone_pos = tag.remove("LodestonePos");
    let lodestone_dim = tag.remove("LodestoneDimension");
    let tracked = tag.remove("LodestoneTracked");
    if lodestone_pos.is_some() || tracked.is_some() {
        let mut l = Compound::new();
        if let (Some(Tag::Compound(p)), Some(dim)) = (lodestone_pos, lodestone_dim) {
            let at = |k: &str| i32::try_from(p.get_i64(k).unwrap_or(0)).unwrap_or(0);
            let mut target = Compound::new();
            target.insert("pos", Tag::IntArray(vec![at("X"), at("Y"), at("Z")]));
            target.insert("dimension", dim);
            l.insert("target", Tag::Compound(target));
        }
        if tracked.and_then(|t| t.as_i64()) == Some(0) {
            l.insert("tracked", Tag::Byte(0));
        }
        put(&mut c, "lodestone_tracker", Tag::Compound(l));
    }
    if let Some(i) = tag.remove("instrument") {
        put(&mut c, "instrument", i);
    }
    if let Some(d) = tag.remove("DebugProperty") {
        put(&mut c, "debug_stick_state", d);
    }
    if let Some(Tag::List(d)) = tag.remove("Decorations") {
        put(&mut c, "map_decorations", decorations_up(&d));
    }
    if hidden(32) && !c.contains_key("minecraft:stored_enchantments") {
        put(&mut c, "hide_additional_tooltip", Tag::Compound(Compound::new()));
    }
    gear::into_components(&id, &mut tag, hide, &mut c);
    if !tag.is_empty() {
        put(&mut c, "custom_data", Tag::Compound(tag));
    }
    if !c.is_empty() {
        item.insert("components", Tag::Compound(c));
    }
}

pub(crate) fn profile_up(owner: &Tag) -> Tag {
    // As the game's ItemStackComponentizationFix.isValidPlayerName: at most 16
    // UTF-16 units, none a space, control or past ASCII. An empty name passes.
    let valid =
        |name: &str| name.encode_utf16().count() <= 16 && name.chars().all(|c| ('!'..='~').contains(&c));
    let mut out = Compound::new();
    match owner {
        Tag::String(name) => {
            if valid(&name.to_string_lossy()) {
                out.insert("name", Tag::String(name.clone()));
            }
        }
        Tag::Compound(o) => {
            // A missing name is read as "", which the game keeps.
            let name = o.get_str("Name").unwrap_or("");
            if valid(name) {
                out.insert("name", Tag::String(name.into()));
            }
            if let Some(id) = o.get("Id") {
                out.insert("id", id.clone());
            }
            if let Some(textures) = o.get_compound("Properties").and_then(|p| p.get_list("textures")) {
                let props = textures
                    .iter()
                    .filter_map(Tag::as_compound)
                    .map(|t| {
                        let mut p = Compound::new();
                        p.insert("name", string("textures"));
                        if let Some(v) = t.get("Value") {
                            p.insert("value", v.clone());
                        }
                        if let Some(s) = t.get("Signature") {
                            p.insert("signature", s.clone());
                        }
                        Tag::Compound(p)
                    })
                    .collect();
                out.insert("properties", list(props));
            }
        }
        _ => {}
    }
    Tag::Compound(out)
}

pub(crate) fn profile_down(p: &Compound) -> Tag {
    let mut out = Compound::new();
    if let Some(name) = p.get("name") {
        out.insert("Name", name.clone());
    }
    if let Some(id) = p.get("id") {
        out.insert("Id", id.clone());
    }
    if let Some(props) = p.get_list("properties") {
        let textures = props
            .iter()
            .filter_map(Tag::as_compound)
            .filter(|t| t.get_str("name") == Some("textures"))
            .map(|t| {
                let mut x = Compound::new();
                if let Some(v) = t.get("value") {
                    x.insert("Value", v.clone());
                }
                if let Some(s) = t.get("signature") {
                    x.insert("Signature", s.clone());
                }
                Tag::Compound(x)
            })
            .collect();
        let mut properties = Compound::new();
        properties.insert("textures", list(textures));
        out.insert("Properties", Tag::Compound(properties));
    }
    Tag::Compound(out)
}

/// Back to `{id, Count, tag}`: what a tag can say again; other components are lost.
fn decomponentize(item: &mut Compound, report: &mut Report) {
    let id = item.get_str("id").unwrap_or_default().to_owned();
    let count = item.remove("count").and_then(|t| t.as_i64()).unwrap_or(1);
    item.insert("Count", Tag::Byte(i8::try_from(count.clamp(1, 127)).unwrap_or(1)));
    let Some(Tag::Compound(components)) = item.remove("components") else { return };
    let mut tag = Compound::new();
    let mut display = Compound::new();
    let mut hide = 0i64;
    for (key, value) in components.iter() {
        let key = key.as_str().unwrap_or_default();
        let name = key.strip_prefix("minecraft:").unwrap_or(key);
        let hidden = |v: &Tag| v.as_compound().and_then(|c| c.get_i64("show_in_tooltip")) == Some(0);
        match (name, value) {
            ("custom_name", v) => {
                display.insert("Name", v.clone());
            }
            ("lore", v) => {
                display.insert("Lore", v.clone());
            }
            ("dyed_color", Tag::Compound(d)) => {
                if let Some(rgb) = d.get("rgb") {
                    display.insert("color", rgb.clone());
                }
                if hidden(value) {
                    hide |= 64;
                }
            }
            ("map_color", v) => {
                display.insert("MapColor", v.clone());
            }
            ("damage", v) => {
                tag.insert("Damage", v.clone());
            }
            ("repair_cost", v) => {
                tag.insert("RepairCost", v.clone());
            }
            ("unbreakable", v) => {
                tag.insert("Unbreakable", Tag::Byte(1));
                if hidden(v) {
                    hide |= 4;
                }
            }
            ("enchantments" | "stored_enchantments", Tag::Compound(e)) => {
                let (l, h) = enchantments_down(e);
                let stored = name == "stored_enchantments";
                tag.insert(if stored { "StoredEnchantments" } else { "Enchantments" }, l);
                if h {
                    hide |= if stored { 32 } else { 1 };
                }
            }
            ("custom_model_data", v) => {
                tag.insert("CustomModelData", v.clone());
            }
            ("potion_contents", Tag::Compound(p)) => {
                if let Some(potion) = p.get("potion") {
                    tag.insert("Potion", potion.clone());
                }
                if let Some(color) = p.get("custom_color") {
                    tag.insert("CustomPotionColor", color.clone());
                }
                if let Some(e) = p.get("custom_effects") {
                    tag.insert("custom_potion_effects", e.clone());
                }
            }
            ("written_book_content", Tag::Compound(b)) => {
                let unraw = |t: &Tag| {
                    t.as_compound().and_then(|c| c.get("raw")).cloned().unwrap_or_else(|| t.clone())
                };
                if let Some(pages) = b.get_list("pages") {
                    tag.insert("pages", list(pages.iter().map(unraw).collect()));
                }
                if let Some(t) = b.get("title") {
                    tag.insert("title", unraw(t));
                }
                if let Some(a) = b.get("author") {
                    tag.insert("author", a.clone());
                }
                if let Some(g) = b.get("generation") {
                    tag.insert("generation", g.clone());
                }
                if b.get_i64("resolved").unwrap_or(0) != 0 {
                    tag.insert("resolved", Tag::Byte(1));
                }
            }
            ("writable_book_content", Tag::Compound(b)) => {
                let unraw = |t: &Tag| {
                    t.as_compound().and_then(|c| c.get("raw")).cloned().unwrap_or_else(|| t.clone())
                };
                if let Some(pages) = b.get_list("pages") {
                    tag.insert("pages", list(pages.iter().map(unraw).collect()));
                }
            }
            ("fireworks", Tag::Compound(f)) => {
                let mut out = Compound::new();
                out.insert(
                    "Flight",
                    Tag::Byte(i8::try_from(f.get_i64("flight_duration").unwrap_or(0)).unwrap_or(0)),
                );
                if let Some(e) = f.get_list("explosions") {
                    out.insert(
                        "Explosions",
                        list(e.iter().filter_map(Tag::as_compound).map(explosion_down).collect()),
                    );
                }
                tag.insert("Fireworks", Tag::Compound(out));
            }
            ("firework_explosion", Tag::Compound(e)) => {
                tag.insert("Explosion", explosion_down(e));
            }
            ("container" | "banner_patterns" | "lock" | "block_entity_data", _) => {}
            (name, _) if gear::BLOCK_DATA.contains(&name) => {}
            ("map_decorations", Tag::Compound(d)) => {
                tag.insert("Decorations", decorations_down(d, report));
            }
            ("item_name", v) if id == "minecraft:filled_map" => {
                display.insert("Name", v.clone());
            }
            ("map_id", v) => {
                tag.insert("map", v.clone());
            }
            ("profile", Tag::Compound(p)) => {
                tag.insert("SkullOwner", profile_down(p));
            }
            ("entity_data", v) => {
                tag.insert("EntityTag", v.clone());
            }
            ("trim", Tag::Compound(t)) => {
                let mut t = t.clone();
                if t.remove("show_in_tooltip").and_then(|s| s.as_i64()) == Some(0) {
                    hide |= 128;
                }
                tag.insert("Trim", Tag::Compound(t));
            }
            ("charged_projectiles", Tag::List(p)) => {
                tag.insert("Charged", Tag::Byte(i8::from(!p.is_empty())));
                tag.insert("ChargedProjectiles", Tag::List(p.clone()));
            }
            ("bundle_contents", Tag::List(p)) => {
                tag.insert("Items", Tag::List(p.clone()));
            }
            ("lodestone_tracker", Tag::Compound(l)) => {
                if let Some(target) = l.get_compound("target") {
                    if let Some(Tag::IntArray(p)) = target.get("pos")
                        && p.len() == 3
                    {
                        let mut pos = Compound::new();
                        pos.insert("X", Tag::Int(p[0]));
                        pos.insert("Y", Tag::Int(p[1]));
                        pos.insert("Z", Tag::Int(p[2]));
                        tag.insert("LodestonePos", Tag::Compound(pos));
                    }
                    if let Some(d) = target.get("dimension") {
                        tag.insert("LodestoneDimension", d.clone());
                    }
                }
                tag.insert("LodestoneTracked", Tag::Byte(i8::from(l.get_i64("tracked") != Some(0))));
            }
            ("instrument", v) => {
                tag.insert("instrument", v.clone());
            }
            ("debug_stick_state", v) => {
                tag.insert("DebugProperty", v.clone());
            }
            ("hide_additional_tooltip", _) => hide |= 32,
            ("custom_data", Tag::Compound(d)) => {
                for (k, v) in d.iter() {
                    if !tag.contains_key(k.as_str().unwrap_or_default()) {
                        tag.insert(k.clone(), v.clone());
                    }
                }
            }
            _ => {
                if !gear::from_component((&id, name), value, &mut tag, &mut hide, report) {
                    report.lose(format!("{key} on items"));
                }
            }
        }
    }
    // Block entity parts back into BlockEntityTag.
    let mut bet = components.get_compound("minecraft:block_entity_data").cloned().unwrap_or_default();
    bet.remove("id");
    if let Some(slots) = components.get_list("minecraft:container") {
        let items = slots
            .iter()
            .filter_map(Tag::as_compound)
            .filter_map(|e| {
                let mut it = e.get_compound("item")?.clone();
                it.insert("Slot", Tag::Byte(i8::try_from(e.get_i64("slot").unwrap_or(0)).unwrap_or(0)));
                Some(Tag::Compound(it))
            })
            .collect();
        bet.insert("Items", list(items));
    }
    if let Some(p) = components.get_list("minecraft:banner_patterns") {
        bet.insert(
            "Patterns",
            list(p.iter().filter_map(Tag::as_compound).filter_map(|c| pattern_down(c, report)).collect()),
        );
    }
    gear::block_data_from_components(&components, &mut bet);
    if let Some(lock) = components.get("minecraft:lock").filter(|l| l.as_str().is_some()) {
        bet.insert("Lock", lock.clone());
    } else if components.contains_key("minecraft:lock") {
        report.lose("a lock on items");
    }
    if !bet.is_empty() {
        tag.insert("BlockEntityTag", Tag::Compound(bet));
    }
    if !display.is_empty() {
        tag.insert("display", Tag::Compound(display));
    }
    if hide != 0 {
        tag.insert("HideFlags", Tag::Int(i32::try_from(hide).unwrap_or(0)));
    }
    if !tag.is_empty() {
        item.insert("tag", Tag::Compound(tag));
    }
}
