//! Compares every chunk of a world 1.12 saved, as Cubit reads it
//! (`cubit_datafix::legacy::readable_chunk`), with the same chunk after the
//! game's own upgrade: a copy of the world the 1.13.2 server opened with
//! `--forceUpgrade`. Each block, each block entity (by its place, its tags
//! but the ones the game adds on saving) and each entity (by its UUID, its
//! kind and place) must be the same, and the biomes too. A chunk 1.12 had
//! not lit is kept by the game as "empty", to make anew: it is counted and
//! left out, as Cubit shows what 1.12 kept there.
//!
//! With `--shift`, each chunk of the first world is compared with the chunk
//! east of it in the second: the check must find differences (its negative
//! control).
//!
//!   cargo run --release -p cubit-world --example flatten_check -- <world 1.12> <upgraded copy> [--shift]
//!
//! Prints one line per kind of difference with how often, then a summary;
//! exits 1 when anything differs.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use cubit_anvil::{ChunkIndex, Region};
use cubit_chunk::Chunk;
use cubit_nbt::{Compound, Flavor, Tag};

fn chunks(world: &Path) -> BTreeMap<(i32, i32), cubit_nbt::NamedTag> {
    let mut out = BTreeMap::new();
    let dir = world.join("region");
    for entry in std::fs::read_dir(&dir).expect("the region folder") {
        let path = entry.expect("an entry").path();
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_owned();
        let parts: Vec<&str> = name.split('.').collect();
        let [_, rx, rz, "mca"] = parts.as_slice() else { continue };
        let (rx, rz): (i32, i32) = (rx.parse().expect("x"), rz.parse().expect("z"));
        let region = Region::open(&path).expect("a region file");
        let indices: Vec<ChunkIndex> = region.chunks().collect();
        for index in indices {
            let Some(stored) = region.chunk(index).expect("the chunk") else { continue };
            let doc = cubit_nbt::from_slice_prefix(&stored.decompress().expect("it unpacks"), Flavor::Java)
                .expect("NBT")
                .0;
            let (x, z) = (i32::try_from(index.x()).unwrap_or(0), i32::try_from(index.z()).unwrap_or(0));
            out.insert((rx * 32 + x, rz * 32 + z), doc);
        }
    }
    out
}

/// A block entity's tags as text, keys in order (the game reads them in any), without
/// `keepPacked`, which the game adds on saving.
fn block_entity_text(c: &Compound) -> String {
    let mut c = c.clone();
    c.remove("keepPacked");
    cubit_nbt::snbt::to_snbt(&sorted(&Tag::Compound(c)))
}

/// The tag with every compound's keys in order.
fn sorted(tag: &Tag) -> Tag {
    match tag {
        Tag::Compound(c) => {
            let mut keys: Vec<_> = c.iter().collect();
            keys.sort_by_key(|(k, _)| k.to_string());
            let mut out = Compound::new();
            for (k, v) in keys {
                out.insert(k.clone(), sorted(v));
            }
            Tag::Compound(out)
        }
        Tag::List(l) => Tag::List(
            cubit_nbt::List::from_items(l.items().iter().map(sorted).collect()).unwrap_or_else(|_| l.clone()),
        ),
        other => other.clone(),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let shift = args.iter().any(|a| a == "--shift");
    let paths: Vec<&String> = args.iter().filter(|a| !a.starts_with("--")).collect();
    let [old, new] = paths.as_slice() else {
        eprintln!("usage: flatten_check <world 1.12> <upgraded copy> [--shift]");
        std::process::exit(2);
    };
    let (old, new) = (chunks(Path::new(old)), chunks(Path::new(new)));
    let mut differences: BTreeMap<String, u64> = BTreeMap::new();
    let mut differ = |what: String| *differences.entry(what).or_default() += 1;
    let (mut compared, mut blocks, mut remade) = (0u64, 0u64, 0u64);
    for (&(cx, cz), doc) in &old {
        let theirs_at = if shift { (cx + 1, cz) } else { (cx, cz) };
        let Some(theirs) = new.get(&theirs_at) else {
            differ("a chunk the upgrade does not have".to_owned());
            continue;
        };
        let ours = match cubit_datafix::legacy::readable_chunk(doc.clone()) {
            Ok(c) => c,
            Err(e) => {
                differ(format!("Cubit cannot read it: {e}"));
                continue;
            }
        };
        let theirs = Chunk::from_nbt(theirs.clone()).expect("the upgraded chunk reads");
        // A chunk 1.12 had not lit the game keeps as "empty", to make anew: Cubit shows what 1.12 kept.
        if theirs.status() == Some("empty") {
            remade += 1;
            continue;
        }
        compared += 1;
        let top =
            |c: &Chunk| c.sections().iter().filter(|s| s.blocks.is_some()).map(|s| s.y).max().unwrap_or(-1);
        let air = cubit_chunk::BlockState::new("minecraft:air");
        for y in 0..(top(&ours).max(top(&theirs)) + 1) * 16 {
            for z in 0..16 {
                for x in 0..16 {
                    let a = ours.block(x, y, z).unwrap_or(&air);
                    let b = theirs.block(x, y, z).unwrap_or(&air);
                    blocks += 1;
                    if a != b {
                        differ(format!("block {a} where the game has {b}"));
                    }
                }
            }
        }
        let by_place = |c: &Chunk| -> HashMap<[i32; 3], String> {
            c.block_entities().filter_map(|b| Some((b.position()?, block_entity_text(b.nbt())))).collect()
        };
        let (mine, game) = (by_place(&ours), by_place(&theirs));
        for (p, text) in &game {
            match mine.get(p) {
                None => differ(format!("no block entity where the game has {}", short(text))),
                Some(m) if m != text => {
                    differ(format!("block entity {} where the game has {}", short(m), short(text)))
                }
                Some(_) => {}
            }
        }
        for (p, text) in &mine {
            if !game.contains_key(p) {
                differ(format!("a block entity the game does not have: {}", short(text)));
            }
        }
        let entities = |c: &Chunk| -> BTreeMap<(i64, i64), String> {
            c.entities()
                .map(|e| {
                    let n = e.nbt();
                    let key = (n.get_i64("UUIDMost").unwrap_or(0), n.get_i64("UUIDLeast").unwrap_or(0));
                    let at = e.position().map(|p| p.map(|v| (v * 100.0).round() / 100.0));
                    (key, format!("{} at {at:?}", e.id().unwrap_or("?")))
                })
                .collect()
        };
        let (mine, game) = (entities(&ours), entities(&theirs));
        if mine != game {
            differ(format!(
                "entities {:?} where the game has {:?}",
                mine.values().collect::<Vec<_>>(),
                game.values().collect::<Vec<_>>()
            ));
        }
        let biomes = |c: &Chunk| c.legacy_biomes().map(<[i32]>::to_vec);
        if biomes(&ours) != biomes(&theirs) {
            differ("biomes differ".to_owned());
        }
    }
    let total: u64 = differences.values().sum();
    let mut ranked: Vec<(&String, &u64)> = differences.iter().collect();
    ranked.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
    for (what, n) in ranked.into_iter().take(40) {
        println!("{n}\t{what}");
    }
    println!("{remade} chunks the game makes anew left out");
    println!("{compared} chunks, {blocks} blocks compared; {total} differences");
    std::process::exit(i32::from(total > 0));
}

fn short(text: &str) -> String {
    let most = if std::env::var_os("FLATTEN_FULL").is_some() { usize::MAX } else { 160 };
    if text.len() > most { format!("{}...", &text[..most]) } else { text.to_owned() }
}
