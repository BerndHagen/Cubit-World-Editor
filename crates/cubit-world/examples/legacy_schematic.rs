//! Cuts a box out of a world saved before 1.13 into an MCEdit schematic, as
//! WorldEdit 6 wrote one: the chunks' own numeric ids, metadata, block
//! entities and entities, byte for byte, with WEOrigin at the box's lowest
//! corner and entities where they stand in the world. `tools/gate/legacy.mjs`
//! uses it to give Cubit's schematic reader data the game made itself.
//!
//!   cargo run --release -p cubit-world --example legacy_schematic -- <world> <x1> <y1> <z1> <x2> <y2> <z2> <out.schematic>
// A test tool: positions are chunk-local (0 to 4095) or world blocks, well inside i32.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::needless_range_loop
)]

use std::io::Write;
use std::path::Path;

use cubit_anvil::{ChunkIndex, Region};
use cubit_nbt::{Compound, Flavor, List, NamedTag, Tag, TagKind};
use flate2::Compression;
use flate2::write::GzEncoder;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [world, x1, y1, z1, x2, y2, z2, out] = args.as_slice() else {
        eprintln!("usage: legacy_schematic <world> <x1> <y1> <z1> <x2> <y2> <z2> <out.schematic>");
        std::process::exit(2);
    };
    let n = |s: &String| s.parse::<i32>().expect("a whole number");
    let (lo, hi) = ([n(x1), n(y1), n(z1)], [n(x2), n(y2), n(z2)]);
    let lo2 = [0, 1, 2].map(|i| lo[i].min(hi[i]));
    let hi2 = [0, 1, 2].map(|i| lo[i].max(hi[i]));
    let size = [0, 1, 2].map(|i| usize::try_from(hi2[i] - lo2[i] + 1).expect("a box"));
    let volume = size[0] * size[1] * size[2];
    let (mut blocks, mut data, mut add) =
        (vec![0i8; volume], vec![0i8; volume], vec![0i8; volume.div_ceil(2)]);
    let (mut tiles, mut entities) = (Vec::new(), Vec::new());
    let inside = |p: [i32; 3]| (0..3).all(|i| lo2[i] <= p[i] && p[i] <= hi2[i]);
    for cx in lo2[0].div_euclid(16)..=hi2[0].div_euclid(16) {
        for cz in lo2[2].div_euclid(16)..=hi2[2].div_euclid(16) {
            let file = Path::new(world).join("region").join(format!(
                "r.{}.{}.mca",
                cx.div_euclid(32),
                cz.div_euclid(32)
            ));
            let region = Region::open(&file).expect("the region file");
            let index =
                ChunkIndex::new(cx.rem_euclid(32) as usize, cz.rem_euclid(32) as usize).expect("an index");
            let stored = region.chunk(index).expect("the chunk").expect("a saved chunk");
            let doc =
                cubit_nbt::from_slice(&stored.decompress().expect("it unpacks"), Flavor::Java).expect("NBT");
            let level =
                doc.tag.as_compound().and_then(|c| c.get_compound("Level")).expect("a 1.12 chunk").clone();
            for section in level.get_list("Sections").map(List::items).unwrap_or_default() {
                let Some(s) = section.as_compound() else { continue };
                let sy = i32::try_from(s.get_i64("Y").unwrap_or(0)).unwrap_or(0);
                let get = |k: &str| match s.get(k) {
                    Some(Tag::ByteArray(b)) => b.clone(),
                    _ => Vec::new(),
                };
                let (b, d, a) = (get("Blocks"), get("Data"), get("Add"));
                let nibble = |arr: &[i8], i: usize| {
                    arr.get(i >> 1).map_or(0, |&v| if i & 1 == 0 { v & 15 } else { (v >> 4) & 15 })
                };
                for i in 0..4096 {
                    let p = [
                        cx * 16 + (i & 15) as i32,
                        sy * 16 + (i >> 8) as i32,
                        cz * 16 + ((i >> 4) & 15) as i32,
                    ];
                    if !inside(p) {
                        continue;
                    }
                    let [x, y, z] = [0, 1, 2].map(|k| (p[k] - lo2[k]) as usize);
                    let at = (y * size[2] + z) * size[0] + x;
                    blocks[at] = b[i];
                    data[at] = nibble(&d, i);
                    let high = nibble(&a, i);
                    add[at >> 1] |= if at & 1 == 0 { high } else { high << 4 };
                }
            }
            for t in level.get_list("TileEntities").map(List::items).unwrap_or_default() {
                let Some(t) = t.as_compound() else { continue };
                let p = ["x", "y", "z"].map(|k| i32::try_from(t.get_i64(k).unwrap_or(0)).unwrap_or(0));
                if inside(p) {
                    let mut t = t.clone();
                    for (i, k) in ["x", "y", "z"].into_iter().enumerate() {
                        t.insert(k, Tag::Int(p[i] - lo2[i]));
                    }
                    tiles.push(Tag::Compound(t));
                }
            }
            for e in level.get_list("Entities").map(List::items).unwrap_or_default() {
                let Some(e) = e.as_compound() else { continue };
                let pos: Vec<f64> = e
                    .get_list("Pos")
                    .map(|l| {
                        l.iter()
                            .filter_map(|t| if let Tag::Double(d) = t { Some(*d) } else { None })
                            .collect()
                    })
                    .unwrap_or_default();
                if pos.len() == 3 && inside([0, 1, 2].map(|i| pos[i].floor() as i32)) {
                    entities.push(Tag::Compound(e.clone()));
                }
            }
        }
    }
    let list = |items: Vec<Tag>| {
        Tag::List(if items.is_empty() {
            List::empty(TagKind::Compound)
        } else {
            List::from_items(items).expect("a list")
        })
    };
    let mut root = Compound::new();
    for (k, v) in [("Width", size[0]), ("Height", size[1]), ("Length", size[2])] {
        root.insert(k, Tag::Short(i16::try_from(v).expect("a short")));
    }
    root.insert("Materials", Tag::String("Alpha".into()));
    root.insert("Blocks", Tag::ByteArray(blocks));
    root.insert("Data", Tag::ByteArray(data));
    if add.iter().any(|&a| a != 0) {
        root.insert("AddBlocks", Tag::ByteArray(add));
    }
    root.insert("TileEntities", list(tiles));
    root.insert("Entities", list(entities));
    for (i, k) in ["WEOriginX", "WEOriginY", "WEOriginZ"].into_iter().enumerate() {
        root.insert(k, Tag::Int(lo2[i]));
    }
    for k in ["WEOffsetX", "WEOffsetY", "WEOffsetZ"] {
        root.insert(k, Tag::Int(0));
    }
    let doc = NamedTag { name: "Schematic".into(), tag: Tag::Compound(root) };
    let mut gz = GzEncoder::new(Vec::new(), Compression::default());
    gz.write_all(&cubit_nbt::to_vec(&doc, Flavor::Java).expect("it writes")).expect("it packs");
    std::fs::write(out, gz.finish().expect("it packs")).expect("the file writes");
    println!("{} x {} x {} to {out}", size[0], size[1], size[2]);
}
