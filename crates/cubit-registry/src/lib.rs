//! What reading and writing worlds needs from the game's block registry:
//! the default state of each block.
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

#[cfg(test)]
mod tests {
    use super::*;

    const V26_3: i32 = 5023;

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
}
