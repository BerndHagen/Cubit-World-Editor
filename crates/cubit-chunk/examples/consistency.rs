//! Checks decoded chunks against facts the game guarantees, which an exact
//! round trip alone cannot prove:
//!
//! - every column's `WORLD_SURFACE` height is one above its highest block
//!   that is not air, counted from the world's lowest block;
//! - every block entity stands on a block that is not air;
//! - in the overworld, the lowest block of every column is bedrock.
//!
//! Only fully generated chunks are checked: earlier stages have unfinished
//! height maps.
//!
//!   cargo run -p cubit-chunk --example consistency -- <world folder>

use std::path::Path;

use cubit_anvil::Region;
use cubit_chunk::{Chunk, Layout};

const AIR: [&str; 3] = ["minecraft:air", "minecraft:cave_air", "minecraft:void_air"];
/// Before 18w43a (data version 1901, the first 1.14 snapshot) the game's
/// height maps count only plain air as air: cave and void air are solid.
const AIR_BEFORE_1_14: [&str; 1] = ["minecraft:air"];
const FULL: [&str; 4] = ["full", "minecraft:full", "fullchunk", "postprocessed"];

#[derive(Default)]
struct Counts {
    chunks: usize,
    columns: usize,
    surface_mismatches: usize,
    block_entities: usize,
    floating_block_entities: usize,
    floor_columns: usize,
    floor_mismatches: usize,
    examples: Vec<String>,
}

impl Counts {
    fn example(&mut self, text: String) {
        if self.examples.len() < 8 {
            self.examples.push(text);
        }
    }
}

/// The lowest block y: 1.18 worlds store it as the chunk's yPos, earlier ones start at 0.
fn min_y(chunk: &Chunk) -> i32 {
    match chunk.layout() {
        Layout::Level => 0,
        Layout::Flat => match chunk.nbt().tag.as_compound().and_then(|c| c.get("yPos")) {
            Some(cubit_nbt::Tag::Int(y)) => y * 16,
            _ => chunk.sections().iter().map(|s| s.y).min().unwrap_or(0) * 16,
        },
    }
}

fn check(chunk: &Chunk, overworld: bool, counts: &mut Counts) {
    let (cx, cz) = chunk.position();
    let bottom = min_y(chunk);
    let top =
        chunk.sections().iter().filter(|s| s.blocks.is_some()).map(|s| s.y * 16 + 15).max().unwrap_or(bottom);
    counts.chunks += 1;
    let surface_air: &[&str] = if chunk.data_version() < 1901 { &AIR_BEFORE_1_14 } else { &AIR };
    if let Some(surface) = chunk.heightmap("WORLD_SURFACE") {
        for z in 0..16 {
            for x in 0..16 {
                let highest = (bottom..=top)
                    .rev()
                    .find(|&y| chunk.block(x, y, z).is_some_and(|b| !surface_air.contains(&b.name.as_str())));
                let expected = highest.map_or(0, |y| y - bottom + 1);
                let stored = i32::from(surface.values()[z * 16 + x]);
                counts.columns += 1;
                if stored != expected {
                    counts.surface_mismatches += 1;
                    let at =
                        |y: i32| chunk.block(x, y, z).map_or_else(|| "none".to_owned(), ToString::to_string);
                    counts.example(format!(
                        "chunk {cx}, {cz} ({}) column {x}, {z}: WORLD_SURFACE {stored}, blocks say {expected}; the surface block is {}, above it {}",
                        chunk.status().unwrap_or("?"),
                        at(bottom + stored - 1),
                        at(bottom + stored)
                    ));
                }
            }
        }
    }
    for entity in chunk.block_entities() {
        let Some([x, y, z]) = entity.position() else { continue };
        counts.block_entities += 1;
        let (lx, lz) = (usize::try_from(x - cx * 16).ok(), usize::try_from(z - cz * 16).ok());
        let block = lx.zip(lz).and_then(|(lx, lz)| chunk.block(lx, y, lz));
        if block.is_none_or(|b| AIR.contains(&b.name.as_str())) {
            counts.floating_block_entities += 1;
            counts.example(format!(
                "{} at {x} {y} {z} stands on {:?}",
                entity.id().unwrap_or("?"),
                block.map(|b| b.to_string())
            ));
        }
    }
    if overworld {
        for z in 0..16 {
            for x in 0..16 {
                counts.floor_columns += 1;
                if chunk.block(x, bottom, z).is_none_or(|b| b.name != "minecraft:bedrock") {
                    counts.floor_mismatches += 1;
                    counts.example(format!(
                        "chunk {cx}, {cz} column {x}, {z}: floor is {:?}",
                        chunk.block(x, bottom, z).map(|b| b.to_string())
                    ));
                }
            }
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let world = std::env::args().nth(1).ok_or("usage: consistency <world folder>")?;
    let mut counts = Counts::default();
    for (folder, overworld) in [("region", true), ("DIM-1/region", false), ("DIM1/region", false)] {
        let dir = Path::new(&world).join(folder);
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries {
            let path = entry?.path();
            if path.extension().is_none_or(|e| e != "mca") || std::fs::metadata(&path)?.len() == 0 {
                continue;
            }
            let region = Region::open(&path)?;
            for index in region.chunks() {
                let Some(stored) = region.chunk(index)? else { continue };
                let doc = cubit_nbt::from_slice_prefix(&stored.decompress()?, cubit_nbt::Flavor::Java)?.0;
                let chunk = Chunk::from_nbt(doc)?;
                if chunk.status().is_some_and(|s| FULL.contains(&s)) {
                    check(&chunk, overworld, &mut counts);
                }
            }
        }
    }
    println!(
        "{} full chunks: {} of {} columns disagree with WORLD_SURFACE; {} of {} block entities float; {} of {} overworld floors are not bedrock",
        counts.chunks,
        counts.surface_mismatches,
        counts.columns,
        counts.floating_block_entities,
        counts.block_entities,
        counts.floor_mismatches,
        counts.floor_columns
    );
    for example in &counts.examples {
        println!("  {example}");
    }
    Ok(())
}
