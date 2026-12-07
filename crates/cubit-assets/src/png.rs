//! A PNG decoder (ISO/IEC 15948) to RGBA, for the game's textures.
//!
//! Handles every colour type and bit depth, palettes with transparency,
//! `tRNS` for grey and true colour, and the five row filters. Interlaced
//! images are refused; the game's textures are not interlaced.

// Sample arithmetic narrows values whose range the bit depth bounds.
#![allow(clippy::cast_possible_truncation)]

use std::io::Read;

use flate2::read::ZlibDecoder;

/// An image as 8-bit RGBA, rows top to bottom.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

const SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

fn be32(b: &[u8]) -> u32 {
    u32::from_be_bytes([b[0], b[1], b[2], b[3]])
}

/// Decodes a PNG file.
pub fn decode(data: &[u8]) -> Result<Image, String> {
    if !data.starts_with(SIGNATURE) {
        return Err("not a PNG file".into());
    }
    let mut at = 8;
    let (mut width, mut height, mut depth, mut color) = (0u32, 0u32, 0u8, 0u8);
    let mut palette: Vec<[u8; 4]> = Vec::new();
    let mut trns: Vec<u8> = Vec::new();
    let mut idat = Vec::new();
    let mut seen_header = false;
    loop {
        let head = data.get(at..at + 8).ok_or("chunk header is cut off")?;
        let len = be32(head) as usize;
        let kind = &head[4..8];
        let body = data.get(at + 8..at + 8 + len).ok_or("chunk is cut off")?;
        data.get(at + 8 + len..at + 12 + len).ok_or("chunk CRC is cut off")?;
        match kind {
            b"IHDR" => {
                if body.len() != 13 {
                    return Err("bad IHDR".into());
                }
                width = be32(&body[0..4]);
                height = be32(&body[4..8]);
                depth = body[8];
                color = body[9];
                if body[10] != 0 || body[11] != 0 {
                    return Err("unknown compression or filter method".into());
                }
                if body[12] != 0 {
                    return Err("interlaced images are not supported".into());
                }
                if width == 0 || height == 0 || u64::from(width) * u64::from(height) > 1 << 26 {
                    return Err("image size out of range".into());
                }
                seen_header = true;
            }
            b"PLTE" => {
                palette = body.as_chunks::<3>().0.iter().map(|c| [c[0], c[1], c[2], 255]).collect();
            }
            b"tRNS" => trns = body.to_vec(),
            b"IDAT" => idat.extend_from_slice(body),
            b"IEND" => break,
            _ => {}
        }
        at += 12 + len;
    }
    if !seen_header {
        return Err("no IHDR".into());
    }
    let channels: usize = match color {
        0 => 1,
        2 => 3,
        3 => 1,
        4 => 2,
        6 => 4,
        _ => return Err(format!("unknown colour type {color}")),
    };
    let valid_depth = match color {
        0 => matches!(depth, 1 | 2 | 4 | 8 | 16),
        3 => matches!(depth, 1 | 2 | 4 | 8),
        _ => matches!(depth, 8 | 16),
    };
    if !valid_depth {
        return Err(format!("bit depth {depth} is not valid for colour type {color}"));
    }
    for (entry, &alpha) in palette.iter_mut().zip(&trns) {
        entry[3] = alpha;
    }

    let (w, h) = (width as usize, height as usize);
    let bits_per_pixel = channels * usize::from(depth);
    let stride = (w * bits_per_pixel).div_ceil(8);
    let bpp = bits_per_pixel.div_ceil(8).max(1);
    let mut raw = Vec::with_capacity((stride + 1) * h);
    ZlibDecoder::new(&idat[..]).read_to_end(&mut raw).map_err(|e| format!("image data: {e}"))?;
    if raw.len() < (stride + 1) * h {
        return Err("image data is cut off".into());
    }

    // Undo the row filters in place.
    let mut pixels = vec![0u8; stride * h];
    for y in 0..h {
        let filter = raw[y * (stride + 1)];
        let line = &raw[y * (stride + 1) + 1..(y + 1) * (stride + 1)];
        let (done, rest) = pixels.split_at_mut(y * stride);
        let prev = if y > 0 { &done[(y - 1) * stride..] } else { &[][..] };
        let cur = &mut rest[..stride];
        for x in 0..stride {
            let a = if x >= bpp { cur[x - bpp] } else { 0 };
            let b = if y > 0 { prev[x] } else { 0 };
            let c = if x >= bpp && y > 0 { prev[x - bpp] } else { 0 };
            let predictor = match filter {
                0 => 0,
                1 => a,
                2 => b,
                3 => ((u16::from(a) + u16::from(b)) / 2) as u8,
                4 => {
                    let p = i16::from(a) + i16::from(b) - i16::from(c);
                    let (pa, pb, pc) =
                        ((p - i16::from(a)).abs(), (p - i16::from(b)).abs(), (p - i16::from(c)).abs());
                    if pa <= pb && pa <= pc {
                        a
                    } else if pb <= pc {
                        b
                    } else {
                        c
                    }
                }
                f => return Err(format!("unknown row filter {f}")),
            };
            cur[x] = line[x].wrapping_add(predictor);
        }
    }

    // Expand to RGBA.
    let sample = |row: &[u8], index: usize| -> u16 {
        match depth {
            16 => u16::from_be_bytes([row[index * 2], row[index * 2 + 1]]),
            8 => u16::from(row[index]),
            d => {
                let d = usize::from(d);
                let bit = index * d;
                let byte = row[bit / 8];
                let shift = 8 - d - bit % 8;
                u16::from((byte >> shift) & ((1u8 << d) - 1))
            }
        }
    };
    // Grey and colour samples scaled to 8 bits; tRNS compares the unscaled values.
    let to8 = |v: u16| -> u8 {
        match depth {
            16 => (v >> 8) as u8,
            8 => v as u8,
            d => ((u32::from(v) * 255) / ((1u32 << d) - 1)) as u8,
        }
    };
    let trns_key = |i: usize| trns.get(i * 2..i * 2 + 2).map(|b| u16::from_be_bytes([b[0], b[1]]));
    let mut rgba = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        let row = &pixels[y * stride..(y + 1) * stride];
        for x in 0..w {
            let px = match color {
                0 => {
                    let g = sample(row, x);
                    let a = if trns_key(0) == Some(g) { 0 } else { 255 };
                    let g = to8(g);
                    [g, g, g, a]
                }
                2 => {
                    let (r, g, b) = (sample(row, x * 3), sample(row, x * 3 + 1), sample(row, x * 3 + 2));
                    let a = if (trns_key(0), trns_key(1), trns_key(2)) == (Some(r), Some(g), Some(b)) {
                        0
                    } else {
                        255
                    };
                    [to8(r), to8(g), to8(b), a]
                }
                3 => *palette.get(usize::from(sample(row, x))).ok_or("palette index out of range")?,
                4 => {
                    let g = to8(sample(row, x * 2));
                    [g, g, g, to8(sample(row, x * 2 + 1))]
                }
                _ => [
                    to8(sample(row, x * 4)),
                    to8(sample(row, x * 4 + 1)),
                    to8(sample(row, x * 4 + 2)),
                    to8(sample(row, x * 4 + 3)),
                ],
            };
            rgba.extend_from_slice(&px);
        }
    }
    Ok(Image { width, height, rgba })
}
