use std::fmt;
use std::path::{Path, PathBuf};

pub type Result<T, E = SessionError> = std::result::Result<T, E>;

/// Why a session could not open, commit, back up or restore.
#[derive(Debug)]
#[non_exhaustive]
pub enum SessionError {
    /// The game, a server or another session has the world open.
    InUse {
        world: PathBuf,
    },
    /// A file changed since it was read, so a commit would overwrite someone else's change.
    Changed {
        path: String,
    },
    /// The session was opened read-only.
    ReadOnly,
    /// A journal or backup is not in the expected form.
    Corrupt {
        path: PathBuf,
        reason: String,
    },
    /// A path in a change leaves the world folder or uses a reserved name.
    BadPath {
        path: String,
    },
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
}

impl SessionError {
    pub(crate) fn io(path: &Path, source: std::io::Error) -> Self {
        Self::Io { path: path.to_owned(), source }
    }

    pub(crate) fn corrupt(path: &Path, reason: impl Into<String>) -> Self {
        Self::Corrupt { path: path.to_owned(), reason: reason.into() }
    }
}

impl fmt::Display for SessionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InUse { world } => write!(
                f,
                "{} is open in Minecraft, a server or another Cubit window; close it there first",
                world.display()
            ),
            Self::Changed { path } => write!(f, "{path} changed since Cubit read it; nothing was written"),
            Self::ReadOnly => f.write_str("the world is open read-only"),
            Self::Corrupt { path, reason } => write!(f, "{}: {reason}", path.display()),
            Self::BadPath { path } => write!(f, "{path} is not a file inside the world"),
            Self::Io { path, source } => write!(f, "{}: {source}", path.display()),
        }
    }
}

impl std::error::Error for SessionError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}
