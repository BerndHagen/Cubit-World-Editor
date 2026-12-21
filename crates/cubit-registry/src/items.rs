//! The items of each version, as its code or data report and its English
//! language file say: tables in `data/`, written by `tools/registry/items.mjs`.

use std::sync::OnceLock;

/// One item of a version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemInfo {
    /// Such as `minecraft:ender_pearl`.
    pub id: &'static str,
    /// The most a stack of it holds: 1, 16 or 64 for the game's own items.
    /// Since 1.20.5 the game drops a larger stack when it loads it.
    pub max_stack: u8,
    /// How much damage it takes before it breaks, such as 1561 for a
    /// diamond sword; 0 for an item that does not wear.
    pub max_damage: u16,
    /// As the game names it in English, such as "Ender Pearl".
    pub name: &'static str,
}

/// The items of one version, sorted by id.
#[derive(Debug)]
pub struct Items {
    pub items: Vec<ItemInfo>,
}

impl Items {
    pub fn get(&self, id: &str) -> Option<&ItemInfo> {
        self.items.binary_search_by(|i| i.id.cmp(id)).ok().map(|i| &self.items[i])
    }
}

/// The tables, by the data version they were taken from, oldest first.
/// 1.13.2 has no mappings to run the game's code through, so its worlds use
/// the 1.14.4 table.
const ITEM_TABLES: &[(i32, &str)] = &[
    (1976, include_str!("../data/1976.items.txt")),
    (2230, include_str!("../data/2230.items.txt")),
    (2586, include_str!("../data/2586.items.txt")),
    (2730, include_str!("../data/2730.items.txt")),
    (2975, include_str!("../data/2975.items.txt")),
    (3337, include_str!("../data/3337.items.txt")),
    (3839, include_str!("../data/3839.items.txt")),
    (3955, include_str!("../data/3955.items.txt")),
    (4082, include_str!("../data/4082.items.txt")),
    (4189, include_str!("../data/4189.items.txt")),
    (4325, include_str!("../data/4325.items.txt")),
    (4671, include_str!("../data/4671.items.txt")),
    (4790, include_str!("../data/4790.items.txt")),
    (4903, include_str!("../data/4903.items.txt")),
    (5023, include_str!("../data/5023.items.txt")),
    (5141, include_str!("../data/5141.items.txt")),
];

fn parse(text: &'static str) -> Items {
    let mut items: Vec<ItemInfo> = text
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
        .filter_map(|line| {
            let mut f = line.split('\t');
            let id = f.next()?;
            let max_stack = f.next()?.parse().ok()?;
            let max_damage = f.next()?.parse().ok()?;
            Some(ItemInfo { id, max_stack, max_damage, name: f.next().unwrap_or("") })
        })
        .collect();
    items.sort_by(|a, b| a.id.cmp(b.id));
    Items { items }
}

fn tables() -> &'static [Items] {
    static PARSED: OnceLock<Vec<Items>> = OnceLock::new();
    PARSED.get_or_init(|| ITEM_TABLES.iter().map(|(_, t)| parse(t)).collect())
}

/// The items of a world at `data_version`: the table of the newest version
/// not newer than it.
pub fn items(data_version: i32) -> &'static Items {
    &tables()[table_at(ITEM_TABLES, data_version).0]
}

/// The table of the newest version not newer than `data_version` (the
/// oldest for an older world), and the next table when the world is
/// strictly between the two: such a world, as 1.20.4 between 1.19.4 and
/// 1.20.6, may hold what the older table lacks, which is then found in the
/// newer one. Shared by the tables taken at the same versions.
pub(crate) fn table_at<T>(tables: &[(i32, T)], data_version: i32) -> (usize, Option<usize>) {
    let at = tables.iter().rposition(|(v, _)| *v <= crate::settled(data_version)).unwrap_or(0);
    let between = tables.get(at + 1).is_some_and(|(v, _)| tables[at].0 < data_version && data_version < *v);
    (at, between.then_some(at + 1))
}

/// An item of a world at `data_version`, from its table, else for a world
/// between two tables from the newer one (see [`table_at`]).
pub fn item(data_version: i32, id: &str) -> Option<&'static ItemInfo> {
    let (at, next) = table_at(ITEM_TABLES, data_version);
    tables()[at].get(id).or_else(|| next.and_then(|n| tables()[n].get(id)))
}

/// Every item [`item`] finds for a world at `data_version`, by id: its
/// table's, and for a world between two tables the newer one's it lacks.
pub fn items_of_world(data_version: i32) -> Vec<&'static ItemInfo> {
    let (at, next) = table_at(ITEM_TABLES, data_version);
    let mut all: Vec<&ItemInfo> = tables()[at].items.iter().collect();
    if let Some(n) = next {
        all.extend(tables()[n].items.iter().filter(|i| tables()[at].get(i.id).is_none()));
        all.sort_by(|a, b| a.id.cmp(b.id));
    }
    all
}

/// The data versions with an item table, oldest first.
pub fn item_table_versions() -> impl Iterator<Item = i32> {
    ITEM_TABLES.iter().map(|(v, _)| *v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_table_is_listed_and_read() {
        let files = std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/data"))
            .unwrap()
            .filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().ends_with(".items.txt"))
            .count();
        assert_eq!(files, ITEM_TABLES.len(), "every items table is included");
        for (v, t) in ITEM_TABLES {
            let items = parse(t);
            assert!(items.items.len() > 800, "{v}");
            assert_eq!(
                items.items.len(),
                t.lines().filter(|l| !l.starts_with('#') && !l.is_empty()).count(),
                "{v}: every line read"
            );
            assert!(items.items.iter().all(|i| (1..=99).contains(&i.max_stack) && !i.name.is_empty()), "{v}");
            assert!(
                items.items.iter().all(|i| i.max_damage == 0 || i.max_stack == 1),
                "{v}: what wears does not stack"
            );
        }
    }

    #[test]
    fn stacks_and_versions() {
        let pearl = item(4671, "minecraft:ender_pearl").unwrap();
        assert_eq!((pearl.max_stack, pearl.name), (16, "Ender Pearl"));
        let sword = item(1976, "minecraft:diamond_sword").unwrap();
        assert_eq!((sword.max_stack, sword.max_damage), (1, 1561));
        assert_eq!(item(5023, "minecraft:elytra").unwrap().max_damage, 432);
        assert_eq!(pearl.max_damage, 0);
        for v in [5136, 5141] {
            assert!(item(v, "minecraft:ice_ball").is_some(), "26.4's at {v}");
        }
        assert!(item(5023, "minecraft:ice_ball").is_none());
        assert!(item(1631, "minecraft:stone").is_some(), "1.13 uses the 1.14.4 table");
        // The calibrated sculk sensor came with 1.20: a 1.20.4 world (3700) finds it in the 1.20.6 table.
        assert!(items(3700).get("minecraft:calibrated_sculk_sensor").is_none());
        assert!(item(3700, "minecraft:calibrated_sculk_sensor").is_some());
        // A 1.19.4 world, exactly a table's version, does not.
        assert!(item(3337, "minecraft:calibrated_sculk_sensor").is_none());
        assert!(item(4671, "minecraft:nothing").is_none());
        // The list a picker shows is the items `item` finds.
        assert!(items_of_world(3700).iter().any(|i| i.id == "minecraft:calibrated_sculk_sensor"));
        assert!(!items_of_world(3337).iter().any(|i| i.id == "minecraft:calibrated_sculk_sensor"));
        assert!(items_of_world(3700).windows(2).all(|w| w[0].id < w[1].id), "sorted by id");
    }
}
