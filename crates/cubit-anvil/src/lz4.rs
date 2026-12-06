//! LZ4 chunk compression, as the game writes it (compression id 4).
//!
//! The game uses lz4-java's `LZ4BlockOutputStream` and `LZ4BlockInputStream`
//! with their defaults. That is not the LZ4 frame format: the data is a
//! series of blocks, each with a 21-byte header, ended by an empty block.
//!
//! ```text
//! "LZ4Block"   8 bytes  magic
//! token        1 byte   method (0x10 raw, 0x20 LZ4) | (log2(block size) - 10)
//! compressed   i32 LE   length of the data that follows
//! original     i32 LE   length after decompression
//! checksum     i32 LE   XXH32 of the original bytes, seed 0x9747B28C,
//!                       lower 28 bits
//! ```
//!
//! The end block is raw, with both lengths and the checksum zero. The game
//! stops reading there. Blocks hold at most 64 KiB of original data.

use std::fmt;

const MAGIC: &[u8; 8] = b"LZ4Block";
const HEADER_LEN: usize = 21;
const METHOD_RAW: u8 = 0x10;
const METHOD_LZ4: u8 = 0x20;
const LEVEL_BASE: u32 = 10;
/// The game's block size, 64 KiB: lz4-java's default.
const BLOCK_SIZE: usize = 1 << 16;
const CHECKSUM_SEED: u32 = 0x9747_B28C;
const CHECKSUM_MASK: u32 = 0x0FFF_FFFF;

/// Why LZ4 data could not be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lz4Error(String);

impl fmt::Display for Lz4Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Lz4Error {}

fn err(message: impl Into<String>) -> Lz4Error {
    Lz4Error(message.into())
}

/// Decodes an lz4-java block stream, stopping at the end block as the game does.
pub fn decode_stream(data: &[u8]) -> Result<Vec<u8>, Lz4Error> {
    let mut out = Vec::with_capacity(data.len() * 3);
    let mut at = 0;
    loop {
        let header = data
            .get(at..at + HEADER_LEN)
            .ok_or_else(|| err(format!("block header at byte {at} is cut off")))?;
        if &header[..8] != MAGIC {
            return Err(err(format!("block at byte {at} does not start with LZ4Block")));
        }
        let token = header[8];
        let method = token & 0xF0;
        let max_len = 1usize << (LEVEL_BASE + u32::from(token & 0x0F));
        let compressed = le_len(&header[9..13]);
        let original = le_len(&header[13..17]);
        let check = u32::from_le_bytes([header[17], header[18], header[19], header[20]]);
        let (Some(compressed), Some(original)) = (compressed, original) else {
            return Err(err(format!("block at byte {at} has a negative length")));
        };
        if method != METHOD_RAW && method != METHOD_LZ4 {
            return Err(err(format!("block at byte {at} has unknown method {method:#04x}")));
        }
        if original > max_len
            || (original == 0) != (compressed == 0)
            || (method == METHOD_RAW && original != compressed)
        {
            return Err(err(format!("block at byte {at} has inconsistent lengths")));
        }
        at += HEADER_LEN;
        if original == 0 {
            if check != 0 {
                return Err(err("end block has a checksum"));
            }
            return Ok(out);
        }
        let body = data
            .get(at..at + compressed)
            .ok_or_else(|| err(format!("block at byte {} is cut off", at - HEADER_LEN)))?;
        let start = out.len();
        if method == METHOD_RAW {
            out.extend_from_slice(body);
        } else {
            decompress_block(body, &mut out, original)?;
        }
        if xxh32(&out[start..], CHECKSUM_SEED) & CHECKSUM_MASK != check {
            return Err(err(format!("block at byte {} fails its checksum", at - HEADER_LEN)));
        }
        at += compressed;
    }
}

/// Encodes data as an lz4-java block stream that the game reads.
pub fn encode_stream(data: &[u8]) -> Vec<u8> {
    #[allow(clippy::cast_possible_truncation)] // BLOCK_SIZE is a power of two below 2^32.
    let level = (BLOCK_SIZE.trailing_zeros() - LEVEL_BASE) as u8;
    let mut out = Vec::with_capacity(data.len() / 2 + HEADER_LEN * 2);
    for block in data.chunks(BLOCK_SIZE) {
        let compressed = compress_block(block);
        let (method, body) =
            if compressed.len() >= block.len() { (METHOD_RAW, block) } else { (METHOD_LZ4, &compressed[..]) };
        write_header(
            &mut out,
            method | level,
            body.len(),
            block.len(),
            xxh32(block, CHECKSUM_SEED) & CHECKSUM_MASK,
        );
        out.extend_from_slice(body);
    }
    write_header(&mut out, METHOD_RAW | level, 0, 0, 0);
    out
}

fn le_len(bytes: &[u8]) -> Option<usize> {
    usize::try_from(i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])).ok()
}

fn write_header(out: &mut Vec<u8>, token: u8, compressed: usize, original: usize, check: u32) {
    // Both lengths are at most BLOCK_SIZE plus LZ4's worst-case growth, far below i32::MAX.
    let len = |n: usize| i32::try_from(n).unwrap_or(i32::MAX).to_le_bytes();
    out.extend_from_slice(MAGIC);
    out.push(token);
    out.extend_from_slice(&len(compressed));
    out.extend_from_slice(&len(original));
    out.extend_from_slice(&check.to_le_bytes());
}

// LZ4 block format: https://github.com/lz4/lz4/blob/dev/doc/lz4_Block_format.md

const MIN_MATCH: usize = 4;
/// The last match must start at least this many bytes before the end.
const MF_LIMIT: usize = 12;
/// The last bytes of a block are always literals.
const LAST_LITERALS: usize = 5;
const MAX_OFFSET: usize = 65_535;
const HASH_LOG: u32 = 14;

/// Decompresses one LZ4 block, which must expand to exactly `expected` bytes.
fn decompress_block(src: &[u8], out: &mut Vec<u8>, expected: usize) -> Result<(), Lz4Error> {
    let start = out.len();
    let corrupt = || err("LZ4 block is corrupt");
    let mut i = 0;
    loop {
        let token = *src.get(i).ok_or_else(corrupt)?;
        i += 1;
        let literals = read_length(src, &mut i, usize::from(token >> 4)).ok_or_else(corrupt)?;
        let lit = src.get(i..i + literals).ok_or_else(corrupt)?;
        if out.len() - start + literals > expected {
            return Err(corrupt());
        }
        out.extend_from_slice(lit);
        i += literals;
        if i == src.len() {
            break; // The last sequence holds only literals.
        }
        let offset = usize::from(u16::from_le_bytes([
            *src.get(i).ok_or_else(corrupt)?,
            *src.get(i + 1).ok_or_else(corrupt)?,
        ]));
        i += 2;
        let length = read_length(src, &mut i, usize::from(token & 0x0F)).ok_or_else(corrupt)? + MIN_MATCH;
        if offset == 0 || offset > out.len() - start || out.len() - start + length > expected {
            return Err(corrupt());
        }
        let from = out.len() - offset;
        if offset >= length {
            out.extend_from_within(from..from + length);
        } else {
            // Overlapping copy: the match repeats the bytes it is producing.
            for k in 0..length {
                let byte = out[from + k];
                out.push(byte);
            }
        }
    }
    if out.len() - start == expected { Ok(()) } else { Err(err("LZ4 block has the wrong length")) }
}

/// A length whose 4-bit start is extended by bytes while they are 255.
fn read_length(src: &[u8], i: &mut usize, nibble: usize) -> Option<usize> {
    let mut length = nibble;
    if nibble == 15 {
        loop {
            let byte = *src.get(*i)?;
            *i += 1;
            length = length.checked_add(usize::from(byte))?;
            if byte != 255 {
                break;
            }
        }
    }
    Some(length)
}

fn read_u32(src: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([src[at], src[at + 1], src[at + 2], src[at + 3]])
}

/// Compresses one block with a greedy hash-table match finder.
fn compress_block(src: &[u8]) -> Vec<u8> {
    let n = src.len();
    let mut out = Vec::with_capacity(n + n / 255 + 16);
    let mut anchor = 0;
    if n > MF_LIMIT {
        let mut table = vec![usize::MAX; 1 << HASH_LOG];
        let hash = |v: u32| (v.wrapping_mul(2_654_435_761) >> (32 - HASH_LOG)) as usize;
        let last_match_start = n - MF_LIMIT;
        let match_end_limit = n - LAST_LITERALS;
        let mut i = 0;
        while i <= last_match_start {
            let value = read_u32(src, i);
            let slot = hash(value);
            let candidate = table[slot];
            table[slot] = i;
            if candidate != usize::MAX && i - candidate <= MAX_OFFSET && read_u32(src, candidate) == value {
                let mut length = MIN_MATCH;
                while i + length < match_end_limit && src[candidate + length] == src[i + length] {
                    length += 1;
                }
                write_sequence(&mut out, &src[anchor..i], Some((i - candidate, length)));
                i += length;
                anchor = i;
            } else {
                i += 1;
            }
        }
    }
    write_sequence(&mut out, &src[anchor..], None);
    out
}

fn write_sequence(out: &mut Vec<u8>, literals: &[u8], matched: Option<(usize, usize)>) {
    let lit = literals.len();
    let match_extra = matched.map_or(0, |(_, length)| length - MIN_MATCH);
    #[allow(clippy::cast_possible_truncation)] // Both nibbles are capped at 15.
    out.push(((lit.min(15) as u8) << 4) | match_extra.min(15) as u8);
    write_length(out, lit);
    out.extend_from_slice(literals);
    if let Some((offset, _)) = matched {
        #[allow(clippy::cast_possible_truncation)] // Offsets are at most MAX_OFFSET.
        out.extend_from_slice(&(offset as u16).to_le_bytes());
        write_length(out, match_extra);
    }
}

fn write_length(out: &mut Vec<u8>, length: usize) {
    if length >= 15 {
        let mut rest = length - 15;
        while rest >= 255 {
            out.push(255);
            rest -= 255;
        }
        #[allow(clippy::cast_possible_truncation)] // Below 255 here.
        out.push(rest as u8);
    }
}

// XXH32: https://github.com/Cyan4973/xxHash/blob/dev/doc/xxhash_spec.md

const P1: u32 = 2_654_435_761;
const P2: u32 = 2_246_822_519;
const P3: u32 = 3_266_489_917;
const P4: u32 = 668_265_263;
const P5: u32 = 374_761_393;

fn round(acc: u32, lane: u32) -> u32 {
    acc.wrapping_add(lane.wrapping_mul(P2)).rotate_left(13).wrapping_mul(P1)
}

/// The 32-bit xxHash of `data`.
pub fn xxh32(data: &[u8], seed: u32) -> u32 {
    let (stripes, tail) = data.as_chunks::<16>();
    let mut h = if data.len() >= 16 {
        let mut v =
            [seed.wrapping_add(P1).wrapping_add(P2), seed.wrapping_add(P2), seed, seed.wrapping_sub(P1)];
        for stripe in stripes {
            for (k, acc) in v.iter_mut().enumerate() {
                *acc = round(*acc, read_u32(stripe, k * 4));
            }
        }
        v[0].rotate_left(1)
            .wrapping_add(v[1].rotate_left(7))
            .wrapping_add(v[2].rotate_left(12))
            .wrapping_add(v[3].rotate_left(18))
    } else {
        seed.wrapping_add(P5)
    };
    #[allow(clippy::cast_possible_truncation)] // The spec adds the length modulo 2^32.
    {
        h = h.wrapping_add(data.len() as u32);
    }
    let (words, bytes) = tail.as_chunks::<4>();
    for word in words {
        h = h.wrapping_add(u32::from_le_bytes(*word).wrapping_mul(P3)).rotate_left(17).wrapping_mul(P4);
    }
    for &byte in bytes {
        h = h.wrapping_add(u32::from(byte).wrapping_mul(P5)).rotate_left(11).wrapping_mul(P1);
    }
    h ^= h >> 15;
    h = h.wrapping_mul(P2);
    h ^= h >> 13;
    h = h.wrapping_mul(P3);
    h ^ (h >> 16)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xxh32_matches_reference_vectors() {
        assert_eq!(xxh32(b"", 0), 0x02CC_5D05);
        assert_eq!(xxh32(b"abc", 0), 0x32D1_53FF);
    }

    fn sample(len: usize) -> Vec<u8> {
        // Repetitive like chunk NBT, with some noise.
        let mut state = 0x1234_5678u32;
        (0..len)
            .map(|i| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                #[allow(clippy::cast_possible_truncation)]
                if i % 7 == 0 { state as u8 } else { (i / 64) as u8 }
            })
            .collect()
    }

    #[test]
    fn streams_round_trip_at_block_edges() {
        for len in [0, 1, 12, 13, 100, BLOCK_SIZE - 1, BLOCK_SIZE, BLOCK_SIZE + 1, 3 * BLOCK_SIZE + 17] {
            let data = sample(len);
            let encoded = encode_stream(&data);
            assert_eq!(decode_stream(&encoded).unwrap(), data, "length {len}");
        }
    }

    #[test]
    fn incompressible_blocks_are_stored_raw() {
        let mut state = 99u32;
        let noise: Vec<u8> = (0..5000)
            .map(|_| {
                state = state.wrapping_mul(1_103_515_245).wrapping_add(12345);
                (state >> 24) as u8
            })
            .collect();
        let encoded = encode_stream(&noise);
        assert_eq!(encoded[8] & 0xF0, METHOD_RAW);
        assert_eq!(decode_stream(&encoded).unwrap(), noise);
    }

    #[test]
    fn damage_is_reported_not_panicked() {
        let data = sample(20_000);
        let encoded = encode_stream(&data);
        assert!(decode_stream(&encoded[..encoded.len() - 1]).is_err(), "missing end block");
        for at in [0, 8, 9, 13, 17, 21, 30, 400] {
            let mut bad = encoded.clone();
            bad[at] ^= 0x5A;
            assert!(decode_stream(&bad).is_err(), "flipped byte {at}");
        }
        assert!(decode_stream(&[]).is_err());
    }

    #[test]
    fn reading_stops_at_the_end_block() {
        let mut encoded = encode_stream(b"chunk");
        encoded.extend_from_slice(b"anything after the end block");
        assert_eq!(decode_stream(&encoded).unwrap(), b"chunk");
    }
}
