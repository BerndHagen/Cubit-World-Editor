//! The keys under which a Bedrock world keeps its chunks' records.
//!
//! A chunk record's key is the chunk's x and z (signed 32-bit, little-endian),
//! the dimension as a third such number unless it is the Overworld, a tag
//! byte naming the record, and for a sub-chunk its signed y index (the block
//! y divided by 16, rounded down). Keys are 9, 10, 13 or 14 bytes long.

/// A dimension as Bedrock numbers it in chunk keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Dimension(pub i32);

impl Dimension {
    pub const OVERWORLD: Self = Self(0);
    pub const NETHER: Self = Self(1);
    pub const END: Self = Self(2);

    pub fn name(self) -> String {
        match self.0 {
            0 => "Overworld".to_owned(),
            1 => "Nether".to_owned(),
            2 => "End".to_owned(),
            n => format!("dimension {n}"),
        }
    }
}

/// Tag bytes of chunk records, as the game writes them in current versions.
pub mod tag {
    /// Heightmap and biomes of each sub-chunk.
    pub const DATA_3D: u8 = 43;
    /// The chunk's storage version, one byte.
    pub const VERSION: u8 = 44;
    /// Heightmap and 2D biomes, written before 1.18 and for old world types.
    pub const DATA_2D: u8 = 45;
    /// Heightmap and 2D biomes with colours, written before 1.0.
    pub const DATA_2D_LEGACY: u8 = 46;
    /// The blocks of one 16 x 16 x 16 sub-chunk.
    pub const SUB_CHUNK: u8 = 47;
    /// The whole chunk's blocks in the form before 1.0.
    pub const LEGACY_TERRAIN: u8 = 48;
    /// Block entities: little-endian NBT compounds, one after another.
    pub const BLOCK_ENTITY: u8 = 49;
    /// Entities, in the form before they were kept under their own keys.
    pub const ENTITY: u8 = 50;
    /// Scheduled block ticks: one little-endian NBT compound.
    pub const PENDING_TICKS: u8 = 51;
    /// How far the game has generated the chunk: a 32-bit number.
    pub const FINALIZED_STATE: u8 = 54;
    /// Random ticks: one little-endian NBT compound.
    pub const RANDOM_TICKS: u8 = 58;
    /// The chunk's storage version before 1.16.100.
    pub const LEGACY_VERSION: u8 = 118;
}

/// A chunk record's key, read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ChunkKey {
    pub x: i32,
    pub z: i32,
    pub dimension: Dimension,
    pub tag: u8,
    /// A sub-chunk's y index; `None` for other records.
    pub sub_chunk: Option<i8>,
}

fn i32_at(key: &[u8], at: usize) -> i32 {
    i32::from_le_bytes([key[at], key[at + 1], key[at + 2], key[at + 3]])
}

impl ChunkKey {
    /// Reads a key as a chunk record's; `None` for any other key (names such
    /// as `BiomeData`, or `digp` and `actorprefix` keys).
    ///
    /// Lengths alone cannot tell every key apart: names such as `BiomeData`
    /// (9 bytes) and `poi.0.regions` (13) have a chunk key's length. A
    /// chunk's x and z lie within the world border (30 million blocks, under
    /// 1.9 million chunks); the bytes of text, read as numbers, lie far
    /// beyond it, so a key whose x or z does is a name.
    pub fn parse(key: &[u8]) -> Option<Self> {
        const MAX_CHUNK: i32 = 2_000_000;
        if key.len() < 9 || i32_at(key, 0).abs() > MAX_CHUNK || i32_at(key, 4).abs() > MAX_CHUNK {
            return None;
        }
        let (dimension, rest) = match key.len() {
            9 | 10 => (Dimension::OVERWORLD, 8),
            13 | 14 => (Dimension(i32_at(key, 8)), 12),
            _ => return None,
        };
        let tag = key[rest];
        let sub_chunk = match (key.len() - rest, tag) {
            (2, tag::SUB_CHUNK) => Some(i8::from_le_bytes([key[rest + 1]])),
            (1, t) if t != tag::SUB_CHUNK => None,
            _ => return None,
        };
        Some(Self { x: i32_at(key, 0), z: i32_at(key, 4), dimension, tag, sub_chunk })
    }

    /// Whether this record says its chunk was generated: the chunk's version.
    ///
    /// Other records alone do not: the game files block entities (chests and
    /// spawners of trial chambers) and structure records under chunks it has
    /// planned but not generated yet, around the generated ones.
    pub fn marks_generated_chunk(&self) -> bool {
        matches!(self.tag, tag::VERSION | tag::LEGACY_VERSION | tag::LEGACY_TERRAIN)
    }

    /// The record `tag` of a chunk.
    pub fn new(dimension: Dimension, x: i32, z: i32, tag: u8) -> Self {
        Self { x, z, dimension, tag, sub_chunk: None }
    }

    /// The sub-chunk at y index `y` of a chunk.
    pub fn sub_chunk(dimension: Dimension, x: i32, z: i32, y: i8) -> Self {
        Self { x, z, dimension, tag: tag::SUB_CHUNK, sub_chunk: Some(y) }
    }

    /// The key's bytes.
    pub fn to_bytes(self) -> Vec<u8> {
        let mut out = Vec::with_capacity(14);
        out.extend_from_slice(&self.x.to_le_bytes());
        out.extend_from_slice(&self.z.to_le_bytes());
        if self.dimension != Dimension::OVERWORLD {
            out.extend_from_slice(&self.dimension.0.to_le_bytes());
        }
        out.push(self.tag);
        if let Some(y) = self.sub_chunk {
            out.extend_from_slice(&y.to_le_bytes());
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_round_trip_and_names_are_not_chunks() {
        for k in [
            ChunkKey::sub_chunk(Dimension::OVERWORLD, -3, 7, -4),
            ChunkKey::sub_chunk(Dimension::NETHER, 100, -100, 7),
            ChunkKey::new(Dimension::END, 0, 0, tag::DATA_3D),
            ChunkKey::new(Dimension::OVERWORLD, 1, 2, tag::VERSION),
        ] {
            assert_eq!(ChunkKey::parse(&k.to_bytes()), Some(k));
        }
        assert_eq!(ChunkKey::parse(b"BiomeData"), None);
        assert_eq!(ChunkKey::parse(b"scoreboard"), None);
        assert_eq!(ChunkKey::parse(b"poi.0.regions"), None);
        assert_eq!(ChunkKey::parse(b"tickingarea_a"), None);
        // A sub-chunk tag without its y index is not a chunk key.
        assert_eq!(ChunkKey::parse(&[0, 0, 0, 0, 1, 0, 0, 0, 47]), None);
    }
}
