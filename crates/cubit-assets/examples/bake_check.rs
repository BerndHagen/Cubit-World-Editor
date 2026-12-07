//! Bakes every block state that occurs in the given worlds with the assets
//! of a client jar, and reports how each was drawn and any problems.
//! States stored by their id alone (26.3 and later) get their default
//! properties first, as the viewer does; `--raw` bakes them as stored.
//!
//!   cargo run -p cubit-assets --example bake_check -- [--raw] <jar> <world folder>...

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use cubit_anvil::Region;
use cubit_assets::{Assets, BlockKind};
use cubit_chunk::{BlockState, Chunk};

fn states_in(
    world: &Path,
    raw: bool,
    out: &mut BTreeSet<String>,
    states: &mut Vec<BlockState>,
) -> Result<(), Box<dyn std::error::Error>> {
    let version = cubit_world::data_version(world)?.ok_or("level.dat has no data version")?;
    for dimension in cubit_world::Dimension::ALL {
        let Ok(entries) = std::fs::read_dir(world.join(dimension.region_folder(version))) else { continue };
        for entry in entries {
            let path = entry?.path();
            if path.extension().is_none_or(|e| e != "mca") || std::fs::metadata(&path)?.len() == 0 {
                continue;
            }
            let region = Region::open(&path)?;
            for index in region.chunks() {
                let Some(stored) = region.chunk(index)? else { continue };
                let doc = cubit_nbt::from_slice_prefix(&stored.decompress()?, cubit_nbt::Flavor::Java)?.0;
                let Ok(chunk) = Chunk::from_nbt(doc) else { continue };
                for section in chunk.sections() {
                    for state in section.blocks.iter().flat_map(|b| b.palette()) {
                        let state = if raw {
                            state.clone()
                        } else {
                            cubit_registry::complete(state, chunk.data_version()).into_owned()
                        };
                        if out.insert(state.to_string()) {
                            states.push(state);
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let raw = args.iter().any(|a| a == "--raw");
    args.retain(|a| a != "--raw");
    let (jar, worlds) = args.split_first().ok_or("usage: bake_check <jar> <world folder>...")?;
    let started = std::time::Instant::now();
    let assets = Assets::open(Path::new(jar))?;
    let opened = started.elapsed();
    let (mut seen, mut states) = (BTreeSet::new(), Vec::new());
    for world in worlds {
        states_in(Path::new(world), raw, &mut seen, &mut states)?;
    }
    let baking = std::time::Instant::now();
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    let mut no_model: BTreeSet<String> = BTreeSet::new();
    let mut problems: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut quads = 0;
    for state in &states {
        let baked = assets.bake(state)?;
        *kinds.entry(format!("{:?}/{:?}", baked.kind, baked.layer)).or_default() += 1;
        if baked.kind == BlockKind::NoModel {
            no_model.insert(state.name.clone());
        }
        for p in &baked.problems {
            problems.entry(p.clone()).or_default().push(state.to_string());
        }
        quads += baked.parts.iter().filter_map(|g| g.first()).map(|a| a.quads.len()).sum::<usize>();
    }
    let textures = assets.texture_array();
    println!(
        "{} distinct block states; jar opened in {} ms, baked in {} ms; {} quads, {} textures of {} px",
        states.len(),
        opened.as_millis(),
        baking.elapsed().as_millis(),
        quads,
        textures.layers.len(),
        textures.size
    );
    for (kind, n) in &kinds {
        println!("  {kind}: {n}");
    }
    println!(
        "No model faces ({}): {}",
        no_model.len(),
        no_model.iter().cloned().collect::<Vec<_>>().join(", ")
    );
    println!("Problems: {}", problems.len());
    for (p, who) in problems.iter().take(30) {
        println!("  {p}  ({} states, e.g. {})", who.len(), who[0]);
    }
    Ok(())
}
