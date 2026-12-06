//! Compresses or decompresses files with a chunk compression, for checking
//! Cubit against other implementations. Given folders, it converts every
//! file in the input folder into the output folder under the same name.
//!
//!   cargo run -p cubit-anvil --example chunk_codec -- compress lz4 <in> <out>
//!   cargo run -p cubit-anvil --example chunk_codec -- decompress lz4 <in> <out>

use std::path::Path;

use cubit_anvil::Compression;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn convert(compress: bool, compression: Compression, input: &Path, output: &Path) -> Result<()> {
    let data = std::fs::read(input)?;
    let result = if compress { compression.compress(&data)? } else { compression.decompress(&data)? };
    std::fs::write(output, result)?;
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [mode, kind, input, output] = args.as_slice() else {
        return Err("usage: chunk_codec compress|decompress gzip|zlib|none|lz4 <in> <out>".into());
    };
    let compression = match kind.as_str() {
        "gzip" => Compression::Gzip,
        "zlib" => Compression::Zlib,
        "none" => Compression::None,
        "lz4" => Compression::Lz4,
        other => return Err(format!("unknown compression {other}").into()),
    };
    let compress = match mode.as_str() {
        "compress" => true,
        "decompress" => false,
        other => return Err(format!("unknown mode {other}").into()),
    };
    let (input, output) = (Path::new(input), Path::new(output));
    if !input.is_dir() {
        return convert(compress, compression, input, output);
    }
    std::fs::create_dir_all(output)?;
    let (mut done, mut failed) = (0, 0);
    for entry in std::fs::read_dir(input)? {
        let path = entry?.path();
        match convert(compress, compression, &path, &output.join(path.file_name().unwrap_or_default())) {
            Ok(()) => done += 1,
            Err(e) => {
                eprintln!("{}: {e}", path.display());
                failed += 1;
            }
        }
    }
    println!("{} {done}, failed {failed}", if compress { "compressed" } else { "decompressed" });
    if failed > 0 { Err(format!("{failed} files failed").into()) } else { Ok(()) }
}
