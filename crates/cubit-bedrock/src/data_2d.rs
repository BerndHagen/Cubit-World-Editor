//! A chunk's heights and biomes as worlds of before 1.18 keep them (the
//! `Data2D` record, tag 45, and before 1.0 tag 46): 256 heights (signed
//! 16-bit, little-endian, column `z * 16 + x`), each the y just above the
//! column's highest counted block from y 0, then a biome for each column, a
//! byte; before 1.0 the biome and its grass colour, four bytes.
//!
//! The chunk reaches from y 0 to 255 ([`crate::World::is_shallow`]). Today's
//! game makes the land below when it first loads the chunk, so Cubit sets
//! nothing there.

use crate::data_3d::{Biomes, Data3d};
use crate::key::Dimension;
use crate::storage;
use crate::world::{highest_sub_chunk, lowest_sub_chunk};

/// A `Data2D` record, read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Data2d {
    pub heights: [i16; 256],
    /// Each column's biome number.
    pub biomes: [u8; 256],
    /// The grass colours of the form of before 1.0.
    colours: Option<Vec<[u8; 3]>>,
}

impl Data2d {
    /// Reads a record; `coloured` for the form of before 1.0.
    pub fn read(bytes: &[u8], coloured: bool) -> Result<Self, String> {
        let wide = if coloured { 4 } else { 1 };
        if bytes.len() != 512 + 256 * wide {
            return Err(format!("{} bytes, not {}", bytes.len(), 512 + 256 * wide));
        }
        let (head, tail) = bytes.split_at(512);
        let mut heights = [0; 256];
        for (h, b) in heights.iter_mut().zip(head.as_chunks::<2>().0) {
            *h = i16::from_le_bytes(*b);
        }
        let mut biomes = [0; 256];
        for (b, cell) in biomes.iter_mut().zip(tail.chunks(wide)) {
            *b = cell[0];
        }
        let colours = coloured.then(|| tail.chunks(4).map(|c| [c[1], c[2], c[3]]).collect());
        Ok(Self { heights, biomes, colours })
    }

    pub fn write(&self) -> Vec<u8> {
        let mut out: Vec<u8> = self.heights.iter().flat_map(|h| h.to_le_bytes()).collect();
        match &self.colours {
            None => out.extend_from_slice(&self.biomes),
            Some(c) => out.extend(self.biomes.iter().zip(c).flat_map(|(b, c)| [*b, c[0], c[1], c[2]])),
        }
        out
    }

    /// The form of before 1.18 without colours.
    #[must_use]
    pub fn without_colours(mut self) -> Self {
        self.colours = None;
        self
    }

    /// How far today's lowest block lies below y 0.
    fn deeper(dimension: Dimension) -> i16 {
        -i16::from(lowest_sub_chunk(dimension)) * 16
    }

    /// The record as today's game keeps one: heights from the dimension's
    /// bottom, each column's biome at every height.
    #[must_use]
    pub fn to_3d(&self, dimension: Dimension) -> Data3d {
        let subs = i32::from(highest_sub_chunk(dimension)) - i32::from(lowest_sub_chunk(dimension)) + 1;
        let values: Vec<u32> =
            (0..storage::VOLUME).map(|i| u32::from(self.biomes[(i >> 4 & 15) << 4 | i >> 8])).collect();
        let mut biomes = vec![Biomes::of_values(&values)];
        biomes.extend((1..subs).map(|_| Biomes::SameAsBelow));
        Data3d { heights: self.heights.map(|h| if h == 0 { 0 } else { h + Self::deeper(dimension) }), biomes }
    }

    /// Takes the heights of `data`, and for each column the biome it has at y 0.
    pub fn set(&mut self, data: &Data3d, dimension: Dimension) {
        let deeper = Self::deeper(dimension);
        self.heights = data.heights.map(|h| (h - deeper).max(0));
        let values = data.biome_values(usize::try_from(deeper / 16).unwrap_or(0)).unwrap_or_default();
        for (i, b) in self.biomes.iter_mut().enumerate() {
            if let Some(v) = values.get(storage::index(i & 15, 0, i >> 4)).and_then(|v| u8::try_from(*v).ok())
            {
                *b = v;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_go_both_ways() {
        let mut bytes = Vec::new();
        for i in 0..256i16 {
            bytes.extend_from_slice(&(i / 3).to_le_bytes());
        }
        bytes.extend((0..=255u8).map(|i| i / 16));
        let data = Data2d::read(&bytes, false).unwrap();
        assert_eq!(data.write(), bytes);
        let today = data.to_3d(Dimension::OVERWORLD);
        assert_eq!((today.height(0, 0), today.height(3, 1)), (0, 70));
        // Column x 5, z 9.
        assert_eq!(today.biome(7, 5, 3, 9), Some(9));
        let mut back = data.clone();
        back.set(&today, Dimension::OVERWORLD);
        assert_eq!(back, data);
        let coloured: Vec<u8> =
            bytes[..512].iter().copied().chain((0..1024u16).map(|i| (i % 251) as u8)).collect();
        let old = Data2d::read(&coloured, true).unwrap();
        assert_eq!((old.write() == coloured, old.biomes[1]), (true, 4));
    }
}
