//! Writes the value of a key of a Bedrock world's database to standard output.
//!
//! A key starting with `0x` is given in hexadecimal.
//!
//!   cargo run -p cubit-leveldb --example get -- <world>/db <key> > value.bin
use std::io::Write;

fn main() {
    let mut args = std::env::args().skip(1);
    let dir = args.next().expect("give a db folder");
    let key = args.next().expect("give a key");
    let db = cubit_leveldb::Db::open(std::path::Path::new(&dir)).unwrap_or_else(|e| panic!("{e}"));
    let bytes: Vec<u8> = match key.strip_prefix("0x") {
        Some(hex) => (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).expect("hexadecimal key"))
            .collect(),
        None => key.as_bytes().to_vec(),
    };
    match db.get(&bytes).unwrap_or_else(|e| panic!("{e}")) {
        Some(v) => std::io::stdout().write_all(&v).expect("write the value"),
        None => {
            eprintln!("no key {key}");
            std::process::exit(1);
        }
    }
}
