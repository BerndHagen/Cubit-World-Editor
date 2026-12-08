//! What reading and writing worlds needs from the game's block registry:
//! the default state of each block, and the block entity the game creates
//! when it places a block.
//!
//! Since 26.3 (data version [`ID_PALETTE`]) a chunk stores a block's default
//! state by its id alone, as `"minecraft:oak_log"` for `axis=y`. Drawing such
//! a state, or writing a state the way the game does, needs the default
//! properties. They come from the official server's data reports, one table
//! per game version in `data/`, written by `tools/registry/defaults.mjs`.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::OnceLock;

use cubit_chunk::BlockState;
pub use cubit_chunk::ID_PALETTE;

/// The tables, by the data version they were taken from, oldest first.
const TABLES: &[(i32, &str)] = &[(5023, include_str!("../data/5023.txt"))];

type Defaults = HashMap<&'static str, Vec<(&'static str, &'static str)>>;

fn parse(text: &'static str) -> Defaults {
    text.lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .filter_map(|line| {
            let (id, props) = line.split_once(' ')?;
            Some((id, props.split(',').filter_map(|p| p.split_once('=')).collect()))
        })
        .collect()
}

/// The table for a world at `data_version`: the newest one not newer than
/// it, or the oldest one for a world older than every table.
fn table(data_version: i32) -> &'static Defaults {
    static PARSED: OnceLock<Vec<Defaults>> = OnceLock::new();
    let parsed = PARSED.get_or_init(|| TABLES.iter().map(|(_, text)| parse(text)).collect());
    let at = TABLES.iter().rposition(|(v, _)| *v <= data_version).unwrap_or(0);
    &parsed[at]
}

/// The data versions with a table, oldest first.
pub fn table_versions() -> impl Iterator<Item = i32> {
    TABLES.iter().map(|(v, _)| *v)
}

/// The default properties of a block in a world at `data_version`, in the
/// registry's order. `None` for a block without properties and for a block
/// the table does not know, such as one from a mod.
pub fn default_properties(data_version: i32, id: &str) -> Option<&'static [(&'static str, &'static str)]> {
    table(data_version).get(id).map(Vec::as_slice)
}

/// The state with every property: a state stored by its id alone in a chunk
/// at `data_version` gets its block's default properties. Other states, and
/// every state before 26.3, are returned as they are.
pub fn complete(state: &BlockState, data_version: i32) -> Cow<'_, BlockState> {
    if data_version < ID_PALETTE || !state.properties.is_empty() {
        return Cow::Borrowed(state);
    }
    match default_properties(data_version, &state.name) {
        Some(props) => Cow::Owned(BlockState {
            name: state.name.clone(),
            properties: props.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect(),
        }),
        None => Cow::Borrowed(state),
    }
}

/// The state as the game writes it at `data_version`, for an edit: since
/// 26.3, properties not given take their default, and the default state is
/// the id alone. Before 26.3 the state is returned as it is.
pub fn for_storage(state: &BlockState, data_version: i32) -> BlockState {
    if data_version < ID_PALETTE {
        return state.clone();
    }
    let Some(defaults) = default_properties(data_version, &state.name) else {
        return state.clone();
    };
    let value = |key: &str| state.property(key);
    if defaults.iter().all(|(k, v)| value(k).is_none_or(|given| given == *v))
        && state.properties.iter().all(|(k, _)| defaults.iter().any(|(d, _)| d == k))
    {
        return BlockState::new(state.name.clone());
    }
    let mut properties: Vec<(String, String)> =
        defaults.iter().map(|(k, v)| ((*k).to_owned(), value(k).unwrap_or(v).to_owned())).collect();
    // Properties the registry does not know stay, so the game can report them.
    properties
        .extend(state.properties.iter().filter(|(k, _)| !defaults.iter().any(|(d, _)| d == k)).cloned());
    BlockState { name: state.name.clone(), properties }
}

/// What the game does about a block entity when it places a block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlacedBlockEntity {
    /// It creates one of this type, such as `minecraft:chest`.
    Of(&'static str),
    /// It creates none.
    None,
    /// No table knows the block, such as one from a mod.
    Unknown,
}

/// The block entity tables, by the data version they were taken from,
/// oldest first: every block of the version, with the type of block entity
/// the game creates when it places it, or `-`. Written by
/// `tools/registry/block-entities.mjs`.
const BLOCK_ENTITY_TABLES: &[(i32, &str)] = &[
    (1631, include_str!("../data/1631.block-entities.txt")),
    (1976, include_str!("../data/1976.block-entities.txt")),
    (2230, include_str!("../data/2230.block-entities.txt")),
    (2586, include_str!("../data/2586.block-entities.txt")),
    (2730, include_str!("../data/2730.block-entities.txt")),
    (2975, include_str!("../data/2975.block-entities.txt")),
    (3337, include_str!("../data/3337.block-entities.txt")),
    (3839, include_str!("../data/3839.block-entities.txt")),
    (4671, include_str!("../data/4671.block-entities.txt")),
    (4790, include_str!("../data/4790.block-entities.txt")),
    (4903, include_str!("../data/4903.block-entities.txt")),
    (5023, include_str!("../data/5023.block-entities.txt")),
];

type BlockEntities = HashMap<&'static str, Option<&'static str>>;

fn parse_block_entities(text: &'static str) -> BlockEntities {
    text.lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .filter_map(|line| {
            let (id, kind) = line.split_once(' ')?;
            Some((id, (kind != "-").then_some(kind)))
        })
        .collect()
}

/// The block entity the game creates when it places `id` in a world at
/// `data_version`.
///
/// The table of the newest version not newer than the world answers; for a
/// block it does not list, being newer than that table, the newer tables
/// are asked in turn, then the older ones.
pub fn placed_block_entity(data_version: i32, id: &str) -> PlacedBlockEntity {
    static PARSED: OnceLock<Vec<BlockEntities>> = OnceLock::new();
    let tables = PARSED
        .get_or_init(|| BLOCK_ENTITY_TABLES.iter().map(|(_, text)| parse_block_entities(text)).collect());
    let start = BLOCK_ENTITY_TABLES.iter().rposition(|(v, _)| *v <= data_version).unwrap_or(0);
    let order = (start..tables.len()).chain((0..start).rev());
    for i in order {
        if let Some(kind) = tables[i].get(id) {
            return kind.map_or(PlacedBlockEntity::None, PlacedBlockEntity::Of);
        }
    }
    PlacedBlockEntity::Unknown
}

/// The data versions with a block entity table, oldest first.
pub fn block_entity_table_versions() -> impl Iterator<Item = i32> {
    BLOCK_ENTITY_TABLES.iter().map(|(v, _)| *v)
}

/// A tab of the game's creative inventory and the blocks its items place,
/// in the order the game shows them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreativeTab {
    /// Such as `minecraft:building_blocks`.
    pub id: &'static str,
    /// The tab's English name, such as "Building Blocks".
    pub name: &'static str,
    pub blocks: Vec<&'static str>,
}

/// The creative inventory tables, by the data version they were taken from,
/// oldest first. Written by `tools/registry/creative-tabs.mjs`, which runs
/// the game's own code that fills the tabs.
const CREATIVE_TAB_TABLES: &[(i32, &str)] = &[
    (1976, include_str!("../data/1976.creative-tabs.txt")),
    (2230, include_str!("../data/2230.creative-tabs.txt")),
    (2586, include_str!("../data/2586.creative-tabs.txt")),
    (2730, include_str!("../data/2730.creative-tabs.txt")),
    (2975, include_str!("../data/2975.creative-tabs.txt")),
    (3337, include_str!("../data/3337.creative-tabs.txt")),
    (3839, include_str!("../data/3839.creative-tabs.txt")),
    (4671, include_str!("../data/4671.creative-tabs.txt")),
    (4790, include_str!("../data/4790.creative-tabs.txt")),
    (4903, include_str!("../data/4903.creative-tabs.txt")),
    (5023, include_str!("../data/5023.creative-tabs.txt")),
];

fn parse_creative_tabs(text: &'static str) -> Vec<CreativeTab> {
    let mut tabs: Vec<CreativeTab> = Vec::new();
    for line in text.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()) {
        if let Some(rest) = line.strip_prefix("tab ") {
            let (id, name) = rest.split_once(' ').unwrap_or((rest, rest));
            tabs.push(CreativeTab { id, name, blocks: Vec::new() });
        } else if let Some(tab) = tabs.last_mut() {
            tab.blocks.push(line.trim());
        }
    }
    tabs
}

/// The creative inventory's tabs for a world at `data_version`: those of
/// the oldest table not older than the world, which knows every block the
/// world's version has (blocks keep their tab between nearby versions),
/// else the newest. A world of 1.13, older than every table (Mojang's
/// mappings, which the tool needs, start at 1.14.4), gets the 1.14.4 tabs.
pub fn creative_tabs(data_version: i32) -> &'static [CreativeTab] {
    static PARSED: OnceLock<Vec<Vec<CreativeTab>>> = OnceLock::new();
    let tables = PARSED
        .get_or_init(|| CREATIVE_TAB_TABLES.iter().map(|(_, text)| parse_creative_tabs(text)).collect());
    let i = CREATIVE_TAB_TABLES.iter().position(|(v, _)| *v >= data_version).unwrap_or(tables.len() - 1);
    &tables[i]
}

/// The data versions with a creative inventory table, oldest first.
pub fn creative_tab_table_versions() -> impl Iterator<Item = i32> {
    CREATIVE_TAB_TABLES.iter().map(|(v, _)| *v)
}

#[cfg(test)]
mod tests {
    use super::*;

    const V26_3: i32 = 5023;

    #[test]
    fn creative_tabs_are_the_games_in_its_order() {
        let tabs = creative_tabs(V26_3);
        let names: Vec<&str> = tabs.iter().map(|t| t.name).collect();
        assert_eq!(
            &names[..5],
            ["Building Blocks", "Colored Blocks", "Natural Blocks", "Functional Blocks", "Redstone Blocks"]
        );
        assert_eq!(
            &tabs[0].blocks[..3],
            ["minecraft:oak_log", "minecraft:oak_wood", "minecraft:stripped_oak_log"]
        );
        assert!(
            tabs.iter()
                .any(|t| t.id == "minecraft:op_blocks" && t.blocks.contains(&"minecraft:command_block"))
        );
        // Before 1.19.3 the inventory had other tabs.
        let old: Vec<&str> = creative_tabs(2586).iter().map(|t| t.name).collect();
        assert_eq!(old[..3], ["Building Blocks", "Decoration Blocks", "Redstone"]);
        // A world between tables gets the next newer one; one older than all, the oldest.
        assert_eq!(creative_tabs(3465).as_ptr(), creative_tabs(3839).as_ptr());
        assert_eq!(creative_tabs(1631).as_ptr(), creative_tabs(1976).as_ptr());
        assert_eq!(creative_tabs(9999).as_ptr(), creative_tabs(V26_3).as_ptr());
        for v in creative_tab_table_versions() {
            for tab in creative_tabs(v) {
                assert!(tab.blocks.iter().all(|b| b.starts_with("minecraft:")), "{v} {}", tab.id);
            }
        }
    }

    fn state(text: &str) -> BlockState {
        text.parse().unwrap()
    }

    #[test]
    fn ids_alone_complete_to_the_default_state_since_26_3() {
        assert_eq!(complete(&state("oak_log"), V26_3).into_owned(), state("oak_log[axis=y]"));
        assert_eq!(complete(&state("water"), V26_3).into_owned(), state("water[level=0]"));
        // A block without properties, an unknown block, and every block before 26.3 stay as they are.
        assert_eq!(complete(&state("stone"), V26_3).into_owned(), state("stone"));
        assert_eq!(complete(&state("mymod:thing"), V26_3).into_owned(), state("mymod:thing"));
        assert_eq!(complete(&state("oak_log"), ID_PALETTE - 1).into_owned(), state("oak_log"));
    }

    #[test]
    fn edits_store_states_as_the_game_does() {
        assert_eq!(for_storage(&state("oak_log[axis=y]"), V26_3), state("oak_log"));
        assert_eq!(for_storage(&state("oak_log"), V26_3), state("oak_log"));
        // Given properties keep their value; the others take their default, in the registry's order.
        let stairs = for_storage(&state("oak_stairs[half=top,facing=east]"), V26_3);
        assert_eq!(stairs.property("facing"), Some("east"));
        assert_eq!(stairs.property("half"), Some("top"));
        assert_eq!(stairs.property("shape"), Some("straight"));
        assert_eq!(stairs.property("waterlogged"), Some("false"));
        assert_eq!(stairs.properties.len(), 4);
        // Before 26.3 nothing changes.
        assert_eq!(for_storage(&state("oak_log[axis=y]"), ID_PALETTE - 1), state("oak_log[axis=y]"));
    }

    #[test]
    fn each_world_uses_the_nearest_table() {
        assert_eq!(table_versions().next(), Some(V26_3));
        // A 26.3 snapshot world uses the oldest table, a newer one the newest.
        assert!(default_properties(ID_PALETTE, "minecraft:oak_log").is_some());
        assert!(default_properties(i32::MAX, "minecraft:oak_log").is_some());
    }

    #[test]
    fn placed_blocks_get_the_block_entity_their_version_gives_them() {
        use PlacedBlockEntity::{None as NoEntity, Of, Unknown};
        assert_eq!(placed_block_entity(V26_3, "minecraft:chest"), Of("minecraft:chest"));
        assert_eq!(placed_block_entity(V26_3, "minecraft:stone"), NoEntity);
        // Beds lost theirs in 26.2; a piston's moving block gets one only from a moving piston.
        assert_eq!(placed_block_entity(V26_3, "minecraft:red_bed"), NoEntity);
        assert_eq!(placed_block_entity(1631, "minecraft:red_bed"), Of("minecraft:bed"));
        assert_eq!(placed_block_entity(V26_3, "minecraft:moving_piston"), NoEntity);
        // A 1.20.1 world reads the 1.19.4 table, which has no hanging signs; a newer one knows them.
        assert_eq!(placed_block_entity(3465, "minecraft:oak_hanging_sign"), Of("minecraft:hanging_sign"));
        assert_eq!(placed_block_entity(3465, "minecraft:oak_sign"), Of("minecraft:sign"));
        // Before the oldest table, the oldest answers.
        assert_eq!(placed_block_entity(1519, "minecraft:chest"), Of("minecraft:chest"));
        assert_eq!(placed_block_entity(V26_3, "mymod:crate"), Unknown);
        let versions: Vec<i32> = block_entity_table_versions().collect();
        assert!(versions.windows(2).all(|w| w[0] < w[1]), "oldest first: {versions:?}");
    }
}
