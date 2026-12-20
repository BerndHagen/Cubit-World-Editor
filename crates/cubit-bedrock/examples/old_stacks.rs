//! Item stacks as older Bedrock versions stored them, put into barrels for
//! the game to load, and compared with what it makes of them
//! (`tools/gate/bedrock-old-items.mjs`).
//!
//!   old_stacks write <world> names|numbers <cx> <cz>
//!   old_stacks read  <world> names|numbers <cx> <cz> [shifted]
//!
//! Every item known by a number before 1.16, in each kind its `Damage` told,
//! else new and with a `Damage` of 7, by its name as from 1.6 on, or by its
//! number as before. `write` fills barrels in a
//! chunk of its own; `read` prints each stack of which the game has
//! something else than [`cubit_bedrock::old_items::stack`]. `shifted`
//! compares each with the stack after it, as a control.

use cubit_bedrock::{ChunkKey, Dimension, SetBlock, World, old_items, tag};
use cubit_leveldb::Change;
use cubit_nbt::{Compound, List, NamedTag, Tag};

fn stacks(numbers: bool) -> Vec<Compound> {
    let mut out = Vec::new();
    for name in old_items::every_name() {
        // Blocks that were never in an inventory: their own items, or what another item places.
        let block_only = name.starts_with("minecraft:item.")
            || name.ends_with("_wall_fan")
            || name.contains("coral_fan_hang")
            || name.contains("double_wooden_slab")
            || [
                "air",
                "end_rod",
                "structure_void",
                "tripwire",
                "trip_wire",
                "brewingstandblock",
                "wooden_door_block",
            ]
            .contains(&name.trim_start_matches("minecraft:"));
        if block_only {
            continue;
        }
        let kinds = old_items::kinds_of(name);
        // Only what wears has a `Damage` without a kind.
        let wears = cubit_registry::bedrock::item(&old_items::identity(name, 0, None).0, 0)
            .is_some_and(|i| i.max_damage > 0);
        let kinds = match (kinds.is_empty(), wears) {
            (false, _) => kinds,
            (true, true) => vec![0, 7],
            (true, false) => vec![0],
        };
        for damage in kinds {
            let mut c = Compound::new();
            if numbers {
                let Some(id) = (-2000..2000).find(|id| old_items::by_number(*id) == Some(name)) else {
                    continue;
                };
                c.insert("id", Tag::Short(i16::try_from(id).expect("small")));
            } else {
                c.insert("Name", Tag::String(name.into()));
            }
            c.insert("Damage", Tag::Short(i16::try_from(damage).expect("small")));
            c.insert("Count", Tag::Byte(1));
            out.push(c);
        }
    }
    out
}

/// What tells one stack from another: its name, its kind and its wear.
fn told(c: &Compound) -> String {
    let wear = c.get_compound("tag").and_then(|t| t.get_i64("Damage")).unwrap_or(0);
    let name = c.get_str("Name").unwrap_or("nothing");
    format!("{name} {} wear {wear}", c.get_i64("Damage").unwrap_or(0))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (cx, cz): (i32, i32) = (args[3].parse().expect("cx"), args[4].parse().expect("cz"));
    let all = stacks(args[2] == "numbers");
    let place = |barrel: usize| {
        let n = i32::try_from(barrel).expect("few barrels");
        [cx * 16 + n % 16, n / 256, cz * 16 + n / 16 % 16]
    };
    let mut world = World::open(std::path::Path::new(&args[1])).expect("a Bedrock world");
    if args[0] == "write" {
        world.db.write(&cubit_bedrock::fresh::new_chunk(Dimension::OVERWORLD, cx, cz, 1)).expect("written");
        let count = all.len().div_ceil(27);
        let blocks: Vec<SetBlock> = (0..count)
            .map(|n| SetBlock {
                dimension: Dimension::OVERWORLD,
                at: place(n),
                state: "minecraft:barrel".parse().expect("a state"),
            })
            .collect();
        world.db.write(&world.set_blocks(&blocks).expect("blocks")).expect("written");
        let mut record = Vec::new();
        for (n, group) in all.chunks(27).enumerate() {
            let items = group.iter().enumerate().map(|(slot, c)| {
                let mut c = c.clone();
                c.insert("Slot", Tag::Byte(i8::try_from(slot).expect("27")));
                Tag::Compound(c)
            });
            let mut e = Compound::new();
            e.insert("id", Tag::String("Barrel".into()));
            e.insert("Items", Tag::List(List::from_items(items.collect()).expect("compounds")));
            for (k, v) in ["x", "y", "z"].into_iter().zip(place(n)) {
                e.insert(k, Tag::Int(v));
            }
            cubit_nbt::write_into(&mut record, &NamedTag::new(Tag::Compound(e)), cubit_nbt::Flavor::Bedrock)
                .expect("it writes");
        }
        let key = ChunkKey::new(Dimension::OVERWORLD, cx, cz, tag::BLOCK_ENTITY).to_bytes();
        world.db.write(&[Change::Put(key, record)]).expect("written");
        println!("{} stacks in {count} barrels", all.len());
        return;
    }
    let shifted = args.get(5).is_some_and(|a| a == "shifted");
    let (mut same, mut gone) = (0, 0);
    for (n, group) in all.chunks(27).enumerate() {
        let e = world.block_entity_at(Dimension::OVERWORLD, place(n)).expect("it reads").expect("the barrel");
        let items = e.tag.as_compound().and_then(|c| c.get_list("Items")).cloned();
        let slots: Vec<&Compound> = items.iter().flat_map(List::iter).filter_map(Tag::as_compound).collect();
        for (slot, was) in group.iter().enumerate() {
            let game = slots.iter().find(|s| s.get_i64("Slot") == i64::try_from(slot).ok());
            let other = &group[if shifted { (slot + 1) % group.len() } else { slot }];
            let ours = told(&old_items::stack(other));
            match game {
                // Items of Education Edition and those the game has dropped.
                None => gone += 1,
                Some(g) if told(g) == ours => same += 1,
                Some(g) => println!(
                    "{} is {} and Cubit makes it {ours}",
                    cubit_nbt::snbt::to_snbt(&Tag::Compound(was.clone())),
                    told(g)
                ),
            }
        }
    }
    println!("{same} of {} stacks as the game has them, {gone} it does not have", all.len());
}
