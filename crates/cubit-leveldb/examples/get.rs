//! Writes the value of a key of a Bedrock world's database to standard output.
//!
//!   cargo run -p cubit-leveldb --example get -- <world>/db <key> > value.bin
use std::io::Write;

fn main() {
    let mut args = std::env::args().skip(1);
    let dir = args.next().expect("give a db folder");
    let key = args.next().expect("give a key");
    let db = cubit_leveldb::Db::open(std::path::Path::new(&dir)).unwrap_or_else(|e| panic!("{e}"));
    match db.get(key.as_bytes()).unwrap_or_else(|e| panic!("{e}")) {
        Some(v) => std::io::stdout().write_all(&v).expect("write the value"),
        None => {
            eprintln!("no key {key}");
            std::process::exit(1);
        }
    }
}
