//! The noise functions of WorldEdit's expressions, to the last bit:
//! `perlin`, `voronoi` and `ridgedmulti`.
//!
//! A translation to Rust of the parts of jlibnoise that WorldEdit computes
//! them with. jlibnoise is Copyright (C) 2011 Garrett Fleenor and itself a
//! port of libnoise by Jason Bevins (<https://libnoise.sourceforge.net>).
//! Translated for Cubit in 2026.
//!
//! This library is free software: you can redistribute it and/or modify it
//! under the terms of the GNU Lesser General Public License as published by
//! the Free Software Foundation, either version 3 of the License, or (at
//! your option) any later version. It is distributed in the hope that it
//! will be useful, but WITHOUT ANY WARRANTY; without even the implied
//! warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See
//! COPYING.LESSER beside this crate's manifest for the details.
//!
//! Every function gives 0 to 1, in steps of a 32-bit float, as WorldEdit
//! hands them to an expression. A frequency or persistence that is no
//! number, or grows beyond all numbers, gives NaN.

// The sums are the original's, in its order: rounding is part of the result.
#![allow(clippy::suboptimal_flops)]

mod vectors;

use vectors::VECTORS;

/// The most octaves of [`perlin`]; [`ridged_multi`] counts more as these.
pub const MAX_OCTAVES: i32 = 30;

/// Perlin noise: `octaves` layers, each of twice the frequency of the one
/// before and `persistence` times its strength. `None` unless there are 1 to
/// [`MAX_OCTAVES`], which WorldEdit refuses too.
pub fn perlin(seed: i32, at: [f64; 3], frequency: f64, octaves: i32, persistence: f64) -> Option<f64> {
    if !(1..=MAX_OCTAVES).contains(&octaves) {
        return None;
    }
    let mut p = at.map(|v| v * frequency);
    let (mut value, mut strength) = (0.0, 1.0);
    for octave in 0..octaves {
        value += gradient_coherent(p.map(int32_range), seed.wrapping_add(octave)) * strength;
        p = p.map(|v| v * 2.0);
        strength *= persistence;
    }
    Some(unit(value))
}

/// Ridged multifractal noise: Perlin's folded at 0, which leaves sharp
/// crests, each octave weighted by the one before. Without octaves it is 0.
pub fn ridged_multi(seed: i32, at: [f64; 3], frequency: f64, octaves: i32) -> f64 {
    let mut p = at.map(|v| v * frequency);
    let (mut value, mut weight, mut spectral) = (0.0, 1.0, 1.0);
    for octave in 0..octaves.min(MAX_OCTAVES) {
        let layer = seed.wrapping_add(octave) & 0x7fff_ffff;
        let mut signal = 1.0 - gradient_coherent(p.map(int32_range), layer).abs();
        signal *= signal;
        signal *= weight;
        weight = signal * 2.0;
        weight = weight.clamp(0.0, 1.0);
        value += signal * spectral;
        p = p.map(|v| v * 2.0);
        spectral *= 0.5;
    }
    unit(value * 1.25 - 1.0)
}

/// Voronoi noise: space parted into cells about scattered points, about one
/// to each cube of side `1 / frequency`, each cell of one value.
pub fn voronoi(seed: i32, at: [f64; 3], frequency: f64) -> f64 {
    let p = at.map(|v| v * frequency);
    let [xi, yi, zi] = p.map(below);
    let mut nearest = 2_147_483_647.0;
    let mut cell = [0.0; 3];
    for dz in -2..=2 {
        for dy in -2..=2 {
            for dx in -2..=2 {
                let cube = [xi.wrapping_add(dx), yi.wrapping_add(dy), zi.wrapping_add(dz)];
                let point = [
                    f64::from(cube[0]) + value_noise(cube, seed),
                    f64::from(cube[1]) + value_noise(cube, seed.wrapping_add(1)),
                    f64::from(cube[2]) + value_noise(cube, seed.wrapping_add(2)),
                ];
                let d = [point[0] - p[0], point[1] - p[1], point[2] - p[2]];
                let far = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
                if far < nearest {
                    nearest = far;
                    cell = point;
                }
            }
        }
    }
    unit(value_noise(cell.map(|v| int(v.floor())), seed))
}

/// A noise's value, about -1 to 1, as WorldEdit gives it: 0 to 1, a float.
fn unit(value: f64) -> f64 {
    let v = value / 2.0 + 0.5;
    #[allow(clippy::cast_possible_truncation)]
    f64::from(v.clamp(0.0, 1.0) as f32)
}

/// Java's `(int)`: towards 0, the nearest there is beyond its range, 0 for NaN.
#[allow(clippy::cast_possible_truncation)]
fn int(v: f64) -> i32 {
    v as i32
}

/// The whole number below; for one not above 0, always one less.
fn below(v: f64) -> i32 {
    if v > 0.0 { int(v) } else { int(v).wrapping_sub(1) }
}

/// Coordinates beyond what a 32-bit integer holds, brought back into it.
fn int32_range(n: f64) -> f64 {
    const HALF: f64 = 1_073_741_824.0;
    if n >= HALF {
        (2.0 * n % HALF) - HALF
    } else if n <= -HALF {
        (2.0 * n % HALF) + HALF
    } else {
        n
    }
}

fn mix(a: f64, b: f64, t: f64) -> f64 {
    (1.0 - t) * a + t * b
}

fn hash([x, y, z]: [i32; 3], seed: i32) -> i32 {
    let sum = 1619i32.wrapping_mul(x).wrapping_add(31337i32.wrapping_mul(y));
    sum.wrapping_add(6971i32.wrapping_mul(z)).wrapping_add(1013i32.wrapping_mul(seed))
}

/// A value from -1 to 1 for each cube.
fn value_noise(cube: [i32; 3], seed: i32) -> f64 {
    let n = hash(cube, seed) & 0x7fff_ffff;
    let n = (n >> 13) ^ n;
    let inner = n.wrapping_mul(n).wrapping_mul(60493).wrapping_add(19_990_303);
    let n = n.wrapping_mul(inner).wrapping_add(1_376_312_589) & 0x7fff_ffff;
    1.0 - f64::from(n) / 1_073_741_824.0
}

/// How far a point lies along the direction drawn for a cube's corner.
fn gradient(p: [f64; 3], corner: [i32; 3], seed: i32) -> f64 {
    let n = hash(corner, seed);
    let v = &VECTORS[usize::try_from((n ^ (n >> 8)) & 0xff).unwrap_or(0)];
    let d = [p[0] - f64::from(corner[0]), p[1] - f64::from(corner[1]), p[2] - f64::from(corner[2])];
    (v[0] * d[0] + v[1] * d[1] + v[2] * d[2]) * 2.12
}

/// The eight corners' gradients, joined smoothly.
fn gradient_coherent(p: [f64; 3], seed: i32) -> f64 {
    let [x0, y0, z0] = p.map(below);
    let [x1, y1, z1] = [x0, y0, z0].map(|v| v.wrapping_add(1));
    let smooth = |v: f64, from: i32| {
        let a = v - f64::from(from);
        a * a * (3.0 - 2.0 * a)
    };
    let (xs, ys, zs) = (smooth(p[0], x0), smooth(p[1], y0), smooth(p[2], z0));
    let row = |y, z| mix(gradient(p, [x0, y, z], seed), gradient(p, [x1, y, z], seed), xs);
    let layer = |z| mix(row(y0, z), row(y1, z), ys);
    mix(layer(z0), layer(z1), zs)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Values WorldEdit 7.4.6's own classes gave: `tools/noise/Judge.java`.
    #[test]
    fn worldedits_own_values_to_the_last_bit() {
        let mut seen = [0; 3];
        for line in include_str!("../data/worldedit.tsv").lines().filter(|l| !l.starts_with('#')) {
            let f: Vec<&str> = line.split('\t').collect();
            let n = |i: usize| f64::from_bits(u64::from_str_radix(f[i], 16).expect(line));
            let whole = |i: usize| f[i].parse::<i32>().expect(line);
            let at = [n(2), n(3), n(4)];
            let (kind, got) = match f[0] {
                "perlin" => (0, perlin(whole(1), at, n(5), whole(6), n(7)).expect(line)),
                "ridgedmulti" => (1, ridged_multi(whole(1), at, n(5), whole(6))),
                _ => (2, voronoi(whole(1), at, n(5))),
            };
            let want = n(8);
            assert!(
                got.to_bits() == want.to_bits() || (got.is_nan() && want.is_nan()),
                "{line}: {got}, not {want}"
            );
            seen[kind] += 1;
        }
        assert!(seen.iter().all(|n| *n >= 300), "{seen:?}");
    }

    #[test]
    fn octaves_have_bounds() {
        let at = [0.3, 1.7, -2.4];
        assert!(perlin(1, at, 1.0, 0, 0.5).is_none() && perlin(1, at, 1.0, 31, 0.5).is_none());
        assert_eq!(ridged_multi(1, at, 1.0, 99).to_bits(), ridged_multi(1, at, 1.0, 30).to_bits());
        assert!(ridged_multi(1, at, 1.0, 0).abs() < f64::EPSILON);
    }
}
