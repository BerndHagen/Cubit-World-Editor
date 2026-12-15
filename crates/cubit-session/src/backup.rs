//! Backups of worlds as content-addressed snapshots.
//!
//! The store keeps each distinct file content once, under its SHA-256, in
//! `<world>/objects/ab/abcdef...`. A snapshot is a manifest that lists every
//! file of the world with its digest and size. The first snapshot of a world
//! therefore copies all of it, and later ones copy only files that changed,
//! yet each snapshot restores the whole world on its own.
//!
//! Objects and manifests are written to a temporary name, flushed and then
//! renamed, so an interrupted backup leaves no half-written object or
//! snapshot behind; a stray temporary file is ignored and overwritten later.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::folders::{WorldFolders, in_member, prefixed};
use crate::hash::{Digest, Sha256, digest, digest_file};
use crate::journal::{Base, Change, Contents, Written, base_of};
use crate::{Result, SessionError};

const SNAPSHOT_HEADER: &str = "cubit-snapshot 1";

/// One file in a snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnapshotFile {
    /// The path inside the world, with `/` between folders.
    pub path: String,
    pub digest: Digest,
    pub size: u64,
    /// The file's modification time in nanoseconds since the Unix epoch, 0
    /// when unknown. A file whose size and time still match is not read
    /// again for the next snapshot.
    pub modified: u64,
}

/// A complete record of a world at one moment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    /// The snapshot's name in the store.
    pub id: String,
    /// Milliseconds since the Unix epoch.
    pub created: u64,
    /// What led to it, such as "Before the first change".
    pub label: String,
    /// The world's folders its paths start with, as [`WorldFolders::members`]:
    /// `[""]` for a world in one folder.
    pub folders: Vec<String>,
    /// Every file, sorted by path.
    pub files: Vec<SnapshotFile>,
}

impl Snapshot {
    /// The size of the world in this snapshot.
    pub fn size(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }
}

/// Where backups of worlds are kept.
#[derive(Clone, Debug)]
pub struct BackupStore {
    root: PathBuf,
}

/// Files of a world that belong in a backup: everything in its folders
/// except their lock files and Cubit's own journal, relative to its root.
pub(crate) fn world_files(folders: &WorldFolders) -> Result<Vec<String>> {
    fn walk(dir: &Path, prefix: &str, out: &mut Vec<String>) -> Result<()> {
        let entries = fs::read_dir(dir).map_err(|e| SessionError::io(dir, e))?;
        for entry in entries {
            let entry = entry.map_err(|e| SessionError::io(dir, e))?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let path = if prefix.is_empty() { name.clone() } else { format!("{prefix}/{name}") };
            let kind = entry.file_type().map_err(|e| SessionError::io(&entry.path(), e))?;
            if prefix.is_empty()
                && (name.eq_ignore_ascii_case("session.lock") || name.eq_ignore_ascii_case(".cubit"))
            {
                continue;
            }
            if kind.is_dir() {
                walk(&entry.path(), &path, out)?;
            } else if kind.is_file() {
                out.push(path);
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    for member in folders.members() {
        let mut files = Vec::new();
        walk(&folders.member_dir(member), "", &mut files)?;
        out.extend(files.into_iter().map(|f| prefixed(member, &f)));
    }
    out.sort();
    Ok(out)
}

fn size_and_time(file: &Path) -> Result<(u64, u64)> {
    let meta = fs::metadata(file).map_err(|e| SessionError::io(file, e))?;
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| u64::try_from(d.as_nanos()).unwrap_or(0));
    Ok((meta.len(), modified))
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

impl BackupStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// `CUBIT_BACKUPS`, or `%LOCALAPPDATA%\Cubit\backups` on Windows and
    /// `~/.local/share/cubit/backups` elsewhere.
    pub fn default_location() -> PathBuf {
        if let Some(dir) = std::env::var_os("CUBIT_BACKUPS") {
            return PathBuf::from(dir);
        }
        let home = || {
            std::env::var_os("HOME")
                .or_else(|| std::env::var_os("USERPROFILE"))
                .map(PathBuf::from)
                .unwrap_or_default()
        };
        if cfg!(windows) {
            std::env::var_os("LOCALAPPDATA").map_or_else(home, PathBuf::from).join("Cubit").join("backups")
        } else {
            home().join(".local").join("share").join("cubit").join("backups")
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The folder for one world: its name and a digest of its full path, so
    /// two worlds with the same name stay apart.
    fn world_dir(&self, world: &Path) -> Result<PathBuf> {
        let full = world.canonicalize().map_err(|e| SessionError::io(world, e))?;
        let name: String = full
            .file_name()
            .map(|n| {
                n.to_string_lossy()
                    .chars()
                    .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
                    .collect()
            })
            .unwrap_or_default();
        let id = digest(full.to_string_lossy().as_bytes()).to_hex();
        Ok(self.root.join(format!("{name}-{}", &id[..12])))
    }

    fn object(&self, dir: &Path, digest: Digest) -> PathBuf {
        let hex = digest.to_hex();
        dir.join("objects").join(&hex[..2]).join(hex)
    }

    /// Copies a file into the store, returning its digest and size. An
    /// object already stored is not copied again.
    fn store_file(&self, dir: &Path, source: &Path) -> Result<(Digest, u64)> {
        let tmp_dir = dir.join("objects").join("tmp");
        fs::create_dir_all(&tmp_dir).map_err(|e| SessionError::io(&tmp_dir, e))?;
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let tmp = tmp_dir.join(format!("{}-{n}", std::process::id()));
        let mut input = File::open(source).map_err(|e| SessionError::io(source, e))?;
        let mut output = File::create(&tmp).map_err(|e| SessionError::io(&tmp, e))?;
        let (mut hash, mut size, mut buffer) = (Sha256::new(), 0u64, vec![0u8; 1 << 16]);
        loop {
            let n = input.read(&mut buffer).map_err(|e| SessionError::io(source, e))?;
            if n == 0 {
                break;
            }
            hash.update(&buffer[..n]);
            output.write_all(&buffer[..n]).map_err(|e| SessionError::io(&tmp, e))?;
            size += n as u64;
        }
        let digest = hash.finish();
        let object = self.object(dir, digest);
        if object.is_file() {
            drop(output);
            let _ = fs::remove_file(&tmp);
        } else {
            output.sync_all().map_err(|e| SessionError::io(&tmp, e))?;
            drop(output);
            let parent = object.parent().unwrap_or(dir);
            fs::create_dir_all(parent).map_err(|e| SessionError::io(parent, e))?;
            fs::rename(&tmp, &object).map_err(|e| SessionError::io(&object, e))?;
        }
        Ok((digest, size))
    }

    fn write_snapshot(
        &self,
        dir: &Path,
        label: &str,
        folders: &[String],
        files: Vec<SnapshotFile>,
    ) -> Result<Snapshot> {
        let created = now_ms();
        let snapshots = dir.join("snapshots");
        fs::create_dir_all(&snapshots).map_err(|e| SessionError::io(&snapshots, e))?;
        let mut id = format!("{created:016}");
        while snapshots.join(format!("{id}.txt")).exists() {
            id.push('a');
        }
        let label = label.replace(['\n', '\r'], " ");
        let mut text = format!("{SNAPSHOT_HEADER}\ncreated {created}\nlabel {label}\n");
        // A world in one folder writes no folder lines, as snapshots did before.
        if folders.iter().any(|f| !f.is_empty()) {
            for f in folders {
                text.push_str(&format!("folder {f}\n"));
            }
        }
        for f in &files {
            text.push_str(&format!("{} {} {} {}\n", f.digest.to_hex(), f.size, f.modified, f.path));
        }
        let path = snapshots.join(format!("{id}.txt"));
        let tmp = snapshots.join(format!("{id}.tmp"));
        let mut file = File::create(&tmp).map_err(|e| SessionError::io(&tmp, e))?;
        file.write_all(text.as_bytes())
            .and_then(|()| file.sync_all())
            .map_err(|e| SessionError::io(&tmp, e))?;
        drop(file);
        fs::rename(&tmp, &path).map_err(|e| SessionError::io(&path, e))?;
        Ok(Snapshot { id, created, label, folders: folders.to_vec(), files })
    }

    /// Backs up the whole world. The first snapshot copies every file;
    /// later ones copy only contents the store does not have yet, and do
    /// not read files whose size and modification time match the latest
    /// snapshot, as git does for its index.
    pub fn snapshot(&self, folders: &WorldFolders, label: &str) -> Result<Snapshot> {
        self.snapshot_with(folders, label, &mut |_, _| {})
    }

    /// [`BackupStore::snapshot`], telling `report` how many of the world's
    /// files it has backed up.
    pub fn snapshot_with(
        &self,
        folders: &WorldFolders,
        label: &str,
        report: &mut dyn FnMut(usize, usize),
    ) -> Result<Snapshot> {
        let dir = self.world_dir(&folders.main())?;
        let latest = self.snapshots(folders)?.pop().filter(|s| s.folders == folders.members());
        let known = |path: &str| latest.as_ref().and_then(|s| s.files.iter().find(|f| f.path == path));
        let mut files = Vec::new();
        let paths = world_files(folders)?;
        let total = paths.len();
        report(0, total);
        for path in paths {
            let file = folders.root().join(&path);
            let (size, modified) = size_and_time(&file)?;
            let unchanged = known(&path).filter(|f| {
                f.size == size
                    && f.modified == modified
                    && modified != 0
                    && self.object(&dir, f.digest).is_file()
            });
            let entry = match unchanged {
                Some(f) => f.clone(),
                None => {
                    let (digest, size) = self.store_file(&dir, &file)?;
                    SnapshotFile { path, digest, size, modified }
                }
            };
            files.push(entry);
            report(files.len(), total);
        }
        self.write_snapshot(&dir, label, folders.members(), files)
    }

    /// Records the world after a commit: `base` with the written files
    /// replaced, copying only those files.
    pub fn snapshot_after(
        &self,
        folders: &WorldFolders,
        base: &Snapshot,
        written: &[Written],
        label: &str,
    ) -> Result<Snapshot> {
        self.snapshot_after_with(folders, base, written, label, &mut |_, _| {})
    }

    /// [`BackupStore::snapshot_after`], telling `report` how many of the
    /// written files it has recorded.
    pub fn snapshot_after_with(
        &self,
        folders: &WorldFolders,
        base: &Snapshot,
        written: &[Written],
        label: &str,
        report: &mut dyn FnMut(usize, usize),
    ) -> Result<Snapshot> {
        if base.folders != folders.members() {
            return Err(SessionError::corrupt(
                &folders.main(),
                "the backup to record against is of other folders",
            ));
        }
        let dir = self.world_dir(&folders.main())?;
        let mut files = base.files.clone();
        report(0, written.len());
        for (done, w) in written.iter().enumerate() {
            files.retain(|f| f.path != w.path);
            if let Some(expected) = w.digest {
                let file = folders.root().join(&w.path);
                let (_, modified) = size_and_time(&file)?;
                let (digest, size) = self.store_file(&dir, &file)?;
                if digest != expected {
                    return Err(SessionError::Changed { path: w.path.clone() });
                }
                files.push(SnapshotFile { path: w.path.clone(), digest, size, modified });
            }
            report(done + 1, written.len());
        }
        files.sort_by(|a, b| a.path.cmp(&b.path));
        self.write_snapshot(&dir, label, folders.members(), files)
    }

    /// The world's snapshots, oldest first.
    pub fn snapshots(&self, folders: &WorldFolders) -> Result<Vec<Snapshot>> {
        let dir = self.world_dir(&folders.main())?.join("snapshots");
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(SessionError::io(&dir, e)),
        };
        let mut out = Vec::new();
        for entry in entries {
            let path = entry.map_err(|e| SessionError::io(&dir, e))?.path();
            if path.extension().is_some_and(|e| e == "txt") {
                out.push(read_snapshot(&path)?);
            }
        }
        out.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(out)
    }

    /// The changes that turn the world as it is now into `snapshot`. Commit
    /// them through a session to restore it.
    ///
    /// A snapshot of the main folder alone, taken before Cubit saw the
    /// world's other folders, restores that folder and leaves the others
    /// alone. A snapshot of folders the world no longer has is refused.
    pub fn restore_changes(&self, folders: &WorldFolders, snapshot: &Snapshot) -> Result<Vec<Change>> {
        let dir = self.world_dir(&folders.main())?;
        let (scope, prefix) = scope_of(folders, snapshot)?;
        let mut changes = Vec::new();
        let mut kept = Vec::with_capacity(snapshot.files.len());
        for file in &snapshot.files {
            let path = prefixed(prefix, &file.path);
            let current = base_of(&folders.root().join(&path))?;
            kept.push(path.clone());
            if current == Base::Is(file.digest) {
                continue;
            }
            let object = self.object(&dir, file.digest);
            if digest_file(&object).map_err(|e| SessionError::io(&object, e))? != file.digest {
                return Err(SessionError::corrupt(&object, "the backup copy is damaged"));
            }
            changes.push(Change { path, base: current, contents: Some(Contents::CopyOf(object)) });
        }
        kept.sort();
        for path in world_files(folders)? {
            if scope.iter().any(|m| in_member(m, &path)) && kept.binary_search(&path).is_err() {
                let current = base_of(&folders.root().join(&path))?;
                changes.push(Change::delete(path, current));
            }
        }
        Ok(changes)
    }
}

impl BackupStore {
    /// Copies the files of `snapshot` that `wanted` picks (given each path
    /// relative to the world's root now, as [`BackupStore::restore_changes`]
    /// places it) into `dest`, at the same paths: a part of the world as it
    /// was, to read from. Each copy is checked against its digest. Returns
    /// how many files it copied.
    pub fn extract(
        &self,
        folders: &WorldFolders,
        snapshot: &Snapshot,
        wanted: &dyn Fn(&str) -> bool,
        dest: &Path,
    ) -> Result<usize> {
        let dir = self.world_dir(&folders.main())?;
        let (_, prefix) = scope_of(folders, snapshot)?;
        let mut copied = 0;
        for file in &snapshot.files {
            let path = prefixed(prefix, &file.path);
            if !wanted(&path) {
                continue;
            }
            let object = self.object(&dir, file.digest);
            let target = dest.join(&path);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(|e| SessionError::io(parent, e))?;
            }
            fs::copy(&object, &target).map_err(|e| SessionError::io(&object, e))?;
            if digest_file(&target).map_err(|e| SessionError::io(&target, e))? != file.digest {
                return Err(SessionError::corrupt(&object, "the backup copy is damaged"));
            }
            copied += 1;
        }
        Ok(copied)
    }
}

/// The folders a snapshot covers and the folder its paths start in,
/// relative to the world's root now: a snapshot of the main folder alone,
/// taken before Cubit saw the world's other folders, covers that folder.
/// A snapshot of folders the world no longer has is refused.
fn scope_of<'a>(folders: &'a WorldFolders, snapshot: &Snapshot) -> Result<(&'a [String], &'a str)> {
    if snapshot.folders == folders.members() {
        Ok((folders.members(), ""))
    } else if snapshot.folders.iter().all(String::is_empty) {
        Ok((&folders.members()[..1], &folders.members()[0]))
    } else {
        Err(SessionError::corrupt(&folders.main(), "the backup holds folders the world is no longer kept in"))
    }
}

fn read_snapshot(path: &Path) -> Result<Snapshot> {
    let text = fs::read_to_string(path).map_err(|e| SessionError::io(path, e))?;
    let bad = |reason: &str| SessionError::corrupt(path, reason);
    let mut lines = text.lines();
    if lines.next() != Some(SNAPSHOT_HEADER) {
        return Err(bad("not a snapshot"));
    }
    let created = lines
        .next()
        .and_then(|l| l.strip_prefix("created "))
        .and_then(|v| v.parse().ok())
        .ok_or_else(|| bad("no creation time"))?;
    let label =
        lines.next().and_then(|l| l.strip_prefix("label ")).ok_or_else(|| bad("no label"))?.to_owned();
    let mut files = Vec::new();
    let mut folders = Vec::new();
    for line in lines {
        // Folder lines come before the files; a digest never starts with "folder ".
        if let Some(folder) = line.strip_prefix("folder ") {
            folders.push(folder.to_owned());
            continue;
        }
        let mut parts = line.splitn(4, ' ');
        let (Some(digest), Some(size), Some(modified), Some(file)) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Err(bad("short line"));
        };
        files.push(SnapshotFile {
            path: file.to_owned(),
            digest: Digest::from_hex(digest).ok_or_else(|| bad("bad digest"))?,
            size: size.parse().map_err(|_| bad("bad size"))?,
            modified: modified.parse().map_err(|_| bad("bad time"))?,
        });
    }
    let id = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    if folders.is_empty() {
        folders.push(String::new());
    }
    Ok(Snapshot { id, created, label, folders, files })
}
