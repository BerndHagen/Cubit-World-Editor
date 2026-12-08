//! Regions: the blocks an operation works on. A box, a polygon drawn on the
//! ground and extruded between two heights (lasso), brush strokes (a brush,
//! or with the smallest radius a pencil), or an exact set of blocks (the
//! magic wand).
//!
//! An operation visits the chunks of a region's bounds and, in each, asks a
//! [`ChunkTest`] built once for that chunk whether a block is inside, so the
//! test costs little per block whatever the shape.

// Narrowing here is of radii and offsets within a chunk (0 to 255) or a
// brush's reach, far inside i32.
#![allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_possible_wrap)]

use std::collections::HashSet;
use std::sync::Arc;

use crate::stage::Selection;

/// The shape of a brush's tip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BrushShape {
    /// Every block whose centre is within the radius of the stroke.
    Sphere,
    /// Within the radius across, and `height` blocks tall, centred on the stroke.
    Cylinder { height: u32 },
    /// Within the radius along every axis.
    Cube,
}

/// The blocks an operation works on.
#[derive(Clone, Debug, PartialEq)]
pub enum Region {
    Box(Selection),
    /// A polygon of block columns, corners in order (x, z), from `min_y` to `max_y`.
    Prism {
        points: Vec<[i32; 2]>,
        min_y: i32,
        max_y: i32,
    },
    /// The blocks a brush covers along a stroke through these block
    /// positions, segment by segment, so a quick stroke leaves no gaps.
    Brush {
        points: Vec<[i32; 3]>,
        radius: f64,
        shape: BrushShape,
    },
    /// Exactly these blocks.
    Blocks(Arc<HashSet<[i32; 3]>>),
}

impl Region {
    /// The smallest box holding every block of the region; `None` when it has none.
    pub fn bounds(&self) -> Option<Selection> {
        match self {
            Self::Box(s) => Some(*s),
            Self::Prism { points, min_y, max_y } => {
                let (x0, x1) = (points.iter().map(|p| p[0]).min()?, points.iter().map(|p| p[0]).max()?);
                let (z0, z1) = (points.iter().map(|p| p[1]).min()?, points.iter().map(|p| p[1]).max()?);
                Some(Selection::between([x0, *min_y, z0], [x1, *max_y, z1]))
            }
            Self::Brush { points, radius, shape } => {
                let r = radius.ceil() as i32;
                let ry = match shape {
                    BrushShape::Cylinder { height } => i32::try_from(*height / 2).unwrap_or(i32::MAX),
                    _ => r,
                };
                let lo = |i: usize| points.iter().map(|p| p[i]).min();
                let hi = |i: usize| points.iter().map(|p| p[i]).max();
                Some(Selection::between(
                    [lo(0)? - r, lo(1)? - ry, lo(2)? - r],
                    [hi(0)? + r, hi(1)? + ry, hi(2)? + r],
                ))
            }
            Self::Blocks(set) => {
                let mut it = set.iter();
                let first = *it.next()?;
                let (mut min, mut max) = (first, first);
                for p in it {
                    for i in 0..3 {
                        min[i] = min[i].min(p[i]);
                        max[i] = max[i].max(p[i]);
                    }
                }
                Some(Selection { min, max })
            }
        }
    }

    /// Whether a block is inside. For many blocks, [`Region::chunk_test`] is faster.
    pub fn contains(&self, p: [i32; 3]) -> bool {
        self.chunk_test(p[0].div_euclid(16), p[2].div_euclid(16)).contains(p)
    }

    /// A test for the blocks of one chunk.
    pub fn chunk_test(&self, cx: i32, cz: i32) -> ChunkTest {
        match self {
            Self::Box(s) => ChunkTest::Box(*s),
            Self::Prism { points, .. } if points.is_empty() => ChunkTest::Nothing,
            Self::Prism { points, min_y, max_y } => {
                let mut columns = [false; 256];
                for (i, inside) in columns.iter_mut().enumerate() {
                    let x = cx * 16 + (i % 16) as i32;
                    let z = cz * 16 + (i / 16) as i32;
                    *inside = in_polygon(points, x, z);
                }
                ChunkTest::Columns { columns: Box::new(columns), min_y: *min_y, max_y: *max_y, cx, cz }
            }
            Self::Brush { points, radius, shape } => {
                let Some(b) = self.bounds() else { return ChunkTest::Nothing };
                // Only the segments that come near the chunk.
                let reach = radius.ceil() as i32 + 1;
                let segments: Vec<([f64; 3], [f64; 3])> = if points.len() == 1 {
                    vec![(centre(points[0]), centre(points[0]))]
                } else {
                    points.windows(2).map(|w| (centre(w[0]), centre(w[1]))).collect()
                };
                let segments: Vec<_> = segments
                    .into_iter()
                    .filter(|(a, b)| {
                        let pa = a.map(|v| v.floor() as i32);
                        let pb = b.map(|v| v.floor() as i32);
                        // A segment's box comes near the chunk.
                        let lo = [pa[0].min(pb[0]), 0, pa[2].min(pb[2])];
                        let hi = [pa[0].max(pb[0]), 0, pa[2].max(pb[2])];
                        hi[0] + reach >= cx * 16
                            && lo[0] - reach <= cx * 16 + 15
                            && hi[2] + reach >= cz * 16
                            && lo[2] - reach <= cz * 16 + 15
                    })
                    .collect();
                if segments.is_empty() {
                    return ChunkTest::Nothing;
                }
                ChunkTest::Brush { segments, radius: *radius, shape: *shape, bounds: b }
            }
            Self::Blocks(set) => ChunkTest::Blocks(Arc::clone(set)),
        }
    }
}

fn centre(p: [i32; 3]) -> [f64; 3] {
    p.map(|v| f64::from(v) + 0.5)
}

/// Whether the centre of column x, z lies in the polygon, or on its edge.
fn in_polygon(points: &[[i32; 2]], x: i32, z: i32) -> bool {
    if points.len() < 3 {
        // A point or a line: its own columns.
        return points.windows(2).any(|w| on_segment(w[0], w[1], x, z)) || points.contains(&[x, z]);
    }
    let (px, pz) = (f64::from(x) + 0.5, f64::from(z) + 0.5);
    let mut inside = false;
    let n = points.len();
    for i in 0..n {
        let (a, b) = (points[i], points[(i + 1) % n]);
        if on_segment(a, b, x, z) {
            return true;
        }
        let (ax, az) = (f64::from(a[0]) + 0.5, f64::from(a[1]) + 0.5);
        let (bx, bz) = (f64::from(b[0]) + 0.5, f64::from(b[1]) + 0.5);
        if (az > pz) != (bz > pz) && px < (bx - ax) * (pz - az) / (bz - az) + ax {
            inside = !inside;
        }
    }
    inside
}

/// Whether column x, z is one a line between two corners passes through.
fn on_segment(a: [i32; 2], b: [i32; 2], x: i32, z: i32) -> bool {
    let (ax, az, bx, bz) = (f64::from(a[0]), f64::from(a[1]), f64::from(b[0]), f64::from(b[1]));
    let (px, pz) = (f64::from(x), f64::from(z));
    if px < ax.min(bx) - 0.5 || px > ax.max(bx) + 0.5 || pz < az.min(bz) - 0.5 || pz > az.max(bz) + 0.5 {
        return false;
    }
    let (dx, dz) = (bx - ax, bz - az);
    let len = (dx * dx + dz * dz).sqrt();
    if len == 0.0 {
        return a == [x, z];
    }
    // Within half a block of the line.
    ((px - ax) * dz - (pz - az) * dx).abs() / len <= 0.5
}

/// Whether blocks of one chunk are in a region; see [`Region::chunk_test`].
#[derive(Clone, Debug)]
pub enum ChunkTest {
    Nothing,
    Box(Selection),
    Columns { columns: Box<[bool; 256]>, min_y: i32, max_y: i32, cx: i32, cz: i32 },
    Brush { segments: Vec<([f64; 3], [f64; 3])>, radius: f64, shape: BrushShape, bounds: Selection },
    Blocks(Arc<HashSet<[i32; 3]>>),
}

impl ChunkTest {
    /// Whether no block of the chunk can be inside, so the chunk need not be read.
    pub fn is_empty(&self) -> bool {
        matches!(self, Self::Nothing)
    }

    pub fn contains(&self, p @ [x, y, z]: [i32; 3]) -> bool {
        match self {
            Self::Nothing => false,
            Self::Box(s) => (0..3).all(|i| (s.min[i]..=s.max[i]).contains(&p[i])),
            Self::Columns { columns, min_y, max_y, cx, cz } => {
                let (lx, lz) = (x - cx * 16, z - cz * 16);
                (*min_y..=*max_y).contains(&y)
                    && (0..16).contains(&lx)
                    && (0..16).contains(&lz)
                    && columns[(lz * 16 + lx) as usize]
            }
            Self::Brush { segments, radius, shape, bounds } => {
                if !(0..3).all(|i| (bounds.min[i]..=bounds.max[i]).contains(&p[i])) {
                    return false;
                }
                let c = centre(p);
                segments.iter().any(|(a, b)| {
                    let q = closest(*a, *b, c);
                    let d = [c[0] - q[0], c[1] - q[1], c[2] - q[2]];
                    match shape {
                        BrushShape::Sphere => {
                            d[0] * d[0] + d[1] * d[1] + d[2] * d[2] <= radius * radius + 1e-9
                        }
                        BrushShape::Cylinder { height } => {
                            d[0] * d[0] + d[2] * d[2] <= radius * radius + 1e-9
                                && d[1].abs() <= f64::from(*height) / 2.0
                        }
                        BrushShape::Cube => d.iter().all(|v| v.abs() <= *radius + 1e-9),
                    }
                })
            }
            Self::Blocks(set) => set.contains(&p),
        }
    }
}

/// The point of segment a-b nearest to p.
fn closest(a: [f64; 3], b: [f64; 3], p: [f64; 3]) -> [f64; 3] {
    let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let len2 = ab[0] * ab[0] + ab[1] * ab[1] + ab[2] * ab[2];
    if len2 == 0.0 {
        return a;
    }
    let t = (((p[0] - a[0]) * ab[0] + (p[1] - a[1]) * ab[1] + (p[2] - a[2]) * ab[2]) / len2).clamp(0.0, 1.0);
    [a[0] + ab[0] * t, a[1] + ab[1] * t, a[2] + ab[2] * t]
}

/// The edges of the surface of a set of blocks, where it turns a corner,
/// as segments between block corners, each the longest run along its axis:
/// what outlines a magic wand selection. An edge is drawn where one or
/// three of the four blocks around it are in the set, or two diagonal ones;
/// flat surfaces and the inside draw nothing. `None` when the outline would
/// take more than `limit` segments.
pub fn outline(blocks: &HashSet<[i32; 3]>, limit: usize) -> Option<Vec<[[i32; 3]; 2]>> {
    let across = |axis: usize| match axis {
        0 => (1, 2),
        1 => (0, 2),
        _ => (0, 1),
    };
    // Unit edges, by axis and their lower corner.
    let mut edges: HashSet<(usize, [i32; 3])> = HashSet::with_capacity(blocks.len() * 3);
    for &b in blocks {
        for axis in 0..3 {
            let (u, v) = across(axis);
            for (du, dv) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let mut c = b;
                c[u] += du;
                c[v] += dv;
                edges.insert((axis, c));
            }
        }
    }
    // The visible ones, gathered into lines along their axis.
    let mut lines: std::collections::HashMap<(usize, i32, i32), Vec<i32>> = std::collections::HashMap::new();
    for (axis, c) in edges {
        let (u, v) = across(axis);
        let at = |du: i32, dv: i32| {
            let mut p = c;
            p[u] += du;
            p[v] += dv;
            blocks.contains(&p)
        };
        let (a, b, d, e) = (at(-1, -1), at(0, -1), at(-1, 0), at(0, 0));
        let n = usize::from(a) + usize::from(b) + usize::from(d) + usize::from(e);
        if n == 1 || n == 3 || (n == 2 && a == e) {
            lines.entry((axis, c[u], c[v])).or_default().push(c[axis]);
        }
    }
    let mut out = Vec::new();
    for ((axis, cu, cv), mut starts) in lines {
        starts.sort_unstable();
        let (u, v) = across(axis);
        let corner = |w: i32| {
            let mut p = [0; 3];
            p[axis] = w;
            p[u] = cu;
            p[v] = cv;
            p
        };
        let mut run = starts[0];
        for i in 1..=starts.len() {
            if i == starts.len() || starts[i] != starts[i - 1] + 1 {
                out.push([corner(run), corner(starts[i - 1] + 1)]);
                if out.len() > limit {
                    return None;
                }
                if i < starts.len() {
                    run = starts[i];
                }
            }
        }
    }
    out.sort_unstable();
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(r: &Region) -> usize {
        let b = r.bounds().unwrap();
        let mut n = 0;
        for x in b.min[0]..=b.max[0] {
            for y in b.min[1]..=b.max[1] {
                for z in b.min[2]..=b.max[2] {
                    n += usize::from(r.contains([x, y, z]));
                }
            }
        }
        n
    }

    #[test]
    fn a_square_prism_is_its_box() {
        let r = Region::Prism { points: vec![[0, 0], [3, 0], [3, 3], [0, 3]], min_y: 1, max_y: 2 };
        assert_eq!(count(&r), 4 * 4 * 2);
        // A triangle holds its edges and the inside.
        let t = Region::Prism { points: vec![[0, 0], [4, 0], [0, 4]], min_y: 0, max_y: 0 };
        assert!(t.contains([0, 0, 0]) && t.contains([4, 0, 0]) && t.contains([1, 0, 1]));
        assert!(!t.contains([4, 0, 4]));
    }

    #[test]
    fn a_pencil_stroke_is_one_block_wide_without_gaps() {
        let r = Region::Brush { points: vec![[0, 0, 0], [10, 0, 0]], radius: 0.5, shape: BrushShape::Sphere };
        assert_eq!(count(&r), 11);
        let diagonal =
            Region::Brush { points: vec![[0, 0, 0], [5, 0, 5]], radius: 0.5, shape: BrushShape::Sphere };
        for i in 0..=5 {
            assert!(diagonal.contains([i, 0, i]));
        }
    }

    #[test]
    fn brush_tips_have_their_shapes() {
        let sphere = Region::Brush { points: vec![[0, 0, 0]], radius: 2.0, shape: BrushShape::Sphere };
        assert!(sphere.contains([2, 0, 0]) && !sphere.contains([2, 2, 0]));
        let cube = Region::Brush { points: vec![[0, 0, 0]], radius: 2.0, shape: BrushShape::Cube };
        assert_eq!(count(&cube), 125);
        let cylinder = Region::Brush {
            points: vec![[0, 10, 0]],
            radius: 1.0,
            shape: BrushShape::Cylinder { height: 4 },
        };
        assert!(
            cylinder.contains([0, 12, 0]) && !cylinder.contains([0, 13, 0]) && !cylinder.contains([1, 10, 1])
        );
    }

    #[test]
    fn a_block_set_is_exactly_its_blocks_across_chunks() {
        let set: HashSet<[i32; 3]> = [[0, 0, 0], [-1, 5, 20], [33, 2, -7]].into_iter().collect();
        let r = Region::Blocks(Arc::new(set));
        assert_eq!(r.bounds().unwrap(), Selection { min: [-1, 0, -7], max: [33, 5, 20] });
        assert!(r.contains([-1, 5, 20]) && !r.contains([0, 1, 0]));
    }

    #[test]
    fn a_box_of_blocks_is_outlined_by_its_twelve_edges() {
        let set: HashSet<[i32; 3]> =
            (0..2).flat_map(|x| (0..3).flat_map(move |y| (0..4).map(move |z| [x, y, z]))).collect();
        let lines = outline(&set, 100).unwrap();
        assert_eq!(lines.len(), 12, "{lines:?}");
        assert!(lines.contains(&[[0, 0, 0], [2, 0, 0]]));
        assert!(lines.contains(&[[2, 0, 4], [2, 3, 4]]));
    }

    #[test]
    fn an_l_and_two_blocks_touching_at_an_edge_show_their_corners() {
        // An L of three blocks on the ground: six corners, each with an
        // upright, and its six sides at the bottom and at the top.
        let l: HashSet<[i32; 3]> = [[0, 0, 0], [1, 0, 0], [0, 0, 1]].into_iter().collect();
        assert_eq!(outline(&l, 100).unwrap().len(), 18);
        // Two blocks meeting along an edge: that edge is drawn once, as both blocks' corner.
        let diagonal: HashSet<[i32; 3]> = [[0, 0, 0], [1, 1, 0]].into_iter().collect();
        let lines = outline(&diagonal, 100).unwrap();
        assert_eq!(lines.iter().filter(|l| **l == [[1, 1, 0], [1, 1, 1]]).count(), 1);
        // 24 unit edges, one shared; four pairs lie on one line (along x at
        // y 1, along y at x 1) and merge.
        assert_eq!(lines.len(), 19, "{lines:?}");
        assert!(outline(&diagonal, 5).is_none(), "over the limit");
    }
}
