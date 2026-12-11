//! Lists a Bedrock world's database: its keys by kind, as Bedrock names them.
//!
//! With `names`, lists every key that is text instead.
//!
//!   cargo run -p cubit-leveldb --example keys -- <world>/db [names]
use std::collections::BTreeMap;

fn main() {
    let dir = std::env::args().nth(1).expect("give a db folder");
    let db = cubit_leveldb::Db::open(std::path::Path::new(&dir)).unwrap_or_else(|e| panic!("{e}"));
    let text = |k: &[u8]| k.iter().all(u8::is_ascii_graphic);
    if std::env::args().nth(2).as_deref() == Some("names") {
        for k in db.keys().filter(|k| text(k)) {
            println!("{}", String::from_utf8_lossy(k));
        }
        return;
    }
    let mut kinds: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for k in db.keys() {
        let size = db.get(k).unwrap_or_else(|e| panic!("{e}")).map_or(0, |v| v.len());
        // Chunk keys: x and z (i32, little-endian), the dimension unless the Overworld, a tag, and a sub-chunk's y.
        let kind = match k.len() {
            _ if text(k) => k
                .iter()
                .take_while(|c| c.is_ascii_alphabetic() || **c == b'_')
                .map(|&c| char::from(c))
                .collect(),
            9 | 10 => format!("chunk tag {:>3}, Overworld", k[8]),
            13 | 14 => format!(
                "chunk tag {:>3}, dimension {}",
                k[12],
                i32::from_le_bytes([k[8], k[9], k[10], k[11]])
            ),
            n => format!("other keys of {n} bytes"),
        };
        let e = kinds.entry(kind).or_default();
        e.0 += 1;
        e.1 += size;
    }
    for (kind, (n, bytes)) in kinds {
        println!("{n:>7}  {bytes:>11} bytes  {kind}");
    }
    println!("{} keys", db.len());
}
