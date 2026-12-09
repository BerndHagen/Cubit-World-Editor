use std::path::{Path, PathBuf};

use crate::backup::{BackupStore, Snapshot};
use crate::journal::{self, Change, Recovery, Written};
use crate::lock::WorldLock;
use crate::{Result, SessionError};

/// The step a commit runs, for a caller that shows its progress.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommitStep {
    /// Backing the whole world up before the session's first change; counts the world's files.
    BackingUp,
    /// Writing the changed files into the journal, before they replace the world's; counts them.
    Writing,
    /// Recording the world after the commit as a backup; counts the files written.
    Recording,
}

/// A world opened for reading or for editing.
///
/// An editing session holds the world's `session.lock` until it is dropped,
/// completes any commit an earlier session left unfinished, backs the world
/// up before its first change and records a snapshot after every commit.
#[derive(Debug)]
pub struct Session {
    world: PathBuf,
    edit: Option<Editing>,
    recovery: Recovery,
    interrupted: bool,
}

#[derive(Debug)]
struct Editing {
    _lock: WorldLock,
    backups: BackupStore,
    /// The latest snapshot of this session, once the first backup is taken.
    snapshot: Option<Snapshot>,
}

impl Session {
    /// Opens a world for editing. Fails with [`SessionError::InUse`] while
    /// the game, a server or another session has it open.
    pub fn edit(world: &Path, backups: BackupStore) -> Result<Self> {
        let lock = WorldLock::acquire(world)?;
        let recovery = journal::recover(world)?;
        Ok(Self {
            world: world.to_owned(),
            edit: Some(Editing { _lock: lock, backups, snapshot: None }),
            recovery,
            interrupted: false,
        })
    }

    /// Opens a world for reading only. Nothing is written, not even to
    /// finish an interrupted commit; [`Session::interrupted`] reports one.
    pub fn read_only(world: &Path) -> Result<Self> {
        if !world.join("level.dat").is_file() {
            return Err(SessionError::BadPath { path: world.display().to_string() });
        }
        Ok(Self {
            world: world.to_owned(),
            edit: None,
            recovery: Recovery::default(),
            interrupted: journal::needs_recovery(world)?,
        })
    }

    pub fn world(&self) -> &Path {
        &self.world
    }

    pub fn is_read_only(&self) -> bool {
        self.edit.is_none()
    }

    /// What opening the world for editing had to complete or discard.
    pub fn recovery(&self) -> Recovery {
        self.recovery
    }

    /// For a read-only session: an earlier commit was interrupted, so some
    /// files may be from before it and some from after it until the world
    /// is opened for editing.
    pub fn interrupted(&self) -> bool {
        self.interrupted
    }

    /// Writes changes as one commit. Before the session's first commit the
    /// whole world is backed up; after each commit a snapshot records it.
    pub fn commit(&mut self, changes: &[Change], label: &str) -> Result<Vec<Written>> {
        self.commit_with(changes, label, &mut |_, _, _| {})
    }

    /// [`Session::commit`], telling `report` which step runs and how many
    /// files of how many it has done.
    pub fn commit_with(
        &mut self,
        changes: &[Change],
        label: &str,
        report: &mut dyn FnMut(CommitStep, usize, usize),
    ) -> Result<Vec<Written>> {
        let edit = self.edit.as_mut().ok_or(SessionError::ReadOnly)?;
        let base = match edit.snapshot.take() {
            Some(snapshot) => snapshot,
            None => {
                edit.backups.snapshot_with(&self.world, "Before the first change", &mut |done, total| {
                    report(CommitStep::BackingUp, done, total);
                })?
            }
        };
        let written = match journal::commit_with(&self.world, changes, &mut |done, total| {
            report(CommitStep::Writing, done, total);
        }) {
            Ok(written) => written,
            Err(e) => {
                edit.snapshot = Some(base);
                return Err(e);
            }
        };
        edit.snapshot = Some(edit.backups.snapshot_after_with(
            &self.world,
            &base,
            &written,
            label,
            &mut |done, total| {
                report(CommitStep::Recording, done, total);
            },
        )?);
        Ok(written)
    }

    /// Puts the world back to a snapshot, as one commit. The world as it
    /// was before is backed up first as "Before restoring" the snapshot's
    /// label, when the session has not backed it up already, so the restore
    /// can be taken back by name. A world that is as the snapshot already is
    /// left alone, with no commit.
    pub fn restore(&mut self, snapshot: &Snapshot) -> Result<Vec<Written>> {
        let edit = self.edit.as_mut().ok_or(SessionError::ReadOnly)?;
        let changes = edit.backups.restore_changes(&self.world, snapshot)?;
        // The world is as it was then already: nothing to write, nothing to back up.
        if changes.is_empty() {
            return Ok(Vec::new());
        }
        if edit.snapshot.is_none() {
            edit.snapshot =
                Some(edit.backups.snapshot(&self.world, &format!("Before restoring {}", snapshot.label))?);
        }
        self.commit(&changes, &format!("Restored {}", snapshot.label))
    }
}
