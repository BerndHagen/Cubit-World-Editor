//! `Data3D` records of the corpus's Bedrock worlds, as the game wrote them:
//! the facts the biome writer relies on (tools/corpus; skipped where the
//! corpus is not there).

use std::path::PathBuf;

use cubit_bedrock::world::{highest_sub_chunk, lowest_sub_chunk};
use cubit_bedrock::{Biomes, Data3d, Dimension, World};

fn corpus_worlds() -> Vec<PathBuf> {
    let corpus = std::env::var_os("CUBIT_CORPUS")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Cubit").join("corpus")));
    let Some(corpus) = corpus else { return Vec::new() };
    ["1.26.70", "game-1.26.70"]
        .iter()
        .map(|w| corpus.join("bedrock").join("worlds").join(w))
        .filter(|w| w.is_dir())
        .collect()
}

#[test]
fn every_sub_chunk_has_a_biome_storage_and_storages_encode_as_the_game_wrote_them() {
    let worlds = corpus_worlds();
    if worlds.is_empty() {
        eprintln!("no Bedrock worlds in the corpus; skipped");
        return;
    }
    for folder in worlds {
        let world = World::open(&folder).unwrap();
        let mut storages = 0;
        for dimension in [Dimension::OVERWORLD, Dimension::NETHER, Dimension::END] {
            let subs =
                usize::try_from(highest_sub_chunk(dimension) - lowest_sub_chunk(dimension) + 1).unwrap();
            for (cx, cz) in world.chunk_positions(dimension) {
                let Some(data) = world.data_3d(dimension, cx, cz).unwrap() else { continue };
                assert_eq!(
                    data.biomes.len(),
                    subs,
                    "chunk {cx} {cz} of {dimension:?} in {}",
                    folder.display()
                );
                // 'The same as below' only ends the record: the game crashes on a storage of its own after one.
                let first_same = data.biomes.iter().position(|b| *b == Biomes::SameAsBelow).unwrap_or(subs);
                assert!(
                    data.biomes[first_same..].iter().all(|b| *b == Biomes::SameAsBelow),
                    "chunk {cx} {cz}: a storage of its own above 'the same as below'"
                );
                for (sub, stored) in data.biomes.iter().enumerate() {
                    if *stored == Biomes::SameAsBelow {
                        continue;
                    }
                    // What the writer makes of the positions' numbers alone is what the game wrote.
                    let values = data.biome_values(sub).unwrap();
                    assert_eq!(&Biomes::of_values(&values), stored, "chunk {cx} {cz} sub-chunk {sub}");
                    storages += 1;
                }
                assert_eq!(Data3d::read(&data.write()).unwrap(), data);
            }
        }
        eprintln!("{}: {storages} biome storages", folder.display());
        assert!(storages > 0);
    }
}
