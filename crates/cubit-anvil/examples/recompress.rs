//! Rewrites every region file in a folder with each chunk recompressed by
//! Cubit, to check that the game reads what Cubit writes. Run it on a copy.
//!
//!   cargo run -p cubit-anvil --example recompress -- <region folder> lz4|zlib|gzip|none [--corrupt-first]
//!
//! `--corrupt-first` damages the first chunk of each file after compressing
//! it, so a test can confirm the game reports chunks it cannot read.

use std::borrow::Cow;
use std::path::Path;

use cubit_anvil::{Compression, Region, RegionBuilder};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn recompress(path: &Path, compression: Compression, corrupt_first: bool) -> Result<usize> {
    let region = Region::open(path)?;
    let mut builder = RegionBuilder::new();
    let mut count = 0;
    for index in region.chunks() {
        let Some(stored) = region.chunk(index)? else { continue };
        let raw = stored.decompress()?;
        let mut data = compression.compress(&raw)?;
        if corrupt_first && count == 0 {
            let (middle, end) = (data.len() / 2, (data.len() / 2 + 16).min(data.len()));
            for byte in &mut data[middle..end] {
                *byte ^= 0xA5;
            }
        }
        let chunk = cubit_anvil::StoredChunk {
            compression,
            external: false,
            data: Cow::Owned(data),
            timestamp: region.timestamp(index),
        };
        builder.insert(index, chunk);
        count += 1;
    }
    let built = builder.build()?;
    std::fs::write(path, built.region)?;
    for (index, bytes) in built.external {
        let external = region.external_path(index).ok_or("no path for an external chunk")?;
        std::fs::write(external, bytes)?;
    }
    Ok(count)
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (folder, kind) = match args.as_slice() {
        [folder, kind, ..] => (Path::new(folder), kind.as_str()),
        _ => return Err("usage: recompress <region folder> lz4|zlib|gzip|none [--corrupt-first]".into()),
    };
    let corrupt_first = args.iter().any(|a| a == "--corrupt-first");
    let compression = match kind {
        "gzip" => Compression::Gzip,
        "zlib" => Compression::Zlib,
        "none" => Compression::None,
        "lz4" => Compression::Lz4,
        other => return Err(format!("unknown compression {other}").into()),
    };
    let mut total = 0;
    for entry in std::fs::read_dir(folder)? {
        let path = entry?.path();
        if path.extension().is_some_and(|e| e == "mca") && std::fs::metadata(&path)?.len() > 0 {
            total += recompress(&path, compression, corrupt_first)?;
        }
    }
    println!("recompressed {total} chunks");
    Ok(())
}
