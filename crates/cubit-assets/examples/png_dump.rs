//! Decodes every PNG in an archive and writes each as raw RGBA (width and
//! height as little-endian u32, then the pixels), for comparing the decoder
//! with another one.
//!
//!   cargo run -p cubit-assets --example png_dump -- <jar> <output folder>

use cubit_assets::{Archive, decode_png};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [jar, out] = args.as_slice() else { return Err("usage: png_dump <jar> <output folder>".into()) };
    let archive = Archive::open(std::path::Path::new(jar))?;
    std::fs::create_dir_all(out)?;
    let mut names: Vec<&str> = archive.names().filter(|n| n.ends_with(".png")).collect();
    names.sort_unstable();
    let (mut done, mut failed) = (0, 0);
    for name in names {
        let bytes = archive.read(name)?.unwrap_or_default();
        match decode_png(&bytes) {
            Ok(image) => {
                let mut data = image.width.to_le_bytes().to_vec();
                data.extend_from_slice(&image.height.to_le_bytes());
                data.extend_from_slice(&image.rgba);
                std::fs::write(std::path::Path::new(out).join(name.replace('/', "__")), data)?;
                done += 1;
            }
            Err(e) => {
                println!("{name}: {e}");
                failed += 1;
            }
        }
    }
    println!("decoded {done}, failed {failed}");
    Ok(())
}
