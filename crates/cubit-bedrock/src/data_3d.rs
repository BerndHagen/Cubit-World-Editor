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
        /// What the words hold in bits no index uses ([`storage::unused`]):
        /// 1.18's game left them set in some storages, today's writes 0.
        /// Kept, so a storage read is written back as it was.
        unused: Vec<(u16, u32)>,
    },
}

impl Biomes {
    /// A storage of every position's biome number, in [`storage::index`]
    /// order, as the game writes one: the numbers in the order they first
    /// come, in the fewest bits that hold them ([`storage::bits_for`]), 0
    /// bits for one number. (The corpus's game-made worlds are written so:
    /// `tests/data_3d_corpus.rs`.)
    pub fn of_values(values: &[u32]) -> Self {
        let mut palette: Vec<u32> = Vec::new();
        let indices = values
            .iter()
            .map(|v| {
                let at = palette.iter().position(|p| p == v).unwrap_or_else(|| {
                    palette.push(*v);
                    palette.len() - 1
                });
                u16::try_from(at).unwrap_or(u16::MAX)
            })
            .collect::<Vec<_>>();
        let bits = storage::bits_for(palette.len());
        let indices = if bits == 0 { vec![0; storage::VOLUME] } else { indices };
        Self::Palette { bits, indices, palette, unused: Vec::new() }
    }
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
                    unused: Vec::new(),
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
            biomes.push(Biomes::Palette { bits, indices, palette, unused: storage::unused(bits, words) });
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
                Biomes::Palette { bits, indices, palette, unused } => {
                    out.push(bits << 1 | 1);
                    if *bits == 0 {
                        out.extend_from_slice(&palette.first().copied().unwrap_or(0).to_le_bytes());
                        continue;
                    }
                    let start = out.len();
                    out.extend_from_slice(&storage::pack(*bits, indices));
                    for (word, set) in unused {
                        let at = start + usize::from(*word) * 4;
                        for (b, add) in out[at..at + 4].iter_mut().zip(set.to_le_bytes()) {
                            *b |= add;
                        }
                    }
                    out.extend_from_slice(&u32::try_from(palette.len()).unwrap_or(u32::MAX).to_le_bytes());
                    for p in palette {
                        out.extend_from_slice(&p.to_le_bytes());
                    }
                }
            }
        }
        out
    }

    /// What the game would not load in the record: a biome storage of its
    /// own above one stored as 'the same as below', on which Bedrock 1.26.70
    /// crashes. The game never writes one.
    pub fn problem(&self) -> Option<String> {
        let first = self.biomes.iter().position(|b| *b == Biomes::SameAsBelow)?;
        let own = self.biomes[first..].iter().position(|b| *b != Biomes::SameAsBelow)?;
        Some(format!(
            "the biomes of sub-chunk {} are stored as their own above sub-chunk {first}'s 'the same as below', which the game cannot load",
            first + own
        ))
    }

    /// The stored height of a column, x and z from 0 to 15: the y above its
    /// highest counted block, from the bottom of the world.
    pub fn height(&self, x: usize, z: usize) -> i16 {
        self.heights[z * 16 + x]
    }

    /// Every position's biome number of a sub-chunk (`sub` from the
    /// dimension's lowest), in [`storage::index`] order, following 'the same
    /// as below'; `None` beyond the stored sub-chunks.
    pub fn biome_values(&self, sub: usize) -> Option<Vec<u32>> {
        let mut i = sub;
        loop {
            match self.biomes.get(i)? {
                Biomes::SameAsBelow => i = i.checked_sub(1)?,
                Biomes::Palette { indices, palette, .. } => {
                    return indices.iter().map(|&p| palette.get(usize::from(p)).copied()).collect();
                }
            }
        }
    }

    /// Sets every position's biome number of a stored sub-chunk, in
    /// [`storage::index`] order. Every other sub-chunk keeps its biomes, and
    /// 'the same as below' stays only at the end of the record, as the game
    /// writes it: Bedrock 1.26.70 crashes loading a storage of its own above
    /// one (found by `tools/gate/bedrock-biomes.mjs`). So each sub-chunk
    /// below stored so is stored as its own, as is the one just above where
    /// it was stored so. Returns whether anything changed; refuses a
    /// sub-chunk beyond the stored ones.
    pub fn set_biome_values(&mut self, sub: usize, values: &[u32]) -> Result<bool, String> {
        let before = self.biome_values(sub).ok_or_else(|| format!("no biome storage for sub-chunk {sub}"))?;
        if before == values {
            return Ok(false);
        }
        if values.len() != storage::VOLUME {
            return Err(format!("{} biome numbers for a sub-chunk of {}", values.len(), storage::VOLUME));
        }
        for below in 0..sub {
            if self.biomes[below] == Biomes::SameAsBelow {
                let had =
                    self.biome_values(below).ok_or("the lowest biome storage is 'the same as below'")?;
                self.biomes[below] = Biomes::of_values(&had);
            }
        }
        if self.biomes.get(sub + 1) == Some(&Biomes::SameAsBelow) {
            self.biomes[sub + 1] = Biomes::of_values(&before);
        }
        self.biomes[sub] = Biomes::of_values(values);
        Ok(true)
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

#[cfg(test)]
mod tests {
    use super::*;

    fn one(biome: u32) -> Biomes {
        Biomes::of_values(&[biome; storage::VOLUME])
    }

    /// A 1.18 world (Amulet's test world, chunk 293 6) has storages of 3 bits
    /// whose words' two spare bits are set; they are written back as read.
    #[test]
    fn spare_bits_of_a_storage_read_are_written_back() {
        let values: Vec<u32> = (0..storage::VOLUME).map(|i| [7, 188, 4, 11, 12][i % 5]).collect();
        let mut stored = Data3d { heights: [0; 256], biomes: vec![Biomes::of_values(&values)] }.write();
        let words = 512 + 1;
        stored[words + 3] |= 0xC0; // the first word's bits 30 and 31
        let read = Data3d::read(&stored).unwrap();
        assert_eq!(read.write(), stored);
        let mut changed = read.clone();
        let mut other = values.clone();
        other[0] = 188;
        assert!(changed.set_biome_values(0, &other).unwrap());
        assert_eq!(changed.write()[words + 3] & 0xC0, 0, "a storage written anew has none");
    }

    #[test]
    fn a_storage_set_above_the_same_as_below_keeps_that_only_at_the_end() {
        // As the game writes a chunk: its own storages, then 'the same as below' to the top.
        let mut data = Data3d {
            heights: [0; 256],
            biomes: vec![
                one(1),
                one(0),
                Biomes::SameAsBelow,
                Biomes::SameAsBelow,
                Biomes::SameAsBelow,
                Biomes::SameAsBelow,
            ],
        };
        let mut values = vec![0; storage::VOLUME];
        values[storage::index(1, 2, 3)] = 2;
        assert!(data.set_biome_values(4, &values).unwrap());
        assert_eq!(data.biomes, vec![one(1), one(0), one(0), one(0), Biomes::of_values(&values), one(0)]);
        // Each sub-chunk reads as before but the one set.
        for sub in [0, 1, 2, 3, 5] {
            assert_eq!(data.biome_values(sub).unwrap(), vec![if sub == 0 { 1 } else { 0 }; storage::VOLUME]);
        }
        assert_eq!(data.biome(4, 1, 2, 3), Some(2));
        // The same values again change nothing.
        assert!(!data.set_biome_values(4, &values).unwrap());
        assert_eq!(data.problem(), None);
        data.biomes[2] = Biomes::SameAsBelow;
        assert!(data.problem().unwrap().contains("sub-chunk 3"));
    }
}
