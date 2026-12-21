//! Block states saved by an older game version, in the form newer assets know.
//!
//! The game upgrades a chunk's block states only when it loads the chunk, so
//! a world can hold chunks still saved under old names. The changes listed
//! here are every block rename and block property change between the 1.13.2
//! and 26.3 client jars, found by comparing the block state files of every
//! release in between:
//!
//! | Release | Change |
//! | --- | --- |
//! | 1.14 | `sign` and `wall_sign` became `oak_sign` and `oak_wall_sign` |
//! | 1.16 | wall sides `true` / `false` became `low` / `none` |
//! | 1.17 | `grass_path` became `dirt_path` |
//! | 1.20.3 | `grass` became `short_grass` |
//! | 1.21.9 | `chain` became `iron_chain` |
//!
//! A change applies only when the assets lack the old form and have the new
//! one, so a world drawn with its own version's assets is never altered.

use cubit_chunk::BlockState;

pub use cubit_registry::RENAMES;

const WALL_SIDES: [&str; 4] = ["north", "east", "south", "west"];

/// The state in the newer form, or `None` when no change applies.
/// `has_state_file` says whether the assets have a block's state file;
/// `walls_use_heights` whether their walls use `low` / `tall` sides.
pub fn upgrade(
    state: &BlockState,
    has_state_file: impl Fn(&str) -> bool,
    walls_use_heights: impl Fn(&str) -> bool,
) -> Option<BlockState> {
    // 1.13's snapshots' names no release has (bark, portal, mob spawner); not
    // their coral fans, whose names 1.13 gave to other fans.
    let snapshot =
        cubit_registry::SNAPSHOT_RENAMES.iter().filter(|(_, _, at)| *at == 1510).map(|(o, n, _)| (*o, *n));
    if let Some((_, new)) = RENAMES.iter().copied().chain(snapshot).find(|(old, _)| *old == state.name)
        && !has_state_file(&state.name)
        && has_state_file(new)
    {
        return Some(BlockState { name: (*new).to_owned(), properties: state.properties.clone() });
    }
    let old_wall = state.name.ends_with("_wall")
        && state
            .properties
            .iter()
            .any(|(k, v)| WALL_SIDES.contains(&k.as_str()) && (v == "true" || v == "false"));
    if old_wall && walls_use_heights(&state.name) {
        let properties = state
            .properties
            .iter()
            .map(|(k, v)| {
                let v = match (WALL_SIDES.contains(&k.as_str()), v.as_str()) {
                    (true, "true") => "low".to_owned(),
                    (true, "false") => "none".to_owned(),
                    _ => v.clone(),
                };
                (k.clone(), v)
            })
            .collect();
        return Some(BlockState { name: state.name.clone(), properties });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(text: &str) -> BlockState {
        text.parse().unwrap()
    }

    #[test]
    fn renames_apply_only_when_the_assets_are_newer() {
        let newer = |name: &str| name != "minecraft:grass";
        assert_eq!(upgrade(&s("grass"), newer, |_| true), Some(s("short_grass")));
        assert_eq!(upgrade(&s("grass"), |_| true, |_| true), None, "assets that still know grass");
        let sign =
            upgrade(&s("sign[rotation=4,waterlogged=false]"), |n| n != "minecraft:sign", |_| true).unwrap();
        assert_eq!(sign, s("oak_sign[rotation=4,waterlogged=false]"));
    }

    #[test]
    fn old_wall_sides_become_heights() {
        let wall =
            s("cobblestone_wall[east=true,north=false,south=false,up=true,waterlogged=false,west=true]");
        assert_eq!(
            upgrade(&wall, |_| true, |_| true),
            Some(s("cobblestone_wall[east=low,north=none,south=none,up=true,waterlogged=false,west=low]"))
        );
        assert_eq!(upgrade(&wall, |_| true, |_| false), None, "1.15 assets keep true/false");
        assert_eq!(
            upgrade(
                &s("cobblestone_wall[east=tall,north=none,south=low,up=true,west=none]"),
                |_| true,
                |_| true
            ),
            None
        );
    }
}
