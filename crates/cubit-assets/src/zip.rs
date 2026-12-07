//! Reads files from a zip archive such as the game's client jar.
//!
//! Supports stored and deflated entries and ZIP64 archives, and checks every
//! entry's length and CRC-32. Encrypted entries are refused.

use std::collections::HashMap;
use std::io::Read;
use std::path::Path;

use flate2::Crc;
use flate2::read::DeflateDecoder;

use crate::AssetError;

const EOCD: u32 = 0x0605_4b50;
const ZIP64_LOCATOR: u32 = 0x0706_4b50;
const ZIP64_EOCD: u32 = 0x0606_4b50;
const CENTRAL: u32 = 0x0201_4b50;
const LOCAL: u32 = 0x0403_4b50;

#[derive(Clone, Copy, Debug)]
struct Entry {
    method: u16,
    compressed: u64,
    size: u64,
    crc: u32,
    local: u64,
}

/// An open zip archive, held in memory.
#[derive(Debug)]
pub struct Archive {
    data: Vec<u8>,
    entries: HashMap<String, Entry>,
}

fn u16_at(d: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(d.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(d: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?))
}

fn u64_at(d: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(d.get(at..at + 8)?.try_into().ok()?))
}

fn bad(reason: &str) -> AssetError {
    AssetError::Archive(reason.to_owned())
}

impl Archive {
    pub fn open(path: &Path) -> Result<Self, AssetError> {
        let data = std::fs::read(path).map_err(|e| AssetError::Io(path.to_owned(), e))?;
        Self::from_bytes(data)
    }

    pub fn from_bytes(data: Vec<u8>) -> Result<Self, AssetError> {
        // The end record sits in the last 22 bytes plus a comment of up to 65535.
        let search_from = data.len().saturating_sub(22 + 0xFFFF);
        let eocd = (search_from..=data.len().saturating_sub(22))
            .rev()
            .find(|&i| u32_at(&data, i) == Some(EOCD))
            .ok_or_else(|| bad("no end of central directory"))?;
        let mut count = u64::from(u16_at(&data, eocd + 10).ok_or_else(|| bad("short end record"))?);
        let mut cd_offset = u64::from(u32_at(&data, eocd + 16).ok_or_else(|| bad("short end record"))?);
        if (count == 0xFFFF || cd_offset == 0xFFFF_FFFF)
            && eocd >= 20
            && u32_at(&data, eocd - 20) == Some(ZIP64_LOCATOR)
        {
            let at = usize::try_from(u64_at(&data, eocd - 12).ok_or_else(|| bad("short ZIP64 locator"))?)
                .map_err(|_| bad("ZIP64 record out of range"))?;
            if u32_at(&data, at) != Some(ZIP64_EOCD) {
                return Err(bad("no ZIP64 end record"));
            }
            count = u64_at(&data, at + 32).ok_or_else(|| bad("short ZIP64 end record"))?;
            cd_offset = u64_at(&data, at + 48).ok_or_else(|| bad("short ZIP64 end record"))?;
        }
        let mut at = usize::try_from(cd_offset).map_err(|_| bad("central directory out of range"))?;
        let mut entries = HashMap::with_capacity(usize::try_from(count).unwrap_or(0));
        for _ in 0..count {
            let short = || bad("central directory is cut off");
            if u32_at(&data, at) != Some(CENTRAL) {
                return Err(bad("central directory entry has a wrong signature"));
            }
            let flags = u16_at(&data, at + 8).ok_or_else(short)?;
            let method = u16_at(&data, at + 10).ok_or_else(short)?;
            let crc = u32_at(&data, at + 16).ok_or_else(short)?;
            let mut compressed = u64::from(u32_at(&data, at + 20).ok_or_else(short)?);
            let mut size = u64::from(u32_at(&data, at + 24).ok_or_else(short)?);
            let name_len = usize::from(u16_at(&data, at + 28).ok_or_else(short)?);
            let extra_len = usize::from(u16_at(&data, at + 30).ok_or_else(short)?);
            let comment_len = usize::from(u16_at(&data, at + 32).ok_or_else(short)?);
            let mut local = u64::from(u32_at(&data, at + 42).ok_or_else(short)?);
            let name = data.get(at + 46..at + 46 + name_len).ok_or_else(short)?;
            let name = String::from_utf8_lossy(name).into_owned();
            // ZIP64 sizes and offsets live in extra field 1, in this order, for fields that overflowed.
            let mut extra = at + 46 + name_len;
            let extra_end = extra + extra_len;
            while extra + 4 <= extra_end {
                let id = u16_at(&data, extra).ok_or_else(short)?;
                let len = usize::from(u16_at(&data, extra + 2).ok_or_else(short)?);
                if id == 1 {
                    let mut field = extra + 4;
                    for value in [&mut size, &mut compressed, &mut local] {
                        if *value == 0xFFFF_FFFF {
                            *value = u64_at(&data, field).ok_or_else(short)?;
                            field += 8;
                        }
                    }
                }
                extra += 4 + len;
            }
            if flags & 1 != 0 {
                return Err(AssetError::Archive(format!("{name} is encrypted")));
            }
            entries.insert(name, Entry { method, compressed, size, crc, local });
            at = extra_end + comment_len;
        }
        Ok(Self { data, entries })
    }

    /// True when the archive has an entry of this name.
    pub fn contains(&self, name: &str) -> bool {
        self.entries.contains_key(name)
    }

    /// Entry names, in no particular order.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.entries.keys().map(String::as_str)
    }

    /// Reads one entry, checking its length and CRC-32. `None` when absent.
    pub fn read(&self, name: &str) -> Result<Option<Vec<u8>>, AssetError> {
        let Some(e) = self.entries.get(name) else { return Ok(None) };
        let short = || AssetError::Archive(format!("{name} is cut off"));
        let local = usize::try_from(e.local).map_err(|_| short())?;
        if u32_at(&self.data, local) != Some(LOCAL) {
            return Err(AssetError::Archive(format!("{name} has a wrong local header")));
        }
        let start = local
            + 30
            + usize::from(u16_at(&self.data, local + 26).ok_or_else(short)?)
            + usize::from(u16_at(&self.data, local + 28).ok_or_else(short)?);
        let end = start + usize::try_from(e.compressed).map_err(|_| short())?;
        let raw = self.data.get(start..end).ok_or_else(short)?;
        let size = usize::try_from(e.size).map_err(|_| short())?;
        let out = match e.method {
            0 => raw.to_vec(),
            8 => {
                let mut out = Vec::with_capacity(size);
                DeflateDecoder::new(raw)
                    .read_to_end(&mut out)
                    .map_err(|err| AssetError::Archive(format!("{name}: {err}")))?;
                out
            }
            m => return Err(AssetError::Archive(format!("{name} uses compression method {m}"))),
        };
        let mut crc = Crc::new();
        crc.update(&out);
        if out.len() != size || crc.sum() != e.crc {
            return Err(AssetError::Archive(format!("{name} fails its length or CRC check")));
        }
        Ok(Some(out))
    }
}
