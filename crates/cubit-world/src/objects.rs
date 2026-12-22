//! Block entities and entities as objects to look at and edit in place:
//! a chest's contents, a sign's text, a mob's name and place.
//!
//! An object's data is changed as the game keeps it at the chunk's data
//! version, every tag Cubit does not edit kept as it was. The stage
//! ([`crate::stage::Stage::objects`], [`crate::stage::Operation::set_object`])
//! finds them and stages the changed data as one operation; this module
//! works on one object's compound.

pub mod bedrock;
pub mod equipment;
pub mod spawner;

use std::borrow::Cow;
use std::collections::BTreeMap;

use cubit_nbt::{Compound, List, Tag, TagKind};

use crate::Result;
use crate::item_data::{DetailsEdit, TextLine, check_line, read_text_at, text_at};
use crate::raw_data::RawEdit;
use crate::world_data::data_error;

/// The first data version whose items keep `count` as an int (1.20.5).
const COUNT_FORM: i32 = crate::player_data::COUNT_FORM;
/// The first data version whose signs have two sides and wax (1.20).
pub const SIGN_SIDES_FORM: i32 = 3463;
/// The first data version whose signs may glow (1.17).
const GLOWING_FORM: i32 = 2724;

/// Which object: a block entity by its block, an entity by its UUID.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ObjectKey {
    Block([i32; 3]),
    Entity(u128),
}

/// An object as a list shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct ObjectInfo {
    pub key: ObjectKey,
    /// Such as `minecraft:chest` or `minecraft:zombie`.
    pub id: String,
    /// A block entity's block, an entity's place.
    pub position: [f64; 3],
    /// Its custom name, as plain text.
    pub name: Option<String>,
    /// What it holds or says, in a few words: "7 stacks", a sign's lines.
    pub summary: String,
    /// What removing entities looks at: a pet, a villager or trader.
    pub tamed: bool,
    pub villager: bool,
    /// Entities riding it, all the way up.
    pub riders: usize,
}

pub use equipment::Gear;
pub use spawner::SpawnerKey;

/// A slot of an object: a container's, by number, or one of what a living
/// entity wears and holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Slot {
    Container(u8),
    Equipment(Gear),
}

impl std::fmt::Display for Slot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Slot::Container(n) => write!(f, "slot {n}"),
            Slot::Equipment(g) => write!(f, "the {} slot", g.name()),
        }
    }
}

/// A change to one object's data.
#[derive(Clone, Debug, PartialEq)]
pub enum ObjectEdit {
    /// Its custom name; `None` takes it away.
    Name(Option<TextLine>),
    /// A new stack of `count` of `id` in a slot; what was there goes.
    SetItem { slot: Slot, id: String, count: u8 },
    /// How many the stack in a slot holds.
    ItemCount { slot: Slot, count: u8 },
    /// The name, lore, enchantments, wear of the stack in a slot.
    ItemDetails { slot: Slot, details: DetailsEdit },
    /// Takes the stack out of a slot.
    RemoveItem { slot: Slot },
    /// A living entity's health: more than 0, at most its most.
    Health(f32),
    /// The mob a spawner makes, as Java names it.
    SpawnerMob(String),
    /// One of a spawner's numbers.
    SpawnerValue { key: SpawnerKey, value: i16 },
    /// A sign side's four lines (the back from 1.20 on).
    SignLines { back: bool, lines: Vec<TextLine> },
    /// A sign side's dye colour, as the game names dyes: `black`, `light_blue`.
    SignColor { back: bool, color: String },
    /// Whether a sign side's text glows (1.17 on).
    SignGlowing { back: bool, glowing: bool },
    /// Whether a sign is waxed: players cannot change it (1.20 on).
    SignWaxed(bool),
    /// An entity's place, its feet.
    Position([f64; 3]),
    /// An entity's facing: yaw and pitch in degrees.
    Rotation([f32; 2]),
    /// Changes to the tags as stored, paths from the object's compound.
    Raw(Vec<RawEdit>),
}

/// How many slots a container of this id has, for the editors; `None` for
/// what holds no items Cubit edits as slots.
pub fn container_slots(id: &str) -> Option<u8> {
    Some(match id.trim_start_matches("minecraft:") {
        "chest" | "trapped_chest" | "barrel" | "chest_minecart" => 27,
        s if s.ends_with("shulker_box") || s.ends_with("chest_boat") || s.ends_with("chest_raft") => 27,
        "hopper" | "hopper_minecart" | "brewing_stand" => 5,
        "dispenser" | "dropper" | "crafter" => 9,
        "furnace" | "blast_furnace" | "smoker" => 3,
        _ => return None,
    })
}

/// Whether the id is a sign of any kind.
pub fn is_sign(id: &str) -> bool {
    let s = id.trim_start_matches("minecraft:");
    s == "sign" || s == "hanging_sign"
}

/// The groups removing entities chooses from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntityGroup {
    /// Living mobs: what WorldEdit's butcher takes.
    Mob,
    /// Items and experience on the ground, arrows and other projectiles:
    /// what `/remove items` and `/remove arrows` take.
    Drop,
    /// Armor stands, item frames, paintings, minecarts, boats, displays and
    /// markers: things built with, which butcher leaves.
    Thing,
}

/// The group of an entity kind.
pub fn entity_group(id: &str) -> EntityGroup {
    let s = id.trim_start_matches("minecraft:");
    let drop = matches!(
        s,
        "item"
            | "experience_orb"
            | "arrow"
            | "spectral_arrow"
            | "trident"
            | "snowball"
            | "egg"
            | "ender_pearl"
            | "fireball"
            | "small_fireball"
            | "dragon_fireball"
            | "wither_skull"
            | "potion"
            | "splash_potion"
            | "lingering_potion"
            | "experience_bottle"
            | "firework_rocket"
            | "llama_spit"
            | "shulker_bullet"
            | "wind_charge"
            | "breeze_wind_charge"
            | "fishing_bobber"
            | "eye_of_ender"
    );
    let thing = matches!(
        s,
        "armor_stand"
            | "item_frame"
            | "glow_item_frame"
            | "painting"
            | "leash_knot"
            | "end_crystal"
            | "interaction"
            | "marker"
            | "falling_block"
            | "tnt"
            | "evoker_fangs"
            | "area_effect_cloud"
            | "lightning_bolt"
            | "ominous_item_spawner"
    ) || s.ends_with("minecart")
        || s.ends_with("boat")
        || s.ends_with("raft")
        || s.ends_with("_display");
    if drop {
        EntityGroup::Drop
    } else if thing {
        EntityGroup::Thing
    } else {
        EntityGroup::Mob
    }
}

/// Which entities removing takes: by default mobs, sparing named ones,
/// pets and villagers, as WorldEdit's butcher spares them unless told otherwise.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoveFilter {
    pub mobs: bool,
    pub drops: bool,
    pub things: bool,
    /// Only these kinds of the groups chosen (`minecraft:zombie`); `None` for all of them.
    pub kinds: Option<Vec<String>>,
    pub keep_named: bool,
    pub keep_tamed: bool,
    pub keep_villagers: bool,
}

impl Default for RemoveFilter {
    fn default() -> Self {
        Self {
            mobs: true,
            drops: false,
            things: false,
            kinds: None,
            keep_named: true,
            keep_tamed: true,
            keep_villagers: true,
        }
    }
}

impl RemoveFilter {
    /// Whether the filter removes this entity (riders go with it). A
    /// Bedrock entity is judged by its record: its kind, `CustomName`, and
    /// an owner or `IsTamed`. Its riders are entities of their own there,
    /// judged each by itself, as the game's `/kill` treats them.
    pub fn removes(&self, entity: &Compound) -> bool {
        let kind = kind_of(entity, None);
        let id = kind.as_str();
        let entity = bedrock_record(entity).unwrap_or(entity);
        if id == "minecraft:player" {
            return false;
        }
        let group = match entity_group(id) {
            EntityGroup::Mob => self.mobs,
            EntityGroup::Drop => self.drops,
            EntityGroup::Thing => self.things,
        };
        if !group {
            return false;
        }
        if self.kinds.as_ref().is_some_and(|k| !k.iter().any(|k| k == id)) {
            return false;
        }
        if self.keep_named && entity.contains_key("CustomName") {
            return false;
        }
        if self.keep_tamed && is_tamed(entity) {
            return false;
        }
        !(self.keep_villagers && is_villager(id))
    }
}

/// A pet or a tamed mount: it has an owner, or is tame (Java's `Owner`,
/// `OwnerUUID` before 1.16, `owner` since 1.21.5, `Tame`; Bedrock's
/// `OwnerNew` other than -1, `IsTamed`).
pub fn is_tamed(entity: &Compound) -> bool {
    ["Owner", "OwnerUUID", "owner"].iter().any(|k| entity.contains_key(k))
        || matches!(entity.get("Tame"), Some(Tag::Byte(1)))
        || entity.get_i64("OwnerNew").is_some_and(|o| o != -1)
        || matches!(entity.get("IsTamed"), Some(Tag::Byte(1)))
}

/// Villagers and wandering traders, which trade.
pub fn is_villager(id: &str) -> bool {
    matches!(id, "minecraft:villager" | "minecraft:villager_v2" | "minecraft:wandering_trader")
}

/// An entity's UUID as stored: an int array since 1.16, two longs before.
pub fn uuid_of(c: &Compound) -> Option<u128> {
    crate::entity::uuid_of(c)
}

/// How many entities ride this one, riders of riders too.
fn riders(c: &Compound) -> usize {
    c.get_list("Passengers")
        .into_iter()
        .flat_map(List::iter)
        .filter_map(Tag::as_compound)
        .map(|p| 1 + riders(p))
        .sum()
}

/// The plain text of a custom name kept at `data_version`.
pub fn name_of(c: &Compound, data_version: i32) -> Option<String> {
    c.get("CustomName").map(|t| read_text_at(t, data_version).0.text).filter(|t| !t.is_empty())
}

/// A sign side's lines as text, from 1.20's `front_text`/`back_text` or the
/// `Text1` to `Text4` before.
pub fn sign_lines(c: &Compound, back: bool, data_version: i32) -> Vec<TextLine> {
    let read = |t: &Tag| read_text_at(t, data_version).0;
    if let Some(side) = c.get_compound(if back { "back_text" } else { "front_text" }) {
        return side.get_list("messages").map(|l| l.iter().map(read).collect()).unwrap_or_default();
    }
    if back {
        return Vec::new();
    }
    (1..=4).filter_map(|i| c.get(&format!("Text{i}")).map(read)).collect()
}

/// The Bedrock record of an object of a Bedrock world: the stage carries
/// each one whole, under `bedrock`, in a wrapper whose id says only that
/// it is one. `None` for a Java object.
pub fn bedrock_record(c: &Compound) -> Option<&Compound> {
    match c.get_str("id")? {
        cubit_bedrock::BEDROCK_ENTITY | cubit_bedrock::BEDROCK_BLOCK_ENTITY => c.get_compound("bedrock"),
        _ => None,
    }
}

/// What an object is, as Java names it: its id, or for a Bedrock record the
/// entity's identifier or the block entity of its block (`block`, the
/// block's Java name, which the record itself does not give).
pub fn kind_of(c: &Compound, block: Option<&str>) -> String {
    let id = c.get_str("id").unwrap_or("");
    let Some(record) = bedrock_record(c) else { return id.to_owned() };
    if id == cubit_bedrock::BEDROCK_ENTITY {
        return cubit_bedrock::old_entities::identifier(record)
            .map_or_else(|| id.to_owned(), Cow::into_owned);
    }
    block
        .map(|b| cubit_registry::bedrock::block_entity_of_java(b).map_or(b, |k| k.java_id))
        .unwrap_or(id)
        .to_owned()
}

/// The object's list entry; `block` is a block entity's block, by its Java
/// name, which only a Bedrock record needs to be named by ([`kind_of`]).
pub fn info(
    key: ObjectKey,
    c: &Compound,
    position: [f64; 3],
    data_version: i32,
    block: Option<&str>,
) -> ObjectInfo {
    let id = kind_of(c, block);
    let entity = matches!(key, ObjectKey::Entity(_));
    if let Some(record) = bedrock_record(c) {
        // An entity's container keeps its empty slots as stacks of no item: only stacks count.
        let items = bedrock::filled(record);
        // Bedrock names a loot table by its file: loot_tables/chests/abandoned_mineshaft.json.
        let loot = record
            .get_str("LootTable")
            .map(|t| t.trim_start_matches("loot_tables/").trim_end_matches(".json").to_owned());
        let summary = match (items, loot) {
            (_, _) if bedrock::container(record).is_none() => String::new(),
            (_, Some(table)) => format!("loot table {table}"),
            (0, None) => "empty".to_owned(),
            (1, None) => "1 stack".to_owned(),
            (n, None) => format!("{n} stacks"),
        };
        return ObjectInfo {
            key,
            name: record.get_str("CustomName").filter(|n| !n.is_empty()).map(str::to_owned),
            summary,
            tamed: entity && is_tamed(record),
            villager: entity && is_villager(&id),
            riders: if entity { record.get_list("LinksTag").map_or(0, List::len) } else { 0 },
            id,
            position,
        };
    }
    let items = c.get_list("Items").map_or(0, List::len);
    let summary = if is_sign(&id) {
        let lines: Vec<String> = sign_lines(c, false, data_version)
            .into_iter()
            .map(|l| l.text)
            .filter(|t| !t.is_empty())
            .collect();
        lines.join(" / ")
    } else if let Some(table) = c.get_str("LootTable") {
        format!("loot table {}", table.trim_start_matches("minecraft:"))
    } else if container_slots(&id).is_some() {
        match items {
            0 => "empty".to_owned(),
            1 => "1 stack".to_owned(),
            n => format!("{n} stacks"),
        }
    } else if id == "minecraft:item" {
        c.get_compound("Item")
            .and_then(|i| i.get_str("id"))
            .map(|i| i.trim_start_matches("minecraft:").to_owned())
            .unwrap_or_default()
    } else if id == "minecraft:mob_spawner" || id == "minecraft:spawner" {
        c.get_compound("SpawnData")
            .and_then(|d| d.get_compound("entity").or(Some(d)))
            .and_then(|e| e.get_str("id"))
            .map(|e| format!("spawns {}", e.trim_start_matches("minecraft:")))
            .unwrap_or_default()
    } else {
        String::new()
    };
    ObjectInfo {
        key,
        id: id.clone(),
        position,
        name: name_of(c, data_version),
        summary,
        tamed: entity && is_tamed(c),
        villager: entity && is_villager(&id),
        riders: if entity { riders(c) } else { 0 },
    }
}

/// Applies `edits` to an object's data as the game keeps it at
/// `data_version` (the chunk's); `world_version` decides which items there
/// are. Refuses what the game would not keep, changing nothing then.
pub fn apply_edits(
    data: &mut Compound,
    edits: &[ObjectEdit],
    data_version: i32,
    world_version: i32,
) -> Result<()> {
    let mut next = data.clone();
    let carried = bedrock_record(data).is_some();
    for e in edits {
        if carried {
            bedrock::apply_one(&mut next, e, data_version, world_version)?;
        } else {
            apply_one(&mut next, e, data_version, world_version)?;
        }
    }
    // A spawner's delays are judged together, as one change may set both.
    spawner::check(bedrock_record(&next).unwrap_or(&next))?;
    *data = next;
    Ok(())
}

fn apply_one(c: &mut Compound, e: &ObjectEdit, dv: i32, world_version: i32) -> Result<()> {
    let id = c.get_str("id").unwrap_or("").to_owned();
    match e {
        ObjectEdit::Name(None) => {
            c.remove("CustomName");
        }
        ObjectEdit::Name(Some(line)) => {
            check_line(line, "The name", world_version)?;
            if line.text.is_empty() {
                c.remove("CustomName");
            } else {
                c.insert("CustomName", text_at(line, dv));
            }
        }
        ObjectEdit::SetItem { slot, id: item, count } => {
            let stack = new_stack(item, *count, dv, world_version)?;
            match slot {
                Slot::Container(n) => put_in_container(c, *n, stack)?,
                Slot::Equipment(g) => {
                    wears_check(&id, world_version)?;
                    equipment::put(c, *g, dv, Some(stack))?;
                }
            }
        }
        ObjectEdit::ItemCount { slot, count } => {
            with_slot(c, *slot, dv, world_version, |stack| {
                let item = stack.get_str("id").unwrap_or("").to_owned();
                let most = cubit_registry::item(world_version, &item).map_or(64, |i| i.max_stack);
                if *count == 0 || *count > most {
                    return Err(data_error(format!("a stack of {item} holds 1 to {most}, not {count}")));
                }
                if stack.contains_key("Count") {
                    stack.insert(
                        "Count",
                        Tag::Byte(i8::try_from(*count).map_err(|_| data_error("a count beyond a byte"))?),
                    );
                } else {
                    stack.insert("count", Tag::Int(i32::from(*count)));
                }
                Ok(())
            })?;
        }
        ObjectEdit::ItemDetails { slot, details } => {
            if details.is_empty() {
                return Err(data_error("the item change changes nothing"));
            }
            with_slot(c, *slot, dv, world_version, |stack| {
                crate::item_data::apply_details(stack, details, dv, world_version)
            })?;
        }
        ObjectEdit::RemoveItem { slot: Slot::Container(slot) } => {
            let list = items_mut(c)?;
            let before = list.len();
            list.retain(|t| t.as_compound().and_then(|s| s.get_i64("Slot")) != Some(i64::from(*slot)));
            if list.len() == before {
                return Err(data_error(format!("slot {slot} is empty")));
            }
        }
        ObjectEdit::RemoveItem { slot: Slot::Equipment(g) } => {
            wears_check(&id, world_version)?;
            if !equipment::holds(c, *g, dv) {
                return Err(data_error(format!("the {} slot is empty", g.name())));
            }
            equipment::put(c, *g, dv, None)?;
        }
        ObjectEdit::Health(h) => equipment::set_health(c, *h, world_version)?,
        ObjectEdit::SpawnerMob(mob) => spawner::set_java_mob(c, mob, dv, world_version)?,
        ObjectEdit::SpawnerValue { key, value } => spawner::set_value(c, *key, *value)?,
        ObjectEdit::SignLines { back, lines } => {
            sign_check(&id, *back, dv)?;
            if lines.len() != 4 {
                return Err(data_error("a sign side has four lines"));
            }
            for l in lines {
                check_line(l, "A sign's line", world_version)?;
            }
            if dv >= SIGN_SIDES_FORM {
                let side = side_mut(c, *back, dv)?;
                let mut list = List::empty(TagKind::End);
                for l in lines {
                    list.push(sign_text(l, dv)).map_err(|e| data_error(e.to_string()))?;
                }
                side.insert("messages", Tag::List(list));
                // The game shows the filtered lines to players who filter: they would hide the new ones.
                side.remove("filtered_messages");
            } else {
                for (i, l) in lines.iter().enumerate() {
                    c.insert(format!("Text{}", i + 1).as_str(), sign_text(l, dv));
                }
            }
        }
        ObjectEdit::SignColor { back, color } => {
            sign_check(&id, *back, dv)?;
            if !DYES.contains(&color.as_str()) {
                return Err(data_error(format!("{color} is not a dye colour")));
            }
            if dv >= SIGN_SIDES_FORM {
                side_mut(c, *back, dv)?.insert("color", Tag::String(color.as_str().into()));
            } else {
                c.insert("Color", Tag::String(color.as_str().into()));
            }
        }
        ObjectEdit::SignGlowing { back, glowing } => {
            sign_check(&id, *back, dv)?;
            if dv < GLOWING_FORM {
                return Err(data_error("glowing signs came with 1.17; this world is older"));
            }
            let v = Tag::Byte(i8::from(*glowing));
            if dv >= SIGN_SIDES_FORM {
                side_mut(c, *back, dv)?.insert("has_glowing_text", v);
            } else {
                c.insert("GlowingText", v);
            }
        }
        ObjectEdit::SignWaxed(waxed) => {
            sign_check(&id, false, dv)?;
            if dv < SIGN_SIDES_FORM {
                return Err(data_error("waxed signs came with 1.20; this world is older"));
            }
            c.insert("is_waxed", Tag::Byte(i8::from(*waxed)));
        }
        ObjectEdit::Position(p) => {
            if !c.contains_key("Pos") {
                return Err(data_error("only an entity has a place to move"));
            }
            if p.iter().any(|v| !v.is_finite())
                || !(-30_000_000.0..=30_000_000.0).contains(&p[0])
                || !(-30_000_000.0..=30_000_000.0).contains(&p[2])
            {
                return Err(data_error("a place is within the world border's 30 million blocks"));
            }
            c.insert(
                "Pos",
                Tag::List(
                    List::from_items(p.iter().map(|v| Tag::Double(*v)).collect())
                        .map_err(|e| data_error(e.to_string()))?,
                ),
            );
        }
        ObjectEdit::Rotation(r) => {
            if !c.contains_key("Rotation") {
                return Err(data_error("only an entity faces a way"));
            }
            if r.iter().any(|v| !v.is_finite()) || !(-90.0..=90.0).contains(&r[1]) {
                return Err(data_error("looking up or down is -90 to 90 degrees"));
            }
            let yaw = (r[0] + 180.0).rem_euclid(360.0) - 180.0;
            c.insert(
                "Rotation",
                Tag::List(
                    List::from_items(vec![Tag::Float(yaw), Tag::Float(r[1])])
                        .map_err(|e| data_error(e.to_string()))?,
                ),
            );
        }
        ObjectEdit::Raw(edits) => {
            let mut root = Tag::Compound(std::mem::take(c));
            let applied = crate::raw_data::apply_raw_to(&mut root, edits);
            *c = match root {
                Tag::Compound(done) => done,
                _ => return Err(data_error("the object's data stays a compound")),
            };
            applied?;
        }
    }
    Ok(())
}

/// A sign's line as the game writes it: an empty, unstyled line as `""`
/// (JSON text before 1.21.5, plain text since), any other as [`text_at`].
fn sign_text(line: &TextLine, dv: i32) -> Tag {
    if line.text.is_empty() && line.color.is_none() && !line.bold {
        let blank = if dv >= crate::item_data::NBT_TEXT_FORM { "" } else { "\"\"" };
        return Tag::String(blank.into());
    }
    text_at(line, dv)
}

/// The dye colours a sign takes, as the game names them.
pub(crate) const DYES: [&str; 16] = [
    "white",
    "orange",
    "magenta",
    "light_blue",
    "yellow",
    "lime",
    "pink",
    "gray",
    "light_gray",
    "cyan",
    "purple",
    "blue",
    "brown",
    "green",
    "red",
    "black",
];

/// A new stack of `count` of `item`, in the form of `dv`, without a slot.
fn new_stack(item: &str, count: u8, dv: i32, world_version: i32) -> Result<Compound> {
    let most = cubit_registry::item(world_version, item)
        .map(|i| i.max_stack)
        .ok_or_else(|| data_error(format!("{item} is not an item of this world's version")))?;
    if count == 0 || count > most {
        return Err(data_error(format!("a stack of {item} holds 1 to {most}, not {count}")));
    }
    let mut stack = Compound::new();
    stack.insert("id", Tag::String(item.into()));
    if dv >= COUNT_FORM {
        stack.insert("count", Tag::Int(i32::from(count)));
    } else {
        stack.insert(
            "Count",
            Tag::Byte(i8::try_from(count).map_err(|_| data_error("a count beyond a byte"))?),
        );
    }
    Ok(stack)
}

/// Puts `stack` in a container's slot, replacing what was there, the list
/// kept in slot order as the game keeps it.
fn put_in_container(c: &mut Compound, slot: u8, stack: Compound) -> Result<()> {
    let id = c.get_str("id").unwrap_or("").to_owned();
    check_slot(slot, slots_of(&id)?)?;
    let mut stack = stack;
    // The slot first, as the game writes a container's stack.
    let mut with_slot = Compound::new();
    with_slot.insert("Slot", Tag::Byte(i8::try_from(slot).unwrap_or(0)));
    for (k, v) in stack.iter() {
        with_slot.insert(k.to_string_lossy().as_ref(), v.clone());
    }
    stack = with_slot;
    let list = items_mut(c)?;
    let slot_of = |t: &Tag| t.as_compound().and_then(|s| s.get_i64("Slot"));
    list.retain(|t| slot_of(t) != Some(i64::from(slot)));
    let at = list.iter().position(|t| slot_of(t).is_some_and(|s| s > i64::from(slot))).unwrap_or(list.len());
    list.insert(at, Tag::Compound(stack)).map_err(|e| data_error(e.to_string()))?;
    Ok(())
}

fn wears_check(id: &str, world_version: i32) -> Result<()> {
    if equipment::wears(id, world_version) {
        Ok(())
    } else {
        Err(data_error(format!("{id} wears and holds nothing")))
    }
}

/// Runs `change` on the stack in a slot; an empty slot is an error.
fn with_slot(
    c: &mut Compound,
    slot: Slot,
    dv: i32,
    world_version: i32,
    change: impl FnOnce(&mut Compound) -> Result<()>,
) -> Result<()> {
    match slot {
        Slot::Container(n) => with_stack(c, n, change),
        Slot::Equipment(g) => {
            wears_check(c.get_str("id").unwrap_or(""), world_version)?;
            equipment::with_stack(c, g, dv, change)
        }
    }
}

fn slots_of(id: &str) -> Result<u8> {
    container_slots(id).ok_or_else(|| data_error(format!("{id} holds no items Cubit edits as slots")))
}

fn check_slot(slot: u8, slots: u8) -> Result<()> {
    if slot >= slots {
        return Err(data_error(format!("slot {slot} is not one of its {slots}")));
    }
    Ok(())
}

fn items_mut(c: &mut Compound) -> Result<&mut List> {
    let id = c.get_str("id").unwrap_or("").to_owned();
    slots_of(&id)?;
    if !matches!(c.get("Items"), Some(Tag::List(_))) {
        c.insert("Items", Tag::List(List::empty(TagKind::Compound)));
    }
    match c.get_mut("Items") {
        Some(Tag::List(l)) => Ok(l),
        _ => Err(data_error("Items is not a list")),
    }
}

/// Runs `change` on the stack in a slot; an empty slot is an error, so a
/// stale page cannot change what the game has put there since.
fn with_stack(c: &mut Compound, slot: u8, change: impl FnOnce(&mut Compound) -> Result<()>) -> Result<()> {
    let list = items_mut(c)?;
    let gone = || data_error(format!("slot {slot} is empty"));
    let i = list
        .iter()
        .position(|t| t.as_compound().and_then(|s| s.get_i64("Slot")) == Some(i64::from(slot)))
        .ok_or_else(gone)?;
    let mut item = list.get_mut(i).ok_or_else(gone)?;
    change(item.as_compound_mut().ok_or_else(gone)?)
}

fn sign_check(id: &str, back: bool, dv: i32) -> Result<()> {
    if !is_sign(id) {
        return Err(data_error(format!("{id} is not a sign")));
    }
    if back && dv < SIGN_SIDES_FORM {
        return Err(data_error("signs have a back side from 1.20 on; this world is older"));
    }
    Ok(())
}

/// A sign side's compound, made as the game makes a new one where missing.
fn side_mut(c: &mut Compound, back: bool, dv: i32) -> Result<&mut Compound> {
    let key = if back { "back_text" } else { "front_text" };
    if !matches!(c.get(key), Some(Tag::Compound(_))) {
        let mut side = Compound::new();
        side.insert("has_glowing_text", Tag::Byte(0));
        side.insert("color", Tag::String("black".into()));
        // An empty line as the game writes one: JSON text before 1.21.5, plain text since.
        let blank = if dv >= crate::item_data::NBT_TEXT_FORM { "" } else { "\"\"" };
        let mut empty = List::empty(TagKind::End);
        for _ in 0..4 {
            empty.push(Tag::String(blank.into())).map_err(|e| data_error(e.to_string()))?;
        }
        side.insert("messages", Tag::List(empty));
        c.insert(key, Tag::Compound(side));
    }
    match c.get_mut(key) {
        Some(Tag::Compound(s)) => Ok(s),
        _ => Err(data_error("the sign's side is not a compound")),
    }
}

/// How many of each kind the filter would remove from `entities`, riders
/// counted with their own kind.
pub fn removal_counts<'a>(
    entities: impl IntoIterator<Item = &'a Compound>,
    filter: &RemoveFilter,
) -> BTreeMap<String, u64> {
    fn add(c: &Compound, out: &mut BTreeMap<String, u64>) {
        // A Bedrock entity by its kind, not the wrapper the stage carries it in.
        *out.entry(kind_of(c, None)).or_default() += 1;
        for p in c.get_list("Passengers").into_iter().flat_map(List::iter).filter_map(Tag::as_compound) {
            add(p, out);
        }
    }
    let mut out = BTreeMap::new();
    for e in entities {
        if filter.removes(e) {
            add(e, &mut out);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(snbt: &str) -> Compound {
        match cubit_nbt::snbt::parse(snbt).unwrap() {
            Tag::Compound(c) => c,
            _ => panic!("not a compound"),
        }
    }

    fn lines(a: &str, b: &str) -> Vec<TextLine> {
        vec![TextLine::plain(a), TextLine::plain(b), TextLine::plain(""), TextLine::plain("")]
    }

    #[test]
    fn signs_take_the_form_of_their_version() {
        // 1.19.4: Text1 to Text4 as JSON, one side, Color and GlowingText.
        let mut old = c(
            r#"{id:"minecraft:sign",x:0,y:0,z:0,Text1:'""',Text2:'""',Text3:'""',Text4:'""',Color:"black",GlowingText:0b}"#,
        );
        apply_edits(
            &mut old,
            &[
                ObjectEdit::SignLines { back: false, lines: lines("Hi", "there") },
                ObjectEdit::SignColor { back: false, color: "red".into() },
                ObjectEdit::SignGlowing { back: false, glowing: true },
            ],
            3337,
            3337,
        )
        .unwrap();
        assert_eq!(old.get_str("Text1"), Some(r#"{"text":"Hi"}"#));
        assert_eq!((old.get_str("Color"), old.get("GlowingText")), (Some("red"), Some(&Tag::Byte(1))));
        assert!(
            apply_edits(&mut old.clone(), &[ObjectEdit::SignWaxed(true)], 3337, 3337).is_err(),
            "no wax before 1.20"
        );
        assert!(
            apply_edits(
                &mut old.clone(),
                &[ObjectEdit::SignLines { back: true, lines: lines("a", "b") }],
                3337,
                3337
            )
            .is_err(),
            "no back before 1.20"
        );
        // 1.21.4: sides of JSON messages; the filtered lines go.
        let mut mid = c(
            r#"{id:"minecraft:sign",x:0,y:0,z:0,is_waxed:0b,front_text:{messages:['""','""','""','""'],filtered_messages:['""','""','""','""'],color:"black",has_glowing_text:0b}}"#,
        );
        apply_edits(
            &mut mid,
            &[
                ObjectEdit::SignLines { back: true, lines: lines("Back", "") },
                ObjectEdit::SignLines { back: false, lines: lines("Front", "") },
                ObjectEdit::SignWaxed(true),
            ],
            4189,
            4189,
        )
        .unwrap();
        let front = mid.get_compound("front_text").unwrap();
        assert_eq!(
            front.get_list("messages").unwrap().iter().next(),
            Some(&Tag::String(r#"{"text":"Front"}"#.into()))
        );
        assert!(!front.contains_key("filtered_messages"));
        let back = mid.get_compound("back_text").unwrap();
        assert_eq!(
            back.get_list("messages").unwrap().iter().nth(1),
            Some(&Tag::String("\"\"".into())),
            "a new side as the game makes one"
        );
        assert_eq!(mid.get("is_waxed"), Some(&Tag::Byte(1)));
        // 1.21.5 on: NBT text, plain lines as strings.
        let mut new = c(
            r#"{id:"minecraft:sign",x:0,y:0,z:0,front_text:{messages:["","","",""],color:"black",has_glowing_text:0b}}"#,
        );
        apply_edits(
            &mut new,
            &[ObjectEdit::SignLines { back: false, lines: lines("Plain", "") }],
            4671,
            4671,
        )
        .unwrap();
        assert_eq!(
            new.get_compound("front_text").unwrap().get_list("messages").unwrap().iter().next(),
            Some(&Tag::String("Plain".into()))
        );
        assert_eq!(sign_lines(&new, false, 4671)[0].text, "Plain");
        assert!(
            apply_edits(
                &mut new.clone(),
                &[ObjectEdit::SignColor { back: false, color: "#ff0000".into() }],
                4671,
                4671
            )
            .is_err(),
            "a sign takes dyes"
        );
    }

    #[test]
    fn container_slots_take_the_stack_form_and_the_rest_is_kept() {
        let mut chest = c(
            r#"{id:"minecraft:chest",x:0,y:0,z:0,Lock:"key",Items:[{Slot:0b,id:"minecraft:stone",count:3},{Slot:5b,id:"minecraft:dirt",count:1}]}"#,
        );
        apply_edits(
            &mut chest,
            &[
                ObjectEdit::SetItem { slot: Slot::Container(2), id: "minecraft:diamond".into(), count: 12 },
                ObjectEdit::ItemCount { slot: Slot::Container(0), count: 64 },
                ObjectEdit::RemoveItem { slot: Slot::Container(5) },
                ObjectEdit::Name(Some(TextLine::plain("Armory"))),
            ],
            4671,
            4671,
        )
        .unwrap();
        let items: Vec<_> = chest.get_list("Items").unwrap().iter().map(cubit_nbt::snbt::to_snbt).collect();
        assert_eq!(
            items,
            [
                r#"{Slot: 0b, id: "minecraft:stone", count: 64}"#,
                r#"{Slot: 2b, id: "minecraft:diamond", count: 12}"#
            ]
        );
        assert_eq!(chest.get_str("Lock"), Some("key"), "kept");
        assert_eq!(chest.get("CustomName"), Some(&Tag::String("Armory".into())));
        // Before 1.20.5: Count as a byte; a name as JSON.
        let mut old = c(r#"{id:"minecraft:barrel",x:0,y:0,z:0,Items:[]}"#);
        apply_edits(
            &mut old,
            &[
                ObjectEdit::SetItem { slot: Slot::Container(26), id: "minecraft:apple".into(), count: 2 },
                ObjectEdit::Name(Some(TextLine::plain("B"))),
            ],
            3700,
            3700,
        )
        .unwrap();
        assert_eq!(
            cubit_nbt::snbt::to_snbt(old.get_list("Items").unwrap().iter().next().unwrap()),
            r#"{Slot: 26b, id: "minecraft:apple", Count: 2b}"#
        );
        assert_eq!(old.get_str("CustomName"), Some(r#"{"text":"B"}"#));
        // Refused, and nothing changed: a slot past the chest, a stack too big, an empty slot.
        let before = chest.clone();
        for bad in [
            ObjectEdit::SetItem { slot: Slot::Container(27), id: "minecraft:stone".into(), count: 1 },
            ObjectEdit::SetItem { slot: Slot::Container(1), id: "minecraft:ender_pearl".into(), count: 64 },
            ObjectEdit::ItemCount { slot: Slot::Container(9), count: 1 },
        ] {
            assert!(apply_edits(&mut chest, &[ObjectEdit::Name(None), bad], 4671, 4671).is_err());
            assert_eq!(chest, before);
        }
    }

    #[test]
    fn bedrock_records_are_named_by_their_kind() {
        let cart = c(
            r#"{id:"cubit:bedrock_entity",Pos:[1.0d,2.0d,3.0d],bedrock:{identifier:"minecraft:chest_minecart",LootTable:"loot_tables/chests/abandoned_mineshaft.json",CustomName:"Cart"}}"#,
        );
        let i = info(ObjectKey::Entity(1), &cart, [1.0, 2.0, 3.0], 4790, None);
        assert_eq!(
            (i.id.as_str(), i.name.as_deref(), i.summary.as_str()),
            ("minecraft:chest_minecart", Some("Cart"), "loot table chests/abandoned_mineshaft")
        );
        let spawner = c(r#"{id:"cubit:bedrock_block_entity",bedrock:{id:"MobSpawner",x:0,y:0,z:0}}"#);
        assert_eq!(kind_of(&spawner, Some("minecraft:spawner")), "minecraft:mob_spawner");
        let chest = c(
            r#"{id:"cubit:bedrock_block_entity",bedrock:{id:"Chest",Items:[{Count:1b,Damage:0s,Name:"minecraft:stone",Slot:0b,WasPickedUp:0b}]}}"#,
        );
        let i = info(ObjectKey::Block([0, 0, 0]), &chest, [0.0; 3], 4790, Some("minecraft:chest"));
        assert_eq!((i.id.as_str(), i.summary.as_str()), ("minecraft:chest", "1 stack"));
        assert_eq!(kind_of(&c(r#"{id:"minecraft:chest"}"#), None), "minecraft:chest", "Java ids as they are");
    }

    #[test]
    fn removal_spares_what_butcher_spares() {
        let f = RemoveFilter::default();
        let zombie = c(r#"{id:"minecraft:zombie"}"#);
        assert!(f.removes(&zombie));
        assert!(!f.removes(&c(r#"{id:"minecraft:zombie",CustomName:"Bob"}"#)), "named");
        assert!(!f.removes(&c(r#"{id:"minecraft:wolf",Owner:[I;1,2,3,4]}"#)), "a pet");
        assert!(!f.removes(&c(r#"{id:"minecraft:horse",Tame:1b}"#)), "a tamed horse");
        assert!(!f.removes(&c(r#"{id:"minecraft:villager"}"#)), "a villager");
        assert!(!f.removes(&c(r#"{id:"minecraft:armor_stand"}"#)), "a thing: not a mob");
        assert!(!f.removes(&c(r#"{id:"minecraft:item"}"#)), "a drop");
        let all = RemoveFilter {
            drops: true,
            things: true,
            keep_named: false,
            keep_tamed: false,
            keep_villagers: false,
            ..RemoveFilter::default()
        };
        for id in ["armor_stand", "item", "villager", "oak_chest_boat", "text_display"] {
            assert!(all.removes(&c(&format!(r#"{{id:"minecraft:{id}"}}"#))), "{id}");
        }
        // Bedrock: by the record's kind, name and owner.
        let cow = c(r#"{id:"cubit:bedrock_entity",bedrock:{identifier:"minecraft:cow",OwnerNew:-1L}}"#);
        let daisy =
            c(r#"{id:"cubit:bedrock_entity",bedrock:{identifier:"minecraft:cow",CustomName:"Daisy"}}"#);
        let pet =
            c(r#"{id:"cubit:bedrock_entity",bedrock:{identifier:"minecraft:wolf",OwnerNew:-4294967295L}}"#);
        let trader = c(r#"{id:"cubit:bedrock_entity",bedrock:{identifier:"minecraft:villager_v2"}}"#);
        assert_eq!(
            removal_counts([&cow, &daisy, &pet, &trader], &f).into_iter().collect::<Vec<_>>(),
            [("minecraft:cow".to_owned(), 1)]
        );
        let only = RemoveFilter { kinds: Some(vec!["minecraft:skeleton".into()]), ..RemoveFilter::default() };
        assert!(!only.removes(&zombie));
        let riders = c(r#"{id:"minecraft:spider",Passengers:[{id:"minecraft:skeleton"}]}"#);
        let counts = removal_counts([&riders, &zombie], &f);
        assert_eq!(
            counts.into_iter().collect::<Vec<_>>(),
            [
                ("minecraft:skeleton".to_owned(), 1),
                ("minecraft:spider".to_owned(), 1),
                ("minecraft:zombie".to_owned(), 1)
            ]
        );
    }
}
