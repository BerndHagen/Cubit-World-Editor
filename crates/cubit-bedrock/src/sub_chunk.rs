//! A sub-chunk's blocks (the `SubChunkPrefix` record, tag 47).
//!
//! Versions 1, 8 and 9, the forms since 1.2.13: a version byte; for 8 and 9
//! a count of layers; for 9 the sub-chunk's signed y index; then each layer
//! as a palette storage ([`crate::storage`]) followed by its palette: a
//! 32-bit little-endian count and that many little-endian NBT compounds,
//! each a block state (`name`, `states`, and `version`, the game version
//! that wrote the state's form). A layer of 0 bits has neither words nor a
//! count: its one block state follows the header, as the game writes the
//! all-air second layer of a sub-chunk with waterlogged blocks. Version 1 has one layer and no count. The
//! second layer, when there is one, holds what shares the first's position,
//! such as the water of a waterlogged block.
//!
//! Before 1.2.13 (versions 0 and 2 to 7) a sub-chunk was a number for each
//! position's block, a byte, and its metadata, four bits, in the same order,
//! then for a while its light. It reads as one layer of states of names and
//! metadata ([`crate::upgrade::by_number`]), and an edited one is written in
//! the form since. Before 1.0 a chunk was one record of the whole 128 high
//! ([`SubChunk::of_terrain`]).

use cubit_nbt::{Flavor, NamedTag};

use crate::storage;

/// One layer of a sub-chunk: a block state for each of its 4096 positions.
#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    /// The bits per index the layer was stored with.
    pub bits: u8,
    /// The header's bit 0: a palette of runtime numbers. Saved worlds hold 0.
    pub runtime: bool,
    /// The palette index of each position, in [`storage::index`] order.
    pub indices: Vec<u16>,
    /// The block states, as the game stored them.
    pub palette: Vec<NamedTag>,
    /// What the storage holds in bits no index uses ([`storage::unused`]).
    pub unused: Vec<(u16, u32)>,
}

impl Layer {
    /// A layer of block numbers and metadata of before 1.2.13.
    fn of_numbers(ids: &[u8], data: &[u8]) -> Self {
        let mut places: std::collections::HashMap<(u8, u8), u16> = std::collections::HashMap::new();
        let mut palette = Vec::new();
        let indices = ids
            .iter()
            .enumerate()
            .map(|(i, id)| {
                let metadata = data[i / 2] >> (4 * (i & 1)) & 15;
                *places.entry((*id, metadata)).or_insert_with(|| {
                    let name = crate::upgrade::by_number(*id).unwrap_or("minecraft:info_update");
                    palette.push(crate::upgrade::with_metadata(name, i16::from(metadata)));
                    u16::try_from(palette.len() - 1).unwrap_or(u16::MAX)
                })
            })
            .collect();
        Self { bits: storage::bits_for(palette.len()), runtime: false, indices, palette, unused: Vec::new() }
    }

    /// The block state at a position, each from 0 to 15.
    pub fn state(&self, x: usize, y: usize, z: usize) -> Option<&NamedTag> {
        self.palette.get(usize::from(*self.indices.get(storage::index(x, y, z))?))
    }
}

/// A sub-chunk, read.
#[derive(Clone, Debug, PartialEq)]
pub struct SubChunk {
    pub version: u8,
    /// The y index stored in a version 9 sub-chunk.
    pub y: Option<i8>,
    pub layers: Vec<Layer>,
    /// The record of a form of before 1.2.13, which is written as it was.
    pub numbers: Option<Vec<u8>>,
}

/// Why a sub-chunk does not read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SubChunkError {
    /// A form Cubit does not read: newer than it knows.
    Version(u8),
    /// The bytes end or disagree with the form, at a byte offset.
    Malformed { at: usize, reason: String },
}

impl std::fmt::Display for SubChunkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Version(v) => write!(f, "sub-chunk version {v}, which Cubit does not read"),
            Self::Malformed { at, reason } => write!(f, "{reason} at byte {at}"),
        }
    }
}

impl std::error::Error for SubChunkError {}

fn malformed(at: usize, reason: impl Into<String>) -> SubChunkError {
    SubChunkError::Malformed { at, reason: reason.into() }
}

/// The bytes of a chunk of before 1.0: 32768 blocks and their metadata,
/// light and sky light, then its heights and its biomes with their colours.
const TERRAIN: usize = 32768 + 3 * 16384 + 256 + 1024;

impl SubChunk {
    /// Sub-chunk `sy` (0 to 7) of a chunk of before 1.0 (the `LegacyTerrain`
    /// record, tag 48): blocks in the order x, z, y, 128 high.
    pub fn of_terrain(bytes: &[u8], sy: i8) -> Result<Option<Self>, SubChunkError> {
        if bytes.len() != TERRAIN {
            return Err(malformed(0, format!("{} bytes of terrain, not {TERRAIN}", bytes.len())));
        }
        let Some(sy) = usize::try_from(sy).ok().filter(|sy| *sy < 8) else { return Ok(None) };
        let (mut ids, mut data) = (vec![0; storage::VOLUME], vec![0; storage::VOLUME / 2]);
        for column in 0..256 {
            let (from, to) = (column * 128 + sy * 16, column * 16);
            ids[to..to + 16].copy_from_slice(&bytes[from..from + 16]);
            data[to / 2..to / 2 + 8].copy_from_slice(&bytes[32768 + from / 2..32768 + from / 2 + 8]);
        }
        if ids.iter().all(|id| *id == 0) {
            return Ok(None);
        }
        Ok(Some(Self { version: 8, y: None, layers: vec![Layer::of_numbers(&ids, &data)], numbers: None }))
    }

    pub fn read(bytes: &[u8]) -> Result<Self, SubChunkError> {
        let version = *bytes.first().ok_or_else(|| malformed(0, "an empty record"))?;
        let mut at = 1;
        let (count, y) = match version {
            1 => (1, None),
            8 => {
                at += 1;
                (*bytes.get(1).ok_or_else(|| malformed(1, "no layer count"))?, None)
            }
            9 => {
                at += 2;
                let count = *bytes.get(1).ok_or_else(|| malformed(1, "no layer count"))?;
                let y = i8::from_le_bytes([*bytes.get(2).ok_or_else(|| malformed(2, "no y index"))?]);
                (count, Some(y))
            }
            0 | 2..=7 => {
                let ids = bytes.get(1..4097).ok_or_else(|| malformed(1, "fewer than 4096 blocks"))?;
                let data =
                    bytes.get(4097..6145).ok_or_else(|| malformed(4097, "fewer than 4096 metadata"))?;
                let layers = vec![Layer::of_numbers(ids, data)];
                return Ok(Self { version, y: None, layers, numbers: Some(bytes.to_vec()) });
            }
            other => return Err(SubChunkError::Version(other)),
        };
        let mut layers = Vec::with_capacity(usize::from(count));
        for _ in 0..count {
            let header = *bytes.get(at).ok_or_else(|| malformed(at, "a layer without its header"))?;
            at += 1;
            let bits = header >> 1;
            let runtime = header & 1 == 1;
            if runtime {
                return Err(malformed(
                    at - 1,
                    "a layer of runtime block numbers, which saved worlds do not hold",
                ));
            }
            if !storage::BITS.contains(&bits) {
                return Err(malformed(at - 1, format!("a layer of {bits} bits per block")));
            }
            let len = storage::word_count(bits) * 4;
            let words = bytes.get(at..at + len).ok_or_else(|| malformed(at, "a layer cut short"))?;
            let indices = storage::unpack(bits, words).ok_or_else(|| malformed(at, "a layer's words"))?;
            at += len;
            // With 0 bits the one block state follows the header, without a count.
            let n = if bits == 0 {
                1
            } else {
                let n = bytes.get(at..at + 4).ok_or_else(|| malformed(at, "no palette count"))?;
                let n = u32::from_le_bytes([n[0], n[1], n[2], n[3]]) as usize;
                at += 4;
                if n == 0 || n > storage::VOLUME {
                    return Err(malformed(at - 4, format!("a palette of {n} block states")));
                }
                n
            };
            let mut palette = Vec::with_capacity(n);
            for _ in 0..n {
                let rest = bytes.get(at..).unwrap_or_default();
                let (state, used) = cubit_nbt::from_slice_prefix(rest, Flavor::Bedrock)
                    .map_err(|e| malformed(at, format!("a block state: {e}")))?;
                palette.push(state);
                at += used;
            }
            if let Some(&i) = indices.iter().find(|&&i| usize::from(i) >= n) {
                return Err(malformed(at, format!("a position names palette entry {i} of {n}")));
            }
            layers.push(Layer { bits, runtime, indices, palette, unused: storage::unused(bits, words) });
        }
        if at != bytes.len() {
            return Err(malformed(at, format!("{} bytes after the last layer", bytes.len() - at)));
        }
        Ok(Self { version, y, layers, numbers: None })
    }

    /// The record's bytes, in the form it was read in.
    pub fn write(&self) -> Result<Vec<u8>, cubit_nbt::Error> {
        if let Some(bytes) = &self.numbers {
            return Ok(bytes.clone());
        }
        let mut out = vec![self.version];
        match self.version {
            1 => {}
            8 => out.push(u8::try_from(self.layers.len()).unwrap_or(u8::MAX)),
            _ => {
                out.push(u8::try_from(self.layers.len()).unwrap_or(u8::MAX));
                out.extend_from_slice(&self.y.unwrap_or(0).to_le_bytes());
            }
        }
        for layer in &self.layers {
            out.push(layer.bits << 1 | u8::from(layer.runtime));
            let start = out.len();
            out.extend_from_slice(&storage::pack(layer.bits, &layer.indices));
            for (word, bits) in &layer.unused {
                for (b, add) in out[start + usize::from(*word) * 4..].iter_mut().zip(bits.to_le_bytes()) {
                    *b |= add;
                }
            }
            if layer.bits != 0 {
                out.extend_from_slice(&u32::try_from(layer.palette.len()).unwrap_or(u32::MAX).to_le_bytes());
            }
            for state in &layer.palette {
                cubit_nbt::write_into(&mut out, state, Flavor::Bedrock)?;
            }
        }
        Ok(out)
    }
}

/// A block state's name and properties as text: `minecraft:stone` or
/// `minecraft:oak_log[pillar_axis=y]`, properties in the order stored.
pub fn state_text(state: &NamedTag) -> String {
    let Some(root) = state.tag.as_compound() else { return "(not a block state)".to_owned() };
    let name = root.get_str("name").unwrap_or("(no name)");
    let props: Vec<String> = root
        .get_compound("states")
        .map(|s| {
            s.iter()
                .map(|(k, v)| {
                    let value = match v {
                        cubit_nbt::Tag::String(s) => s.to_string_lossy().into_owned(),
                        cubit_nbt::Tag::Byte(b) => {
                            if *b == 0 {
                                "false".to_owned()
                            } else if *b == 1 {
                                "true".to_owned()
                            } else {
                                b.to_string()
                            }
                        }
                        other => other.as_i64().map_or_else(|| format!("{other:?}"), |n| n.to_string()),
                    };
                    format!("{}={value}", k.to_string_lossy())
                })
                .collect()
        })
        .unwrap_or_default();
    if props.is_empty() { name.to_owned() } else { format!("{name}[{}]", props.join(",")) }
}

/// A block state as the game's commands write it, such as
/// `minecraft:oak_log ["pillar_axis"="x"]`: text quoted, bytes of 0 and 1 as
/// false and true, other numbers bare. `setblock` and `testforblock` take it.
pub fn state_command(state: &NamedTag) -> String {
    let Some(root) = state.tag.as_compound() else { return String::new() };
    let name = root.get_str("name").unwrap_or_default();
    let props: Vec<String> = root
        .get_compound("states")
        .map(|s| {
            s.iter()
                .map(|(k, v)| {
                    let value = match v {
                        cubit_nbt::Tag::String(s) => format!("\"{}\"", s.to_string_lossy()),
                        cubit_nbt::Tag::Byte(0) => "false".to_owned(),
                        cubit_nbt::Tag::Byte(1) => "true".to_owned(),
                        other => other.as_i64().map_or_else(|| format!("{other:?}"), |n| n.to_string()),
                    };
                    format!("\"{}\"={value}", k.to_string_lossy())
                })
                .collect()
        })
        .unwrap_or_default();
    if props.is_empty() { name.to_owned() } else { format!("{name} [{}]", props.join(",")) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cubit_nbt::{Compound, Tag};

    fn state(name: &str) -> NamedTag {
        let mut c = Compound::new();
        c.insert("name", Tag::String(name.into()));
        c.insert("states", Tag::Compound(Compound::new()));
        c.insert("version", Tag::Int(18_168_865));
        NamedTag::new(Tag::Compound(c))
    }

    /// A first layer of 1 bit (stone and water) and a second of 0 bits,
    /// all air, laid out as the game wrote one: no count after the 0-bit header.
    #[test]
    fn a_zero_bit_layer_has_its_state_without_a_count() {
        let mut bytes = vec![9, 2, 0xFF, 1 << 1];
        let indices: Vec<u16> = (0..storage::VOLUME).map(|i| u16::from(i % 3 == 0)).collect();
        bytes.extend_from_slice(&storage::pack(1, &indices));
        bytes.extend_from_slice(&2u32.to_le_bytes());
        for n in ["minecraft:stone", "minecraft:water"] {
            cubit_nbt::write_into(&mut bytes, &state(n), Flavor::Bedrock).unwrap();
        }
        bytes.push(0);
        cubit_nbt::write_into(&mut bytes, &state("minecraft:air"), Flavor::Bedrock).unwrap();
        let sub = SubChunk::read(&bytes).unwrap();
        assert_eq!(sub.y, Some(-1));
        assert_eq!(sub.layers[1].bits, 0);
        assert_eq!(state_text(sub.layers[1].state(5, 5, 5).unwrap()), "minecraft:air");
        assert_eq!(state_text(sub.layers[0].state(0, 0, 0).unwrap()), "minecraft:water");
        assert_eq!(state_text(sub.layers[0].state(0, 1, 0).unwrap()), "minecraft:stone");
        assert_eq!(sub.write().unwrap(), bytes);
    }
}
