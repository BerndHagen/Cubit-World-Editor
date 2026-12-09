//! Solid shapes placed at a block (ellipsoids, cylinders, cones and
//! pyramids, filled or hollow), the sides of a box, and lines through
//! points: the blocks of WorldEdit's `//sphere`, `//cyl`, `//pyramid`,
//! `//walls`, `//faces` and `//line`, by the rules its `EditSession` uses,
//! so a shape made in Cubit has the blocks the same command makes in the
//! game.
//!
//! - An ellipsoid of radii rx, ry, rz holds each block whose offset x, y, z
//!   from the centre has (x / (rx + 0.5))² + (y / (ry + 0.5))² + (z / (rz + 0.5))² <= 1.
//!   The half block makes a radius count whole blocks out from the centre:
//!   radius 0 is the centre block alone.
//! - A cylinder takes the same rule across, for `height` blocks up from the
//!   centre (down for a negative height, the centre included).
//! - A pyramid of size s has a level of 2s - 1 blocks square at its base and
//!   each level above one block narrower on every side: s levels.
//! - A cone narrows evenly from its base, an ellipse as the cylinder's, to
//!   its tip: level k of h holds the offsets with
//!   (x / (rx + 0.5))² + (z / (rz + 0.5))² <= ((h - k) / h)². This is Cubit's
//!   rule; WorldEdit's `//cone` came later and is not matched.
//!
//! A hollow shape keeps the blocks of the solid one that touch the outside
//! across a face: every face for an ellipsoid; the sides and the slope
//! towards the tip for a cone or pyramid, which stay open at the base; the
//! sides only for a cylinder, a tube open at both ends. For an ellipsoid
//! and a pyramid this is WorldEdit's hollow rule.

// Radii are at most a few hundred blocks: offsets and their squares are far
// inside i32 and exact in f64.
#![allow(clippy::cast_possible_truncation)]

use std::collections::HashSet;

use crate::stage::Selection;

/// The largest radius, size or height of a shape, in blocks.
pub const SHAPE_MAX: i32 = 512;

/// What kind of shape, with its measures.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ShapeKind {
    /// Radii along x, y and z; equal radii make a sphere.
    Ellipsoid { radius: [f64; 3] },
    /// Radii along x and z, and the height up from the centre block (down when negative).
    Cylinder { radius: [f64; 2], height: i32 },
    /// Radii of the base along x and z, and the height to the tip (a cone hanging down when negative).
    Cone { radius: [f64; 2], height: i32 },
    /// The half width of the base: a base of 2 * size - 1 blocks, size levels
    /// (upside down when negative).
    Pyramid { size: i32 },
}

/// A shape placed at a block: the centre of an ellipsoid, the centre of
/// the base of the others.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub kind: ShapeKind,
    pub at: [i32; 3],
    pub hollow: bool,
}

impl Shape {
    /// The smallest box holding every block of it; `None` when it has none
    /// (a height or size of zero).
    pub fn bounds(&self) -> Option<Selection> {
        let reach = |r: f64| (r.max(0.0) + 0.5).floor() as i32;
        let (lo, hi) = match self.kind {
            ShapeKind::Ellipsoid { radius } => {
                let r = radius.map(reach);
                ([-r[0], -r[1], -r[2]], r)
            }
            ShapeKind::Cylinder { radius, height } | ShapeKind::Cone { radius, height } => {
                if height == 0 {
                    return None;
                }
                let (y0, y1) = if height > 0 { (0, height - 1) } else { (height + 1, 0) };
                let (rx, rz) = (reach(radius[0]), reach(radius[1]));
                ([-rx, y0, -rz], [rx, y1, rz])
            }
            ShapeKind::Pyramid { size } => {
                if size == 0 {
                    return None;
                }
                let w = size.abs() - 1;
                let (y0, y1) = if size > 0 { (0, size - 1) } else { (size + 1, 0) };
                ([-w, y0, -w], [w, y1, w])
            }
        };
        let at = self.at;
        Some(Selection {
            min: [at[0] + lo[0], at[1] + lo[1], at[2] + lo[2]],
            max: [at[0] + hi[0], at[1] + hi[1], at[2] + hi[2]],
        })
    }

    /// Whether a block is part of it.
    pub fn contains(&self, p: [i32; 3]) -> bool {
        let d = [p[0] - self.at[0], p[1] - self.at[1], p[2] - self.at[2]];
        if !self.solid(d) {
            return false;
        }
        if !self.hollow {
            return true;
        }
        // Hollow: kept where a face looks out of the solid.
        let mut sides: Vec<[i32; 3]> = vec![[1, 0, 0], [-1, 0, 0], [0, 0, 1], [0, 0, -1]];
        match self.kind {
            ShapeKind::Ellipsoid { .. } => sides.extend([[0, 1, 0], [0, -1, 0]]),
            ShapeKind::Cylinder { .. } => {}
            ShapeKind::Cone { height: h, .. } | ShapeKind::Pyramid { size: h } => {
                sides.push([0, h.signum(), 0]);
            }
        }
        sides.iter().any(|s| !self.solid([d[0] + s[0], d[1] + s[1], d[2] + s[2]]))
    }

    /// Whether an offset from `at` is inside the solid shape.
    fn solid(&self, [x, y, z]: [i32; 3]) -> bool {
        let across = |r: [f64; 2]| {
            let (a, b) = (f64::from(x) / (r[0].max(0.0) + 0.5), f64::from(z) / (r[1].max(0.0) + 0.5));
            a * a + b * b
        };
        // The level counted from the base, and whether it is within `h` levels.
        let level = |h: i32| {
            let k = if h > 0 { y } else { -y };
            (0..h.abs()).contains(&k).then_some(k)
        };
        match self.kind {
            ShapeKind::Ellipsoid { radius } => {
                let n = [x, y, z];
                let sum: f64 = (0..3)
                    .map(|i| {
                        let v = f64::from(n[i]) / (radius[i].max(0.0) + 0.5);
                        v * v
                    })
                    .sum();
                sum <= 1.0
            }
            ShapeKind::Cylinder { radius, height } => level(height).is_some() && across(radius) <= 1.0,
            ShapeKind::Cone { radius, height } => level(height).is_some_and(|k| {
                let t = f64::from(height.abs() - k) / f64::from(height.abs());
                across(radius) <= t * t
            }),
            ShapeKind::Pyramid { size } => level(size).is_some_and(|k| {
                let w = size.abs() - 1 - k;
                x.abs() <= w && z.abs() <= w
            }),
        }
    }
}

/// The sides of a box: the four walls, or all six faces with floor and ceiling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shell {
    pub selection: Selection,
    /// With the floor and the ceiling (WorldEdit's `//faces`); without, the walls (`//walls`).
    pub faces: bool,
    /// How many blocks thick, inwards from the box's sides.
    pub thickness: u32,
}

impl Shell {
    pub fn contains(&self, p: [i32; 3]) -> bool {
        let s = &self.selection;
        if !(0..3).all(|i| (s.min[i]..=s.max[i]).contains(&p[i])) {
            return false;
        }
        let t = i64::from(self.thickness.max(1));
        let near =
            |i: usize| i64::from(p[i]) - i64::from(s.min[i]) < t || i64::from(s.max[i]) - i64::from(p[i]) < t;
        near(0) || near(2) || (self.faces && near(1))
    }
}

/// The most blocks a line is made of.
pub const LINE_MAX_BLOCKS: usize = 4_000_000;

/// The blocks of a line through `points`, segment by segment, `radius`
/// thick: WorldEdit's `//line` rule. Each segment steps one block at a time
/// along its longest axis, the other two rounded to the nearest block; a
/// radius above zero takes every block whose centre is within it of a
/// block of the line. `None` past [`LINE_MAX_BLOCKS`].
pub fn line(points: &[[i32; 3]], radius: f64) -> Option<HashSet<[i32; 3]>> {
    let mut path: Vec<[i32; 3]> = Vec::new();
    if let [only] = points {
        path.push(*only);
    }
    for w in points.windows(2) {
        let (a, b) = (w[0], w[1]);
        let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let steps = d.iter().map(|v| v.abs()).max().unwrap_or(0);
        if steps == 0 {
            path.push(a);
            continue;
        }
        for i in 0..=steps {
            let t = f64::from(i) / f64::from(steps);
            // Java's Math.round: halves up.
            let at = |k: usize| a[k] + (f64::from(d[k]) * t + 0.5).floor() as i32;
            path.push([at(0), at(1), at(2)]);
        }
        if path.len() > LINE_MAX_BLOCKS {
            return None;
        }
    }
    let mut blocks: HashSet<[i32; 3]> = HashSet::new();
    if radius <= 0.0 {
        blocks.extend(path);
        return Some(blocks);
    }
    let r = radius.ceil() as i32;
    let mut ball = Vec::new();
    for dy in -r..=r {
        for dz in -r..=r {
            for dx in -r..=r {
                if f64::from(dx * dx + dy * dy + dz * dz) <= radius * radius {
                    ball.push([dx, dy, dz]);
                }
            }
        }
    }
    for p in path {
        for o in &ball {
            blocks.insert([p[0] + o[0], p[1] + o[1], p[2] + o[2]]);
        }
        if blocks.len() > LINE_MAX_BLOCKS {
            return None;
        }
    }
    Some(blocks)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blocks(shape: &Shape) -> HashSet<[i32; 3]> {
        let b = shape.bounds().unwrap();
        let mut out = HashSet::new();
        for y in b.min[1] - 1..=b.max[1] + 1 {
            for z in b.min[2] - 1..=b.max[2] + 1 {
                for x in b.min[0] - 1..=b.max[0] + 1 {
                    if shape.contains([x, y, z]) {
                        assert!(
                            (0..3).all(|i| (b.min[i]..=b.max[i]).contains(&[x, y, z][i])),
                            "outside the bounds"
                        );
                        out.insert([x, y, z]);
                    }
                }
            }
        }
        out
    }

    /// WorldEdit's makeSphere, transcribed: the blocks it sets.
    fn worldedit_sphere(r: [f64; 3], filled: bool) -> HashSet<[i32; 3]> {
        let (rx, ry, rz) = (r[0] + 0.5, r[1] + 0.5, r[2] + 0.5);
        let len = |x: f64, y: f64, z: f64| x * x + y * y + z * z;
        let mut out = HashSet::new();
        let mut next_xn = 0.0;
        'x: for x in 0..=rx.ceil() as i32 {
            let xn = next_xn;
            next_xn = f64::from(x + 1) / rx;
            let mut next_yn = 0.0;
            'y: for y in 0..=ry.ceil() as i32 {
                let yn = next_yn;
                next_yn = f64::from(y + 1) / ry;
                let mut next_zn = 0.0;
                for z in 0..=rz.ceil() as i32 {
                    let zn = next_zn;
                    next_zn = f64::from(z + 1) / rz;
                    if len(xn, yn, zn) > 1.0 {
                        if z == 0 {
                            if y == 0 {
                                break 'x;
                            }
                            break 'y;
                        }
                        break;
                    }
                    if !filled
                        && len(next_xn, yn, zn) <= 1.0
                        && len(xn, next_yn, zn) <= 1.0
                        && len(xn, yn, next_zn) <= 1.0
                    {
                        continue;
                    }
                    for sx in [1, -1] {
                        for sy in [1, -1] {
                            for sz in [1, -1] {
                                out.insert([sx * x, sy * y, sz * z]);
                            }
                        }
                    }
                }
            }
        }
        out
    }

    #[test]
    fn spheres_and_ellipsoids_have_worldedits_blocks() {
        for r in [[0.0, 0.0, 0.0], [1.0, 1.0, 1.0], [3.0, 3.0, 3.0], [4.5, 2.0, 7.0], [10.0, 10.0, 10.0]] {
            for hollow in [false, true] {
                let shape = Shape { kind: ShapeKind::Ellipsoid { radius: r }, at: [0, 0, 0], hollow };
                assert_eq!(blocks(&shape), worldedit_sphere(r, !hollow), "radius {r:?}, hollow {hollow}");
            }
        }
        let r2 = Shape { kind: ShapeKind::Ellipsoid { radius: [2.0; 3] }, at: [5, 64, -3], hollow: false };
        // Every block within 2.5 of the centre: 81 (Cubit's brush, which counts
        // centres within the radius itself, paints 33 at radius 2).
        assert_eq!(blocks(&r2).len(), 81);
    }

    #[test]
    fn a_cylinder_is_a_tube_when_hollow() {
        let solid = Shape {
            kind: ShapeKind::Cylinder { radius: [2.0, 2.0], height: 3 },
            at: [0, 10, 0],
            hollow: false,
        };
        let disc = blocks(&solid).iter().filter(|p| p[1] == 10).count();
        assert_eq!(disc, 21, "radius 2 across: 21 blocks, as //cyl stone 2 1");
        assert_eq!(blocks(&solid).len(), 63);
        let tube = Shape { hollow: true, ..solid };
        assert_eq!(blocks(&tube).iter().filter(|p| p[1] == 10).count(), 12, "only the ring");
        assert!(!tube.contains([0, 10, 0]) && !tube.contains([0, 12, 0]), "open at both ends");
        let down = Shape {
            kind: ShapeKind::Cylinder { radius: [0.0, 0.0], height: -3 },
            at: [0, 10, 0],
            hollow: false,
        };
        assert_eq!(blocks(&down), HashSet::from([[0, 10, 0], [0, 9, 0], [0, 8, 0]]));
    }

    #[test]
    fn a_pyramid_narrows_one_block_a_level() {
        let p = Shape { kind: ShapeKind::Pyramid { size: 3 }, at: [0, 0, 0], hollow: false };
        let b = blocks(&p);
        let per_level: Vec<usize> = (0..3).map(|y| b.iter().filter(|q| q[1] == y).count()).collect();
        assert_eq!(per_level, [25, 9, 1]);
        let hollow = blocks(&Shape { hollow: true, ..p });
        let rings: Vec<usize> = (0..3).map(|y| hollow.iter().filter(|q| q[1] == y).count()).collect();
        assert_eq!(rings, [16, 8, 1], "WorldEdit's hollow pyramid: each level's ring, the tip");
        let upside_down = blocks(&Shape { kind: ShapeKind::Pyramid { size: -3 }, ..p });
        assert_eq!(upside_down.iter().filter(|q| q[1] == 0).count(), 25);
        assert_eq!(upside_down.iter().filter(|q| q[1] == -2).count(), 1);
    }

    #[test]
    fn a_cone_ends_in_a_tip_and_its_hollow_form_has_no_gaps() {
        let cone =
            Shape { kind: ShapeKind::Cone { radius: [6.0, 6.0], height: 4 }, at: [0, 0, 0], hollow: false };
        let solid = blocks(&cone);
        let widths: Vec<i32> = (0..4)
            .map(|y| solid.iter().filter(|q| q[1] == y && q[2] == 0).map(|q| q[0]).max().unwrap())
            .collect();
        assert!(widths.windows(2).all(|w| w[0] > w[1]), "narrower each level: {widths:?}");
        // Hollow: every solid block has a hollow block above it or beside it
        // on its way out, so no light passes through the slope.
        let shell = blocks(&Shape { hollow: true, ..cone });
        for p in &solid {
            let up = [p[0], p[1] + 1, p[2]];
            if !solid.contains(&up) {
                assert!(shell.contains(p), "{p:?} looks up out of the cone");
            }
        }
    }

    #[test]
    fn walls_and_faces_of_a_box() {
        let s = Selection { min: [0, 0, 0], max: [4, 3, 4] };
        let count = |shell: Shell| {
            let mut n = 0;
            for y in -1..=4 {
                for z in -1..=5 {
                    for x in -1..=5 {
                        n += usize::from(shell.contains([x, y, z]));
                    }
                }
            }
            n
        };
        assert_eq!(
            count(Shell { selection: s, faces: false, thickness: 1 }),
            16 * 4,
            "a ring of 16, four high"
        );
        assert_eq!(count(Shell { selection: s, faces: true, thickness: 1 }), 16 * 2 + 25 * 2);
        assert_eq!(count(Shell { selection: s, faces: false, thickness: 2 }), (25 - 1) * 4);
    }

    #[test]
    fn lines_step_along_the_longest_axis() {
        let l = line(&[[0, 0, 0], [4, 2, 0]], 0.0).unwrap();
        let expected = HashSet::from([[0, 0, 0], [1, 1, 0], [2, 1, 0], [3, 2, 0], [4, 2, 0]]);
        assert_eq!(l, expected, "y rounded halves up, as Java's Math.round");
        let thick = line(&[[0, 0, 0], [10, 0, 0]], 1.0).unwrap();
        assert_eq!(thick.len(), 11 + 4 * 11 + 2, "a radius of one adds the four sides and the two ends");
        let corner = line(&[[0, 0, 0], [3, 0, 0], [3, 0, 3]], 0.0).unwrap();
        assert_eq!(corner.len(), 7, "the corner block once");
    }
}
