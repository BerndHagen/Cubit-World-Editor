//! The world's `session.lock`, held the way the game holds it.
//!
//! Since 1.16 the game opens `session.lock`, writes a snowman into it and
//! takes an exclusive lock on the whole file for as long as the world is
//! open; a second game or server that cannot take the lock refuses to load
//! the world. Cubit takes the same lock for an editing session, so it never
//! writes while the game has the world open, and the game cannot open a
//! world Cubit is editing.
//!
//! The lock is the operating system's: `LockFileEx` on Windows and `fcntl`
//! record locks on Linux and macOS, which is what Java's `FileChannel`
//! uses. Before 1.16 the game instead wrote the time into the file and
//! checked before saving that it was still there; rewriting the file, as
//! Cubit does on taking the lock, makes such a game refuse to save.
//!
//! `fcntl` locks belong to the process, and closing any handle to the file
//! releases them. The process therefore keeps one handle per locked world
//! and never opens a locked world's lock file a second time.

use std::collections::HashSet;
use std::fs::{File, OpenOptions};
use std::io::{self, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use crate::{Result, SessionError};

/// What the game writes into `session.lock`: a snowman in UTF-8.
const SNOWMAN: &[u8] = "\u{2603}".as_bytes();

/// Worlds this process holds, by canonical folder.
static HELD: Mutex<Option<HashSet<PathBuf>>> = Mutex::new(None);

fn held() -> MutexGuard<'static, Option<HashSet<PathBuf>>> {
    HELD.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// An exclusive hold on a world. Released when dropped.
#[derive(Debug)]
pub struct WorldLock {
    /// Always `Some` until dropped.
    file: Option<File>,
    world: PathBuf,
}

/// Tries to take an exclusive lock on the whole file without waiting.
/// `Ok(false)` means another process holds it.
fn try_lock(file: &File) -> io::Result<bool> {
    #[cfg(unix)]
    {
        use rustix::fs::{FlockOperation, fcntl_lock};
        match fcntl_lock(file, FlockOperation::NonBlockingLockExclusive) {
            Ok(()) => Ok(true),
            Err(e) if e == rustix::io::Errno::AGAIN || e == rustix::io::Errno::ACCESS => Ok(false),
            Err(e) => Err(e.into()),
        }
    }
    #[cfg(not(unix))]
    {
        match file.try_lock() {
            Ok(()) => Ok(true),
            Err(std::fs::TryLockError::WouldBlock) => Ok(false),
            Err(std::fs::TryLockError::Error(e)) => Err(e),
        }
    }
}

/// Releases the lock. Windows releases a closed file's locks only eventually,
/// so it is released explicitly first.
fn unlock(file: &File) {
    #[cfg(unix)]
    {
        let _ = rustix::fs::fcntl_lock(file, rustix::fs::FlockOperation::NonBlockingUnlock);
    }
    #[cfg(not(unix))]
    {
        let _ = file.unlock();
    }
}

fn canonical(world: &Path) -> Result<PathBuf> {
    world.canonicalize().map_err(|source| SessionError::io(world, source))
}

impl WorldLock {
    /// Takes the world's lock. Fails with [`SessionError::InUse`] when the
    /// game, a server or another Cubit has the world open.
    pub fn acquire(world: &Path) -> Result<Self> {
        let given = world;
        let world = canonical(world)?;
        let mut guard = held();
        let set = guard.get_or_insert_with(HashSet::new);
        if set.contains(&world) {
            return Err(SessionError::InUse { world: given.to_owned() });
        }
        let path = world.join("session.lock");
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)
            .map_err(|source| in_use_or_io(given, &path, source))?;
        if !try_lock(&file).map_err(|source| SessionError::io(&path, source))? {
            return Err(SessionError::InUse { world: given.to_owned() });
        }
        let write = |file: &mut File| -> io::Result<()> {
            file.set_len(0)?;
            file.seek(SeekFrom::Start(0))?;
            file.write_all(SNOWMAN)?;
            file.sync_all()
        };
        write(&mut file).map_err(|source| SessionError::io(&path, source))?;
        set.insert(world.clone());
        Ok(Self { file: Some(file), world })
    }

    /// True when the game, a server or another session has the world open.
    /// Never disturbs a lock this process holds.
    ///
    /// On Windows the lock also blocks reading, so the test only reads the
    /// file and takes no lock: a game opening the world at that moment is
    /// never turned away. Elsewhere locks do not block reading, and the test
    /// takes the lock for an instant and releases it.
    pub fn is_held(world: &Path) -> Result<bool> {
        let world = canonical(world)?;
        if held().as_ref().is_some_and(|set| set.contains(&world)) {
            return Ok(true);
        }
        let path = world.join("session.lock");
        let open = |write: bool| OpenOptions::new().read(true).write(write).open(&path);
        let refused = |e: io::Error| match in_use_or_io(&world, &path, e) {
            SessionError::InUse { .. } => Ok(true),
            other => Err(other),
        };
        if cfg!(windows) {
            let mut file = match open(false) {
                Ok(file) => file,
                Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
                Err(e) => return refused(e),
            };
            let mut byte = [0u8; 1];
            match io::Read::read(&mut file, &mut byte) {
                Ok(1) => return Ok(false),
                // An empty file cannot show a lock this way; test it as below.
                Ok(_) => {}
                Err(e) => return refused(e),
            }
        }
        let file = match open(true) {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return refused(e),
        };
        let free = try_lock(&file).map_err(|source| SessionError::io(&path, source))?;
        if free {
            unlock(&file);
        }
        Ok(!free)
    }

    /// The world folder this lock holds.
    pub fn world(&self) -> &Path {
        &self.world
    }
}

/// On Windows a file locked by another process can refuse to open at all.
fn in_use_or_io(world: &Path, path: &Path, source: io::Error) -> SessionError {
    // ERROR_SHARING_VIOLATION (32) and ERROR_LOCK_VIOLATION (33).
    if cfg!(windows) && matches!(source.raw_os_error(), Some(32 | 33)) {
        SessionError::InUse { world: world.to_owned() }
    } else {
        SessionError::io(path, source)
    }
}

impl Drop for WorldLock {
    fn drop(&mut self) {
        // Close the handle, which releases the operating system's lock,
        // before another thread may open the file again.
        let mut guard = held();
        if let Some(file) = self.file.take() {
            unlock(&file);
        }
        if let Some(set) = guard.as_mut() {
            set.remove(&self.world);
        }
    }
}
