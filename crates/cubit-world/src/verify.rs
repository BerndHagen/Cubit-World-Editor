//! Proves that a world survives a read and write unchanged.
//!
//! For every chunk, the stored data is decompressed, parsed and written back,
//! and the result must equal the decompressed bytes exactly. Block chunks are
//! also decoded into blocks, biomes and height maps and encoded again from
//! that model alone, which must give the same bytes; entity chunks are
//! decoded. Every region is rebuilt from its stored chunks and read again.
//! Nothing is written to the world.
//!
//! Some findings are warnings rather than failures, because the game reads
//! the data the same way Cubit does and Cubit keeps the stored bytes
//! unchanged: data after a chunk's root tag, region files shorter than their
//! header, and chunks in formats the model does not decode, such as those
//! saved before 1.13.

use std::fmt;
use std::path::Path;
use std::time::{Duration, Instant};

use cubit_anvil::{ChunkIndex, Region, RegionBuilder, parse_region_name};
use cubit_chunk::{Chunk, ChunkError, Encode, EntityChunk};
use cubit_nbt::{Flavor, NamedTag};

use crate::{Error, Layout, RegionKind, Result, data_files, read_nbt_bytes, region_files};

/// Counts for one kind of file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tally {
    pub label: &'static str,
    pub files: usize,
    pub items: usize,
    /// Uncompressed NBT bytes checked.
    pub bytes: u64,
}

/// One warning or failure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    /// The file, relative to the world folder.
    pub file: String,
    /// The chunk in world chunk coordinates (block coordinates divided by
    /// 16), when the finding is about one chunk.
    pub chunk: Option<(i32, i32)>,
    pub message: String,
}

impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.chunk {
            Some((x, z)) => write!(f, "{} chunk {x}, {z}: {}", self.file, self.message),
            None => write!(f, "{}: {}", self.file, self.message),
        }
    }
}

/// The outcome of [`verify_world`].
#[derive(Clone, Debug, Default)]
pub struct VerifyReport {
    pub duration: Duration,
    /// Data files first, then block, entity and POI chunks.
    pub tallies: Vec<Tally>,
    /// Region files of zero bytes, which the game creates and reads as empty.
    pub empty_regions: usize,
    /// Findings the game tolerates and Cubit preserves.
    pub warnings: Vec<Finding>,
    /// Items that cannot be read or written back exactly.
    pub failures: Vec<Finding>,
    /// True when the progress callback stopped the check before every file was read.
    pub stopped: bool,
    /// Block and entity chunks the chunk model decoded and, for block chunks,
    /// encoded again byte for byte.
    pub decoded_chunks: usize,
}

impl VerifyReport {
    /// True when nothing failed.
    pub fn passed(&self) -> bool {
        self.failures.is_empty()
    }

    fn tally(&mut self, label: &'static str) -> &mut Tally {
        if let Some(i) = self.tallies.iter().position(|t| t.label == label) {
            return &mut self.tallies[i];
        }
        self.tallies.push(Tally { label, files: 0, items: 0, bytes: 0 });
        self.tallies.last_mut().expect("just pushed")
    }
}

/// How far a check has come, in files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VerifyProgress {
    pub done: usize,
    pub total: usize,
}

/// How one NBT document fared.
enum Outcome {
    Exact,
    /// The root tag round-trips exactly, but `trailing` bytes follow it.
    Trailing {
        trailing: usize,
    },
}

/// A document that read and wrote back exactly: the parsed document and its root tag's bytes.
struct RoundTrip<'a> {
    doc: NamedTag,
    root: &'a [u8],
    outcome: Outcome,
}

/// Checks every data file and chunk of the world. Reads only.
///
/// `progress` is called after each file. Returning `false` from it stops the
/// check; the report then covers the files checked so far.
pub fn verify_world(world: &Path, mut progress: impl FnMut(VerifyProgress) -> bool) -> Result<VerifyReport> {
    if !world.join("level.dat").is_file() {
        return Err(Error::NotAWorld { path: world.to_owned() });
    }
    let started = Instant::now();
    let mut report = VerifyReport::default();
    // A server world's Nether and End folders are checked with it.
    let (mut data, mut regions) = (Vec::new(), Vec::new());
    for folder in Layout::of(world)?.member_dirs() {
        data.extend(data_files(&folder)?);
        regions.extend(region_files(&folder)?);
    }
    let total = data.len() + regions.len();

    let mut steps =
        data.iter().map(|path| (None, path)).chain(regions.iter().map(|(kind, path)| (Some(*kind), path)));
    for done in 1..=total {
        let Some((kind, path)) = steps.next() else { break };
        match kind {
            None => verify_data_file(world, path, &mut report),
            Some(kind) => verify_region(world, kind, path, &mut report),
        }
        if !progress(VerifyProgress { done, total }) {
            report.stopped = done < total;
            break;
        }
    }
    report.duration = started.elapsed();
    Ok(report)
}

fn finding(file: &str, chunk: Option<(i32, i32)>, message: impl fmt::Display) -> Finding {
    Finding { file: file.to_owned(), chunk, message: message.to_string() }
}

/// Records the NBT round trip and returns the document when it was exact.
fn record<'a>(
    report: &mut VerifyReport,
    file: &str,
    chunk: Option<(i32, i32)>,
    result: Result<RoundTrip<'a>, String>,
) -> Option<RoundTrip<'a>> {
    match result {
        Ok(trip) => {
            if let Outcome::Trailing { trailing } = trip.outcome {
                report.warnings.push(finding(
                    file,
                    chunk,
                    format_args!("{trailing} bytes after the root tag"),
                ));
            }
            Some(trip)
        }
        Err(reason) => {
            report.failures.push(finding(file, chunk, reason));
            None
        }
    }
}

/// Decodes a block or entity chunk with the chunk model. A block chunk must
/// also encode again, from the model alone, to exactly its stored bytes.
fn check_model(
    report: &mut VerifyReport,
    kind: RegionKind,
    file: &str,
    chunk: Option<(i32, i32)>,
    trip: RoundTrip<'_>,
) {
    let version = trip.doc.tag.as_compound().map(|c| c.get_i64("DataVersion"));
    // One from before 1.13 is never written: it must read, its bytes kept as they are.
    let old = version.is_some_and(|v| v.is_none_or(|v| v < i64::from(cubit_chunk::FLATTENING)));
    let result = match kind {
        RegionKind::Blocks if old => {
            cubit_datafix::legacy::readable_chunk(trip.doc).map(|decoded| decoded.position())
        }
        RegionKind::Blocks => Chunk::from_nbt(trip.doc).and_then(|decoded| {
            let encoded = decoded.to_nbt(Encode::All)?;
            let bytes = cubit_nbt::to_vec(&encoded, Flavor::Java)
                .map_err(|e| ChunkError::Malformed { reason: format!("encoding failed: {e}") })?;
            match first_difference(&bytes, trip.root) {
                None => Ok(decoded.position()),
                Some(at) => Err(ChunkError::Malformed {
                    reason: format!(
                        "encodes differently from byte {at} ({} vs {} bytes)",
                        bytes.len(),
                        trip.root.len()
                    ),
                }),
            }
        }),
        RegionKind::Entities => EntityChunk::from_nbt(trip.doc).map(|decoded| decoded.position()),
        RegionKind::Poi => return,
    };
    match result {
        Ok(stored) => {
            report.decoded_chunks += 1;
            // The game moves such a chunk to its stored position or ignores it.
            if let Some(expected) = chunk.filter(|&expected| expected != stored) {
                report.warnings.push(finding(
                    file,
                    Some(expected),
                    format_args!("the chunk says it is at {}, {}", stored.0, stored.1),
                ));
            }
        }
        Err(ChunkError::Unsupported { reason }) => {
            report.warnings.push(finding(
                file,
                chunk,
                format_args!("kept as it is, its blocks not checked: {reason}"),
            ));
        }
        Err(e) => report.failures.push(finding(file, chunk, format_args!("chunk model: {e}"))),
    }
}

fn first_difference(a: &[u8], b: &[u8]) -> Option<usize> {
    if a == b {
        return None;
    }
    Some(a.iter().zip(b).position(|(x, y)| x != y).unwrap_or(a.len().min(b.len())))
}

fn verify_data_file(world: &Path, path: &Path, report: &mut VerifyReport) {
    let name = relative(world, path);
    match read_nbt_bytes(path) {
        Ok(bytes) => {
            let tally = report.tally("Data files");
            tally.files += 1;
            tally.items += 1;
            tally.bytes += bytes.len() as u64;
            record(report, &name, None, round_trip(&bytes));
        }
        Err(e) => report.failures.push(finding(&name, None, e)),
    }
}

/// World chunk coordinates of a chunk in the region at `region` coordinates.
#[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)] // Local coordinates are 0..32.
fn world_chunk(region: Option<(i32, i32)>, index: ChunkIndex) -> Option<(i32, i32)> {
    region.map(|(rx, rz)| (rx * 32 + index.x() as i32, rz * 32 + index.z() as i32))
}

fn verify_region(world: &Path, kind: RegionKind, path: &Path, report: &mut VerifyReport) {
    let name = relative(world, path);
    let coords = parse_region_name(path);
    let region = match Region::open(path) {
        Ok(region) => region,
        Err(e) => return report.failures.push(finding(&name, None, e)),
    };
    if region.stored_len() == 0 {
        report.empty_regions += 1;
    } else if region.header_truncated() {
        report.warnings.push(finding(
            &name,
            None,
            format_args!(
                "only {} of the 8192 header bytes exist; missing entries read as empty",
                region.stored_len()
            ),
        ));
    }

    let mut builder = RegionBuilder::new();
    let (mut bytes, mut count) = (0u64, 0usize);
    for index in region.chunks() {
        count += 1;
        let stored = match region.chunk(index) {
            Ok(Some(stored)) => stored,
            Ok(None) => continue,
            Err(e) => {
                report.failures.push(finding(&name, world_chunk(coords, index), e));
                continue;
            }
        };
        let chunk = world_chunk(coords, index);
        match stored.decompress() {
            Ok(raw) => {
                bytes += raw.len() as u64;
                if let Some(trip) = record(report, &name, chunk, round_trip(&raw)) {
                    check_model(report, kind, &name, chunk, trip);
                }
            }
            Err(e) => report.failures.push(finding(&name, chunk, e)),
        }
        builder.insert(index, stored.into_owned());
    }
    if let Err((index, reason)) = rebuild_matches(&region, &builder) {
        let chunk = index.and_then(|i| world_chunk(coords, i));
        report.failures.push(finding(&name, chunk, format_args!("rebuilding the region {reason}")));
    }
    let tally = report.tally(kind.label());
    tally.files += 1;
    tally.items += count;
    tally.bytes += bytes;
}

/// Parses and re-serialises NBT, requiring the root tag's bytes to come back identically.
fn round_trip(bytes: &[u8]) -> Result<RoundTrip<'_>, String> {
    let (doc, used) =
        cubit_nbt::from_slice_prefix(bytes, Flavor::Java).map_err(|e| format!("read failed: {e}"))?;
    let original = &bytes[..used];
    let written = cubit_nbt::to_vec(&doc, Flavor::Java).map_err(|e| format!("write failed: {e}"))?;
    if let Some(at) = first_difference(&written, original) {
        return Err(format!(
            "written bytes differ from the original at byte {at} ({} vs {} bytes)",
            written.len(),
            original.len()
        ));
    }
    let outcome = match bytes.len() - used {
        0 => Outcome::Exact,
        trailing => Outcome::Trailing { trailing },
    };
    Ok(RoundTrip { doc, root: original, outcome })
}

/// Rebuilds the region from its chunks and checks every chunk reads back
/// identically. An error names the chunk that differs, when it is one chunk.
fn rebuild_matches(original: &Region, builder: &RegionBuilder) -> Result<(), (Option<ChunkIndex>, String)> {
    let failed = |e: cubit_anvil::Error| (None, format!("failed: {e}"));
    let built = builder.build().map_err(failed)?;
    let rebuilt = Region::from_bytes(built.region).map_err(failed)?;
    for index in ChunkIndex::all() {
        let Ok(Some(before)) = original.chunk(index) else { continue };
        if before.external {
            continue; // External data is written to its own file and compared above.
        }
        let after = rebuilt.chunk(index).map_err(|e| (Some(index), format!("made it unreadable: {e}")))?;
        if after.as_ref() != Some(&before) {
            return Err((Some(index), "changed its stored bytes".to_owned()));
        }
    }
    Ok(())
}

fn relative(world: &Path, path: &Path) -> String {
    path.strip_prefix(world).unwrap_or(path).display().to_string()
}
