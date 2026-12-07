//! Decodes every chunk of a region file, encodes it again from the model and
//! prints where the result first differs from the stored chunk.
//!
//!   cargo run -p cubit-chunk --example chunk_diff -- <region.mca> [max chunks]

use cubit_anvil::Region;
use cubit_chunk::{Chunk, Encode};
use cubit_nbt::Tag;

fn diff(path: &str, a: &Tag, b: &Tag) -> Option<String> {
    match (a, b) {
        (Tag::Compound(x), Tag::Compound(y)) => {
            let kx: Vec<_> = x.iter().map(|(k, _)| k.to_string()).collect();
            let ky: Vec<_> = y.iter().map(|(k, _)| k.to_string()).collect();
            if kx != ky {
                return Some(format!("{path}: keys {kx:?} vs {ky:?}"));
            }
            x.iter().zip(y.iter()).find_map(|((k, v), (_, w))| diff(&format!("{path}.{k}"), v, w))
        }
        (Tag::List(x), Tag::List(y)) => {
            if x.kind() != y.kind() || x.len() != y.len() {
                return Some(format!(
                    "{path}: list {:?}[{}] vs {:?}[{}]",
                    x.kind(),
                    x.len(),
                    y.kind(),
                    y.len()
                ));
            }
            x.iter().zip(y.iter()).enumerate().find_map(|(i, (v, w))| diff(&format!("{path}[{i}]"), v, w))
        }
        (Tag::LongArray(x), Tag::LongArray(y)) if x != y => {
            let at = x.iter().zip(y).position(|(p, q)| p != q);
            Some(format!("{path}: long array of {} vs {}, first difference at {at:?}", x.len(), y.len()))
        }
        _ if a != b => Some(format!("{path}: {a:?} vs {b:?}")),
        _ => None,
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let region = Region::open(std::path::Path::new(&args[0]))?;
    let max: usize = args.get(1).map_or(Ok(5), |s| s.parse())?;
    let mut shown = 0;
    for index in region.chunks() {
        let Some(stored) = region.chunk(index)? else { continue };
        let doc = cubit_nbt::from_slice_prefix(&stored.decompress()?, cubit_nbt::Flavor::Java)?.0;
        match Chunk::from_nbt(doc.clone()) {
            Err(e) => println!("{index}: does not decode: {e}"),
            Ok(chunk) => {
                let encoded = chunk.to_nbt(Encode::All)?;
                if let Some(d) = diff("", &encoded.tag, &doc.tag) {
                    println!("{index} (data version {}): {d}", chunk.data_version());
                    shown += 1;
                }
            }
        }
        if shown >= max {
            break;
        }
    }
    Ok(())
}
