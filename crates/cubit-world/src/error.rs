use std::fmt;
use std::path::{Path, PathBuf};

/// Result type used throughout the crate.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Why a world or one of its files could not be read.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// A file or folder could not be read.
    Io { path: PathBuf, source: std::io::Error },
    /// A file is not valid NBT.
    Nbt { path: PathBuf, source: cubit_nbt::Error },
    /// The folder has no `level.dat`.
    NotAWorld { path: PathBuf },
    /// `level.dat` lacks its `Data` compound.
    MissingLevelData { path: PathBuf },
    /// An edit cannot be made, such as a block in a chunk not generated yet.
    Edit { reason: String },
    /// A chunk from before 1.13 in a newer world is in the way: one Cubit does
    /// not read, or does not change. Says where and what to do.
    OldChunk { reason: String },
    /// A long operation was stopped before it finished; it changed nothing.
    Cancelled,
    /// A structure file cannot be read or written, and why.
    Structure { reason: String },
}

impl Error {
    pub(crate) fn io(path: &Path, source: std::io::Error) -> Self {
        Self::Io { path: path.to_owned(), source }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, source } => write!(f, "{}: {source}", path.display()),
            Self::Nbt { path, source } => write!(f, "{}: {source}", path.display()),
            Self::NotAWorld { path } => {
                write!(f, "{} has no level.dat; it is not a Java world folder", path.display())
            }
            Self::MissingLevelData { path } => write!(f, "{} has no Data compound", path.display()),
            Self::Edit { reason } | Self::OldChunk { reason } => f.write_str(reason),
            Self::Cancelled => f.write_str("stopped before it finished; nothing was changed"),
            Self::Structure { reason } => write!(f, "the structure file cannot be used: {reason}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Nbt { source, .. } => Some(source),
            _ => None,
        }
    }
}
