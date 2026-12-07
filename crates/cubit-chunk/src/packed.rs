//! Values packed into arrays of 64-bit longs, as chunks store block states,
//! biomes and height maps.
//!
//! Each value takes `bits` bits, filled from the least significant bit of
//! the first long. Before 1.16 values run across long boundaries; since 1.16
//! (data version 2529) a value never straddles two longs and the unused top
//! bits of each long are zero.

use crate::ChunkError;

/// The first data version whose values do not straddle longs (20w17a, before 1.16).
pub const ALIGNED_SINCE: i32 = 2529;

/// How values are laid out across longs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Packing {
    /// Values run across long boundaries (1.13 to 1.15).
    Spanning,
    /// Each long holds `64 / bits` whole values (1.16 and later).
    Aligned,
}

impl Packing {
    /// The packing a chunk with `data_version` uses.
    pub fn for_data_version(data_version: i32) -> Self {
        if data_version >= ALIGNED_SINCE { Self::Aligned } else { Self::Spanning }
    }
}

/// Bits needed to tell `n` values apart: 0 for one value, 1 for two, 2 for three or four.
pub fn bits_for(n: usize) -> u32 {
    if n <= 1 { 0 } else { usize::BITS - (n - 1).leading_zeros() }
}

/// The number of longs that hold `count` values of `bits` bits.
pub fn packed_len(count: usize, bits: u32, packing: Packing) -> usize {
    if bits == 0 {
        return 0;
    }
    match packing {
        Packing::Spanning => (count * bits as usize).div_ceil(64),
        Packing::Aligned => count.div_ceil(64 / bits as usize),
    }
}

fn check_bits(bits: u32) -> Result<(), ChunkError> {
    if (1..=16).contains(&bits) {
        Ok(())
    } else {
        Err(ChunkError::malformed(format!("{bits} bits per value is out of range")))
    }
}

/// Unpacks `count` values. The array must have exactly the length the packing gives.
pub fn unpack(longs: &[i64], bits: u32, count: usize, packing: Packing) -> Result<Vec<u16>, ChunkError> {
    check_bits(bits)?;
    let expected = packed_len(count, bits, packing);
    if longs.len() != expected {
        return Err(ChunkError::malformed(format!(
            "{} longs hold {count} values of {bits} bits, expected {expected}",
            longs.len()
        )));
    }
    let mask = (1u64 << bits) - 1;
    let word = |i: usize| longs[i].cast_unsigned();
    let bits = bits as usize;
    let values = match packing {
        Packing::Spanning => (0..count)
            .map(|i| {
                let bit = i * bits;
                let (index, offset) = (bit / 64, bit % 64);
                let mut value = word(index) >> offset;
                if offset + bits > 64 {
                    value |= word(index + 1) << (64 - offset);
                }
                value & mask
            })
            .collect::<Vec<_>>(),
        Packing::Aligned => {
            let per_long = 64 / bits;
            (0..count).map(|i| (word(i / per_long) >> ((i % per_long) * bits)) & mask).collect()
        }
    };
    // `bits` is at most 16, so every masked value fits.
    Ok(values.into_iter().map(|v| u16::try_from(v).unwrap_or(u16::MAX)).collect())
}

/// Packs values. Each value must fit in `bits` bits.
pub fn pack(values: &[u16], bits: u32, packing: Packing) -> Result<Vec<i64>, ChunkError> {
    check_bits(bits)?;
    if let Some(&too_big) = values.iter().find(|&&v| u32::from(v) >> bits != 0) {
        return Err(ChunkError::malformed(format!("value {too_big} does not fit in {bits} bits")));
    }
    let mut longs = vec![0u64; packed_len(values.len(), bits, packing)];
    let bits = bits as usize;
    match packing {
        Packing::Spanning => {
            for (i, &value) in values.iter().enumerate() {
                let bit = i * bits;
                let (index, offset) = (bit / 64, bit % 64);
                longs[index] |= u64::from(value) << offset;
                if offset + bits > 64 {
                    longs[index + 1] |= u64::from(value) >> (64 - offset);
                }
            }
        }
        Packing::Aligned => {
            let per_long = 64 / bits;
            for (i, &value) in values.iter().enumerate() {
                longs[i / per_long] |= u64::from(value) << ((i % per_long) * bits);
            }
        }
    }
    Ok(longs.into_iter().map(u64::cast_signed).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An independent reference: lay the values out one bit at a time.
    fn reference_pack(values: &[u16], bits: usize, packing: Packing) -> Vec<i64> {
        let per_long = 64 / bits;
        let mut stream = Vec::new();
        for (i, &value) in values.iter().enumerate() {
            if packing == Packing::Aligned && i > 0 && i % per_long == 0 {
                while stream.len() % 64 != 0 {
                    stream.push(false);
                }
            }
            for b in 0..bits {
                stream.push(value >> b & 1 == 1);
            }
        }
        while stream.len() % 64 != 0 {
            stream.push(false);
        }
        stream
            .chunks(64)
            .map(|word| {
                word.iter().enumerate().fold(0u64, |acc, (b, &on)| acc | (u64::from(on) << b)).cast_signed()
            })
            .collect()
    }

    fn values(count: usize, bits: u32) -> Vec<u16> {
        let modulus = 1u32 << bits;
        (0..count)
            .map(|i| u16::try_from(u32::try_from(i).unwrap().wrapping_mul(2_654_435_761) % modulus).unwrap())
            .collect()
    }

    #[test]
    fn bits_for_counts() {
        assert_eq!([0, 1, 2, 3, 4, 5, 8, 9, 16, 17, 4096].map(bits_for), [0, 0, 1, 2, 2, 3, 3, 4, 4, 5, 12]);
    }

    #[test]
    fn matches_the_bitwise_reference_in_both_layouts() {
        for packing in [Packing::Spanning, Packing::Aligned] {
            for bits in 1..=16 {
                for count in [64, 256, 4096] {
                    let v = values(count, bits);
                    let packed = pack(&v, bits, packing).unwrap();
                    assert_eq!(
                        packed,
                        reference_pack(&v, bits as usize, packing),
                        "{packing:?} {bits} bits {count}"
                    );
                    assert_eq!(unpack(&packed, bits, count, packing).unwrap(), v);
                }
            }
        }
    }

    #[test]
    fn lengths_follow_the_game() {
        // A 1.13 section with 5-bit indices spans longs; a 1.16 one pads them.
        assert_eq!(packed_len(4096, 5, Packing::Spanning), 320);
        assert_eq!(packed_len(4096, 5, Packing::Aligned), 342);
        // Heightmaps: 256 values of 9 bits.
        assert_eq!(packed_len(256, 9, Packing::Spanning), 36);
        assert_eq!(packed_len(256, 9, Packing::Aligned), 37);
        assert_eq!(packed_len(64, 0, Packing::Aligned), 0);
    }

    #[test]
    fn rejects_wrong_lengths_and_values() {
        assert!(unpack(&[0; 10], 4, 4096, Packing::Aligned).is_err());
        assert!(unpack(&[0; 256], 0, 4096, Packing::Aligned).is_err());
        assert!(pack(&[16], 4, Packing::Aligned).is_err());
    }
}
