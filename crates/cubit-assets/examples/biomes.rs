//! Prints the colours of some biomes, to compare with the game.
//!
//!   cargo run -p cubit-assets --example biomes -- <jar>...

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let archives = std::env::args()
        .skip(1)
        .map(|p| cubit_assets::Archive::open(std::path::Path::new(&p)))
        .collect::<Result<Vec<_>, _>>()?;
    let assets = cubit_assets::Assets::with_archives(archives);
    for b in [
        "plains",
        "forest",
        "dark_forest",
        "swamp",
        "desert",
        "jungle",
        "badlands",
        "taiga",
        "snowy_plains",
        "mangrove_swamp",
        "cherry_grove",
    ] {
        let c = assets.biome_colors(b);
        println!("{b:16} grass #{:06X} foliage #{:06X} water #{:06X}", c.grass, c.foliage, c.water);
    }
    Ok(())
}
