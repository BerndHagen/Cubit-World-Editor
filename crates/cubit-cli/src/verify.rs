//! `cubit verify`: proves that a world survives a read and write unchanged.
//!
//! For every chunk, the stored data is decompressed, parsed and written back,
//! and the result must equal the decompressed bytes exactly. Every region is
//! also rebuilt from its stored chunks and read again. Nothing is written to
//! the world.
//!
//! Some problems are reported as warnings rather than failures, because the
//! game reads the data the same way Cubit does and Cubit keeps the stored
//! bytes unchanged: data after a chunk's root tag, and region files shorter
//! than their header.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Instant;

use cubit_anvil::{ChunkIndex, Region, RegionBuilder};
use cubit_nbt::Flavor;

use crate::files::{self, RegionKind};

const MAX_LISTED: usize = 25;

#[derive(Default)]
struct Tally {
    files: usize,
    items: usize,
    bytes: u64,
}

#[derive(Default)]
struct Report {
    tallies: BTreeMap<&'static str, Tally>,
    empty_regions: usize,
    warnings: Vec<String>,
    failures: Vec<String>,
}

/// How one NBT document fared.
enum Outcome {
    Exact,
    /// The root tag round-trips exactly, but `trailing` bytes follow it.
    Trailing {
        trailing: usize,
    },
}

pub fn run(world: &Path) -> Result<bool, String> {
    if !world.join("level.dat").is_file() {
        return Err(format!("{} has no level.dat; is it a Java world folder?", world.display()));
    }
    let started = Instant::now();
    let mut report = Report::default();

    for path in files::data_files(world)? {
        let name = relative(world, &path);
        let tally = report.tallies.entry("Data files").or_default();
        tally.files += 1;
        tally.items += 1;
        match files::read_nbt_bytes(&path) {
            Ok(bytes) => {
                tally.bytes += bytes.len() as u64;
                record(&mut report, &name, round_trip(&bytes));
            }
            Err(reason) => report.failures.push(reason),
        }
    }

    for (kind, path) in files::region_files(world)? {
        verify_region(world, kind, &path, &mut report);
    }

    print_report(world, &report, started.elapsed().as_secs_f64());
    Ok(report.failures.is_empty())
}

fn record(report: &mut Report, name: &str, outcome: Result<Outcome, String>) {
    match outcome {
        Ok(Outcome::Exact) => {}
        Ok(Outcome::Trailing { trailing }) => report.warnings.push(format!(
            "{name}: {trailing} bytes after the root tag; the game ignores them and Cubit keeps them unchanged"
        )),
        Err(reason) => report.failures.push(format!("{name}: {reason}")),
    }
}

fn verify_region(world: &Path, kind: RegionKind, path: &Path, report: &mut Report) {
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
    let tally = report.tallies.entry(kind.label()).or_default();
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

fn print_list(title: &str, items: &[String]) {
    if items.is_empty() {
        return;
    }
    println!("{title} ({}):", items.len());
    for item in items.iter().take(MAX_LISTED) {
        println!("  {item}");
    }
    if items.len() > MAX_LISTED {
        println!("  ... and {} more", items.len() - MAX_LISTED);
    }
    println!();
}

fn print_report(world: &Path, report: &Report, seconds: f64) {
    println!("Verified {} in {seconds:.2} s", world.display());
    println!();
    println!("{:<16}{:>8}{:>10}{:>14}", "", "Files", "Items", "NBT bytes");
    for (label, tally) in &report.tallies {
        println!("{label:<16}{:>8}{:>10}{:>14}", tally.files, tally.items, tally.bytes);
    }
    if report.empty_regions > 0 {
        println!("{} region files are empty, as the game leaves them.", report.empty_regions);
    }
    println!();
    print_list("Warnings", &report.warnings);
    print_list("Failures", &report.failures);
    if report.failures.is_empty() {
        println!("Every item read and wrote back byte for byte.");
    } else {
        println!("Some items cannot be read or written back exactly.");
    }
}

fn relative(world: &Path, path: &Path) -> String {
    path.strip_prefix(world).unwrap_or(path).display().to_string()
}
