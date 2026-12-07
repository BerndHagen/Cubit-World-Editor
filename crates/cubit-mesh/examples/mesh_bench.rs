//! Meshes every column within a radius of a centre, on all cores, and
//! reports the time and size: the CPU side of the viewport's budget.
//!
//!   cargo run --release -p cubit-mesh --example mesh_bench -- <jar>[,<jar>...] <region folder> <cx> <cz> <radius>

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use cubit_assets::{Archive, Assets};
use cubit_mesh::{Mesher, WorldSource};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [jars, folder, cx, cz, radius] = args.as_slice() else {
        return Err("usage: mesh_bench <jar>[,<jar>...] <region folder> <cx> <cz> <radius>".into());
    };
    let (cx, cz, radius): (i32, i32, i32) = (cx.parse()?, cz.parse()?, radius.parse()?);
    let started = Instant::now();
    let archives =
        jars.split(',').map(|j| Archive::open(std::path::Path::new(j))).collect::<Result<Vec<_>, _>>()?;
    let mesher = Mesher::new(Arc::new(Assets::with_archives(archives)))?;
    let layers = mesher.assets().texture_array().layers.len();
    println!("assets ready in {} ms, {layers} texture layers", started.elapsed().as_millis());

    let source = WorldSource::new(std::path::Path::new(folder));
    let mut columns: Vec<(i32, i32)> = Vec::new();
    for dz in -radius..=radius {
        for dx in -radius..=radius {
            if dx * dx + dz * dz <= radius * radius {
                columns.push((cx + dx, cz + dz));
            }
        }
    }
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let next = AtomicUsize::new(0);
    let totals: [AtomicUsize; 6] = std::array::from_fn(|_| AtomicUsize::new(0));
    let started = Instant::now();
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(&(x, z)) = columns.get(i) else { break };
                    let mesh = mesher.mesh_column(&source, x, z);
                    if mesh.is_empty() {
                        continue;
                    }
                    totals[0].fetch_add(1, Ordering::Relaxed);
                    totals[1].fetch_add(mesh.opaque_faces.len(), Ordering::Relaxed);
                    totals[2].fetch_add(mesh.opaque_quads.len(), Ordering::Relaxed);
                    totals[3].fetch_add(mesh.translucent_faces.len(), Ordering::Relaxed);
                    totals[4].fetch_add(mesh.translucent_quads.len(), Ordering::Relaxed);
                    totals[5].fetch_add(mesh.to_bytes().len(), Ordering::Relaxed);
                }
            });
        }
    });
    let t = totals.map(|a| a.into_inner());
    let ms = started.elapsed().as_millis();
    println!(
        "{} of {} columns meshed on {threads} threads in {ms} ms ({:.2} ms per column per thread)",
        t[0],
        columns.len(),
        ms as f64 * threads as f64 / columns.len().max(1) as f64
    );
    println!(
        "opaque: {} faces, {} quads; translucent: {} faces, {} quads; {:.1} MB in all",
        t[1],
        t[2],
        t[3],
        t[4],
        t[5] as f64 / 1e6
    );
    Ok(())
}
