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

    fn list(self) -> &'static str {
        match self {
            Self::Inventory => "Inventory",
            Self::Armor => "Armor",
            Self::Offhand => "Offhand",
            Self::EnderChest => "EnderChestInventory",
        }
    }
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
                let Some(id) = item.get_str("Name").filter(|n| !n.is_empty()) else { continue };
                let slot = match container {
                    Container::Inventory | Container::EnderChest => item.get_i64("Slot").unwrap_or(i as i64),
                    _ => i as i64,
                };
                out.push(read_item(container, slot, id, item));
            }
        }
        out
    }
}

fn read_item(container: Container, slot: i64, id: &str, item: &Compound) -> Item {
    let tag = item.get_compound("tag");
    let display = tag.and_then(|t| t.get_compound("display"));
    Item {
        container,
        slot,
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
        custom_name: display.and_then(|d| d.get_str("Name")).map(str::to_owned),
        lore: display
            .and_then(|d| d.get_list("Lore"))
            .into_iter()
            .flat_map(List::iter)
            .filter_map(Tag::as_str)
            .map(str::to_owned)
            .collect(),
    }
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
