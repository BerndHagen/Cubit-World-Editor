//! Entities of Bedrock worlds from before 1.8, which say what they are by a
//! number: the low byte of `id`, bits of its family above it. Today's
//! records say it by name, `identifier`.
//!
//! The numbers are the game's; in worlds of that time those records that
//! also list component groups (`+minecraft:squid`) say the same.

use std::borrow::Cow;

use cubit_nbt::{Compound, Tag};

/// The kinds by number, from 10 on; empty where there is none.
const KINDS: [&str; 96] = [
    "chicken",
    "cow",
    "pig",
    "sheep",
    "wolf",
    "villager",
    "mooshroom",
    "squid",
    "rabbit",
    "bat",
    "iron_golem",
    "snow_golem",
    "ocelot",
    "horse",
    "donkey",
    "mule",
    "skeleton_horse",
    "zombie_horse",
    "polar_bear",
    "llama",
    "parrot",
    "dolphin",
    "zombie",
    "creeper",
    "skeleton",
    "spider",
    "zombie_pigman",
    "slime",
    "enderman",
    "silverfish",
    "cave_spider",
    "ghast",
    "magma_cube",
    "blaze",
    "zombie_villager",
    "witch",
    "stray",
    "husk",
    "wither_skeleton",
    "guardian",
    "elder_guardian",
    "npc",
    "wither",
    "ender_dragon",
    "shulker",
    "endermite",
    "agent",
    "vindicator",
    "phantom",
    "",
    "",
    "armor_stand",
    "tripod_camera",
    "player",
    "item",
    "tnt",
    "falling_block",
    "moving_block",
    "xp_bottle",
    "xp_orb",
    "eye_of_ender_signal",
    "ender_crystal",
    "fireworks_rocket",
    "thrown_trident",
    "turtle",
    "cat",
    "shulker_bullet",
    "fishing_hook",
    "chalkboard",
    "dragon_fireball",
    "arrow",
    "snowball",
    "egg",
    "painting",
    "minecart",
    "fireball",
    "splash_potion",
    "ender_pearl",
    "leash_knot",
    "wither_skull",
    "boat",
    "wither_skull_dangerous",
    "",
    "lightning_bolt",
    "small_fireball",
    "area_effect_cloud",
    "hopper_minecart",
    "tnt_minecart",
    "chest_minecart",
    "",
    "command_block_minecart",
    "lingering_potion",
    "llama_spit",
    "evocation_fang",
    "evocation_illager",
    "vex",
];

/// What kind of entity a record is, by today's name (`minecraft:squid`);
/// `None` for a record that does not say.
pub fn identifier(record: &Compound) -> Option<Cow<'_, str>> {
    if let Some(name) = record.get_str("identifier").filter(|n| !n.is_empty()) {
        return Some(Cow::Borrowed(name));
    }
    let number = usize::try_from(record.get_i64("id")? & 0xff).ok()?;
    let kind = KINDS.get(number.checked_sub(10)?).filter(|k| !k.is_empty())?;
    Some(Cow::Owned(format!("minecraft:{kind}")))
}

/// The record with its kind by name; borrowed where it has it.
pub fn named(record: &Compound) -> Cow<'_, Compound> {
    match identifier(record) {
        Some(Cow::Owned(name)) => {
            let mut out = record.clone();
            out.insert("identifier", Tag::String(name.as_str().into()));
            Cow::Owned(out)
        }
        _ => Cow::Borrowed(record),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_old_entity_says_its_kind_by_number() {
        // Numbers and the groups beside them, from a world of that time.
        for (id, group) in [
            (8977, "squid"),
            (264_995, "spider"),
            (199_456, "zombie"),
            (1_116_962, "skeleton"),
            (524_386, "chest_minecart"),
            (4876, "pig"),
            (2849, "creeper"),
            (2873, "vindicator"),
            (2_118_423, "horse"),
            (33_043, "bat"),
            (4_194_384, "arrow"),
            (4_194_398, "small_fireball"),
            (2920, "evocation_illager"),
        ] {
            let mut c = Compound::new();
            c.insert("id", Tag::Int(id));
            assert_eq!(identifier(&c).as_deref(), Some(format!("minecraft:{group}").as_str()));
            c.insert("identifier", Tag::String("minecraft:cow".into()));
            assert_eq!(identifier(&c).as_deref(), Some("minecraft:cow"));
        }
        let mut c = Compound::new();
        c.insert("id", Tag::Int(3));
        assert_eq!(identifier(&c), None);
    }

    #[test]
    fn an_old_villager_is_of_its_profession() {
        let java = |snbt: &str| {
            let mut wrapper = Compound::new();
            wrapper.insert("id", Tag::String(crate::BEDROCK_ENTITY.into()));
            wrapper.insert("bedrock", cubit_nbt::snbt::parse(snbt).unwrap());
            let j = crate::convert::java_entity(&wrapper, &mut Vec::new()).unwrap();
            let profession = j.get_compound("VillagerData").unwrap().get_str("profession").unwrap();
            (j.get_str("id").unwrap().to_owned(), profession.to_owned())
        };
        let of = |id: &str, p: &str| (format!("minecraft:{id}"), format!("minecraft:{p}"));
        assert_eq!(java("{id: 783, Variant: 1}"), of("villager", "librarian"));
        assert_eq!(java("{id: 783, Variant: 0}"), of("villager", "farmer"));
        let fisherman = r#"{id: 783, Variant: 0, definitions: ["+minecraft:villager", "+fisherman"]}"#;
        assert_eq!(java(fisherman), of("villager", "fisherman"));
        assert_eq!(java("{id: 199468, Variant: 4}"), of("zombie_villager", "butcher"));
        // Today's kind counts another way.
        assert_eq!(java(r#"{identifier: "minecraft:villager_v2", Variant: 5}"#), of("villager", "librarian"));
    }
}
