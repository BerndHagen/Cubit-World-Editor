//! One player's saved data, to show and change: where they are, their
//! state and abilities, and what they carry.
//!
//! A player is named by the file the game loads them from, as
//! [`crate::players::Player::file`] gives it: `level.dat` for the host of a
//! singleplayer world before 26.1 (their data is `Data.Player` there), else
//! `playerdata/<uuid>.dat`, since 26.1 `players/data/<uuid>.dat`.
//!
//! Each value is found where it is, as in [`crate::world_data`], and written
//! back in the type it was stored as. What changed over the versions:
//!
//! - The dimension is a number before 1.16 (0, -1, 1), a name since.
//! - Items keep their count as `Count`, a byte, before 1.20.5, and as
//!   `count`, an int, since; their extra data is `tag` before, `components`
//!   since. Cubit shows and changes a stack's name, lore, enchantments,
//!   damage and unbreakable flag ([`crate::item_data`]) and keeps the rest.
//! - Before 1.21.5 armour and the off hand are slots of `Inventory`: 100 to
//!   103 the feet to the head, -106 the off hand. Since, they are items of
//!   the `equipment` compound under `head`, `chest`, `legs`, `feet` and
//!   `offhand`, and `Inventory` holds only slots 0 to 35.
//!
//! A stack Cubit puts in a slot is new: the item's id and a count no larger
//! than the version's stack size for it ([`cubit_registry::item`]), in the
//! form the file already uses, else the form of the file's data version
//! (the game upgrades a player's data from that version when it loads
//! them). What is allowed is the world's version's: its items, stack
//! sizes and enchantments.

use cubit_nbt::Tag;

use crate::Result;
use crate::item_data::{DetailsEdit, ItemDetails};
use crate::world_data::{Encoding, Files, Value, data_error, decode, encode, walk, walk_mut};

/// Where an item is kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Container {
    /// The inventory: the hotbar (slots 0 to 8), the 27 slots above it
    /// (9 to 35), armour and the off hand.
    Inventory,
    /// The ender chest, slots 0 to 26.
    EnderChest,
}

impl Container {
    pub fn name(self) -> &'static str {
        match self {
            Self::Inventory => "inventory",
            Self::EnderChest => "ender_chest",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "inventory" => Some(Self::Inventory),
            "ender_chest" => Some(Self::EnderChest),
            _ => None,
        }
    }
}

/// The armour and off-hand slots by name, with their number in `Inventory`
/// before 1.21.5.
pub const EQUIPMENT_SLOTS: [(&str, i8); 5] =
    [("head", 103), ("chest", 102), ("legs", 101), ("feet", 100), ("offhand", -106)];

/// An item stack in a slot.
#[derive(Clone, Debug, PartialEq)]
pub struct ItemStack {
    pub container: Container,
    /// `0` to `35` (or `26` in the ender chest), or an equipment slot's name.
    pub slot: String,
    /// Such as `minecraft:diamond_sword`.
    pub id: String,
    pub count: i64,
    /// The keys of the stack's extra data: its `components` since 1.20.5,
    /// its `tag` before, such as `minecraft:enchantments` or `display`.
    pub extra: Vec<String>,
    /// What Cubit shows and changes of the extra data.
    pub details: ItemDetails,
}

/// One value of a player, where it was found.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerValue {
    /// Such as `health`; see [`value_keys`].
    pub key: &'static str,
    pub value: Value,
    pub editable: bool,
}

/// What [`read_player`] finds.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerData {
    /// As given: `level.dat` or the player's own file.
    pub file: String,
    pub values: Vec<PlayerValue>,
    pub items: Vec<ItemStack>,
    /// True when armour and the off hand are kept in `equipment` (1.21.5 on).
    pub equipment_compound: bool,
    /// Where they come back after dying; none for the world spawn.
    pub respawn: Option<crate::respawn::Respawn>,
    /// False where Cubit reads the player only (a Bedrock world's, yet).
    pub editable: bool,
}

impl PlayerData {
    pub fn value(&self, key: &str) -> Option<&Value> {
        self.values.iter().find(|v| v.key == key).map(|v| &v.value)
    }
}

/// A value's place under the player's compound, its encoding, whether it is
/// shown only, and the range a number must be in.
struct Field {
    key: &'static str,
    path: &'static [&'static str],
    encoding: Encoding,
    read_only: bool,
    range: Option<(f64, f64)>,
}

const fn field(
    key: &'static str,
    path: &'static [&'static str],
    encoding: Encoding,
    range: Option<(f64, f64)>,
) -> Field {
    Field { key, path, encoding, read_only: false, range }
}

const fn shown(key: &'static str, path: &'static [&'static str]) -> Field {
    Field { key, path, encoding: Encoding::Plain, read_only: true, range: None }
}

/// As far as the game lets an entity go: the world border's largest size.
const HORIZONTAL: Option<(f64, f64)> = Some((-30_000_000.0, 30_000_000.0));
const VERTICAL: Option<(f64, f64)> = Some((-20_000_000.0, 20_000_000.0));

use Encoding::{Element, Flag, Plain};

/// The values Cubit reads and writes, in the order the page shows them.
/// The ranges are the game's: it keeps food 0 to 20, experience progress
/// below 1 and the selected slot in the hotbar; health above the player's
/// maximum is lowered by the game when the player joins.
const FIELDS: &[Field] = &[
    field("pos_x", &["Pos"], Element(0), HORIZONTAL),
    field("pos_y", &["Pos"], Element(1), VERTICAL),
    field("pos_z", &["Pos"], Element(2), HORIZONTAL),
    field("yaw", &["Rotation"], Element(0), Some((-360.0, 360.0))),
    field("pitch", &["Rotation"], Element(1), Some((-90.0, 90.0))),
    shown("dimension", &["Dimension"]),
    field("game_mode", &["playerGameType"], Plain, Some((0.0, 3.0))),
    field("health", &["Health"], Plain, Some((0.0, 1024.0))),
    field("food", &["foodLevel"], Plain, Some((0.0, 20.0))),
    field("saturation", &["foodSaturationLevel"], Plain, Some((0.0, 20.0))),
    field("xp_level", &["XpLevel"], Plain, Some((0.0, 21_863.0))),
    field("xp_progress", &["XpP"], Plain, Some((0.0, 0.999_999))),
    shown("xp_total", &["XpTotal"]),
    field("air", &["Air"], Plain, Some((-20.0, 300.0))),
    field("selected_slot", &["SelectedItemSlot"], Plain, Some((0.0, 8.0))),
    field("may_fly", &["abilities", "mayfly"], Flag, None),
    field("flying", &["abilities", "flying"], Flag, None),
    field("instabuild", &["abilities", "instabuild"], Flag, None),
    field("invulnerable", &["abilities", "invulnerable"], Flag, None),
    field("may_build", &["abilities", "mayBuild"], Flag, None),
    field("walk_speed", &["abilities", "walkSpeed"], Plain, Some((0.0, 1.0))),
    field("fly_speed", &["abilities", "flySpeed"], Plain, Some((0.0, 1.0))),
];

/// Every place a player's value is kept under their compound, as `(key,
/// path)`, the path's last part an element's index for `Pos` and
/// `Rotation`: for the Raw data view to name the tags the Player page edits.
pub(crate) fn value_places() -> impl Iterator<Item = (&'static str, Vec<String>)> {
    FIELDS.iter().map(|f| {
        let mut path: Vec<String> = f.path.iter().map(|s| (*s).to_owned()).collect();
        if let Encoding::Element(i) = f.encoding {
            path.push(i.to_string());
        }
        (f.key, path)
    })
}

/// The values Cubit knows, with whether each can be changed.
pub fn value_keys() -> impl Iterator<Item = (&'static str, bool)> {
    FIELDS.iter().map(|f| (f.key, !f.read_only))
}

/// The path to the player's compound in `file`, if `file` names a player:
/// `level.dat` (the host before 26.1) or a player file in the folder of
/// either layout. Anything else, such as a path that leaves the world, is
/// refused.
fn root_of(file: &str) -> Result<&'static [&'static str]> {
    if file == "level.dat" {
        return Ok(&["Data", "Player"]);
    }
    let named = ["playerdata/", "players/data/"].iter().any(|folder| {
        file.strip_prefix(folder)
            .and_then(|f| f.strip_suffix(".dat"))
            .is_some_and(|uuid| crate::players::parse_uuid(uuid).is_some())
    });
    // Up to 1.7.5 by the player's name.
    let named = named
        || file
            .strip_prefix("players/")
            .and_then(|f| f.strip_suffix(".dat"))
            .is_some_and(|name| !name.is_empty() && !name.contains(['/', '\\', ':']));
    if named { Ok(&[]) } else { Err(data_error(format!("{file} is not a player's file"))) }
}

fn player_tag<'f>(files: &'f mut Files<'_>, file: &str) -> Result<&'f mut Tag> {
    let root = root_of(file)?;
    let doc = files.doc(file)?.ok_or_else(|| data_error(format!("{file} is not there")))?;
    walk_mut(&mut doc.tag, root).ok_or_else(|| data_error(format!("{file} holds no player")))
}

/// Reads one player's values and items.
pub fn read_player(world: &std::path::Path, file: &str) -> Result<PlayerData> {
    let mut files = Files::new(world);
    let mut file_version = file_version(&mut files, file)?;
    let tag = player_tag(&mut files, file)?;
    // Of before 1.13: shown as 1.13.2 has them, and not changed (such a world is read only).
    let editable = file_version >= cubit_chunk::FLATTENING;
    if !editable && let Tag::Compound(c) = &mut *tag {
        cubit_datafix::legacy::player(c, file_version, &mut cubit_datafix::Report::default());
        file_version = cubit_datafix::legacy::FLATTENED;
    }
    let player = tag.as_compound().ok_or_else(|| data_error(format!("{file} holds no player")))?;
    let mut values = Vec::new();
    for f in FIELDS {
        let value = if f.key == "dimension" {
            crate::players::dimension(player).map(Value::Text)
        } else {
            walk(tag, f.path).and_then(|t| decode(t, f.encoding))
        };
        if let Some(value) = value {
            values.push(PlayerValue { key: f.key, value, editable: editable && !f.read_only });
        }
    }
    let equipment = player.get_compound("equipment");
    let mut items = Vec::new();
    for (key, container) in [("Inventory", Container::Inventory), ("EnderItems", Container::EnderChest)] {
        for item in player.get_list(key).map(|l| l.items()).unwrap_or_default() {
            let Some(c) = item.as_compound() else { continue };
            let Some(number) = c.get_i64("Slot") else { continue };
            let slot = match (container, number) {
                (Container::Inventory, 0..=35) | (Container::EnderChest, 0..=26) => number.to_string(),
                (Container::Inventory, n) => match EQUIPMENT_SLOTS.iter().find(|(_, s)| i64::from(*s) == n) {
                    Some((name, _)) => (*name).to_owned(),
                    None => continue,
                },
                _ => continue,
            };
            if let Some(stack) = stack(c, container, slot, file_version) {
                items.push(stack);
            }
        }
    }
    if let Some(equipment) = equipment {
        for (name, _) in EQUIPMENT_SLOTS {
            if let Some(stack) = equipment
                .get_compound(name)
                .and_then(|c| stack(c, Container::Inventory, name.to_owned(), file_version))
            {
                items.push(stack);
            }
        }
    }
    Ok(PlayerData {
        file: file.to_owned(),
        values,
        items,
        equipment_compound: equipment.is_some(),
        respawn: crate::respawn::read_respawn(player),
        editable,
    })
}

fn stack(
    c: &cubit_nbt::Compound,
    container: Container,
    slot: String,
    file_version: i32,
) -> Option<ItemStack> {
    let id = c.get_str("id")?.to_owned();
    let count = c.get_i64("count").or_else(|| c.get_i64("Count")).unwrap_or(1);
    let extra = c
        .get_compound("components")
        .or_else(|| c.get_compound("tag"))
        .map(|x| x.iter().map(|(k, _)| k.to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    let details = crate::item_data::read_details(c, file_version);
    Some(ItemStack { container, slot, id, count, extra, details })
}

/// The data version of a player's file: the version the game upgrades the
/// player's data from when it loads them, so the form their stacks are
/// written in. `level.dat` keeps it in `Data`, a player's own file at its
/// top; a file without one is taken to be of the world's version.
fn file_version(files: &mut Files<'_>, file: &str) -> Result<i32> {
    let world = crate::data_version(files.world())?.unwrap_or(0);
    let doc = files.doc(file)?.ok_or_else(|| data_error(format!("{file} is not there")))?;
    let path: &[&str] = if file == "level.dat" { &["Data", "DataVersion"] } else { &["DataVersion"] };
    Ok(walk(&doc.tag, path).and_then(Tag::as_i64).and_then(|v| i32::try_from(v).ok()).unwrap_or(world))
}

/// Sets one of the player's values in `files`, keeping its type.
pub(crate) fn set_value(files: &mut Files<'_>, file: &str, key: &str, value: &Value) -> Result<()> {
    let f = FIELDS
        .iter()
        .find(|f| f.key == key)
        .ok_or_else(|| data_error(format!("{key} is not a player value Cubit knows")))?;
    if f.read_only {
        return Err(data_error(format!("{key} is shown, not changed")));
    }
    if let Some((lo, hi)) = f.range {
        let n = match value {
            Value::Int(n) => whole(*n),
            Value::Float(x) => *x,
            _ => return Err(data_error(format!("{key} takes a number"))),
        };
        if !n.is_finite() || n < lo || n > hi {
            return Err(data_error(format!("{key} must be from {lo} to {hi}")));
        }
    }
    let tag = player_tag(files, file)?;
    let at = walk_mut(tag, f.path).ok_or_else(|| data_error(format!("this player has no {key}")))?;
    encode(at, f.encoding, value, key)
}

#[allow(clippy::cast_precision_loss)] // Ranges checked here are far below 2^53.
fn whole(n: i64) -> f64 {
    n as f64
}

/// The first data versions with `count` and `components` (1.20.5) and with
/// armour in `equipment` (1.21.5): for a player whose file shows neither.
pub(crate) const COUNT_FORM: i32 = 3837;
const EQUIPMENT_FORM: i32 = 4325;

/// Where a slot's stack is kept: an entry of `Inventory` or `EnderItems`
/// with its `Slot` number, or for armour and the off hand since 1.21.5 an
/// item of `equipment`.
enum Place {
    Listed { key: &'static str, number: i8 },
    Equipment(&'static str),
}

fn place(player: &cubit_nbt::Compound, container: Container, slot: &str, file_version: i32) -> Result<Place> {
    let bad = || data_error(format!("{slot} is not a slot of the {}", container.name()));
    if container == Container::EnderChest {
        let n: i8 = slot.parse().map_err(|_| bad())?;
        return if (0..=26).contains(&n) {
            Ok(Place::Listed { key: "EnderItems", number: n })
        } else {
            Err(bad())
        };
    }
    if let Some((name, number)) = EQUIPMENT_SLOTS.iter().find(|(name, _)| *name == slot) {
        let separate =
            player.contains_key("equipment") || (file_version >= EQUIPMENT_FORM && !listed_equipment(player));
        return Ok(if separate {
            Place::Equipment(name)
        } else {
            Place::Listed { key: "Inventory", number: *number }
        });
    }
    let n: i8 = slot.parse().map_err(|_| bad())?;
    if (0..=35).contains(&n) { Ok(Place::Listed { key: "Inventory", number: n }) } else { Err(bad()) }
}

/// True when armour or the off hand is kept in `Inventory`'s numbered slots.
fn listed_equipment(player: &cubit_nbt::Compound) -> bool {
    player.get_list("Inventory").is_some_and(|l| {
        l.iter()
            .any(|i| i.as_compound().and_then(|c| c.get_i64("Slot")).is_some_and(|s| s >= 100 || s == -106))
    })
}

/// True when the player's stacks keep `count` (1.20.5 on): as their file
/// already does, else as the file's data version does.
fn count_form(player: &cubit_nbt::Compound, file_version: i32) -> bool {
    let listed = ["Inventory", "EnderItems"].iter().filter_map(|k| player.get_list(k)).flat_map(|l| l.iter());
    let equipped = player.get_compound("equipment").into_iter().flat_map(|e| e.iter().map(|(_, t)| t));
    for stack in listed.chain(equipped).filter_map(Tag::as_compound) {
        if stack.contains_key("count") {
            return true;
        }
        if stack.contains_key("Count") {
            return false;
        }
    }
    file_version >= COUNT_FORM
}

/// The version's stack size for `id`, refusing an item the version lacks.
fn stack_size(data_version: i32, id: &str) -> Result<u8> {
    cubit_registry::item(data_version, id)
        .map(|i| i.max_stack)
        .ok_or_else(|| data_error(format!("{id} is not an item of this world's version")))
}

fn check_count(id: &str, count: u8, most: u8) -> Result<()> {
    if count == 0 || count > most {
        return Err(data_error(format!("a stack of {id} holds 1 to {most}, not {count}")));
    }
    Ok(())
}

/// Puts a new stack of `count` of `id` into a slot; what was there goes.
pub(crate) fn set_item(
    files: &mut Files<'_>,
    file: &str,
    container: Container,
    slot: &str,
    id: &str,
    count: u8,
) -> Result<()> {
    let world_version = crate::data_version(files.world())?.unwrap_or(0);
    check_count(id, count, stack_size(world_version, id)?)?;
    let file_version = file_version(files, file)?;
    let tag = player_tag(files, file)?;
    let player = tag.as_compound_mut().ok_or_else(|| data_error(format!("{file} holds no player")))?;
    let new_form = count_form(player, file_version);
    let place = place(player, container, slot, file_version)?;
    let mut stack = cubit_nbt::Compound::new();
    // Slot first, as the game writes a listed stack.
    if let Place::Listed { number, .. } = place {
        stack.insert("Slot", Tag::Byte(number));
    }
    stack.insert("id", Tag::String(id.into()));
    if new_form {
        stack.insert("count", Tag::Int(i32::from(count)));
    } else {
        // Stack sizes are at most 64: a byte holds them.
        stack.insert(
            "Count",
            Tag::Byte(i8::try_from(count).map_err(|_| data_error("a count beyond a byte"))?),
        );
    }
    match place {
        Place::Equipment(name) => {
            if !player.contains_key("equipment") {
                player.insert("equipment", Tag::Compound(cubit_nbt::Compound::new()));
            }
            let Some(Tag::Compound(equipment)) = player.get_mut("equipment") else {
                return Err(data_error("the player's equipment is not a compound"));
            };
            equipment.insert(name, Tag::Compound(stack));
        }
        Place::Listed { key, number } => {
            if !player.contains_key(key) {
                player.insert(key, Tag::List(cubit_nbt::List::empty(cubit_nbt::TagKind::Compound)));
            }
            let Some(Tag::List(list)) = player.get_mut(key) else {
                return Err(data_error(format!("the player's {key} is not a list")));
            };
            let slot_of = |t: &Tag| t.as_compound().and_then(|c| c.get_i64("Slot"));
            list.retain(|t| slot_of(t) != Some(i64::from(number)));
            // In slot order, as the game keeps the list.
            let at = list
                .iter()
                .position(|t| slot_of(t).is_some_and(|s| s > i64::from(number)))
                .unwrap_or(list.len());
            list.insert(at, Tag::Compound(stack)).map_err(|e| data_error(e.to_string()))?;
        }
    }
    Ok(())
}

/// Sets or clears a player's respawn point ([`crate::respawn`]).
pub(crate) fn set_respawn(
    files: &mut Files<'_>,
    file: &str,
    respawn: Option<&crate::respawn::Respawn>,
) -> Result<()> {
    let file_version = file_version(files, file)?;
    let tag = player_tag(files, file)?;
    let player = tag.as_compound_mut().ok_or_else(|| data_error(format!("{file} holds no player")))?;
    crate::respawn::write_respawn(player, respawn, file_version)
}

/// Runs `change` on the stack in a slot; an empty slot is an error, so a
/// stale page cannot change what the game has put there since.
fn with_stack(
    files: &mut Files<'_>,
    file: &str,
    container: Container,
    slot: &str,
    change: impl FnOnce(&mut cubit_nbt::Compound, i32) -> Result<()>,
) -> Result<()> {
    let file_version = file_version(files, file)?;
    let tag = player_tag(files, file)?;
    let player = tag.as_compound_mut().ok_or_else(|| data_error(format!("{file} holds no player")))?;
    let gone = || data_error(format!("the {} slot {slot} is empty", container.name()));
    match place(player, container, slot, file_version)? {
        Place::Equipment(name) => match player.get_mut("equipment") {
            Some(Tag::Compound(e)) => match e.get_mut(name) {
                Some(Tag::Compound(stack)) => change(stack, file_version),
                _ => Err(gone()),
            },
            _ => Err(gone()),
        },
        Place::Listed { key, number } => {
            let Some(Tag::List(list)) = player.get_mut(key) else { return Err(gone()) };
            let index = list
                .iter()
                .position(|t| t.as_compound().and_then(|c| c.get_i64("Slot")) == Some(i64::from(number)))
                .ok_or_else(gone)?;
            let mut item = list.get_mut(index).ok_or_else(gone)?;
            let stack = item.as_compound_mut().ok_or_else(gone)?;
            change(stack, file_version)
        }
    }
}

/// Changes the count of the stack in a slot, in the type it is kept in.
pub(crate) fn set_count(
    files: &mut Files<'_>,
    file: &str,
    container: Container,
    slot: &str,
    count: u8,
) -> Result<()> {
    let world_version = crate::data_version(files.world())?.unwrap_or(0);
    with_stack(files, file, container, slot, |stack, _| {
        let id = stack.get_str("id").ok_or_else(|| data_error("the stack has no item id"))?.to_owned();
        check_count(&id, count, stack_size(world_version, &id)?)?;
        if stack.contains_key("Count") {
            stack.insert(
                "Count",
                Tag::Byte(i8::try_from(count).map_err(|_| data_error("a count beyond a byte"))?),
            );
        } else {
            // The game leaves `count` out at 1 in some versions; Cubit writes it, as an int.
            stack.insert("count", Tag::Int(i32::from(count)));
        }
        Ok(())
    })
}

/// Changes the name, lore, enchantments, damage or unbreakable flag of the
/// stack in a slot ([`crate::item_data`]), keeping the rest of it.
pub(crate) fn set_details(
    files: &mut Files<'_>,
    file: &str,
    container: Container,
    slot: &str,
    edit: &DetailsEdit,
) -> Result<()> {
    if edit.is_empty() {
        return Err(data_error("the item change changes nothing"));
    }
    let world_version = crate::data_version(files.world())?.unwrap_or(0);
    with_stack(files, file, container, slot, |stack, file_version| {
        crate::item_data::apply_details(stack, edit, file_version, world_version)
    })
}

/// Takes the item out of a slot. An empty slot is an error, so a stale
/// page cannot remove what the game has put there since.
pub(crate) fn remove_item(files: &mut Files<'_>, file: &str, container: Container, slot: &str) -> Result<()> {
    let tag = player_tag(files, file)?;
    let player = tag.as_compound_mut().ok_or_else(|| data_error(format!("{file} holds no player")))?;
    let gone = || data_error(format!("the {} slot {slot} is empty", container.name()));
    let named = EQUIPMENT_SLOTS.iter().find(|(name, _)| *name == slot);
    if container == Container::Inventory
        && let Some((name, _)) = named
        && let Some(Tag::Compound(equipment)) = player.get_mut("equipment")
    {
        return equipment.remove(name).map(|_| ()).ok_or_else(gone);
    }
    let number: i64 = match named {
        Some((_, n)) if container == Container::Inventory => i64::from(*n),
        _ => slot.parse().map_err(|_| data_error(format!("{slot} is not a slot")))?,
    };
    let key = if container == Container::Inventory { "Inventory" } else { "EnderItems" };
    let Some(Tag::List(list)) = player.get_mut(key) else { return Err(gone()) };
    let before = list.len();
    list.retain(|item| item.as_compound().and_then(|c| c.get_i64("Slot")) != Some(number));
    if list.len() == before { Err(gone()) } else { Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world_data::{DataEdit, world_data_changes};
    use cubit_nbt::{Compound, Flavor, List, NamedTag};

    fn item(slot: i8, id: &str, count: Tag) -> Tag {
        let mut c = Compound::new();
        c.insert("Slot", Tag::Byte(slot));
        c.insert("id", Tag::String(id.into()));
        let key = if matches!(count, Tag::Byte(_)) { "Count" } else { "count" };
        c.insert(key, count);
        Tag::Compound(c)
    }

    fn list(items: Vec<Tag>) -> Tag {
        Tag::List(List::from_items(items).unwrap())
    }

    /// A player as 1.20.4 keeps one (old item form, armour in slots), and
    /// as 1.21.5 does (new form, armour in `equipment`).
    fn player(new_form: bool) -> Compound {
        let mut p = Compound::new();
        p.insert("Pos", list(vec![Tag::Double(1.5), Tag::Double(64.0), Tag::Double(-3.25)]));
        p.insert("Rotation", list(vec![Tag::Float(90.0), Tag::Float(10.0)]));
        p.insert(
            "Dimension",
            if new_form { Tag::String("minecraft:the_nether".into()) } else { Tag::Int(-1) },
        );
        p.insert("playerGameType", Tag::Int(0));
        p.insert("Health", Tag::Float(20.0));
        p.insert("foodLevel", Tag::Int(20));
        p.insert("XpLevel", Tag::Int(3));
        p.insert("Air", Tag::Short(300));
        let mut abilities = Compound::new();
        abilities.insert("mayfly", Tag::Byte(0));
        abilities.insert("walkSpeed", Tag::Float(0.1));
        p.insert("abilities", Tag::Compound(abilities));
        if new_form {
            p.insert("Inventory", list(vec![item(0, "minecraft:stone", Tag::Int(5))]));
            let mut eq = Compound::new();
            let mut head = Compound::new();
            head.insert("id", Tag::String("minecraft:iron_helmet".into()));
            head.insert("count", Tag::Int(1));
            eq.insert("head", Tag::Compound(head));
            p.insert("equipment", Tag::Compound(eq));
        } else {
            p.insert(
                "Inventory",
                list(vec![
                    item(0, "minecraft:stone", Tag::Byte(5)),
                    item(103, "minecraft:iron_helmet", Tag::Byte(1)),
                ]),
            );
        }
        p.insert("EnderItems", list(vec![item(4, "minecraft:diamond", Tag::Byte(2))]));
        p
    }

    fn world_with(name: &str, file: &str, player: Compound) -> std::path::PathBuf {
        world_at(name, file, player, 3700)
    }

    fn world_at(name: &str, file: &str, player: Compound, data_version: i32) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("cubit-player-data-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("playerdata")).unwrap();
        let mut data = Compound::new();
        data.insert("DataVersion", Tag::Int(data_version));
        let mut root = Compound::new();
        if file == "level.dat" {
            data.insert("Player", Tag::Compound(player));
        } else {
            let doc = NamedTag::new(Tag::Compound(player));
            std::fs::write(dir.join(file), cubit_nbt::to_vec(&doc, Flavor::Java).unwrap()).unwrap();
        }
        root.insert("Data", Tag::Compound(data));
        let doc = NamedTag::new(Tag::Compound(root));
        std::fs::write(dir.join("level.dat"), cubit_nbt::to_vec(&doc, Flavor::Java).unwrap()).unwrap();
        dir
    }

    const FILE: &str = "playerdata/7c0b1e5a-2d3f-4a6b-8c9d-0e1f2a3b4c55.dat";

    #[test]
    fn reads_both_item_forms_alike() {
        for new_form in [false, true] {
            let world = world_with(&format!("read{new_form}"), FILE, player(new_form));
            let p = read_player(&world, FILE).unwrap();
            assert_eq!(p.value("dimension"), Some(&Value::Text("minecraft:the_nether".into())));
            assert_eq!(p.value("pos_z"), Some(&Value::Float(-3.25)));
            assert_eq!(p.value("may_fly"), Some(&Value::Bool(false)));
            let slots: Vec<_> =
                p.items.iter().map(|i| (i.container, i.slot.as_str(), i.id.as_str(), i.count)).collect();
            assert!(slots.contains(&(Container::Inventory, "0", "minecraft:stone", 5)), "{slots:?}");
            assert!(slots.contains(&(Container::Inventory, "head", "minecraft:iron_helmet", 1)), "{slots:?}");
            assert!(slots.contains(&(Container::EnderChest, "4", "minecraft:diamond", 2)), "{slots:?}");
            assert_eq!(p.equipment_compound, new_form);
            std::fs::remove_dir_all(world).unwrap();
        }
    }

    #[test]
    fn writes_values_in_their_types_and_removes_items() {
        for new_form in [false, true] {
            let world = world_with(&format!("write{new_form}"), "level.dat", player(new_form));
            let edits = [
                DataEdit::PlayerValue {
                    file: "level.dat".into(),
                    key: "health".into(),
                    value: Value::Float(7.5),
                },
                DataEdit::PlayerValue {
                    file: "level.dat".into(),
                    key: "pos_y".into(),
                    value: Value::Int(80),
                },
                DataEdit::PlayerValue {
                    file: "level.dat".into(),
                    key: "may_fly".into(),
                    value: Value::Bool(true),
                },
                DataEdit::PlayerValue { file: "level.dat".into(), key: "air".into(), value: Value::Int(150) },
                DataEdit::PlayerRemoveItem {
                    file: "level.dat".into(),
                    container: Container::Inventory,
                    slot: "head".into(),
                },
                DataEdit::PlayerRemoveItem {
                    file: "level.dat".into(),
                    container: Container::EnderChest,
                    slot: "4".into(),
                },
                // A world setting in the same file: one write of level.dat.
                DataEdit::Setting { key: "name".into(), value: Value::Text("x".into()) },
            ];
            // The world has no LevelName: the setting is refused, so try without it first.
            assert!(world_data_changes(&world, &edits).is_err());
            let changes = world_data_changes(&world, &edits[..6]).unwrap();
            assert_eq!(changes.len(), 1, "level.dat is written once");
            let Some(cubit_session::Contents::Bytes(bytes)) = &changes[0].contents else { panic!("a write") };
            std::fs::write(world.join("level.dat"), bytes).unwrap();
            let p = read_player(&world, "level.dat").unwrap();
            assert_eq!(p.value("health"), Some(&Value::Float(7.5)));
            assert_eq!(p.value("pos_y"), Some(&Value::Float(80.0)));
            assert_eq!(p.value("may_fly"), Some(&Value::Bool(true)));
            assert_eq!(p.value("air"), Some(&Value::Int(150)));
            assert!(
                !p.items.iter().any(|i| i.slot == "head" || i.container == Container::EnderChest),
                "{:?}",
                p.items
            );
            assert!(p.items.iter().any(|i| i.slot == "0"));
            std::fs::remove_dir_all(world).unwrap();
        }
    }

    #[test]
    fn refuses_what_the_game_would_not_keep() {
        let world = world_with("refuse", FILE, player(true));
        let set = |key: &str, value: Value| {
            world_data_changes(&world, &[DataEdit::PlayerValue { file: FILE.into(), key: key.into(), value }])
        };
        assert!(set("food", Value::Int(21)).is_err());
        assert!(set("game_mode", Value::Int(4)).is_err());
        assert!(set("xp_total", Value::Int(1)).is_err(), "shown only");
        assert!(set("dimension", Value::Text("minecraft:overworld".into())).is_err(), "shown only");
        assert!(set("food", Value::Int(3)).is_ok());
        let remove = |slot: &str| {
            world_data_changes(
                &world,
                &[DataEdit::PlayerRemoveItem {
                    file: FILE.into(),
                    container: Container::Inventory,
                    slot: slot.into(),
                }],
            )
        };
        assert!(remove("7").is_err(), "an empty slot");
        for bad in ["../level.dat", "playerdata/x.dat", "region/r.0.0.mca"] {
            assert!(
                world_data_changes(
                    &world,
                    &[DataEdit::PlayerValue { file: bad.into(), key: "food".into(), value: Value::Int(3) }]
                )
                .is_err(),
                "{bad}"
            );
        }
        std::fs::remove_dir_all(world).unwrap();
    }

    /// Saves `edits` into the world and reads the player again.
    fn apply(world: &std::path::Path, file: &str, edits: &[DataEdit]) -> crate::Result<PlayerData> {
        let changes = world_data_changes(world, edits)?;
        let Some(cubit_session::Contents::Bytes(bytes)) = &changes[0].contents else { panic!("a write") };
        std::fs::write(world.join(file), bytes).unwrap();
        read_player(world, file)
    }

    fn stack_at<'p>(p: &'p PlayerData, container: Container, slot: &str) -> Option<(&'p str, i64)> {
        p.items.iter().find(|i| i.container == container && i.slot == slot).map(|i| (i.id.as_str(), i.count))
    }

    /// The raw player compound, to see the form a stack was written in.
    fn raw(world: &std::path::Path) -> Compound {
        let bytes = crate::read_nbt_bytes(&world.join(FILE)).unwrap();
        let doc = cubit_nbt::from_slice_prefix(&bytes, Flavor::Java).unwrap().0;
        doc.tag.as_compound().unwrap().clone()
    }

    #[test]
    fn new_stacks_take_the_form_the_file_has() {
        let set = |container, slot: &str, id: &str, count| DataEdit::PlayerSetItem {
            file: FILE.into(),
            container,
            slot: slot.into(),
            id: id.into(),
            count,
        };
        for new_form in [false, true] {
            // Old form at 1.20.4, new form at 1.21.11: as the files hold them.
            let world = world_at(
                &format!("set{new_form}"),
                FILE,
                player(new_form),
                if new_form { 4671 } else { 3700 },
            );
            let p = apply(
                &world,
                FILE,
                &[
                    set(Container::Inventory, "5", "minecraft:ender_pearl", 16),
                    set(Container::Inventory, "head", "minecraft:diamond_helmet", 1),
                    set(Container::EnderChest, "0", "minecraft:emerald", 64),
                    DataEdit::PlayerItemCount {
                        file: FILE.into(),
                        container: Container::Inventory,
                        slot: "0".into(),
                        count: 64,
                    },
                ],
            )
            .unwrap();
            assert_eq!(stack_at(&p, Container::Inventory, "5"), Some(("minecraft:ender_pearl", 16)));
            assert_eq!(
                stack_at(&p, Container::Inventory, "head"),
                Some(("minecraft:diamond_helmet", 1)),
                "the iron helmet replaced"
            );
            assert_eq!(stack_at(&p, Container::EnderChest, "0"), Some(("minecraft:emerald", 64)));
            assert_eq!(stack_at(&p, Container::Inventory, "0"), Some(("minecraft:stone", 64)));
            let raw = raw(&world);
            let inventory = raw.get_list("Inventory").unwrap();
            let slots: Vec<i64> =
                inventory.iter().map(|i| i.as_compound().unwrap().get_i64("Slot").unwrap()).collect();
            let mut sorted = slots.clone();
            sorted.sort_unstable();
            assert_eq!(slots, sorted, "the list stays in slot order");
            let pearl = inventory
                .iter()
                .map(|i| i.as_compound().unwrap())
                .find(|c| c.get_i64("Slot") == Some(5))
                .unwrap();
            if new_form {
                assert!(matches!(pearl.get("count"), Some(Tag::Int(16))));
                assert!(raw.get_compound("equipment").unwrap().contains_key("head"));
            } else {
                assert!(matches!(pearl.get("Count"), Some(Tag::Byte(16))));
                assert!(slots.contains(&103), "armour stays a numbered slot");
            }
            std::fs::remove_dir_all(world).unwrap();
        }
    }

    #[test]
    fn a_player_with_nothing_gets_the_form_of_the_version() {
        let mut empty = Compound::new();
        empty.insert("Pos", list(vec![Tag::Double(0.0), Tag::Double(64.0), Tag::Double(0.0)]));
        let world = world_at("empty", FILE, empty, 4671);
        let edits = [
            DataEdit::PlayerSetItem {
                file: FILE.into(),
                container: Container::Inventory,
                slot: "2".into(),
                id: "minecraft:bread".into(),
                count: 3,
            },
            DataEdit::PlayerSetItem {
                file: FILE.into(),
                container: Container::Inventory,
                slot: "offhand".into(),
                id: "minecraft:shield".into(),
                count: 1,
            },
        ];
        let p = apply(&world, FILE, &edits).unwrap();
        assert_eq!(stack_at(&p, Container::Inventory, "2"), Some(("minecraft:bread", 3)));
        assert_eq!(stack_at(&p, Container::Inventory, "offhand"), Some(("minecraft:shield", 1)));
        let raw = raw(&world);
        assert!(
            raw.get_compound("equipment").unwrap().contains_key("offhand"),
            "1.21.5 on: the off hand in equipment"
        );
        assert!(
            raw.get_list("Inventory").unwrap().iter().all(|i| i.as_compound().unwrap().contains_key("count"))
        );
        std::fs::remove_dir_all(world).unwrap();
    }

    #[test]
    fn details_change_new_and_old_stacks_alike() {
        use crate::item_data::{DetailsEdit, TextLine};
        let details = |slot: &str, damage| DataEdit::PlayerItemDetails {
            file: FILE.into(),
            container: Container::Inventory,
            slot: slot.into(),
            details: DetailsEdit {
                name: Some(Some(TextLine::plain("Cubit's Blade"))),
                enchantments: Some(vec![("minecraft:sharpness".into(), 5)]),
                damage,
                ..DetailsEdit::default()
            },
        };
        for (new_form, version) in [(false, 3700), (true, 4671)] {
            let world = world_at(&format!("details{new_form}"), FILE, player(new_form), version);
            let p = apply(
                &world,
                FILE,
                &[
                    // A sword put in, then named: the change goes to the new stack.
                    DataEdit::PlayerSetItem {
                        file: FILE.into(),
                        container: Container::Inventory,
                        slot: "3".into(),
                        id: "minecraft:diamond_sword".into(),
                        count: 1,
                    },
                    details("3", Some(100)),
                    // The helmet the player has, enchanted where it is.
                    details("head", None),
                ],
            )
            .unwrap();
            for slot in ["3", "head"] {
                let s = p.items.iter().find(|i| i.slot == slot).unwrap();
                assert_eq!(s.details.name.as_ref().unwrap().text, "Cubit's Blade", "{slot}");
                assert_eq!(s.details.enchantments, [("minecraft:sharpness".to_owned(), 5)]);
            }
            assert_eq!(p.items.iter().find(|i| i.slot == "3").unwrap().details.damage, Some(100));
            assert!(world_data_changes(&world, &[details("7", None)]).is_err(), "an empty slot");
            assert!(world_data_changes(&world, &[details("0", Some(1))]).is_err(), "stone does not wear");
            std::fs::remove_dir_all(world).unwrap();
        }
    }

    /// A player last saved by an older game keeps its older form, which the
    /// game upgrades from when it loads them: Cubit writes that form.
    #[test]
    fn an_older_players_file_keeps_its_form() {
        let mut empty = Compound::new();
        empty.insert("DataVersion", Tag::Int(3700));
        empty.insert("Pos", list(vec![Tag::Double(0.0), Tag::Double(64.0), Tag::Double(0.0)]));
        let world = world_at("older", FILE, empty, 4671);
        let p = apply(
            &world,
            FILE,
            &[
                DataEdit::PlayerSetItem {
                    file: FILE.into(),
                    container: Container::Inventory,
                    slot: "head".into(),
                    id: "minecraft:iron_helmet".into(),
                    count: 1,
                },
                DataEdit::PlayerItemDetails {
                    file: FILE.into(),
                    container: Container::Inventory,
                    slot: "head".into(),
                    details: crate::item_data::DetailsEdit { unbreakable: Some(true), ..Default::default() },
                },
            ],
        )
        .unwrap();
        assert!(p.items[0].details.unbreakable);
        let raw = raw(&world);
        let helmet = raw.get_list("Inventory").unwrap().items()[0].as_compound().unwrap().clone();
        assert_eq!(helmet.get_i64("Slot"), Some(103), "armour in a numbered slot, as 1.20.4 keeps it");
        assert!(matches!(helmet.get("Count"), Some(Tag::Byte(1))));
        assert!(helmet.get_compound("tag").unwrap().contains_key("Unbreakable"));
        std::fs::remove_dir_all(world).unwrap();
    }

    #[test]
    fn stacks_the_game_would_drop_are_refused() {
        let world = world_at("refuse-items", FILE, player(true), 4671);
        let try_set = |slot: &str, id: &str, count| {
            world_data_changes(
                &world,
                &[DataEdit::PlayerSetItem {
                    file: FILE.into(),
                    container: Container::Inventory,
                    slot: slot.into(),
                    id: id.into(),
                    count,
                }],
            )
        };
        assert!(try_set("3", "minecraft:ender_pearl", 17).is_err(), "pearls stack to 16");
        assert!(try_set("3", "minecraft:diamond_sword", 2).is_err(), "swords do not stack");
        assert!(try_set("3", "minecraft:stone", 0).is_err());
        assert!(try_set("3", "minecraft:not_an_item", 1).is_err());
        assert!(try_set("36", "minecraft:stone", 1).is_err(), "no slot 36");
        assert!(try_set("3", "minecraft:ender_pearl", 16).is_ok());
        let count = |slot: &str, count| {
            world_data_changes(
                &world,
                &[DataEdit::PlayerItemCount {
                    file: FILE.into(),
                    container: Container::Inventory,
                    slot: slot.into(),
                    count,
                }],
            )
        };
        assert!(count("0", 65).is_err(), "stone stacks to 64");
        assert!(count("7", 2).is_err(), "an empty slot");
        std::fs::remove_dir_all(world).unwrap();
    }
}
