//! Lists the palette of a game version: how many blocks, how each is shown,
//! and that every texture is in the array the viewer was given.
//!
//!   cargo run --release -p cubit-mesh --example palette_check -- <jar>[,<jar>...]

use std::sync::Arc;

use cubit_assets::{Archive, Assets};
use cubit_mesh::{IconLayer, Mesher, PaletteIcon};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let jars = std::env::args().nth(1).ok_or("usage: palette_check <jar>[,<jar>...]")?;
    let archives =
        jars.split(',').map(|j| Archive::open(std::path::Path::new(j))).collect::<Result<Vec<_>, _>>()?;
    let mesher = Mesher::new(Arc::new(Assets::with_archives(archives)))?;
    let array = mesher.assets().texture_array();
    let started = std::time::Instant::now();
    let palette = mesher.palette();
    let ms = started.elapsed().as_millis();
    let after = mesher.assets().texture_array().layers.len();
    let layers = |icon: &PaletteIcon| -> Vec<IconLayer> {
        match icon {
            PaletteIcon::Cube { top, south, east } => top.iter().chain(south).chain(east).copied().collect(),
            PaletteIcon::Flat(l) => l.clone(),
            PaletteIcon::Picture(_) | PaletteIcon::None => Vec::new(),
        }
    };
    let cubes = palette.iter().filter(|b| matches!(b.icon, PaletteIcon::Cube { .. })).count();
    let none: Vec<&str> =
        palette.iter().filter(|b| b.icon == PaletteIcon::None).map(|b| b.id.as_str()).collect();
    let empty_cube_faces: Vec<&str> = palette
        .iter()
        .filter(|b| matches!(&b.icon, PaletteIcon::Cube { top, south, east } if top.is_empty() || south.is_empty() || east.is_empty()))
        .map(|b| b.id.as_str())
        .collect();
    let out_of_range = palette
        .iter()
        .flat_map(|b| layers(&b.icon))
        .filter(|l| l.texture as usize >= array.layers.len())
        .count();
    println!(
        "{} blocks in {ms} ms: {cubes} cubes, {} flat, {} with nothing: {}",
        palette.len(),
        palette.len() - cubes - none.len(),
        none.len(),
        none.join(" ")
    );
    println!(
        "cubes missing a face: {}; layers {} before, {after} after; {out_of_range} out of range",
        empty_cube_faces.len(),
        array.layers.len()
    );
    for id in [
        "minecraft:grass_block",
        "minecraft:oak_log",
        "minecraft:chest",
        "minecraft:water",
        "minecraft:torch",
        "minecraft:oak_leaves",
    ] {
        if let Some(b) = palette.iter().find(|b| b.id == id) {
            let show = |ls: &[IconLayer]| {
                ls.iter()
                    .map(|l| {
                        format!(
                            "{}{}",
                            array.names[l.texture as usize].trim_start_matches("minecraft:block/"),
                            l.tint.map(|c| format!("*{c:06x}")).unwrap_or_default()
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("+")
            };
            let text = match &b.icon {
                PaletteIcon::Cube { top, south, east } => {
                    format!("cube top {} south {} east {}", show(top), show(south), show(east))
                }
                PaletteIcon::Flat(l) => format!("flat {}", show(l)),
                PaletteIcon::Picture(p) => format!("picture {} x {}", p.width, p.height),
                PaletteIcon::None => "none".into(),
            };
            println!("  {id}: {text}");
        }
    }
    Ok(())
}
