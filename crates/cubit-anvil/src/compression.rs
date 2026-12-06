use std::io::{Read, Write};

use flate2::Compression as Level;
use flate2::read::{GzDecoder, ZlibDecoder};
use flate2::write::{GzEncoder, ZlibEncoder};

use crate::{Error, Result, lz4};

/// How a chunk's NBT is compressed, by its on-disk id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Compression {
    /// 1: gzip. Rare; written by some old tools.
    Gzip,
    /// 2: zlib. The game's default.
    Zlib,
    /// 3: stored without compression.
    None,
    /// 4: lz4-java block stream, selectable on servers since 1.20.5.
    Lz4,
    /// 127: a named custom algorithm, used by mods. Not decoded.
    Custom,
    /// Any other id.
    Other(u8),
}

impl Compression {
    /// The compression for an on-disk id, without the external-storage flag.
    pub fn from_id(id: u8) -> Self {
        match id {
            1 => Self::Gzip,
            2 => Self::Zlib,
            3 => Self::None,
            4 => Self::Lz4,
            127 => Self::Custom,
            other => Self::Other(other),
        }
    }

    /// The on-disk id.
    pub fn id(self) -> u8 {
        match self {
            Self::Gzip => 1,
            Self::Zlib => 2,
            Self::None => 3,
            Self::Lz4 => 4,
            Self::Custom => 127,
            Self::Other(id) => id,
        }
    }

    /// Decompresses chunk data.
    pub fn decompress(self, data: &[u8]) -> Result<Vec<u8>> {
        let mut out = Vec::with_capacity(data.len() * 4);
        let result = match self {
            Self::Gzip => GzDecoder::new(data).read_to_end(&mut out),
            Self::Zlib => ZlibDecoder::new(data).read_to_end(&mut out),
            Self::None => return Ok(data.to_vec()),
            Self::Lz4 => {
                return lz4::decode_stream(data).map_err(|e| Error::Codec {
                    source: std::io::Error::new(std::io::ErrorKind::InvalidData, e),
                });
            }
            Self::Custom | Self::Other(_) => {
                return Err(Error::UnsupportedCompression { id: self.id() });
            }
        };
        result.map_err(|source| Error::Codec { source })?;
        Ok(out)
    }

    /// Compresses chunk data for writing.
    pub fn compress(self, data: &[u8]) -> Result<Vec<u8>> {
        let io = |source| Error::Codec { source };
        match self {
            Self::Gzip => {
                let mut enc = GzEncoder::new(Vec::new(), Level::default());
                enc.write_all(data).map_err(io)?;
                enc.finish().map_err(io)
            }
            Self::Zlib => {
                let mut enc = ZlibEncoder::new(Vec::new(), Level::default());
                enc.write_all(data).map_err(io)?;
                enc.finish().map_err(io)
            }
            Self::None => Ok(data.to_vec()),
            Self::Lz4 => Ok(lz4::encode_stream(data)),
            Self::Custom | Self::Other(_) => Err(Error::UnsupportedCompression { id: self.id() }),
        }
    }
}
