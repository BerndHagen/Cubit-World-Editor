//! Palette storage: 4096 indices packed into 32-bit little-endian words,
//! as Bedrock stores both a sub-chunk layer's blocks and a sub-chunk's
//! biomes.
//!
//! A storage starts with a header byte: the upper seven bits are the bits
//! per index, bit 0 says the palette holds runtime numbers rather than saved
//! values (blocks on disk: 0, NBT block states; biomes: 1, biome numbers).
//! Each word holds `32 / bits` indices from its lowest bits up; an index is
//! never split across words, so for 3, 5 and 6 bits the top two bits of a
//! word are unused. The index of a position is `(x * 16 + z) * 16 + y`.
//! With 0 bits there are no words: every position is the palette's one entry.

/// Positions in a sub-chunk.
pub const VOLUME: usize = 4096;

/// The bits per index the game writes: 0 (one value), 1 to 6, 8 and 16.
pub const BITS: [u8; 9] = [0, 1, 2, 3, 4, 5, 6, 8, 16];

/// The index of a position, each from 0 to 15.
pub fn index(x: usize, y: usize, z: usize) -> usize {
    (x * 16 + z) * 16 + y
}

/// How many words hold 4096 indices of `bits` bits.
pub fn word_count(bits: u8) -> usize {
    if bits == 0 {
        0
    } else {
        let per_word = 32 / usize::from(bits);
        VOLUME.div_ceil(per_word)
    }
}

/// Unpacks the indices of `words`; `None` if `bits` is not a width the game uses.
pub fn unpack(bits: u8, words: &[u8]) -> Option<Vec<u16>> {
    if bits == 0 {
        return Some(vec![0; VOLUME]);
    }
    if !BITS.contains(&bits) || words.len() != word_count(bits) * 4 {
        return None;
    }
    let per_word = 32 / usize::from(bits);
    let mask = (1u32 << bits) - 1;
    let mut out = Vec::with_capacity(VOLUME);
    for w in words.as_chunks::<4>().0 {
        let word = u32::from_le_bytes(*w);
        for i in 0..per_word {
            if out.len() == VOLUME {
                break;
            }
            #[allow(clippy::cast_possible_truncation)] // At most 16 bits.
            out.push(((word >> (i * usize::from(bits))) & mask) as u16);
        }
    }
    Some(out)
}

/// The bits of the words of a storage no index uses, by word, where any is
/// set: today's game leaves them 0, 1.16 left what was there before.
pub fn unused(bits: u8, words: &[u8]) -> Vec<(u16, u32)> {
    if bits == 0 {
        return Vec::new();
    }
    let per_word = 32 / usize::from(bits);
    let words = words.as_chunks::<4>().0;
    let mut out = Vec::new();
    for (n, w) in words.iter().enumerate() {
        let held = per_word.min(VOLUME - n * per_word) * usize::from(bits);
        let left = u64::from(u32::from_le_bytes(*w)) >> held << held;
        if left != 0 {
            #[allow(clippy::cast_possible_truncation)] // A word's own bits, of at most 4096 words.
            out.push((n as u16, left as u32));
        }
    }
    out
}

/// Packs `indices` into words of `bits` bits, unused bits zero, as the game writes them.
pub fn pack(bits: u8, indices: &[u16]) -> Vec<u8> {
    if bits == 0 {
        return Vec::new();
    }
    let per_word = 32 / usize::from(bits);
    let mut out = Vec::with_capacity(word_count(bits) * 4);
    for group in indices.chunks(per_word) {
        let mut word = 0u32;
        for (i, &v) in group.iter().enumerate() {
            word |= u32::from(v) << (i * usize::from(bits));
        }
        out.extend_from_slice(&word.to_le_bytes());
    }
    out
}

/// The fewest bits the game uses for a palette of `len` entries.
pub fn bits_for(len: usize) -> u8 {
    BITS.into_iter().find(|&b| b == 16 || (1usize << b) >= len).unwrap_or(16)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_width_round_trips() {
        for bits in BITS {
            let max = if bits == 16 { 0xFFFF } else { (1u32 << bits) - 1 };
            #[allow(clippy::cast_possible_truncation)]
            let indices: Vec<u16> =
                (0..VOLUME as u32).map(|i| (i.wrapping_mul(2_654_435_761) % (max + 1)) as u16).collect();
            let words = pack(bits, &indices);
            assert_eq!(words.len(), word_count(bits) * 4, "{bits} bits");
            let expected = if bits == 0 { vec![0; VOLUME] } else { indices };
            assert_eq!(unpack(bits, &words).unwrap(), expected, "{bits} bits");
        }
        assert_eq!(word_count(3), 410);
        assert_eq!(word_count(5), 683);
        assert_eq!(word_count(6), 820);
        assert_eq!(bits_for(1), 0);
        assert_eq!(bits_for(2), 1);
        assert_eq!(bits_for(9), 4);
        assert_eq!(bits_for(65), 8);
        assert_eq!(bits_for(300), 16);
    }
}
