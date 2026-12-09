//! The folders a world keeps its files in.
//!
//! A world from the game is one folder. A server of the Bukkit family
//! (CraftBukkit, Spigot, Paper) before 26.1 keeps each dimension as a world
//! of its own beside the main one: `world/`, `world_nether/DIM-1/` and
//! `world_the_end/DIM1/`, each with its own `level.dat` and `session.lock`.
//! Such a world is edited as one: its commits, its lock and its backups span
//! all of its folders, with paths relative to the folder that holds them.

use std::path::{Path, PathBuf};

/// A world's folders: a root and the folders under it that are the world,
/// the main one first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorldFolders {
    root: PathBuf,
    /// Relative to `root`, with `/` between folders; `[""]` for a world in one folder.
    members: Vec<String>,
}

impl WorldFolders {
    /// A world in one folder, which is its root.
    pub fn single(world: impl Into<PathBuf>) -> Self {
        Self { root: world.into(), members: vec![String::new()] }
    }

    /// A world kept in several folders under `root`, the main one first.
    /// Each member is a plain folder name or path below `root`.
    ///
    /// # Panics
    /// When `members` is empty, or a member is empty or leaves `root`.
    pub fn split(root: impl Into<PathBuf>, members: Vec<String>) -> Self {
        assert!(!members.is_empty(), "a world has a main folder");
        for m in &members {
            assert!(
                !m.is_empty()
                    && Path::new(m).components().all(|c| matches!(c, std::path::Component::Normal(_))),
                "a member folder stays below the root: {m}"
            );
        }
        Self { root: root.into(), members }
    }

    /// The folder all change and backup paths are relative to.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The world's folders relative to [`WorldFolders::root`], main first;
    /// `[""]` for a world in one folder.
    pub fn members(&self) -> &[String] {
        &self.members
    }

    /// True for a world kept in several folders.
    pub fn is_split(&self) -> bool {
        !self.members[0].is_empty()
    }

    /// The main world folder: the one with the world's `level.dat`, which
    /// names the world in the backup store.
    pub fn main(&self) -> PathBuf {
        self.member_dir(&self.members[0])
    }

    /// The full path of a member.
    pub fn member_dir(&self, member: &str) -> PathBuf {
        if member.is_empty() { self.root.clone() } else { self.root.join(member) }
    }

    /// `path`, relative to the main folder, as a path relative to the root.
    pub fn from_main(&self, path: &str) -> String {
        prefixed(&self.members[0], path)
    }
}

/// `member/path`, or `path` for the empty member.
pub(crate) fn prefixed(member: &str, path: &str) -> String {
    if member.is_empty() { path.to_owned() } else { format!("{member}/{path}") }
}

/// True when `path` lies in `member` (every path lies in the empty member).
pub(crate) fn in_member(member: &str, path: &str) -> bool {
    member.is_empty() || path.strip_prefix(member).is_some_and(|rest| rest.starts_with('/'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_and_split_worlds() {
        let single = WorldFolders::single("/saves/World");
        assert!(!single.is_split());
        assert_eq!(single.main(), PathBuf::from("/saves/World"));
        assert_eq!(single.from_main("region/r.0.0.mca"), "region/r.0.0.mca");

        let split = WorldFolders::split("/server", vec!["world".into(), "world_nether".into()]);
        assert!(split.is_split());
        assert_eq!(split.main(), PathBuf::from("/server/world"));
        assert_eq!(split.from_main("level.dat"), "world/level.dat");
        assert!(in_member("world", "world/level.dat"));
        assert!(!in_member("world", "world_nether/level.dat"));
        assert!(in_member("", "anything"));
    }

    #[test]
    #[should_panic(expected = "stays below the root")]
    fn a_member_never_leaves_the_root() {
        let _ = WorldFolders::split("/server", vec!["../elsewhere".into()]);
    }
}
