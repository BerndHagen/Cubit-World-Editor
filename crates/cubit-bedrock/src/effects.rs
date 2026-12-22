//! What potions, beacons and commands do to an entity, between the editions:
//! the same effects by name in Java and by number in Bedrock, as the game's
//! server numbers them.

use cubit_nbt::{Compound, List, Tag, TagKind};

/// Java's name of each effect and Bedrock's number.
const EFFECTS: [(&str, i8); 36] = [
    ("speed", 1),
    ("slowness", 2),
    ("haste", 3),
    ("mining_fatigue", 4),
    ("strength", 5),
    ("instant_health", 6),
    ("instant_damage", 7),
    ("jump_boost", 8),
    ("nausea", 9),
    ("regeneration", 10),
    ("resistance", 11),
    ("fire_resistance", 12),
    ("water_breathing", 13),
    ("invisibility", INVISIBILITY),
    ("blindness", 15),
    ("night_vision", 16),
    ("hunger", 17),
    ("weakness", 18),
    ("poison", 19),
    ("wither", 20),
    ("health_boost", 21),
    ("absorption", 22),
    ("saturation", 23),
    ("levitation", 24),
    ("conduit_power", 26),
    ("slow_falling", 27),
    ("bad_omen", 28),
    ("hero_of_the_village", 29),
    ("darkness", 30),
    ("trial_omen", 31),
    ("wind_charged", 32),
    ("weaving", 33),
    ("oozing", 34),
    ("infested", 35),
    ("raid_omen", 36),
    ("breath_of_the_nautilus", 37),
];
/// Whether an effect is in both games, by Java's name without its namespace.
pub(crate) fn knows(java: &str) -> bool {
    EFFECTS.iter().any(|(n, _)| *n == java)
}

const INVISIBILITY: i8 = 14;
/// Bedrock's own poison that kills, which Java has not.
const FATAL_POISON: i64 = 25;
/// For ever, in both games.
const ENDLESS: i32 = -1;

struct Effect {
    number: i8,
    amplifier: i8,
    duration: i32,
    ambient: bool,
    particles: bool,
}

impl Effect {
    /// As the game stores one it gave.
    fn record(&self) -> Tag {
        let byte = |on: bool| Tag::Byte(i8::from(on));
        let mut factors = Compound::new();
        for (key, v) in [
            ("factor_current", Tag::Float(0.0)),
            ("factor_previous", Tag::Float(0.0)),
            ("factor_start", Tag::Float(0.0)),
            ("factor_target", Tag::Float(1.0)),
            ("had_applied", Tag::Byte(1)),
            ("had_last_tick", Tag::Byte(0)),
            ("padding_duration", Tag::Int(0)),
            ("ticks_active", Tag::Int(0)),
        ] {
            factors.insert(key, v);
        }
        let mut e = Compound::new();
        for (key, v) in [
            ("Ambient", byte(self.ambient)),
            ("Amplifier", Tag::Byte(self.amplifier)),
            ("DisplayOnScreenTextureAnimation", Tag::Byte(0)),
            ("Duration", Tag::Int(self.duration)),
            ("DurationEasy", Tag::Int(self.duration)),
            ("DurationHard", Tag::Int(self.duration)),
            ("DurationNormal", Tag::Int(self.duration)),
            ("FactorCalculationData", Tag::Compound(factors)),
            ("Id", Tag::Byte(self.number)),
            ("ShowParticles", byte(self.particles)),
        ] {
            e.insert(key, v);
        }
        Tag::Compound(e)
    }
}

fn whole(c: &Compound, key: &str) -> i32 {
    c.get_i64(key).and_then(|n| i32::try_from(n).ok()).unwrap_or(0)
}

fn amplifier(c: &Compound, key: &str) -> i8 {
    // Java's byte counts to 255.
    c.get_i64(key).and_then(|n| i8::try_from(n).ok()).unwrap_or(0)
}

/// Gives the Bedrock record `b` the effects of the Java entity or player
/// `j`. An armour stand Java says is invisible has the effect for ever, as
/// Bedrock has no other way to hide one.
pub fn to_bedrock(j: &Compound, b: &mut Compound, left_out: &mut Vec<String>) {
    let mut effects = Vec::new();
    for e in j.get_list("active_effects").into_iter().flat_map(List::iter).filter_map(Tag::as_compound) {
        let id = e.get_str("id").unwrap_or("?");
        let name = id.strip_prefix("minecraft:").unwrap_or(id);
        let Some((_, number)) = EFFECTS.iter().find(|(n, _)| *n == name) else {
            left_out.push(format!("effect {id}, which Bedrock has not"));
            continue;
        };
        effects.push(Effect {
            number: *number,
            amplifier: amplifier(e, "amplifier"),
            duration: whole(e, "duration"),
            ambient: e.get_i64("ambient") == Some(1),
            particles: e.get_i64("show_particles") != Some(0),
        });
    }
    let hidden = j.get_str("id") == Some("minecraft:armor_stand") && j.get_i64("Invisible") == Some(1);
    if hidden && !effects.iter().any(|e| e.number == INVISIBILITY && e.duration == ENDLESS) {
        effects.retain(|e| e.number != INVISIBILITY);
        effects.push(Effect {
            number: INVISIBILITY,
            amplifier: 0,
            duration: ENDLESS,
            ambient: false,
            particles: false,
        });
    }
    if !effects.is_empty()
        && let Ok(l) = List::from_items(effects.iter().map(Effect::record).collect())
    {
        crate::players::put_sorted(b, "ActiveEffects", Tag::List(l));
    }
}

/// Gives the Java entity or player `j` the effects of the Bedrock record `b`.
pub fn to_java(b: &Compound, j: &mut Compound, left_out: &mut Vec<String>) {
    let mut effects = Vec::new();
    let stand = j.get_str("id") == Some("minecraft:armor_stand");
    for e in b.get_list("ActiveEffects").into_iter().flat_map(List::iter).filter_map(Tag::as_compound) {
        let number = e.get_i64("Id").unwrap_or(0);
        if stand && number == i64::from(INVISIBILITY) && whole(e, "Duration") == ENDLESS {
            j.insert("Invisible", Tag::Byte(1));
            continue;
        }
        let name = match EFFECTS.iter().find(|(_, n)| i64::from(*n) == number) {
            Some((name, _)) => name,
            None if number == FATAL_POISON => "poison",
            // A slot of no effect, as the game leaves one.
            None if number == 0 => continue,
            None => {
                left_out.push(format!("effect number {number}, which Java has not"));
                continue;
            }
        };
        let particles = Tag::Byte(i8::from(e.get_i64("ShowParticles") != Some(0)));
        let mut out = Compound::new();
        out.insert("id", Tag::String(format!("minecraft:{name}").as_str().into()));
        out.insert("amplifier", Tag::Byte(amplifier(e, "Amplifier")));
        out.insert("duration", Tag::Int(whole(e, "Duration")));
        out.insert("ambient", Tag::Byte(i8::from(e.get_i64("Ambient") == Some(1))));
        out.insert("show_particles", particles);
        out.insert("show_icon", Tag::Byte(1));
        effects.push(Tag::Compound(out));
    }
    if !effects.is_empty() {
        let l = List::from_items(effects).unwrap_or(List::empty(TagKind::Compound));
        j.insert("active_effects", Tag::List(l));
    }
}
