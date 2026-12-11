//! Puts keys into a Bedrock world's database, or deletes them: `key=value`,
//! `key=@file` for a file's bytes, or `-key`. All go in one write batch.
//! The world must be closed: the write takes the database's lock.
//!
//!   cargo run -p cubit-leveldb --example put -- <world>/db cubit_probe=hello -old_key
fn main() {
    let mut args = std::env::args().skip(1);
    let dir = args.next().expect("give a db folder");
    let mut db = cubit_leveldb::Db::open(std::path::Path::new(&dir)).unwrap_or_else(|e| panic!("{e}"));
    let changes: Vec<cubit_leveldb::Change> = args
        .map(|a| match a.strip_prefix('-') {
            Some(k) => cubit_leveldb::Change::Delete(k.as_bytes().to_vec()),
            None => {
                let (k, v) = a.split_once('=').expect("key=value or -key");
                let value = match v.strip_prefix('@') {
                    Some(file) => std::fs::read(file).unwrap_or_else(|e| panic!("{file}: {e}")),
                    None => v.as_bytes().to_vec(),
                };
                cubit_leveldb::Change::Put(k.as_bytes().to_vec(), value)
            }
        })
        .collect();
    db.write(&changes).unwrap_or_else(|e| panic!("{e}"));
    println!(
        "wrote {} change(s) to {}",
        changes.len(),
        db.log_path().map_or_else(String::new, |p| p.display().to_string())
    );
}
