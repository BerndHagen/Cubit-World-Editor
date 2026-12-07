use std::fmt;

/// Why a chunk could not be decoded or encoded.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ChunkError {
    /// The chunk is in a format this crate does not decode, such as the
    /// numeric block ids used before 1.13.
    Unsupported { reason: String },
    /// The chunk's data contradicts its own format.
    Malformed { reason: String },
    /// A block height the chunk cannot hold blocks at: below or above the
    /// world's build height.
    OutsideBuildHeight { y: i32 },
}

impl ChunkError {
    pub(crate) fn malformed(reason: impl Into<String>) -> Self {
        Self::Malformed { reason: reason.into() }
    }

    pub(crate) fn unsupported(reason: impl Into<String>) -> Self {
        Self::Unsupported { reason: reason.into() }
    }

    /// Adds where the problem is, such as "section 3".
    pub(crate) fn at(self, place: impl fmt::Display) -> Self {
        match self {
            Self::Unsupported { reason } => Self::Unsupported { reason: format!("{place}: {reason}") },
            Self::Malformed { reason } => Self::Malformed { reason: format!("{place}: {reason}") },
            other @ Self::OutsideBuildHeight { .. } => other,
        }
    }
}

impl fmt::Display for ChunkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsupported { reason } | Self::Malformed { reason } => f.write_str(reason),
            Self::OutsideBuildHeight { y } => write!(f, "height {y} is outside the world's build height"),
        }
    }
}

impl std::error::Error for ChunkError {}
