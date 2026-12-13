//! Bedrock chunks read as Java chunk documents, against the corpus's
//! Bedrock worlds (tools/corpus; skipped where the corpus is not there).

use std::path::PathBuf;

use cubit_bedrock::{BEDROCK_BLOCK_ENTITY, Dimension, World};
use cubit_chunk::{Chunk, Encode};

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
fn every_chunk_reads_as_a_java_document_with_the_same_blocks() {
    let worlds = corpus_worlds();
    if worlds.is_empty() {
        eprintln!("no Bedrock worlds in the corpus; skipped");
        return;
    }
    for folder in worlds {
        let world = World::open(&folder).unwrap();
        let mut chunks = 0;
        let mut block_entities = 0;
        for (cx, cz) in world.chunk_positions(Dimension::OVERWORLD) {
            let doc = world.java_chunk_document(Dimension::OVERWORLD, cx, cz).unwrap().unwrap();
            let chunk = Chunk::from_nbt(doc.clone()).unwrap_or_else(|e| panic!("chunk {cx} {cz}: {e}"));
            assert_eq!(chunk.position(), (cx, cz));
            assert_eq!(chunk.sections().len(), 24, "every section from y -64 to 319");
            // The form is the game's own: writing the model back gives the same document.
            assert_eq!(chunk.to_nbt(Encode::All).unwrap(), doc, "chunk {cx} {cz}");
            for section in world.java_sections(Dimension::OVERWORLD, cx, cz).unwrap().unwrap() {
                for i in 0..4096 {
                    let (x, z, y) = (i % 16, (i / 16) % 16, i / 256);
                    let want = &section.palette[usize::from(section.indices[(y * 16 + z) * 16 + x])];
                    let got = chunk.block(x, section.y * 16 + i32::try_from(y).unwrap(), z).unwrap();
                    // Stored as the game stores it: a default state by its id alone.
                    let v = cubit_bedrock::JAVA_DOCUMENT_VERSION;
                    assert_eq!(
                        cubit_registry::complete(got, v),
                        cubit_registry::complete(want, v),
                        "chunk {cx} {cz} section {} at {x} {y} {z}",
                        section.y
                    );
                }
            }
            for entity in chunk.block_entities() {
                assert_eq!(entity.id(), Some(BEDROCK_BLOCK_ENTITY));
                let bedrock = entity.nbt().get_compound("bedrock").unwrap();
                assert_eq!(
                    entity.position().map(|p| p.map(i64::from)),
                    Some([
                        bedrock.get_i64("x").unwrap(),
                        bedrock.get_i64("y").unwrap(),
                        bedrock.get_i64("z").unwrap()
                    ])
                );
                block_entities += 1;
            }
            chunks += 1;
        }
        eprintln!("{}: {chunks} chunks, {block_entities} block entities", folder.display());
        assert!(chunks > 0);
    }
}
