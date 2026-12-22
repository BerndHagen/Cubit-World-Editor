//! The colours a map is drawn in. A pixel is a byte: a colour's number times
//! four, and one of four shades of it.

/// Each colour's red, green and blue, by its number; 0 is nothing seen yet.
/// The game's own numbers and values: 1.16 added 52 to 58, 1.17 59 to 61.
const COLORS: [u32; 62] = [
    0x00_0000, 0x7f_b238, 0xf7_e9a3, 0xc7_c7c7, 0xff_0000, 0xa0_a0ff, 0xa7_a7a7, 0x00_7c00, 0xff_ffff,
    0xa4_a8b8, 0x97_6d4d, 0x70_7070, 0x40_40ff, 0x8f_7748, 0xff_fcf5, 0xd8_7f33, 0xb2_4cd8, 0x66_99d8,
    0xe5_e533, 0x7f_cc19, 0xf2_7fa5, 0x4c_4c4c, 0x99_9999, 0x4c_7f99, 0x7f_3fb2, 0x33_4cb2, 0x66_4c33,
    0x66_7f33, 0x99_3333, 0x19_1919, 0xfa_ee4d, 0x5c_dbd5, 0x4a_80ff, 0x00_d93a, 0x81_5631, 0x70_0200,
    0xd1_b1a1, 0x9f_5224, 0x95_576c, 0x70_6c8a, 0xba_8524, 0x67_7535, 0xa0_4d4e, 0x39_2923, 0x87_6b62,
    0x57_5c5c, 0x7a_4958, 0x4c_3e5c, 0x4c_3223, 0x4c_522a, 0x8e_3c2e, 0x25_1610, 0xbd_3031, 0x94_3f61,
    0x5c_191d, 0x16_7e86, 0x3a_8e8c, 0x56_2c3e, 0x14_b485, 0x64_6464, 0xd8_af93, 0x7f_a796,
];
/// How bright each shade is, of 255.
const SHADES: [u32; 4] = [180, 220, 255, 135];

/// How many colours a version has.
fn count(data_version: i32) -> usize {
    match data_version {
        2724.. => 62,
        2566.. => 59,
        _ => 52,
    }
}

/// What a pixel looks like; `None` where nothing was seen, or for one no version has.
pub fn map_pixel_color(pixel: u8) -> Option<[u8; 3]> {
    let rgb = *COLORS.get(usize::from(pixel / 4))?;
    let shade = SHADES[usize::from(pixel % 4)];
    #[allow(clippy::cast_possible_truncation)] // At most 255.
    let part = |shift: u32| ((rgb >> shift & 255) * shade / 255) as u8;
    (pixel >= 4).then(|| [part(16), part(8), part(0)])
}

fn apart(a: [u8; 3], b: [u8; 3]) -> u32 {
    a.into_iter().zip(b).map(|(a, b)| u32::from(a.abs_diff(b)).pow(2)).sum()
}

/// The pixel of a version that looks most like a colour.
pub fn map_pixel(color: [u8; 3], data_version: i32) -> u8 {
    (4..count(data_version) * 4)
        .filter_map(|p| u8::try_from(p).ok())
        .min_by_key(|p| map_pixel_color(*p).map_or(u32::MAX, |c| apart(c, color)))
        .unwrap_or(0)
}

/// A pixel as a version can draw it: itself, or the closest there is.
pub fn map_pixel_in(pixel: u8, data_version: i32) -> u8 {
    if usize::from(pixel / 4) < count(data_version) {
        return pixel;
    }
    map_pixel_color(pixel).map_or(0, |c| map_pixel(c, data_version))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pixel_is_its_own_closest() {
        for p in 4..248 {
            let c = map_pixel_color(p).unwrap();
            let found = map_pixel(c, 5141);
            // Two numbers may look the same.
            assert_eq!(map_pixel_color(found), Some(c), "{p}");
            assert_eq!(map_pixel_in(p, 5141), p);
            assert!(map_pixel_in(p, 1976) < 208 && map_pixel_in(p, 2586) < 236);
        }
        assert_eq!((map_pixel_color(3), map_pixel_color(250)), (None, None));
        assert_eq!(map_pixel_in(2, 1976), 2);
        // Deepslate, dark grey since 1.17, is stone's grey or near it.
        assert!([11, 21].contains(&(map_pixel_in(59 * 4 + 2, 1976) / 4)));
    }
}
