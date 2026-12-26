//! What stands in for a block, a biome or a game rule an older version or
//! the other edition does not have, when a whole world is converted
//! ([`crate::convert`]): a world full of holes is no use, so deepslate
//! becomes stone and cherry planks another wood's, each replacement named in
//! the conversion's report.

use cubit_chunk::BlockState;

use crate::Dimension;
use crate::clipboard::state_for_version;

/// Parts of block names and what they become, tried from the top: each rule
/// is laid on what the ones before it made, until the version has the block.
const PARTS: &[(&str, &str)] = &[
    ("waxed_", ""),
    ("exposed_", ""),
    ("weathered_", ""),
    ("oxidized_", ""),
    // Shapes of a kind only newer versions have, to the kind they are closest to.
    ("_hanging_sign", "_sign"),
    ("chiseled_bookshelf", "bookshelf"),
    ("bamboo_mosaic", "bamboo_planks"),
    ("bamboo_planks_slab", "bamboo_slab"),
    ("bamboo_planks_stairs", "bamboo_stairs"),
    // What 26.4 added. Packed ice for brittle ice, as ice would melt to water beside a light.
    ("packed_ice_bricks", "packed_ice"),
    ("chiseled_packed_ice", "packed_ice"),
    ("packed_ice_brick_wall", "prismarine_wall"),
    ("packed_ice_brick", "prismarine_brick"),
    ("snow_bricks", "snow_block"),
    ("snow_brick_wall", "diorite_wall"),
    ("snow_brick", "quartz"),
    ("brittle_ice", "packed_ice"),
    ("ice_crystal", "amethyst_cluster"),
    ("minecraft:icicle", "minecraft:air"),
    ("polished_calcite_bricks", "polished_diorite"),
    ("polished_calcite_brick_wall", "diorite_wall"),
    ("polished_calcite_brick", "polished_diorite"),
    ("polished_calcite_wall", "diorite_wall"),
    ("calcite_pillar", "calcite"),
    ("chiseled_soulshale", "chiseled_deepslate"),
    // Deepslate.
    ("cracked_deepslate_tiles", "cracked_stone_bricks"),
    ("cracked_deepslate_bricks", "cracked_stone_bricks"),
    ("chiseled_deepslate", "chiseled_stone_bricks"),
    ("deepslate_tiles", "stone_bricks"),
    ("deepslate_tile", "stone_brick"),
    ("deepslate_brick", "stone_brick"),
    ("cobbled_deepslate", "cobblestone"),
    ("polished_deepslate_wall", "stone_brick_wall"),
    ("polished_deepslate", "stone"),
    ("infested_deepslate", "infested_stone"),
    ("reinforced_deepslate", "obsidian"),
    ("copper_ore", "stone"),
    ("deepslate_stone", "stone"),
    ("deepslate_", ""),
    // Copper. Its ore becomes plain stone: iron in its place would double a world's iron.
    ("raw_copper_block", "orange_terracotta"),
    ("raw_iron_block", "iron_block"),
    ("raw_gold_block", "gold_block"),
    ("cut_copper_slab", "brick_slab"),
    ("cut_copper_stairs", "brick_stairs"),
    ("cut_copper", "orange_terracotta"),
    ("chiseled_copper", "orange_terracotta"),
    ("copper_grate", "orange_stained_glass"),
    ("copper_bulb", "redstone_lamp"),
    ("copper_door", "iron_door"),
    ("copper_trapdoor", "iron_trapdoor"),
    ("copper_bars", "iron_bars"),
    ("copper_chain", "chain"),
    ("iron_chain", "chain"),
    ("copper_lantern", "lantern"),
    ("copper_wall_torch", "wall_torch"),
    ("copper_torch", "torch"),
    ("copper_chest", "chest"),
    ("copper_block", "orange_terracotta"),
    ("minecraft:copper", "minecraft:orange_terracotta"),
    // After copper's and iron's: a chain only since 1.16.
    ("minecraft:chain", "minecraft:iron_bars"),
    // Woods.
    ("orange_poplar_leaves", "birch_leaves"),
    ("yellow_poplar_leaves", "birch_leaves"),
    ("red_poplar_leaves", "birch_leaves"),
    ("pale_oak", "birch"),
    ("poplar", "birch"),
    ("cherry", "acacia"),
    ("muddy_mangrove_roots", "dirt"),
    ("mangrove_roots", "dark_oak_leaves"),
    ("mangrove_propagule", "dark_oak_sapling"),
    ("mangrove", "dark_oak"),
    ("bamboo_block", "oak_log"),
    ("stripped_bamboo_block", "stripped_oak_log"),
    ("bamboo", "oak"),
    ("crimson_stem", "acacia_log"),
    ("crimson_hyphae", "acacia_wood"),
    ("warped_stem", "dark_oak_log"),
    ("warped_hyphae", "dark_oak_wood"),
    ("crimson_nylium", "netherrack"),
    ("warped_nylium", "netherrack"),
    ("crimson_fungus", "red_mushroom"),
    ("warped_fungus", "brown_mushroom"),
    ("warped_wart_block", "nether_wart_block"),
    ("crimson_", "acacia_"),
    ("warped_", "dark_oak_"),
    ("flowering_azalea_leaves", "oak_leaves"),
    ("azalea_leaves", "oak_leaves"),
    // Stone and earth.
    ("chiseled_tuff_bricks", "chiseled_stone_bricks"),
    ("chiseled_tuff", "chiseled_stone_bricks"),
    ("tuff_brick", "stone_brick"),
    ("polished_tuff_wall", "andesite_wall"),
    ("polished_tuff", "polished_andesite"),
    ("tuff", "andesite"),
    ("mud_brick", "brick"),
    ("packed_mud", "terracotta"),
    ("minecraft:mud", "minecraft:dirt"),
    ("chiseled_resin_bricks", "bricks"),
    ("resin_brick", "brick"),
    ("resin_block", "orange_terracotta"),
    ("chiseled_cinnabar", "chiseled_red_sandstone"),
    ("cinnabar_brick", "brick"),
    ("polished_cinnabar_wall", "granite_wall"),
    ("polished_cinnabar", "polished_granite"),
    ("cinnabar", "granite"),
    ("chiseled_sulfur", "chiseled_sandstone"),
    ("sulfur_brick", "end_stone_brick"),
    ("polished_sulfur_wall", "sandstone_wall"),
    ("polished_sulfur", "smooth_sandstone"),
    ("potent_sulfur", "sandstone"),
    ("minecraft:sulfur_spike", "minecraft:air"),
    ("sulfur", "sandstone"),
    ("calcite", "diorite"),
    ("dripstone_block", "granite"),
    ("pale_moss_block", "grass_block"),
    ("moss_block", "grass_block"),
    ("pale_moss_carpet", "light_gray_carpet"),
    ("moss_carpet", "green_carpet"),
    ("rooted_dirt", "dirt"),
    ("suspicious_gravel", "gravel"),
    ("suspicious_sand", "sand"),
    ("minecraft:sculk_catalyst", "minecraft:black_concrete"),
    ("minecraft:sculk_vein", "minecraft:air"),
    ("minecraft:sculk_sensor", "minecraft:daylight_detector"),
    ("minecraft:sculk", "minecraft:black_concrete"),
    ("budding_amethyst", "purple_concrete"),
    ("amethyst_block", "purple_concrete"),
    ("powder_snow", "snow_block"),
    ("tinted_glass", "gray_stained_glass"),
    ("ochre_froglight", "sea_lantern"),
    ("verdant_froglight", "sea_lantern"),
    ("pearlescent_froglight", "sea_lantern"),
    // Nether and blackstone.
    ("chiseled_polished_blackstone", "chiseled_stone_bricks"),
    ("cracked_polished_blackstone_bricks", "nether_bricks"),
    ("polished_blackstone_brick", "nether_brick"),
    ("polished_blackstone_button", "stone_button"),
    ("polished_blackstone_pressure_plate", "stone_pressure_plate"),
    ("polished_blackstone", "blackstone"),
    ("gilded_blackstone", "blackstone"),
    ("blackstone", "cobblestone"),
    ("smooth_basalt", "basalt"),
    ("polished_basalt", "basalt"),
    ("minecraft:basalt", "minecraft:stone"),
    ("ancient_debris", "netherrack"),
    ("nether_gold_ore", "nether_quartz_ore"),
    ("soul_soil", "soul_sand"),
    ("shroomlight", "glowstone"),
    ("crying_obsidian", "obsidian"),
    ("soul_lantern", "lantern"),
    ("soul_wall_torch", "wall_torch"),
    ("soul_torch", "torch"),
    ("soul_campfire", "campfire"),
    ("soul_fire", "fire"),
    ("netherite_block", "coal_block"),
    ("lodestone", "chiseled_stone_bricks"),
    ("respawn_anchor", "obsidian"),
    ("quartz_bricks", "quartz_block"),
    ("chiseled_nether_bricks", "nether_bricks"),
    ("cracked_nether_bricks", "nether_bricks"),
    // Bees and what else is a whole block.
    ("bee_nest", "oak_log"),
    ("beehive", "oak_planks"),
    ("honeycomb_block", "orange_terracotta"),
    ("honey_block", "slime_block"),
    ("crafter", "crafting_table"),
    ("trial_spawner", "spawner"),
    ("heavy_core", "stone_slab"),
];

/// The last resort, by how a block's name ends: something of its shape.
const SHAPES: &[(&str, &str)] = &[
    ("_wall_sign", "minecraft:oak_wall_sign"),
    ("_sign", "minecraft:oak_sign"),
    ("_slab", "minecraft:stone_slab"),
    ("_stairs", "minecraft:stone_brick_stairs"),
    ("_wall", "minecraft:cobblestone_wall"),
    ("_fence_gate", "minecraft:oak_fence_gate"),
    ("_fence", "minecraft:oak_fence"),
    ("_trapdoor", "minecraft:oak_trapdoor"),
    ("_door", "minecraft:oak_door"),
    ("_shelf", "minecraft:bookshelf"),
    ("_leaves", "minecraft:oak_leaves"),
    ("_log", "minecraft:oak_log"),
    ("_planks", "minecraft:oak_planks"),
];

/// What stands in for `state` in the version `target`, which does not have
/// it: the block closest to it by name, else one of its shape, else what
/// the dimension's ground is made of for a whole block, else air.
pub fn block(state: &BlockState, target: i32, dimension: Dimension, whole: bool) -> BlockState {
    let try_as = |name: &str| {
        let mut s = state.clone();
        name.clone_into(&mut s.name);
        state_for_version(&s, target)
    };
    let mut name = state.name.clone();
    for (part, with) in PARTS {
        if name.contains(part) {
            name = name.replacen(part, with, 1);
            if let Some(found) = try_as(&name) {
                return found;
            }
        }
    }
    if let Some(found) = SHAPES.iter().find(|(end, _)| name.ends_with(end)).and_then(|(_, n)| try_as(n)) {
        return found;
    }
    BlockState::new(match (whole, dimension) {
        (false, _) => "minecraft:air",
        (true, Dimension::Overworld) => "minecraft:stone",
        (true, Dimension::Nether) => "minecraft:netherrack",
        (true, Dimension::End) => "minecraft:end_stone",
    })
}

/// Biomes renamed or merged by 1.18 and 1.16, old then new; from the new
/// name back, the first with it.
const BIOMES: &[(&str, &str)] = &[
    ("snowy_tundra", "snowy_plains"),
    ("jungle_edge", "sparse_jungle"),
    ("stone_shore", "stony_shore"),
    ("giant_tree_taiga", "old_growth_pine_taiga"),
    ("giant_spruce_taiga", "old_growth_spruce_taiga"),
    ("mountains", "windswept_hills"),
    ("wooded_mountains", "windswept_forest"),
    ("gravelly_mountains", "windswept_gravelly_hills"),
    ("shattered_savanna", "windswept_savanna"),
    ("tall_birch_forest", "old_growth_birch_forest"),
    ("wooded_badlands_plateau", "wooded_badlands"),
    ("nether", "nether_wastes"),
    // Merged into others by 1.18.
    ("badlands_plateau", "badlands"),
    ("bamboo_jungle_hills", "bamboo_jungle"),
    ("birch_forest_hills", "birch_forest"),
    ("dark_forest_hills", "dark_forest"),
    ("deep_warm_ocean", "warm_ocean"),
    ("desert_hills", "desert"),
    ("desert_lakes", "desert"),
    ("giant_spruce_taiga_hills", "old_growth_spruce_taiga"),
    ("giant_tree_taiga_hills", "old_growth_pine_taiga"),
    ("jungle_hills", "jungle"),
    ("modified_badlands_plateau", "badlands"),
    ("modified_gravelly_mountains", "windswept_gravelly_hills"),
    ("modified_jungle", "jungle"),
    ("modified_jungle_edge", "sparse_jungle"),
    ("modified_wooded_badlands_plateau", "wooded_badlands"),
    ("mountain_edge", "windswept_hills"),
    ("mushroom_field_shore", "mushroom_fields"),
    ("shattered_savanna_plateau", "windswept_savanna"),
    ("snowy_mountains", "snowy_plains"),
    ("snowy_taiga_hills", "snowy_taiga"),
    ("snowy_taiga_mountains", "snowy_taiga"),
    ("swamp_hills", "swamp"),
    ("taiga_hills", "taiga"),
    ("taiga_mountains", "taiga"),
    ("tall_birch_hills", "old_growth_birch_forest"),
    ("wooded_hills", "forest"),
];

/// Newer biomes and the older one closest to each.
const OLDER_BIOMES: &[(&str, &str)] = &[
    ("meadow", "plains"),
    ("grove", "snowy_taiga"),
    ("snowy_slopes", "snowy_mountains"),
    ("jagged_peaks", "snowy_mountains"),
    ("frozen_peaks", "snowy_mountains"),
    ("stony_peaks", "mountains"),
    ("cherry_grove", "flower_forest"),
    ("pale_garden", "dark_forest"),
    ("mangrove_swamp", "swamp"),
    ("dappled_forest", "birch_forest"),
    ("bamboo_jungle", "jungle"),
    ("ice_caves", "snowy_plains"),
    ("ice_caves", "snowy_tundra"),
];

/// The biome of a version that knows `knows` for `biome`, and whether it is
/// the same one (under its name there) rather than one standing in for it.
pub fn biome(biome: &str, dimension: Dimension, knows: &dyn Fn(&str) -> bool) -> (String, bool) {
    if knows(biome) {
        return (biome.to_owned(), true);
    }
    let plain = biome.strip_prefix("minecraft:").unwrap_or(biome);
    let full = |n: &str| format!("minecraft:{n}");
    let renamed = BIOMES.iter().find_map(|(old, new)| match plain {
        p if p == *old => Some(*new),
        p if p == *new => Some(*old),
        _ => None,
    });
    if let Some(n) = renamed.map(full).filter(|n| knows(n)) {
        return (n, true);
    }
    if let Some(n) =
        OLDER_BIOMES.iter().filter(|(new, _)| *new == plain).map(|(_, old)| full(old)).find(|n| knows(n))
    {
        return (n, false);
    }
    let ground = match dimension {
        Dimension::Overworld => ["minecraft:plains", "minecraft:plains"],
        Dimension::Nether => ["minecraft:nether_wastes", "minecraft:nether"],
        Dimension::End => ["minecraft:the_end", "minecraft:the_end"],
    };
    (ground.into_iter().find(|n| knows(n)).unwrap_or(ground[0]).to_owned(), false)
}

/// What `name`, a biome of version `from`, is called at `to`; `None` where
/// that version does not have it. A data pack's biome keeps its name where
/// biomes are stored by name.
pub fn same_biome(name: &str, from: i32, to: i32) -> Option<String> {
    /// The first data version of 1.18's biomes by name.
    const NAMES: i32 = 2860;
    if from == to || (to >= NAMES && !name.starts_with("minecraft:")) {
        return Some(name.to_owned());
    }
    let table = cubit_registry::biomes(to);
    // The dimension only picks a stand-in, which is not the same biome.
    let (found, same) = biome(name, Dimension::Overworld, &|n| table.knows(n));
    same.then_some(found)
}

pub use cubit_registry::rule;

#[cfg(test)]
mod tests {
    use super::*;

    fn stands_in(text: &str, target: i32) -> String {
        block(&text.parse().unwrap(), target, Dimension::Overworld, true).to_string()
    }

    #[test]
    fn blocks_become_what_is_closest_in_the_version() {
        // 1.16.5 and 1.14.4.
        assert_eq!(stands_in("minecraft:deepslate[axis=y]", 2586), "minecraft:stone");
        assert_eq!(stands_in("minecraft:deepslate_iron_ore", 2586), "minecraft:iron_ore");
        assert_eq!(stands_in("minecraft:deepslate_copper_ore", 2586), "minecraft:stone");
        assert_eq!(stands_in("minecraft:tuff", 2586), "minecraft:andesite");
        assert_eq!(stands_in("minecraft:mangrove_planks", 2586), "minecraft:dark_oak_planks");
        assert!(
            stands_in("minecraft:cherry_stairs[facing=east,half=top,shape=straight,waterlogged=false]", 2586)
                .starts_with("minecraft:acacia_stairs[")
        );
        assert!(stands_in("minecraft:crimson_stem[axis=x]", 1976).starts_with("minecraft:acacia_log[axis=x"));
        assert_eq!(stands_in("minecraft:waxed_oxidized_copper", 2586), "minecraft:orange_terracotta");
        assert_eq!(stands_in("minecraft:polished_blackstone_bricks", 1976), "minecraft:nether_bricks");
        // Nothing like it: the ground where it is a whole block, else air.
        assert_eq!(stands_in("minecraft:dried_ghast", 2586), "minecraft:stone");
        let small = block(&BlockState::new("minecraft:glow_lichen"), 2586, Dimension::Nether, false);
        assert_eq!(small.name, "minecraft:air");
    }

    #[test]
    fn what_26_4_added_has_a_likeness_in_older_versions() {
        for (new, target, old) in [
            ("packed_ice_bricks", 1976, "packed_ice"),
            ("chiseled_packed_ice", 5023, "packed_ice"),
            ("packed_ice_brick_slab", 1976, "prismarine_brick_slab"),
            ("packed_ice_brick_wall", 1976, "prismarine_wall"),
            ("snow_bricks", 1976, "snow_block"),
            ("snow_brick_stairs", 4671, "quartz_stairs"),
            ("snow_brick_wall", 1976, "diorite_wall"),
            ("brittle_ice", 1976, "packed_ice"),
            ("ice_crystal", 2730, "amethyst_cluster"),
            ("ice_crystal", 2586, "air"),
            ("icicle", 5023, "air"),
            ("calcite_pillar", 5023, "calcite"),
            ("calcite_pillar", 2586, "diorite"),
            ("calcite_slab", 5023, "diorite_slab"),
            ("polished_calcite", 5023, "polished_diorite"),
            ("polished_calcite_bricks", 5023, "polished_diorite"),
            ("polished_calcite_brick_stairs", 1976, "polished_diorite_stairs"),
            ("polished_calcite_brick_wall", 1976, "diorite_wall"),
            ("chiseled_soulshale", 5023, "chiseled_deepslate"),
            ("chiseled_soulshale", 2586, "chiseled_stone_bricks"),
        ] {
            let state =
                cubit_registry::complete(&BlockState::new(format!("minecraft:{new}")), 5141).into_owned();
            let whole = cubit_registry::collision(&state, 5141) == cubit_registry::Collision::Full;
            let found = block(&state, target, Dimension::Overworld, whole).name;
            assert_eq!(found, format!("minecraft:{old}"), "{new} in {target}");
        }
        for (target, found) in [(5023, "minecraft:snowy_plains"), (2586, "minecraft:snowy_tundra")] {
            let knows = |n: &str| cubit_registry::biomes(target).knows(n);
            assert_eq!(biome("minecraft:ice_caves", Dimension::Overworld, &knows), (found.to_owned(), false));
        }
    }

    #[test]
    fn every_block_of_every_later_version_has_one() {
        let versions: Vec<i32> = cubit_registry::table_versions().collect();
        for target in [1976, 2586, 2730, 2975, 3839, 4903] {
            for &v in versions.iter().filter(|v| **v > target) {
                for name in cubit_registry::blocks(v).keys() {
                    let state = cubit_registry::complete(&BlockState::new(*name), v).into_owned();
                    if state_for_version(&state, target).is_none() {
                        let found = block(&state, target, Dimension::Overworld, true);
                        assert!(cubit_registry::knows(target, &found.name), "{name} as {found} in {target}");
                    }
                }
            }
        }
    }

    #[test]
    fn biomes_keep_their_place_across_the_renames() {
        let old = |n: &str| cubit_registry::biomes(2730).knows(n);
        let new = |n: &str| cubit_registry::biomes(5023).knows(n);
        let over = Dimension::Overworld;
        assert_eq!(biome("minecraft:snowy_plains", over, &old), ("minecraft:snowy_tundra".to_owned(), true));
        assert_eq!(biome("minecraft:desert_hills", over, &new), ("minecraft:desert".to_owned(), true));
        assert_eq!(
            biome("minecraft:cherry_grove", over, &old),
            ("minecraft:flower_forest".to_owned(), false)
        );
        assert_eq!(
            biome("minecraft:soul_sand_valley", Dimension::Nether, &|n| n == "minecraft:nether"),
            ("minecraft:nether".to_owned(), false)
        );
        // Every old biome has a name today.
        for n in cubit_registry::biomes(2730).names() {
            assert!(biome(n, over, &new).1, "{n}");
        }
    }

    #[test]
    fn rules_are_the_same_under_every_name() {
        assert_eq!(rule("doDayLightCycle"), rule("minecraft:advance_time"));
        assert_eq!(rule("keepInventory"), rule("minecraft:keep_inventory"));
        assert_eq!(rule("tntExplodes"), rule("tntexplodes"));
        assert_eq!(
            (rule("disableRaids").1, rule("minecraft:raids").1, rule("disableRaids").0),
            (false, true, rule("minecraft:raids").0)
        );
    }
}
