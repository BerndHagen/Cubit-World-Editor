//! A chunk's heightmap and biomes (the `Data3D` record, tag 43).
//!
//! Read from worlds the game wrote, as the reference pages leave the biome
//! part out: 256 heights (signed 16-bit, little-endian, column `z * 16 + x`),
//! each the y just above the column's highest block that counts for the
//! height (plants such as short grass do not), counted from the bottom of
//! the world (y -64 in the Overworld). In a world the server made, 164,404 of
//! 164,608 columns agree in this order and 90,949 in the other. Then one biome
//! storage per sub-chunk from the dimension's lowest up. A storage is a
//! palette storage ([`crate::storage`]) whose header has bit 0 set (biome
//! numbers, not NBT); its palette is a 32-bit count and that many 32-bit
//! biome numbers, except with 0 bits, where one biome number follows the
//! header directly. A header of 0xFF stands for a storage the same as the
//! one below it, which the game writes for the sub-chunks above the
//! terrain.

use crate::storage;

/// One sub-chunk's biomes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Biomes {
    /// The same as the sub-chunk below (header 0xFF).
    SameAsBelow,
    Palette {
        bits: u8,
        /// The palette index of each position, in [`storage::index`] order.
        indices: Vec<u16>,
        /// The biomes' numbers.
        palette: Vec<u32>,
    },
}

/// A `Data3D` record, read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Data3d {
    pub heights: [i16; 256],
    /// From the dimension's lowest sub-chunk up.
    pub biomes: Vec<Biomes>,
}

impl Data3d {
    pub fn read(bytes: &[u8]) -> Result<Self, String> {
        let head = bytes.get(..512).ok_or("a record shorter than its heightmap")?;
        let mut heights = [0i16; 256];
        for (h, b) in heights.iter_mut().zip(head.as_chunks::<2>().0) {
            *h = i16::from_le_bytes(*b);
        }
        let mut at = 512;
        let mut biomes = Vec::new();
        while at < bytes.len() {
            let header = bytes[at];
            at += 1;
            if header == 0xFF {
                if biomes.is_empty() {
                    return Err(format!(
                        "the lowest biome storage is 'the same as below', at byte {}",
                        at - 1
                    ));
                }
                biomes.push(Biomes::SameAsBelow);
                continue;
            }
            let bits = header >> 1;
            if header & 1 == 0 || !storage::BITS.contains(&bits) {
                return Err(format!("a biome storage header {header:#04x} at byte {}", at - 1));
            }
            let u32_at =
                |at: usize| bytes.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
            if bits == 0 {
                let biome = u32_at(at).ok_or_else(|| format!("a biome storage cut short at byte {at}"))?;
                at += 4;
                biomes.push(Biomes::Palette {
                    bits,
                    indices: vec![0; storage::VOLUME],
                    palette: vec![biome],
                });
                continue;
            }
            let len = storage::word_count(bits) * 4;
            let words =
                bytes.get(at..at + len).ok_or_else(|| format!("a biome storage cut short at byte {at}"))?;
            let indices = storage::unpack(bits, words).ok_or_else(|| format!("biome words at byte {at}"))?;
            at += len;
            let n = u32_at(at).ok_or_else(|| format!("no biome palette count at byte {at}"))? as usize;
            at += 4;
            if n == 0 || n > storage::VOLUME {
                return Err(format!("a biome palette of {n} entries at byte {}", at - 4));
            }
            let mut palette = Vec::with_capacity(n);
            for _ in 0..n {
                palette.push(u32_at(at).ok_or_else(|| format!("a biome palette cut short at byte {at}"))?);
                at += 4;
            }
            if indices.iter().any(|&i| usize::from(i) >= n) {
                return Err(format!("a biome index beyond its palette of {n}"));
            }
            biomes.push(Biomes::Palette { bits, indices, palette });
        }
        Ok(Self { heights, biomes })
    }

    pub fn write(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(512 + 8 * self.biomes.len());
        for h in self.heights {
            out.extend_from_slice(&h.to_le_bytes());
        }
        for b in &self.biomes {
            match b {
                Biomes::SameAsBelow => out.push(0xFF),
                Biomes::Palette { bits, indices, palette } => {
                    out.push(bits << 1 | 1);
                    if *bits == 0 {
                        out.extend_from_slice(&palette.first().copied().unwrap_or(0).to_le_bytes());
                        continue;
                    }
                    out.extend_from_slice(&storage::pack(*bits, indices));
                    out.extend_from_slice(&u32::try_from(palette.len()).unwrap_or(u32::MAX).to_le_bytes());
                    for p in palette {
                        out.extend_from_slice(&p.to_le_bytes());
                    }
                }
            }
        }
        out
    }

    /// The stored height of a column, x and z from 0 to 15: the y above its
    /// highest counted block, from the bottom of the world.
    pub fn height(&self, x: usize, z: usize) -> i16 {
        self.heights[z * 16 + x]
    }

    /// The biome number at a position: `sub` counts sub-chunks from the
    /// dimension's lowest, x, y and z from 0 to 15.
    pub fn biome(&self, sub: usize, x: usize, y: usize, z: usize) -> Option<u32> {
        let mut i = sub;
        loop {
            match self.biomes.get(i)? {
                Biomes::SameAsBelow => i = i.checked_sub(1)?,
                Biomes::Palette { indices, palette, .. } => {
                    return palette.get(usize::from(indices[storage::index(x, y, z)])).copied();
                }
            }
        }
    }
}
