//! A Bedrock world's data as the World data page shows a Java world's: its
//! settings and game rules from `level.dat`, and its players, to show and
//! change.
//!
//! The settings take the keys of [`crate::world_data`] where Bedrock keeps
//! the same thing: the name (`LevelName`, and `levelname.txt`, which the
//! game's world list shows), the game mode (`GameType`: 0 survival, 1
//! creative, 2 adventure, 6 spectator, as stored), whether commands are
//! allowed (`commandsEnabled`), the difficulty (`Difficulty`, 0 to 3),
//! hardcore (`IsHardcore`, shown only), the spawn (`SpawnX`, `SpawnY`,
//! `SpawnZ`; a y of 32767, the game's "on the ground", read as the ground
//! the spawn's chunk stores), the time of day (`Time`) and the game's time
//! (`currentTick`, shown only), rain and thunder (`rainLevel` and
//! `lightningLevel` above 0, written as 1 and 0) and their timers
//! (`rainTime`, `lightningTime`), when it was last played (`LastPlayed`,
//! in seconds, read as milliseconds; shown only) and the seed
//! (`RandomSeed`, shown only). The game rules are those the game lists
//! ([`cubit_registry::bedrock::game_rules`]), each kept under its key of
//! `level.dat`, a rule of words as the number it is kept as; one the world
//! does not keep yet is written as the game writes it, a byte for a switch
//! and an int for a number or a word.
//!
//! A player ([`cubit_bedrock::players`]) is named by the key of their
//! record (`~local_player`, `player_server_<uuid>`), which stands where a
//! Java player's file does. Their values take the keys of
//! [`crate::player_data`] ([`FIELDS`]): where they stand (written as `Pos`
//! the height of their eyes higher, as the game keeps it), turned, the
//! dimension (shown only), the game mode as stored (5 the world's default),
//! health, food, saturation, the experience level and its progress (each
//! the `Current` of its attribute, which the game reads over its `Base`;
//! the level and progress also as `PlayerLevel` and `PlayerLevelProgress`,
//! which the game keeps beside them), air (shown only: the game tells no
//! player's air), the selected slot, and the
//! abilities Bedrock shares with Java (shown only: the game cannot be asked
//! whether it keeps a change to them).
//!
//! Items keep the slots of a Java player: `0` to `35`, `head`, `chest`,
//! `legs`, `feet` and `offhand`, `0` to `26` in the ender chest (Bedrock's
//! fifth armour slot, a mount's, as `body`). An item is shown as the Java
//! item it is ([`cubit_registry::bedrock::item`]: a red bed, not a bed of
//! colour 14), one Java has not by its Bedrock id, each enchantment by its
//! Java name. A stack Cubit puts in a slot is a new one as the game stores
//! it ([`cubit_registry::bedrock::Item::stack`]), and an emptied slot is
//! kept as the game keeps one. Of a stack's extra data Cubit changes its
//! name and lore (plain text: Bedrock keeps no style with them), its
//! enchantments (`tag.ench`, by number) and its wear (`tag.Damage`), and
//! keeps the rest; Bedrock keeps no unbreakable flag Cubit sets.
//!
//! [`save`] writes edits while the game does not have the world open,
//! after a backup: `level.dat` replaced whole, the players in one write
//! batch of the database.

use std::collections::BTreeMap;
use std::path::Path;

use cubit_bedrock::players::{
    ARMOR_SLOTS, Container as BedrockContainer, PLAYER_EYES, Player as BedrockPlayer, put_sorted,
};
use cubit_nbt::{Compound, List, Tag};
use cubit_registry::bedrock as table;

use crate::Result;
use crate::item_data::{DetailsEdit, ItemDetails, TextLine};
use crate::player_data::{Container, ItemStack, PlayerData, PlayerValue};
use crate::players::{Player, Players};
use crate::world_data::{DIFFICULTIES, DataEdit, Rule, Setting, Value, WorldData, data_error};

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

// ----- Settings and game rules

/// How a setting is kept in `level.dat`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Text,
    Int,
    /// 0 or 1.
    Flag,
    /// 0 to 3, read as its name.
    Difficulty,
    /// A float above 0 while it lasts (`rainLevel`, `lightningLevel`).
    Weather,
    /// Seconds, read as milliseconds.
    Seconds,
}

/// The settings Cubit reads and writes: the page's key, the key of
/// `level.dat`, how it is kept, and whether it can be changed.
const SETTINGS: &[(&str, &str, Kind, bool)] = &[
    ("name", "LevelName", Kind::Text, true),
    ("game_mode", "GameType", Kind::Int, true),
    ("allow_commands", "commandsEnabled", Kind::Flag, true),
    ("difficulty", "Difficulty", Kind::Difficulty, true),
    ("hardcore", "IsHardcore", Kind::Flag, false),
    ("spawn_x", "SpawnX", Kind::Int, true),
    ("spawn_y", "SpawnY", Kind::Int, true),
    ("spawn_z", "SpawnZ", Kind::Int, true),
    ("day_time", "Time", Kind::Int, true),
    ("game_time", "currentTick", Kind::Int, false),
    ("raining", "rainLevel", Kind::Weather, true),
    ("rain_time", "rainTime", Kind::Int, true),
    ("thundering", "lightningLevel", Kind::Weather, true),
    ("thunder_time", "lightningTime", Kind::Int, true),
    ("last_played", "LastPlayed", Kind::Seconds, false),
    ("seed", "RandomSeed", Kind::Int, false),
];

/// The game modes a Bedrock world is given by default: survival, creative,
/// adventure and spectator.
const WORLD_GAME_MODES: [i64; 4] = [0, 1, 2, 6];
/// The game modes of a Bedrock player: those, and 5, the world's default.
const PLAYER_GAME_MODES: [i64; 5] = [0, 1, 2, 5, 6];

/// Whether the page may change a Bedrock world's setting.
pub fn setting_editable(key: &str) -> bool {
    SETTINGS.iter().any(|(k, _, _, editable)| *k == key && *editable)
}

/// A Bedrock world's settings and game rules.
pub fn read_world_data(folder: &Path) -> Result<WorldData> {
    let world = open(folder)?;
    let root = world.level.nbt.tag.as_compound().ok_or_else(|| data_error("level.dat holds no compound"))?;
    let spawn = world.spawn();
    let mut settings = Vec::new();
    for (key, stored, kind, _) in SETTINGS {
        let value = if *key == "spawn_y" {
            spawn.map(|[_, y, _]| Value::Int(i64::from(y))).or_else(|| root.get_i64(stored).map(Value::Int))
        } else {
            read_setting(root, stored, *kind)
        };
        if let Some(value) = value {
            settings.push(Setting { key, value, file: LEVEL.to_owned() });
        }
    }
    let rules = table::game_rules()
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
        editable: true,
    })
}

fn read_setting(root: &Compound, stored: &str, kind: Kind) -> Option<Value> {
    Some(match kind {
        Kind::Text => Value::Text(root.get_str(stored)?.to_owned()),
        Kind::Int => Value::Int(root.get_i64(stored)?),
        Kind::Flag => Value::Bool(root.get_i64(stored)? != 0),
        Kind::Difficulty => {
            Value::Text((*DIFFICULTIES.get(usize::try_from(root.get_i64(stored)?).ok()?)?).to_owned())
        }
        Kind::Weather => Value::Bool(number(root, stored)? > 0.0),
        Kind::Seconds => Value::Int(root.get_i64(stored)?.saturating_mul(1000)),
    })
}

/// `n` in a number tag of the kind `like` is, if it fits.
fn number_like(like: &Tag, n: i64) -> Option<Tag> {
    Some(match like {
        Tag::Byte(_) => Tag::Byte(i8::try_from(n).ok()?),
        Tag::Short(_) => Tag::Short(i16::try_from(n).ok()?),
        Tag::Int(_) => Tag::Int(i32::try_from(n).ok()?),
        Tag::Long(_) => Tag::Long(n),
        _ => return None,
    })
}

fn int_of(value: &Value, what: &str) -> Result<i64> {
    match value {
        Value::Int(n) => Ok(*n),
        Value::Bool(b) => Ok(i64::from(*b)),
        other => Err(data_error(format!("{what} takes a whole number, not {other:?}"))),
    }
}

/// Sets a setting in `level.dat`'s root, in the kind it is kept as.
fn set_setting(root: &mut Compound, key: &str, value: &Value) -> Result<()> {
    let (name, stored, kind, editable) = SETTINGS
        .iter()
        .find(|(k, ..)| *k == key)
        .ok_or_else(|| data_error(format!("{key} is not a setting Cubit knows")))?;
    if !editable {
        return Err(data_error(format!("{name} is shown, not changed")));
    }
    let tag = root.get(stored).ok_or_else(|| data_error(format!("this world keeps no {name}")))?;
    let bad = || data_error(format!("{name} cannot be set to {value:?}"));
    let new = match kind {
        Kind::Text => {
            let Value::Text(t) = value else { return Err(bad()) };
            if t.trim().is_empty() {
                return Err(data_error("a world needs a name"));
            }
            Tag::String(t.as_str().into())
        }
        Kind::Int | Kind::Flag => {
            let n = int_of(value, name)?;
            if key == "game_mode" && !WORLD_GAME_MODES.contains(&n) {
                return Err(data_error(format!(
                    "a Bedrock world's game mode is 0, 1, 2 or 6 (spectator), not {n}"
                )));
            }
            number_like(tag, n).ok_or_else(bad)?
        }
        Kind::Difficulty => {
            let Value::Text(t) = value else { return Err(bad()) };
            let n = DIFFICULTIES.iter().position(|d| d == t).ok_or_else(bad)?;
            number_like(tag, i64::try_from(n).unwrap_or(0)).ok_or_else(bad)?
        }
        Kind::Weather => {
            let Value::Bool(on) = value else { return Err(bad()) };
            // Full rain or none, as the game keeps it once rain has come on.
            match tag {
                Tag::Double(_) => Tag::Double(if *on { 1.0 } else { 0.0 }),
                _ => Tag::Float(if *on { 1.0 } else { 0.0 }),
            }
        }
        Kind::Seconds => return Err(bad()),
    };
    root.insert(*stored, new);
    Ok(())
}

/// Sets a game rule in `level.dat`'s root: in the kind it is kept as, or,
/// for one not kept yet, as the game writes it.
fn set_rule(root: &mut Compound, id: &str, value: &Value) -> Result<()> {
    let rule = table::game_rules().iter().find(|r| r.info.id == id).ok_or_else(|| {
        data_error(format!("{id} is not a game rule of Bedrock {}", table::BEDROCK_VERSION))
    })?;
    let key = rule.key.ok_or_else(|| data_error(format!("the game keeps {id} nowhere in level.dat")))?;
    let n = match (rule.info.kind, value) {
        (cubit_registry::RuleKind::Bool, Value::Bool(b)) => i64::from(*b),
        (cubit_registry::RuleKind::Int, Value::Int(n)) => *n,
        (cubit_registry::RuleKind::Word, Value::Text(w)) => rule
            .words
            .iter()
            .find(|(name, _)| *name == w.as_str())
            .map(|(_, n)| *n)
            .ok_or_else(|| data_error(format!("{id} is one of {:?}, not {w}", rule.words)))?,
        (_, v) => return Err(data_error(format!("{id} cannot be set to {v:?}"))),
    };
    let tag = match root.get(key) {
        Some(like) => number_like(like, n)
            .ok_or_else(|| data_error(format!("{n} does not fit {id} as the world keeps it")))?,
        // As the game writes them: a switch as a byte, a number or a word's number as an int.
        None if rule.info.kind == cubit_registry::RuleKind::Bool => Tag::Byte(i8::from(n != 0)),
        None => Tag::Int(i32::try_from(n).map_err(|_| data_error(format!("{n} is too large for {id}")))?),
    };
    put_sorted(root, key, tag);
    Ok(())
}

// ----- Players

/// How a player's value is kept in their record.
#[derive(Clone, Copy, Debug)]
enum Kept {
    /// An element of `Pos`, y at their eyes.
    Pos(usize),
    Rotation(usize),
    Dimension,
    /// A number at the top of the record, such as `SelectedInventorySlot`.
    Top(&'static str),
    /// The `Current` of an attribute (read over its `Base`), and the number
    /// at the top of the record the game keeps beside it.
    Attribute(&'static str, Option<&'static str>),
    /// One of `abilities`.
    Ability(&'static str),
}

/// A player's value: the page's key, where it is kept, whether Cubit
/// changes it, and the range a number must be in (`None`: the attribute's
/// own `DefaultMin` to `DefaultMax`, or none).
struct Field {
    key: &'static str,
    kept: Kept,
    editable: bool,
    range: Option<(f64, f64)>,
}

const fn field(key: &'static str, kept: Kept, range: Option<(f64, f64)>) -> Field {
    Field { key, kept, editable: true, range }
}

const fn shown(key: &'static str, kept: Kept) -> Field {
    Field { key, kept, editable: false, range: None }
}

/// As far as the game lets an entity go.
const HORIZONTAL: Option<(f64, f64)> = Some((-30_000_000.0, 30_000_000.0));
const VERTICAL: Option<(f64, f64)> = Some((-20_000_000.0, 20_000_000.0));

/// The values Cubit reads and writes, in the order the page shows them.
const FIELDS: &[Field] = &[
    field("pos_x", Kept::Pos(0), HORIZONTAL),
    field("pos_y", Kept::Pos(1), VERTICAL),
    field("pos_z", Kept::Pos(2), HORIZONTAL),
    field("yaw", Kept::Rotation(0), Some((-360.0, 360.0))),
    field("pitch", Kept::Rotation(1), Some((-90.0, 90.0))),
    shown("dimension", Kept::Dimension),
    field("game_mode", Kept::Top("PlayerGameMode"), None),
    field("health", Kept::Attribute("minecraft:health", None), None),
    field("food", Kept::Attribute("minecraft:player.hunger", None), None),
    field("saturation", Kept::Attribute("minecraft:player.saturation", None), None),
    field("xp_level", Kept::Attribute("minecraft:player.level", Some("PlayerLevel")), None),
    // Below 1: at 1 the game moves the player to the next level.
    field(
        "xp_progress",
        Kept::Attribute("minecraft:player.experience", Some("PlayerLevelProgress")),
        Some((0.0, 0.999_999)),
    ),
    // Shown only: the game tells no player's air, and saves a player who breathes with full air.
    shown("air", Kept::Top("Air")),
    field("selected_slot", Kept::Top("SelectedInventorySlot"), Some((0.0, 8.0))),
    shown("may_fly", Kept::Ability("mayfly")),
    shown("flying", Kept::Ability("flying")),
    shown("instabuild", Kept::Ability("instabuild")),
    shown("invulnerable", Kept::Ability("invulnerable")),
    shown("may_build", Kept::Ability("build")),
    shown("walk_speed", Kept::Ability("walkSpeed")),
    shown("fly_speed", Kept::Ability("flySpeed")),
];

pub(crate) fn dimension_name(id: i64) -> String {
    match id {
        1 => "minecraft:the_nether",
        2 => "minecraft:the_end",
        _ => "minecraft:overworld",
    }
    .to_owned()
}

fn dimension_number(name: &str) -> Option<i64> {
    match name {
        "minecraft:overworld" => Some(0),
        "minecraft:the_nether" => Some(1),
        "minecraft:the_end" => Some(2),
        _ => None,
    }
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

/// One player of a Bedrock world, by the key of their record.
pub fn read_player(folder: &Path, key: &str) -> Result<PlayerData> {
    let world = open(folder)?;
    Ok(player_data(&player(&world, key)?))
}

fn player(world: &cubit_bedrock::World, key: &str) -> Result<BedrockPlayer> {
    world
        .player(key)
        .map_err(|e| data_error(e.to_string()))?
        .ok_or_else(|| data_error(format!("{key} is no player of this world")))
}

fn attribute_entry<'c>(c: &'c Compound, name: &str) -> Option<&'c Compound> {
    c.get_list("Attributes")?.iter().filter_map(Tag::as_compound).find(|a| a.get_str("Name") == Some(name))
}

fn read_value(p: &BedrockPlayer, kept: Kept) -> Option<Value> {
    let c = p.compound()?;
    Some(match kept {
        Kept::Pos(i) => Value::Float(p.feet()?[i]),
        Kept::Rotation(i) => Value::Float(p.rotation()?[i]),
        Kept::Dimension => Value::Text(dimension_name(p.dimension()?)),
        Kept::Top(k) => Value::Int(c.get_i64(k)?),
        Kept::Attribute(name, _) => Value::Float(p.attribute(name)?),
        Kept::Ability(k) => {
            let a = c.get_compound("abilities")?;
            match a.get(k)? {
                Tag::Float(f) => Value::Float(f64::from(*f)),
                t => Value::Bool(t.as_i64()? != 0),
            }
        }
    })
}

fn player_data(p: &BedrockPlayer) -> PlayerData {
    let values = FIELDS
        .iter()
        .filter_map(|f| Some(PlayerValue { key: f.key, value: read_value(p, f.kept)?, editable: f.editable }))
        .collect();
    let items = p
        .items()
        .into_iter()
        .map(|i| {
            let (container, slot) = page_slot(i.container, i.slot);
            let (id, count, extra, details) = shown_stack(i.stack);
            ItemStack { container, slot, id, count, extra, details }
        })
        .collect();
    let respawn = p.spawn().map(|([x, y, z], d)| crate::respawn::Respawn {
        pos: [x, y, z].map(|v| i32::try_from(v).unwrap_or(0)),
        dimension: dimension_name(d),
        yaw: 0.0,
        pitch: 0.0,
        forced: true,
    });
    PlayerData { file: p.key.clone(), values, items, equipment_compound: true, respawn, editable: true }
}

/// A Bedrock stack as the pages show one: the Java item it is
/// ([`table::item`]: a red bed, not a bed of colour 14), one Java has not by
/// its Bedrock id; its count; the keys of its extra data; its name, lore,
/// enchantments (by their Java names) and wear.
pub(crate) fn shown_stack(i: cubit_bedrock::players::Stack) -> (String, i64, Vec<String>, ItemDetails) {
    let enchantments: Vec<(String, i32)> = i
        .enchantments
        .iter()
        .map(|(n, lvl)| {
            let name = table::enchantment(*n)
                .map_or_else(|| format!("bedrock:{n}"), |e| table::java_enchantment(&e));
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
    let known = table::item(&i.id, i.variant);
    (
        known.map_or_else(|| i.id.clone(), |k| k.shown_id().to_owned()),
        i.count,
        extra,
        ItemDetails {
            // Bedrock draws a name and lore as given, not in italics.
            name: i.custom_name.map(|t| TextLine { text: t, color: None, bold: false, italic: false }),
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
            other: i.other,
        },
    )
}

/// The page's container and slot of a Bedrock slot.
fn page_slot(container: BedrockContainer, slot: i64) -> (Container, String) {
    match container {
        BedrockContainer::Inventory => (Container::Inventory, slot.to_string()),
        BedrockContainer::EnderChest => (Container::EnderChest, slot.to_string()),
        BedrockContainer::Offhand => (Container::Inventory, "offhand".to_owned()),
        BedrockContainer::Armor => (
            Container::Inventory,
            usize::try_from(slot)
                .ok()
                .and_then(|s| ARMOR_SLOTS.get(s))
                .map_or_else(|| slot.to_string(), |s| (*s).to_owned()),
        ),
    }
}

/// The Bedrock slot of a page's container and slot.
fn bedrock_slot(container: Container, slot: &str) -> Result<(BedrockContainer, u8)> {
    let bad = || data_error(format!("{slot} is not a slot of the {}", container.name()));
    if container == Container::Inventory {
        if slot == "offhand" {
            return Ok((BedrockContainer::Offhand, 0));
        }
        if let Some(i) = ARMOR_SLOTS.iter().position(|s| *s == slot) {
            return Ok((BedrockContainer::Armor, u8::try_from(i).map_err(|_| bad())?));
        }
    }
    let (c, size) = match container {
        Container::Inventory => (BedrockContainer::Inventory, 36),
        Container::EnderChest => (BedrockContainer::EnderChest, 27),
    };
    let n: u8 = slot.parse().map_err(|_| bad())?;
    if n < size { Ok((c, n)) } else { Err(bad()) }
}

fn check_range(key: &str, n: f64, range: (f64, f64)) -> Result<()> {
    let (lo, hi) = range;
    if !n.is_finite() || n < lo || n > hi {
        return Err(data_error(format!("{key} must be from {lo} to {hi}")));
    }
    Ok(())
}

/// A whole number kept as a float, checked whole before: within i64 for the values a player keeps.
#[allow(clippy::cast_possible_truncation)]
fn whole_number(n: f64) -> i64 {
    n as i64
}

fn as_number(key: &str, value: &Value) -> Result<f64> {
    match value {
        Value::Int(n) => Ok(*n as f64),
        Value::Float(f) => Ok(*f),
        _ => Err(data_error(format!("{key} takes a number"))),
    }
}

/// A list's element `i`, set to the float `v` in the kind it is kept as.
fn set_element(c: &mut Compound, list: &str, i: usize, v: f64) -> Result<()> {
    let gone = || data_error(format!("this player has no {list}"));
    let Some(Tag::List(l)) = c.get_mut(list) else { return Err(gone()) };
    let mut item = l.get_mut(i).ok_or_else(gone)?;
    let next = match item.get() {
        Tag::Double(_) => Tag::Double(v),
        #[allow(clippy::cast_possible_truncation)] // The game's float.
        _ => Tag::Float(v as f32),
    };
    item.set(next).map_err(|e| data_error(e.to_string()))?;
    Ok(())
}

/// Sets one of a player's values, in the kind it is kept as.
pub(crate) fn set_value(p: &mut BedrockPlayer, key: &str, value: &Value) -> Result<()> {
    let f = FIELDS
        .iter()
        .find(|f| f.key == key)
        .ok_or_else(|| data_error(format!("{key} is not a player value Cubit knows")))?;
    if !f.editable {
        return Err(data_error(format!("{key} is shown, not changed")));
    }
    let n = as_number(key, value)?;
    if let Some(range) = f.range {
        check_range(key, n, range)?;
    }
    let c = p.compound_mut().ok_or_else(|| data_error("the player's record is not a compound"))?;
    match f.kept {
        Kept::Pos(i) => {
            // Kept at the eyes, added in the game's float as the game adds it.
            #[allow(clippy::cast_possible_truncation)]
            let stored = if i == 1 { f64::from(n as f32 + PLAYER_EYES) } else { n };
            set_element(c, "Pos", i, stored)
        }
        Kept::Rotation(i) => set_element(c, "Rotation", i, n),
        Kept::Top(k) => {
            let whole = int_of(value, key)?;
            if k == "PlayerGameMode" && !PLAYER_GAME_MODES.contains(&whole) {
                return Err(data_error(format!(
                    "a Bedrock player's game mode is 0, 1, 2, 5 (the world's) or 6 (spectator), not {whole}"
                )));
            }
            let like = c.get(k).ok_or_else(|| data_error(format!("this player has no {key}")))?;
            let tag =
                number_like(like, whole).ok_or_else(|| data_error(format!("{whole} does not fit {key}")))?;
            c.insert(k, tag);
            Ok(())
        }
        Kept::Attribute(name, beside) => {
            let entry =
                attribute_entry(c, name).ok_or_else(|| data_error(format!("this player has no {key}")))?;
            if f.range.is_none() {
                let lo = number(entry, "DefaultMin").unwrap_or(0.0);
                let hi = number(entry, "DefaultMax").unwrap_or(f64::MAX);
                check_range(key, n, (lo, hi))?;
            }
            if beside == Some("PlayerLevel") && n.fract() != 0.0 {
                return Err(data_error("the experience level is a whole number"));
            }
            let Some(Tag::List(list)) = c.get_mut("Attributes") else {
                return Err(data_error("no attributes"));
            };
            let i = list
                .iter()
                .position(|a| a.as_compound().and_then(|a| a.get_str("Name")) == Some(name))
                .ok_or_else(|| data_error(format!("this player has no {key}")))?;
            let mut item = list.get_mut(i).ok_or_else(|| data_error("the attribute went away"))?;
            let a = item.as_compound_mut().ok_or_else(|| data_error("an attribute is not a compound"))?;
            #[allow(clippy::cast_possible_truncation)] // Attributes are the game's floats.
            put_sorted(a, "Current", Tag::Float(n as f32));
            match beside {
                Some(top) if c.contains_key(top) => {
                    let next = match c.get(top) {
                        #[allow(clippy::cast_possible_truncation)]
                        Some(Tag::Float(_)) => Tag::Float(n as f32),
                        Some(like) => {
                            number_like(like, whole_number(n)).ok_or_else(|| data_error("out of range"))?
                        }
                        None => unreachable!("checked above"),
                    };
                    c.insert(top, next);
                }
                _ => {}
            }
            Ok(())
        }
        Kept::Dimension | Kept::Ability(_) => Err(data_error(format!("{key} is shown, not changed"))),
    }
}

/// Puts a new stack of `count` of the item the page names `id` into a slot.
fn set_item(p: &mut BedrockPlayer, container: Container, slot: &str, id: &str, count: u8) -> Result<()> {
    let stack = new_stack(id, count)?;
    let (c, n) = bedrock_slot(container, slot)?;
    p.put_stack(c, n, Some(stack)).map_err(|e| data_error(e.to_string()))
}

/// A new stack of `count` of the item the pages name `id`, as the game
/// stores a fresh one ([`table::Item::stack`]), without a slot.
pub(crate) fn new_stack(id: &str, count: u8) -> Result<Compound> {
    let item = table::item_of_shown(id)
        .ok_or_else(|| data_error(format!("Bedrock {} has no {id}", table::BEDROCK_VERSION)))?;
    check_count(id, count, item.max_stack)?;
    let mut stack = match cubit_nbt::snbt::parse(item.stack) {
        Ok(Tag::Compound(s)) => s,
        _ => return Err(data_error(format!("the table's stack of {id} does not read"))),
    };
    put_sorted(
        &mut stack,
        "Count",
        Tag::Byte(i8::try_from(count).map_err(|_| data_error("a count beyond a byte"))?),
    );
    Ok(stack)
}

fn check_count(id: &str, count: u8, most: u8) -> Result<()> {
    if count == 0 || count > most {
        return Err(data_error(format!("a stack of {id} holds 1 to {most}, not {count}")));
    }
    Ok(())
}

/// The stack in a slot, to change; an empty slot is an error, so a stale
/// page cannot change what the game has put there since.
fn stack_mut<'p>(p: &'p mut BedrockPlayer, container: Container, slot: &str) -> Result<&'p mut Compound> {
    let (c, n) = bedrock_slot(container, slot)?;
    let gone = || data_error(format!("the {} slot {slot} is empty", container.name()));
    p.stack(c, n).ok_or_else(gone)?;
    let record = p.compound_mut().ok_or_else(gone)?;
    let Some(Tag::List(list)) = record.get_mut(c.list()) else { return Err(gone()) };
    let index = if c.numbered() {
        list.iter().position(|t| t.as_compound().and_then(|s| s.get_i64("Slot")) == Some(i64::from(n)))
    } else {
        Some(usize::from(n))
    }
    .ok_or_else(gone)?;
    let entry = list.get_mut(index).ok_or_else(gone)?;
    match entry.into_inner() {
        Some(cubit_nbt::Inner::Compound(s)) => Ok(s),
        _ => Err(gone()),
    }
}

/// What the table knows of the item a stack holds.
fn item_of_stack(stack: &Compound) -> Option<&'static table::Item> {
    table::item(stack.get_str("Name").unwrap_or(""), stack.get_i64("Damage").unwrap_or(0))
}

fn set_count(p: &mut BedrockPlayer, container: Container, slot: &str, count: u8) -> Result<()> {
    set_stack_count(stack_mut(p, container, slot)?, count)
}

/// How many a stack holds, at most the item's stack size.
pub(crate) fn set_stack_count(stack: &mut Compound, count: u8) -> Result<()> {
    let item = item_of_stack(stack);
    let id = stack.get_str("Name").unwrap_or("").to_owned();
    let item = item.ok_or_else(|| data_error(format!("Cubit does not know how many {id} make a stack")))?;
    check_count(item.shown_id(), count, item.max_stack)?;
    stack.insert("Count", Tag::Byte(i8::try_from(count).map_err(|_| data_error("a count beyond a byte"))?));
    Ok(())
}

/// The compound at `key` of `parent`, made where missing.
fn compound_at<'c>(parent: &'c mut Compound, key: &str) -> Result<&'c mut Compound> {
    if !parent.contains_key(key) {
        put_sorted(parent, key, Tag::Compound(Compound::new()));
    }
    match parent.get_mut(key) {
        Some(Tag::Compound(c)) => Ok(c),
        _ => Err(data_error(format!("the stack's {key} is not a compound"))),
    }
}

fn drop_if_empty(parent: &mut Compound, key: &str) {
    if parent.get_compound(key).is_some_and(Compound::is_empty) {
        parent.remove(key);
    }
}

/// Plain text as Bedrock keeps a name or a lore line: one line, no style.
pub(crate) fn plain(line: &TextLine, what: &str) -> Result<String> {
    if line.color.is_some() || line.bold {
        return Err(data_error(format!("{what}: Bedrock keeps text without colour or bold")));
    }
    if line.text.chars().any(|c| c == '\n' || c == '\r') {
        return Err(data_error(format!("{what} is one line")));
    }
    Ok(line.text.clone())
}

fn set_details(p: &mut BedrockPlayer, container: Container, slot: &str, edit: &DetailsEdit) -> Result<()> {
    set_stack_details(stack_mut(p, container, slot)?, edit)
}

/// Changes a stack's name, lore, enchantments or wear, keeping the rest.
pub(crate) fn set_stack_details(stack: &mut Compound, edit: &DetailsEdit) -> Result<()> {
    if edit.is_empty() {
        return Err(data_error("the item change changes nothing"));
    }
    if edit.unbreakable.is_some() {
        return Err(data_error("Bedrock keeps no unbreakable flag Cubit sets"));
    }
    let item = item_of_stack(stack);
    let id = item.map_or_else(|| stack.get_str("Name").unwrap_or("").to_owned(), |i| i.shown_id().to_owned());
    let enchantments = match &edit.enchantments {
        Some(list) => {
            let mut out: Vec<(i16, u8)> = Vec::new();
            for (java, level) in list {
                let e = table::enchantment_of_java(java)
                    .ok_or_else(|| data_error(format!("Bedrock {} has no {java}", table::BEDROCK_VERSION)))?;
                if *level == 0 {
                    return Err(data_error(format!("{java} takes a level from 1 to 255")));
                }
                if out.iter().any(|(n, _)| *n == e.number) {
                    return Err(data_error(format!("{java} is listed twice")));
                }
                out.push((e.number, *level));
            }
            Some(out)
        }
        None => None,
    };
    if let Some(damage) = edit.damage {
        let max = item.map_or(0, |i| i.max_damage);
        if max == 0 {
            return Err(data_error(format!("{id} does not wear, so it takes no damage")));
        }
        if damage > u32::from(max) {
            return Err(data_error(format!("{id} takes damage from 0 to {max}, not {damage}")));
        }
    }
    let name = match &edit.name {
        Some(Some(line)) => Some(Some(plain(line, "the name")?).filter(|t| !t.is_empty())),
        Some(None) => Some(None),
        None => None,
    };
    let lore = match &edit.lore {
        Some(lines) => Some(
            lines
                .iter()
                .enumerate()
                .map(|(i, l)| plain(l, &format!("lore line {}", i + 1)))
                .collect::<Result<Vec<_>>>()?,
        ),
        None => None,
    };
    let tag = compound_at(stack, "tag")?;
    if name.is_some() || lore.is_some() {
        let display = compound_at(tag, "display")?;
        match name {
            Some(Some(text)) => put_sorted(display, "Name", Tag::String(text.as_str().into())),
            Some(None) => {
                display.remove("Name");
            }
            None => {}
        }
        match lore {
            Some(lines) if !lines.is_empty() => {
                let items = lines.iter().map(|l| Tag::String(l.as_str().into())).collect();
                put_sorted(
                    display,
                    "Lore",
                    Tag::List(List::from_items(items).map_err(|e| data_error(e.to_string()))?),
                );
            }
            Some(_) => {
                display.remove("Lore");
            }
            None => {}
        }
        drop_if_empty(tag, "display");
    }
    if let Some(list) = enchantments {
        if list.is_empty() {
            tag.remove("ench");
        } else {
            let items = list
                .iter()
                .map(|(n, level)| {
                    let mut e = Compound::new();
                    e.insert("id", Tag::Short(*n));
                    e.insert("lvl", Tag::Short(i16::from(*level)));
                    Tag::Compound(e)
                })
                .collect();
            put_sorted(
                tag,
                "ench",
                Tag::List(List::from_items(items).map_err(|e| data_error(e.to_string()))?),
            );
        }
    }
    if let Some(damage) = edit.damage {
        put_sorted(
            tag,
            "Damage",
            Tag::Int(i32::try_from(damage).map_err(|_| data_error("damage beyond an int"))?),
        );
    }
    drop_if_empty(stack, "tag");
    Ok(())
}

/// Sets a player's respawn point as `/spawnpoint` keeps one, or with
/// `None` clears it as the game keeps none: every coordinate `i32::MIN`
/// and the dimension 3.
pub(crate) fn set_respawn(p: &mut BedrockPlayer, respawn: Option<&crate::respawn::Respawn>) -> Result<()> {
    let c = p.compound_mut().ok_or_else(|| data_error("the player's record is not a compound"))?;
    let (at, dimension) = match respawn {
        Some(r) => {
            if !r.forced {
                return Err(data_error(
                    "Cubit sets a Bedrock respawn point as /spawnpoint does, without a bed",
                ));
            }
            let d = dimension_number(&r.dimension)
                .ok_or_else(|| data_error(format!("{} is not a dimension of Bedrock", r.dimension)))?;
            (r.pos, d)
        }
        None => ([i32::MIN; 3], 3),
    };
    for (i, axis) in ["X", "Y", "Z"].into_iter().enumerate() {
        put_sorted(c, &format!("Spawn{axis}"), Tag::Int(at[i]));
        put_sorted(c, &format!("SpawnBlockPosition{axis}"), Tag::Int(SPAWN_BLOCK.unwrap_or(at[i])));
    }
    put_sorted(c, "SpawnDimension", Tag::Int(i32::try_from(dimension).unwrap_or(3)));
    Ok(())
}

/// What `/spawnpoint` keeps as the block a spawn point belongs to: none,
/// as it sets no bed (`None` writes the spawn point there too).
const SPAWN_BLOCK: Option<i32> = Some(i32::MIN);

// ----- Saving

/// What [`save`] wrote.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    /// Whether `level.dat` was written.
    pub level: bool,
    /// The player records written.
    pub players: usize,
}

/// `level` with those of `edits` that set settings and rules, for a world
/// Cubit writes itself, and the keys of those Bedrock does not take.
pub(crate) fn level_with(
    level: &cubit_bedrock::LevelDat,
    edits: &[DataEdit],
) -> (cubit_bedrock::LevelDat, Vec<String>) {
    let (mut level, mut refused) = (level.clone(), Vec::new());
    let Some(root) = level.nbt.tag.as_compound_mut() else { return (level, refused) };
    for edit in edits {
        let (key, done) = match edit {
            DataEdit::Setting { key, value } => (key, set_setting(root, key, value)),
            DataEdit::Rule { id, value } => (id, set_rule(root, id, value)),
            _ => continue,
        };
        if done.is_err() {
            refused.push(key.clone());
        }
    }
    (level, refused)
}

/// Writes `edits` into a Bedrock world: refused while the game has the
/// world open, and with nothing written where an edit is refused; else
/// after a backup of the whole world into `backups`, `level.dat` replaced
/// whole and the players in one write batch. Refused also where the game
/// changed the world after Cubit read it for the edits.
pub fn save(folder: &Path, edits: &[DataEdit], backups: &cubit_session::BackupStore) -> Result<Saved> {
    if cubit_bedrock::in_use(folder).map_err(|e| data_error(e.to_string()))? {
        return Err(data_error("The game has this world open; close it in the game, then save."));
    }
    let level_path = folder.join(LEVEL);
    let level_before = std::fs::read(&level_path).map_err(|e| crate::Error::io(&level_path, e))?;
    let mut world = open(folder)?;
    let mut level = world.level.clone();
    let mut level_changed = false;
    let mut players: BTreeMap<String, BedrockPlayer> = BTreeMap::new();
    let mut name = None;
    for edit in edits {
        match edit {
            DataEdit::Setting { key, value } => {
                let root = level
                    .nbt
                    .tag
                    .as_compound_mut()
                    .ok_or_else(|| data_error("level.dat holds no compound"))?;
                set_setting(root, key, value)?;
                if key == "name"
                    && let Value::Text(t) = value
                {
                    name = Some(t.clone());
                }
                level_changed = true;
            }
            DataEdit::Rule { id, value } => {
                let root = level
                    .nbt
                    .tag
                    .as_compound_mut()
                    .ok_or_else(|| data_error("level.dat holds no compound"))?;
                set_rule(root, id, value)?;
                level_changed = true;
            }
            DataEdit::PlayerValue { file, key, value } => {
                set_value(player_in(&mut players, &world, file)?, key, value)?
            }
            DataEdit::PlayerRemoveItem { file, container, slot } => {
                let p = player_in(&mut players, &world, file)?;
                let (c, n) = bedrock_slot(*container, slot)?;
                if p.stack(c, n).is_none() {
                    return Err(data_error(format!("the {} slot {slot} is empty", container.name())));
                }
                p.put_stack(c, n, None).map_err(|e| data_error(e.to_string()))?;
            }
            DataEdit::PlayerSetItem { file, container, slot, id, count } => {
                set_item(player_in(&mut players, &world, file)?, *container, slot, id, *count)?;
            }
            DataEdit::PlayerItemCount { file, container, slot, count } => {
                set_count(player_in(&mut players, &world, file)?, *container, slot, *count)?;
            }
            DataEdit::PlayerItemDetails { file, container, slot, details } => {
                set_details(player_in(&mut players, &world, file)?, *container, slot, details)?;
            }
            DataEdit::PlayerRespawn { file, respawn } => {
                set_respawn(player_in(&mut players, &world, file)?, respawn.as_ref())?
            }
            DataEdit::Raw(_) => return Err(data_error("Cubit does not change a Bedrock world's raw data")),
        }
    }
    let changes = players
        .values()
        .map(BedrockPlayer::change)
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(|e| data_error(e.to_string()))?;
    backups
        .snapshot_with(
            &cubit_session::WorldFolders::single(folder),
            &format!("Before saving {} world data change(s) from Cubit", edits.len()),
            &mut |_, _| {},
        )
        .map_err(|e| data_error(e.to_string()))?;
    // What the edits were made from must still be what the world holds.
    let level_now = std::fs::read(&level_path).map_err(|e| crate::Error::io(&level_path, e))?;
    if level_now != level_before || world.db.changed() {
        return Err(data_error(
            "the world changed since Cubit read it, perhaps in the game; read it again, then save",
        ));
    }
    if level_changed {
        world.write_level(level).map_err(|e| data_error(e.to_string()))?;
    }
    if let Some(name) = name {
        let path = folder.join("levelname.txt");
        std::fs::write(&path, name).map_err(|e| crate::Error::io(&path, e))?;
    }
    world.db.write(&changes).map_err(|e| data_error(e.to_string()))?;
    Ok(Saved { level: level_changed, players: changes.len() })
}

/// The player of `players` the record `file` is, read from the world the first time.
fn player_in<'m>(
    players: &'m mut BTreeMap<String, BedrockPlayer>,
    world: &cubit_bedrock::World,
    file: &str,
) -> Result<&'m mut BedrockPlayer> {
    if !players.contains_key(file) {
        players.insert(file.to_owned(), player(world, file)?);
    }
    players.get_mut(file).ok_or_else(|| data_error("the player went away"))
}

/// A player's record with the edits for them applied, for checking without
/// a world: what [`save`] would write.
#[cfg(test)]
fn edited(mut p: BedrockPlayer, edits: &[DataEdit]) -> Result<BedrockPlayer> {
    for edit in edits {
        match edit {
            DataEdit::PlayerValue { key, value, .. } => set_value(&mut p, key, value)?,
            DataEdit::PlayerRemoveItem { container, slot, .. } => {
                let (c, n) = bedrock_slot(*container, slot)?;
                p.put_stack(c, n, None).map_err(|e| data_error(e.to_string()))?;
            }
            DataEdit::PlayerSetItem { container, slot, id, count, .. } => {
                set_item(&mut p, *container, slot, id, *count)?
            }
            DataEdit::PlayerItemCount { container, slot, count, .. } => {
                set_count(&mut p, *container, slot, *count)?
            }
            DataEdit::PlayerItemDetails { container, slot, details, .. } => {
                set_details(&mut p, *container, slot, details)?
            }
            DataEdit::PlayerRespawn { respawn, .. } => set_respawn(&mut p, respawn.as_ref())?,
            _ => {}
        }
    }
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A server player as the Bedrock Dedicated Server stored one in `tools/gate/bedrock-players.mjs`.
    fn server_player() -> BedrockPlayer {
        let snbt = r#"{
            Air: 300s,
            Armor: [{Count: 1b, Damage: 0s, Name: "minecraft:diamond_helmet", WasPickedUp: 0b, tag: {Damage: 30, ench: [{id: 0s, lvl: 2s}]}}, {}, {}, {Count: 1b, Damage: 0s, Name: "minecraft:iron_boots", WasPickedUp: 0b, tag: {Damage: 0}}, {}],
            Attributes: [{Base: 20.0f, DefaultMax: 20.0f, DefaultMin: 0.0f, Name: "minecraft:player.hunger"}, {Base: 5.0f, Current: 4.0f, DefaultMax: 20.0f, DefaultMin: 0.0f, Name: "minecraft:player.saturation"}, {Base: 0.0f, Current: 7.0f, DefaultMax: 24791.0f, DefaultMin: 0.0f, Name: "minecraft:player.level"}, {Base: 0.0f, DefaultMax: 1.0f, DefaultMin: 0.0f, Name: "minecraft:player.experience"}, {Base: 20.0f, Current: 15.0f, DefaultMax: 20.0f, DefaultMin: 0.0f, Name: "minecraft:health"}],
            DimensionId: 1,
            EnderChestInventory: [{Count: 9b, Damage: 0s, Name: "minecraft:emerald", Slot: 3b, WasPickedUp: 0b}, {Count: 0b, Damage: 0s, Name: "", Slot: 26b, WasPickedUp: 0b}],
            Inventory: [{Count: 1b, Damage: 0s, Name: "minecraft:diamond_sword", Slot: 0b, WasPickedUp: 0b, tag: {Damage: 100, display: {Lore: ["First line", "Zweite Zeile"], Name: "Cubit Blade"}, ench: [{id: 9s, lvl: 4s}, {id: 17s, lvl: 2s}]}}, {Count: 0b, Damage: 0s, Name: "", Slot: 1b, WasPickedUp: 0b}, {Count: 1b, Damage: 14s, Name: "minecraft:bed", Slot: 2b, WasPickedUp: 0b}],
            Offhand: [{Count: 1b, Damage: 0s, Name: "minecraft:shield", WasPickedUp: 0b, tag: {Damage: 0}}],
            PlayerGameMode: 0,
            PlayerLevel: 7,
            PlayerLevelProgress: 0.0f,
            Pos: [4.791894f, 102.62001f, 4.791894f],
            Rotation: [29.99266f, 7.130203f],
            SelectedInventorySlot: 5,
            SpawnBlockPositionX: -2147483648, SpawnBlockPositionY: -2147483648, SpawnBlockPositionZ: -2147483648,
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

    fn snbt(p: &BedrockPlayer, key: &str) -> String {
        cubit_nbt::snbt::to_snbt(p.compound().unwrap().get(key).unwrap())
    }

    #[test]
    fn a_bedrock_player_reads_as_the_page_shows_a_player() {
        let d = player_data(&server_player());
        assert!(d.editable);
        let v = |k: &str| d.value(k).cloned();
        assert_eq!(v("pos_y"), Some(Value::Float(101.0)), "standing at its eyes less 1.62001");
        assert_eq!(v("dimension"), Some(Value::Text("minecraft:the_nether".to_owned())));
        assert_eq!(v("game_mode"), Some(Value::Int(0)));
        assert_eq!(v("health"), Some(Value::Float(15.0)), "Current over Base");
        assert_eq!(v("food"), Some(Value::Float(20.0)), "Base without a Current");
        assert_eq!(v("xp_level"), Some(Value::Float(7.0)));
        assert_eq!(v("selected_slot"), Some(Value::Int(5)));
        assert_eq!(v("may_build"), Some(Value::Bool(true)));
        let editable = |k: &str| d.values.iter().find(|x| x.key == k).unwrap().editable;
        assert!(
            editable("health")
                && editable("pos_x")
                && !editable("dimension")
                && !editable("may_fly")
                && !editable("air")
        );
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
            item(Container::Inventory, "2").id,
            "minecraft:red_bed",
            "a bed of colour 14, as Java's item"
        );
        assert_eq!(
            item(Container::Inventory, "head").details.enchantments,
            [("minecraft:protection".to_owned(), 2)]
        );
        assert_eq!(item(Container::Inventory, "feet").id, "minecraft:iron_boots");
        assert_eq!(item(Container::Inventory, "offhand").id, "minecraft:shield");
        assert_eq!(item(Container::EnderChest, "3").count, 9);
        assert_eq!(d.items.len(), 6, "empty slots left out");
        let respawn = d.respawn.unwrap();
        assert_eq!((respawn.pos, respawn.dimension.as_str()), ([10, 80, 10], "minecraft:overworld"));
    }

    fn value(file: &str, key: &str, value: Value) -> DataEdit {
        DataEdit::PlayerValue { file: file.to_owned(), key: key.to_owned(), value }
    }

    #[test]
    fn values_are_written_where_and_as_the_game_keeps_them() {
        let p = server_player();
        let f = p.key.clone();
        let out = edited(
            p,
            &[
                value(&f, "pos_y", Value::Float(64.0)),
                value(&f, "yaw", Value::Float(-90.0)),
                value(&f, "health", Value::Float(7.5)),
                value(&f, "food", Value::Float(12.0)),
                value(&f, "xp_level", Value::Float(30.0)),
                value(&f, "xp_progress", Value::Float(0.25)),
                value(&f, "game_mode", Value::Int(1)),
                value(&f, "selected_slot", Value::Int(2)),
            ],
        )
        .unwrap();
        let d = player_data(&out);
        assert_eq!(d.value("pos_y"), Some(&Value::Float(64.0)), "read back where it was set");
        assert!(snbt(&out, "Pos").contains("65.62001f"), "{}", snbt(&out, "Pos"));
        assert_eq!(d.value("health"), Some(&Value::Float(7.5)));
        let attrs = snbt(&out, "Attributes");
        assert!(attrs.contains("{Base: 20.0f, Current: 12.0f, DefaultMax: 20.0f, DefaultMin: 0.0f, Name: \"minecraft:player.hunger\"}"), "Current added in its place: {attrs}");
        assert_eq!(snbt(&out, "PlayerLevel"), "30");
        assert_eq!(snbt(&out, "PlayerLevelProgress"), "0.25f");
        assert_eq!(snbt(&out, "PlayerGameMode"), "1");
        // Refused: out of the attribute's range, a game mode Bedrock has not, a shown value, a fraction of a level.
        for (k, v) in [
            ("food", Value::Float(21.0)),
            ("game_mode", Value::Int(3)),
            ("dimension", Value::Text("minecraft:overworld".to_owned())),
            ("may_fly", Value::Bool(true)),
            ("xp_level", Value::Float(2.5)),
        ] {
            assert!(edited(server_player(), &[value(&f, k, v.clone())]).is_err(), "{k} {v:?}");
        }
    }

    #[test]
    fn stacks_are_put_and_emptied_as_the_game_keeps_them() {
        let p = server_player();
        let f = p.key.clone();
        let set = |container, slot: &str, id: &str, count| DataEdit::PlayerSetItem {
            file: f.clone(),
            container,
            slot: slot.to_owned(),
            id: id.to_owned(),
            count,
        };
        let remove = |container, slot: &str| DataEdit::PlayerRemoveItem {
            file: f.clone(),
            container,
            slot: slot.to_owned(),
        };
        let out = edited(
            p,
            &[
                set(Container::Inventory, "1", "minecraft:oak_log", 32),
                set(Container::Inventory, "7", "minecraft:blue_bed", 1),
                set(Container::Inventory, "chest", "minecraft:iron_chestplate", 1),
                remove(Container::Inventory, "feet"),
                remove(Container::Inventory, "offhand"),
                remove(Container::EnderChest, "3"),
            ],
        )
        .unwrap();
        let inv = snbt(&out, "Inventory");
        assert!(inv.contains(r#"{Block: {name: "minecraft:oak_log", states: {pillar_axis: "y"}, version: 18168865}, Count: 32b, Damage: 0s, Name: "minecraft:oak_log", Slot: 1b, WasPickedUp: 0b}"#), "{inv}");
        assert!(
            inv.contains(r#"{Count: 1b, Damage: 11s, Name: "minecraft:bed", Slot: 7b, WasPickedUp: 0b}"#),
            "a blue bed is a bed of colour 11, put in slot order: {inv}"
        );
        assert!(inv.find("Slot: 2b").unwrap() < inv.find("Slot: 7b").unwrap());
        let armor = snbt(&out, "Armor");
        assert!(
            armor.contains(r#"{Count: 1b, Damage: 0s, Name: "minecraft:iron_chestplate", WasPickedUp: 0b}"#),
            "{armor}"
        );
        assert!(armor.ends_with("{}, {}]"), "the boots taken off, as the game keeps an empty slot: {armor}");
        assert_eq!(snbt(&out, "Offhand"), "[{}]");
        assert!(
            snbt(&out, "EnderChestInventory")
                .starts_with(r#"[{Count: 0b, Damage: 0s, Name: "", Slot: 3b, WasPickedUp: 0b}"#)
        );
        // Refused: a Java item Bedrock has not, more than a stack holds, an empty slot.
        assert!(
            edited(server_player(), &[set(Container::Inventory, "4", "minecraft:debug_stick", 1)]).is_err()
        );
        assert!(
            edited(server_player(), &[set(Container::Inventory, "4", "minecraft:diamond_sword", 2)]).is_err()
        );
        assert!(
            edited(
                server_player(),
                &[DataEdit::PlayerItemCount {
                    file: f.clone(),
                    container: Container::Inventory,
                    slot: "1".to_owned(),
                    count: 3
                }]
            )
            .is_err()
        );
    }

    #[test]
    fn details_are_written_as_the_game_keeps_them() {
        let p = server_player();
        let f = p.key.clone();
        let details = |slot: &str, d: DetailsEdit| DataEdit::PlayerItemDetails {
            file: f.clone(),
            container: Container::Inventory,
            slot: slot.to_owned(),
            details: d,
        };
        let out = edited(
            p,
            &[
                details(
                    "0",
                    DetailsEdit {
                        name: Some(Some(TextLine {
                            text: "Neu".to_owned(),
                            color: None,
                            bold: false,
                            italic: true,
                        })),
                        lore: Some(Vec::new()),
                        enchantments: Some(vec![
                            ("minecraft:smite".to_owned(), 5),
                            ("minecraft:vanishing_curse".to_owned(), 1),
                        ]),
                        damage: Some(7),
                        unbreakable: None,
                    },
                ),
                details(
                    "2",
                    DetailsEdit { name: Some(Some(TextLine::plain("Schlafen"))), ..DetailsEdit::default() },
                ),
            ],
        )
        .unwrap();
        let inv = snbt(&out, "Inventory");
        assert!(
            inv.contains(
                r#"tag: {Damage: 7, display: {Name: "Neu"}, ench: [{id: 10s, lvl: 5s}, {id: 28s, lvl: 1s}]}"#
            ),
            "{inv}"
        );
        assert!(
            inv.contains(
                r#"Name: "minecraft:bed", Slot: 2b, WasPickedUp: 0b, tag: {display: {Name: "Schlafen"}}"#
            ),
            "{inv}"
        );
        let refused = |d: DetailsEdit| edited(server_player(), &[details("0", d)]).is_err();
        assert!(refused(DetailsEdit { unbreakable: Some(true), ..DetailsEdit::default() }));
        assert!(refused(DetailsEdit { damage: Some(1562), ..DetailsEdit::default() }));
        assert!(
            refused(DetailsEdit {
                enchantments: Some(vec![("minecraft:sweeping_edge".to_owned(), 1)]),
                ..DetailsEdit::default()
            }),
            "Bedrock has no sweeping edge"
        );
        assert!(refused(DetailsEdit {
            name: Some(Some(TextLine {
                text: "x".to_owned(),
                color: Some("red".to_owned()),
                bold: false,
                italic: false
            })),
            ..DetailsEdit::default()
        }));
        assert!(
            edited(
                server_player(),
                &[DataEdit::PlayerItemDetails {
                    file: f.clone(),
                    container: Container::Inventory,
                    slot: "2".to_owned(),
                    details: DetailsEdit { damage: Some(1), ..DetailsEdit::default() }
                }]
            )
            .is_err(),
            "a bed does not wear"
        );
    }

    #[test]
    fn respawn_points_are_set_and_cleared() {
        let p = server_player();
        let f = p.key.clone();
        let at = crate::respawn::Respawn {
            pos: [-5, 70, 12],
            dimension: "minecraft:the_end".to_owned(),
            yaw: 0.0,
            pitch: 0.0,
            forced: true,
        };
        let out = edited(p, &[DataEdit::PlayerRespawn { file: f.clone(), respawn: Some(at) }]).unwrap();
        assert_eq!(out.spawn(), Some(([-5, 70, 12], 2)));
        let cleared = edited(out, &[DataEdit::PlayerRespawn { file: f, respawn: None }]).unwrap();
        assert_eq!(cleared.spawn(), None);
        assert_eq!(snbt(&cleared, "SpawnDimension"), "3");
    }

    #[test]
    fn settings_and_rules_are_written_in_their_kinds() {
        let mut root = match cubit_nbt::snbt::parse(r#"{Difficulty: 2, GameType: 0, LevelName: "Welt", commandsEnabled: 1b, dodaylightcycle: 1b, rainLevel: 0.0f, randomtickspeed: 1}"#).unwrap() {
            Tag::Compound(c) => c,
            _ => unreachable!(),
        };
        set_setting(&mut root, "difficulty", &Value::Text("hard".to_owned())).unwrap();
        set_setting(&mut root, "raining", &Value::Bool(true)).unwrap();
        set_setting(&mut root, "allow_commands", &Value::Bool(false)).unwrap();
        set_rule(&mut root, "doDayLightCycle", &Value::Bool(false)).unwrap();
        set_rule(&mut root, "randomTickSpeed", &Value::Int(3)).unwrap();
        set_rule(&mut root, "keepInventory", &Value::Bool(true)).unwrap();
        set_rule(&mut root, "playerWaypoints", &Value::Text("off".to_owned())).unwrap();
        let s = cubit_nbt::snbt::to_snbt(&Tag::Compound(root.clone()));
        assert_eq!(
            s,
            r#"{Difficulty: 3, GameType: 0, LevelName: "Welt", commandsEnabled: 0b, dodaylightcycle: 0b, keepinventory: 1b, playerwaypoints: 0, rainLevel: 1.0f, randomtickspeed: 3}"#
        );
        assert!(
            set_setting(&mut root, "game_mode", &Value::Int(5)).is_err(),
            "5 is a player's 'the world's'"
        );
        assert!(set_setting(&mut root, "seed", &Value::Int(1)).is_err());
        assert!(set_rule(&mut root, "locatorbar", &Value::Bool(false)).is_err(), "kept nowhere");
    }
}
