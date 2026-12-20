//! Compares the light and height maps Cubit makes of a world of before 1.13
//! (`cubit_world::light`) with those the game stored, over every lit chunk
//! with all eight around it.
//!
//!   cargo run --release -p cubit-world --example light_check -- <world> [<most chunks>]
//!
//! Prints how many cells are the same and, by the block there and the one
//! beside it that decides, where they are not. A world's own light has
//! faults of its time, so a few are the game's.

use std::collections::{BTreeMap, HashMap};

use cubit_anvil::{ChunkIndex, Region};
use cubit_nbt::{Flavor, NamedTag, Tag};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let most: usize = args.get(1).and_then(|n| n.parse().ok()).unwrap_or(2000);
    let mut chunks: HashMap<(i32, i32), NamedTag> = HashMap::new();
    for path in cubit_anvil::region_paths(&std::path::Path::new(&args[0]).join("region")).expect("the world")
    {
        let (rx, rz) = cubit_anvil::parse_region_name(&path).expect("a region");
        let Ok(region) = Region::open(&path) else { continue };
        for index in region.chunks().collect::<Vec<ChunkIndex>>() {
            if chunks.len() >= most {
                break;
            }
            let Ok(Some(stored)) = region.chunk(index) else { continue };
            let doc = cubit_nbt::from_slice_prefix(&stored.decompress().expect("it unpacks"), Flavor::Java);
            let at = |v: usize| i32::try_from(v).unwrap_or(0);
            chunks.insert((rx * 32 + at(index.x()), rz * 32 + at(index.z())), doc.expect("NBT").0);
        }
    }
    let (mut whole, mut cells, mut same) = (0u64, [0u64; 3], [0u64; 3]);
    let mut wrong: BTreeMap<String, u64> = BTreeMap::new();
    for (&(cx, cz), doc) in &chunks {
        let level = |d: &NamedTag| d.tag.as_compound().and_then(|r| r.get_compound("Level")).cloned();
        let was = level(doc).expect("a Level");
        if was.get_i64("LightPopulated") == Some(0) || was.get_i64("TerrainPopulated") == Some(0) {
            continue;
        }
        let mut around = [[None; 3]; 3];
        for (z, row) in around.iter_mut().enumerate() {
            for (x, slot) in row.iter_mut().enumerate() {
                let at = |v: usize| i32::try_from(v).unwrap_or(0) - 1;
                *slot = chunks.get(&(cx + at(x), cz + at(z)));
            }
        }
        if around.iter().flatten().any(Option::is_none) {
            continue;
        }
        let mut made = doc.clone();
        cubit_world::light::relight(&mut made, &around, true);
        let now = level(&made).expect("a Level");
        whole += 1;
        if let (Some(Tag::IntArray(a)), Some(Tag::IntArray(b))) = (was.get("HeightMap"), now.get("HeightMap"))
        {
            for (a, b) in a.iter().zip(b) {
                cells[2] += 1;
                same[2] += u64::from(a == b);
                if a != b {
                    *wrong.entry("height map".to_owned()).or_default() += 1;
                }
            }
        }
        let (Some(a), Some(b)) = (was.get_list("Sections"), now.get_list("Sections")) else { continue };
        for (a, b) in a.items().iter().zip(b.items()) {
            let (Some(a), Some(b)) = (a.as_compound(), b.as_compound()) else { continue };
            let bytes = |c: &cubit_nbt::Compound, k: &str| match c.get(k) {
                Some(Tag::ByteArray(v)) => v.clone(),
                _ => Vec::new(),
            };
            let ids = bytes(a, "Blocks");
            for (n, key) in ["BlockLight", "SkyLight"].into_iter().enumerate() {
                let (was, now) = (bytes(a, key), bytes(b, key));
                if was.len() != 2048 {
                    continue;
                }
                for i in 0..4096 {
                    let half = |v: &[i8]| v[i >> 1].cast_unsigned() >> (4 * (i & 1)) & 15;
                    cells[n] += 1;
                    let (a, b) = (half(&was), half(&now));
                    if a == b {
                        same[n] += 1;
                    } else {
                        let way = if b > a { "brighter" } else { "darker" };
                        *wrong
                            .entry(format!("{key} {way} in block {}", ids[i].cast_unsigned()))
                            .or_default() += 1;
                    }
                }
            }
        }
    }
    let share = |n: usize| 100.0 * same[n] as f64 / cells[n].max(1) as f64;
    println!(
        "{whole} chunks; the same: block light {:.4}%, sky light {:.4}%, heights {:.4}%",
        share(0),
        share(1),
        share(2)
    );
    let mut ranked: Vec<_> = wrong.into_iter().collect();
    ranked.sort_by_key(|r| std::cmp::Reverse(r.1));
    for (what, n) in ranked.into_iter().take(40) {
        println!("{n}\t{what}");
    }
}
