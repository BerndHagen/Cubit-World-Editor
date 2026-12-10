//! A player's respawn point: where they come back after dying, set by a bed,
//! a charged respawn anchor or `/spawnpoint`. Without one they come back at
//! the world spawn.
//!
//! How the game keeps it, as its servers print it and its code reads it:
//!
//! - 1.13 to 1.15: `SpawnX`, `SpawnY`, `SpawnZ` (ints) and `SpawnForced`
//!   (a byte); always the overworld.
//! - 1.16 to 1.21.4: the same, with `SpawnDimension` and `SpawnAngle`.
//! - 1.21.5 to 1.21.8: a `respawn` compound, `pos` (an int array),
//!   `dimension`, `angle` and `forced`; the game leaves out the overworld,
//!   angle 0 and not forced.
//! - From 1.21.9: `respawn` with `yaw` and `pitch` in place of `angle`.
//!
//! Which form a player gets is the one their file has, else the one of the
//! file's data version. A point that is not forced counts only while a bed
//! or a charged respawn anchor is there; `/spawnpoint` sets forced points.

use cubit_nbt::{Compound, Tag};

use crate::Result;
use crate::world_data::data_error;

/// The first data version with `SpawnDimension` and `SpawnAngle` (1.16).
const DIMENSION_FORM: i32 = 2566;
/// The first data version with the `respawn` compound (1.21.5).
const COMPOUND_FORM: i32 = 4325;
/// The first data version whose `respawn` has `yaw` and `pitch` (1.21.9).
const YAW_PITCH_FORM: i32 = 4554;

const OVERWORLD: &str = "minecraft:overworld";

/// A respawn point.
#[derive(Clone, Debug, PartialEq)]
pub struct Respawn {
    /// The block: a bed's or anchor's, or where `/spawnpoint` put it.
    pub pos: [i32; 3],
    /// Such as `minecraft:the_nether`.
    pub dimension: String,
    /// The way the player faces when they come back, in degrees.
    pub yaw: f32,
    /// Looking up or down, from 1.21.9; 0 before.
    pub pitch: f32,
    /// True when it holds without a bed or anchor there, as `/spawnpoint` sets it.
    pub forced: bool,
}

/// The respawn point of a player's compound, in any form; none when unset.
pub fn read_respawn(player: &Compound) -> Option<Respawn> {
    if let Some(r) = player.get_compound("respawn") {
        let Some(Tag::IntArray(pos)) = r.get("pos") else { return None };
        let [x, y, z] = pos.as_slice() else { return None };
        return Some(Respawn {
            pos: [*x, *y, *z],
            dimension: r.get_str("dimension").unwrap_or(OVERWORLD).to_owned(),
            yaw: float(r.get("yaw").or_else(|| r.get("angle"))),
            pitch: float(r.get("pitch")),
            forced: r.get_i64("forced").is_some_and(|f| f != 0),
        });
    }
    let coordinate = |k: &str| player.get_i64(k).and_then(|v| i32::try_from(v).ok());
    Some(Respawn {
        pos: [coordinate("SpawnX")?, coordinate("SpawnY")?, coordinate("SpawnZ")?],
        dimension: player.get_str("SpawnDimension").unwrap_or(OVERWORLD).to_owned(),
        yaw: float(player.get("SpawnAngle")),
        pitch: 0.0,
        forced: player.get_i64("SpawnForced").is_some_and(|f| f != 0),
    })
}

#[allow(clippy::cast_possible_truncation)] // Angles are stored as floats; a double is read as one.
fn float(t: Option<&Tag>) -> f32 {
    match t {
        Some(Tag::Float(f)) => *f,
        Some(Tag::Double(d)) => *d as f32,
        Some(other) => other.as_i64().map_or(0.0, |n| n as f32),
        None => 0.0,
    }
}

const OLD_KEYS: [&str; 6] = ["SpawnX", "SpawnY", "SpawnZ", "SpawnForced", "SpawnDimension", "SpawnAngle"];

/// Sets or clears (`None`) a player's respawn point in the form their file
/// has, else that of `file_version`. Refused: a dimension other than the
/// overworld before 1.16, a position beyond the world's border, an angle
/// that is not finite or a pitch beyond straight up or down.
pub(crate) fn write_respawn(
    player: &mut Compound,
    respawn: Option<&Respawn>,
    file_version: i32,
) -> Result<()> {
    let compound = player.contains_key("respawn")
        || (file_version >= COMPOUND_FORM && !OLD_KEYS.iter().any(|k| player.contains_key(k)));
    let yaw_pitch = player.get_compound("respawn").map_or(file_version >= YAW_PITCH_FORM, |r| {
        r.contains_key("yaw")
            || r.contains_key("pitch")
            || (!r.contains_key("angle") && file_version >= YAW_PITCH_FORM)
    });
    let Some(r) = respawn else {
        player.remove("respawn");
        for k in OLD_KEYS {
            player.remove(k);
        }
        return Ok(());
    };
    let [x, y, z] = r.pos;
    if x.unsigned_abs() > 30_000_000 || z.unsigned_abs() > 30_000_000 || y.unsigned_abs() > 20_000_000 {
        return Err(data_error("a respawn point lies within the world's border"));
    }
    if !r.yaw.is_finite() || !r.pitch.is_finite() || r.pitch.abs() > 90.0 {
        return Err(data_error("a respawn point faces a way: any yaw, a pitch from -90 to 90"));
    }
    if r.dimension.is_empty() || !r.dimension.contains(':') {
        return Err(data_error(format!("{} is not a dimension", r.dimension)));
    }
    let named_dimension = compound || player.contains_key("SpawnDimension") || file_version >= DIMENSION_FORM;
    if !named_dimension && r.dimension != OVERWORLD {
        return Err(data_error("before 1.16 a respawn point is always in the overworld"));
    }
    if compound {
        let mut c = Compound::new();
        c.insert("pos", Tag::IntArray(vec![x, y, z]));
        c.insert("dimension", Tag::String(r.dimension.as_str().into()));
        if yaw_pitch {
            c.insert("yaw", Tag::Float(r.yaw));
            c.insert("pitch", Tag::Float(r.pitch));
        } else {
            c.insert("angle", Tag::Float(r.yaw));
        }
        c.insert("forced", Tag::Byte(i8::from(r.forced)));
        player.insert("respawn", Tag::Compound(c));
        for k in OLD_KEYS {
            player.remove(k);
        }
    } else {
        player.insert("SpawnX", Tag::Int(x));
        player.insert("SpawnY", Tag::Int(y));
        player.insert("SpawnZ", Tag::Int(z));
        player.insert("SpawnForced", Tag::Byte(i8::from(r.forced)));
        if named_dimension {
            player.insert("SpawnDimension", Tag::String(r.dimension.as_str().into()));
            player.insert("SpawnAngle", Tag::Float(r.yaw));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(dimension: &str) -> Respawn {
        Respawn { pos: [10, 70, -20], dimension: dimension.into(), yaw: 90.0, pitch: -15.0, forced: true }
    }

    #[test]
    fn each_form_as_the_game_writes_it() {
        // 1.13: no dimension or angle.
        let mut p = Compound::new();
        write_respawn(&mut p, Some(&point(OVERWORLD)), 1631).unwrap();
        assert_eq!(p.get_i64("SpawnX"), Some(10));
        assert!(matches!(p.get("SpawnForced"), Some(Tag::Byte(1))));
        assert!(!p.contains_key("SpawnDimension") && !p.contains_key("SpawnAngle"));
        assert!(write_respawn(&mut p, Some(&point("minecraft:the_nether")), 1631).is_err(), "overworld only");
        let back = read_respawn(&p).unwrap();
        assert_eq!((back.pos, back.yaw), ([10, 70, -20], 0.0), "1.13 keeps no angle");
        // 1.16 to 1.21.4.
        let mut p = Compound::new();
        write_respawn(&mut p, Some(&point("minecraft:the_nether")), 4189).unwrap();
        assert_eq!(p.get_str("SpawnDimension"), Some("minecraft:the_nether"));
        assert!(matches!(p.get("SpawnAngle"), Some(Tag::Float(a)) if *a == 90.0));
        // 1.21.5 to 1.21.8: angle.
        let mut p = Compound::new();
        write_respawn(&mut p, Some(&point(OVERWORLD)), 4325).unwrap();
        let r = p.get_compound("respawn").unwrap();
        assert!(matches!(r.get("pos"), Some(Tag::IntArray(v)) if v == &[10, 70, -20]));
        assert!(r.contains_key("angle") && !r.contains_key("yaw"));
        // 1.21.9 on: yaw and pitch.
        let mut p = Compound::new();
        write_respawn(&mut p, Some(&point(OVERWORLD)), 4671).unwrap();
        let back = read_respawn(&p).unwrap();
        assert_eq!(back, point(OVERWORLD));
        assert!(!p.get_compound("respawn").unwrap().contains_key("angle"));
    }

    #[test]
    fn the_form_the_file_has_wins_and_clearing_takes_all_away() {
        // An old-form player in a file the version would give the compound: kept old.
        let mut p = Compound::new();
        p.insert("SpawnX", Tag::Int(1));
        p.insert("SpawnY", Tag::Int(2));
        p.insert("SpawnZ", Tag::Int(3));
        write_respawn(&mut p, Some(&point(OVERWORLD)), 4671).unwrap();
        assert!(!p.contains_key("respawn") && p.get_i64("SpawnX") == Some(10));
        // A 1.21.5 compound with `angle` in a newer file stays with `angle`.
        let mut p = Compound::new();
        let mut r = Compound::new();
        r.insert("pos", Tag::IntArray(vec![0, 64, 0]));
        r.insert("angle", Tag::Float(0.0));
        p.insert("respawn", Tag::Compound(r));
        write_respawn(&mut p, Some(&point(OVERWORLD)), 4671).unwrap();
        assert!(p.get_compound("respawn").unwrap().contains_key("angle"));
        write_respawn(&mut p, None, 4671).unwrap();
        assert!(read_respawn(&p).is_none() && p.is_empty());
    }

    #[test]
    fn reads_what_the_game_leaves_out() {
        // As 1.21.5 prints it at its defaults: {pos, forced}.
        let mut p = Compound::new();
        let mut r = Compound::new();
        r.insert("pos", Tag::IntArray(vec![10, 70, -20]));
        r.insert("forced", Tag::Byte(1));
        p.insert("respawn", Tag::Compound(r));
        let back = read_respawn(&p).unwrap();
        assert_eq!((back.dimension.as_str(), back.yaw, back.forced), (OVERWORLD, 0.0, true));
        assert!(read_respawn(&Compound::new()).is_none());
    }

    #[test]
    fn refuses_points_the_game_would_not_keep() {
        let mut p = Compound::new();
        let mut far = point(OVERWORLD);
        far.pos[0] = 30_000_001;
        assert!(write_respawn(&mut p, Some(&far), 4671).is_err());
        let mut steep = point(OVERWORLD);
        steep.pitch = 91.0;
        assert!(write_respawn(&mut p, Some(&steep), 4671).is_err());
        assert!(write_respawn(&mut p, Some(&point("nether")), 4671).is_err());
    }
}
