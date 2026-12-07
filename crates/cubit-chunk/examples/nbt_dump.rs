//! Prints an NBT document as an indented tree: a `.dat` file (gzipped or
//! not), or one chunk of a region file given by its chunk coordinates.
//! Long arrays and lists show their first items only, unless `--all`.
//!
//!   cargo run -p cubit-chunk --example nbt_dump -- [--all] <file.dat>
//!   cargo run -p cubit-chunk --example nbt_dump -- [--all] <region.mca> <chunk x> <chunk z>

use std::fmt::Write as _;
use std::io::Read;

use cubit_anvil::{ChunkIndex, Region};
use cubit_nbt::{Flavor, Tag};

fn shorten<T: std::fmt::Debug>(items: &[T], shown: usize) -> String {
    let head: Vec<String> = items.iter().take(shown).map(|v| format!("{v:?}")).collect();
    let more = if items.len() > shown { format!(", ... {} in all", items.len()) } else { String::new() };
    format!("[{}{more}]", head.join(", "))
}

fn print(out: &mut String, name: &str, tag: &Tag, depth: usize, shown: usize) {
    let pad = "  ".repeat(depth);
    let kind = tag.kind().name();
    match tag {
        Tag::Compound(c) => {
            let _ = writeln!(out, "{pad}{name}: {kind} ({} entries)", c.len());
            for (k, v) in c.iter() {
                print(out, &k.to_string(), v, depth + 1, shown);
            }
        }
        Tag::List(l) => {
            let _ = writeln!(out, "{pad}{name}: {kind} of {} ({} items)", l.kind().name(), l.len());
            for (i, v) in l.iter().enumerate().take(shown) {
                print(out, &format!("[{i}]"), v, depth + 1, shown);
            }
            if l.len() > shown {
                let _ = writeln!(out, "{pad}  ... {} more", l.len() - shown);
            }
        }
        Tag::ByteArray(v) => {
            let _ = writeln!(out, "{pad}{name}: {kind} {}", shorten(v, shown));
        }
        Tag::IntArray(v) => {
            let _ = writeln!(out, "{pad}{name}: {kind} {}", shorten(v, shown));
        }
        Tag::LongArray(v) => {
            let _ = writeln!(out, "{pad}{name}: {kind} {}", shorten(v, shown));
        }
        Tag::String(s) => {
            let _ = writeln!(out, "{pad}{name}: {kind} {:?}", s.to_string());
        }
        other => {
            let _ = writeln!(out, "{pad}{name}: {kind} {other:?}");
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let all = args.iter().any(|a| a == "--all");
    args.retain(|a| a != "--all");
    let shown = if all { usize::MAX } else { 8 };
    let path = std::path::Path::new(args.first().ok_or("usage: nbt_dump <file> [chunk x] [chunk z]")?);
    let raw = if let [_, x, z] = args.as_slice() {
        let (x, z): (i32, i32) = (x.parse()?, z.parse()?);
        let local = |v: i32| usize::try_from(v.rem_euclid(32)).unwrap_or(0);
        let index = ChunkIndex::new(local(x), local(z)).ok_or("bad chunk index")?;
        let region = Region::open(path)?;
        region.chunk(index)?.ok_or("no such chunk")?.decompress()?
    } else {
        let bytes = std::fs::read(path)?;
        if bytes.starts_with(&[0x1f, 0x8b]) {
            let mut out = Vec::new();
            flate2::read::GzDecoder::new(bytes.as_slice()).read_to_end(&mut out)?;
            out
        } else {
            bytes
        }
    };
    let doc = cubit_nbt::from_slice_prefix(&raw, Flavor::Java)?.0;
    let mut out = String::new();
    print(&mut out, &doc.name.to_string(), &doc.tag, 0, shown);
    print!("{out}");
    Ok(())
}
