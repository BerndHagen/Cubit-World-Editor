//! Proves that a world survives a read and write unchanged.
//!
//! For every chunk, the stored data is decompressed, parsed and written back,
//! and the result must equal the decompressed bytes exactly. Every region is
//! also rebuilt from its stored chunks and read again. Nothing is written to
//! the world.
//!
//! Some findings are warnings rather than failures, because the game reads
//! the data the same way Cubit does and Cubit keeps the stored bytes
//! unchanged: data after a chunk's root tag, and region files shorter than
//! their header.

use std::path::Path;
use std::time::{Duration, Instant};

use cubit_anvil::{ChunkIndex, Region, RegionBuilder};
use cubit_nbt::Flavor;

use crate::{Error, RegionKind, Result, data_files, read_nbt_bytes, region_files};

/// Counts for one kind of file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tally {
    pub label: &'static str,
    pub files: usize,
    pub items: usize,
    /// Uncompressed NBT bytes checked.
    pub bytes: u64,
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
    pub warnings: Vec<String>,
    /// Items that cannot be read or written back exactly.
    pub failures: Vec<String>,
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
    let data = data_files(world)?;
    let regions = region_files(world)?;
    let total = data.len() + regions.len();
    let mut done = 0;

    for path in &data {
        let name = relative(world, path);
        match read_nbt_bytes(path) {
            Ok(bytes) => {
                let tally = report.tally("Data files");
                tally.files += 1;
                tally.items += 1;
                tally.bytes += bytes.len() as u64;
                record(&mut report, &name, round_trip(&bytes));
            }
            Err(reason) => report.failures.push(reason.to_string()),
        }
        done += 1;
        if !progress(VerifyProgress { done, total }) {
            break;
        }
    }
    if done == data.len() {
        for (kind, path) in &regions {
            verify_region(world, *kind, path, &mut report);
            done += 1;
            if !progress(VerifyProgress { done, total }) {
                break;
            }
        }
    }
    report.duration = started.elapsed();
    Ok(report)
}

fn record(report: &mut VerifyReport, name: &str, outcome: Result<Outcome, String>) {
    match outcome {
        Ok(Outcome::Exact) => {}
        Ok(Outcome::Trailing { trailing }) => report.warnings.push(format!(
            "{name}: {trailing} bytes after the root tag; the game ignores them and Cubit keeps them unchanged"
        )),
        Err(reason) => report.failures.push(format!("{name}: {reason}")),
    }
}

fn verify_region(world: &Path, kind: RegionKind, path: &Path, report: &mut VerifyReport) {
    let name = relative(world, path);
    let region = match Region::open(path) {
        Ok(region) => region,
        Err(e) => return report.failures.push(format!("{name}: {e}")),
    };
    if region.stored_len() == 0 {
        report.empty_regions += 1;
    } else if region.header_truncated() {
        report.warnings.push(format!(
            "{name}: only {} of the 8192 header bytes exist; missing entries read as empty",
            region.stored_len()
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
                report.failures.push(format!("{name}: {e}"));
                continue;
            }
        };
        let label = format!("{name} chunk {index}");
        match stored.decompress() {
            Ok(raw) => {
                bytes += raw.len() as u64;
                record(report, &label, round_trip(&raw));
            }
            Err(e) => report.failures.push(format!("{label}: {e}")),
        }
        builder.insert(index, stored.into_owned());
    }
    if let Err(reason) = rebuild_matches(&region, &builder) {
        report.failures.push(format!("{name}: region rebuild {reason}"));
    }
    let tally = report.tally(kind.label());
    tally.files += 1;
    tally.items += count;
    tally.bytes += bytes;
}

/// Parses and re-serialises NBT, requiring the root tag's bytes to come back identically.
fn round_trip(bytes: &[u8]) -> Result<Outcome, String> {
    let (doc, used) =
        cubit_nbt::from_slice_prefix(bytes, Flavor::Java).map_err(|e| format!("read failed: {e}"))?;
    let original = &bytes[..used];
    let written = cubit_nbt::to_vec(&doc, Flavor::Java).map_err(|e| format!("write failed: {e}"))?;
    if written != original {
        let at = written
            .iter()
            .zip(original)
            .position(|(a, b)| a != b)
            .unwrap_or(written.len().min(original.len()));
        return Err(format!(
            "written bytes differ from the original at byte {at} ({} vs {} bytes)",
            written.len(),
            original.len()
        ));
    }
    Ok(match bytes.len() - used {
        0 => Outcome::Exact,
        trailing => Outcome::Trailing { trailing },
    })
}

/// Rebuilds the region from its chunks and checks every chunk reads back identically.
fn rebuild_matches(original: &Region, builder: &RegionBuilder) -> Result<(), String> {
    let built = builder.build().map_err(|e| e.to_string())?;
    let rebuilt = Region::from_bytes(built.region).map_err(|e| e.to_string())?;
    for index in ChunkIndex::all() {
        let Ok(Some(before)) = original.chunk(index) else { continue };
        if before.external {
            continue; // External data is written to its own file and compared above.
        }
        let after = rebuilt.chunk(index).map_err(|e| e.to_string())?;
        if after.as_ref() != Some(&before) {
            return Err(format!("changed chunk {index}"));
        }
    }
    Ok(())
}

fn relative(world: &Path, path: &Path) -> String {
    path.strip_prefix(world).unwrap_or(path).display().to_string()
}
