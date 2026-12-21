//! The enchantments of each version: the highest level the game gives, the
//! English name, the items each goes on and the enchantments it cannot be
//! combined with, as the game's code (before 1.21) or data (since) says.
//! Tables in `data/`, written by `tools/registry/enchantments.mjs`, at the
//! versions of the item tables.

use std::sync::OnceLock;

use crate::items::table_at;

/// One enchantment of a version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnchantmentInfo {
    /// Such as `minecraft:sharpness`.
    pub id: &'static str,
    /// The highest level the game gives, as on an enchanting table or by
    /// `/enchant`. Data may hold up to 255, which the game keeps.
    pub max_level: u8,
    /// As the game names it in English, such as "Sharpness".
    pub name: &'static str,
    /// The items it goes on, sorted: what the anvil and `/enchant` accept.
    /// An enchanted book holds any.
    pub items: &'static [&'static str],
    /// The enchantments it cannot be combined with, sorted; it goes both ways.
    pub exclusive: Vec<&'static str>,
}

impl EnchantmentInfo {
    /// True when it goes on `item`, as the anvil and `/enchant` decide.
    pub fn applies_to(&self, item: &str) -> bool {
        self.items.binary_search(&item).is_ok()
    }

    /// True when the game lets it be combined with `other`.
    pub fn combines_with(&self, other: &str) -> bool {
        other != self.id && self.exclusive.binary_search(&other).is_err()
    }
}

/// The enchantments of one version, sorted by id.
#[derive(Debug)]
pub struct Enchantments {
    pub enchantments: Vec<EnchantmentInfo>,
}

impl Enchantments {
    pub fn get(&self, id: &str) -> Option<&EnchantmentInfo> {
        self.enchantments.binary_search_by(|e| e.id.cmp(id)).ok().map(|i| &self.enchantments[i])
    }
}

/// The tables, by the data version they were taken from, oldest first;
/// 1.13 worlds use the 1.14.4 table, as with the items.
const ENCHANTMENT_TABLES: &[(i32, &str)] = &[
    (1976, include_str!("../data/1976.enchantments.txt")),
    (2230, include_str!("../data/2230.enchantments.txt")),
    (2586, include_str!("../data/2586.enchantments.txt")),
    (2730, include_str!("../data/2730.enchantments.txt")),
    (2975, include_str!("../data/2975.enchantments.txt")),
    (3337, include_str!("../data/3337.enchantments.txt")),
    (3839, include_str!("../data/3839.enchantments.txt")),
    (3955, include_str!("../data/3955.enchantments.txt")),
    (4082, include_str!("../data/4082.enchantments.txt")),
    (4189, include_str!("../data/4189.enchantments.txt")),
    (4325, include_str!("../data/4325.enchantments.txt")),
    (4671, include_str!("../data/4671.enchantments.txt")),
    (4790, include_str!("../data/4790.enchantments.txt")),
    (4903, include_str!("../data/4903.enchantments.txt")),
    (5023, include_str!("../data/5023.enchantments.txt")),
    (5141, include_str!("../data/5141.enchantments.txt")),
];

fn list(text: &'static str) -> Vec<&'static str> {
    let mut v: Vec<&str> = text.split(',').filter(|s| !s.is_empty()).collect();
    v.sort_unstable();
    v
}

/// Reads a table; a line it cannot read is a fault of the table, which the
/// tests catch.
fn parse(text: &'static str) -> Enchantments {
    // The sets of items, leaked once per table so each enchantment can lend one.
    let mut sets: Vec<&'static [&'static str]> = Vec::new();
    let mut enchantments = Vec::new();
    for line in text.lines().filter(|l| !l.starts_with('#') && !l.is_empty()) {
        let f: Vec<&'static str> = line.split('\t').collect();
        if f[0] == "set" {
            sets.push(Box::leak(list(f.get(2).copied().unwrap_or("")).into_boxed_slice()));
            continue;
        }
        let (Some(max_level), Some(set)) =
            (f.get(1).and_then(|m| m.parse().ok()), f.get(3).and_then(|s| s.parse::<usize>().ok()))
        else {
            continue;
        };
        enchantments.push(EnchantmentInfo {
            id: f[0],
            max_level,
            name: f.get(2).copied().unwrap_or(""),
            items: sets.get(set).copied().unwrap_or(&[]),
            exclusive: list(f.get(4).copied().unwrap_or("")),
        });
    }
    enchantments.sort_by(|a, b| a.id.cmp(b.id));
    Enchantments { enchantments }
}

fn tables() -> &'static [Enchantments] {
    static PARSED: OnceLock<Vec<Enchantments>> = OnceLock::new();
    PARSED.get_or_init(|| ENCHANTMENT_TABLES.iter().map(|(_, t)| parse(t)).collect())
}

/// An enchantment of a world at `data_version`, from its table, else for a
/// world between two tables from the newer one, as with the items.
pub fn enchantment(data_version: i32, id: &str) -> Option<&'static EnchantmentInfo> {
    let (at, next) = table_at(ENCHANTMENT_TABLES, data_version);
    tables()[at].get(id).or_else(|| next.and_then(|n| tables()[n].get(id)))
}

/// Every enchantment [`enchantment`] finds for a world at `data_version`, by id.
pub fn enchantments_of_world(data_version: i32) -> Vec<&'static EnchantmentInfo> {
    let (at, next) = table_at(ENCHANTMENT_TABLES, data_version);
    let mut all: Vec<&EnchantmentInfo> = tables()[at].enchantments.iter().collect();
    if let Some(n) = next {
        all.extend(tables()[n].enchantments.iter().filter(|e| tables()[at].get(e.id).is_none()));
        all.sort_by(|a, b| a.id.cmp(b.id));
    }
    all
}

/// The highest level an enchantment's data can hold: the game reads levels
/// from 1 to 255 (since 1.20.5 it refuses others; before, it clamps them).
pub const MAX_ENCHANTMENT_LEVEL: u8 = 255;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_table_is_listed_and_read() {
        let files = std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/data"))
            .unwrap()
            .filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().ends_with(".enchantments.txt"))
            .count();
        assert_eq!(files, ENCHANTMENT_TABLES.len(), "every enchantments table is included");
        let item_versions: Vec<i32> = crate::item_table_versions().collect();
        let mine: Vec<i32> = ENCHANTMENT_TABLES.iter().map(|(v, _)| *v).collect();
        assert_eq!(mine, item_versions, "taken at the versions of the item tables");
        for (v, t) in ENCHANTMENT_TABLES {
            let table = parse(t);
            let lines = t.lines().filter(|l| !l.starts_with('#') && !l.starts_with("set\t") && !l.is_empty());
            assert_eq!(table.enchantments.len(), lines.count(), "{v}: every line read");
            for e in &table.enchantments {
                assert!(e.max_level >= 1 && !e.name.is_empty() && !e.items.is_empty(), "{v} {}", e.id);
                assert!(
                    e.items.iter().all(|i| crate::item(*v, i).is_some()),
                    "{v} {}: items of the version",
                    e.id
                );
                for x in &e.exclusive {
                    assert!(
                        !table.get(x).unwrap().combines_with(e.id),
                        "{v}: {} and {x} exclude each other",
                        e.id
                    );
                }
            }
        }
    }

    #[test]
    fn as_the_game_has_them() {
        let sharpness = enchantment(1976, "minecraft:sharpness").unwrap();
        assert_eq!((sharpness.max_level, sharpness.name), (5, "Sharpness"));
        assert!(sharpness.applies_to("minecraft:diamond_sword") && !sharpness.applies_to("minecraft:bow"));
        assert!(
            !sharpness.combines_with("minecraft:smite") && sharpness.combines_with("minecraft:unbreaking")
        );
        assert!(!sharpness.combines_with("minecraft:sharpness"), "not twice");
        let mending = enchantment(5023, "minecraft:mending").unwrap();
        assert_eq!(mending.max_level, 1);
        assert!(!mending.combines_with("minecraft:infinity"));
        assert!(mending.applies_to("minecraft:elytra"));
        // The mace and its enchantments came with 1.21; a 1.21.11 world has the spear's lunge.
        assert!(enchantment(3337, "minecraft:density").is_none());
        assert!(enchantment(3955, "minecraft:density").unwrap().applies_to("minecraft:mace"));
        assert!(enchantment(4671, "minecraft:lunge").is_some());
        assert!(enchantment(4671, "minecraft:not_one").is_none());
        assert!(enchantments_of_world(5023).windows(2).all(|w| w[0].id < w[1].id));
    }
}
