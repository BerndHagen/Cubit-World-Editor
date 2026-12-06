//! Java's modified UTF-8, as written by `DataOutput.writeUTF`.
//!
//! It differs from UTF-8 in two ways: U+0000 is written as `C0 80`, and
//! characters above U+FFFF are written as two three-byte surrogates.

/// Encodes `text` as modified UTF-8.
pub(crate) fn encode(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let mut units = [0u16; 2];
    for ch in text.chars() {
        for &unit in ch.encode_utf16(&mut units).iter() {
            push_unit(&mut out, unit);
        }
    }
    out
}

#[allow(clippy::cast_possible_truncation)] // Each value is masked to the bits written.
fn push_unit(out: &mut Vec<u8>, unit: u16) {
    match unit {
        0x0001..=0x007F => out.push(unit as u8),
        0x0000 | 0x0080..=0x07FF => {
            out.push(0xC0 | (unit >> 6) as u8);
            out.push(0x80 | (unit & 0x3F) as u8);
        }
        _ => {
            out.push(0xE0 | (unit >> 12) as u8);
            out.push(0x80 | ((unit >> 6) & 0x3F) as u8);
            out.push(0x80 | (unit & 0x3F) as u8);
        }
    }
}

/// Decodes modified UTF-8 the way `DataInput.readUTF` does.
///
/// Returns `None` for malformed sequences or unpaired surrogates, which have
/// no `String` representation.
pub(crate) fn decode(bytes: &[u8]) -> Option<String> {
    let mut units = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let b0 = u16::from(bytes[i]);
        match b0 >> 4 {
            0x0..=0x7 => {
                units.push(b0);
                i += 1;
            }
            0xC | 0xD => {
                let b1 = continuation(bytes.get(i + 1))?;
                units.push(((b0 & 0x1F) << 6) | b1);
                i += 2;
            }
            0xE => {
                let b1 = continuation(bytes.get(i + 1))?;
                let b2 = continuation(bytes.get(i + 2))?;
                units.push(((b0 & 0x0F) << 12) | (b1 << 6) | b2);
                i += 3;
            }
            _ => return None,
        }
    }
    char::decode_utf16(units).collect::<Result<String, _>>().ok()
}

fn continuation(byte: Option<&u8>) -> Option<u16> {
    let byte = *byte?;
    (byte & 0xC0 == 0x80).then_some(u16::from(byte & 0x3F))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn null_and_supplementary_characters() {
        let text = "a\0\u{1F600}";
        let bytes = encode(text);
        assert_eq!(bytes, [b'a', 0xC0, 0x80, 0xED, 0xA0, 0xBD, 0xED, 0xB8, 0x80]);
        assert_eq!(decode(&bytes).as_deref(), Some(text));
    }

    #[test]
    fn two_and_three_byte_characters() {
        let text = "ä€";
        assert_eq!(encode(text), "ä€".as_bytes());
        assert_eq!(decode(text.as_bytes()).as_deref(), Some(text));
    }

    #[test]
    fn rejects_four_byte_utf8_and_lone_surrogates() {
        assert_eq!(decode("\u{1F600}".as_bytes()), None);
        assert_eq!(decode(&[0xED, 0xA0, 0xBD]), None);
        assert_eq!(decode(&[0xC3]), None);
    }
}
