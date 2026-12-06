//! `cubit`: command-line tools for Minecraft worlds.

mod files;
mod verify;

use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "\
Cubit, a world editor for Minecraft

Usage:
  cubit info <world-folder>     Show the world's name, version and size
  cubit verify <world-folder>   Check that every chunk and data file reads and
                                writes back byte for byte. Never changes the world.
  cubit help                    Show this text";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["info", world] => files::info(&PathBuf::from(world)),
        ["verify", world] => verify::run(&PathBuf::from(world)),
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
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}
