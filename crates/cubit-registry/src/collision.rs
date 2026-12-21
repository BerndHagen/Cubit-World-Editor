//! Which block states stop movement, as the game's own code says: one
//! table per game version in `data/`, written by
//! `tools/registry/collision.mjs`.

use std::collections::HashMap;
use std::sync::OnceLock;

use cubit_chunk::BlockState;

use crate::{RENAMES, complete};

/// What a block state does to something moving into it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Collision {
    /// Nothing stops movement: air, grass, water, an open fence gate.
    None,
    /// A whole cube.
    Full,
    /// Anything else that stops movement, with the top of its shape in
    /// sixteenths of a block: 8 for a bottom slab, 24 for a fence.
    Partial { top: u8 },
}

impl Collision {
    /// True when something moving cannot pass through it.
    pub fn blocks_movement(self) -> bool {
        self != Self::None
    }

    /// The top of its shape in sixteenths: 0 for none, 16 for a full block.
    pub fn top(self) -> u8 {
        match self {
            Self::None => 0,
            Self::Full => 16,
            Self::Partial { top } => top,
        }
    }

    fn parse(kind: &str, top: &str) -> Option<Self> {
        let top: u8 = top.parse().ok()?;
        match kind {
            "none" => Some(Self::None),
            "full" => Some(Self::Full),
            "partial" => Some(Self::Partial { top }),
            _ => None,
        }
    }
}

/// One block's collisions.
#[derive(Debug, Default)]
struct Entry {
    /// For a block decided by one or two properties: their names, and the
    /// collision for each combination of values.
    keys: Vec<&'static str>,
    by_values: Vec<(Vec<&'static str>, Collision)>,
    /// The collision of most states, and the states that differ from it.
    common: Option<Collision>,
    states: Vec<(Vec<(&'static str, &'static str)>, Collision)>,
}

type Table = HashMap<&'static str, Entry>;

/// The tables, by the data version they were taken from, oldest first.
/// 1.13.2 has no mappings to run the game's code through, so its worlds use
/// the 1.14.4 table.
const COLLISION_TABLES: &[(i32, &str)] = &[
    (1976, include_str!("../data/1976.collision.txt")),
    (2230, include_str!("../data/2230.collision.txt")),
    (2586, include_str!("../data/2586.collision.txt")),
    (2730, include_str!("../data/2730.collision.txt")),
    (2975, include_str!("../data/2975.collision.txt")),
    (3337, include_str!("../data/3337.collision.txt")),
    (3839, include_str!("../data/3839.collision.txt")),
    (3955, include_str!("../data/3955.collision.txt")),
    (4082, include_str!("../data/4082.collision.txt")),
    (4189, include_str!("../data/4189.collision.txt")),
    (4325, include_str!("../data/4325.collision.txt")),
    (4671, include_str!("../data/4671.collision.txt")),
    (4790, include_str!("../data/4790.collision.txt")),
    (4903, include_str!("../data/4903.collision.txt")),
    (5023, include_str!("../data/5023.collision.txt")),
    (5141, include_str!("../data/5141.collision.txt")),
];

fn parse(text: &'static str) -> Table {
    let mut table: Table = HashMap::new();
    for line in text.lines().filter(|l| !l.starts_with('#') && !l.is_empty()) {
        let mut parts = line.split(' ');
        let Some(head) = parts.next() else { continue };
        let rest: Vec<&str> = parts.collect();
        // A state that differs: "<id>[k=v,...] <kind> <top>".
        if let Some((id, props)) = head.strip_suffix(']').and_then(|h| h.split_once('[')) {
            let (Some(kind), Some(top)) = (rest.first(), rest.get(1)) else { continue };
            let Some(c) = Collision::parse(kind, top) else { continue };
            let props = props.split(',').filter_map(|p| p.split_once('=')).collect();
            table.entry(id).or_default().states.push((props, c));
            continue;
        }
        let entry = table.entry(head).or_default();
        match rest.as_slice() {
            [kind, top] if !top.contains(':') => entry.common = Collision::parse(kind, top),
            [keys, values @ ..] => {
                entry.keys = keys.split(',').collect();
                for v in values {
                    let mut fields = v.rsplitn(3, ':');
                    let (Some(top), Some(kind), Some(vals)) = (fields.next(), fields.next(), fields.next())
                    else {
                        continue;
                    };
                    if let Some(c) = Collision::parse(kind, top) {
                        entry.by_values.push((vals.split(',').collect(), c));
                    }
                }
            }
            [] => {}
        }
    }
    table
}

fn table(data_version: i32) -> &'static Table {
    static PARSED: OnceLock<Vec<Table>> = OnceLock::new();
    let parsed = PARSED.get_or_init(|| COLLISION_TABLES.iter().map(|(_, text)| parse(text)).collect());
    let at = COLLISION_TABLES.iter().rposition(|(v, _)| *v <= crate::settled(data_version)).unwrap_or(0);
    &parsed[at]
}

/// What the state does to something moving into it in a world at
/// `data_version`, from the table of the newest version not newer than it.
/// Missing properties take their block's default. A block the table does
/// not know, such as one of a mod, counts as a full block.
pub fn collision(state: &BlockState, data_version: i32) -> Collision {
    let table = table(data_version);
    let renamed = RENAMES.iter().find(|(old, _)| *old == state.name).map(|(_, new)| *new);
    let Some(entry) = table.get(state.name.as_str()).or_else(|| renamed.and_then(|n| table.get(n))) else {
        return Collision::Full;
    };
    let state = complete(state, data_version);
    if let Some((_, c)) =
        entry.states.iter().find(|(props, _)| props.iter().all(|(k, v)| state.property(k) == Some(v)))
    {
        return *c;
    }
    if !entry.keys.is_empty() {
        let values: Option<Vec<&str>> = entry.keys.iter().map(|k| state.property(k)).collect();
        if let Some(c) =
            values.and_then(|vals| entry.by_values.iter().find(|(v, _)| *v == vals).map(|(_, c)| *c))
        {
            return c;
        }
    }
    entry.common.unwrap_or(Collision::Full)
}

/// The data versions with a collision table, oldest first.
pub fn collision_table_versions() -> impl Iterator<Item = i32> {
    COLLISION_TABLES.iter().map(|(v, _)| *v)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(s: &str, v: i32) -> Collision {
        collision(&s.parse().unwrap(), v)
    }

    #[test]
    fn collisions_are_the_games() {
        let v = 4671;
        assert_eq!(of("minecraft:stone", v), Collision::Full);
        assert_eq!(of("minecraft:air", v), Collision::None);
        assert_eq!(of("minecraft:water[level=0]", v), Collision::None);
        assert_eq!(of("minecraft:oak_slab[type=bottom]", v), Collision::Partial { top: 8 });
        assert_eq!(
            of("minecraft:oak_slab", v),
            Collision::Partial { top: 8 },
            "the default is a bottom slab"
        );
        assert_eq!(of("minecraft:oak_fence_gate[open=true]", v), Collision::None);
        assert_eq!(of("minecraft:oak_fence_gate[open=false]", v), Collision::Partial { top: 24 });
        assert_eq!(of("minecraft:oak_trapdoor[half=bottom,open=false]", v), Collision::Partial { top: 3 });
        assert_eq!(of("minecraft:oak_trapdoor[half=bottom,open=true]", v), Collision::Partial { top: 16 });
        assert_eq!(of("minecraft:snow[layers=1]", v), Collision::None);
        assert_eq!(of("minecraft:snow[layers=5]", v), Collision::Partial { top: 8 });
        assert_eq!(of("mymod:crate", v), Collision::Full, "unknown blocks are solid");
        assert_eq!(of("minecraft:calcite_slab[type=bottom]", 5136), Collision::Partial { top: 8 });
        // 1.13 uses the 1.14.4 table, under its old names too.
        assert_eq!(of("minecraft:sign[rotation=0]", 1631), Collision::None);
        assert_eq!(of("minecraft:grass", 1631), Collision::None);
    }

    #[test]
    fn every_table_reads_and_knows_its_blocks() {
        let files = std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/data"))
            .unwrap()
            .filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().ends_with(".collision.txt"))
            .count();
        assert_eq!(collision_table_versions().count(), files);
        for v in collision_table_versions() {
            let t = table(v);
            assert!(t.len() > 600, "{v}: {} blocks", t.len());
            assert!(
                t.values().all(|e| e.common.is_some() || !e.by_values.is_empty()),
                "{v}: an entry with no collision"
            );
        }
    }
}
