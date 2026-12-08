//! Times the magic wand flood on a world and prints a digest of each selection, to
//! compare runs of two builds: cargo run --release -p cubit-world --example flood_bench -- <world> <stage folder>
//! (the points are on BuildMuseum; the stage folder is created and stays empty).
use cubit_world::Dimension;
use cubit_world::stage::Stage;
use std::time::Instant;
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let world = std::path::Path::new(&a[1]);
    let stage = Stage::open(std::path::Path::new(&a[2]), world).unwrap();
    for at in [[300, -63, 300], [0, -61, -21], [-63, -52, -49], [94, -54, -74]] {
        for exact in [false, true] {
            let t = Instant::now();
            let (set, complete) = stage.flood(Dimension::Overworld, at, exact, 2_000_000).unwrap();
            let ms = t.elapsed().as_millis();
            let mut v: Vec<[i32; 3]> = set.into_iter().collect();
            v.sort_unstable();
            let mut h: u64 = 0xcbf2_9ce4_8422_2325;
            for p in &v {
                for c in p {
                    for b in c.to_le_bytes() {
                        h = (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3);
                    }
                }
            }
            println!(
                "{at:?} exact {exact}: {} blocks, complete {complete}, digest {h:016x}, {ms} ms",
                v.len()
            );
        }
    }
}
