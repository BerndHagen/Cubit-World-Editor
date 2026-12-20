//! A world's data that is not blocks: how it is played, its spawn, time and
//! weather, and its game rules.
//!
//! Where each value is kept changed over the versions, and Cubit finds it by
//! where it is rather than by version number, so versions between the ones
//! it was checked with read the same way:
//!
//! - In `level.dat` (`Data`) before 26.1. 1.21.11 moved the spawn into a
//!   `spawn` compound and the game rules into `game_rules`, typed, under
//!   ids such as `minecraft:keep_inventory`; before, `GameRules` held text
//!   under names such as `keepInventory`.
//! - Since 26.1, `level.dat` keeps the name, game mode, commands, spawn and
//!   `difficulty_settings`; the game rules, weather, the dimensions' clocks
//!   and generation have files of their own in `data/minecraft/`, each with
//!   its values under `data`. The time of day is the overworld's clock.
//!
//! A value is written back where it was read, in the type it was stored as.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;

use cubit_nbt::{Flavor, NamedTag, Tag};
use cubit_registry::RuleKind;
use cubit_session::{Base, Change};

use crate::{Error, Layout, Result, read_nbt_bytes};

/// A setting's or a rule's value.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Bool(bool),
    Int(i64),
    Float(f64),
    Text(String),
}

/// One of the world's settings, where it was found.
#[derive(Clone, Debug, PartialEq)]
pub struct Setting {
    /// Such as `game_mode`; see [`setting_keys`].
    pub key: &'static str,
    pub value: Value,
    /// The file it is kept in, relative to the world folder.
    pub file: String,
}

/// One game rule, with what the version says about it.
#[derive(Clone, Debug, PartialEq)]
pub struct Rule {
    /// As the world stores it.
    pub id: String,
    pub value: Value,
    /// False for a rule of the version the world's file does not hold yet:
    /// it has its default until it is written.
    pub stored: bool,
    /// What the version says about it; `None` for a rule of a data pack or
    /// a mod.
    pub info: Option<&'static cubit_registry::RuleInfo>,
}

/// What [`read_world_data`] finds.
#[derive(Clone, Debug, PartialEq)]
pub struct WorldData {
    pub data_version: i32,
    pub settings: Vec<Setting>,
    pub rules: Vec<Rule>,
    /// Where the game rules are kept, relative to the world folder.
    pub rules_file: String,
    /// False where Cubit reads the world's data only (a Bedrock world, yet;
    /// a world of before 1.13).
    pub editable: bool,
}

impl WorldData {
    pub fn setting(&self, key: &str) -> Option<&Setting> {
        self.settings.iter().find(|s| s.key == key)
    }
}

/// A change to the world's data.
#[derive(Clone, Debug, PartialEq)]
pub enum DataEdit {
    Setting {
        key: String,
        value: Value,
    },
    Rule {
        id: String,
        value: Value,
    },
    /// A value of a player, such as `health`; see [`crate::player_data`].
    /// `file` names the player as [`crate::players::Player::file`] does.
    PlayerValue {
        file: String,
        key: String,
        value: Value,
    },
    /// Takes the item out of a player's slot.
    PlayerRemoveItem {
        file: String,
        container: crate::player_data::Container,
        slot: String,
    },
    /// Puts a new stack of `count` of item `id` into a player's slot, empty
    /// or not: what was there goes, extra data and all.
    PlayerSetItem {
        file: String,
        container: crate::player_data::Container,
        slot: String,
        id: String,
        count: u8,
    },
    /// Changes how many the stack in a player's slot holds, keeping the
    /// rest of it.
    PlayerItemCount {
        file: String,
        container: crate::player_data::Container,
        slot: String,
        count: u8,
    },
    /// Changes the name, lore, enchantments, damage or unbreakable flag of
    /// the stack in a player's slot, keeping the rest of it. After a
    /// `PlayerSetItem` for the slot it changes the new stack.
    PlayerItemDetails {
        file: String,
        container: crate::player_data::Container,
        slot: String,
        details: crate::item_data::DetailsEdit,
    },
    /// Sets a player's respawn point, or with `None` clears it: they come
    /// back at the world spawn.
    PlayerRespawn {
        file: String,
        respawn: Option<crate::respawn::Respawn>,
    },
    /// A change to a data file's tags as they are stored
    /// ([`crate::raw_data`]); written before the other changes of the save.
    Raw(crate::raw_data::RawEdit),
}

/// How a value is stored at a place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Encoding {
    /// As its tag is: a number, or text.
    Plain,
    /// 0 or 1 in a number tag.
    Flag,
    /// Difficulty as 0 to 3.
    DifficultyNumber,
    /// Difficulty as `peaceful`, `easy`, `normal` or `hard`.
    DifficultyName,
    /// One element of an int array, such as `spawn.pos`, or of a list of
    /// numbers, such as a player's `Pos`.
    Element(usize),
}

/// A place a value may be kept: a file relative to the world folder, the
/// tags leading to it under the file's root compound, and its encoding.
#[derive(Clone, Copy, Debug)]
struct Place {
    file: &'static str,
    path: &'static [&'static str],
    encoding: Encoding,
}

const fn level(path: &'static [&'static str], encoding: Encoding) -> Place {
    Place { file: "level.dat", path, encoding }
}

const fn data_file(file: &'static str, path: &'static [&'static str], encoding: Encoding) -> Place {
    Place { file, path, encoding }
}

const WEATHER: &str = "data/minecraft/weather.dat";
const CLOCKS: &str = "data/minecraft/world_clocks.dat";
const GENERATION: &str = "data/minecraft/world_gen_settings.dat";
const RULES_26: &str = "data/minecraft/game_rules.dat";

use Encoding::{DifficultyName, DifficultyNumber, Element, Flag, Plain};

/// The settings Cubit reads and writes, each with the places it may be in,
/// newest form last; the first found is used. `true` marks one shown but
/// not offered for editing.
const SETTINGS: &[(&str, bool, &[Place])] = &[
    ("name", false, &[level(&["Data", "LevelName"], Plain)]),
    ("game_mode", false, &[level(&["Data", "GameType"], Plain)]),
    ("allow_commands", false, &[level(&["Data", "allowCommands"], Flag)]),
    (
        "difficulty",
        false,
        &[
            level(&["Data", "Difficulty"], DifficultyNumber),
            level(&["Data", "difficulty_settings", "difficulty"], DifficultyName),
        ],
    ),
    (
        "hardcore",
        false,
        &[level(&["Data", "hardcore"], Flag), level(&["Data", "difficulty_settings", "hardcore"], Flag)],
    ),
    (
        "difficulty_locked",
        false,
        &[
            level(&["Data", "DifficultyLocked"], Flag),
            level(&["Data", "difficulty_settings", "locked"], Flag),
        ],
    ),
    ("spawn_x", false, &[level(&["Data", "SpawnX"], Plain), level(&["Data", "spawn", "pos"], Element(0))]),
    ("spawn_y", false, &[level(&["Data", "SpawnY"], Plain), level(&["Data", "spawn", "pos"], Element(1))]),
    ("spawn_z", false, &[level(&["Data", "SpawnZ"], Plain), level(&["Data", "spawn", "pos"], Element(2))]),
    ("spawn_angle", false, &[level(&["Data", "SpawnAngle"], Plain), level(&["Data", "spawn", "yaw"], Plain)]),
    ("spawn_dimension", true, &[level(&["Data", "spawn", "dimension"], Plain)]),
    (
        "day_time",
        false,
        &[
            level(&["Data", "DayTime"], Plain),
            data_file(CLOCKS, &["data", "minecraft:overworld", "total_ticks"], Plain),
        ],
    ),
    ("game_time", true, &[level(&["Data", "Time"], Plain)]),
    ("raining", false, &[level(&["Data", "raining"], Flag), data_file(WEATHER, &["data", "raining"], Flag)]),
    (
        "rain_time",
        false,
        &[level(&["Data", "rainTime"], Plain), data_file(WEATHER, &["data", "rain_time"], Plain)],
    ),
    (
        "thundering",
        false,
        &[level(&["Data", "thundering"], Flag), data_file(WEATHER, &["data", "thundering"], Flag)],
    ),
    (
        "thunder_time",
        false,
        &[level(&["Data", "thunderTime"], Plain), data_file(WEATHER, &["data", "thunder_time"], Plain)],
    ),
    (
        "clear_weather_time",
        false,
        &[
            level(&["Data", "clearWeatherTime"], Plain),
            data_file(WEATHER, &["data", "clear_weather_time"], Plain),
        ],
    ),
    ("trader_chance", false, &[level(&["Data", "WanderingTraderSpawnChance"], Plain)]),
    ("trader_delay", false, &[level(&["Data", "WanderingTraderSpawnDelay"], Plain)]),
    ("last_played", true, &[level(&["Data", "LastPlayed"], Plain)]),
    (
        "seed",
        true,
        &[
            level(&["Data", "RandomSeed"], Plain),
            level(&["Data", "WorldGenSettings", "seed"], Plain),
            data_file(GENERATION, &["data", "seed"], Plain),
        ],
    ),
];

/// The settings Cubit knows, with whether each can be changed (the seed,
/// the time played and the like are shown only).
pub fn setting_keys() -> impl Iterator<Item = (&'static str, bool)> {
    SETTINGS.iter().map(|(key, read_only, _)| (*key, !read_only))
}

/// Every place a setting may be kept, as `(key, file, path)`, the path's
/// last part an element's index for values kept in an array or list: for
/// the Raw data view to name the tags the General page edits.
pub(crate) fn setting_places() -> impl Iterator<Item = (&'static str, &'static str, Vec<String>)> {
    SETTINGS.iter().flat_map(|(key, _, places)| {
        places.iter().map(move |p| {
            let mut path: Vec<String> = p.path.iter().map(|s| (*s).to_owned()).collect();
            if let Encoding::Element(i) = p.encoding {
                path.push(i.to_string());
            }
            (*key, p.file, path)
        })
    })
}

/// Where game rules may be kept, as `(file, path to the rules' compound)`.
pub(crate) fn rule_places() -> impl Iterator<Item = (&'static str, &'static [&'static str])> {
    RULE_PLACES.iter().copied()
}

/// Where game rules may be kept, oldest form first.
const RULE_PLACES: &[(&str, &[&str])] =
    &[("level.dat", &["Data", "GameRules"]), ("level.dat", &["Data", "game_rules"]), (RULES_26, &["data"])];

pub(crate) const DIFFICULTIES: [&str; 4] = ["peaceful", "easy", "normal", "hard"];

pub(crate) fn data_error(reason: impl Into<String>) -> Error {
    Error::Edit { reason: reason.into() }
}

/// The files read, by path relative to the world folder; absent ones are
/// `None`. Each is read once, so edits to one file in one save all land in
/// it, such as a world setting and the host player, both in `level.dat`.
pub(crate) struct Files<'a> {
    world: &'a Path,
    docs: BTreeMap<String, Option<NamedTag>>,
}

impl<'a> Files<'a> {
    pub(crate) fn new(world: &'a Path) -> Self {
        Self { world, docs: BTreeMap::new() }
    }

    pub(crate) fn world(&self) -> &Path {
        self.world
    }

    pub(crate) fn doc(&mut self, file: &str) -> Result<Option<&mut NamedTag>> {
        if !self.docs.contains_key(file) {
            let path = self.world.join(file);
            let doc = if path.is_file() {
                let bytes = read_nbt_bytes(&path)?;
                Some(
                    cubit_nbt::from_slice_prefix(&bytes, Flavor::Java)
                        .map_err(|source| Error::Nbt { path, source })?
                        .0,
                )
            } else {
                None
            };
            self.docs.insert(file.to_owned(), doc);
        }
        Ok(self.docs.get_mut(file).and_then(Option::as_mut))
    }
}

pub(crate) fn walk<'t>(root: &'t Tag, path: &[&str]) -> Option<&'t Tag> {
    path.iter().try_fold(root, |tag, key| tag.as_compound()?.get(key))
}

pub(crate) fn walk_mut<'t>(root: &'t mut Tag, path: &[&str]) -> Option<&'t mut Tag> {
    path.iter().try_fold(root, |tag, key| tag.as_compound_mut()?.get_mut(key))
}

pub(crate) fn decode(tag: &Tag, encoding: Encoding) -> Option<Value> {
    Some(match encoding {
        Plain => match tag {
            Tag::String(s) => Value::Text(s.to_string_lossy().into_owned()),
            Tag::Float(f) => Value::Float(f64::from(*f)),
            Tag::Double(d) => Value::Float(*d),
            other => Value::Int(other.as_i64()?),
        },
        Flag => Value::Bool(tag.as_i64()? != 0),
        DifficultyNumber => Value::Text(DIFFICULTIES.get(usize::try_from(tag.as_i64()?).ok()?)?.to_string()),
        DifficultyName => Value::Text(tag.as_str()?.to_owned()),
        Element(i) => match tag {
            Tag::IntArray(a) => Value::Int(i64::from(*a.get(i)?)),
            Tag::List(l) => decode(l.items().get(i)?, Plain)?,
            _ => return None,
        },
    })
}

/// Writes `value` into `tag`, keeping the tag's type.
pub(crate) fn encode(tag: &mut Tag, encoding: Encoding, value: &Value, key: &str) -> Result<()> {
    let bad = || data_error(format!("{key} cannot be set to {value:?}"));
    let int = |v: &Value| match v {
        Value::Int(n) => Some(*n),
        Value::Bool(b) => Some(i64::from(*b)),
        _ => None,
    };
    match encoding {
        Element(i) => match tag {
            Tag::IntArray(a) if i < a.len() => {
                a[i] = i32::try_from(int(value).ok_or_else(bad)?).map_err(|_| bad())?;
            }
            Tag::List(l) => {
                let mut item = l.get_mut(i).ok_or_else(bad)?;
                let mut next = item.get().clone();
                encode(&mut next, Plain, value, key)?;
                item.set(next).map_err(|_| bad())?;
            }
            _ => return Err(bad()),
        },
        DifficultyNumber | DifficultyName => {
            let Value::Text(name) = value else { return Err(bad()) };
            let index = DIFFICULTIES.iter().position(|d| d == name).ok_or_else(bad)?;
            *tag = match encoding {
                DifficultyName => Tag::String(name.as_str().into()),
                _ => number_like(tag, i64::try_from(index).unwrap_or(0)).ok_or_else(bad)?,
            };
        }
        Flag | Plain => {
            *tag = match (&*tag, value) {
                (Tag::String(_), Value::Text(t)) => Tag::String(t.as_str().into()),
                (Tag::Float(_), Value::Float(f)) => Tag::Float(narrow(*f)),
                (Tag::Float(_), Value::Int(n)) => Tag::Float(narrow(whole(*n))),
                (Tag::Double(_), Value::Float(f)) => Tag::Double(*f),
                (Tag::Double(_), Value::Int(n)) => Tag::Double(whole(*n)),
                // A flag kept as a byte, such as a player's `abilities.mayfly`.
                (Tag::Byte(_), Value::Bool(b)) => Tag::Byte(i8::from(*b)),
                (_, v) => number_like(tag, int(v).ok_or_else(bad)?).ok_or_else(bad)?,
            };
        }
    }
    Ok(())
}

/// A float tag's value, such as an angle in degrees: well inside f32's range.
#[allow(clippy::cast_possible_truncation)] // The values set here are angles and coordinates.
fn narrow(f: f64) -> f32 {
    f as f32
}

/// A whole number as a float: exact for the values set here, far below 2^53.
#[allow(clippy::cast_precision_loss)]
fn whole(n: i64) -> f64 {
    n as f64
}

/// `n` in a number tag of the same type as `like`, if it fits.
fn number_like(like: &Tag, n: i64) -> Option<Tag> {
    Some(match like {
        Tag::Byte(_) => Tag::Byte(i8::try_from(n).ok()?),
        Tag::Short(_) => Tag::Short(i16::try_from(n).ok()?),
        Tag::Int(_) => Tag::Int(i32::try_from(n).ok()?),
        Tag::Long(_) => Tag::Long(n),
        _ => return None,
    })
}

/// The first place of a setting that exists in the world.
fn find(files: &mut Files<'_>, places: &[Place]) -> Result<Option<(Place, Value)>> {
    for place in places {
        if let Some(doc) = files.doc(place.file)?
            && let Some(value) = walk(&doc.tag, place.path).and_then(|t| decode(t, place.encoding))
        {
            return Ok(Some((*place, value)));
        }
    }
    Ok(None)
}

/// Where the world keeps its game rules: the file and compound, and whether
/// they are text (before 1.21.11).
fn rule_place(files: &mut Files<'_>) -> Result<Option<(&'static str, &'static [&'static str], bool)>> {
    for (i, (file, path)) in RULE_PLACES.iter().enumerate() {
        if let Some(doc) = files.doc(file)?
            && walk(&doc.tag, path).and_then(Tag::as_compound).is_some()
        {
            return Ok(Some((file, path, i == 0)));
        }
    }
    Ok(None)
}

fn rule_value(tag: &Tag, text: bool) -> Option<Value> {
    if text {
        let s = tag.as_str()?;
        return Some(match s {
            "true" => Value::Bool(true),
            "false" => Value::Bool(false),
            _ => s.parse().map(Value::Int).unwrap_or_else(|_| Value::Text(s.to_owned())),
        });
    }
    match tag {
        Tag::Byte(b) => Some(Value::Bool(*b != 0)),
        Tag::String(s) => Some(Value::Text(s.to_string_lossy().into_owned())),
        other => other.as_i64().map(Value::Int),
    }
}

pub(crate) fn default_value(info: &cubit_registry::RuleInfo) -> Value {
    match info.kind {
        RuleKind::Bool => Value::Bool(info.default == "true"),
        RuleKind::Int => Value::Int(info.default.parse().unwrap_or(0)),
        RuleKind::Word => Value::Text(info.default.to_owned()),
    }
}

/// Reads the world's settings and game rules.
pub fn read_world_data(world: &Path) -> Result<WorldData> {
    let data_version = crate::data_version(world)?;
    let mut files = Files::new(world);
    let mut settings = Vec::new();
    for (key, _, places) in SETTINGS {
        if let Some((place, value)) = find(&mut files, places)? {
            settings.push(Setting { key, value, file: place.file.to_owned() });
        }
    }
    let table = cubit_registry::game_rules(data_version);
    let mut rules = Vec::new();
    let mut rules_file = String::from("level.dat");
    if let Some((file, path, text)) = rule_place(&mut files)? {
        rules_file = file.to_owned();
        let stored = files
            .doc(file)?
            .and_then(|d| walk(&d.tag, path))
            .and_then(Tag::as_compound)
            .cloned()
            .unwrap_or_default();
        for (id, tag) in stored.iter() {
            let id = id.to_string_lossy().into_owned();
            if let Some(value) = rule_value(tag, text) {
                rules.push(Rule { info: table.get(&id), id, value, stored: true });
            }
        }
    }
    // A world of before 1.13 stores every rule its Minecraft has; the table tells 1.13's.
    let old = data_version < cubit_chunk::FLATTENING;
    for info in table.rules.iter().filter(|_| !old) {
        if !rules.iter().any(|r| r.id == info.id) {
            rules.push(Rule {
                id: info.id.to_owned(),
                value: default_value(info),
                stored: false,
                info: Some(info),
            });
        }
    }
    rules.sort_by(|a, b| a.id.cmp(&b.id));
    let editable = !old || crate::old_world::era(world)?.is_some();
    Ok(WorldData { data_version, settings, rules, rules_file, editable })
}

/// The changes that write `edits` into the world, relative to the root of
/// its [`Layout`], for a session to commit. Each file is written once, with
/// the base it had when read, so a game that changed it meanwhile makes the
/// commit fail rather than be overwritten.
pub fn world_data_changes(world: &Path, edits: &[DataEdit]) -> Result<Vec<Change>> {
    if crate::data_version(world)? < cubit_chunk::FLATTENING {
        if crate::old_world::era(world)?.is_none() {
            return Err(data_error("Cubit reads worlds from before 1.2 and does not change them"));
        }
        // Players are read in 1.13.2's form; a raw change is made to the file as it is.
        if edits
            .iter()
            .any(|e| !matches!(e, DataEdit::Raw(_) | DataEdit::Setting { .. } | DataEdit::Rule { .. }))
        {
            return Err(data_error(
                "Cubit shows the players of worlds from before 1.13 and changes them only as raw data",
            ));
        }
    }
    let mut files = Files::new(world);
    let mut touched: Vec<String> = Vec::new();
    let mut touch = |file: &str| {
        if !touched.iter().any(|t| t == file) {
            touched.push(file.to_owned());
        }
    };
    // Raw changes first: their paths name tags as the files have them when read.
    let raw: Vec<&crate::raw_data::RawEdit> =
        edits.iter().filter_map(|e| if let DataEdit::Raw(r) = e { Some(r) } else { None }).collect();
    crate::raw_data::apply_raw(&mut files, &raw)?;
    for r in &raw {
        touch(r.file());
    }
    for edit in edits {
        match edit {
            DataEdit::Raw(_) => {}
            DataEdit::Setting { key, value } => {
                let (name, read_only, places) = SETTINGS
                    .iter()
                    .find(|(k, ..)| k == key)
                    .ok_or_else(|| data_error(format!("{key} is not a setting Cubit knows")))?;
                if *read_only {
                    return Err(data_error(format!("{name} is shown, not changed")));
                }
                let (place, _) = find(&mut files, places)?
                    .ok_or_else(|| data_error(format!("this world keeps no {name}")))?;
                let doc = files.doc(place.file)?.ok_or_else(|| data_error("the file went away"))?;
                let tag =
                    walk_mut(&mut doc.tag, place.path).ok_or_else(|| data_error("the value went away"))?;
                encode(tag, place.encoding, value, name)?;
                touch(place.file);
            }
            DataEdit::Rule { id, value } => {
                let (file, path, text) =
                    rule_place(&mut files)?.ok_or_else(|| data_error("this world keeps no game rules"))?;
                let doc = files.doc(file)?.ok_or_else(|| data_error("the file went away"))?;
                let rules = walk_mut(&mut doc.tag, path)
                    .and_then(Tag::as_compound_mut)
                    .ok_or_else(|| data_error("the game rules went away"))?;
                let tag = match (value, text) {
                    (Value::Bool(b), true) => Tag::String(if *b { "true" } else { "false" }.into()),
                    (Value::Int(n), true) => Tag::String(n.to_string().as_str().into()),
                    (Value::Text(t), _) => Tag::String(t.as_str().into()),
                    (Value::Bool(b), false) => Tag::Byte(i8::from(*b)),
                    (Value::Int(n), false) => Tag::Int(
                        i32::try_from(*n).map_err(|_| data_error(format!("{n} is too large for {id}")))?,
                    ),
                    (Value::Float(_), _) => return Err(data_error(format!("{id} takes no fraction"))),
                };
                rules.insert(id.as_str(), tag);
                touch(file);
            }
            DataEdit::PlayerValue { file, key, value } => {
                crate::player_data::set_value(&mut files, file, key, value)?;
                touch(file);
            }
            DataEdit::PlayerRemoveItem { file, container, slot } => {
                crate::player_data::remove_item(&mut files, file, *container, slot)?;
                touch(file);
            }
            DataEdit::PlayerSetItem { file, container, slot, id, count } => {
                crate::player_data::set_item(&mut files, file, *container, slot, id, *count)?;
                touch(file);
            }
            DataEdit::PlayerItemCount { file, container, slot, count } => {
                crate::player_data::set_count(&mut files, file, *container, slot, *count)?;
                touch(file);
            }
            DataEdit::PlayerItemDetails { file, container, slot, details } => {
                crate::player_data::set_details(&mut files, file, *container, slot, details)?;
                touch(file);
            }
            DataEdit::PlayerRespawn { file, respawn } => {
                crate::player_data::set_respawn(&mut files, file, respawn.as_ref())?;
                touch(file);
            }
        }
    }
    files.changes(&touched)
}

impl Files<'_> {
    /// The changes that write the `touched` files as they are now, each
    /// based on the bytes it had when read, relative to the root of the
    /// world's [`Layout`].
    pub(crate) fn changes(&self, touched: &[String]) -> Result<Vec<Change>> {
        let layout = Layout::of(self.world)?;
        touched.iter().map(|file| self.change(&layout, file)).collect()
    }

    fn change(&self, layout: &Layout, file: &str) -> Result<Change> {
        let path = self.world.join(file);
        let raw = std::fs::read(&path).map_err(|e| Error::io(&path, e))?;
        let doc =
            self.docs.get(file).and_then(Option::as_ref).ok_or_else(|| data_error("the file went away"))?;
        let nbt = cubit_nbt::to_vec(doc, Flavor::Java)
            .map_err(|source| Error::Nbt { path: path.clone(), source })?;
        // The game writes these files compressed with gzip; one that was not stays so.
        let bytes = if raw.starts_with(&[0x1F, 0x8B]) {
            let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
            gz.write_all(&nbt).map_err(|e| Error::io(&path, e))?;
            gz.finish().map_err(|e| Error::io(&path, e))?
        } else {
            nbt
        };
        let base = Base::Is(cubit_session::hash::digest(&raw));
        Ok(Change::write(layout.from_main(file), base, bytes))
    }
}
