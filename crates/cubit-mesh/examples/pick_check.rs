//! Checks picking against real worlds with two references that share none
//! of its ray marching:
//!
//! - straight down through the middle of every block column within a radius,
//!   against a scan from the top for the first box the line passes through;
//! - random rays, against stepping along the ray in 2 mm steps and testing
//!   each point against the boxes of the block it is in.
//!
//!   cargo run --release -p cubit-mesh --example pick_check -- <jar>[,<jar>...] <region folder> <cx> <cz> <radius> [rays]

// The reference's points lie within 48 blocks of the area: their block
// coordinates fit an i32, and their offsets within a block an f32.
#![allow(clippy::cast_possible_truncation)]

use std::collections::BTreeMap;
use std::sync::Arc;

use cubit_assets::{Archive, Assets, Dir};
use cubit_mesh::{Hit, Mesher, PickOptions, WorldSource};

const OPTIONS: PickOptions = PickOptions { fluids: false };
const TOP: i32 = 320;
const BOTTOM: i32 = -64;

/// True when the point where the ray entered lies on the hit face's plane
/// of one of the block's boxes, with the ray heading into that face.
/// A ray that starts inside a box hits it at distance 0, through no face.
fn face_agrees(h: &Hit, origin: [f64; 3], dir: [f64; 3]) -> bool {
    if h.distance == 0.0 {
        return true;
    }
    let (axis, high) = match h.face {
        Dir::West => (0, false),
        Dir::East => (0, true),
        Dir::Down => (1, false),
        Dir::Up => (1, true),
        Dir::North => (2, false),
        Dir::South => (2, true),
    };
    if (dir[axis] < 0.0) != high {
        return false;
    }
    let p = origin[axis] + dir[axis] * h.distance - f64::from(h.block[axis]);
    h.boxes.iter().any(|b| (p - f64::from(if high { b[1][axis] } else { b[0][axis] })).abs() < 1e-4)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (jars, folder, cx, cz, radius) = match args.as_slice() {
        [j, f, x, z, r, ..] => (j, f, x.parse::<i32>()?, z.parse::<i32>()?, r.parse::<i32>()?),
        _ => {
            return Err("usage: pick_check <jar>[,<jar>...] <region folder> <cx> <cz> <radius> [rays]".into());
        }
    };
    let rays: usize = args.get(5).map_or(Ok(20_000), |r| r.parse())?;
    let archives =
        jars.split(',').map(|j| Archive::open(std::path::Path::new(j))).collect::<Result<Vec<_>, _>>()?;
    let mesher = Mesher::new(Arc::new(Assets::with_archives(archives)))?;
    let source = WorldSource::new(std::path::Path::new(folder));

    // Straight down.
    let (mut columns, mut agree, mut empty) = (0usize, 0usize, 0usize);
    let mut surface: Vec<i32> = Vec::new();
    let mut differ: BTreeMap<String, usize> = BTreeMap::new();
    for bz in (cz - radius) * 16..(cz + radius + 1) * 16 {
        for bx in (cx - radius) * 16..(cx + radius + 1) * 16 {
            if source.chunk(bx.div_euclid(16), bz.div_euclid(16)).is_none() {
                continue;
            }
            columns += 1;
            let expected = (BOTTOM..TOP).rev().find(|&y| {
                mesher.hit_boxes(&source, [bx, y, bz], OPTIONS).is_some_and(|(_, boxes)| {
                    boxes.iter().any(|b| b[0][0] <= 0.5 && b[1][0] >= 0.5 && b[0][2] <= 0.5 && b[1][2] >= 0.5)
                })
            });
            surface.extend(expected);
            let origin = [f64::from(bx) + 0.5, f64::from(TOP) + 0.5, f64::from(bz) + 0.5];
            let hit = mesher.pick(&source, origin, [0.0, -1.0, 0.0], f64::from(TOP - BOTTOM) + 1.0, OPTIONS);
            match (expected, &hit) {
                (None, None) => empty += 1,
                (Some(y), Some(h)) if h.block == [bx, y, bz] && h.face == Dir::Up => agree += 1,
                _ => {
                    *differ
                        .entry(format!(
                            "expected {:?}, picked {:?}",
                            expected,
                            hit.as_ref().map(|h| (h.block, h.state.name.clone()))
                        ))
                        .or_default() += 1;
                }
            }
        }
    }
    println!(
        "straight down: {columns} columns, {agree} agree, {empty} empty, {} differ",
        differ.values().sum::<usize>()
    );
    for (what, n) in differ.iter().take(10) {
        println!("  {n} x {what}");
    }

    // Random rays from up to 40 blocks above the ground in the area, against fine stepping.
    surface.sort_unstable();
    let ground = f64::from(*surface.get(surface.len() / 2).ok_or("no ground in the area")?);
    let mut rng = 0x2545_F491_4F6C_DD1Du64;
    let mut next = || {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        (rng >> 11) as f64 / (1u64 << 53) as f64
    };
    let (mut both, mut neither, mut mismatched) = (0usize, 0usize, Vec::new());
    let span = f64::from(radius * 2 + 1) * 16.0;
    for _ in 0..rays {
        let origin = [
            f64::from((cx - radius) * 16) + next() * span,
            ground + 1.0 + next() * 40.0,
            f64::from((cz - radius) * 16) + next() * span,
        ];
        let dir = loop {
            let d = [next() * 2.0 - 1.0, next() * 2.0 - 1.0, next() * 2.0 - 1.0];
            let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            if l > 0.1 && l <= 1.0 {
                break d.map(|v| v / l);
            }
        };
        let max = 48.0;
        let hit = mesher.pick(&source, origin, dir, max, OPTIONS);
        let step = 0.002;
        let mut reference = None;
        let mut t = 0.0;
        while t <= max {
            let p = [0, 1, 2].map(|a| origin[a] + dir[a] * t);
            let b = p.map(|v| v.floor() as i32);
            if let Some((_, boxes)) = mesher.hit_boxes(&source, b, OPTIONS) {
                let l = [0, 1, 2].map(|a| (p[a] - f64::from(b[a])) as f32);
                if boxes.iter().any(|x| (0..3).all(|a| x[0][a] <= l[a] && l[a] <= x[1][a])) {
                    reference = Some((b, t));
                    break;
                }
            }
            t += step;
        }
        match (&hit, reference) {
            (None, None) => neither += 1,
            // Same entry point within the reference's step; where two blocks
            // touch there, either may be named.
            (Some(h), Some((_, t)))
                if (h.distance - t).abs() <= 2.0 * step && face_agrees(h, origin, dir) =>
            {
                both += 1;
            }
            // A box corner thinner than a step: look again at 0.01 mm where the pick entered.
            (Some(h), _)
                if face_agrees(h, origin, dir)
                    && (0..200).any(|i| {
                        let t = h.distance + f64::from(i) * 1e-5;
                        let l = [0, 1, 2].map(|a| (origin[a] + dir[a] * t - f64::from(h.block[a])) as f32);
                        h.boxes.iter().any(|x| (0..3).all(|a| x[0][a] <= l[a] && l[a] <= x[1][a]))
                    }) =>
            {
                both += 1;
            }
            _ => mismatched.push((origin, dir, hit.map(|h| (h.block, h.distance, h.state.name)), reference)),
        }
    }
    println!(
        "random rays: {rays}, {both} hit at the same point, {neither} hit nothing, {} differ",
        mismatched.len()
    );
    for m in mismatched.iter().take(10) {
        println!("  {m:?}");
    }
    if !differ.is_empty() || !mismatched.is_empty() {
        std::process::exit(1);
    }
    Ok(())
}
