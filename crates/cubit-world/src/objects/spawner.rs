//! A monster spawner: which mob it makes and its timing and ranges.
//!
//! Java's mob is `SpawnData`: `{entity: {id}}` from data version 2831 (the
//! game's `SpawnerDataFix`), `{id}` before. The game picks the next mob from
//! `SpawnPotentials` after each spawn, so a new mob is also the one
//! potential, as the game writes a spawner given one mob
//! (`[{data: {entity: {id}}, weight: 1}]`, before 2831 `[{Entity: {id},
//! Weight: 1}]`); the old mob's own data (its equipment, its spawn rules)
//! goes with it. Bedrock's mob is `EntityIdentifier`. The numbers are
//! shorts in both: `Delay` (ticks to the next spawn), `MinSpawnDelay` and
//! `MaxSpawnDelay` (the next delay is drawn between them), `SpawnCount`,
//! `MaxNearbyEntities`, `RequiredPlayerRange` and `SpawnRange`.

use cubit_nbt::{Compound, List, Tag};

use crate::Result;
use crate::world_data::data_error;

/// The first data version keeping a spawner's mob as `{entity: {id}}`.
pub const ENTITY_FORM: i32 = 2831;

/// A number of a spawner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpawnerKey {
    Delay,
    MinSpawnDelay,
    MaxSpawnDelay,
    SpawnCount,
    MaxNearbyEntities,
    RequiredPlayerRange,
    SpawnRange,
}

impl SpawnerKey {
    pub const ALL: [SpawnerKey; 7] = [
        SpawnerKey::Delay,
        SpawnerKey::MinSpawnDelay,
        SpawnerKey::MaxSpawnDelay,
        SpawnerKey::SpawnCount,
        SpawnerKey::MaxNearbyEntities,
        SpawnerKey::RequiredPlayerRange,
        SpawnerKey::SpawnRange,
    ];

    /// As both games name it.
    pub fn name(self) -> &'static str {
        match self {
            SpawnerKey::Delay => "Delay",
            SpawnerKey::MinSpawnDelay => "MinSpawnDelay",
            SpawnerKey::MaxSpawnDelay => "MaxSpawnDelay",
            SpawnerKey::SpawnCount => "SpawnCount",
            SpawnerKey::MaxNearbyEntities => "MaxNearbyEntities",
            SpawnerKey::RequiredPlayerRange => "RequiredPlayerRange",
            SpawnerKey::SpawnRange => "SpawnRange",
        }
    }

    pub fn from_name(name: &str) -> Option<SpawnerKey> {
        SpawnerKey::ALL.into_iter().find(|k| k.name() == name)
    }

    /// The least it may be: a spawner spawns at least one mob.
    fn least(self) -> i16 {
        if self == SpawnerKey::SpawnCount { 1 } else { 0 }
    }
}

/// A spawner's record (Java's block entity, or Bedrock's record).
pub fn is_spawner(c: &Compound) -> bool {
    matches!(c.get_str("id"), Some("minecraft:mob_spawner" | "MobSpawner"))
}

/// Java's mob: `SpawnData.entity.id`, or `SpawnData.id` before 2831.
pub fn java_mob(c: &Compound) -> Option<&str> {
    let data = c.get_compound("SpawnData")?;
    data.get_compound("entity").and_then(|e| e.get_str("id")).or_else(|| data.get_str("id"))
}

/// Bedrock's mob, as Java names it where Java has it.
pub fn bedrock_mob(record: &Compound) -> Option<String> {
    let identifier = record.get_str("EntityIdentifier").filter(|m| !m.is_empty())?;
    Some(
        cubit_registry::bedrock::entity_of_bedrock(identifier, None)
            .and_then(|t| t.java)
            .unwrap_or(identifier)
            .to_owned(),
    )
}

/// A number of the spawner, where it keeps one.
pub fn value(c: &Compound, key: SpawnerKey) -> Option<i64> {
    c.get_i64(key.name())
}

fn spawner_check(c: &Compound) -> Result<()> {
    if is_spawner(c) { Ok(()) } else { Err(data_error("only a spawner has a mob to spawn and its timing")) }
}

/// Sets a number, kept as a short.
pub fn set_value(c: &mut Compound, key: SpawnerKey, v: i16) -> Result<()> {
    spawner_check(c)?;
    if v < key.least() {
        return Err(data_error(format!("{} is at least {}, not {v}", key.name(), key.least())));
    }
    put(c, key.name(), Tag::Short(v));
    Ok(())
}

/// A tag set in place, else added in key order as Bedrock keeps its records
/// (Java does not mind the order).
fn put(c: &mut Compound, key: &str, value: Tag) {
    if c.get_str("id") == Some("MobSpawner") {
        cubit_bedrock::players::put_sorted(c, key, value);
    } else {
        c.insert(key, value);
    }
}

/// Refuses a spawner whose least delay is above its most, which the game
/// would read as no choice at all (the least, every time).
pub fn check(c: &Compound) -> Result<()> {
    if let (Some(min), Some(max)) = (value(c, SpawnerKey::MinSpawnDelay), value(c, SpawnerKey::MaxSpawnDelay))
        && min > max
    {
        return Err(data_error(format!("the least delay ({min}) is above the most ({max})")));
    }
    Ok(())
}

/// Java: makes the spawner spawn `id`, a type /summon makes in the world's version.
pub fn set_java_mob(c: &mut Compound, id: &str, dv: i32, world_version: i32) -> Result<()> {
    spawner_check(c)?;
    if !cubit_registry::entity(world_version, id).is_some_and(|e| e.summoned) {
        return Err(data_error(format!("{id} is not a mob a spawner of this world's version makes")));
    }
    let mut entity = Compound::new();
    entity.insert("id", Tag::String(id.into()));
    let (data, potential) = if dv >= ENTITY_FORM {
        let mut data = Compound::new();
        data.insert("entity", Tag::Compound(entity));
        let mut p = Compound::new();
        p.insert("data", Tag::Compound(data.clone()));
        p.insert("weight", Tag::Int(1));
        (data, p)
    } else {
        let mut p = Compound::new();
        p.insert("Entity", Tag::Compound(entity.clone()));
        p.insert("Weight", Tag::Int(1));
        (entity, p)
    };
    c.insert("SpawnData", Tag::Compound(data));
    c.insert(
        "SpawnPotentials",
        Tag::List(List::from_items(vec![Tag::Compound(potential)]).map_err(|e| data_error(e.to_string()))?),
    );
    Ok(())
}

/// Bedrock: makes the spawner spawn the mob the pages name `id` (Java's name where Java has one).
pub fn set_bedrock_mob(record: &mut Compound, id: &str) -> Result<()> {
    spawner_check(record)?;
    let identifier = cubit_registry::bedrock::entity_of_java(id)
        .and_then(|t| t.bedrock)
        .or_else(|| cubit_registry::bedrock::entity_of_bedrock(id, None).and_then(|t| t.bedrock))
        .ok_or_else(|| data_error(format!("Bedrock has no mob {id}")))?;
    put(record, "EntityIdentifier", Tag::String(identifier.into()));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(snbt: &str) -> Compound {
        match cubit_nbt::snbt::parse(snbt).unwrap() {
            Tag::Compound(c) => c,
            _ => panic!("not a compound"),
        }
    }

    #[test]
    fn a_new_mob_is_the_one_potential_in_the_form_of_its_version() {
        let mut new = c(
            r#"{id:"minecraft:mob_spawner",SpawnData:{entity:{id:"minecraft:zombie",HandItems:[{},{}]}},SpawnPotentials:[{data:{entity:{id:"minecraft:zombie"}},weight:1}],Delay:20s}"#,
        );
        set_java_mob(&mut new, "minecraft:skeleton", 4671, 4671).unwrap();
        assert_eq!(
            cubit_nbt::snbt::to_snbt(new.get("SpawnData").unwrap()),
            r#"{entity: {id: "minecraft:skeleton"}}"#
        );
        assert_eq!(
            cubit_nbt::snbt::to_snbt(new.get("SpawnPotentials").unwrap()),
            r#"[{data: {entity: {id: "minecraft:skeleton"}}, weight: 1}]"#
        );
        assert_eq!(java_mob(&new), Some("minecraft:skeleton"));
        let mut old = c(r#"{id:"minecraft:mob_spawner",SpawnData:{id:"minecraft:zombie"},Delay:20s}"#);
        set_java_mob(&mut old, "minecraft:spider", 2586, 2586).unwrap();
        assert_eq!(
            cubit_nbt::snbt::to_snbt(old.get("SpawnPotentials").unwrap()),
            r#"[{Entity: {id: "minecraft:spider"}, Weight: 1}]"#
        );
        assert_eq!(java_mob(&old), Some("minecraft:spider"));
        assert!(set_java_mob(&mut old, "minecraft:player", 2586, 2586).is_err(), "not summoned");
        assert!(set_java_mob(&mut old, "minecraft:armadillo", 2586, 2586).is_err(), "not in 1.16");
        set_value(&mut old, SpawnerKey::MinSpawnDelay, 400).unwrap();
        set_value(&mut old, SpawnerKey::MaxSpawnDelay, 100).unwrap();
        assert!(check(&old).is_err(), "the least above the most");
        assert!(set_value(&mut old, SpawnerKey::SpawnCount, 0).is_err());
    }

    #[test]
    fn bedrock_names_its_mob_by_identifier() {
        let mut r =
            c(r#"{BlockEntityVersion:0,Delay:20s,EntityIdentifier:"minecraft:zombie",id:"MobSpawner"}"#);
        set_bedrock_mob(&mut r, "minecraft:zombified_piglin").unwrap();
        assert_eq!(r.get_str("EntityIdentifier"), Some("minecraft:zombie_pigman"));
        assert_eq!(bedrock_mob(&r).as_deref(), Some("minecraft:zombified_piglin"));
        assert!(set_bedrock_mob(&mut r, "minecraft:nothing").is_err());
    }
}
