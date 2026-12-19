//! Writes the pictures of the items the game draws with shapes of its own
//! code, as raw RGBA one after another, to look at:
//!
//! `cargo run --release -p cubit-assets --example special_dump -- <client.jar> <out.rgba> <item>...`

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [jar, out, items @ ..] = args.as_slice() else { return Err("client.jar, out.rgba and items".into()) };
    let assets = cubit_assets::Assets::open(std::path::Path::new(jar))?;
    let mut all = Vec::new();
    for item in items {
        match assets.special_picture(item)? {
            Some(image) => all.extend(image.rgba),
            None => {
                println!("{item}: none");
                all.extend(vec![0u8; (cubit_assets::special::PICTURE.pow(2) * 4) as usize]);
            }
        }
    }
    std::fs::write(out, all)?;
    Ok(())
}
