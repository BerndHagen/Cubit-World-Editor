//! `cubit`: command-line tools for Minecraft worlds.

use std::path::Path;
use std::process::ExitCode;

use cubit_chunk::BlockState;
use cubit_session::{BackupStore, Session};
use cubit_world::Dimension;
use cubit_world::edit::set_block;
use cubit_world::{Finding, VerifyReport, read_summary, verify_world};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const USAGE: &str = "\
Cubit, a world editor for Minecraft

Usage:
  cubit info <world-folder>     Show the world's name, version and size
  cubit verify [--all] <world-folder>
                                Check that every chunk and data file reads and
                                writes back byte for byte. Never changes the world.
                                Lists the first 25 findings of each kind, or all
                                of them with --all.
  cubit set-block <world-folder> <x> <y> <z> <block> [nether|end]
                                Set one block, such as stone or
                                oak_stairs[facing=east]. Backs the world up
                                first and refuses while the game has it open.
                                The game recalculates the chunk's light; height
                                maps are not updated yet.
  cubit recover <world-folder>  Finish or discard a change that was interrupted
  cubit backups <world-folder>  List the world's backups
  cubit restore <world-folder> <backup>
                                Put the world back to a backup. The current
                                state is backed up first.
  cubit help                    Show this text

Backups are kept in CUBIT_BACKUPS, by default %LOCALAPPDATA%\\Cubit\\backups on
Windows and ~/.local/share/cubit/backups elsewhere.";

const MAX_LISTED: usize = 25;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["info", world] => info(Path::new(world)),
        ["verify", world] => verify(Path::new(world), MAX_LISTED),
        ["verify", "--all", world] => verify(Path::new(world), usize::MAX),
        ["set-block", world, x, y, z, block, rest @ ..] if rest.len() <= 1 => {
            set_block_command(Path::new(world), [x, y, z], block, rest.first().copied())
        }
        ["recover", world] => recover(Path::new(world)),
        ["backups", world] => backups(Path::new(world)),
        ["restore", world, id] => restore(Path::new(world), id),
        [] | ["help" | "--help" | "-h"] => {
            println!("{USAGE}");
            Ok(true)
        }
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

fn info(world: &Path) -> Result<bool> {
    let s = read_summary(world)?;
    let unknown = || "unknown".to_owned();
    println!("Name          {}", s.name);
    println!("Version       {}", s.version.clone().unwrap_or_else(unknown));
    println!("DataVersion   {}", s.data_version.map_or_else(unknown, |v| v.to_string()));
    println!("Game mode     {}", s.game_mode.map_or_else(unknown, |m| m.label().to_owned()));
    println!("Seed          {}", s.seed.map_or_else(unknown, |v| v.to_string()));
    println!("Folder        {}", s.folder.display());
    println!("Size          {:.1} MB", s.size_bytes as f64 / 1_000_000.0);
    println!(
        "Regions       {} block ({} chunks), {} entity, {} POI",
        s.regions.block_files, s.regions.chunks, s.regions.entity_files, s.regions.poi_files
    );
    Ok(true)
}

fn verify(world: &Path, listed: usize) -> Result<bool> {
    let report = verify_world(world, |_| true)?;
    print_report(world, &report, listed);
    Ok(report.passed())
}

fn print_list(title: &str, items: &[Finding], listed: usize) {
    if items.is_empty() {
        return;
    }
    println!("{title} ({}):", items.len());
    for item in items.iter().take(listed) {
        println!("  {item}");
    }
    if items.len() > listed {
        println!("  ... and {} more (--all lists them)", items.len() - listed);
    }
    println!();
}

fn print_report(world: &Path, report: &VerifyReport, listed: usize) {
    println!("Verified {} in {:.2} s", world.display(), report.duration.as_secs_f64());
    println!();
    println!("{:<16}{:>8}{:>10}{:>14}", "", "Files", "Items", "NBT bytes");
    for t in &report.tallies {
        println!("{:<16}{:>8}{:>10}{:>14}", t.label, t.files, t.items, t.bytes);
    }
    if report.empty_regions > 0 {
        println!("{} region files are empty, as the game leaves them.", report.empty_regions);
    }
    println!("{} block and entity chunks decoded by the chunk model.", report.decoded_chunks);
    println!();
    print_list("Warnings", &report.warnings, listed);
    print_list("Failures", &report.failures, listed);
    if report.passed() {
        println!("Every item read and wrote back byte for byte.");
    } else {
        println!("Some items cannot be read or written back exactly.");
    }
}

fn set_block_command(world: &Path, xyz: [&str; 3], block: &str, dimension: Option<&str>) -> Result<bool> {
    let mut position = [0i32; 3];
    for (slot, text) in position.iter_mut().zip(xyz) {
        *slot = text.parse().map_err(|_| format!("{text} is not a whole number"))?;
    }
    let state: BlockState = block.parse()?;
    let dimension = match dimension {
        None | Some("overworld") => Dimension::Overworld,
        Some("nether") => Dimension::Nether,
        Some("end") => Dimension::End,
        Some(other) => return Err(format!("{other} is not overworld, nether or end").into()),
    };
    let mut session = Session::edit(world, BackupStore::new(BackupStore::default_location()))?;
    report_recovery(&session);
    let changes = set_block(world, dimension, position, &state)?;
    let [x, y, z] = position;
    if changes.is_empty() {
        println!("{x} {y} {z} is {state} already; nothing to write.");
        return Ok(true);
    }
    session.commit(&changes, &format!("Set {x} {y} {z} to {state}"))?;
    println!("Set {x} {y} {z} to {state}.");
    Ok(true)
}

fn report_recovery(session: &Session) {
    let r = session.recovery();
    if r.completed > 0 {
        println!("Finished {} change(s) that an earlier session had begun.", r.completed);
    }
    if r.discarded > 0 {
        println!("Discarded {} change(s) that never started writing.", r.discarded);
    }
}

fn recover(world: &Path) -> Result<bool> {
    let session = Session::edit(world, BackupStore::new(BackupStore::default_location()))?;
    report_recovery(&session);
    if session.recovery() == cubit_session::Recovery::default() {
        println!("Nothing to recover.");
    }
    Ok(true)
}

fn time_label(ms: u64) -> String {
    // Minutes since the epoch as UTC date and time, without a date library.
    let secs = ms / 1000;
    let (days, rest) = (secs / 86_400, secs % 86_400);
    let (mut year, mut day) = (1970u64, days);
    let leap = |y: u64| (y.is_multiple_of(4) && !y.is_multiple_of(100)) || y.is_multiple_of(400);
    while day >= if leap(year) { 366 } else { 365 } {
        day -= if leap(year) { 366 } else { 365 };
        year += 1;
    }
    let months = [31, if leap(year) { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let mut month = 0;
    while day >= months[month] {
        day -= months[month];
        month += 1;
    }
    format!("{year}-{:02}-{:02} {:02}:{:02} UTC", month + 1, day + 1, rest / 3600, rest % 3600 / 60)
}

fn backups(world: &Path) -> Result<bool> {
    let store = BackupStore::default_location();
    let snapshots = BackupStore::new(&store).snapshots(world)?;
    if snapshots.is_empty() {
        println!("No backups of {} in {}.", world.display(), store.display());
    }
    for s in &snapshots {
        println!(
            "{}  {}  {:>8.1} MB  {}",
            s.id,
            time_label(s.created),
            s.size() as f64 / 1_000_000.0,
            s.label
        );
    }
    Ok(true)
}

fn restore(world: &Path, id: &str) -> Result<bool> {
    let store = BackupStore::new(BackupStore::default_location());
    let snapshot = store
        .snapshots(world)?
        .into_iter()
        .find(|s| s.id == id)
        .ok_or_else(|| format!("{id} is not a backup of this world; cubit backups lists them"))?;
    let mut session = Session::edit(world, store)?;
    report_recovery(&session);
    let written = session.restore(&snapshot)?;
    println!("Restored \"{}\" ({} files changed).", snapshot.label, written.len());
    Ok(true)
}
