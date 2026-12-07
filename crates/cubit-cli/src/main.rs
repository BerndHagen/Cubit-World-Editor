//! `cubit`: command-line tools for Minecraft worlds.

use std::path::Path;
use std::process::ExitCode;

use cubit_world::{Finding, VerifyReport, read_summary, verify_world};

const USAGE: &str = "\
Cubit, a world editor for Minecraft

Usage:
  cubit info <world-folder>     Show the world's name, version and size
  cubit verify [--all] <world-folder>
                                Check that every chunk and data file reads and
                                writes back byte for byte. Never changes the world.
                                Lists the first 25 findings of each kind, or all
                                of them with --all.
  cubit help                    Show this text";

const MAX_LISTED: usize = 25;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["info", world] => info(Path::new(world)),
        ["verify", world] => verify(Path::new(world), MAX_LISTED),
        ["verify", "--all", world] => verify(Path::new(world), usize::MAX),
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

fn info(world: &Path) -> cubit_world::Result<bool> {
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

fn verify(world: &Path, listed: usize) -> cubit_world::Result<bool> {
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
