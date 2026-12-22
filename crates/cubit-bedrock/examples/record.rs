//! Shows the records of a Bedrock world that belong to no chunk, or changes
//! one, for looking at what the game keeps in them:
//!
//! `record <world>` lists their keys and sizes, `record <world> <key>` shows
//! one, `record <world> <key> <snbt file>` puts another in its place.

use std::path::Path;

use cubit_bedrock::key::ChunkKey;
use cubit_nbt::{Flavor, NamedTag};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut world = cubit_bedrock::World::open(Path::new(args.first().ok_or("which world?")?))?;
    match &args[1..] {
        [] => {
            for key in world.db.keys().filter(|k| ChunkKey::parse(k).is_none()) {
                let size = world.db.get(key)?.map_or(0, |v| v.len());
                println!("{size:>8}  {}", key.escape_ascii());
            }
        }
        [key] => {
            let bytes = world.db.get(key.as_bytes())?.ok_or("no such record")?;
            match cubit_nbt::from_slice_prefix(&bytes, Flavor::Bedrock) {
                Ok((doc, _)) => println!("{}", cubit_nbt::snbt::to_snbt(&doc.tag)),
                Err(_) => println!("{}", bytes.escape_ascii()),
            }
        }
        [key, file, ..] => {
            let tag = cubit_nbt::snbt::parse(std::fs::read_to_string(file)?.trim())?;
            let bytes = cubit_nbt::to_vec(&NamedTag::new(tag), Flavor::Bedrock)?;
            world.db.write(&[cubit_leveldb::Change::Put(key.clone().into_bytes(), bytes)])?;
        }
    }
    Ok(())
}
