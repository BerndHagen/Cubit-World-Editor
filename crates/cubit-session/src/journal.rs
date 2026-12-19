//! The write journal: every change to a world becomes a commit that either
//! happens completely or not at all, even if the process is killed or the
//! computer loses power halfway.
//!
//! A commit has three phases, all inside the world's `.cubit/journal` folder
//! so that every rename stays on one volume:
//!
//! 1. **Prepare.** Each new file is written in full to `<id>.prepare/<n>.new`
//!    and flushed to disk, followed by a manifest that lists every target
//!    file with the digest it must have before and after.
//! 2. **Commit point.** The folder is renamed from `<id>.prepare` to `<id>`.
//!    Before this rename nothing in the world has changed; after it the
//!    commit will be completed.
//! 3. **Apply.** Each staged file is renamed over its target, which replaces
//!    the file atomically: a reader sees the whole old file or the whole new
//!    one. Deleted files are removed. Then the folder is renamed to
//!    `<id>.done` and deleted, so a committed folder always has its manifest.
//!
//! [`recover`] runs before a world is edited: it removes `.prepare` folders
//! and completes committed ones, checking each target against the manifest.
//! A target already holding its new contents is left alone, so recovery can
//! itself be interrupted and run again.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::hash::{Digest, Sha256, digest_file};
use crate::{Result, SessionError};

/// The journal folder, relative to the world.
pub const JOURNAL_DIR: &str = ".cubit/journal";
const PREPARE_SUFFIX: &str = ".prepare";
/// A commit whose files are all in place, being removed.
const DONE_SUFFIX: &str = ".done";
const MANIFEST: &str = "manifest";
const MANIFEST_HEADER: &str = "cubit-journal 1";

/// What a file must be right before the commit, to catch changes made since it was read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Base {
    /// The file must not exist.
    Absent,
    /// The file must have these contents.
    Is(Digest),
}

/// The new contents of a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Contents {
    Bytes(Vec<u8>),
    /// A copy of another file, for contents too large to hold in memory.
    CopyOf(PathBuf),
}

/// One file to write or delete, by its path inside the world with `/` between folders.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub path: String,
    pub base: Base,
    /// `None` deletes the file.
    pub contents: Option<Contents>,
}

impl Change {
    /// Writes `bytes` to `path`.
    pub fn write(path: impl Into<String>, base: Base, bytes: Vec<u8>) -> Self {
        Self { path: path.into(), base, contents: Some(Contents::Bytes(bytes)) }
    }

    /// Deletes `path`.
    pub fn delete(path: impl Into<String>, base: Base) -> Self {
        Self { path: path.into(), base, contents: None }
    }
}

/// One file of a finished commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Written {
    pub path: String,
    /// `None` when the file was deleted.
    pub digest: Option<Digest>,
}

/// What [`recover`] found.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Recovery {
    /// Committed changes that were completed.
    pub completed: usize,
    /// Prepared changes that never reached their commit point and were dropped.
    pub discarded: usize,
    /// Committed changes left unfinished, as the world was changed since they
    /// were interrupted, by the game say: completing them would put old
    /// contents over new ones. The files stay as they are.
    pub superseded: usize,
}

/// Stops the process at a named step when `CUBIT_CRASH_AT` names it. Only
/// built with the `fault-injection` feature, for the crash tests.
#[cfg(feature = "fault-injection")]
fn crash_point(name: &str) {
    if std::env::var("CUBIT_CRASH_AT").is_ok_and(|at| at == name) {
        std::process::abort();
    }
}

#[cfg(not(feature = "fault-injection"))]
fn crash_point(_name: &str) {}

/// The file a change path names, after checking it stays inside the world
/// and avoids the journal and the lock files: a world kept in several
/// folders has a `session.lock` in each.
pub(crate) fn target(world: &Path, path: &str) -> Result<PathBuf> {
    let bad = || SessionError::BadPath { path: path.to_owned() };
    if path.is_empty() || path.contains(['\\', '\n', '\r']) {
        return Err(bad());
    }
    let relative = Path::new(path);
    if !relative.components().all(|c| matches!(c, Component::Normal(_))) {
        return Err(bad());
    }
    let first = relative.components().next().map(|c| c.as_os_str().to_string_lossy().to_lowercase());
    let name = relative.file_name().map(|n| n.to_string_lossy().to_lowercase());
    if first.as_deref() == Some(".cubit") || name.as_deref() == Some("session.lock") {
        return Err(bad());
    }
    Ok(world.join(relative))
}

/// The current state of a file, as a base.
pub fn base_of(path: &Path) -> Result<Base> {
    match digest_file(path) {
        Ok(digest) => Ok(Base::Is(digest)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Base::Absent),
        Err(e) => Err(SessionError::io(path, e)),
    }
}

fn io_at(path: &Path) -> impl FnOnce(io::Error) -> SessionError + '_ {
    move |source| SessionError::io(path, source)
}

/// Makes a folder's entries durable. Windows has no such call; NTFS logs
/// renames in its own journal.
fn sync_dir(dir: &Path) -> Result<()> {
    #[cfg(unix)]
    File::open(dir).and_then(|f| f.sync_all()).map_err(io_at(dir))?;
    #[cfg(not(unix))]
    let _ = dir;
    Ok(())
}

/// Renames, retrying for a moment while another program (a virus scanner,
/// a backup tool, Explorer) briefly holds the file on Windows.
fn rename(from: &Path, to: &Path) -> Result<()> {
    let mut attempt = 0;
    loop {
        match fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(e) if cfg!(windows) && attempt < 30 && matches!(e.raw_os_error(), Some(5 | 32 | 33)) => {
                attempt += 1;
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(e) => return Err(SessionError::io(to, e)),
        }
    }
}

/// Writes contents to a new file, flushes it to disk and returns its digest.
fn stage(contents: &Contents, to: &Path) -> Result<Digest> {
    let mut file = File::create(to).map_err(io_at(to))?;
    let mut hash = Sha256::new();
    match contents {
        Contents::Bytes(bytes) => {
            hash.update(bytes);
            file.write_all(bytes).map_err(io_at(to))?;
        }
        Contents::CopyOf(source) => {
            let mut input = File::open(source).map_err(io_at(source))?;
            let mut buffer = vec![0u8; 1 << 16];
            loop {
                let n = input.read(&mut buffer).map_err(io_at(source))?;
                if n == 0 {
                    break;
                }
                hash.update(&buffer[..n]);
                file.write_all(&buffer[..n]).map_err(io_at(to))?;
            }
        }
    }
    file.sync_all().map_err(io_at(to))?;
    Ok(hash.finish())
}

/// One manifest line.
#[derive(Debug)]
struct Entry {
    base: Base,
    /// `None` deletes.
    new: Option<Digest>,
    path: String,
}

fn format_base(base: Base) -> String {
    match base {
        Base::Absent => "-".to_owned(),
        Base::Is(d) => d.to_hex(),
    }
}

fn write_manifest(dir: &Path, entries: &[Entry]) -> Result<()> {
    let mut text = format!("{MANIFEST_HEADER}\n");
    for e in entries {
        let new = e.new.map_or_else(|| "-".to_owned(), |d| d.to_hex());
        text.push_str(&format!("{} {new} {}\n", format_base(e.base), e.path));
    }
    let path = dir.join(MANIFEST);
    let mut file = File::create(&path).map_err(io_at(&path))?;
    file.write_all(text.as_bytes()).and_then(|()| file.sync_all()).map_err(io_at(&path))
}

fn read_manifest(dir: &Path) -> Result<Vec<Entry>> {
    let path = dir.join(MANIFEST);
    let text = fs::read_to_string(&path).map_err(io_at(&path))?;
    let mut lines = text.lines();
    if lines.next() != Some(MANIFEST_HEADER) {
        return Err(SessionError::corrupt(&path, "not a journal manifest"));
    }
    let digest = |field: &str| -> Result<Option<Digest>> {
        if field == "-" {
            return Ok(None);
        }
        Digest::from_hex(field).map(Some).ok_or_else(|| SessionError::corrupt(&path, "bad digest"))
    };
    lines
        .map(|line| {
            let mut parts = line.splitn(3, ' ');
            let (Some(base), Some(new), Some(file)) = (parts.next(), parts.next(), parts.next()) else {
                return Err(SessionError::corrupt(&path, "short line"));
            };
            let base = digest(base)?.map_or(Base::Absent, Base::Is);
            Ok(Entry { base, new: digest(new)?, path: file.to_owned() })
        })
        .collect()
}

fn journal_dir(world: &Path) -> PathBuf {
    world.join(JOURNAL_DIR)
}

/// Pending commits, oldest first: prepared ones and committed ones.
fn pending(world: &Path) -> Result<Vec<PathBuf>> {
    let dir = journal_dir(world);
    let entries = match fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(SessionError::io(&dir, e)),
    };
    let mut found = Vec::new();
    for entry in entries {
        let path = entry.map_err(io_at(&dir))?.path();
        if path.is_dir() {
            found.push(path);
        }
    }
    found.sort();
    Ok(found)
}

/// True when an earlier commit was interrupted and [`recover`] has work to do.
pub fn needs_recovery(world: &Path) -> Result<bool> {
    Ok(!pending(world)?.is_empty())
}

/// Removes the journal folders once empty, leaving the world as the game knows it.
fn tidy(world: &Path) {
    let _ = fs::remove_dir(journal_dir(world));
    let _ = fs::remove_dir(world.join(".cubit"));
}

/// How much `apply_entry` checks before moving a file.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Check {
    /// During a commit: targets were checked against their bases under the
    /// lock and the staged files were just written, so nothing is read again.
    Trusted,
    /// During recovery: the target may already hold its new contents, and the
    /// staged copy is verified against the manifest.
    Verify,
}

/// Moves one entry into place, unless its target already holds the new contents.
fn apply_entry(world: &Path, dir: &Path, index: usize, entry: &Entry, check: Check) -> Result<()> {
    let target = target(world, &entry.path)?;
    if check == Check::Trusted {
        match entry.new {
            None => {
                if target.exists() {
                    fs::remove_file(&target).map_err(io_at(&target))?;
                }
            }
            Some(_) => {
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent).map_err(io_at(parent))?;
                }
                rename(&dir.join(format!("{index}.new")), &target)?;
            }
        }
        sync_dir(target.parent().unwrap_or(world))?;
        crash_point(&format!("applied-{index}"));
        return Ok(());
    }
    let now = base_of(&target)?;
    match entry.new {
        None => {
            if now != Base::Absent {
                fs::remove_file(&target).map_err(io_at(&target))?;
                sync_dir(target.parent().unwrap_or(world))?;
            }
        }
        Some(new) if now == Base::Is(new) => {}
        Some(new) => {
            let staged = dir.join(format!("{index}.new"));
            match digest_file(&staged) {
                Ok(d) if d == new => {}
                Ok(_) => {
                    return Err(SessionError::corrupt(
                        &staged,
                        "the staged copy does not match the manifest",
                    ));
                }
                Err(_) => {
                    return Err(SessionError::corrupt(
                        &target,
                        "the file holds neither its old nor its new contents and the staged copy is gone",
                    ));
                }
            }
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(io_at(parent))?;
            }
            rename(&staged, &target)?;
            sync_dir(target.parent().unwrap_or(world))?;
        }
    }
    crash_point(&format!("applied-{index}"));
    Ok(())
}

/// Whether something else wrote a file of an interrupted commit since: it is
/// neither as the commit found it nor as the commit leaves it. One that holds
/// nothing, or only zeros, is what a power cut leaves of a file, not a change.
fn changed_since(world: &Path, entry: &Entry) -> Result<bool> {
    let target = target(world, &entry.path)?;
    let now = base_of(&target)?;
    let left = entry.new.map_or(Base::Absent, Base::Is);
    if now == entry.base || now == left {
        return Ok(false);
    }
    if now == Base::Absent {
        return Ok(true);
    }
    let bytes = fs::read(&target).map_err(io_at(&target))?;
    Ok(bytes.iter().any(|&b| b != 0))
}

/// Completes or discards interrupted commits. Run it before editing a world.
/// One whose files were changed since, by the game say, is left as it is and
/// counted in [`Recovery::superseded`].
pub fn recover(world: &Path) -> Result<Recovery> {
    let mut recovery = Recovery::default();
    for dir in pending(world)? {
        let name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if name.ends_with(DONE_SUFFIX) {
            // Every file of this commit is in place; only its deletion was interrupted.
            fs::remove_dir_all(&dir).map_err(io_at(&dir))?;
            continue;
        }
        if name.ends_with(PREPARE_SUFFIX) {
            fs::remove_dir_all(&dir).map_err(io_at(&dir))?;
            recovery.discarded += 1;
            continue;
        }
        let entries = read_manifest(&dir)?;
        let mut superseded = false;
        for entry in &entries {
            superseded |= changed_since(world, entry)?;
        }
        if superseded {
            let done = dir.with_file_name(format!("{name}{DONE_SUFFIX}"));
            rename(&dir, &done)?;
            fs::remove_dir_all(&done).map_err(io_at(&done))?;
            recovery.superseded += 1;
            continue;
        }
        for (index, entry) in entries.iter().enumerate() {
            apply_entry(world, &dir, index, entry, Check::Verify)?;
        }
        let done = dir.with_file_name(format!("{name}{DONE_SUFFIX}"));
        rename(&dir, &done)?;
        fs::remove_dir_all(&done).map_err(io_at(&done))?;
        recovery.completed += 1;
    }
    tidy(world);
    Ok(recovery)
}

fn commit_id() -> String {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    format!("c{nanos:024}-{}", std::process::id())
}

/// Writes all changes as one commit. Fails without touching the world when a
/// file no longer matches its base or an earlier commit still needs recovery.
pub fn commit(world: &Path, changes: &[Change]) -> Result<Vec<Written>> {
    commit_with(world, changes, &mut |_, _| {})
}

/// [`commit`], telling `report` how many of the changed files it has
/// written into the journal; replacing the world's files with them is a
/// rename each.
pub fn commit_with(
    world: &Path,
    changes: &[Change],
    report: &mut dyn FnMut(usize, usize),
) -> Result<Vec<Written>> {
    if needs_recovery(world)? {
        return Err(SessionError::corrupt(
            &journal_dir(world),
            "an interrupted commit has to be recovered first",
        ));
    }
    let mut seen = std::collections::HashSet::new();
    for change in changes {
        let target = target(world, &change.path)?;
        if !seen.insert(change.path.to_lowercase()) {
            return Err(SessionError::BadPath { path: change.path.clone() });
        }
        if base_of(&target)? != change.base {
            return Err(SessionError::Changed { path: change.path.clone() });
        }
    }

    let id = commit_id();
    let journal = journal_dir(world);
    let prepare = journal.join(format!("{id}{PREPARE_SUFFIX}"));
    fs::create_dir_all(&prepare).map_err(io_at(&prepare))?;
    let mut entries = Vec::with_capacity(changes.len());
    report(0, changes.len());
    for (index, change) in changes.iter().enumerate() {
        let new = match &change.contents {
            Some(contents) => Some(stage(contents, &prepare.join(format!("{index}.new")))?),
            None => None,
        };
        entries.push(Entry { base: change.base, new, path: change.path.clone() });
        report(index + 1, changes.len());
    }
    crash_point("staged");
    write_manifest(&prepare, &entries)?;
    sync_dir(&prepare)?;
    crash_point("prepared");

    let committed = journal.join(&id);
    rename(&prepare, &committed)?;
    sync_dir(&journal)?;
    crash_point("committed");

    for (index, entry) in entries.iter().enumerate() {
        apply_entry(world, &committed, index, entry, Check::Trusted)?;
    }
    // Mark the commit finished before deleting it, so an interrupted deletion
    // never leaves a committed folder without its manifest.
    let done = journal.join(format!("{id}{DONE_SUFFIX}"));
    rename(&committed, &done)?;
    crash_point("finished");
    fs::remove_dir_all(&done).map_err(io_at(&done))?;
    crash_point("cleaned");
    tidy(world);
    Ok(entries.into_iter().map(|e| Written { path: e.path, digest: e.new }).collect())
}
