//! Prints one chunk's status, its sections as stored (B: blocks, L: block
//! light, S: sky light), its block entities, and its height maps as
//! decoded: one line per map, the 256 column values in index order
//! (`z * 16 + x`).
//!
//!   cargo run -p cubit-chunk --example chunk_info -- <region.mca> <chunk x> <chunk z>

use cubit_anvil::{ChunkIndex, Region};
use cubit_chunk::Chunk;
use cubit_nbt::Flavor;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [file, cx, cz] = args.as_slice() else {
        return Err("usage: chunk_info <region.mca> <chunk x> <chunk z>".into());
    };
    let (cx, cz): (i32, i32) = (cx.parse()?, cz.parse()?);
    let region = Region::open(std::path::Path::new(file))?;
    let local = |v: i32| usize::try_from(v.rem_euclid(32)).unwrap_or(0);
    let index = ChunkIndex::new(local(cx), local(cz)).ok_or("bad chunk index")?;
    let stored = region.chunk(index)?.ok_or("no such chunk")?;
    let doc = cubit_nbt::from_slice_prefix(&stored.decompress()?, Flavor::Java)?.0;
    let chunk = Chunk::from_nbt(doc)?;
    println!("status {}", chunk.status().unwrap_or("-"));
    let root = chunk.nbt().tag.as_compound().ok_or("not a compound")?;
    let level = root.get_compound("Level").unwrap_or(root);
    let sections = level.get_list("Sections").or_else(|| level.get_list("sections"));
    let parts: Vec<String> = sections
        .map(|l| {
            l.iter()
                .filter_map(|s| s.as_compound())
                .map(|s| {
                    let y = s.get_i64("Y").unwrap_or(i64::MIN);
                    let has = |k: &str| s.contains_key(k);
                    let blocks = has("Palette") || has("block_states");
                    let flags: String = [(blocks, 'B'), (has("BlockLight"), 'L'), (has("SkyLight"), 'S')]
                        .iter()
                        .filter(|(on, _)| *on)
                        .map(|(_, c)| *c)
                        .collect();
                    format!("{y}:{flags}")
                })
                .collect()
        })
        .unwrap_or_default();
    println!("sections {}", parts.join(" "));
    let block_entities: Vec<String> = chunk
        .block_entities()
        .map(|b| {
            let [x, y, z] = b.position().unwrap_or([i32::MIN; 3]);
            format!("{}@{x},{y},{z}", b.id().unwrap_or("?"))
        })
        .collect();
    println!("block_entities {}", block_entities.join(" "));
    if chunk.heightmaps().is_empty() {
        println!("no height maps");
    }
    for map in chunk.heightmaps() {
        let values: Vec<String> = map.values().iter().map(u16::to_string).collect();
        println!("{} {}", map.name, values.join(" "));
    }
    Ok(())
}
