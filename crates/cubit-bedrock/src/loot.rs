//! The loot tables of chests nobody has opened: the same tables by the same
//! names in both editions, but for the few here.

use cubit_nbt::{Compound, Tag};

/// Java's name of a table and Bedrock's, where they differ (the games' own
/// lists compared, and what each table holds).
const RENAMED: [(&str, &str); 5] = [
    ("chests/buried_treasure", "chests/buriedtreasure"),
    ("chests/jungle_temple_dispenser", "chests/dispenser_trap"),
    ("chests/shipwreck_map", "chests/shipwreck"),
    ("chests/shipwreck_supply", "chests/shipwrecksupply"),
    ("chests/shipwreck_treasure", "chests/shipwrecktreasure"),
];
/// Bedrock's tables Java has not, and the closest of Java's.
const CLOSEST: [(&str, &str); 3] = [
    ("chests/monster_room", "chests/simple_dungeon"),
    ("chests/village_blacksmith", "chests/village/village_weaponsmith"),
    ("chests/village_two_room_house", "chests/village/village_plains_house"),
];
/// A table of Java's Bedrock has not, nor one like it.
const FISHER: &str = "chests/village/village_fisher";

/// Sets the loot table of the Java container `j` on the Bedrock record `b`.
pub(crate) fn to_bedrock(j: &Compound, b: &mut Compound, left_out: &mut Vec<String>) {
    let Some(table) = j.get_str("LootTable") else { return };
    let path = table.strip_prefix("minecraft:").unwrap_or(table);
    if path.contains(':') || path == FISHER {
        left_out.push(format!("loot table {table}, which Bedrock has not"));
        return;
    }
    let path = RENAMED.iter().find(|(java, _)| *java == path).map_or(path, |(_, bedrock)| *bedrock);
    let table = format!("loot_tables/{path}.json");
    crate::players::put_sorted(b, "LootTable", Tag::String(table.as_str().into()));
    if let Some(seed) = j.get_i64("LootTableSeed") {
        let seed = i32::try_from(seed & 0x7fff_ffff).unwrap_or(0);
        crate::players::put_sorted(b, "LootTableSeed", Tag::Int(seed));
    }
}

/// Sets the loot table of the Bedrock record `b` on the Java container `j`.
pub(crate) fn to_java(b: &Compound, j: &mut Compound) {
    let Some(table) = b.get_str("LootTable") else { return };
    let Some(path) = table.strip_prefix("loot_tables/").and_then(|p| p.strip_suffix(".json")) else { return };
    let path = RENAMED
        .iter()
        .map(|(java, bedrock)| (*bedrock, *java))
        .chain(CLOSEST)
        .find(|(bedrock, _)| *bedrock == path)
        .map_or(path, |(_, java)| java);
    j.insert("LootTable", Tag::String(format!("minecraft:{path}").as_str().into()));
    if let Some(seed) = b.get_i64("LootTableSeed") {
        j.insert("LootTableSeed", Tag::Long(seed));
    }
}
