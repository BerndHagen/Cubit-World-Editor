//! The players a world has saved: who they are and where they last stood.
//!
//! Where the game keeps them changed over the years:
//!
//! - Every player of a server, and since 1.13 also the host of a singleplayer
//!   world, has `playerdata/<uuid>.dat`; since 26.1 it is `players/data/<uuid>.dat`.
//!   Up to 1.7.5 a server kept `players/<name>.dat`.
//! - Before 26.1 the singleplayer host's data is also `Data.Player` in
//!   `level.dat`, and that copy is the one the game loads for the host.
//! - Since 26.1 `level.dat` holds only the host's UUID, `singleplayer_uuid`.
//!
//! Names are not part of player data. Paper and Spigot add
//! `bukkit.lastKnownName`; for other worlds the app looks the UUID up in the
//! game's own `usercache.json`.

use std::collections::HashMap;
use std::path::Path;
use std::time::UNIX_EPOCH;

use cubit_nbt::{Compound, Flavor, Tag};

use crate::{Result, level_data, read_nbt_bytes};

/// A player as the world saved them.
#[derive(Clone, Debug, PartialEq)]
pub struct Player {
    /// The UUID; `None` only for a host whose saved data carries none.
    pub uuid: Option<u128>,
    /// The player whose singleplayer world this is.
    pub host: bool,
    /// The name a Paper or Spigot server stored with the player.
    pub name: Option<String>,
    /// Where they last stood, in blocks.
    pub position: Option<[f64; 3]>,
    /// Where they looked: yaw and pitch in degrees, as the game counts them
    /// (yaw 0 faces south and grows towards the west; pitch grows downwards).
    pub rotation: Option<[f32; 2]>,
    /// The dimension they were in, such as `minecraft:the_nether`.
    pub dimension: Option<String>,
    /// When they last played, in milliseconds since the Unix epoch.
    pub last_seen: Option<i64>,
    /// The file the game loads them from, relative to the world folder:
    /// `level.dat` for the host before 26.1, else their own file. This is
    /// how [`crate::player_data`] names them.
    pub file: String,
}

/// The players of a world, most recently seen first, and the player files
/// that could not be read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Players {
    pub players: Vec<Player>,
    /// Paths relative to the world of player files that did not read.
    pub unreadable: Vec<String>,
}

/// The folders that hold one file per player, old layout first.
const PLAYER_FOLDERS: [&str; 2] = ["playerdata", "players/data"];
/// The folder that held one file per player, by name, up to 1.7.5.
const NAMED_PLAYERS: &str = "players";

/// Parses `xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx`.
pub fn parse_uuid(text: &str) -> Option<u128> {
    let groups: Vec<&str> = text.split('-').collect();
    if groups.iter().map(|g| g.len()).collect::<Vec<_>>() != [8, 4, 4, 4, 12] {
        return None;
    }
    let hex: String = groups.concat();
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u128::from_str_radix(&hex, 16).ok()
}

/// The UUID in its usual text form, lower case.
pub fn format_uuid(uuid: u128) -> String {
    let h = format!("{uuid:032x}");
    format!("{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32])
}

/// A UUID stored as four ints, most significant first (1.16 on).
fn uuid_from_ints(tag: Option<&Tag>) -> Option<u128> {
    match tag {
        Some(Tag::IntArray(v)) if v.len() == 4 => {
            Some(v.iter().fold(0u128, |acc, &part| (acc << 32) | u128::from(part.cast_unsigned())))
        }
        _ => None,
    }
}

/// An entity's UUID: `UUID` as four ints since 1.16, `UUIDMost` and
/// `UUIDLeast` before.
fn entity_uuid(data: &Compound) -> Option<u128> {
    uuid_from_ints(data.get("UUID")).or_else(|| {
        let most = data.get_i64("UUIDMost")?.cast_unsigned();
        let least = data.get_i64("UUIDLeast")?.cast_unsigned();
        Some((u128::from(most) << 64) | u128::from(least))
    })
}

/// The dimension's id: a string since 1.16, a number before.
pub(crate) fn dimension(data: &Compound) -> Option<String> {
    match data.get("Dimension")? {
        Tag::String(s) => s.as_str().map(str::to_owned),
        other => match other.as_i64()? {
            0 => Some("minecraft:overworld".into()),
            -1 => Some("minecraft:the_nether".into()),
            1 => Some("minecraft:the_end".into()),
            _ => None,
        },
    }
}

fn rotation(data: &Compound) -> Option<[f32; 2]> {
    let items = data.get_list("Rotation")?.items();
    let value = |i: usize| match items.get(i)? {
        Tag::Float(v) if v.is_finite() => Some(*v),
        _ => None,
    };
    Some([value(0)?, value(1)?])
}

fn position(data: &Compound) -> Option<[f64; 3]> {
    let items = data.get_list("Pos")?.items();
    let value = |i: usize| match items.get(i)? {
        Tag::Double(v) if v.is_finite() => Some(*v),
        _ => None,
    };
    Some([value(0)?, value(1)?, value(2)?])
}

/// What one saved player compound says; `last_seen` falls back to `fallback`.
fn player(data: &Compound, uuid: Option<u128>, host: bool, fallback: Option<i64>, file: String) -> Player {
    let bukkit = data.get_compound("bukkit");
    Player {
        uuid: uuid.or_else(|| entity_uuid(data)),
        host,
        name: bukkit.and_then(|b| b.get_str("lastKnownName")).filter(|n| !n.is_empty()).map(str::to_owned),
        position: position(data),
        rotation: rotation(data),
        dimension: dimension(data),
        last_seen: bukkit.and_then(|b| b.get_i64("lastPlayed")).or(fallback),
        file,
    }
}

/// A compressed data file's root; `None` where it does not read.
pub(crate) fn read_compound(path: &Path) -> Option<Compound> {
    let bytes = read_nbt_bytes(path).ok()?;
    let doc = cubit_nbt::from_slice_prefix(&bytes, Flavor::Java).ok()?.0;
    match doc.tag {
        Tag::Compound(c) => Some(c),
        _ => None,
    }
}

fn modified_millis(path: &Path) -> Option<i64> {
    let since = std::fs::metadata(path).ok()?.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    i64::try_from(since.as_millis()).ok()
}

/// The UUID of the host `level.dat` (its `Data`) names.
pub(crate) fn host_uuid(level: &Compound) -> Option<u128> {
    uuid_from_ints(level.get("singleplayer_uuid")).or_else(|| entity_uuid(level.get_compound("Player")?))
}

/// Every player the world has saved, read-only.
pub fn read_players(world: &Path) -> Result<Players> {
    let level = level_data(world)?;
    let last_played = level.get_i64("LastPlayed");
    let mut out = Players::default();
    let mut by_uuid: HashMap<u128, usize> = HashMap::new();

    // The host: their data in level.dat before 26.1, only their UUID since.
    let host_uuid = uuid_from_ints(level.get("singleplayer_uuid"));
    if let Some(data) = level.get_compound("Player") {
        let host = player(data, host_uuid, true, last_played, "level.dat".to_owned());
        if let Some(uuid) = host.uuid {
            by_uuid.insert(uuid, out.players.len());
        }
        out.players.push(host);
    }

    for folder in PLAYER_FOLDERS {
        let Ok(entries) = std::fs::read_dir(world.join(folder)) else { continue };
        let mut files: Vec<_> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
        files.sort();
        for path in files {
            if path.extension().and_then(|e| e.to_str()) != Some("dat") {
                continue;
            }
            let Some(uuid) = path.file_stem().and_then(|s| s.to_str()).and_then(parse_uuid) else { continue };
            // level.dat's copy of the host is the one the game loads.
            if by_uuid.get(&uuid).is_some_and(|&i| out.players[i].host && level.contains_key("Player")) {
                continue;
            }
            let relative =
                format!("{folder}/{}", path.file_name().and_then(|n| n.to_str()).unwrap_or_default());
            let Some(data) = read_compound(&path) else {
                out.unreadable.push(relative);
                continue;
            };
            let host = host_uuid == Some(uuid);
            let seen = if host { last_played } else { modified_millis(&path) };
            let found = player(&data, Some(uuid), host, seen, relative);
            match by_uuid.get(&uuid) {
                // The same player in both layouts: the newer file wins.
                Some(&i) if out.players[i].last_seen >= found.last_seen => {}
                Some(&i) => out.players[i] = found,
                None => {
                    by_uuid.insert(uuid, out.players.len());
                    out.players.push(found);
                }
            }
        }
    }
    // Up to 1.7.5 by name. The UUID such a file holds is not an account's.
    if out.players.iter().all(|p| p.host) {
        let mut files: Vec<_> = std::fs::read_dir(world.join(NAMED_PLAYERS))
            .map(|d| d.filter_map(|e| e.ok().map(|e| e.path())).collect())
            .unwrap_or_default();
        files.retain(|p| p.extension().is_some_and(|e| e == "dat") && p.is_file());
        files.sort();
        for path in files {
            let Some(name) = path.file_stem().and_then(|n| n.to_str()) else { continue };
            let relative = format!("{NAMED_PLAYERS}/{name}.dat");
            let Some(data) = read_compound(&path) else {
                out.unreadable.push(relative);
                continue;
            };
            let found = player(&data, None, false, modified_millis(&path), relative);
            out.players.push(Player { uuid: None, name: Some(name.to_owned()), ..found });
        }
    }
    // The host stands first only through recency, like everyone else.
    out.players.sort_by(|a, b| b.last_seen.cmp(&a.last_seen).then(b.host.cmp(&a.host)));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uuids_read_and_print() {
        let text = "7c0b1e5a-2d3f-4a6b-8c9d-0e1f2a3b4c55";
        let uuid = parse_uuid(text).unwrap();
        assert_eq!(format_uuid(uuid), text);
        assert_eq!(parse_uuid("7c0b1e5a2d3f4a6b8c9d0e1f2a3b4c55"), None);
        assert_eq!(parse_uuid("7c0b1e5a-2d3f-4a6b-8c9d-0e1f2a3b4c5g"), None);
        let ints = Tag::IntArray(vec![
            0x7c0b_1e5a_u32.cast_signed(),
            0x2d3f_4a6b_u32.cast_signed(),
            0x8c9d_0e1f_u32.cast_signed(),
            0x2a3b_4c55_u32.cast_signed(),
        ]);
        assert_eq!(uuid_from_ints(Some(&ints)), Some(uuid));
    }
}
