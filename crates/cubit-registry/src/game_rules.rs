//! The game rules of each version, as its code and English language file
//! say: tables in `data/`, written by `tools/registry/game-rules.mjs`.

use std::sync::OnceLock;

/// What a rule holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuleKind {
    Bool,
    Int,
    /// One of a few words, as Bedrock's `playerWaypoints` (`everyone`,
    /// `off`), which it keeps as a number.
    Word,
}

/// One game rule of a version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuleInfo {
    /// As the world stores it: `keepInventory` before 1.21.11,
    /// `minecraft:keep_inventory` since.
    pub id: &'static str,
    /// The group of the game's Edit Game Rules screen, such as `player`;
    /// empty before 1.16, which has no groups.
    pub group: &'static str,
    pub kind: RuleKind,
    /// As the rule writes it: `true`, `false`, a whole number or a word.
    pub default: &'static str,
    /// As the game names it, such as "Keep inventory after death".
    pub name: &'static str,
    /// The game's longer description; empty where it has none.
    pub description: &'static str,
}

/// The rules of one version, sorted by id, with the groups' names.
#[derive(Debug)]
pub struct GameRules {
    pub groups: Vec<(&'static str, &'static str)>,
    pub rules: Vec<RuleInfo>,
}

impl GameRules {
    /// The rule with this id, as the world stores it.
    pub fn get(&self, id: &str) -> Option<&RuleInfo> {
        self.rules.binary_search_by(|r| r.id.cmp(id)).ok().map(|i| &self.rules[i])
    }

    /// The name of a group, such as "World Updates" for `updates`.
    pub fn group_name(&self, key: &str) -> Option<&'static str> {
        self.groups.iter().find(|(k, _)| *k == key).map(|(_, n)| *n)
    }
}

/// The tables, by the data version they were taken from, oldest first.
/// 1.13.2 has no mappings to run the game's code through, so its worlds use
/// the 1.14.4 table, whose rules carry the same names.
const RULE_TABLES: &[(i32, &str)] = &[
    (1976, include_str!("../data/1976.game-rules.txt")),
    (2230, include_str!("../data/2230.game-rules.txt")),
    (2586, include_str!("../data/2586.game-rules.txt")),
    (2730, include_str!("../data/2730.game-rules.txt")),
    (2975, include_str!("../data/2975.game-rules.txt")),
    (3337, include_str!("../data/3337.game-rules.txt")),
    (3839, include_str!("../data/3839.game-rules.txt")),
    (3955, include_str!("../data/3955.game-rules.txt")),
    (4082, include_str!("../data/4082.game-rules.txt")),
    (4189, include_str!("../data/4189.game-rules.txt")),
    (4325, include_str!("../data/4325.game-rules.txt")),
    (4671, include_str!("../data/4671.game-rules.txt")),
    (4790, include_str!("../data/4790.game-rules.txt")),
    (4903, include_str!("../data/4903.game-rules.txt")),
    (5023, include_str!("../data/5023.game-rules.txt")),
    (5141, include_str!("../data/5141.game-rules.txt")),
];

fn parse(text: &'static str) -> GameRules {
    let mut groups = Vec::new();
    let mut rules = Vec::new();
    for line in text.lines().filter(|l| !l.starts_with('#') && !l.is_empty()) {
        let fields: Vec<&'static str> = line.split('\t').collect();
        match fields.as_slice() {
            ["group", key, name] => groups.push((*key, *name)),
            [id, group, kind, default, name, rest @ ..] => {
                let kind = match *kind {
                    "bool" => RuleKind::Bool,
                    "int" => RuleKind::Int,
                    _ => continue,
                };
                rules.push(RuleInfo {
                    id,
                    group,
                    kind,
                    default,
                    name,
                    description: rest.first().copied().unwrap_or(""),
                });
            }
            _ => {}
        }
    }
    rules.sort_by(|a, b| a.id.cmp(b.id));
    GameRules { groups, rules }
}

/// The game rules of a world at `data_version`: the table of the newest
/// version not newer than it. A rule the version's language file does not
/// name (1.14 and 1.15) takes its name from the oldest table that does.
pub fn game_rules(data_version: i32) -> &'static GameRules {
    static PARSED: OnceLock<Vec<GameRules>> = OnceLock::new();
    let parsed = PARSED.get_or_init(|| {
        let mut tables: Vec<GameRules> = RULE_TABLES.iter().map(|(_, t)| parse(t)).collect();
        let named: Vec<(&'static str, &'static str, &'static str)> = tables
            .iter()
            .flat_map(|t| {
                t.rules.iter().filter(|r| !r.name.is_empty()).map(|r| (r.id, r.name, r.description))
            })
            .collect();
        for table in &mut tables {
            for rule in table.rules.iter_mut().filter(|r| r.name.is_empty()) {
                if let Some((_, name, description)) = named.iter().find(|(id, ..)| *id == rule.id) {
                    rule.name = name;
                    rule.description = description;
                }
            }
        }
        tables
    });
    let at = RULE_TABLES.iter().rposition(|(v, _)| *v <= crate::settled(data_version)).unwrap_or(0);
    &parsed[at]
}

/// The data versions with a game rule table, oldest first.
pub fn game_rule_table_versions() -> impl Iterator<Item = i32> {
    RULE_TABLES.iter().map(|(v, _)| *v)
}

/// Game rules renamed by Java 1.21.11, old then new; `true` where the new
/// one says the opposite.
const RULES: &[(&str, &str, bool)] = &[
    ("doDaylightCycle", "advance_time", false),
    ("doWeatherCycle", "advance_weather", false),
    ("doTileDrops", "block_drops", false),
    ("doMobLoot", "mob_drops", false),
    ("doEntityDrops", "entity_drops", false),
    ("disableElytraMovementCheck", "elytra_movement_check", true),
    ("disablePlayerMovementCheck", "player_movement_check", true),
    ("disableRaids", "raids", true),
    ("doImmediateRespawn", "immediate_respawn", false),
    ("doLimitedCrafting", "limited_crafting", false),
    ("commandModificationBlockLimit", "max_block_modifications", false),
    ("maxCommandForkCount", "max_command_forks", false),
    ("maxCommandChainLength", "max_command_sequence_length", false),
    ("minecartMaxSpeed", "max_minecart_speed", false),
    ("snowAccumulationHeight", "max_snow_accumulation_height", false),
    ("naturalRegeneration", "natural_health_regeneration", false),
    ("spawnRadius", "respawn_radius", false),
    ("announceAdvancements", "show_advancement_messages", false),
    ("doMobSpawning", "spawn_mobs", false),
    ("doPatrolSpawning", "spawn_patrols", false),
    ("doInsomnia", "spawn_phantoms", false),
    ("doTraderSpawning", "spawn_wandering_traders", false),
    ("doWardenSpawning", "spawn_wardens", false),
    ("doVinesSpread", "spread_vines", false),
];

/// A rule's name the same in every version and edition, and whether its
/// value is the opposite of what that name says.
pub fn rule(id: &str) -> (String, bool) {
    let id = id.strip_prefix("minecraft:").unwrap_or(id);
    let plain = |t: &str| t.chars().filter(|c| *c != '_').collect::<String>().to_lowercase();
    match RULES.iter().find(|(old, new, _)| plain(old) == plain(id) || *new == id) {
        Some((old, new, opposite)) => (plain(old), *opposite && *new == id),
        None => (plain(id), false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_are_each_versions_own() {
        let files = std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/data"))
            .unwrap()
            .filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().ends_with(".game-rules.txt"))
            .count();
        assert_eq!(game_rule_table_versions().count(), files);
        let new = game_rules(4671);
        let keep = new.get("minecraft:keep_inventory").unwrap();
        assert_eq!(
            (keep.kind, keep.default, keep.group, keep.name),
            (RuleKind::Bool, "false", "player", "Keep inventory after death")
        );
        assert_eq!(new.get("minecraft:random_tick_speed").unwrap().default, "3");
        assert_eq!(new.group_name("updates"), Some("World Updates"));
        let old = game_rules(2586);
        assert!(old.get("keepInventory").is_some() && old.get("minecraft:keep_inventory").is_none());
        // 1.14 has no names of its own: they come from a later table.
        let first = game_rules(1631);
        assert_eq!(first.get("keepInventory").unwrap().name, "Keep inventory after death");
        assert_eq!(first.get("keepInventory").unwrap().group, "", "no groups before 1.16");
        for v in game_rule_table_versions() {
            assert!(game_rules(v).rules.iter().all(|r| !r.name.is_empty()), "{v}: a rule without a name");
        }
    }
}
