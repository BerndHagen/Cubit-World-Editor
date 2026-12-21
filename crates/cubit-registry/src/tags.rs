//! The block tags of each game version, from its built-in data pack: one
//! table per version in `data/`, written by `tools/registry/block-tags.mjs`,
//! each tag with the blocks it holds, tags inside it followed.

use std::collections::{BTreeMap, HashSet};
use std::sync::OnceLock;

/// The tables, by the data version they were taken from, oldest first.
const TAG_TABLES: &[(i32, &str)] = &[
    (1631, include_str!("../data/1631.block-tags.txt")),
    (1976, include_str!("../data/1976.block-tags.txt")),
    (2230, include_str!("../data/2230.block-tags.txt")),
    (2586, include_str!("../data/2586.block-tags.txt")),
    (2730, include_str!("../data/2730.block-tags.txt")),
    (2975, include_str!("../data/2975.block-tags.txt")),
    (3337, include_str!("../data/3337.block-tags.txt")),
    (3839, include_str!("../data/3839.block-tags.txt")),
    (3955, include_str!("../data/3955.block-tags.txt")),
    (4082, include_str!("../data/4082.block-tags.txt")),
    (4189, include_str!("../data/4189.block-tags.txt")),
    (4325, include_str!("../data/4325.block-tags.txt")),
    (4671, include_str!("../data/4671.block-tags.txt")),
    (4790, include_str!("../data/4790.block-tags.txt")),
    (4903, include_str!("../data/4903.block-tags.txt")),
    (5023, include_str!("../data/5023.block-tags.txt")),
    (5141, include_str!("../data/5141.block-tags.txt")),
];

type Table = BTreeMap<&'static str, HashSet<&'static str>>;

fn parse(text: &'static str) -> Table {
    text.lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
        .filter_map(|l| {
            let mut parts = l.split(' ');
            Some((parts.next()?, parts.collect()))
        })
        .collect()
}

fn table(data_version: i32) -> &'static Table {
    static PARSED: OnceLock<Vec<Table>> = OnceLock::new();
    let parsed = PARSED.get_or_init(|| TAG_TABLES.iter().map(|(_, text)| parse(text)).collect());
    let at = TAG_TABLES.iter().rposition(|(v, _)| *v <= crate::settled(data_version)).unwrap_or(0);
    &parsed[at]
}

/// The blocks a tag holds in a world at `data_version`, from the table of
/// the newest version not newer than it; `minecraft:` may be left out of
/// the tag's name. None when that version has no such tag.
pub fn block_tag(tag: &str, data_version: i32) -> Option<&'static HashSet<&'static str>> {
    let table = table(data_version);
    if tag.contains(':') { table.get(tag) } else { table.get(format!("minecraft:{tag}").as_str()) }
}

/// Every block tag of a world at `data_version`, by name.
pub fn block_tag_names(data_version: i32) -> Vec<&'static str> {
    table(data_version).keys().copied().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_hold_their_blocks_with_tags_inside_them_followed() {
        // minecraft:logs holds #oak_logs, which holds the oak log.
        assert!(block_tag("logs", 5023).is_some_and(|t| t.contains("minecraft:oak_log")));
        assert!(block_tag("minecraft:logs", 1631).is_some_and(|t| t.contains("minecraft:stripped_oak_wood")));
        // Copper came in 1.17: its tag is not in 1.16's table, and 1.16.5 worlds use that table.
        assert!(block_tag("minecraft:copper_ores", 2586).is_none());
        assert!(block_tag("minecraft:copper_ores", 2730).is_some());
        // 26.4's calcite walls are walls from its first release on.
        for (v, has) in [(5023, false), (5136, true), (5141, true)] {
            assert_eq!(block_tag("walls", v).unwrap().contains("minecraft:calcite_wall"), has, "{v}");
        }
        assert!(block_tag("no_such_tag", 5023).is_none());
        assert!(block_tag_names(5023).len() >= 300);
    }
}
