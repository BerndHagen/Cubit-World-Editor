use std::fmt;
use std::path::PathBuf;

use crate::ChunkIndex;

/// Result type used throughout the crate.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Why a region or chunk could not be read or written.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// A file could not be read.
    Io { path: Option<PathBuf>, source: std::io::Error },
    /// A file name is not `r.<x>.<z>.mca`.
    BadFileName { path: PathBuf },
    /// A chunk's location points into the header or past the end of the file.
    BadLocation { chunk: ChunkIndex, offset: u32, sectors: u8 },
    /// A chunk's declared length does not fit its sectors or the file.
    BadLength { chunk: ChunkIndex, length: u32 },
    /// A chunk uses a compression type this build cannot decode or encode.
    UnsupportedCompression { id: u8 },
    /// Chunk data could not be compressed or decompressed.
    Codec { source: std::io::Error },
    /// A chunk is stored externally, but the region was not opened from a folder.
    ExternalWithoutFolder { chunk: ChunkIndex },
    /// The region would need more than 2^24 sectors.
    RegionTooLarge,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path: Some(path), source } => write!(f, "{}: {source}", path.display()),
            Self::Io { path: None, source } => write!(f, "{source}"),
            Self::BadFileName { path } => write!(f, "{} is not named r.<x>.<z>.mca", path.display()),
            Self::BadLocation { chunk, offset, sectors } => {
                write!(f, "chunk {chunk} points to sector {offset} (+{sectors}), outside the file")
            }
            Self::BadLength { chunk, length } => {
                write!(f, "chunk {chunk} declares {length} bytes, more than its sectors hold")
            }
            Self::UnsupportedCompression { id } => write!(f, "compression type {id} is not supported"),
            Self::Codec { source } => {
                write!(f, "chunk data could not be compressed or decompressed: {source}")
            }
            Self::ExternalWithoutFolder { chunk } => {
                write!(f, "chunk {chunk} is stored in an external .mcc file, but no folder is known")
            }
            Self::RegionTooLarge => f.write_str("region exceeds 16,777,215 sectors"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } | Self::Codec { source } => Some(source),
            _ => None,
        }
    }
}
