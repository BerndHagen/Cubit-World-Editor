//! Explorer maps and the marks on maps, between the editions.
//!
//! Since 26.3 each kind of explorer map is a Java item of its own, and the
//! item says what its map marks. In Bedrock all are `filled_map`, told apart
//! by their number, and the marks are kept in the map's record. The numbers
//! are those the Bedrock server names (`item.map.exploration.*`), the signs
//! those the game was seen to draw.

use cubit_nbt::{Compound, Tag};

/// Under this a Bedrock map item carries what its Java item marked, until
/// whoever brings it into a world gives it to the map's record.
pub const MARKS: &str = "cubit_map_marks";

/// Bedrock's number of an explorer map and the Java item it is.
const KINDS: [(i16, &str); 16] = [
    (3, "minecraft:ocean_monument_map"),
    (4, "minecraft:woodland_mansion_map"),
    (5, "minecraft:buried_treasure_map"),
    (7, "minecraft:snowy_village_map"),
    (8, "minecraft:taiga_village_map"),
    (9, "minecraft:plains_village_map"),
    (10, "minecraft:savanna_village_map"),
    (11, "minecraft:desert_village_map"),
    (12, "minecraft:jungle_pyramid_map"),
    (13, "minecraft:swamp_hut_map"),
    (14, "minecraft:buried_trial_chambers_map"),
    (15, CAMP),
    (23, "minecraft:buried_ancient_city_map"),
    (24, "minecraft:buried_mineshaft_map"),
    (25, "minecraft:desert_pyramid_map"),
    (26, "minecraft:warm_ocean_ruins_map"),
];

const CAMP: &str = "minecraft:abandoned_camp_map";

/// Of the maps to abandoned camps, which are one item in Java: Bedrock's
/// number and the name Java gives it for the biome.
const CAMPS: [(i16, &str); 8] = [
    (15, "filled_map.bamboo_jungle_abandoned_camp"),
    (16, "filled_map.birch_forest_abandoned_camp"),
    (17, "filled_map.cherry_grove_abandoned_camp"),
    (18, "filled_map.dappled_forest_abandoned_camp"),
    (19, "filled_map.windswept_forest_abandoned_camp"),
    (20, "filled_map.flower_forest_abandoned_camp"),
    (21, "filled_map.pale_garden_abandoned_camp"),
    (22, "filled_map.swamp_abandoned_camp"),
];

/// Bedrock's number of a mark and Java's name of it.
const SIGNS: [(i32, &str); 17] = [
    (FRAME, "frame"),
    (4, "red_x"),
    (14, "mansion"),
    (15, "monument"),
    (17, "village_desert"),
    (18, "village_plains"),
    (19, "village_savanna"),
    (20, "village_snowy"),
    (21, "village_taiga"),
    (22, "jungle_temple"),
    (23, "swamp_hut"),
    (24, "trial_chambers"),
    (25, "abandoned_camp"),
    (26, "ancient_city"),
    (27, "mineshaft"),
    (28, "desert_pyramid"),
    (29, "ocean_ruin_warm"),
];

/// The green mark, of an item frame the map hangs in.
pub const FRAME: i32 = 1;

/// Whether a Java item is an explorer map.
pub(crate) fn is_explorer_map(java: &str) -> bool {
    KINDS.iter().any(|(_, k)| *k == java)
}

fn translated(name: &Tag) -> Option<&str> {
    name.as_compound()?.get_str("translate")
}

/// Whether an item name is the one the game gave a map for its kind, which
/// Bedrock's number says too.
pub(crate) fn is_kind_name(java: &str, name: &Tag) -> bool {
    is_explorer_map(java) && translated(name).is_some_and(|n| n.starts_with("filled_map."))
}

/// The number of the Bedrock map a Java explorer map is; 0 for a camp of no
/// biome, which Bedrock has no name for.
pub(crate) fn number(java: &str, name: Option<&Tag>) -> Option<i16> {
    if java == CAMP {
        let named = name.and_then(translated);
        return Some(CAMPS.iter().find(|(_, n)| Some(*n) == named).map_or(0, |(n, _)| *n));
    }
    KINDS.iter().find(|(_, k)| *k == java).map(|(n, _)| *n)
}

/// The Java item Bedrock's map of such a number is, and the name it has there.
pub(crate) fn kind(number: i64) -> Option<(&'static str, Option<Tag>)> {
    if let Some((_, name)) = CAMPS.iter().find(|(n, _)| i64::from(*n) == number) {
        let mut c = Compound::new();
        c.insert("translate", Tag::String((*name).into()));
        return Some((CAMP, Some(Tag::Compound(c))));
    }
    KINDS.iter().find(|(n, _)| i64::from(*n) == number).map(|(_, k)| (*k, None))
}

/// Bedrock's number of a Java mark, a banner being the green one.
pub fn sign(java: &str) -> Option<i32> {
    let name = java.strip_prefix("minecraft:").unwrap_or(java);
    if name.starts_with("banner_") {
        return Some(FRAME);
    }
    SIGNS.iter().find(|(_, s)| *s == name).map(|(n, _)| *n)
}

/// Java's name of a Bedrock mark.
pub fn java_sign(number: i64) -> Option<&'static str> {
    SIGNS.iter().find(|(n, _)| i64::from(*n) == number).map(|(_, s)| *s)
}

#[cfg(test)]
mod tests {
    use crate::convert::{bedrock_stack, java_stack};

    #[test]
    fn explorer_maps_are_bedrock_maps_by_number_and_back() {
        let snbt = |t: &str| match cubit_nbt::snbt::parse(t).unwrap() {
            cubit_nbt::Tag::Compound(c) => c,
            _ => unreachable!(),
        };
        for (java, number) in [
            (r#"{id: "minecraft:buried_treasure_map", count: 1}"#, 5),
            (r#"{id: "minecraft:warm_ocean_ruins_map", count: 1}"#, 26),
            (
                r#"{id: "minecraft:abandoned_camp_map", count: 1, components: {"minecraft:item_name": {translate: "filled_map.swamp_abandoned_camp"}}}"#,
                22,
            ),
        ] {
            let mut lost = Vec::new();
            let b = bedrock_stack(&snbt(java), &mut lost).unwrap();
            assert_eq!(
                (b.get_str("Name"), b.get_i64("Damage")),
                (Some("minecraft:filled_map"), Some(number))
            );
            assert_eq!(java_stack(&b, &mut lost).unwrap(), snbt(java));
            assert!(lost.is_empty(), "{lost:?}");
        }
        assert_eq!((super::sign("minecraft:banner_red"), super::sign("minecraft:target_x")), (Some(1), None));
    }
}
