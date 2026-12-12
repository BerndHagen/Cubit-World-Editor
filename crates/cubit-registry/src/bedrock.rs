//! Bedrock block states and biomes read as Java's, so a Bedrock world is
//! drawn with the Java game's models and handled by the same tools.
//!
//! The tables (`data/bedrock-<version>.block-map.txt` and `.biome-map.txt`) are written by
//! `tools/registry/bedrock.mjs` from GeyserMC's mappings for Bedrock
//! [`BEDROCK_VERSION`] and Java [`JAVA_VERSION`]. A state is looked up by
//! its name and properties, sorted, with Bedrock's bytes as 0 and 1. A
//! state the table lacks (written by another Bedrock version, with a
//! property more or less) takes the table's state of the same block that
//! shares the most property values; a block the table lacks takes the Java
//! block of the same name, if Java has one, in its default state.

use std::collections::HashMap;
use std::sync::OnceLock;

use cubit_chunk::BlockState;

/// The Bedrock version the tables are for.
pub const BEDROCK_VERSION: &str = "1.26.70";
/// The Java version Bedrock states are read as.
pub const JAVA_VERSION: &str = "26.3";
/// Its data version, which decides the Java tables used with a Bedrock world.
pub const JAVA_DATA_VERSION: i32 = 5023;

const BLOCKS: &str = include_str!("../data/bedrock-1.26.70.block-map.txt");
const BIOMES: &str = include_str!("../data/bedrock-1.26.70.biome-map.txt");

struct Table {
    exact: HashMap<&'static str, &'static str>,
    /// For each Bedrock name, its states' properties (`k=v` each) and Java states.
    by_name: HashMap<&'static str, Vec<(Vec<&'static str>, &'static str)>>,
}

fn table() -> &'static Table {
    static TABLE: OnceLock<Table> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut exact = HashMap::new();
        let mut by_name: HashMap<&str, Vec<(Vec<&str>, &str)>> = HashMap::new();
        for line in BLOCKS.lines() {
            let Some((bedrock, java)) = line.split_once('\t') else { continue };
            exact.insert(bedrock, java);
            let (name, props) = match bedrock.split_once('[') {
                Some((n, p)) => (n, p.trim_end_matches(']').split(',').collect()),
                None => (bedrock, Vec::new()),
            };
            by_name.entry(name).or_default().push((props, java));
        }
        Table { exact, by_name }
    })
}

/// The lookup key of a Bedrock state: `name[k=v,...]`, properties sorted.
pub fn key(name: &str, properties: &[(String, String)]) -> String {
    if properties.is_empty() {
        return name.to_owned();
    }
    let mut pairs: Vec<String> = properties.iter().map(|(k, v)| format!("{k}={v}")).collect();
    pairs.sort();
    format!("{name}[{}]", pairs.join(","))
}

/// The Java state a Bedrock state is read as; `None` for a block Java does not have.
pub fn java_state(name: &str, properties: &[(String, String)]) -> Option<BlockState> {
    let t = table();
    let java = match t.exact.get(key(name, properties).as_str()) {
        Some(java) => *java,
        None => {
            let wanted: Vec<String> = properties.iter().map(|(k, v)| format!("{k}={v}")).collect();
            match t.by_name.get(name) {
                Some(states) => {
                    let shared =
                        |props: &[&str]| props.iter().filter(|p| wanted.iter().any(|w| w == *p)).count();
                    states.iter().max_by_key(|(props, _)| shared(props)).map(|(_, java)| *java)?
                }
                None => {
                    return crate::knows(JAVA_DATA_VERSION, name).then(|| {
                        let mut state = BlockState::new(name);
                        state.properties = crate::default_properties(JAVA_DATA_VERSION, name)
                            .unwrap_or_default()
                            .iter()
                            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                            .collect();
                        state
                    });
                }
            }
        }
    };
    java.parse().ok()
}

/// The Java biome a Bedrock biome number is read as.
pub fn java_biome(id: u32) -> Option<&'static str> {
    static TABLE: OnceLock<HashMap<u32, &'static str>> = OnceLock::new();
    TABLE
        .get_or_init(|| {
            BIOMES
                .lines()
                .filter_map(|l| l.split_once(' '))
                .filter_map(|(n, name)| Some((n.parse().ok()?, name)))
                .collect()
        })
        .get(&id)
        .copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn props(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
    }

    #[test]
    fn bedrock_states_read_as_java() {
        let log = java_state("minecraft:oak_log", &props(&[("pillar_axis", "x")])).unwrap();
        assert_eq!(log, "oak_log[axis=x]".parse().unwrap());
        // Bedrock's cobblestone stairs are named stone_stairs; property order does not count.
        let stairs = java_state(
            "minecraft:stone_stairs",
            &props(&[("weirdo_direction", "2"), ("upside_down_bit", "1"), ("minecraft:corner", "none")]),
        )
        .unwrap();
        assert_eq!(stairs.name, "minecraft:cobblestone_stairs");
        assert_eq!(stairs.property("half"), Some("top"));
        // A property this table does not know: the closest state of the block.
        let older = java_state(
            "minecraft:stone_stairs",
            &props(&[("weirdo_direction", "2"), ("upside_down_bit", "1")]),
        )
        .unwrap();
        assert_eq!(older.property("half"), Some("top"));
        assert_eq!(java_state("minecraft:air", &[]).unwrap().name, "minecraft:air");
        assert_eq!(java_state("minecraft:no_such_block", &[]), None);
        assert_eq!(java_biome(1), Some("minecraft:plains"));
        assert_eq!(java_biome(9), Some("minecraft:the_end"));
    }
}
