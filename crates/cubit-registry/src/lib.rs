//! What reading and writing worlds needs from the game's block registry:
//! the default state of each block, and the block entity the game creates
//! when it places a block.
//!
//! Since 26.3 (data version [`ID_PALETTE`]) a chunk stores a block's default
//! state by its id alone, as `"minecraft:oak_log"` for `axis=y`. Drawing such
//! a state, or writing a state the way the game does, needs the default
//! properties. They come from the official server's data reports, one table
//! per game version in `data/`, written by `tools/registry/blocks.mjs`.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::OnceLock;

use cubit_chunk::BlockState;
pub use cubit_chunk::ID_PALETTE;

pub mod bedrock;
mod collision;
mod enchantments;
mod entities;
mod game_rules;
mod items;
pub mod joins;
mod map_colors;
mod progress;
mod tags;
pub use collision::{Collision, collision, collision_table_versions};
pub use enchantments::{
    EnchantmentInfo, Enchantments, MAX_ENCHANTMENT_LEVEL, enchantment, enchantments_of_world,
};
pub use entities::{EntityInfo, entities_of_world, entity, has_entity};
pub use game_rules::{GameRules, RuleInfo, RuleKind, game_rule_table_versions, game_rules, rule};
pub use items::{ItemInfo, Items, item, item_table_versions, items, items_of_world};
pub use map_colors::{map_pixel, map_pixel_color, map_pixel_in};
pub use progress::{Progress, progress};
pub use tags::{block_tag, block_tag_names};

/// Every block rename between the 1.13.2 and 26.3 registries, old name then
/// new: `sign` and `wall_sign` (1.14), `grass_path` (1.17), `grass` (1.20.3)
/// and `chain` (1.21.9). Besides these, walls changed their sides from
/// `true` / `false` to `low` / `none` / `tall` in 1.16.
pub const RENAMES: [(&str, &str); 5] = [
    ("minecraft:sign", "minecraft:oak_sign"),
    ("minecraft:wall_sign", "minecraft:oak_wall_sign"),
    ("minecraft:grass_path", "minecraft:dirt_path"),
    ("minecraft:grass", "minecraft:short_grass"),
    ("minecraft:chain", "minecraft:iron_chain"),
];

/// Blocks 1.13's snapshots named otherwise, renamed by the game's own
/// upgrade of a chunk saved before the data version given
/// (`EntityTheRenameningFix.RENAMED_BLOCKS` at 1510,
/// `RenamedCoralFansFix` at 1515, both read from the 26.3 jar): the name
/// changes, the properties stay. In 1.13 itself `tube_coral_fan` is the fan
/// on the floor, so these hold only for chunks of before those versions.
pub const SNAPSHOT_RENAMES: [(&str, &str, i32); 19] = [
    ("minecraft:portal", "minecraft:nether_portal", 1510),
    ("minecraft:oak_bark", "minecraft:oak_wood", 1510),
    ("minecraft:spruce_bark", "minecraft:spruce_wood", 1510),
    ("minecraft:birch_bark", "minecraft:birch_wood", 1510),
    ("minecraft:jungle_bark", "minecraft:jungle_wood", 1510),
    ("minecraft:acacia_bark", "minecraft:acacia_wood", 1510),
    ("minecraft:dark_oak_bark", "minecraft:dark_oak_wood", 1510),
    ("minecraft:stripped_oak_bark", "minecraft:stripped_oak_wood", 1510),
    ("minecraft:stripped_spruce_bark", "minecraft:stripped_spruce_wood", 1510),
    ("minecraft:stripped_birch_bark", "minecraft:stripped_birch_wood", 1510),
    ("minecraft:stripped_jungle_bark", "minecraft:stripped_jungle_wood", 1510),
    ("minecraft:stripped_acacia_bark", "minecraft:stripped_acacia_wood", 1510),
    ("minecraft:stripped_dark_oak_bark", "minecraft:stripped_dark_oak_wood", 1510),
    ("minecraft:mob_spawner", "minecraft:spawner", 1510),
    ("minecraft:tube_coral_fan", "minecraft:tube_coral_wall_fan", 1515),
    ("minecraft:brain_coral_fan", "minecraft:brain_coral_wall_fan", 1515),
    ("minecraft:bubble_coral_fan", "minecraft:bubble_coral_wall_fan", 1515),
    ("minecraft:fire_coral_fan", "minecraft:fire_coral_wall_fan", 1515),
    ("minecraft:horn_coral_fan", "minecraft:horn_coral_wall_fan", 1515),
];

/// A block's name as the game's upgrade to `target` leaves it in a chunk
/// saved at `saved_by` ([`SNAPSHOT_RENAMES`]); `None` where it keeps its name.
pub fn snapshot_renamed(name: &str, saved_by: i32, target: i32) -> Option<&'static str> {
    SNAPSHOT_RENAMES
        .iter()
        .find(|(old, _, at)| *old == name && saved_by < *at && *at <= target)
        .map(|(_, new, _)| *new)
}

/// The block tables, by the data version they were taken from, oldest
/// first: every block of the version with each property's values, the
/// default first. Written by `tools/registry/blocks.mjs`, one for each change
/// of the block registry from 1.13 on.
const BLOCK_TABLES: &[(i32, &str)] = &[
    (1631, include_str!("../data/1631.blocks.txt")),
    (1976, include_str!("../data/1976.blocks.txt")),
    (2230, include_str!("../data/2230.blocks.txt")),
    (2586, include_str!("../data/2586.blocks.txt")),
    (2730, include_str!("../data/2730.blocks.txt")),
    (2975, include_str!("../data/2975.blocks.txt")),
    (3120, include_str!("../data/3120.blocks.txt")),
    (3337, include_str!("../data/3337.blocks.txt")),
    (3465, include_str!("../data/3465.blocks.txt")),
    (3700, include_str!("../data/3700.blocks.txt")),
    (3839, include_str!("../data/3839.blocks.txt")),
    (3955, include_str!("../data/3955.blocks.txt")),
    (4082, include_str!("../data/4082.blocks.txt")),
    (4189, include_str!("../data/4189.blocks.txt")),
    (4325, include_str!("../data/4325.blocks.txt")),
    (4440, include_str!("../data/4440.blocks.txt")),
    (4556, include_str!("../data/4556.blocks.txt")),
    (4671, include_str!("../data/4671.blocks.txt")),
    (4790, include_str!("../data/4790.blocks.txt")),
    (4903, include_str!("../data/4903.blocks.txt")),
    (5023, include_str!("../data/5023.blocks.txt")),
    (5141, include_str!("../data/5141.blocks.txt")),
];

/// A block of a version: its properties, each with its values, the default first.
#[derive(Debug)]
pub struct BlockInfo {
    pub properties: Vec<(&'static str, Vec<&'static str>)>,
    /// The default state's properties, in the registry's order.
    defaults: Vec<(&'static str, &'static str)>,
}

impl BlockInfo {
    /// Whether the block has property `key` with value `value`.
    pub fn allows(&self, key: &str, value: &str) -> bool {
        self.properties.iter().any(|(k, values)| *k == key && values.contains(&value))
    }

    /// The default value of property `key`.
    pub fn default_of(&self, key: &str) -> Option<&'static str> {
        self.defaults.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
    }
}

type Blocks = HashMap<&'static str, BlockInfo>;

fn parse_blocks(text: &'static str) -> Blocks {
    text.lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .filter_map(|line| {
            let mut parts = line.split(' ');
            let id = parts.next()?;
            let properties: Vec<(&str, Vec<&str>)> = parts
                .filter_map(|p| p.split_once('='))
                .map(|(k, values)| (k, values.split('|').collect()))
                .collect();
            let defaults = properties.iter().filter_map(|(k, v)| Some((*k, *v.first()?))).collect();
            Some((id, BlockInfo { properties, defaults }))
        })
        .collect()
}

/// The first release of a line of patches and the one its tables were taken
/// from (each checked against the version file in Mojang's server jars): 1.14 to 1.14.4, 1.16 to 1.16.5 and so on. A patch adds no blocks,
/// items, rules or biomes, so a world of any release of the line has those
/// of its last (a world of 1.16.1 has blackstone, which 1.15.2 has not).
/// Snapshots before the first release stay with the version before.
const LINES: [(i32, i32); 16] = [
    (1519, 1631), // 1.13
    (1952, 1976), // 1.14
    (2225, 2230), // 1.15
    (2566, 2586), // 1.16
    (2724, 2730), // 1.17
    (2860, 2975), // 1.18
    (3105, 3120), // 1.19
    (3463, 3465), // 1.20
    (3698, 3700), // 1.20.3
    (3837, 3839), // 1.20.5
    (3953, 3955), // 1.21
    (4080, 4082), // 1.21.2
    (4435, 4440), // 1.21.6
    (4554, 4556), // 1.21.9
    (4786, 4790), // 26.1
    (5136, 5141), // 26.4
];

/// The version whose tables a world at `data_version` goes by: see [`LINES`].
pub(crate) fn settled(data_version: i32) -> i32 {
    let line = LINES.iter().find(|(first, last)| (*first..=*last).contains(&data_version));
    line.map_or(data_version, |(_, last)| *last)
}

/// The blocks of a world at `data_version`: the table of the newest version
/// not newer than it, or the oldest table for a world older than every table.
pub fn blocks(data_version: i32) -> &'static HashMap<&'static str, BlockInfo> {
    static PARSED: OnceLock<Vec<Blocks>> = OnceLock::new();
    let parsed = PARSED.get_or_init(|| BLOCK_TABLES.iter().map(|(_, text)| parse_blocks(text)).collect());
    let at = BLOCK_TABLES.iter().rposition(|(v, _)| *v <= crate::settled(data_version)).unwrap_or(0);
    &parsed[at]
}

/// The data versions with a block table, oldest first.
pub fn table_versions() -> impl Iterator<Item = i32> {
    BLOCK_TABLES.iter().map(|(v, _)| *v)
}

/// The release a block table was taken from, such as `1.16.5`, when
/// `data_version` is exactly that table's; `None` for every other version.
pub fn version_name(data_version: i32) -> Option<&'static str> {
    let (_, text) = BLOCK_TABLES.iter().find(|(v, _)| *v == data_version)?;
    // The first line names it: "# Blocks of Minecraft 1.16.5, data version 2586, ...".
    text.lines().next()?.strip_prefix("# Blocks of Minecraft ")?.split(',').next()
}

/// Whether the game at `data_version` has block `id`.
pub fn knows(data_version: i32, id: &str) -> bool {
    blocks(data_version).contains_key(id)
}

/// Why the game at `data_version` would not read `state`: a block it does
/// not have, or a property the block lacks or a value it does not take;
/// `None` for a state it reads. A mod's block, outside `minecraft:`, is let
/// through, as only the mod knows what it takes.
pub fn state_problem(data_version: i32, state: &BlockState) -> Option<String> {
    if !state.name.starts_with("minecraft:") {
        return None;
    }
    let Some(info) = blocks(data_version).get(state.name.as_str()) else {
        return Some(format!("{} is not a block of this world's game version.", state.name));
    };
    state.properties.iter().find_map(|(k, v)| match info.properties.iter().find(|(name, _)| name == k) {
        None => Some(format!("{} has no property {k}.", state.name)),
        Some((_, values)) if !values.contains(&v.as_str()) => {
            Some(format!("{} has no {k}={v}; it takes {}.", state.name, values.join(", ")))
        }
        Some(_) => None,
    })
}

/// The default properties of a block in a world at `data_version`, in the
/// registry's order. `None` for a block without properties and for a block
/// the table does not know, such as one from a mod.
pub fn default_properties(data_version: i32, id: &str) -> Option<&'static [(&'static str, &'static str)]> {
    blocks(data_version).get(id).map(|b| b.defaults.as_slice()).filter(|d| !d.is_empty())
}

/// The state with every property, as the game reads it: properties the
/// state does not give take their block's default. Since 26.3 the game
/// stores default states by their id alone; before, it always stores every
/// property, but a chunk written by another tool may leave some out, and
/// the game fills those in the same way. Unknown blocks and states that
/// give every property are returned as they are.
pub fn complete(state: &BlockState, data_version: i32) -> Cow<'_, BlockState> {
    let Some(defaults) = default_properties(data_version, &state.name) else {
        return Cow::Borrowed(state);
    };
    if defaults.iter().all(|(k, _)| state.property(k).is_some()) {
        return Cow::Borrowed(state);
    }
    Cow::Owned(with_defaults(state, defaults))
}

/// The state as the game writes it at `data_version`, for an edit: every
/// property, those not given at their default, and since 26.3 the default
/// state as the id alone. A state that gives every property keeps its order.
pub fn for_storage(state: &BlockState, data_version: i32) -> BlockState {
    let Some(defaults) = default_properties(data_version, &state.name) else {
        return state.clone();
    };
    let value = |key: &str| state.property(key);
    if data_version >= ID_PALETTE
        && defaults.iter().all(|(k, v)| value(k).is_none_or(|given| given == *v))
        && state.properties.iter().all(|(k, _)| defaults.iter().any(|(d, _)| d == k))
    {
        return BlockState::new(state.name.clone());
    }
    // A state that gives every property is written as given, in its own order.
    if defaults.iter().all(|(k, _)| value(k).is_some()) {
        return state.clone();
    }
    with_defaults(state, defaults)
}

/// Every property of the block in the registry's order, given values kept,
/// the others at their default; properties the registry does not know stay
/// at the end, so the game can report them.
fn with_defaults(state: &BlockState, defaults: &[(&str, &str)]) -> BlockState {
    let mut properties: Vec<(String, String)> =
        defaults.iter().map(|(k, v)| ((*k).to_owned(), state.property(k).unwrap_or(v).to_owned())).collect();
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
    (5141, include_str!("../data/5141.block-entities.txt")),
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
    let start =
        BLOCK_ENTITY_TABLES.iter().rposition(|(v, _)| *v <= crate::settled(data_version)).unwrap_or(0);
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
    (5141, include_str!("../data/5141.creative-tabs.txt")),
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

// ----- biomes

/// One table per game version in `data/`, written by `tools/registry/biomes.mjs`
/// from that version's own game.
const BIOME_TABLES: &[(i32, &str)] = &[
    (1631, include_str!("../data/1631.biomes.txt")),
    (1976, include_str!("../data/1976.biomes.txt")),
    (2230, include_str!("../data/2230.biomes.txt")),
    (2586, include_str!("../data/2586.biomes.txt")),
    (2730, include_str!("../data/2730.biomes.txt")),
    (2975, include_str!("../data/2975.biomes.txt")),
    (3337, include_str!("../data/3337.biomes.txt")),
    (3839, include_str!("../data/3839.biomes.txt")),
    (3955, include_str!("../data/3955.biomes.txt")),
    (4082, include_str!("../data/4082.biomes.txt")),
    (4189, include_str!("../data/4189.biomes.txt")),
    (4325, include_str!("../data/4325.biomes.txt")),
    (4671, include_str!("../data/4671.biomes.txt")),
    (4790, include_str!("../data/4790.biomes.txt")),
    (4903, include_str!("../data/4903.biomes.txt")),
    (5023, include_str!("../data/5023.biomes.txt")),
    (5141, include_str!("../data/5141.biomes.txt")),
];

/// The biomes of a game version: their names, and before 1.18 the numeric
/// ids its chunks store them by.
#[derive(Debug)]
pub struct Biomes {
    names: Vec<&'static str>,
    /// Id to name, before 1.18; empty from 1.18 on, whose chunks store names.
    by_id: HashMap<i32, &'static str>,
    ids: HashMap<&'static str, i32>,
}

impl Biomes {
    /// Every biome of the version, by name.
    pub fn names(&self) -> &[&'static str] {
        &self.names
    }

    /// Whether the version's chunks store biomes by number (before 1.18).
    pub fn numeric(&self) -> bool {
        !self.by_id.is_empty()
    }

    /// The name of a numeric biome id; `None` for an id the version does not have.
    pub fn name_of(&self, id: i32) -> Option<&'static str> {
        self.by_id.get(&id).copied()
    }

    /// The numeric id of a biome, before 1.18; `None` for a biome the
    /// version does not have, and from 1.18 on.
    pub fn id_of(&self, name: &str) -> Option<i32> {
        self.ids.get(name).copied()
    }

    /// Whether the version has the biome.
    pub fn knows(&self, name: &str) -> bool {
        self.names.contains(&name)
    }
}

fn parse_biomes(text: &'static str) -> Biomes {
    let mut table = Biomes { names: Vec::new(), by_id: HashMap::new(), ids: HashMap::new() };
    for line in text.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()) {
        match line.split_once('\t') {
            Some((id, name)) => {
                let id: i32 = id.trim().parse().unwrap_or(-1);
                table.by_id.insert(id, name.trim());
                table.ids.insert(name.trim(), id);
                table.names.push(name.trim());
            }
            None => table.names.push(line.trim()),
        }
    }
    table.names.sort_unstable();
    table
}

/// The biomes of a world at `data_version`: the table of the newest version
/// not newer than it, or the oldest table for a world older than every table.
pub fn biomes(data_version: i32) -> &'static Biomes {
    static PARSED: OnceLock<Vec<Biomes>> = OnceLock::new();
    let parsed = PARSED.get_or_init(|| BIOME_TABLES.iter().map(|(_, text)| parse_biomes(text)).collect());
    let at = BIOME_TABLES.iter().rposition(|(v, _)| *v <= crate::settled(data_version)).unwrap_or(0);
    &parsed[at]
}

/// The data versions with a biome table, oldest first.
pub fn biome_table_versions() -> impl Iterator<Item = i32> {
    BIOME_TABLES.iter().map(|(v, _)| *v)
}

#[cfg(test)]
mod tests {
    use super::*;

    const V26_3: i32 = 5023;
    const V26_4_1: i32 = 5141;

    #[test]
    fn a_world_of_any_patch_has_the_blocks_of_its_line() {
        for (version, block, has) in [
            (2566, "minecraft:blackstone", true),
            (2567, "minecraft:netherite_block", true), // 1.16.1
            (2230, "minecraft:blackstone", false),
            (2724, "minecraft:deepslate", true), // 1.17
            (2724, "minecraft:mud", false),
            (3105, "minecraft:mud", true), // 1.19
            (1952, "minecraft:bamboo", true),
            (3463, "minecraft:cherry_log", true),
            (5023, "minecraft:icicle", false),
            (5136, "minecraft:icicle", true), // 26.4
        ] {
            assert_eq!(knows(version, block), has, "{block} at {version}");
        }
        // A line starts after the table before it, and its last is one of the tables.
        for (first, last) in LINES {
            assert!(BLOCK_TABLES.iter().any(|(v, _)| *v == last), "{last}");
            assert!(!BLOCK_TABLES.iter().any(|(v, _)| (first..last).contains(v)), "{first}");
        }
    }

    #[test]
    fn block_tables_know_each_versions_blocks() {
        // Every table in data/ is listed, and they come oldest first.
        let files = std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/data"))
            .unwrap()
            .filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().ends_with(".blocks.txt"))
            .count();
        assert_eq!(table_versions().count(), files);
        assert!(table_versions().collect::<Vec<_>>().windows(2).all(|w| w[0] < w[1]));
        // Blocks come and go with their versions.
        assert!(knows(1631, "minecraft:grass") && !knows(1631, "minecraft:short_grass"));
        assert!(knows(3700, "minecraft:short_grass") && !knows(3700, "minecraft:grass"));
        assert!(
            !knows(4440, "minecraft:copper_golem_statue") && knows(4556, "minecraft:copper_golem_statue")
        );
        // A world between tables uses the older one; one older than all, the oldest.
        assert!(!knows(4500, "minecraft:copper_golem_statue"));
        assert!(knows(1000, "minecraft:stone"));
        // Properties with their values, the default first.
        let stairs = &blocks(2586)["minecraft:oak_stairs"];
        assert_eq!(stairs.default_of("facing"), Some("north"));
        assert!(stairs.allows("shape", "outer_left") && !stairs.allows("shape", "sideways"));
        assert_eq!(default_properties(2586, "minecraft:stone"), None);
        assert!(default_properties(1631, "minecraft:cobblestone_wall").unwrap().contains(&("east", "false")));
        assert!(default_properties(2586, "minecraft:cobblestone_wall").unwrap().contains(&("east", "none")));
    }

    #[test]
    fn tables_name_their_release() {
        assert_eq!(version_name(1631), Some("1.13.2"));
        assert_eq!(version_name(2586), Some("1.16.5"));
        assert_eq!(version_name(5023), Some("26.3"));
        assert_eq!(version_name(2587), None);
        // Every table names one.
        assert!(table_versions().all(|v| version_name(v).is_some()));
    }

    #[test]
    fn every_removed_block_is_a_known_rename() {
        // A block that leaves the registry between two tables must be a rename
        // Cubit knows, so translating a copy between versions never loses it unseen.
        let versions: Vec<i32> = table_versions().collect();
        for pair in versions.windows(2) {
            let (old, new) = (blocks(pair[0]), blocks(pair[1]));
            for id in old.keys().filter(|id| !new.contains_key(**id)) {
                assert!(
                    RENAMES.iter().any(|(from, _)| from == id),
                    "{id} left the registry at {} unmapped",
                    pair[1]
                );
            }
        }
    }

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
        assert_eq!(creative_tabs(9999).as_ptr(), creative_tabs(V26_4_1).as_ptr());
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
    fn states_complete_to_every_property_as_the_game_reads_them() {
        assert_eq!(complete(&state("oak_log"), V26_3).into_owned(), state("oak_log[axis=y]"));
        assert_eq!(complete(&state("water"), V26_3).into_owned(), state("water[level=0]"));
        // Before 26.3 the game stores every property, but reads a state missing some with their defaults.
        assert_eq!(complete(&state("oak_log"), ID_PALETTE - 1).into_owned(), state("oak_log[axis=y]"));
        let partial = complete(&state("oak_stairs[facing=east]"), ID_PALETTE - 1).into_owned();
        assert_eq!(
            (partial.property("facing"), partial.property("half"), partial.properties.len()),
            (Some("east"), Some("bottom"), 4)
        );
        // A complete state is not copied; a block without properties and an unknown block stay as they are.
        assert!(matches!(complete(&state("oak_log[axis=x]"), ID_PALETTE - 1), Cow::Borrowed(_)));
        assert_eq!(complete(&state("stone"), V26_3).into_owned(), state("stone"));
        assert_eq!(complete(&state("mymod:thing"), V26_3).into_owned(), state("mymod:thing"));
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
        // Before 26.3 the game writes every property: an id alone, as a pattern gives it, gets its defaults.
        assert_eq!(for_storage(&state("oak_log[axis=y]"), ID_PALETTE - 1), state("oak_log[axis=y]"));
        assert_eq!(for_storage(&state("oak_log"), ID_PALETTE - 1), state("oak_log[axis=y]"));
        assert_eq!(for_storage(&state("stone"), ID_PALETTE - 1), state("stone"));
        let old_stairs = for_storage(&state("oak_stairs[facing=east]"), ID_PALETTE - 1);
        assert_eq!(
            (old_stairs.property("facing"), old_stairs.property("shape"), old_stairs.properties.len()),
            (Some("east"), Some("straight"), 4)
        );
    }

    #[test]
    fn each_world_uses_the_nearest_table() {
        assert_eq!(table_versions().last(), Some(V26_4_1));
        // A 26.3 snapshot world uses the 26.2 table, a newer one the newest.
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

    #[test]
    fn biome_tables_are_each_versions_own() {
        let files = std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/data"))
            .unwrap()
            .filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().ends_with(".biomes.txt"))
            .count();
        assert_eq!(biome_table_versions().count(), files);
        assert!(biome_table_versions().collect::<Vec<_>>().windows(2).all(|w| w[0] < w[1]));
        let old = biomes(1631);
        assert!(old.numeric());
        assert_eq!(old.name_of(14), Some("minecraft:mushroom_fields"));
        assert_eq!(old.name_of(8), Some("minecraft:nether"), "renamed nether_wastes in 1.16");
        assert_eq!(old.id_of("minecraft:bamboo_jungle"), None, "came with 1.14");
        assert_eq!(biomes(1976).id_of("minecraft:bamboo_jungle"), Some(168));
        assert_eq!(biomes(2586).name_of(8), Some("minecraft:nether_wastes"));
        let new = biomes(V26_3);
        assert!(!new.numeric() && new.knows("minecraft:cherry_grove") && !new.knows("minecraft:mountains"));
        assert_eq!(
            biomes(2850).names(),
            biomes(2730).names(),
            "a 1.18 snapshot older than the 1.18.2 table uses 1.17's"
        );
    }
}
