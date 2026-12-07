//! Meshes every column within a radius of a centre, on all cores, and
//! reports the time, the mesh size and the memory the caches hold: the CPU
//! side of the viewport's budget.
//!
//!   cargo run --release -p cubit-mesh --example mesh_bench -- <jar>[,<jar>...] <region folder> <cx> <cz> <radius>

use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Instant;

use cubit_assets::{Archive, Assets};
use cubit_mesh::{Mesher, WorldSource};

/// This process's private bytes as the OS counts them; 0 where unknown.
/// Windows only: it asks PowerShell, so it costs a moment.
fn private_bytes() -> usize {
    if !cfg!(windows) {
        return 0;
    }
    let script = format!("(Get-Process -Id {}).PrivateMemorySize64", std::process::id());
    std::process::Command::new("powershell")
        .args(["-NoProfile", "-Command", &script])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0)
}

fn mib(bytes: usize) -> String {
    format!("{:.0} MiB", bytes as f64 / 1_048_576.0)
}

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
    let assets_heap = private_bytes();
    println!(
        "assets ready in {} ms, {layers} texture layers; private {}",
        started.elapsed().as_millis(),
        mib(assets_heap)
    );

    let source = WorldSource::new(std::path::Path::new(folder));
    let mut columns: Vec<(i32, i32)> = Vec::new();
    for dz in -radius..=radius {
        for dx in -radius..=radius {
            if dx * dx + dz * dz <= radius * radius {
                columns.push((cx + dx, cz + dz));
            }
        }
    }
    // CUBIT_BENCH_THREADS=1 gives a digest that does not depend on thread timing.
    let threads = std::env::var("CUBIT_BENCH_THREADS")
        .ok()
        .and_then(|t| t.parse().ok())
        .unwrap_or_else(|| std::thread::available_parallelism().map_or(4, |n| n.get()));
    let next = AtomicUsize::new(0);
    let totals: [AtomicUsize; 6] = std::array::from_fn(|_| AtomicUsize::new(0));
    // Each column's mesh bytes hashed with its position and summed, so the
    // digest does not depend on the order threads finish in.
    let digest = AtomicU64::new(0);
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
                    let bytes = mesh.to_bytes();
                    totals[5].fetch_add(bytes.len(), Ordering::Relaxed);
                    let hash = BuildHasherDefault::<DefaultHasher>::default().hash_one((x, z, &bytes));
                    digest.fetch_add(hash, Ordering::Relaxed);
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
    println!("mesh digest {:016x}", digest.into_inner());
    // Meshes are dropped as they are counted, so what stays is the caches.
    let cached = private_bytes();
    let stats = source.cache_stats();
    println!(
        "private after meshing {}; caches hold {} chunks and {} regions, about {}",
        mib(cached),
        stats.chunks,
        stats.regions,
        mib(cached.saturating_sub(assets_heap)),
    );
    drop(source);
    println!("private without the caches {}", mib(private_bytes()));
    Ok(())
}
