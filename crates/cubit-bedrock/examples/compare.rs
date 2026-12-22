//! Compares two Bedrock worlds as Cubit reads them, chunk by chunk of the
//! first: the judge of tools/gate/bedrock-old.mjs, whose second world is the
//! first as today's game upgraded and saved it.
//!
//!   compare <world> <other world>
//!
//! Every block from y 0 to 255 as its Java state, each column's biome at
//! y 64, the block entities by kind and place, and the entities by kind.
//! Prints how often each difference was found, the most first. Chunks whose
//! records are the same bytes in both are counted and not taken apart.

use std::collections::{BTreeMap, BTreeSet};

use cubit_bedrock::world::position_of;
use cubit_bedrock::{ChunkKey, Dimension, World};
use cubit_chunk::BlockState;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let open = |p: &str| World::open(std::path::Path::new(p)).expect("a Bedrock world");
    let (a, b) = (open(&args[0]), open(&args[1]));
    let mut touched: BTreeSet<(i32, i32, i32)> = BTreeSet::new();
    for (one, other) in [(&a, &b), (&b, &a)] {
        for key in one.db.keys() {
            if let Some(k) = ChunkKey::parse(key)
                && one.db.get(key).expect("a record") != other.db.get(key).expect("a record")
            {
                touched.insert((k.dimension.0, k.x, k.z));
            }
        }
    }
    let mut found: BTreeMap<String, (u64, String)> = BTreeMap::new();
    let mut differ = |what: String, at: String| found.entry(what).or_insert((0, at)).0 += 1;
    let (mut chunks, mut blocks, mut entities) = (0, 0u64, 0);
    let mut kinds: [BTreeMap<String, u32>; 2] = [BTreeMap::new(), BTreeMap::new()];
    for dimension in [Dimension::OVERWORLD, Dimension::NETHER, Dimension::END] {
        for (cx, cz) in a.chunk_positions(dimension) {
            if !touched.contains(&(dimension.0, cx, cz)) {
                (chunks, blocks) = (chunks + 1, blocks + 65536);
                continue;
            }
            let here = format!("chunk {cx},{cz}");
            let Some(sb) = b.java_sections(dimension, cx, cz).expect("sections") else {
                differ("chunk is gone".to_owned(), here);
                continue;
            };
            let sa = a.java_sections(dimension, cx, cz).expect("sections").expect("the chunk");
            chunks += 1;
            let air = BlockState::new("minecraft:air");
            for sy in 0..16 {
                let of = |s: &[cubit_bedrock::JavaSection]| s.iter().find(|s| s.y == sy).cloned();
                let (pa, pb) = (of(&sa), of(&sb));
                for i in 0..4096 {
                    let block = |s: &Option<cubit_bedrock::JavaSection>| {
                        s.as_ref()
                            .map_or_else(|| air.clone(), |s| s.palette[usize::from(s.indices[i])].clone())
                    };
                    blocks += 1;
                    let (x, y) = (block(&pa), block(&pb));
                    // The floor of the old world, under which the game adds land.
                    let floor = sy == 0
                        && i < 5 * 256
                        && x.name == "minecraft:bedrock"
                        && y.name == "minecraft:deepslate";
                    if x != y && !floor {
                        differ(format!("{x} where the game has {y}"), here.clone());
                    }
                }
            }
            for (x, z) in (0..256).map(|i| (i & 15, i >> 4)) {
                let at = [cx * 16 + x, 64, cz * 16 + z];
                let (x, y) =
                    (a.biome_at(dimension, at).expect("biomes"), b.biome_at(dimension, at).expect("biomes"));
                if x != y {
                    differ(format!("biome {x:?} where the game has {y:?}"), here.clone());
                }
            }
            for (n, w) in [&a, &b].into_iter().enumerate() {
                let held = w.block_entities(dimension, cx, cz).expect("block entities");
                for (e, _) in held.map(|b| b.entities).unwrap_or_default() {
                    let id = e.tag.as_compound().and_then(|c| c.get_str("id")).unwrap_or("?").to_owned();
                    *kinds[n].entry(format!("block entity {id} at {:?}", position_of(&e))).or_default() += 1;
                }
            }
        }
    }
    // The entities of the whole world, as they walk.
    for (n, w) in [&a, &b].into_iter().enumerate() {
        for e in w.actors().expect("entities").actors {
            // A villager of before 1.11 is another kind today; a zombie burns by day.
            match e.identifier().as_deref().unwrap_or("?") {
                "minecraft:zombie" => {}
                "minecraft:villager" => {
                    *kinds[n].entry("entity minecraft:villager_v2".into()).or_default() += 1
                }
                kind => *kinds[n].entry(format!("entity {kind}")).or_default() += 1,
            }
        }
    }
    entities += kinds[0].values().sum::<u32>();
    for (k, n) in &kinds[0] {
        if kinds[1].get(k) != Some(n) {
            differ(
                format!("{n} of {k} where the game has {}", kinds[1].get(k).unwrap_or(&0)),
                "the world".into(),
            );
        }
    }
    let mut ranked: Vec<_> = found.into_iter().collect();
    ranked.sort_by_key(|(_, (n, _))| std::cmp::Reverse(*n));
    let total: u64 = ranked.iter().map(|(_, (n, _))| n).sum();
    for (what, (n, at)) in ranked.iter().take(60) {
        println!("{n}\t{what}\t(first in {at})");
    }
    println!(
        "{chunks} chunks, {blocks} blocks, {entities} entities and block entities compared; {total} differences"
    );
}
