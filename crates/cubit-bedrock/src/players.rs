//! The players of a Bedrock world.
//!
//! A player is a record of the database, little-endian NBT in the form of
//! an entity's (`identifier` `minecraft:player`, `Pos`, `Rotation`,
//! `UniqueID`), with a player's own values. The host of a world played
//! alone is `~local_player`. A player of a server is
//! `player_server_<uuid>`; the record `player_<account id>` names it
//! (`ServerId`) for the account that joined (`MsaId`, or `SelfSignedId`
//! where the server does not sign players in). The world keeps no player's
//! name.
//!
//! What is read, as the game stores it (found in the records the Bedrock
//! Dedicated Server and the game write; `tools/gate/bedrock-players.mjs`
//! has the game tell each for a player who joins):
//!
//! - where the player stands: `Pos` less the height of their eyes, which
//!   the game stores instead of their feet ([`PLAYER_EYES`]); `Rotation`,
//!   yaw then pitch; `DimensionId`, 0 the Overworld, 1 the Nether, 2 the
//!   End;
//! - `PlayerGameMode`: 0 survival, 1 creative, 2 adventure, 5 the world's
//!   default, 6 spectator;
//! - from `Attributes`, each its `Current` where it has one, else its
//!   `Base`: health, hunger, saturation and exhaustion, the experience
//!   level and the progress towards the next;
//! - `SelectedInventorySlot`; `SpawnX`, `SpawnY`, `SpawnZ` and
//!   `SpawnDimension` for where they come back, `i32::MIN` for none;
//! - items: `Inventory` (slots 0 to 35, the hotbar 0 to 8), `Armor` (head,
//!   chest, legs, feet and a fifth for a mount's armour), `Offhand`,
//!   `EnderChestInventory`, each item `Name`, `Count`, `Damage` (the item's
//!   variant), and under `tag` its wear (`Damage`), enchantments (`ench`,
//!   by number: [`cubit_registry::bedrock::enchantment`]) and its name and
//!   lore (`display`). An empty slot is an item of no name.

use cubit_nbt::{Compound, Flavor, List, NamedTag, Tag};

use crate::world::{Error, Result, World};

/// The key of the host's record in a world played alone.
pub const LOCAL_PLAYER: &str = "~local_player";
/// The start of a server player's record's key.
pub const SERVER_PLAYER: &str = "player_server_";
/// The start of the records that name a server player for an account.
const ACCOUNT: &str = "player_";

/// How far above their feet the game stores a player's `Pos`: their eyes.
pub const PLAYER_EYES: f32 = 1.620_01;

/// Where an item is kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Container {
    Inventory,
    /// Head, chest, legs, feet, and a mount's armour, by index.
    Armor,
    Offhand,
    EnderChest,
}

impl Container {
    pub fn name(self) -> &'static str {
        match self {
            Self::Inventory => "inventory",
            Self::Armor => "armor",
            Self::Offhand => "offhand",
            Self::EnderChest => "ender_chest",
        }
    }

    /// The list of the player's record that holds it.
    pub fn list(self) -> &'static str {
        match self {
            Self::Inventory => "Inventory",
            Self::Armor => "Armor",
            Self::Offhand => "Offhand",
            Self::EnderChest => "EnderChestInventory",
        }
    }
}

impl Container {
    /// Whether its stacks name their slot (`Slot`), as the inventory's and
    /// the ender chest's do; armour and the off hand are by place in their list.
    pub fn numbered(self) -> bool {
        matches!(self, Self::Inventory | Self::EnderChest)
    }

    /// How many slots the game keeps in it.
    pub fn size(self) -> u8 {
        match self {
            Self::Inventory => 36,
            Self::Armor => 5,
            Self::Offhand => 1,
            Self::EnderChest => 27,
        }
    }
}

/// An empty slot as the game keeps one: in the inventory and the ender
/// chest a stack of no item that names its slot, in the armour and the off
/// hand an empty compound.
pub fn empty_stack(container: Container, slot: u8) -> Compound {
    let mut c = Compound::new();
    if container.numbered() {
        c.insert("Count", Tag::Byte(0));
        c.insert("Damage", Tag::Short(0));
        c.insert("Name", Tag::String("".into()));
        c.insert("Slot", Tag::Byte(slot_byte(slot)));
        c.insert("WasPickedUp", Tag::Byte(0));
    }
    c
}

/// A slot number as the game stores it: a byte, the slots being fewer than 128.
fn slot_byte(slot: u8) -> i8 {
    i8::try_from(slot).unwrap_or(i8::MAX)
}

/// `c` with `key` set to `value`, the keys kept in the order of their
/// names, as the game writes them.
pub fn put_sorted(c: &mut Compound, key: &str, value: Tag) {
    if c.contains_key(key) {
        c.insert(key, value);
        return;
    }
    let mut entries: Vec<(String, Tag)> =
        c.iter().map(|(k, v)| (k.to_string_lossy().into_owned(), v.clone())).collect();
    let at = entries.iter().position(|(k, _)| k.as_str() > key).unwrap_or(entries.len());
    entries.insert(at, (key.to_owned(), value));
    let mut out = Compound::new();
    for (k, v) in entries {
        out.insert(k.as_str(), v);
    }
    *c = out;
}

/// The armour slots by index of `Armor`.
pub const ARMOR_SLOTS: [&str; 5] = ["head", "chest", "legs", "feet", "body"];

/// An item a player has.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub container: Container,
    /// Its `Slot` in the inventory and the ender chest; its index in
    /// `Armor`; 0 in the off hand.
    pub slot: i64,
    pub stack: Stack,
}

/// A stack of items as stored, in a player's slots or a container's, read.
#[derive(Clone, Debug, PartialEq)]
pub struct Stack {
    /// Such as `minecraft:diamond_sword`.
    pub id: String,
    pub count: i64,
    /// The item's variant (`Damage` of the item itself), 0 for most.
    pub variant: i64,
    /// Its wear (`tag.Damage`).
    pub wear: Option<i64>,
    /// Each enchantment as stored: its number and level.
    pub enchantments: Vec<(i16, i16)>,
    /// Its name (`tag.display.Name`).
    pub custom_name: Option<String>,
    pub lore: Vec<String>,
    /// The keys of what else its `tag` holds, such as `Unbreakable` or
    /// `display.color`: kept as they are.
    pub other: Vec<String>,
}

/// A player of a Bedrock world, as stored.
#[derive(Clone, Debug, PartialEq)]
pub struct Player {
    /// The record's key, such as `~local_player`.
    pub key: String,
    /// The host of a world played alone.
    pub host: bool,
    /// The accounts the world names this player for (`MsaId`,
    /// `SelfSignedId`): for a server player, the ids of `player_<id>`
    /// records whose `ServerId` is this one.
    pub accounts: Vec<String>,
    pub nbt: NamedTag,
}

fn floats(c: &Compound, key: &str) -> Option<Vec<f64>> {
    c.get_list(key)?
        .iter()
        .map(|t| match t {
            Tag::Float(f) => Some(f64::from(*f)),
            Tag::Double(d) => Some(*d),
            _ => None,
        })
        .collect()
}

fn number(c: &Compound, key: &str) -> Option<f64> {
    match c.get(key)? {
        Tag::Float(f) => Some(f64::from(*f)),
        Tag::Double(d) => Some(*d),
        t => t.as_i64().map(|v| v as f64),
    }
}

impl Player {
    pub fn compound(&self) -> Option<&Compound> {
        self.nbt.tag.as_compound()
    }

    /// The player's server id (the uuid of `player_server_<uuid>`); `None`
    /// for the host.
    pub fn server_id(&self) -> Option<&str> {
        self.key.strip_prefix(SERVER_PLAYER)
    }

    pub fn unique_id(&self) -> Option<i64> {
        self.compound()?.get_i64("UniqueID")
    }

    pub fn compound_mut(&mut self) -> Option<&mut Compound> {
        self.nbt.tag.as_compound_mut()
    }

    /// The record as the database keeps it, for a write batch.
    pub fn change(&self) -> Result<cubit_leveldb::Change> {
        let bytes = cubit_nbt::to_vec(&self.nbt, Flavor::Bedrock)
            .map_err(|e| Error::Refused { reason: format!("player {}: {e}", self.key) })?;
        Ok(cubit_leveldb::Change::Put(self.key.as_bytes().to_vec(), bytes))
    }

    /// The stack in a slot, as stored; `None` for an empty slot.
    pub fn stack(&self, container: Container, slot: u8) -> Option<&Compound> {
        let list = self.compound()?.get_list(container.list())?;
        let c = if container.numbered() {
            list.iter().filter_map(Tag::as_compound).find(|c| c.get_i64("Slot") == Some(i64::from(slot)))
        } else {
            list.items().get(usize::from(slot)).and_then(Tag::as_compound)
        }?;
        let name = c.get_str("Name").filter(|n| !n.is_empty());
        let number = c.get_i64("id").filter(|n| *n != 0);
        (name.is_some() || number.is_some()).then_some(c)
    }

    /// Puts `stack` into a slot, `None` emptying it as the game does
    /// ([`empty_stack`]); a numbered stack gets the slot's `Slot`. The
    /// list keeps its order and size, and is made where the record has none.
    pub fn put_stack(&mut self, container: Container, slot: u8, stack: Option<Compound>) -> Result<()> {
        if slot >= container.size() {
            return Err(Error::Refused { reason: format!("{} has no slot {slot}", container.name()) });
        }
        let mut stack = stack.unwrap_or_else(|| empty_stack(container, slot));
        if container.numbered() {
            put_sorted(&mut stack, "Slot", Tag::Byte(slot_byte(slot)));
        }
        let key = self.key.clone();
        let c = self
            .compound_mut()
            .ok_or_else(|| Error::Refused { reason: format!("player {key} is not a compound") })?;
        if c.get_list(container.list()).is_none() {
            let items: Vec<Tag> =
                (0..container.size()).map(|n| Tag::Compound(empty_stack(container, n))).collect();
            put_sorted(c, container.list(), Tag::List(List::from_items(items).map_err(refused)?));
        }
        let Some(Tag::List(list)) = c.get_mut(container.list()) else {
            return Err(Error::Refused {
                reason: format!("the player's {} is not a list", container.list()),
            });
        };
        let index = if container.numbered() {
            list.iter().position(|t| t.as_compound().and_then(|c| c.get_i64("Slot")) == Some(i64::from(slot)))
        } else {
            Some(usize::from(slot))
        };
        match index {
            Some(i) if i < list.len() => {
                list.get_mut(i)
                    .ok_or_else(|| refused("the slot went away"))?
                    .set(Tag::Compound(stack))
                    .map_err(refused)?;
            }
            _ if container.numbered() => {
                // A slot the list lacks goes where its number puts it.
                let at = list
                    .iter()
                    .position(|t| {
                        t.as_compound().and_then(|c| c.get_i64("Slot")).is_some_and(|s| s > i64::from(slot))
                    })
                    .unwrap_or(list.len());
                list.insert(at, Tag::Compound(stack)).map_err(refused)?;
            }
            _ => {
                while list.len() < usize::from(slot) {
                    list.push(Tag::Compound(Compound::new())).map_err(refused)?;
                }
                list.push(Tag::Compound(stack)).map_err(refused)?;
            }
        }
        Ok(())
    }

    /// `Pos` as stored, at the player's eyes.
    pub fn position(&self) -> Option<[f64; 3]> {
        let p = floats(self.compound()?, "Pos")?;
        Some([*p.first()?, *p.get(1)?, *p.get(2)?])
    }

    /// Where the player stands: `Pos` less [`PLAYER_EYES`], as the game's floats.
    pub fn feet(&self) -> Option<[f64; 3]> {
        let [x, y, z] = self.position()?;
        #[allow(clippy::cast_possible_truncation)] // The game's float.
        let y = f64::from(y as f32 - PLAYER_EYES);
        Some([x, y, z])
    }

    /// Yaw and pitch.
    pub fn rotation(&self) -> Option<[f64; 2]> {
        let r = floats(self.compound()?, "Rotation")?;
        Some([*r.first()?, *r.get(1)?])
    }

    /// `DimensionId`: 0 the Overworld, 1 the Nether, 2 the End.
    pub fn dimension(&self) -> Option<i64> {
        self.compound()?.get_i64("DimensionId")
    }

    /// `PlayerGameMode`: 0 survival, 1 creative, 2 adventure, 5 the world's default, 6 spectator.
    pub fn game_mode(&self) -> Option<i64> {
        self.compound()?.get_i64("PlayerGameMode")
    }

    /// An attribute by name (such as `minecraft:health`): its `Current`
    /// where it has one, else its `Base`.
    pub fn attribute(&self, name: &str) -> Option<f64> {
        let a = self
            .compound()?
            .get_list("Attributes")?
            .iter()
            .filter_map(Tag::as_compound)
            .find(|a| a.get_str("Name") == Some(name))?;
        number(a, "Current").or_else(|| number(a, "Base"))
    }

    /// Where the player comes back after dying, and in which dimension;
    /// `None` for the world spawn.
    pub fn spawn(&self) -> Option<([i64; 3], i64)> {
        let c = self.compound()?;
        let at = [c.get_i64("SpawnX")?, c.get_i64("SpawnY")?, c.get_i64("SpawnZ")?];
        if at.contains(&i64::from(i32::MIN)) {
            return None;
        }
        Some((at, c.get_i64("SpawnDimension").unwrap_or(0)))
    }

    /// Every item the player has, slot by slot, empty slots left out.
    pub fn items(&self) -> Vec<Item> {
        let Some(c) = self.compound() else { return Vec::new() };
        let mut out = Vec::new();
        for container in [Container::Inventory, Container::Armor, Container::Offhand, Container::EnderChest] {
            let Some(list) = c.get_list(container.list()) else { continue };
            for (i, item) in list.iter().filter_map(Tag::as_compound).enumerate() {
                let Some(stack) = read_stack(item) else { continue };
                let slot = match container {
                    Container::Inventory | Container::EnderChest => item.get_i64("Slot").unwrap_or(i as i64),
                    _ => i as i64,
                };
                out.push(Item { container, slot, stack });
            }
        }
        out
    }
}

fn refused(e: impl std::fmt::Display) -> Error {
    Error::Refused { reason: e.to_string() }
}

/// A stack as stored, read; `None` for an empty slot (no `Name`, as the
/// game keeps one).
pub fn read_stack(item: &Compound) -> Option<Stack> {
    let item = &*crate::old_items::stack(item);
    let id = item.get_str("Name").filter(|n| !n.is_empty())?;
    let tag = item.get_compound("tag");
    let display = tag.and_then(|t| t.get_compound("display"));
    Some(Stack {
        id: id.to_owned(),
        count: item.get_i64("Count").unwrap_or(0),
        variant: item.get_i64("Damage").unwrap_or(0),
        wear: tag.and_then(|t| t.get_i64("Damage")),
        enchantments: tag
            .and_then(|t| t.get_list("ench"))
            .into_iter()
            .flat_map(List::iter)
            .filter_map(Tag::as_compound)
            .filter_map(|e| {
                Some((i16::try_from(e.get_i64("id")?).ok()?, i16::try_from(e.get_i64("lvl")?).ok()?))
            })
            .collect(),
        other: tag
            .into_iter()
            .flat_map(|t| t.iter())
            .flat_map(|(k, v)| {
                let k = k.to_string_lossy().into_owned();
                match (k.as_str(), v) {
                    ("Damage" | "ench", _) => Vec::new(),
                    ("display", Tag::Compound(d)) => d
                        .iter()
                        .map(|(dk, _)| dk.to_string_lossy().into_owned())
                        .filter(|dk| dk != "Name" && dk != "Lore")
                        .map(|dk| format!("display.{dk}"))
                        .collect(),
                    _ => vec![k],
                }
            })
            .collect(),
        custom_name: display.and_then(|d| d.get_str("Name")).map(str::to_owned),
        lore: display
            .and_then(|d| d.get_list("Lore"))
            .into_iter()
            .flat_map(List::iter)
            .filter_map(Tag::as_str)
            .map(str::to_owned)
            .collect(),
    })
}

impl World {
    /// The players the world keeps: the host first, then server players by key.
    pub fn players(&self) -> Result<Vec<Player>> {
        let read = |key: &[u8]| -> Result<Option<NamedTag>> {
            let Some(bytes) = self.db.get(key)? else { return Ok(None) };
            cubit_nbt::from_slice(&bytes, Flavor::Bedrock).map(Some).map_err(|e| Error::Corrupt {
                what: format!("player {}", String::from_utf8_lossy(key)),
                reason: e.to_string(),
            })
        };
        let text_keys: Vec<String> = self
            .db
            .keys()
            .filter(|k| k.iter().all(u8::is_ascii_graphic))
            .map(|k| String::from_utf8_lossy(k).into_owned())
            .collect();
        // Each server player's accounts.
        let mut accounts: Vec<(String, String)> = Vec::new();
        for key in text_keys.iter().filter(|k| k.starts_with(ACCOUNT) && !k.starts_with(SERVER_PLAYER)) {
            let Some(doc) = read(key.as_bytes())? else { continue };
            let Some(c) = doc.tag.as_compound() else { continue };
            if let Some(server) = c.get_str("ServerId") {
                accounts.push((server.to_owned(), key[ACCOUNT.len()..].to_owned()));
            }
        }
        let mut out = Vec::new();
        if let Some(nbt) = read(LOCAL_PLAYER.as_bytes())? {
            out.push(Player { key: LOCAL_PLAYER.to_owned(), host: true, accounts: Vec::new(), nbt });
        }
        let mut servers: Vec<&String> = text_keys.iter().filter(|k| k.starts_with(SERVER_PLAYER)).collect();
        servers.sort();
        for key in servers {
            let Some(nbt) = read(key.as_bytes())? else { continue };
            let mut named: Vec<String> =
                accounts.iter().filter(|(s, _)| s == key).map(|(_, a)| a.clone()).collect();
            named.sort();
            out.push(Player { key: key.clone(), host: false, accounts: named, nbt });
        }
        Ok(out)
    }

    /// One player by the key of their record.
    pub fn player(&self, key: &str) -> Result<Option<Player>> {
        Ok(self.players()?.into_iter().find(|p| p.key == key))
    }
}
