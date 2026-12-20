//! Writes a world of before 1.2.13's servers in a form older still, which no
//! server there is to download makes: for tools/gate/bedrock-old.mjs.
//!
//!   older_form <world> numbers|terrain
//!
//! The world is one whose states are names and metadata (1.6 to 1.12).
//! `numbers` gives each sub-chunk its form of before 1.2.13, a byte for each
//! block and its metadata (version 0); `terrain` each chunk the one record
//! of before 1.0, 128 high, with its heights and biomes. Blocks of a number
//! above 255, which those versions did not have, become stone.

use std::collections::HashMap;

use cubit_bedrock::{ChunkKey, Dimension, World, storage, tag, upgrade};
use cubit_leveldb::Change;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut world = World::open(std::path::Path::new(&args[0])).expect("a Bedrock world");
    let terrain = args[1] == "terrain";
    let numbers: HashMap<&str, u8> =
        (0..=255).rev().filter_map(|id| Some((upgrade::by_number(id)?, id))).collect();
    let mut changes = Vec::new();
    for (cx, cz) in world.chunk_positions(Dimension::OVERWORLD) {
        let key = |t| ChunkKey::new(Dimension::OVERWORLD, cx, cz, t).to_bytes();
        let mut whole = vec![0u8; 83200];
        for sy in 0..16i8 {
            let Some(sub) = world.sub_chunk(Dimension::OVERWORLD, cx, cz, sy).expect("it reads") else {
                continue;
            };
            let (mut ids, mut data) = (vec![0u8; 4096], vec![0u8; 2048]);
            for i in 0..storage::VOLUME {
                let state = sub.layers[0].palette[usize::from(sub.layers[0].indices[i])]
                    .tag
                    .as_compound()
                    .expect("a state");
                let id = numbers.get(state.get_str("name").expect("a name")).copied();
                ids[i] = id.unwrap_or(1);
                let meta = if id.is_some() { state.get_i64("val").expect("a metadata value") } else { 0 };
                data[i / 2] |= u8::try_from(meta & 15).expect("four bits") << (4 * (i & 1));
            }
            let at = ChunkKey::sub_chunk(Dimension::OVERWORLD, cx, cz, sy).to_bytes();
            if !terrain {
                changes.push(Change::Put(at, [&[0][..], &ids, &data].concat()));
                continue;
            }
            changes.push(Change::Delete(at));
            if sy < 8 {
                for column in 0..256 {
                    let (from, to) = (column * 16, column * 128 + usize::try_from(sy).expect("0 to 7") * 16);
                    whole[to..to + 16].copy_from_slice(&ids[from..from + 16]);
                    whole[32768 + to / 2..32768 + to / 2 + 8].copy_from_slice(&data[from / 2..from / 2 + 8]);
                }
            }
        }
        if terrain {
            let d = world.data_2d(Dimension::OVERWORLD, cx, cz).expect("it reads").expect("heights");
            for i in 0..256 {
                whole[81920 + i] = u8::try_from(d.heights[i].clamp(0, 127)).expect("below 128");
                whole[82176 + i * 4] = d.biomes[i];
            }
            changes.push(Change::Put(key(tag::LEGACY_TERRAIN), whole));
            changes.push(Change::Delete(key(tag::DATA_2D)));
            changes.push(Change::Put(key(tag::LEGACY_VERSION), vec![2]));
        } else {
            // 1.0's number; 1.2.13 counted on.
            changes.push(Change::Put(key(tag::LEGACY_VERSION), vec![4]));
        }
    }
    world.db.write(&changes).expect("written");
    println!("{} changes", changes.len());
}
