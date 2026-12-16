//! The LevelDB database a Minecraft Bedrock world keeps in its `db`
//! folder, read and written.
//!
//! Bedrock uses Mojang's fork of LevelDB, which is Google's format with two
//! more block compressions: zlib (2) and raw deflate (4); Bedrock writes
//! raw deflate. What this crate follows, from LevelDB's own documents
//! (`doc/log_format.md`, `doc/table_format.md`, `db/version_edit.cc`,
//! `db/write_batch.cc`):
//!
//! - `CURRENT` names the manifest. The manifest is a log of version edits:
//!   the comparator, the log number, the next file number, the last
//!   sequence, and the table files added to and removed from each level.
//! - A log file (`NNNNNN.log`) is a run of 32 KiB blocks of records, each
//!   with a masked CRC-32C, a length and a type (whole, first, middle,
//!   last); a record of a database log is a write batch: a sequence
//!   number, a count, and puts and deletions.
//! - A table file (`NNNNNN.ldb`, older `.sst`) holds blocks of sorted
//!   entries with shared key prefixes and restart points, an index block
//!   naming each data block, and a footer ending in the magic number. Each
//!   block is followed by its compression type and a masked CRC-32C. Keys
//!   in tables are internal keys: the user's key and 8 bytes of sequence
//!   number and type.
//!
//! [`Db::open`] reads the live tables and every log not older than the
//! manifest's log number, newest sequence winning, deletions hiding older
//! values, and keeps where each live value is. Every checksum is checked; a
//! database with one wrong is refused rather than half read. [`Db::write`]
//! takes the database's `LOCK`, makes sure the game does not have the
//! database open, and writes a write batch into a log of Cubit's own, as LevelDB itself writes, with the next sequence number;
//! Bedrock replays it when it opens the world, and compacts it into tables
//! in its own time.

use std::collections::BTreeMap;
use std::fmt;
use std::io::{Read, Seek, Write};
use std::path::{Path, PathBuf};

mod crc;

pub use crc::crc32c;

/// What went wrong reading or writing a database.
#[derive(Debug)]
pub enum Error {
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    /// The bytes are not what the format says, with where and why.
    Corrupt {
        path: PathBuf,
        reason: String,
    },
    /// The game, or another program, holds the database's lock.
    InUse {
        path: PathBuf,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, source } => write!(f, "{}: {source}", path.display()),
            Self::Corrupt { path, reason } => write!(f, "{}: {reason}", path.display()),
            Self::InUse { path } => {
                write!(f, "{}: the world is open in the game or another program", path.display())
            }
        }
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

fn corrupt(path: &Path, reason: impl Into<String>) -> Error {
    Error::Corrupt { path: path.to_path_buf(), reason: reason.into() }
}

fn io(path: &Path) -> impl FnOnce(std::io::Error) -> Error + '_ {
    move |source| Error::Io { path: path.to_path_buf(), source }
}

/// `FILE_SHARE_READ`: an open that shares only reading fails while another
/// handle can write the file, as the game's handles on its manifest and log
/// can, and succeeds beside handles that only read it, such as Cubit's own.
#[cfg(windows)]
const SHARE_READ: u32 = 1;

/// Like [`io`], but a file another program has open without sharing it
/// (Windows' sharing violation, error 32) is [`Error::InUse`].
fn in_use(path: &Path) -> impl FnOnce(std::io::Error) -> Error + '_ {
    move |source| {
        if cfg!(windows) && source.raw_os_error() == Some(32) {
            Error::InUse { path: path.to_path_buf() }
        } else {
            Error::Io { path: path.to_path_buf(), source }
        }
    }
}

// ----- Bytes

fn varint(data: &[u8], at: &mut usize) -> Option<u64> {
    let mut v = 0u64;
    for shift in (0..64).step_by(7) {
        let b = *data.get(*at)?;
        *at += 1;
        v |= u64::from(b & 0x7F) << shift;
        if b & 0x80 == 0 {
            return Some(v);
        }
    }
    None
}

fn put_varint(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        #[allow(clippy::cast_possible_truncation)] // The low seven bits.
        out.push((v as u8 & 0x7F) | 0x80);
        v >>= 7;
    }
    #[allow(clippy::cast_possible_truncation)] // Below 0x80.
    out.push(v as u8);
}

fn slice<'a>(data: &'a [u8], at: &mut usize) -> Option<&'a [u8]> {
    let n = usize::try_from(varint(data, at)?).ok()?;
    let s = data.get(*at..*at + n)?;
    *at += n;
    Some(s)
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

/// LevelDB's masked CRC: stored CRCs are rotated and offset, so a CRC of
/// data that holds CRCs does not look like one.
fn mask(crc: u32) -> u32 {
    crc.rotate_right(15).wrapping_add(0xA282_EAD8)
}

// ----- Logs

const BLOCK: usize = 32 * 1024;
const HEADER: usize = 7;

/// The records of a log file, whole: fragments joined, checksums checked.
/// A record cut off at the end, as a crash leaves, ends the log.
fn log_records(path: &Path, data: &[u8]) -> Result<Vec<Vec<u8>>> {
    let mut out = Vec::new();
    let mut pending: Option<Vec<u8>> = None;
    let mut at = 0;
    while at < data.len() {
        let left_in_block = BLOCK - at % BLOCK;
        if left_in_block < HEADER {
            at += left_in_block;
            continue;
        }
        if at + HEADER > data.len() {
            break;
        }
        let crc = u32_at(data, at).unwrap_or(0);
        let len = usize::from(u16::from_le_bytes([data[at + 4], data[at + 5]]));
        let kind = data[at + 6];
        // Zero padding written before a block's end, or a preallocated tail.
        if kind == 0 && len == 0 {
            at += left_in_block;
            continue;
        }
        let Some(body) = data.get(at + HEADER..at + HEADER + len) else { break };
        let mut checked = vec![kind];
        checked.extend_from_slice(body);
        if mask(crc32c(&checked)) != crc {
            return Err(corrupt(path, format!("a log record at byte {at} fails its checksum")));
        }
        at += HEADER + len;
        match kind {
            1 => out.push(body.to_vec()),
            2 => pending = Some(body.to_vec()),
            3 => pending
                .as_mut()
                .ok_or_else(|| corrupt(path, "a middle fragment without a first"))?
                .extend_from_slice(body),
            4 => {
                let mut whole =
                    pending.take().ok_or_else(|| corrupt(path, "a last fragment without a first"))?;
                whole.extend_from_slice(body);
                out.push(whole);
            }
            other => return Err(corrupt(path, format!("a log record of type {other}"))),
        }
    }
    Ok(out)
}

/// One record written as the log format lays it out, starting at `offset` in the file.
fn log_append(out: &mut Vec<u8>, mut offset: usize, record: &[u8]) {
    let mut rest = record;
    let mut first = true;
    loop {
        let left_in_block = BLOCK - offset % BLOCK;
        if left_in_block < HEADER {
            out.extend(std::iter::repeat_n(0u8, left_in_block));
            offset += left_in_block;
            continue;
        }
        let room = left_in_block - HEADER;
        let take = rest.len().min(room);
        let last = take == rest.len();
        let kind: u8 = match (first, last) {
            (true, true) => 1,
            (true, false) => 2,
            (false, false) => 3,
            (false, true) => 4,
        };
        let body = &rest[..take];
        let mut checked = vec![kind];
        checked.extend_from_slice(body);
        out.extend_from_slice(&mask(crc32c(&checked)).to_le_bytes());
        #[allow(clippy::cast_possible_truncation)] // At most a block's room.
        out.extend_from_slice(&(take as u16).to_le_bytes());
        out.push(kind);
        out.extend_from_slice(body);
        offset += HEADER + take;
        rest = &rest[take..];
        first = false;
        if last {
            return;
        }
    }
}

/// A change to the database: a value put under a key, or the key deleted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    Put(Vec<u8>, Vec<u8>),
    Delete(Vec<u8>),
}

/// A write batch's sequence number and changes.
fn read_batch(path: &Path, record: &[u8]) -> Result<(u64, Vec<Change>)> {
    let bad = || corrupt(path, "a write batch that does not read");
    if record.len() < 12 {
        return Err(bad());
    }
    let sequence = u64::from_le_bytes(record[..8].try_into().map_err(|_| bad())?);
    let count = u32_at(record, 8).ok_or_else(bad)?;
    let mut at = 12;
    let mut changes = Vec::with_capacity(count as usize);
    for _ in 0..count {
        let tag = *record.get(at).ok_or_else(bad)?;
        at += 1;
        let key = slice(record, &mut at).ok_or_else(bad)?.to_vec();
        changes.push(match tag {
            1 => Change::Put(key, slice(record, &mut at).ok_or_else(bad)?.to_vec()),
            0 => Change::Delete(key),
            _ => return Err(bad()),
        });
    }
    Ok((sequence, changes))
}

fn write_batch(sequence: u64, changes: &[Change]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&sequence.to_le_bytes());
    out.extend_from_slice(&u32::try_from(changes.len()).unwrap_or(u32::MAX).to_le_bytes());
    for c in changes {
        match c {
            Change::Put(k, v) => {
                out.push(1);
                put_varint(&mut out, k.len() as u64);
                out.extend_from_slice(k);
                put_varint(&mut out, v.len() as u64);
                out.extend_from_slice(v);
            }
            Change::Delete(k) => {
                out.push(0);
                put_varint(&mut out, k.len() as u64);
                out.extend_from_slice(k);
            }
        }
    }
    out
}

// ----- The manifest

/// What the manifest says when replayed: the live table files by level, and
/// the numbers new files and logs follow.
#[derive(Debug, Default)]
struct Version {
    log_number: u64,
    prev_log_number: u64,
    next_file: u64,
    last_sequence: u64,
    /// Level and file number of each live table.
    tables: BTreeMap<(u32, u64), ()>,
}

fn read_manifest(path: &Path) -> Result<Version> {
    // The game on Windows holds its manifest unshared while the world is open.
    let data = std::fs::read(path).map_err(in_use(path))?;
    let mut v = Version::default();
    for record in log_records(path, &data)? {
        let bad = || corrupt(path, "a version edit that does not read");
        let mut at = 0;
        while at < record.len() {
            let tag = varint(&record, &mut at).ok_or_else(bad)?;
            match tag {
                1 => {
                    let name = slice(&record, &mut at).ok_or_else(bad)?;
                    if !name.starts_with(b"leveldb.BytewiseComparator") {
                        return Err(corrupt(path, "a database not sorted bytewise"));
                    }
                }
                2 => v.log_number = varint(&record, &mut at).ok_or_else(bad)?,
                9 => v.prev_log_number = varint(&record, &mut at).ok_or_else(bad)?,
                3 => v.next_file = varint(&record, &mut at).ok_or_else(bad)?,
                4 => v.last_sequence = varint(&record, &mut at).ok_or_else(bad)?,
                5 => {
                    varint(&record, &mut at).ok_or_else(bad)?;
                    slice(&record, &mut at).ok_or_else(bad)?;
                }
                6 => {
                    let level =
                        u32::try_from(varint(&record, &mut at).ok_or_else(bad)?).map_err(|_| bad())?;
                    let file = varint(&record, &mut at).ok_or_else(bad)?;
                    v.tables.remove(&(level, file));
                }
                7 => {
                    let level =
                        u32::try_from(varint(&record, &mut at).ok_or_else(bad)?).map_err(|_| bad())?;
                    let file = varint(&record, &mut at).ok_or_else(bad)?;
                    varint(&record, &mut at).ok_or_else(bad)?;
                    slice(&record, &mut at).ok_or_else(bad)?;
                    slice(&record, &mut at).ok_or_else(bad)?;
                    v.tables.insert((level, file), ());
                }
                other => return Err(corrupt(path, format!("a version edit field {other}"))),
            }
        }
    }
    Ok(v)
}

// ----- Tables

const MAGIC: u64 = 0xdb47_7524_8b80_fb57;

#[derive(Clone, Copy, Debug)]
struct Handle {
    offset: usize,
    size: usize,
}

fn handle(data: &[u8], at: &mut usize) -> Option<Handle> {
    Some(Handle {
        offset: usize::try_from(varint(data, at)?).ok()?,
        size: usize::try_from(varint(data, at)?).ok()?,
    })
}

/// A block's contents: its checksum checked, decompressed.
fn block(path: &Path, file: &[u8], h: Handle) -> Result<Vec<u8>> {
    let end = h.offset + h.size;
    let raw = file.get(h.offset..end).ok_or_else(|| corrupt(path, "a block beyond the file"))?;
    let kind = *file.get(end).ok_or_else(|| corrupt(path, "a block without its trailer"))?;
    let crc = u32_at(file, end + 1).ok_or_else(|| corrupt(path, "a block without its checksum"))?;
    let mut checked = raw.to_vec();
    checked.push(kind);
    if mask(crc32c(&checked)) != crc {
        return Err(corrupt(path, format!("the block at byte {} fails its checksum", h.offset)));
    }
    let mut out = Vec::new();
    match kind {
        0 => out.extend_from_slice(raw),
        2 => {
            flate2::read::ZlibDecoder::new(raw).read_to_end(&mut out).map_err(io(path))?;
        }
        4 => {
            flate2::read::DeflateDecoder::new(raw).read_to_end(&mut out).map_err(io(path))?;
        }
        1 => return Err(corrupt(path, "a block compressed with snappy, which Bedrock does not write")),
        other => return Err(corrupt(path, format!("a block of compression type {other}"))),
    }
    Ok(out)
}

/// The entries of a block, keys expanded from their shared prefixes.
fn entries(path: &Path, block: &[u8]) -> Result<Vec<(Vec<u8>, Vec<u8>)>> {
    let bad = || corrupt(path, "a block's entries do not read");
    let restarts = u32_at(block, block.len().checked_sub(4).ok_or_else(bad)?).ok_or_else(bad)? as usize;
    let end = block.len().checked_sub(4 + 4 * restarts).ok_or_else(bad)?;
    let mut out = Vec::new();
    let mut key: Vec<u8> = Vec::new();
    let mut at = 0;
    while at < end {
        let shared = usize::try_from(varint(block, &mut at).ok_or_else(bad)?).map_err(|_| bad())?;
        let unshared = usize::try_from(varint(block, &mut at).ok_or_else(bad)?).map_err(|_| bad())?;
        let value_len = usize::try_from(varint(block, &mut at).ok_or_else(bad)?).map_err(|_| bad())?;
        if shared > key.len() {
            return Err(bad());
        }
        key.truncate(shared);
        key.extend_from_slice(block.get(at..at + unshared).ok_or_else(bad)?);
        at += unshared;
        let value = block.get(at..at + value_len).ok_or_else(bad)?.to_vec();
        at += value_len;
        out.push((key.clone(), value));
    }
    Ok(out)
}

/// An entry of a table file, without its value: its user key, sequence and
/// type (1 a value, 0 a deletion), and the data block it is in.
struct TableKey {
    key: Vec<u8>,
    sequence: u64,
    kind: u8,
    block: Handle,
}

/// Every entry of a table file. Values are not kept.
fn table_keys(path: &Path) -> Result<Vec<TableKey>> {
    let file = std::fs::read(path).map_err(io(path))?;
    if file.len() < 48 {
        return Err(corrupt(path, "a table shorter than its footer"));
    }
    let footer = &file[file.len() - 48..];
    if u64::from_le_bytes(footer[40..48].try_into().unwrap_or_default()) != MAGIC {
        return Err(corrupt(path, "a table without LevelDB's magic number"));
    }
    let mut at = 0;
    handle(footer, &mut at).ok_or_else(|| corrupt(path, "the footer's metaindex"))?;
    let index = handle(footer, &mut at).ok_or_else(|| corrupt(path, "the footer's index"))?;
    let mut out = Vec::new();
    for (_, value) in entries(path, &block(path, &file, index)?)? {
        let mut a = 0;
        let h = handle(&value, &mut a).ok_or_else(|| corrupt(path, "an index entry"))?;
        for (internal, _) in entries(path, &block(path, &file, h)?)? {
            let n = internal
                .len()
                .checked_sub(8)
                .ok_or_else(|| corrupt(path, "a key shorter than its sequence"))?;
            let trailer = u64::from_le_bytes(internal[n..].try_into().unwrap_or_default());
            #[allow(clippy::cast_possible_truncation)] // The low byte is the type.
            out.push(TableKey {
                key: internal[..n].to_vec(),
                sequence: trailer >> 8,
                kind: (trailer & 0xFF) as u8,
                block: h,
            });
        }
    }
    Ok(out)
}

// ----- The database

fn file_number(name: &str, ext: &str) -> Option<u64> {
    name.strip_suffix(ext)?.parse().ok()
}

/// Where a live value is: in a log, kept here, or in a table's data block,
/// read when asked for.
#[derive(Clone, Debug)]
enum Place {
    Log(Vec<u8>),
    Table { file: u64, block: Handle, sequence: u64 },
}

/// How many decoded table blocks [`Db::get`] keeps: chunk keys sort by
/// position, so the keys of one chunk and its neighbours share blocks.
const CACHED_BLOCKS: usize = 64;

type Entries = std::sync::Arc<Vec<(Vec<u8>, Vec<u8>)>>;

/// A database: every live key, and where its value is.
///
/// Opening reads every table and log once, to know which keys are live and
/// which version of each wins; it keeps the keys and the values of the logs,
/// not those of the tables, so a world of gigabytes opens in little memory.
/// [`Db::get`] reads a table value's block when asked.
#[derive(Debug)]
pub struct Db {
    dir: PathBuf,
    entries: BTreeMap<Vec<u8>, Place>,
    /// The highest sequence number in use: a write takes the next.
    last_sequence: u64,
    /// The highest file number in use: Cubit's own log takes the next.
    last_file: u64,
    /// Cubit's own log, once written to, and how long it is.
    log: Option<(PathBuf, usize)>,
    /// The manifest's file name, as `CURRENT` gives it.
    #[cfg(windows)]
    manifest: String,
    /// The logs the game had when the database was read: see [`Db::lock`].
    #[cfg(windows)]
    game_logs: Vec<String>,
    /// The `LOCK` file, held while Cubit may write: see [`Db::lock`].
    held: Option<std::fs::File>,
    /// The database's files as they were before it was read: see [`Db::changed`].
    read_from: Stamp,
    cache: std::sync::Mutex<Vec<((u64, usize), Entries)>>,
}

/// The files of a database folder: each one's name, length and time of
/// its last write, in name order; `LOCK` left out, as taking it changes
/// nothing the database holds.
type Stamp = Vec<(std::ffi::OsString, u64, Option<std::time::SystemTime>)>;

fn stamp(dir: &Path) -> Result<Stamp> {
    let mut files = Vec::new();
    for e in std::fs::read_dir(dir).map_err(io(dir))? {
        let e = e.map_err(io(dir))?;
        let name = e.file_name();
        if name == "LOCK" {
            continue;
        }
        let meta = e.metadata().map_err(io(&e.path()))?;
        files.push((name, meta.len(), meta.modified().ok()));
    }
    files.sort();
    Ok(files)
}

impl Db {
    /// Makes an empty database in `dir`, which must not hold one, as LevelDB
    /// makes one: a manifest that names no table, and `CURRENT` naming it.
    pub fn create(dir: &Path) -> Result<Self> {
        std::fs::create_dir_all(dir).map_err(io(dir))?;
        let name = "MANIFEST-000001";
        let mut edit = Vec::new();
        put_varint(&mut edit, 1);
        let comparator = b"leveldb.BytewiseComparator";
        put_varint(&mut edit, comparator.len() as u64);
        edit.extend_from_slice(comparator);
        // The log number, the next file number and the last sequence number.
        for (tag, value) in [(2, 0), (3, 2), (4, 0)] {
            put_varint(&mut edit, tag);
            put_varint(&mut edit, value);
        }
        let mut bytes = Vec::new();
        log_append(&mut bytes, 0, &edit);
        let write = |name: &str, bytes: &[u8]| -> Result<()> {
            let path = dir.join(name);
            let mut file =
                std::fs::OpenOptions::new().write(true).create_new(true).open(&path).map_err(io(&path))?;
            file.write_all(bytes).map_err(io(&path))
        };
        write(name, &bytes)?;
        write("CURRENT", format!("{name}\n").as_bytes())?;
        Self::open(dir)
    }

    /// Reads the database in `dir` (a world's `db` folder). It does not
    /// lock it: reading while the game runs may meet files it is replacing.
    pub fn open(dir: &Path) -> Result<Self> {
        // Taken first: a file the game changes while it is read makes the stamp differ, never match.
        let read_from = stamp(dir)?;
        let current = dir.join("CURRENT");
        let name = std::fs::read_to_string(&current).map_err(io(&current))?;
        let manifest_name = name.trim();
        let manifest = dir.join(manifest_name);
        let version = read_manifest(&manifest)?;
        let manifest_number =
            manifest_name.strip_prefix("MANIFEST-").and_then(|n| n.parse::<u64>().ok()).unwrap_or(0);
        let mut last_file = version.next_file.saturating_sub(1).max(manifest_number);
        // Newest sequence wins: (sequence, place or deletion) per key.
        let mut found: BTreeMap<Vec<u8>, (u64, Option<Place>)> = BTreeMap::new();
        let mut keep = |key: Vec<u8>, sequence: u64, place: Option<Place>| {
            if found.get(&key).is_none_or(|(s, _)| *s < sequence) {
                found.insert(key, (sequence, place));
            }
        };
        let mut last_sequence = version.last_sequence;
        for &(_, number) in version.tables.keys() {
            last_file = last_file.max(number);
            let path = table_path(dir, number);
            for TableKey { key, sequence, kind, block } in table_keys(&path)? {
                last_sequence = last_sequence.max(sequence);
                keep(key, sequence, (kind == 1).then_some(Place::Table { file: number, block, sequence }));
            }
        }
        // The logs the manifest has not taken into tables yet, oldest first.
        let mut logs: Vec<(u64, PathBuf)> = Vec::new();
        for e in std::fs::read_dir(dir).map_err(io(dir))? {
            let path = e.map_err(io(dir))?.path();
            let Some(n) = path.file_name().and_then(|n| n.to_str()).and_then(|n| {
                file_number(n, ".log").or_else(|| file_number(n, ".ldb")).or_else(|| file_number(n, ".sst"))
            }) else {
                continue;
            };
            last_file = last_file.max(n);
            if path.extension().is_some_and(|e| e == "log")
                && (n >= version.log_number || (version.prev_log_number != 0 && n == version.prev_log_number))
            {
                logs.push((n, path));
            }
        }
        logs.sort();
        for (_, path) in &logs {
            let data = std::fs::read(path).map_err(io(path))?;
            for record in log_records(path, &data)? {
                let (first, changes) = read_batch(path, &record)?;
                for (i, change) in changes.into_iter().enumerate() {
                    let sequence = first + i as u64;
                    last_sequence = last_sequence.max(sequence);
                    match change {
                        Change::Put(k, v) => keep(k, sequence, Some(Place::Log(v))),
                        Change::Delete(k) => keep(k, sequence, None),
                    }
                }
            }
        }
        let entries = found.into_iter().filter_map(|(k, (_, p))| Some((k, p?))).collect();
        Ok(Self {
            dir: dir.to_path_buf(),
            entries,
            last_sequence,
            last_file,
            log: None,
            #[cfg(windows)]
            manifest: manifest_name.to_owned(),
            #[cfg(windows)]
            game_logs: logs.iter().filter_map(|(_, p)| Some(p.file_name()?.to_str()?.to_owned())).collect(),
            held: None,
            read_from,
            cache: std::sync::Mutex::new(Vec::new()),
        })
    }

    /// The value of a key, read from its table if it is in one.
    pub fn get(&self, key: &[u8]) -> Result<Option<Vec<u8>>> {
        match self.entries.get(key) {
            None => Ok(None),
            Some(Place::Log(v)) => Ok(Some(v.clone())),
            Some(&Place::Table { file, block, sequence }) => {
                let entries = self.block_entries(file, block)?;
                let path = table_path(&self.dir, file);
                let found = entries.iter().find(|(internal, _)| {
                    internal.len() >= 8
                        && &internal[..internal.len() - 8] == key
                        && internal_sequence(internal) == sequence
                });
                found.map(|(_, v)| Some(v.clone())).ok_or_else(|| {
                    corrupt(
                        &path,
                        "a key that was in this block is not any more: the game changed the database",
                    )
                })
            }
        }
    }

    fn block_entries(&self, file: u64, h: Handle) -> Result<Entries> {
        let id = (file, h.offset);
        {
            let cache = self.cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some((_, e)) = cache.iter().find(|(k, _)| *k == id) {
                return Ok(e.clone());
            }
        }
        let path = table_path(&self.dir, file);
        let mut f = std::fs::File::open(&path).map_err(io(&path))?;
        f.seek(std::io::SeekFrom::Start(h.offset as u64)).map_err(io(&path))?;
        let mut raw = vec![0u8; h.size + 5];
        f.read_exact(&mut raw).map_err(io(&path))?;
        let entries: Entries =
            std::sync::Arc::new(entries(&path, &block(&path, &raw, Handle { offset: 0, size: h.size })?)?);
        let mut cache = self.cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if cache.len() >= CACHED_BLOCKS {
            cache.remove(0);
        }
        cache.push((id, entries.clone()));
        Ok(entries)
    }

    /// Every live key, in key order.
    pub fn keys(&self) -> impl Iterator<Item = &[u8]> {
        self.entries.keys().map(Vec::as_slice)
    }

    /// Whether a key is live.
    pub fn contains(&self, key: &[u8]) -> bool {
        self.entries.contains_key(key)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The folder the database is in.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Whether the database's files changed since it was read, by the game
    /// or by another [`Db`]'s write, so that what this one knows may be
    /// out of date: a file added, removed, or of another length or time.
    /// Its own writes count too, though it knows what they wrote: read it
    /// again to be sure. A folder that cannot be listed counts as changed.
    pub fn changed(&self) -> bool {
        stamp(&self.dir).map_or(true, |now| now != self.read_from)
    }

    /// Takes the database's `LOCK` file as LevelDB does, held until the
    /// database is dropped, and makes sure the game does not have the
    /// database open. Bedrock honours `LOCK` where its LevelDB locks files;
    /// on Windows it takes no lock (`tools/gate/bedrock-db.mjs` found `LOCK`
    /// free while the server ran) but keeps its manifest and its log open for
    /// writing without sharing them, so Cubit opens those sharing only
    /// reading ([`SHARE_READ`]) and closes them at once: that fails while the
    /// game can write them, not while another reader, such as Cubit itself,
    /// reads them. Cubit must not hold them: a game that cannot open its manifest
    /// repairs the database, rebuilding the manifest from the files it finds.
    /// [`Db::write`] checks again before every write.
    pub fn lock(&mut self) -> Result<()> {
        if self.held.is_none() {
            let path = self.dir.join("LOCK");
            let file = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(&path)
                .map_err(in_use(&path))?;
            match file.try_lock() {
                Ok(()) => self.held = Some(file),
                Err(std::fs::TryLockError::WouldBlock) => return Err(Error::InUse { path }),
                Err(std::fs::TryLockError::Error(source)) => return Err(Error::Io { path, source }),
            }
        }
        self.check_not_open()
    }

    /// On Windows, whether the game has the manifest or a live log open: see [`Db::lock`].
    fn check_not_open(&self) -> Result<()> {
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            for name in std::iter::once(&self.manifest).chain(&self.game_logs) {
                let path = self.dir.join(name);
                match std::fs::OpenOptions::new().read(true).share_mode(SHARE_READ).open(&path) {
                    Ok(_) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => return Err(in_use(&path)(e)),
                }
            }
        }
        Ok(())
    }

    /// Writes `changes` as one write batch, as LevelDB writes, and keeps
    /// them here too. The batch goes into a log of Cubit's own, numbered
    /// after every file of the database, never into the game's: the game's
    /// newest log may end in a record a crash cut short. The game replays
    /// every log not yet in its tables when it opens the world, in the
    /// order of their numbers, and takes the number as used. Takes the
    /// lock first; refuses with [`Error::InUse`] while the game holds it.
    pub fn write(&mut self, changes: &[Change]) -> Result<()> {
        if changes.is_empty() {
            return Ok(());
        }
        self.lock()?;
        let (path, offset) = match &self.log {
            Some((p, n)) => (p.clone(), *n),
            None => {
                self.last_file += 1;
                (self.dir.join(format!("{:06}.log", self.last_file)), 0)
            }
        };
        let sequence = self.last_sequence + 1;
        let record = write_batch(sequence, changes);
        let mut bytes = Vec::with_capacity(record.len() + HEADER * (record.len() / BLOCK + 2));
        log_append(&mut bytes, offset, &record);
        let mut file =
            std::fs::OpenOptions::new().create(true).append(true).open(&path).map_err(io(&path))?;
        file.write_all(&bytes).map_err(io(&path))?;
        file.sync_all().map_err(io(&path))?;
        self.log = Some((path, offset + bytes.len()));
        self.last_sequence += changes.len() as u64;
        for c in changes {
            match c {
                Change::Put(k, v) => {
                    self.entries.insert(k.clone(), Place::Log(v.clone()));
                }
                Change::Delete(k) => {
                    self.entries.remove(k);
                }
            }
        }
        Ok(())
    }

    /// Whether the game (or another program) has the database in `dir`
    /// open, without reading it: its `LOCK` held, or on Windows its manifest
    /// or a log open for writing. See [`Db::lock`].
    pub fn in_use(dir: &Path) -> Result<bool> {
        let lock = dir.join("LOCK");
        if lock.is_file() {
            match std::fs::OpenOptions::new().read(true).write(true).open(&lock) {
                Ok(file) => match file.try_lock() {
                    Ok(()) => {}
                    Err(std::fs::TryLockError::WouldBlock) => return Ok(true),
                    Err(std::fs::TryLockError::Error(source)) => {
                        return Err(Error::Io { path: lock, source });
                    }
                },
                Err(e) if cfg!(windows) && e.raw_os_error() == Some(32) => return Ok(true),
                Err(source) => return Err(Error::Io { path: lock, source }),
            }
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            for e in std::fs::read_dir(dir).map_err(io(dir))? {
                let path = e.map_err(io(dir))?.path();
                let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
                if !(name.starts_with("MANIFEST-") || name.ends_with(".log")) {
                    continue;
                }
                match std::fs::OpenOptions::new().read(true).share_mode(SHARE_READ).open(&path) {
                    Ok(_) => {}
                    Err(e) if e.raw_os_error() == Some(32) => return Ok(true),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(source) => return Err(Error::Io { path, source }),
                }
            }
        }
        Ok(false)
    }

    /// Cubit's own log, once a write has made it.
    pub fn log_path(&self) -> Option<&Path> {
        self.log.as_ref().map(|(p, _)| p.as_path())
    }
}

fn table_path(dir: &Path, number: u64) -> PathBuf {
    let ldb = dir.join(format!("{number:06}.ldb"));
    if ldb.is_file() { ldb } else { dir.join(format!("{number:06}.sst")) }
}

fn internal_sequence(internal: &[u8]) -> u64 {
    let n = internal.len() - 8;
    u64::from_le_bytes(internal[n..].try_into().unwrap_or_default()) >> 8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc32c_is_castagnoli() {
        // RFC 3720's test vectors for CRC-32C.
        assert_eq!(crc32c(&[0u8; 32]), 0x8A91_36AA);
        assert_eq!(crc32c(&[0xFFu8; 32]), 0x62A8_AB43);
        assert_eq!(crc32c(b"123456789"), 0xE306_9283);
    }

    #[test]
    fn a_record_across_blocks_reads_back_whole() {
        let path = Path::new("test.log");
        let big: Vec<u8> = (0..100_000u32).map(|i| (i % 251) as u8).collect();
        let mut log = Vec::new();
        log_append(&mut log, 0, b"first");
        let at = log.len();
        log_append(&mut log, at, &big);
        let at = log.len();
        log_append(&mut log, at, b"last");
        let records = log_records(path, &log).unwrap();
        assert_eq!(records, vec![b"first".to_vec(), big, b"last".to_vec()]);
        // A flipped byte fails its checksum.
        log[10] ^= 1;
        assert!(log_records(path, &log).is_err());
    }

    /// A database as LevelDB leaves one: a manifest, and a log of two batches.
    fn new_db(dir: &Path) {
        let mut edit = Vec::new();
        put_varint(&mut edit, 1);
        put_varint(&mut edit, 26);
        edit.extend_from_slice(b"leveldb.BytewiseComparator");
        for (tag, v) in [(2, 3), (3, 4), (4, 0)] {
            put_varint(&mut edit, tag);
            put_varint(&mut edit, v);
        }
        let mut manifest = Vec::new();
        log_append(&mut manifest, 0, &edit);
        std::fs::write(dir.join("MANIFEST-000002"), manifest).unwrap();
        std::fs::write(dir.join("CURRENT"), "MANIFEST-000002\n").unwrap();
        let mut log = Vec::new();
        log_append(
            &mut log,
            0,
            &write_batch(
                1,
                &[Change::Put(b"a".to_vec(), b"1".to_vec()), Change::Put(b"b".to_vec(), b"2".to_vec())],
            ),
        );
        let at = log.len();
        log_append(
            &mut log,
            at,
            &write_batch(3, &[Change::Put(b"a".to_vec(), b"3".to_vec()), Change::Delete(b"b".to_vec())]),
        );
        std::fs::write(dir.join("000003.log"), log).unwrap();
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("cubit-leveldb-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_newest_change_wins_and_writes_go_to_a_log_of_our_own() {
        let dir = temp_dir("write");
        new_db(&dir);
        let mut db = Db::open(&dir).unwrap();
        assert_eq!(db.get(b"a").unwrap().as_deref(), Some(&b"3"[..]));
        assert!(!db.contains(b"b"), "a deletion hides the older value");
        db.write(&[Change::Put(b"c".to_vec(), b"4".to_vec()), Change::Delete(b"a".to_vec())]).unwrap();
        db.write(&[Change::Put(b"a".to_vec(), b"5".to_vec())]).unwrap();
        assert_eq!(
            db.log_path(),
            Some(dir.join("000004.log").as_path()),
            "numbered after every file, the game's log untouched"
        );
        drop(db);
        let db = Db::open(&dir).unwrap();
        assert_eq!(db.keys().collect::<Vec<_>>(), vec![&b"a"[..], &b"c"[..]]);
        assert_eq!(db.get(b"a").unwrap().as_deref(), Some(&b"5"[..]));
        assert_eq!(db.last_sequence, 7);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_database_knows_when_its_files_changed_since_it_was_read() {
        let dir = temp_dir("changed");
        new_db(&dir);
        let reader = Db::open(&dir).unwrap();
        assert!(!reader.changed());
        let mut writer = Db::open(&dir).unwrap();
        writer.lock().unwrap();
        assert!(!reader.changed(), "taking the lock changes nothing the database holds");
        writer.write(&[Change::Put(b"z".to_vec(), b"9".to_vec())]).unwrap();
        drop(writer);
        assert!(reader.changed(), "another's write: a new log");
        assert!(!reader.contains(b"z"));
        let again = Db::open(&dir).unwrap();
        assert!(!again.changed() && again.contains(b"z"));
        // The game appending to its log: same files, one longer.
        let log = dir.join("000003.log");
        assert!(log.is_file(), "new_db leaves the game's log as 000003.log");
        std::fs::OpenOptions::new().append(true).open(&log).unwrap().write_all(&[0]).unwrap();
        assert!(again.changed());
        drop((reader, again));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_held_lock_refuses_writing() {
        let dir = temp_dir("lock");
        new_db(&dir);
        let mut first = Db::open(&dir).unwrap();
        let mut second = Db::open(&dir).unwrap();
        first.lock().unwrap();
        assert!(matches!(second.write(&[Change::Delete(b"a".to_vec())]), Err(Error::InUse { .. })));
        drop(first);
        second.write(&[Change::Delete(b"a".to_vec())]).unwrap();
        drop(second);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Bedrock on Windows takes no lock but holds its manifest for writing, unshared, while the world is open.
    #[cfg(windows)]
    #[test]
    fn a_manifest_the_game_holds_refuses_writing() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = temp_dir("held-manifest");
        new_db(&dir);
        let mut db = Db::open(&dir).unwrap();
        // A reader, such as Cubit's own library, is not the game.
        let reader = std::fs::File::open(dir.join("MANIFEST-000002")).unwrap();
        assert!(!Db::in_use(&dir).unwrap());
        drop(reader);
        let game = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .share_mode(0)
            .open(dir.join("MANIFEST-000002"))
            .unwrap();
        assert!(Db::in_use(&dir).unwrap());
        assert!(matches!(db.write(&[Change::Delete(b"a".to_vec())]), Err(Error::InUse { .. })));
        drop(game);
        db.write(&[Change::Delete(b"a".to_vec())]).unwrap();
        drop(db);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_batch_round_trips() {
        let changes = vec![Change::Put(b"k".to_vec(), vec![1, 2, 3]), Change::Delete(b"gone".to_vec())];
        let batch = write_batch(42, &changes);
        assert_eq!(read_batch(Path::new("x"), &batch).unwrap(), (42, changes));
    }
}
