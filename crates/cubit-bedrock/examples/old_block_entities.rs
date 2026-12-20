//! Block entities as older Bedrock versions stored them, put into a world
//! for the game to load (`tools/gate/bedrock-old-items.mjs`).
//!
//!   old_block_entities write|read|compare|negative <world> <cx> <cz>
//!
//! `read` prints what the world has at each place, `compare` each that is
//! not what [`cubit_bedrock::old_block_entities::today`] makes of the old
//! one, `negative` of the one after it.

use cubit_bedrock::{ChunkKey, Dimension, SetBlock, World, old_block_entities, tag};
use cubit_leveldb::Change;
use cubit_nbt::{Compound, NamedTag, Tag, snbt};

/// The Java block that stands there, and the block entity of an older version.
const OLD: &[(&str, &str)] = &[
    ("oak_sign[rotation=0]", r#"{id:"Sign",Text1:"One",Text2:"Two",Text3:"",Text4:"Four"}"#),
    ("oak_sign[rotation=0]", r#"{id:"Sign",Text:"One\nTwo"}"#),
    (
        "oak_sign[rotation=0]",
        r#"{id:"Sign",Text:"Red",SignTextColor:-5231066,IgnoreLighting:1b,TextIgnoreLegacyBugResolved:1b,TextOwner:""}"#,
    ),
    ("oak_sign[rotation=0]", r#"{id:"Sign",Text:"Dark",IgnoreLighting:0b}"#),
    (
        "oak_sign[rotation=0]",
        r#"{id:"Sign",Text:"Dark",SignTextColor:-1,IgnoreLighting:0b,TextIgnoreLegacyBugResolved:1b}"#,
    ),
    ("zombie_head[rotation=12]", r#"{id:"Skull",SkullType:2b,Rot:12b}"#),
    ("zombie_head[rotation=4]", r#"{id:"Skull",SkullType:2b,Rot:4b}"#),
    ("skeleton_skull[rotation=4]", r#"{id:"Skull",SkullType:0b,Rotation:90.0f}"#),
    ("flower_pot", r#"{id:"FlowerPot",item:37s,mData:0}"#),
    ("flower_pot", r#"{id:"FlowerPot",PlantBlock:{name:"minecraft:red_flower",val:2s}}"#),
    (
        "flower_pot",
        r#"{id:"FlowerPot",PlantBlock:{name:"minecraft:sapling",states:{age_bit:0b,sapling_type:"birch"},version:17760256}}"#,
    ),
    ("spawner", r#"{id:"MobSpawner",EntityId:32,Delay:20s}"#),
    ("spawner", r#"{id:"MobSpawner",EntityIdentifier:"minecraft:villager",Delay:20s}"#),
    ("jukebox", r#"{id:"Jukebox",RecordItem:{id:500s,Damage:0s,Count:1b}}"#),
    ("red_bed[facing=north,part=foot]", r#"{id:"Bed",color:14b}"#),
    ("white_banner[rotation=0]", r#"{id:"Banner",Base:1,Patterns:[{Color:4,Pattern:"cs"}]}"#),
    ("chest[facing=north]", r#"{id:"Chest",Items:[{Slot:3b,id:35s,Damage:14s,Count:5b}]}"#),
];

/// Whether all of `ours` is in `game`; the game adds what it works out and its defaults.
fn within(ours: &Tag, game: &Tag) -> bool {
    match (ours, game) {
        (Tag::Compound(a), Tag::Compound(b)) => {
            a.iter().all(|(k, v)| b.get(k.as_str().unwrap_or_default()).is_some_and(|g| within(v, g)))
        }
        (Tag::List(a), Tag::List(b)) => {
            a.len() == b.len() && a.iter().zip(b.iter()).all(|(a, b)| within(a, b))
        }
        _ => ours == game,
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (cx, cz): (i32, i32) = (args[2].parse().expect("cx"), args[3].parse().expect("cz"));
    let place = |n: usize| {
        [
            cx * 16 + i32::try_from(n % 8).expect("small") * 2,
            101,
            cz * 16 + i32::try_from(n / 8).expect("small") * 2,
        ]
    };
    let entity = |n: usize| -> Compound {
        let Ok(Tag::Compound(mut c)) = snbt::parse(OLD[n].1) else { panic!("{}", OLD[n].1) };
        for (k, v) in ["x", "y", "z"].into_iter().zip(place(n)) {
            c.insert(k, Tag::Int(v));
        }
        c
    };
    let mut world = World::open(std::path::Path::new(&args[1])).expect("a Bedrock world");
    let d = Dimension::OVERWORLD;
    if args[0] == "write" {
        world.db.write(&cubit_bedrock::fresh::new_chunk(d, cx, cz, 1)).expect("written");
        let mut blocks = Vec::new();
        for (n, (block, _)) in OLD.iter().enumerate() {
            let [x, y, z] = place(n);
            let set = |at, state: &str| SetBlock {
                dimension: d,
                at,
                state: format!("minecraft:{state}").parse().expect("a state"),
            };
            blocks.push(set([x, y - 1, z], "stone"));
            blocks.push(set([x, y, z], block));
        }
        world.db.write(&world.set_blocks(&blocks).expect("blocks")).expect("written");
        let mut record = Vec::new();
        for n in 0..OLD.len() {
            cubit_nbt::write_into(
                &mut record,
                &NamedTag::new(Tag::Compound(entity(n))),
                cubit_nbt::Flavor::Bedrock,
            )
            .expect("it writes");
        }
        world
            .db
            .write(&[Change::Put(ChunkKey::new(d, cx, cz, tag::BLOCK_ENTITY).to_bytes(), record)])
            .expect("written");
        return;
    }
    let mut wrong = 0;
    let shift = usize::from(args[0] == "negative");
    for (n, (_, old)) in OLD.iter().enumerate() {
        let game = world.block_entity_at(d, place(n)).expect("it reads");
        let game = game.as_ref().and_then(|e| e.tag.as_compound()).cloned().unwrap_or_default();
        if args[0] == "read" {
            println!("{old}\n  {}", snbt::to_snbt(&Tag::Compound(game)));
            continue;
        }
        // The control compares with another's.
        let was = entity((n + shift) % OLD.len());
        let ours = old_block_entities::today(&was);
        for (k, v) in ours.iter() {
            if !game.get(k.as_str().unwrap_or_default()).is_some_and(|g| within(v, g)) {
                wrong += 1;
                println!(
                    "{}: {k} is {} and Cubit has {}",
                    old,
                    game.get(k.as_str().unwrap_or_default()).map_or_else(|| "nothing".into(), snbt::to_snbt),
                    snbt::to_snbt(v)
                );
            }
        }
    }
    println!("{} block entities, {wrong} differences", OLD.len());
}
