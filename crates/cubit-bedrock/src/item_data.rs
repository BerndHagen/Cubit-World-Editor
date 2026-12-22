//! What sets an item stack apart besides its name, lore, enchantments and
//! wear, between the editions: a potion's kind, a banner's patterns, dyed
//! leather, an armour trim, fireworks, a goat horn's sound, what a bundle
//! holds or a crossbow is loaded with.
//!
//! Bedrock keeps some of it as the stack's `Damage`: potions by number
//! ([`POTIONS`], an arrow's the number and one), a stew by its flower
//! ([`STEWS`]), a goat horn, an ominous bottle. The rest is in its `tag`.
//! The forms are those the Bedrock server gives such items when it makes
//! them (scripts, crafters and loot tables; `tools/gate/convert-items.mjs`),
//! but for a loaded crossbow's.

use cubit_nbt::{Compound, List, Tag, TagKind};
use cubit_registry::bedrock as table;

use crate::block_data::COLOURS;
use crate::block_entities::{PATTERNS, SIGN_COLOURS};
use crate::convert::{bedrock_stack, java_stack};

/// Potions by Bedrock's number, as Java names them; the mundane one that
/// lasts and the one of decay Java has not.
const POTIONS: [&str; 49] = [
    "water",
    "mundane",
    "long_mundane",
    "thick",
    "awkward",
    "night_vision",
    "long_night_vision",
    "invisibility",
    "long_invisibility",
    "leaping",
    "long_leaping",
    "strong_leaping",
    "fire_resistance",
    "long_fire_resistance",
    "swiftness",
    "long_swiftness",
    "strong_swiftness",
    "slowness",
    "long_slowness",
    "water_breathing",
    "long_water_breathing",
    "healing",
    "strong_healing",
    "harming",
    "strong_harming",
    "poison",
    "long_poison",
    "strong_poison",
    "regeneration",
    "long_regeneration",
    "strong_regeneration",
    "strength",
    "long_strength",
    "strong_strength",
    "weakness",
    "long_weakness",
    "wither",
    "turtle_master",
    "long_turtle_master",
    "strong_turtle_master",
    "slow_falling",
    "long_slow_falling",
    "strong_slowness",
    "wind_charged",
    "weaving",
    "oozing",
    "infested",
    "freezing",
    "long_freezing",
];
const LONG_MUNDANE: usize = 2;
/// The potion of decay, and what it does: wither II for 40 seconds.
const DECAY: usize = 36;
const DECAY_TICKS: i32 = 800;

/// A suspicious stew's effect and how long it lasts, by the number of its flower.
const STEWS: [(&str, i32); 13] = [
    ("night_vision", 100),
    ("jump_boost", 100),
    ("weakness", 140),
    ("blindness", 220),
    ("poison", 220),
    ("saturation", 7),
    ("saturation", 7),
    ("fire_resistance", 60),
    ("regeneration", 140),
    ("wither", 140),
    ("night_vision", 100),
    ("blindness", 220),
    ("nausea", 140),
];

const HORNS: [&str; 8] = ["ponder", "sing", "seek", "feel", "admire", "call", "yearn", "dream"];
const SHAPES: [&str; 5] = ["small_ball", "large_ball", "star", "creeper", "burst"];
/// The colours Java's fireworks burn in, by Bedrock's number of the dye.
const FIREWORK_COLOURS: [i32; 16] = [
    1_973_019, 11_743_532, 3_887_386, 5_320_730, 2_437_522, 8_073_150, 2_651_799, 11_250_603, 4_408_131,
    14_188_952, 4_312_372, 14_602_026, 6_719_955, 12_801_229, 15_435_844, 15_790_320,
];
/// Java's banner of a raid's captain, which Bedrock has as a type of its own.
const OMINOUS: [(&str, &str); 8] = [
    ("rhombus", "cyan"),
    ("stripe_bottom", "light_gray"),
    ("stripe_center", "gray"),
    ("border", "light_gray"),
    ("stripe_middle", "black"),
    ("half_horizontal", "light_gray"),
    ("circle", "light_gray"),
    ("border", "black"),
];
/// Slots a bundle's record lists, empty ones too, and what a bundle weighs itself.
const BUNDLE_SLOTS: i64 = 64;
const BUNDLE_WEIGHT: i64 = 4;

fn short(id: &str) -> &str {
    id.strip_prefix("minecraft:").unwrap_or(id)
}

fn full(id: &str) -> Tag {
    Tag::String(format!("minecraft:{id}").as_str().into())
}

fn compounds(items: Vec<Compound>) -> Tag {
    let items = items.into_iter().map(Tag::Compound).collect();
    Tag::List(List::from_items(items).unwrap_or(List::empty(TagKind::Compound)))
}

fn entries<'a>(c: &'a Compound, key: &str) -> impl Iterator<Item = &'a Compound> {
    c.get_list(key).into_iter().flat_map(List::iter).filter_map(Tag::as_compound)
}

fn whole(n: i64) -> i32 {
    i32::try_from(n).unwrap_or(0)
}

fn colour_name(bedrock: i64) -> Option<&'static str> {
    COLOURS.get(usize::try_from(15 - bedrock).ok()?).copied()
}

fn colour_number(java: &str) -> Option<i32> {
    COLOURS.iter().position(|c| *c == java).and_then(|i| i32::try_from(15 - i).ok())
}

// ----- Banners

/// Bedrock's `Patterns` as Java's.
pub(crate) fn java_patterns(b: &Compound, left_out: &mut Vec<String>) -> Vec<Compound> {
    if b.get_i64("Type") == Some(1) {
        return OMINOUS.iter().map(|(pattern, colour)| java_pattern(pattern, colour)).collect();
    }
    let one = |p: &Compound| {
        let code = p.get_str("Pattern")?;
        let Some((name, _)) = PATTERNS.iter().find(|(_, c)| *c == code) else {
            left_out.push(format!("banner pattern {code}"));
            return None;
        };
        Some(java_pattern(name, colour_name(p.get_i64("Color")?)?))
    };
    entries(b, "Patterns").filter_map(one).collect()
}

fn java_pattern(name: &str, colour: &str) -> Compound {
    let mut out = Compound::new();
    out.insert("color", Tag::String(colour.into()));
    out.insert("pattern", full(name));
    out
}

/// Java's patterns as Bedrock's `Patterns`.
pub(crate) fn bedrock_patterns<'a>(
    patterns: impl Iterator<Item = &'a Compound>,
    left_out: &mut Vec<String>,
) -> Vec<Compound> {
    let one = |p: &Compound| {
        let pattern = p.get_str("pattern").map(short)?;
        let Some((_, code)) = PATTERNS.iter().find(|(n, _)| *n == pattern) else {
            left_out.push(format!("banner pattern {pattern}"));
            return None;
        };
        let mut out = Compound::new();
        out.insert("Color", Tag::Int(colour_number(p.get_str("color")?)?));
        out.insert("Pattern", Tag::String((*code).into()));
        Some(out)
    };
    patterns.filter_map(one).collect()
}

/// Whether Java's patterns are those of a raid captain's banner.
pub(crate) fn is_ominous<'a>(patterns: impl Iterator<Item = &'a Compound>) -> bool {
    let mut wanted = OMINOUS.iter();
    let same = |p: &Compound| {
        wanted
            .next()
            .is_some_and(|(n, c)| p.get_str("pattern").map(short) == Some(n) && p.get_str("color") == Some(c))
    };
    patterns.map(same).fold(0, |n, same| if same { n + 1 } else { usize::MAX / 2 }) == OMINOUS.len()
}

// ----- Fireworks

fn java_explosion(b: &Compound) -> Compound {
    let colours = |key: &str| {
        let numbers = match b.get(key) {
            Some(Tag::ByteArray(a)) => a.as_slice(),
            _ => &[],
        };
        let of = |n: &i8| FIREWORK_COLOURS.get(usize::try_from(*n).ok()?).copied();
        Tag::IntArray(numbers.iter().filter_map(of).collect())
    };
    let shape = b.get_i64("FireworkType").and_then(|n| SHAPES.get(usize::try_from(n).ok()?));
    let mut out = Compound::new();
    out.insert("shape", Tag::String((*shape.unwrap_or(&SHAPES[0])).into()));
    out.insert("colors", colours("FireworkColor"));
    out.insert("fade_colors", colours("FireworkFade"));
    for (java, bedrock) in [("has_trail", "FireworkTrail"), ("has_twinkle", "FireworkFlicker")] {
        out.insert(java, Tag::Byte(i8::from(b.get_i64(bedrock).is_some_and(|n| n != 0))));
    }
    out
}

/// The closest of the sixteen colours Bedrock's fireworks burn in, and
/// whether it is the same.
fn firework_colour(rgb: i32) -> (usize, bool) {
    let part = |c: i32, by: i32| i64::from(c >> by & 0xff);
    let off = |c: i32| [16, 8, 0].map(|by| (part(c, by) - part(rgb, by)).pow(2)).iter().sum::<i64>();
    let (n, c) = FIREWORK_COLOURS.iter().enumerate().min_by_key(|(_, c)| off(**c)).unwrap_or((15, &rgb));
    (n, *c == rgb)
}

fn bedrock_explosion(j: &Compound, left_out: &mut Vec<String>) -> Compound {
    let mut colours = |key: &str| {
        let rgb: Vec<i32> = match j.get(key) {
            Some(Tag::IntArray(a)) => a.clone(),
            Some(Tag::List(l)) => l.iter().filter_map(Tag::as_i64).map(whole).collect(),
            _ => Vec::new(),
        };
        let one = |c: &i32| {
            let (n, same) = firework_colour(*c);
            if !same {
                left_out.push("a firework's own colour, now the closest dye's".to_owned());
            }
            i8::try_from(n).unwrap_or(15)
        };
        Tag::ByteArray(rgb.iter().map(one).collect())
    };
    let (main, fade) = (colours("colors"), colours("fade_colors"));
    let shape = SHAPES.iter().position(|s| Some(*s) == j.get_str("shape")).unwrap_or(0);
    let flag = |key: &str| Tag::Byte(i8::from(j.get_i64(key).is_some_and(|n| n != 0)));
    let mut out = Compound::new();
    out.insert("FireworkColor", main);
    out.insert("FireworkFade", fade);
    out.insert("FireworkFlicker", flag("has_twinkle"));
    out.insert("FireworkTrail", flag("has_trail"));
    out.insert("FireworkType", Tag::Byte(i8::try_from(shape).unwrap_or(0)));
    out
}

// ----- Bedrock to Java

/// What a Bedrock stack's number says of the item, set in `components`;
/// the Java item where the number makes it another.
pub(crate) fn java_kind(
    java: &'static str,
    damage: i64,
    components: &mut Compound,
    left_out: &mut Vec<String>,
) -> &'static str {
    let number = usize::try_from(damage).unwrap_or(0);
    let mut potion = |number: usize| {
        let mut c = Compound::new();
        if number == DECAY {
            let mut effect = Compound::new();
            effect.insert("id", full("wither"));
            effect.insert("amplifier", Tag::Byte(1));
            effect.insert("duration", Tag::Int(DECAY_TICKS));
            c.insert("custom_effects", compounds(vec![effect]));
        } else if let Some(name) = POTIONS.get(number) {
            c.insert("potion", full(if number == LONG_MUNDANE { "mundane" } else { name }));
        } else {
            left_out.push(format!("potion number {number}"));
        }
        components.insert("minecraft:potion_contents", Tag::Compound(c));
    };
    match short(java) {
        "potion" | "splash_potion" | "lingering_potion" => potion(number),
        "arrow" if number > 0 => {
            potion(number - 1);
            return "minecraft:tipped_arrow";
        }
        "filled_map" => {
            if let Some((kind, name)) = crate::map_marks::kind(damage) {
                if let Some(name) = name {
                    components.insert("minecraft:item_name", name);
                }
                return kind;
            }
        }
        "suspicious_stew" => {
            if let Some((id, duration)) = STEWS.get(number) {
                let mut effect = Compound::new();
                effect.insert("id", full(id));
                effect.insert("duration", Tag::Int(*duration));
                components.insert("minecraft:suspicious_stew_effects", compounds(vec![effect]));
            }
        }
        "goat_horn" => {
            if let Some(horn) = HORNS.get(number) {
                components.insert("minecraft:instrument", full(&format!("{horn}_goat_horn")));
            }
        }
        "ominous_bottle" => {
            components.insert("minecraft:ominous_bottle_amplifier", Tag::Int(whole(damage.clamp(0, 4))));
        }
        _ => {}
    }
    java
}

/// Sets what `key` of a Bedrock stack's `tag` says in `components`; `false`
/// where it is none of this module's. `java` may become another item.
pub(crate) fn java_component(
    java: &mut &'static str,
    key: &str,
    tag: &Compound,
    components: &mut Compound,
    left_out: &mut Vec<String>,
) -> bool {
    let Some(v) = tag.get(key) else { return false };
    let banner = java.ends_with("_banner");
    let mut put = |key: &str, v: Tag| {
        components.insert(format!("minecraft:{key}").as_str(), v);
    };
    match key {
        "RepairCost" => put("repair_cost", Tag::Int(whole(v.as_i64().unwrap_or(0)))),
        "Unbreakable" => {
            if v.as_i64().is_some_and(|n| n != 0) {
                put("unbreakable", Tag::Compound(Compound::new()));
            }
        }
        // A firework star's colour comes from its explosion in Java.
        "customColor" if *java == "minecraft:firework_star" => {}
        "customColor" => {
            put("dyed_color", Tag::Int(whole(v.as_i64().unwrap_or(0)) & 0x00ff_ffff));
        }
        // Both what a banner is of; a shield has its colour here.
        "Type" if banner && v.as_i64() == Some(1) => {
            *java = "minecraft:white_banner";
            put("banner_patterns", compounds(java_patterns(tag, left_out)));
        }
        "Type" if banner || *java == "minecraft:shield" => {}
        "Patterns" => {
            let patterns = java_patterns(tag, left_out);
            if !patterns.is_empty() {
                put("banner_patterns", compounds(patterns));
            }
        }
        "Base" if banner => {}
        "Base" => {
            if let Some(colour) = v.as_i64().and_then(colour_name) {
                put("base_color", Tag::String(colour.into()));
            }
        }
        "Trim" => {
            let Tag::Compound(trim) = v else { return false };
            let mut out = Compound::new();
            for (to, from) in [("material", "Material"), ("pattern", "Pattern")] {
                out.insert(to, full(short(trim.get_str(from).unwrap_or_default())));
            }
            put("trim", Tag::Compound(out));
        }
        "FireworksItem" => {
            let Tag::Compound(explosion) = v else { return false };
            put("firework_explosion", Tag::Compound(java_explosion(explosion)));
        }
        "Fireworks" => {
            let Tag::Compound(f) = v else { return false };
            let flight = f.get_i64("Flight").unwrap_or(1).clamp(0, 127);
            let mut out = Compound::new();
            out.insert("explosions", compounds(entries(f, "Explosions").map(java_explosion).collect()));
            out.insert("flight_duration", Tag::Byte(i8::try_from(flight).unwrap_or(1)));
            put("fireworks", Tag::Compound(out));
        }
        "chargedItem" => {
            let Tag::Compound(loaded) = v else { return false };
            if let Some(stack) = java_stack(loaded, left_out) {
                put("charged_projectiles", compounds(vec![stack]));
            }
        }
        "storage_item_component_content" => {
            let held: Vec<Compound> = entries(tag, key).filter_map(|s| java_stack(s, left_out)).collect();
            if !held.is_empty() {
                put("bundle_contents", compounds(held));
            }
        }
        // Worked out again from what it holds.
        "bundle_weight" => {}
        "sherds" => {
            if let Some(sides) = crate::block_entities::java_sherds(v) {
                put("pot_decorations", sides);
            }
        }
        _ => return false,
    }
    true
}

// ----- Java to Bedrock

/// The Bedrock item a Java item is a kind of, where the number tells them apart.
pub(crate) fn plain_item(java: &str) -> &str {
    match java {
        "minecraft:tipped_arrow" => "minecraft:arrow",
        _ if crate::map_marks::is_explorer_map(java) => "minecraft:filled_map",
        _ => java,
    }
}

/// Sets what a Java component says in a Bedrock stack's `tag`, or in its
/// `damage`; `false` where it is none of this module's.
pub(crate) fn bedrock_component(
    java: &str,
    key: &str,
    v: &Tag,
    tag: &mut Compound,
    damage: &mut Option<i16>,
    left_out: &mut Vec<String>,
) -> bool {
    let list = || match v {
        Tag::List(l) => l.iter().filter_map(Tag::as_compound).collect(),
        _ => Vec::new(),
    };
    match (key, v) {
        ("repair_cost", _) => _ = tag.insert("RepairCost", Tag::Int(whole(v.as_i64().unwrap_or(0)))),
        ("pot_decorations", _) => {
            if let Some(sherds) = crate::block_entities::bedrock_sherds(v) {
                tag.insert("sherds", sherds);
            }
        }
        ("unbreakable", _) => _ = tag.insert("Unbreakable", Tag::Byte(1)),
        ("dyed_color", _) => {
            let rgb = whole(v.as_i64().unwrap_or(0)) & 0x00ff_ffff;
            tag.insert("customColor", Tag::Int(rgb | i32::from_ne_bytes(0xff00_0000u32.to_ne_bytes())));
        }
        ("base_color", Tag::String(s)) => {
            if let Some(n) = colour_number(&s.to_string_lossy()) {
                tag.insert("Base", Tag::Int(n));
                tag.insert("Type", Tag::Int(0));
            }
        }
        ("banner_patterns", _) => {
            if java.ends_with("_banner") && is_ominous(list().into_iter()) {
                tag.insert("Type", Tag::Int(1));
                // The game's own is of the first colour, which it does not show.
                *damage = Some(0);
            } else {
                let patterns = bedrock_patterns(list().into_iter(), left_out);
                if !patterns.is_empty() {
                    tag.insert("Patterns", compounds(patterns));
                }
            }
        }
        // The name the game gives a captain's banner.
        ("item_name", _) if java.ends_with("_banner") => {}
        ("trim", Tag::Compound(t)) => {
            let mut out = Compound::new();
            for (to, from) in [("Material", "material"), ("Pattern", "pattern")] {
                out.insert(to, Tag::String(short(t.get_str(from).unwrap_or_default()).into()));
            }
            tag.insert("Trim", Tag::Compound(out));
        }
        ("firework_explosion", Tag::Compound(e)) => {
            let explosion = bedrock_explosion(e, left_out);
            if let Some(Tag::ByteArray(colours)) = explosion.get("FireworkColor")
                && let Some(first) = colours.first()
            {
                *damage = Some(i16::from(*first));
                tag.insert("customColor", Tag::Int(star_colour(colours)));
            }
            tag.insert("FireworksItem", Tag::Compound(explosion));
        }
        ("fireworks", Tag::Compound(f)) => {
            let explosions = entries(f, "explosions").map(|e| bedrock_explosion(e, left_out)).collect();
            let flight = f.get_i64("flight_duration").unwrap_or(1).clamp(0, 127);
            let mut out = Compound::new();
            out.insert("Explosions", compounds(explosions));
            out.insert("Flight", Tag::Byte(i8::try_from(flight).unwrap_or(1)));
            tag.insert("Fireworks", Tag::Compound(out));
        }
        ("potion_contents", _) => {
            let by = i16::from(java == "minecraft:tipped_arrow");
            *damage = Some(potion_number(v, left_out).map_or(by, |n| n + by));
        }
        ("suspicious_stew_effects", _) => {
            let effects = list();
            let of = |e: &&Compound| STEWS.iter().position(|(id, _)| e.get_str("id").map(short) == Some(id));
            match effects.first().and_then(of) {
                Some(n) if effects.len() == 1 => *damage = i16::try_from(n).ok(),
                _ if effects.is_empty() => {}
                _ => left_out.push("a stew's own effects".to_owned()),
            }
        }
        ("instrument", Tag::String(s)) => {
            let name = s.to_string_lossy();
            let horn = short(&name).trim_end_matches("_goat_horn");
            match HORNS.iter().position(|h| *h == horn) {
                Some(n) => *damage = i16::try_from(n).ok(),
                None => left_out.push(format!("instrument {name}")),
            }
        }
        ("ominous_bottle_amplifier", _) => {
            *damage = i16::try_from(v.as_i64().unwrap_or(0).clamp(0, 4)).ok();
        }
        ("charged_projectiles", _) => {
            let loaded = list();
            // Three of one are one shot with multishot, which Bedrock keeps once.
            if let Some(stack) = loaded.first().and_then(|s| bedrock_stack(s, left_out)) {
                tag.insert("chargedItem", Tag::Compound(stack));
            }
        }
        ("bundle_contents", _) => {
            let held: Vec<Compound> = list().into_iter().filter_map(|s| bedrock_stack(s, left_out)).collect();
            let mut slots = held.into_iter();
            let mut weight = BUNDLE_WEIGHT;
            let mut all = Vec::new();
            for slot in 0..BUNDLE_SLOTS {
                let mut stack = slots.next().unwrap_or_else(|| {
                    let mut empty = Compound::new();
                    empty.insert("Count", Tag::Byte(0));
                    empty.insert("Damage", Tag::Short(0));
                    empty.insert("Name", Tag::String("".into()));
                    empty.insert("WasPickedUp", Tag::Byte(0));
                    empty
                });
                let count = stack.get_i64("Count").unwrap_or(0);
                let most = stack.get_str("Name").and_then(|n| table::item(n, 0)).map_or(64, |i| i.max_stack);
                weight += count * 64 / i64::from(most.max(1));
                crate::players::put_sorted(&mut stack, "Slot", Tag::Byte(i8::try_from(slot).unwrap_or(0)));
                all.push(stack);
            }
            if weight > BUNDLE_WEIGHT {
                tag.insert("bundle_weight", Tag::Int(whole(weight)));
                tag.insert("storage_item_component_content", compounds(all));
            }
        }
        _ => return false,
    }
    true
}

/// Bedrock's number for what a Java potion holds; `None` for water.
fn potion_number(contents: &Tag, left_out: &mut Vec<String>) -> Option<i16> {
    let (name, own) = match contents {
        Tag::String(s) => (Some(s.to_string_lossy().into_owned()), Vec::new()),
        Tag::Compound(c) => {
            (c.get_str("potion").map(str::to_owned), entries(c, "custom_effects").cloned().collect())
        }
        _ => (None, Vec::new()),
    };
    let decay = |e: &Compound| {
        e.get_str("id").map(short) == Some("wither") && e.get_i64("duration") == Some(i64::from(DECAY_TICKS))
    };
    let number = match (&name, own.as_slice()) {
        (None, [e]) if decay(e) => return i16::try_from(DECAY).ok(),
        (Some(name), _) => {
            let found = POTIONS.iter().position(|p| *p == short(name)).filter(|n| *n != DECAY);
            if found.is_none() {
                left_out.push(format!("potion {name}, which Bedrock has not"));
            }
            found
        }
        (None, _) => None,
    };
    if !own.is_empty() {
        left_out.push("a potion's own effects".to_owned());
    }
    number.and_then(|n| i16::try_from(n).ok())
}

/// The colour a star of such explosions has: its dyes' mixed.
fn star_colour(colours: &[i8]) -> i32 {
    let of = |n: &i8| SIGN_COLOURS.get(usize::try_from(15 - n).ok()?).map(|(_, c)| *c);
    let found: Vec<i32> = colours.iter().filter_map(of).collect();
    let n = i32::try_from(found.len().max(1)).unwrap_or(1);
    let mixed = |by: i32| (found.iter().map(|c| c >> by & 0xff).sum::<i32>() / n) << by;
    i32::from_ne_bytes(0xff00_0000u32.to_ne_bytes()) | mixed(16) | mixed(8) | mixed(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snbt(t: &str) -> Compound {
        match cubit_nbt::snbt::parse(t).unwrap() {
            Tag::Compound(c) => c,
            _ => unreachable!(),
        }
    }

    /// Stacks as the Bedrock server made them, and what each is in Java.
    const PAIRS: [(&str, &str); 17] = [
        (
            r#"{Name: "minecraft:potion", Damage: 5s}"#,
            r#"{id: "minecraft:potion", components: {"minecraft:potion_contents": {potion: "minecraft:night_vision"}}}"#,
        ),
        (
            r#"{Name: "minecraft:splash_potion", Damage: 42s}"#,
            r#"{id: "minecraft:splash_potion", components: {"minecraft:potion_contents": {potion: "minecraft:strong_slowness"}}}"#,
        ),
        (
            r#"{Name: "minecraft:potion", Damage: 36s}"#,
            r#"{id: "minecraft:potion", components: {"minecraft:potion_contents": {custom_effects: [{id: "minecraft:wither", amplifier: 1b, duration: 800}]}}}"#,
        ),
        (
            r#"{Name: "minecraft:arrow", Damage: 23s}"#,
            r#"{id: "minecraft:tipped_arrow", components: {"minecraft:potion_contents": {potion: "minecraft:strong_healing"}}}"#,
        ),
        (
            r#"{Name: "minecraft:suspicious_stew", Damage: 9s}"#,
            r#"{id: "minecraft:suspicious_stew", components: {"minecraft:suspicious_stew_effects": [{id: "minecraft:wither", duration: 140}]}}"#,
        ),
        (
            r#"{Name: "minecraft:goat_horn", Damage: 5s}"#,
            r#"{id: "minecraft:goat_horn", components: {"minecraft:instrument": "minecraft:call_goat_horn"}}"#,
        ),
        (
            r#"{Name: "minecraft:ominous_bottle", Damage: 3s}"#,
            r#"{id: "minecraft:ominous_bottle", components: {"minecraft:ominous_bottle_amplifier": 3}}"#,
        ),
        (
            r#"{Name: "minecraft:iron_helmet", Damage: 0s, tag: {Trim: {Material: "amethyst", Pattern: "coast"}}}"#,
            r#"{id: "minecraft:iron_helmet", components: {"minecraft:trim": {material: "minecraft:amethyst", pattern: "minecraft:coast"}}}"#,
        ),
        (
            r#"{Name: "minecraft:leather_boots", Damage: 0s, tag: {RepairCost: 3, customColor: -425955}}"#,
            r#"{id: "minecraft:leather_boots", components: {"minecraft:repair_cost": 3, "minecraft:dyed_color": 16351261}}"#,
        ),
        (
            r#"{Name: "minecraft:banner", Damage: 1s, tag: {Patterns: [{Color: 15, Pattern: "cre"}, {Color: 4, Pattern: "bs"}], Type: 0}}"#,
            r#"{id: "minecraft:red_banner", components: {"minecraft:banner_patterns": [{color: "white", pattern: "minecraft:creeper"}, {color: "blue", pattern: "minecraft:stripe_bottom"}]}}"#,
        ),
        (
            r#"{Name: "minecraft:banner", Damage: 0s, tag: {Type: 1}}"#,
            r#"{id: "minecraft:white_banner", components: {"minecraft:banner_patterns": [{color: "cyan", pattern: "minecraft:rhombus"}, {color: "light_gray", pattern: "minecraft:stripe_bottom"}, {color: "gray", pattern: "minecraft:stripe_center"}, {color: "light_gray", pattern: "minecraft:border"}, {color: "black", pattern: "minecraft:stripe_middle"}, {color: "light_gray", pattern: "minecraft:half_horizontal"}, {color: "light_gray", pattern: "minecraft:circle"}, {color: "black", pattern: "minecraft:border"}]}}"#,
        ),
        (
            r#"{Name: "minecraft:shield", Damage: 0s, tag: {Base: 1, Type: 0}}"#,
            r#"{id: "minecraft:shield", components: {"minecraft:base_color": "red"}}"#,
        ),
        (
            r#"{Name: "minecraft:firework_star", Damage: 1s, tag: {FireworksItem: {FireworkColor: [B; 1b, 4b], FireworkFade: [B;], FireworkFlicker: 1b, FireworkTrail: 1b, FireworkType: 1b}, customColor: -9029272}}"#,
            r#"{id: "minecraft:firework_star", components: {"minecraft:firework_explosion": {shape: "large_ball", colors: [I; 11743532, 2437522], fade_colors: [I;], has_trail: 1b, has_twinkle: 1b}}}"#,
        ),
        (
            r#"{Name: "minecraft:firework_rocket", Damage: 0s, tag: {Fireworks: {Explosions: [{FireworkColor: [B; 15b], FireworkFade: [B; 0b], FireworkFlicker: 0b, FireworkTrail: 0b, FireworkType: 2b}], Flight: 2b}}}"#,
            r#"{id: "minecraft:firework_rocket", components: {"minecraft:fireworks": {explosions: [{shape: "star", colors: [I; 15790320], fade_colors: [I; 1973019], has_trail: 0b, has_twinkle: 0b}], flight_duration: 2b}}}"#,
        ),
        (
            r#"{Name: "minecraft:crossbow", Damage: 0s, tag: {chargedItem: {Count: 1b, Damage: 0s, Name: "minecraft:arrow", WasPickedUp: 0b}}}"#,
            r#"{id: "minecraft:crossbow", components: {"minecraft:charged_projectiles": [{id: "minecraft:arrow", count: 1}]}}"#,
        ),
        (
            r#"{Name: "minecraft:written_book", Damage: 0s, tag: {author: "Me", generation: 0, pages: [{photoname: "", text: "one"}], title: "Title"}}"#,
            r#"{id: "minecraft:written_book", components: {"minecraft:written_book_content": {pages: [{raw: "one"}], title: {raw: "Title"}, author: "Me", generation: 0, resolved: 1b}}}"#,
        ),
        (
            r#"{Name: "minecraft:diamond_sword", Damage: 0s, tag: {Unbreakable: 1b}}"#,
            r#"{id: "minecraft:diamond_sword", components: {"minecraft:unbreakable": {}}}"#,
        ),
    ];

    #[test]
    fn items_keep_what_sets_them_apart_both_ways() {
        for (bedrock, java) in PAIRS {
            let mut b = snbt(bedrock);
            let j = snbt(&java.replacen("components:", "count: 1, components:", 1));
            b.insert("Count", Tag::Byte(1));
            let mut lost = Vec::new();
            assert_eq!(java_stack(&b, &mut lost).unwrap(), j, "{bedrock}");
            let back = bedrock_stack(&j, &mut lost).unwrap();
            for key in ["Name", "Damage"] {
                assert_eq!(back.get(key), b.get(key), "{key} of {java}");
            }
            let tag = |c: &Compound| {
                let mut t = c.get_compound("tag").cloned().unwrap_or_default();
                t.remove("Damage");
                if t.get_i64("Type") == Some(0) {
                    t.remove("Type");
                }
                t
            };
            assert_eq!(tag(&back), tag(&b), "{java}");
            assert!(lost.is_empty(), "{lost:?} of {bedrock}");
        }
    }

    #[test]
    fn a_bundle_holds_what_it_held() {
        let mut lost = Vec::new();
        let j = snbt(
            r#"{id: "minecraft:bundle", count: 1, components: {"minecraft:bundle_contents": [{id: "minecraft:diamond", count: 5}, {id: "minecraft:clock", count: 1}]}}"#,
        );
        let b = bedrock_stack(&j, &mut lost).unwrap();
        let tag = b.get_compound("tag").unwrap();
        // As the game weighs the same two.
        assert_eq!(tag.get_i64("bundle_weight"), Some(10));
        assert_eq!(tag.get_list("storage_item_component_content").unwrap().len(), 64);
        assert_eq!(java_stack(&b, &mut lost).unwrap(), j);
        assert!(lost.is_empty(), "{lost:?}");
    }

    #[test]
    fn what_bedrock_cannot_hold_is_named() {
        let of = |components: &str, id: &str| {
            let mut lost = Vec::new();
            bedrock_stack(
                &snbt(&format!(r#"{{id: "minecraft:{id}", count: 1, components: {{{components}}}}}"#)),
                &mut lost,
            )
            .unwrap();
            lost
        };
        assert_eq!(
            of(r#""minecraft:potion_contents": {potion: "minecraft:luck"}"#, "potion"),
            ["potion minecraft:luck, which Bedrock has not"]
        );
        assert_eq!(
            of(r#""minecraft:firework_explosion": {shape: "star", colors: [I; 1234567]}"#, "firework_star"),
            ["a firework's own colour, now the closest dye's"]
        );
    }
}
