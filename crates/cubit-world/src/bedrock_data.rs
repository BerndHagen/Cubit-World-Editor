//! A Bedrock world's data as the World data page shows a Java world's: its
//! settings and game rules from `level.dat`, and its players, read only
//! (`editable` false) until Cubit writes them.
//!
//! The settings take the keys of [`crate::world_data`] where Bedrock keeps
//! the same thing: the name (`LevelName`), the game mode (`GameType`: 0
//! survival, 1 creative, 2 adventure, 6 spectator, as stored), whether
//! commands are allowed (`commandsEnabled`), the difficulty (`Difficulty`,
//! 0 to 3), hardcore (`IsHardcore`), the spawn (`SpawnX`, `SpawnY`,
//! `SpawnZ`; a y of 32767, the game's "on the ground", read as the ground
//! the spawn's chunk stores), the time of day (`Time`) and the game's time
//! (`currentTick`), rain and thunder (`rainLevel` and `lightningLevel`
//! above 0) and their timers (`rainTime`, `lightningTime`), when it was
//! last played (`LastPlayed`, in seconds, read as milliseconds) and the
//! seed (`RandomSeed`). The game rules are those the game lists
//! ([`cubit_registry::bedrock::game_rules`]), each read from the key
//! `level.dat` keeps it under, a rule of words from the number it is kept
//! as.
//!
//! A player ([`cubit_bedrock::players`]) is named by the key of their
//! record (`~local_player`, `player_server_<uuid>`), which stands where a
//! Java player's file does. Their values take the keys of
//! [`crate::player_data`]: where they stand, turned, the dimension
//! (`minecraft:overworld`, `minecraft:the_nether`, `minecraft:the_end`),
//! the game mode as stored (5 the world's default), health, food,
//! saturation, the experience level and its progress (each the float
//! Bedrock keeps among its attributes), air, the selected
//! slot, and the abilities Bedrock shares with Java. Items keep the slots
//! of a Java player: `0` to `35`, `head`, `chest`, `legs`, `feet` and
//! `offhand`, `0` to `26` in the ender chest (Bedrock's fifth armour slot,
//! a mount's, as `body`), each enchantment by its Java name.

use std::path::Path;

use cubit_bedrock::players::{ARMOR_SLOTS, Container as BedrockContainer, Player as BedrockPlayer};
use cubit_nbt::{Compound, Tag};

use crate::Result;
use crate::item_data::{ItemDetails, TextLine};
use crate::player_data::{Container, ItemStack, PlayerData, PlayerValue};
use crate::players::{Player, Players};
use crate::world_data::{DIFFICULTIES, Rule, Setting, Value, WorldData, data_error};

/// The file every value is kept in.
const LEVEL: &str = "level.dat";

fn open(folder: &Path) -> Result<cubit_bedrock::World> {
    cubit_bedrock::World::open(folder).map_err(|e| data_error(e.to_string()))
}

fn number(c: &Compound, key: &str) -> Option<f64> {
    match c.get(key)? {
        Tag::Float(f) => Some(f64::from(*f)),
        Tag::Double(d) => Some(*d),
        t => t.as_i64().map(|v| v as f64),
    }
}

/// A Bedrock world's settings and game rules, read only.
pub fn read_world_data(folder: &Path) -> Result<WorldData> {
    let world = open(folder)?;
    let root = world.level.nbt.tag.as_compound().ok_or_else(|| data_error("level.dat holds no compound"))?;
    let int = |k: &str| root.get_i64(k);
    let mut settings = Vec::new();
    let mut put = |key: &'static str, value: Option<Value>| {
        if let Some(value) = value {
            settings.push(Setting { key, value, file: LEVEL.to_owned() });
        }
    };
    put("name", root.get_str("LevelName").map(|s| Value::Text(s.to_owned())));
    put("game_mode", int("GameType").map(Value::Int));
    put("allow_commands", int("commandsEnabled").map(|v| Value::Bool(v != 0)));
    put(
        "difficulty",
        int("Difficulty")
            .and_then(|d| DIFFICULTIES.get(usize::try_from(d).ok()?))
            .map(|d| Value::Text((*d).to_owned())),
    );
    put("hardcore", int("IsHardcore").map(|v| Value::Bool(v != 0)));
    let spawn = world.spawn();
    put("spawn_x", int("SpawnX").map(Value::Int));
    put("spawn_y", spawn.map(|[_, y, _]| Value::Int(i64::from(y))).or_else(|| int("SpawnY").map(Value::Int)));
    put("spawn_z", int("SpawnZ").map(Value::Int));
    put("day_time", int("Time").map(Value::Int));
    put("game_time", int("currentTick").map(Value::Int));
    put("raining", number(root, "rainLevel").map(|v| Value::Bool(v > 0.0)));
    put("rain_time", int("rainTime").map(Value::Int));
    put("thundering", number(root, "lightningLevel").map(|v| Value::Bool(v > 0.0)));
    put("thunder_time", int("lightningTime").map(Value::Int));
    put("last_played", int("LastPlayed").map(|s| Value::Int(s.saturating_mul(1000))));
    put("seed", int("RandomSeed").map(Value::Int));
    let rules = cubit_registry::bedrock::game_rules()
        .iter()
        .map(|r| {
            let stored = r.key.and_then(|k| root.get(k));
            let value = match (r.info.kind, stored) {
                (cubit_registry::RuleKind::Bool, Some(t)) => t.as_i64().map(|v| Value::Bool(v != 0)),
                (cubit_registry::RuleKind::Int, Some(t)) => t.as_i64().map(Value::Int),
                (cubit_registry::RuleKind::Word, Some(t)) => t.as_i64().map(|n| {
                    Value::Text(
                        r.words
                            .iter()
                            .find(|(_, w)| *w == n)
                            .map_or_else(|| n.to_string(), |(w, _)| (*w).to_owned()),
                    )
                }),
                (_, None) => None,
            };
            let stored_here = value.is_some();
            Rule {
                id: r.info.id.to_owned(),
                value: value.unwrap_or_else(|| crate::world_data::default_value(&r.info)),
                stored: stored_here,
                info: Some(&r.info),
            }
        })
        .collect();
    Ok(WorldData {
        data_version: cubit_bedrock::JAVA_DOCUMENT_VERSION,
        settings,
        rules,
        rules_file: LEVEL.to_owned(),
        editable: false,
    })
}

fn dimension_name(id: i64) -> String {
    match id {
        1 => "minecraft:the_nether",
        2 => "minecraft:the_end",
        _ => "minecraft:overworld",
    }
    .to_owned()
}

/// A Bedrock world's players, the host first.
pub fn read_players(folder: &Path) -> Result<Players> {
    let world = open(folder)?;
    let found = world.players().map_err(|e| data_error(e.to_string()))?;
    Ok(Players {
        players: found
            .iter()
            .map(|p| Player {
                uuid: None,
                host: p.host,
                name: None,
                position: p.feet(),
                #[allow(clippy::cast_possible_truncation)] // The game keeps floats.
                rotation: p.rotation().map(|[a, b]| [a as f32, b as f32]),
                dimension: p.dimension().map(dimension_name),
                last_seen: None,
                file: p.key.clone(),
            })
            .collect(),
        unreadable: Vec::new(),
    })
}

/// One player of a Bedrock world, by the key of their record, read only.
pub fn read_player(folder: &Path, key: &str) -> Result<PlayerData> {
    let world = open(folder)?;
    let p = world
        .player(key)
        .map_err(|e| data_error(e.to_string()))?
        .ok_or_else(|| data_error(format!("{key} is no player of this world")))?;
    Ok(player_data(&p))
}

fn player_data(p: &BedrockPlayer) -> PlayerData {
    let c = p.compound();
    let mut values = Vec::new();
    let mut put = |key: &'static str, value: Option<Value>| {
        if let Some(value) = value {
            values.push(PlayerValue { key, value, editable: false });
        }
    };
    let feet = p.feet();
    for (i, key) in ["pos_x", "pos_y", "pos_z"].into_iter().enumerate() {
        put(key, feet.map(|f| Value::Float(f[i])));
    }
    let rotation = p.rotation();
    put("yaw", rotation.map(|r| Value::Float(r[0])));
    put("pitch", rotation.map(|r| Value::Float(r[1])));
    put("dimension", p.dimension().map(|d| Value::Text(dimension_name(d))));
    put("game_mode", p.game_mode().map(Value::Int));
    put("health", p.attribute("minecraft:health").map(Value::Float));
    put("food", p.attribute("minecraft:player.hunger").map(Value::Float));
    put("saturation", p.attribute("minecraft:player.saturation").map(Value::Float));
    put("xp_level", p.attribute("minecraft:player.level").map(Value::Float));
    put("xp_progress", p.attribute("minecraft:player.experience").map(Value::Float));
    put("air", c.and_then(|c| c.get_i64("Air")).map(Value::Int));
    put("selected_slot", c.and_then(|c| c.get_i64("SelectedInventorySlot")).map(Value::Int));
    let abilities = c.and_then(|c| c.get_compound("abilities"));
    let flag = |k: &str| abilities.and_then(|a| a.get_i64(k)).map(|v| Value::Bool(v != 0));
    put("may_fly", flag("mayfly"));
    put("flying", flag("flying"));
    put("instabuild", flag("instabuild"));
    put("invulnerable", flag("invulnerable"));
    put("may_build", flag("build"));
    put("walk_speed", abilities.and_then(|a| number(a, "walkSpeed")).map(Value::Float));
    put("fly_speed", abilities.and_then(|a| number(a, "flySpeed")).map(Value::Float));

    let items = p
        .items()
        .into_iter()
        .map(|i| {
            let (container, slot) = match i.container {
                BedrockContainer::Inventory => (Container::Inventory, i.slot.to_string()),
                BedrockContainer::EnderChest => (Container::EnderChest, i.slot.to_string()),
                BedrockContainer::Offhand => (Container::Inventory, "offhand".to_owned()),
                BedrockContainer::Armor => (
                    Container::Inventory,
                    usize::try_from(i.slot)
                        .ok()
                        .and_then(|s| ARMOR_SLOTS.get(s))
                        .map_or_else(|| i.slot.to_string(), |s| (*s).to_owned()),
                ),
            };
            let enchantments: Vec<(String, i32)> = i
                .enchantments
                .iter()
                .map(|(n, lvl)| {
                    let name = cubit_registry::bedrock::enchantment(*n).map_or_else(
                        || format!("bedrock:{n}"),
                        |e| cubit_registry::bedrock::java_enchantment(&e),
                    );
                    (name, i32::from(*lvl))
                })
                .collect();
            let mut extra = Vec::new();
            if i.custom_name.is_some() || !i.lore.is_empty() {
                extra.push("display".to_owned());
            }
            if !enchantments.is_empty() {
                extra.push("ench".to_owned());
            }
            ItemStack {
                container,
                slot,
                id: i.id,
                count: i.count,
                extra,
                details: ItemDetails {
                    // Bedrock draws a name and lore as given, not in italics.
                    name: i.custom_name.map(|t| TextLine {
                        text: t,
                        color: None,
                        bold: false,
                        italic: false,
                    }),
                    name_rich: false,
                    lore: i
                        .lore
                        .into_iter()
                        .map(|t| TextLine { text: t, color: None, bold: false, italic: false })
                        .collect(),
                    lore_rich: false,
                    enchantments,
                    damage: i.wear.and_then(|w| i32::try_from(w).ok()).filter(|w| *w != 0),
                    max_damage: None,
                    unbreakable: false,
                    other: Vec::new(),
                },
            }
        })
        .collect();
    let respawn = p.spawn().map(|([x, y, z], d)| crate::respawn::Respawn {
        pos: [x, y, z].map(|v| i32::try_from(v).unwrap_or(0)),
        dimension: dimension_name(d),
        yaw: 0.0,
        pitch: 0.0,
        forced: true,
    });
    PlayerData { file: p.key.clone(), values, items, equipment_compound: true, respawn, editable: false }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A server player as the Bedrock Dedicated Server stored one in `tools/gate/bedrock-players.mjs`.
    fn server_player() -> BedrockPlayer {
        let snbt = r#"{
            Armor: [{Count: 1b, Damage: 0s, Name: "minecraft:diamond_helmet", WasPickedUp: 0b, tag: {Damage: 30, ench: [{id: 0s, lvl: 2s}]}}, {}, {}, {Count: 1b, Damage: 0s, Name: "minecraft:iron_boots", WasPickedUp: 0b, tag: {Damage: 0}}, {}],
            Attributes: [{Base: 20.0f, DefaultMax: 20.0f, DefaultMin: 0.0f, Name: "minecraft:player.hunger"}, {Base: 5.0f, Current: 4.0f, DefaultMax: 20.0f, DefaultMin: 0.0f, Name: "minecraft:player.saturation"}, {Base: 0.0f, Current: 7.0f, DefaultMax: 24791.0f, DefaultMin: 0.0f, Name: "minecraft:player.level"}, {Base: 20.0f, Current: 15.0f, DefaultMax: 20.0f, DefaultMin: 0.0f, Name: "minecraft:health"}],
            DimensionId: 1,
            EnderChestInventory: [{Count: 9b, Damage: 0s, Name: "minecraft:emerald", Slot: 3b, WasPickedUp: 0b}, {Count: 0b, Damage: 0s, Name: "", Slot: 26b, WasPickedUp: 0b}],
            Inventory: [{Count: 1b, Damage: 0s, Name: "minecraft:diamond_sword", Slot: 0b, WasPickedUp: 0b, tag: {Damage: 100, display: {Lore: ["First line", "Zweite Zeile"], Name: "Cubit Blade"}, ench: [{id: 9s, lvl: 4s}, {id: 17s, lvl: 2s}]}}, {Count: 0b, Damage: 0s, Name: "", Slot: 1b, WasPickedUp: 0b}],
            Offhand: [{Count: 1b, Damage: 0s, Name: "minecraft:shield", WasPickedUp: 0b, tag: {Damage: 0}}],
            PlayerGameMode: 0,
            Pos: [4.791894f, 102.62001f, 4.791894f],
            Rotation: [29.99266f, 7.130203f],
            SelectedInventorySlot: 5,
            SpawnDimension: 0, SpawnX: 10, SpawnY: 80, SpawnZ: 10,
            UniqueID: -4294967295L,
            abilities: {build: 1b, flySpeed: 0.05f, flying: 0b, instabuild: 0b, invulnerable: 0b, mayfly: 0b, walkSpeed: 0.1f},
            identifier: "minecraft:player"
        }"#;
        let tag = cubit_nbt::snbt::parse(snbt).unwrap();
        BedrockPlayer {
            key: "player_server_c2a088c0-3375-4e75-ab1d-4f6bec26491d".to_owned(),
            host: false,
            accounts: vec!["d2cf6148-10b6-3985-b812-83049b7139c7".to_owned()],
            nbt: cubit_nbt::NamedTag::new(tag),
        }
    }

    #[test]
    fn a_bedrock_player_reads_as_the_page_shows_a_player() {
        let d = player_data(&server_player());
        assert!(!d.editable && d.values.iter().all(|v| !v.editable), "read only");
        let v = |k: &str| d.value(k).cloned();
        assert_eq!(v("pos_y"), Some(Value::Float(101.0)), "standing at its eyes less 1.62001");
        assert_eq!(v("dimension"), Some(Value::Text("minecraft:the_nether".to_owned())));
        assert_eq!(v("game_mode"), Some(Value::Int(0)));
        assert_eq!(v("health"), Some(Value::Float(15.0)), "Current over Base");
        assert_eq!(v("food"), Some(Value::Float(20.0)), "Base without a Current");
        assert_eq!(v("xp_level"), Some(Value::Float(7.0)));
        assert_eq!(v("selected_slot"), Some(Value::Int(5)));
        assert_eq!(v("may_build"), Some(Value::Bool(true)));
        let item = |c: Container, s: &str| d.items.iter().find(|i| i.container == c && i.slot == s).unwrap();
        let sword = item(Container::Inventory, "0");
        assert_eq!(sword.details.name.as_ref().map(|n| n.text.as_str()), Some("Cubit Blade"));
        assert_eq!(
            sword.details.lore.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(),
            ["First line", "Zweite Zeile"]
        );
        assert_eq!(
            sword.details.enchantments,
            [("minecraft:sharpness".to_owned(), 4), ("minecraft:unbreaking".to_owned(), 2)],
            "by number, as Java names them"
        );
        assert_eq!(sword.details.damage, Some(100));
        assert_eq!(
            item(Container::Inventory, "head").details.enchantments,
            [("minecraft:protection".to_owned(), 2)]
        );
        assert_eq!(item(Container::Inventory, "feet").id, "minecraft:iron_boots");
        assert_eq!(item(Container::Inventory, "offhand").id, "minecraft:shield");
        assert_eq!(item(Container::EnderChest, "3").count, 9);
        assert_eq!(d.items.len(), 5, "empty slots left out");
        let respawn = d.respawn.unwrap();
        assert_eq!((respawn.pos, respawn.dimension.as_str()), ([10, 80, 10], "minecraft:overworld"));
    }
}
