//! Holds a Bedrock world's database as Cubit does while writing, for a number
//! of seconds: says "held" once it has it.
//!
//!   cargo run -p cubit-leveldb --example hold -- <world>/db <seconds>
use std::io::Write;

fn main() {
    let mut args = std::env::args().skip(1);
    let dir = args.next().expect("give a db folder");
    let seconds: u64 = args.next().and_then(|s| s.parse().ok()).expect("give seconds");
    let mut db = cubit_leveldb::Db::open(std::path::Path::new(&dir)).unwrap_or_else(|e| panic!("{e}"));
    db.lock().unwrap_or_else(|e| panic!("{e}"));
    println!("held");
    std::io::stdout().flush().expect("flush");
    std::thread::sleep(std::time::Duration::from_secs(seconds));
}
