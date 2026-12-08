//! The game's default player skins, which it shows for a player whose own
//! skin it has not downloaded: chosen from the player's UUID by the game's
//! own rule (`DefaultPlayerSkin`).

use crate::{AssetError, Assets, Image, png};

/// The default skins since 1.19.3, in the game's order: nine slim, then the
/// same nine wide.
const NAMES: [&str; 9] = ["alex", "ari", "efe", "kai", "makena", "noor", "steve", "sunny", "zuri"];

/// Java's `UUID.hashCode()`.
pub fn java_uuid_hash(uuid: u128) -> i32 {
    let half = |v: u128| u64::try_from(v & u128::from(u64::MAX)).unwrap_or(0);
    let hilo = half(uuid >> 64) ^ half(uuid);
    let word = |v: u64| u32::try_from(v & u64::from(u32::MAX)).unwrap_or(0);
    (word(hilo >> 32) ^ word(hilo)).cast_signed()
}

/// The skin texture the game picks for a UUID. `modern` is true from
/// 1.19.3 on, when nine skins in two builds replaced Steve and Alex.
pub fn default_skin_path(uuid: u128, modern: bool) -> String {
    let hash = java_uuid_hash(uuid);
    if modern {
        let i = hash.rem_euclid(18).unsigned_abs() as usize;
        let build = if i < 9 { "slim" } else { "wide" };
        format!("assets/minecraft/textures/entity/player/{build}/{}.png", NAMES[i % 9])
    } else if hash & 1 == 1 {
        "assets/minecraft/textures/entity/alex.png".to_owned()
    } else {
        "assets/minecraft/textures/entity/steve.png".to_owned()
    }
}

/// The front of a skin's head, 8 x 8, with the hat layer laid over it.
pub fn head_front(skin: &Image) -> Option<Image> {
    if skin.width < 64 || skin.height < 32 {
        return None;
    }
    let pixel = |x: u32, y: u32| {
        let i = ((y * skin.width + x) * 4) as usize;
        [skin.rgba[i], skin.rgba[i + 1], skin.rgba[i + 2], skin.rgba[i + 3]]
    };
    let mut rgba = Vec::with_capacity(8 * 8 * 4);
    for y in 0..8 {
        for x in 0..8 {
            let face = pixel(8 + x, 8 + y);
            let hat = pixel(40 + x, 8 + y);
            let a = u32::from(hat[3]);
            for c in 0..3 {
                let mixed = (u32::from(hat[c]) * a + u32::from(face[c]) * (255 - a)) / 255;
                rgba.push(u8::try_from(mixed).unwrap_or(255));
            }
            rgba.push(255);
        }
    }
    Some(Image { width: 8, height: 8, rgba })
}

impl Assets {
    /// The face the game shows for a player with no skin of their own, from
    /// the first archive's version: the modern skins when it has them.
    pub fn default_face(&self, uuid: u128) -> Result<Option<Image>, AssetError> {
        let modern = self
            .archives
            .first()
            .is_some_and(|a| a.contains("assets/minecraft/textures/entity/player/wide/steve.png"));
        let path = default_skin_path(uuid, modern);
        let Some(bytes) = self.read(&path)? else { return Ok(None) };
        let skin = png::decode(&bytes).map_err(|reason| AssetError::Asset { path, reason })?;
        Ok(head_front(&skin))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: u128 = 0x7c0b_1e5a_2d3f_4a6b_8c9d_0e1f_2a3b_4c55;
    const B: u128 = 0x0f6e_1c3a_1111_4abc_8def_0123_4567_89ab;

    #[test]
    fn hash_matches_java() {
        // Values from java.util.UUID.hashCode() on JDK 25.
        assert_eq!(java_uuid_hash(A), -141_420_933);
        assert_eq!(java_uuid_hash(B), -688_398_834);
        assert_eq!(java_uuid_hash(u128::MAX), 0);
        assert_eq!(java_uuid_hash(0), 0);
    }

    #[test]
    fn skins_follow_the_game() {
        // floorMod(hash, 18): A is 9 (wide alex), B is 6 (slim steve).
        assert_eq!(default_skin_path(A, true), "assets/minecraft/textures/entity/player/wide/alex.png");
        assert_eq!(default_skin_path(B, true), "assets/minecraft/textures/entity/player/slim/steve.png");
        assert_eq!(default_skin_path(0, true), "assets/minecraft/textures/entity/player/slim/alex.png");
        // Before 1.19.3: an odd hash is Alex. A's hash is odd, B's even.
        assert_eq!(default_skin_path(A, false), "assets/minecraft/textures/entity/alex.png");
        assert_eq!(default_skin_path(B, false), "assets/minecraft/textures/entity/steve.png");
    }

    #[test]
    fn the_hat_covers_the_face() {
        let mut skin = Image { width: 64, height: 64, rgba: vec![0; 64 * 64 * 4] };
        let mut set = |x: u32, y: u32, p: [u8; 4]| {
            let i = ((y * 64 + x) * 4) as usize;
            skin.rgba[i..i + 4].copy_from_slice(&p);
        };
        for y in 8..16 {
            for x in 8..16 {
                set(x, y, [10, 20, 30, 255]);
            }
        }
        set(41, 9, [200, 100, 0, 255]); // A hat pixel over face pixel (1, 1).
        let head = head_front(&skin).unwrap();
        assert_eq!(&head.rgba[0..4], &[10, 20, 30, 255]);
        let i = (8 + 1) * 4;
        assert_eq!(&head.rgba[i..i + 4], &[200, 100, 0, 255]);
    }
}
