//! Times the magic wand outline on large selections.
use std::collections::HashSet;
use std::time::Instant;

fn main() {
    let cube = |n: i32| {
        let mut s = HashSet::new();
        for x in 0..n {
            for y in 0..n {
                for z in 0..n {
                    s.insert([x, y, z]);
                }
            }
        }
        s
    };
    // Rough ground: a height per column from a cheap hash, 2 to 5 blocks deep.
    let ground = |n: i32| {
        let mut s = HashSet::new();
        for x in 0..n {
            for z in 0..n {
                let h = ((x.wrapping_mul(73_856_093) ^ z.wrapping_mul(19_349_663)).cast_unsigned() >> 7) % 4;
                for y in 0..=(1 + h as i32) {
                    s.insert([x, y, z]);
                }
            }
        }
        s
    };
    for (name, set) in [
        ("cube 79", cube(79)),
        ("cube 126", cube(126)),
        ("ground 300", ground(300)),
        ("ground 640", ground(640)),
    ] {
        let t = Instant::now();
        let lines = cubit_world::region::outline(&set, usize::MAX);
        println!(
            "{name}: {} blocks, {:?} segments, {} ms",
            set.len(),
            lines.map(|l| l.len()),
            t.elapsed().as_millis()
        );
        let t = Instant::now();
        let fitted = cubit_world::region::fitted_outline(&set, 200_000);
        println!("  fitted to 200k: {:?}, {} ms", fitted.map(|(l, s)| (l.len(), s)), t.elapsed().as_millis());
    }
}
