//! The entity types of each version, as its code and English language file
//! say: tables in `data/`, written by `tools/registry/entities.mjs`.

use std::sync::OnceLock;

use crate::items::table_at;

/// One entity type of a version.
#[derive(Clone, Debug, PartialEq)]
pub struct EntityInfo {
    /// Such as `minecraft:zombie`.
    pub id: &'static str,
    /// A living entity: one with health and equipment slots.
    pub living: bool,
    /// Its most health by default; the game keeps another in the entity's
    /// own attributes where it has one (a horse's, rolled when it is made).
    pub max_health: Option<f32>,
    /// Whether `/summon`, and so a spawner, makes it.
    pub summoned: bool,
    /// As the game names it in English, such as "Zombie".
    pub name: &'static str,
}

/// The tables, by the data version they were taken from, oldest first. The
/// game's code tells living entities from 1.16 on, so worlds of 1.13 to
/// 1.15 use the 1.16.5 table.
const ENTITY_TABLES: &[(i32, &str)] = &[
    (2586, include_str!("../data/2586.entities.txt")),
    (2730, include_str!("../data/2730.entities.txt")),
    (2975, include_str!("../data/2975.entities.txt")),
    (3337, include_str!("../data/3337.entities.txt")),
    (3839, include_str!("../data/3839.entities.txt")),
    (3955, include_str!("../data/3955.entities.txt")),
    (4082, include_str!("../data/4082.entities.txt")),
    (4189, include_str!("../data/4189.entities.txt")),
    (4325, include_str!("../data/4325.entities.txt")),
    (4671, include_str!("../data/4671.entities.txt")),
    (4790, include_str!("../data/4790.entities.txt")),
    (4903, include_str!("../data/4903.entities.txt")),
    (5023, include_str!("../data/5023.entities.txt")),
    (5141, include_str!("../data/5141.entities.txt")),
];

fn parse(text: &'static str) -> Vec<EntityInfo> {
    let mut all: Vec<EntityInfo> = text
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
        .filter_map(|line| {
            let mut f = line.split('\t');
            let id = f.next()?;
            let living = f.next()? == "1";
            let max_health = f.next()?.parse().ok();
            let summoned = f.next()? == "1";
            Some(EntityInfo { id, living, max_health, summoned, name: f.next().unwrap_or("") })
        })
        .collect();
    all.sort_by(|a, b| a.id.cmp(b.id));
    all
}

fn tables() -> &'static [Vec<EntityInfo>] {
    static PARSED: OnceLock<Vec<Vec<EntityInfo>>> = OnceLock::new();
    PARSED.get_or_init(|| ENTITY_TABLES.iter().map(|(_, t)| parse(t)).collect())
}

fn find(table: &'static [EntityInfo], id: &str) -> Option<&'static EntityInfo> {
    table.binary_search_by(|e| e.id.cmp(id)).ok().map(|i| &table[i])
}

/// An entity type of a world at `data_version`, from its table, else for a
/// world between two tables from the newer one.
pub fn entity(data_version: i32, id: &str) -> Option<&'static EntityInfo> {
    let (at, next) = table_at(ENTITY_TABLES, data_version);
    find(&tables()[at], id).or_else(|| next.and_then(|n| find(&tables()[n], id)))
}

/// Types a release before the oldest table lacks, with the data version that
/// brought each. (The zombified piglin of 1.16 is the zombie pigman of before.)
const LATER: &[(&str, i32)] = &[
    ("minecraft:bee", 2225),
    ("minecraft:hoglin", 2566),
    ("minecraft:piglin", 2566),
    ("minecraft:piglin_brute", 2566),
    ("minecraft:strider", 2566),
    ("minecraft:zoglin", 2566),
    ("minecraft:zombified_piglin", 2566),
];

/// Whether a world at `data_version` has this entity type: one of a mod is
/// taken to be there, as only the mod knows.
pub fn has_entity(data_version: i32, id: &str) -> bool {
    if !id.starts_with("minecraft:") {
        return true;
    }
    if id == "minecraft:zombie_pigman" {
        return data_version < 2566;
    }
    match LATER.iter().find(|(later, _)| *later == id) {
        Some((_, since)) => data_version >= *since,
        None => entity(data_version, id).is_some(),
    }
}

/// Every entity type [`entity`] finds for a world at `data_version`, by id.
pub fn entities_of_world(data_version: i32) -> Vec<&'static EntityInfo> {
    let (at, next) = table_at(ENTITY_TABLES, data_version);
    let mut all: Vec<&EntityInfo> = tables()[at].iter().collect();
    if let Some(n) = next {
        all.extend(tables()[n].iter().filter(|e| find(&tables()[at], e.id).is_none()));
        all.sort_by(|a, b| a.id.cmp(b.id));
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_table_is_listed_and_read() {
        let files = std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/data"))
            .unwrap()
            .filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().ends_with(".entities.txt"))
            .count();
        assert_eq!(files, ENTITY_TABLES.len(), "every entities table is included");
        for (v, t) in ENTITY_TABLES {
            let all = parse(t);
            assert_eq!(all.len(), t.lines().filter(|l| !l.starts_with('#') && !l.is_empty()).count(), "{v}");
            assert!(all.iter().all(|e| e.living == e.max_health.is_some() && !e.name.is_empty()), "{v}");
        }
    }

    #[test]
    fn health_and_versions() {
        let zombie = entity(5023, "minecraft:zombie").unwrap();
        assert_eq!((zombie.living, zombie.max_health, zombie.summoned), (true, Some(20.0), true));
        assert_eq!(entity(2586, "minecraft:wither").unwrap().max_health, Some(300.0));
        assert!(!entity(5023, "minecraft:item").unwrap().living);
        assert!(!entity(5023, "minecraft:player").unwrap().summoned);
        assert!(entity(1631, "minecraft:cow").is_some(), "1.13 uses the 1.16.5 table");
        // The armadillo came with 1.20.5: a 1.20.4 world finds it in the 1.20.6 table, 1.19.4 does not.
        assert!(entity(3700, "minecraft:armadillo").is_some());
        assert!(entity(3337, "minecraft:armadillo").is_none());
        assert!(entities_of_world(3700).iter().any(|e| e.id == "minecraft:armadillo"));
    }
}
