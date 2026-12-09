//! Safe editing sessions for Minecraft Java worlds.
//!
//! - [`WorldLock`] holds the world's `session.lock` as the game does, so
//!   Cubit and the game never write the same world at once.
//! - [`journal`] turns each set of changes into a commit that survives the
//!   process being killed at any point: afterwards every file holds either
//!   its old or its new contents, and [`journal::recover`] completes a
//!   commit that reached its commit point.
//! - [`BackupStore`] keeps content-addressed snapshots: a full backup before
//!   a session's first change, then only the files each commit changed.
//! - [`Session`] ties them together, and also opens worlds read-only.
//! - [`WorldFolders`] names the folders of a world: one, or for a server
//!   of the Bukkit family before 26.1 one per dimension.

mod backup;
mod error;
mod folders;
pub mod hash;
pub mod journal;
mod lock;
mod session;

pub use backup::{BackupStore, Snapshot, SnapshotFile};
pub use error::{Result, SessionError};
pub use folders::WorldFolders;
pub use journal::{Base, Change, Contents, Recovery, Written};
pub use lock::WorldLock;
pub use session::{CommitStep, Session};
