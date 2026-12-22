//! Regions: the blocks an operation works on. A box, a polygon drawn on the
//! ground and extruded between two heights (lasso), brush strokes (a brush,
//! or with the smallest radius a pencil), an exact set of blocks (the magic
//! wand, a line), a shape placed at a block, the sides of a box, an ellipsoid
//! or a cylinder inscribed in a box, the convex hull of blocks, several of
//! these at once, or what a formula takes of one.
//!
//! An operation visits the chunks of a region's bounds and, in each, asks a
//! [`ChunkTest`] built once for that chunk whether a block is inside, so the
//! test costs little per block whatever the shape.

// Narrowing here is of radii and offsets within a chunk (0 to 255) or a
// brush's reach, far inside i32.
#![allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_possible_wrap)]

use std::collections::HashSet;
use std::sync::Arc;

use crate::formula::Formula;
use crate::hull::Hull;
use crate::shape::{Shape, Shell};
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

/// What a box selection holds of its box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Inscribed {
    /// The ellipsoid that touches the box's six sides.
    Ellipsoid,
    /// The upright cylinder that touches its four walls, as high as the box.
    Cylinder,
}

impl Inscribed {
    /// Whether a block of `s` is in the form inscribed in it: its centre's
    /// distances from the box's, each a share of half the box's length, have
    /// squares that sum to 1 at most. For a box of 2 r + 1 blocks that is
    /// `(x / (r + 0.5))^2 + ... <= 1`, WorldEdit's rule for its ellipsoid and
    /// cylinder selections of radius r.
    fn contains(self, s: &Selection, p: [i32; 3]) -> bool {
        if !(0..3).all(|i| (s.min[i]..=s.max[i]).contains(&p[i])) {
            return false;
        }
        let part = |i: usize| {
            // Twice the offset from the box's centre, over its length.
            let twice = 2 * i64::from(p[i]) - i64::from(s.min[i]) - i64::from(s.max[i]);
            let size = i64::from(s.max[i]) - i64::from(s.min[i]) + 1;
            #[allow(clippy::cast_precision_loss)] // Worlds are 60 million blocks across.
            let share = twice as f64 / size as f64;
            share * share
        };
        match self {
            Self::Ellipsoid => part(0) + part(1) + part(2) <= 1.0,
            Self::Cylinder => part(0) + part(2) <= 1.0,
        }
    }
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
    /// An ellipsoid, cylinder, cone or pyramid, filled or hollow.
    Shape(Shape),
    /// The walls or all faces of a box.
    Shell(Shell),
    /// An ellipsoid or a cylinder inscribed in a box.
    Inscribed(Selection, Inscribed),
    /// The convex hull of blocks.
    Convex(Arc<Hull>),
    /// The blocks of any of these.
    Union(Vec<Region>),
    /// The blocks of a region a formula takes.
    Formula(Arc<Formula>, Box<Region>),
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
            Self::Shape(shape) => shape.bounds(),
            Self::Shell(shell) => Some(shell.selection),
            Self::Inscribed(s, _) => Some(*s),
            Self::Convex(hull) => Some(hull.bounds()),
            Self::Formula(_, within) => within.bounds(),
            Self::Union(parts) => parts.iter().filter_map(Self::bounds).reduce(|a, b| Selection {
                min: [0, 1, 2].map(|i| a.min[i].min(b.min[i])),
                max: [0, 1, 2].map(|i| a.max[i].max(b.max[i])),
            }),
        }
    }

    /// Whether a formula of it looks at the world's blocks or at those it
    /// sets, so that only a stage can tell which it holds.
    pub fn asks(&self) -> bool {
        match self {
            Self::Formula(f, within) => f.asks() || f.numbered() || within.asks(),
            Self::Union(parts) => parts.iter().any(Self::asks),
            _ => false,
        }
    }

    /// Whether a block is inside. For many blocks, [`Region::chunk_test`] is faster.
    pub fn contains(&self, p: [i32; 3]) -> bool {
        self.chunk_test(p[0].div_euclid(16), p[2].div_euclid(16)).contains(p)
    }

    /// Whether the region reaches a chunk: its bounds cover the chunk's
    /// columns and, for a polygon, one of them is inside. Other shapes reach
    /// every chunk their bounds cover, so a caller keeping what the region
    /// reaches keeps a little more, never less.
    pub fn reaches_chunk(&self, cx: i32, cz: i32) -> bool {
        if let Self::Union(parts) = self {
            return parts.iter().any(|p| p.reaches_chunk(cx, cz));
        }
        let Some(b) = self.bounds() else { return false };
        let covers = (b.min[0].div_euclid(16)..=b.max[0].div_euclid(16)).contains(&cx)
            && (b.min[2].div_euclid(16)..=b.max[2].div_euclid(16)).contains(&cz);
        covers
            && match self.chunk_test(cx, cz) {
                ChunkTest::Nothing => false,
                ChunkTest::Columns { columns, .. } => columns.iter().any(|&c| c),
                _ => true,
            }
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
            Self::Shape(shape) => match shape.bounds() {
                Some(b) if touches(b, cx, cz) => ChunkTest::Shape(*shape),
                _ => ChunkTest::Nothing,
            },
            Self::Shell(shell) if touches(shell.selection, cx, cz) => ChunkTest::Shell(*shell),
            Self::Shell(_) => ChunkTest::Nothing,
            Self::Inscribed(s, form) if touches(*s, cx, cz) => ChunkTest::Inscribed(*s, *form),
            Self::Inscribed(..) => ChunkTest::Nothing,
            Self::Convex(hull) if touches(hull.bounds(), cx, cz) => ChunkTest::Convex(Arc::clone(hull)),
            Self::Convex(_) => ChunkTest::Nothing,
            Self::Formula(formula, within) => match within.chunk_test(cx, cz) {
                ChunkTest::Nothing => ChunkTest::Nothing,
                test => ChunkTest::Formula(Arc::clone(formula), Box::new(test)),
            },
            Self::Union(parts) => {
                // Only the parts that come into the chunk.
                let mut tests: Vec<ChunkTest> = parts
                    .iter()
                    .filter(|p| p.bounds().is_some_and(|b| touches(b, cx, cz)))
                    .map(|p| p.chunk_test(cx, cz))
                    .filter(|t| !t.is_empty())
                    .collect();
                match tests.len() {
                    0 => ChunkTest::Nothing,
                    1 => tests.remove(0),
                    _ => ChunkTest::Any(tests),
                }
            }
        }
    }
}

/// Whether a box reaches into a chunk.
pub(crate) fn touches(b: Selection, cx: i32, cz: i32) -> bool {
    b.max[0] >= cx * 16 && b.min[0] <= cx * 16 + 15 && b.max[2] >= cz * 16 && b.min[2] <= cz * 16 + 15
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
    Shape(Shape),
    Shell(Shell),
    Inscribed(Selection, Inscribed),
    Convex(Arc<Hull>),
    Any(Vec<ChunkTest>),
    Formula(Arc<Formula>, Box<ChunkTest>),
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
            Self::Shape(shape) => shape.contains(p),
            Self::Shell(shell) => shell.contains(p),
            Self::Inscribed(s, form) => form.contains(s, p),
            Self::Convex(hull) => hull.contains(p),
            Self::Formula(formula, within) => within.contains(p) && formula.contains(p),
            Self::Any(tests) => tests.iter().any(|t| t.contains(p)),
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

/// One segment of an outline: from one block corner to another.
pub type Segment = [[i32; 3]; 2];

/// An edge of an outline: a segment, and which way is out of the blocks
/// across it (-1, 0 or 1 on each of the two axes across the edge, 0 along
/// it), for a view to draw it just outside the faces it lies on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Edge {
    pub segment: Segment,
    pub outward: [i8; 3],
}

/// The edges of the surface of a set of blocks, where it turns a corner,
/// as segments between block corners, each the longest run along its axis:
/// what outlines a magic wand selection. An edge is drawn where one or
/// three of the four blocks around it are in the set, or two diagonal ones;
/// flat surfaces and the inside draw nothing. `None` when the outline would
/// take more than `limit` segments.
pub fn outline(blocks: &HashSet<[i32; 3]>, limit: usize) -> Option<Vec<Edge>> {
    let occupancy = Occupancy::new(blocks);
    edges(blocks.iter().copied(), &occupancy, limit)
}

/// The finest outline of a set of blocks that takes at most `limit`
/// segments, and its step: the outline of the set itself (step 1), or else
/// of the cells of 2, 4, 8 ... up to 64 blocks a side that hold a block of
/// it, which encloses every block with fewer edges. `None` for an empty
/// set, and when even 64-block cells take too many.
pub fn fitted_outline(blocks: &HashSet<[i32; 3]>, limit: usize) -> Option<(Vec<Edge>, i32)> {
    if blocks.is_empty() {
        return None;
    }
    if let Some(lines) = outline(blocks, limit) {
        return Some((lines, 1));
    }
    let mut step = 2;
    while step <= 64 {
        let cells: HashSet<[i32; 3]> = blocks.iter().map(|b| b.map(|v| v.div_euclid(step))).collect();
        if let Some(lines) = outline(&cells, limit) {
            let scaled =
                lines.into_iter().map(|e| Edge { segment: e.segment.map(|c| c.map(|v| v * step)), ..e });
            return Some((scaled.collect(), step));
        }
        step *= 2;
    }
    None
}

/// The most columns a lasso is outlined from.
const PRISM_COLUMNS: i64 = 1 << 24;

/// The outline of a lasso: the edges of exactly the columns it selects
/// (the same rule as [`Region::Prism`]) at its lowest and highest heights,
/// and uprights only where its corners are (a slanted side would otherwise
/// stand an upright on every step), fitted to `limit` segments as
/// [`fitted_outline`] does. `None` without corners, past 16 million
/// columns, and when no step fits.
pub fn prism_outline(points: &[[i32; 2]], min_y: i32, max_y: i32, limit: usize) -> Option<(Vec<Edge>, i32)> {
    let region = Region::Prism { points: points.to_vec(), min_y: 0, max_y: 0 };
    let b = region.bounds()?;
    let area =
        (i64::from(b.max[0]) - i64::from(b.min[0]) + 1) * (i64::from(b.max[2]) - i64::from(b.min[2]) + 1);
    if area > PRISM_COLUMNS {
        return None;
    }
    // The columns, one block tall at y 0.
    let mut columns = HashSet::new();
    for cz in b.min[2].div_euclid(16)..=b.max[2].div_euclid(16) {
        for cx in b.min[0].div_euclid(16)..=b.max[0].div_euclid(16) {
            let test = region.chunk_test(cx, cz);
            for z in (cz * 16).max(b.min[2])..=(cz * 16 + 15).min(b.max[2]) {
                for x in (cx * 16).max(b.min[0])..=(cx * 16 + 15).min(b.max[0]) {
                    if test.contains([x, 0, z]) {
                        columns.insert([x, 0, z]);
                    }
                }
            }
        }
    }
    let (edges, step) = fitted_outline(&columns, limit)?;
    // The cells (columns at step 1) the corners are in; an upright stays
    // where one of the four cells around it holds a corner.
    let corners: HashSet<[i32; 2]> = points.iter().map(|p| p.map(|v| v.div_euclid(step))).collect();
    let at_corner = |[x, _, z]: [i32; 3]| {
        let (cx, cz) = (x.div_euclid(step), z.div_euclid(step));
        [[cx - 1, cz - 1], [cx, cz - 1], [cx - 1, cz], [cx, cz]].iter().any(|c| corners.contains(c))
    };
    // Stretched from one block (or cell) tall to the lasso's heights.
    let height = |y: i32| if y == 0 { min_y } else { max_y + 1 };
    let stretched = edges
        .into_iter()
        .filter(|e| e.segment[0][1] == e.segment[1][1] || at_corner(e.segment[0]))
        .map(|e| Edge { segment: e.segment.map(|[x, y, z]| [x, height(y), z]), ..e });
    Some((stretched.collect(), step))
}

/// Which blocks are in a set: one bit per block of its bounds when they
/// are small enough (a lookup then costs a shift), else the set itself.
enum Occupancy<'a> {
    Bits { min: [i32; 3], size: [i64; 3], bits: Vec<u64> },
    Set(&'a HashSet<[i32; 3]>),
}

/// The most bits a set's bounds are mapped with: 32 MiB.
const OCCUPANCY_BITS: i64 = 1 << 28;

impl<'a> Occupancy<'a> {
    fn new(blocks: &'a HashSet<[i32; 3]>) -> Self {
        let Some(first) = blocks.iter().next() else { return Self::Set(blocks) };
        let (mut min, mut max) = (*first, *first);
        for b in blocks {
            for k in 0..3 {
                min[k] = min[k].min(b[k]);
                max[k] = max[k].max(b[k]);
            }
        }
        let size = [0, 1, 2].map(|k| i64::from(max[k]) - i64::from(min[k]) + 1);
        let volume = size[0].checked_mul(size[1]).and_then(|v| v.checked_mul(size[2]));
        if volume.is_none_or(|v| v > OCCUPANCY_BITS) {
            return Self::Set(blocks);
        }
        let mut occupancy =
            Self::Bits { min, size, bits: vec![0; (volume.unwrap_or(0) as u64).div_ceil(64) as usize] };
        if let Self::Bits { bits, .. } = &mut occupancy {
            for b in blocks {
                let i = Self::index(min, size, *b).unwrap_or(0);
                bits[(i / 64) as usize] |= 1 << (i % 64);
            }
        }
        occupancy
    }

    fn index(min: [i32; 3], size: [i64; 3], p: [i32; 3]) -> Option<i64> {
        let d = [0, 1, 2].map(|k| i64::from(p[k]) - i64::from(min[k]));
        if (0..3).any(|k| d[k] < 0 || d[k] >= size[k]) {
            return None;
        }
        Some((d[1] * size[2] + d[2]) * size[0] + d[0])
    }

    fn contains(&self, p: [i32; 3]) -> bool {
        match self {
            Self::Bits { min, size, bits } => {
                Self::index(*min, *size, p).is_some_and(|i| bits[(i / 64) as usize] & (1 << (i % 64)) != 0)
            }
            Self::Set(set) => set.contains(&p),
        }
    }
}

/// The outline of `blocks`, each of which `occupancy` holds. Each unit
/// edge is looked at by one block only, the first of the four around it in
/// the set, so no edge is gathered twice and nothing but the blocks is
/// visited.
fn edges(
    blocks: impl Iterator<Item = [i32; 3]>,
    occupancy: &Occupancy<'_>,
    limit: usize,
) -> Option<Vec<Edge>> {
    // The two axes across an edge along `axis`.
    const ACROSS: [(usize, usize); 3] = [(1, 2), (0, 2), (0, 1)];
    // The four blocks around an edge, as offsets across it from its corner.
    const AROUND: [(i32, i32); 4] = [(-1, -1), (0, -1), (-1, 0), (0, 0)];
    // Visible unit edges: axis, the corner across it, which way is out
    // across it, and where along it the edge starts.
    let mut unit: Vec<(u8, i32, i32, i8, i8, i32)> = Vec::new();
    // Past this many unit edges the segments they merge into exceed any
    // sensible limit too; stop early rather than gather them all.
    let cap = limit.saturating_mul(64);
    for b in blocks {
        for (axis, &(u, v)) in ACROSS.iter().enumerate() {
            for (du, dv) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                // The edge's corner, and which of the four around it this block is.
                let (cu, cv) = (b[u] + du, b[v] + dv);
                let own = AROUND.iter().position(|&o| o == (-du, -dv)).unwrap_or(0);
                let at = |(ou, ov): (i32, i32)| {
                    let mut p = b;
                    p[u] = cu + ou;
                    p[v] = cv + ov;
                    occupancy.contains(p)
                };
                if AROUND[..own].iter().any(|&o| at(o)) {
                    continue;
                }
                let [a, bb, d, e] = AROUND.map(|o| o == AROUND[own] || at(o));
                let n = usize::from(a) + usize::from(bb) + usize::from(d) + usize::from(e);
                if n == 1 || n == 3 || (n == 2 && a == e) {
                    // Out is towards the empty blocks around the edge: the
                    // sum of their directions from it (none for two diagonal).
                    let (mut su, mut sv) = (0, 0);
                    for (present, (ou, ov)) in [a, bb, d, e].into_iter().zip(AROUND) {
                        if !present {
                            su += 2 * ou + 1;
                            sv += 2 * ov + 1;
                        }
                    }
                    unit.push((axis as u8, cu, cv, su.signum() as i8, sv.signum() as i8, b[axis]));
                    if unit.len() > cap {
                        return None;
                    }
                }
            }
        }
    }
    unit.sort_unstable();
    let mut out: Vec<Edge> = Vec::new();
    let corner = |axis: u8, cu: i32, cv: i32, w: i32| {
        let (u, v) = ACROSS[axis as usize];
        let mut p = [0; 3];
        p[axis as usize] = w;
        p[u] = cu;
        p[v] = cv;
        p
    };
    let mut i = 0;
    while i < unit.len() {
        let (axis, cu, cv, su, sv, w) = unit[i];
        let mut j = i + 1;
        while j < unit.len() && unit[j] == (axis, cu, cv, su, sv, w + (j - i) as i32) {
            j += 1;
        }
        let (u, v) = ACROSS[axis as usize];
        let mut outward = [0i8; 3];
        outward[u] = su;
        outward[v] = sv;
        out.push(Edge {
            segment: [corner(axis, cu, cv, w), corner(axis, cu, cv, w + (j - i) as i32)],
            outward,
        });
        if out.len() > limit {
            return None;
        }
        i = j;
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
        let edges = outline(&set, 100).unwrap();
        let lines = segments(&edges);
        assert_eq!(lines.len(), 12, "{lines:?}");
        assert!(lines.contains(&[[0, 0, 0], [2, 0, 0]]));
        assert!(lines.contains(&[[2, 0, 4], [2, 3, 4]]));
        // Each edge points out of the box, away from both faces it joins.
        let out = |s: Segment| edges.iter().find(|e| e.segment == s).unwrap().outward;
        assert_eq!(out([[0, 0, 0], [2, 0, 0]]), [0, -1, -1]);
        assert_eq!(out([[2, 0, 4], [2, 3, 4]]), [1, 0, 1]);
    }

    fn segments(edges: &[Edge]) -> Vec<Segment> {
        edges.iter().map(|e| e.segment).collect()
    }

    /// Every unit edge an outline covers, for comparing outlines however
    /// their runs are cut.
    fn units(lines: &[Segment]) -> std::collections::BTreeSet<Segment> {
        let mut out = std::collections::BTreeSet::new();
        for &[a, b] in lines {
            let axis = (0..3).find(|&k| a[k] != b[k]).unwrap_or(0);
            for w in a[axis]..b[axis] {
                let (mut p, mut q) = (a, a);
                p[axis] = w;
                q[axis] = w + 1;
                out.insert([p, q]);
            }
        }
        out
    }

    #[test]
    fn an_l_and_two_blocks_touching_at_an_edge_show_their_corners() {
        // An L of three blocks on the ground: six corners, each with an
        // upright, and its six sides at the bottom and at the top.
        let l: HashSet<[i32; 3]> = [[0, 0, 0], [1, 0, 0], [0, 0, 1]].into_iter().collect();
        assert_eq!(outline(&l, 100).unwrap().len(), 18);
        // An inner corner's upright points into the empty block of the four.
        let inner =
            outline(&l, 100).unwrap().into_iter().find(|e| e.segment == [[1, 0, 1], [1, 1, 1]]).unwrap();
        assert_eq!(inner.outward, [1, 0, 1]);
        // Two blocks meeting along an edge: that edge is drawn once, as both blocks' corner.
        let diagonal: HashSet<[i32; 3]> = [[0, 0, 0], [1, 1, 0]].into_iter().collect();
        let lines = segments(&outline(&diagonal, 100).unwrap());
        assert_eq!(lines.iter().filter(|l| **l == [[1, 1, 0], [1, 1, 1]]).count(), 1);
        // 24 unit edges, one shared, each drawn once.
        assert_eq!(units(&lines).len(), 23, "{lines:?}");
        assert_eq!(
            lines.iter().map(|[a, b]| (0..3).map(|k| (b[k] - a[k]).abs()).sum::<i32>()).sum::<i32>(),
            23
        );
        assert!(outline(&diagonal, 5).is_none(), "over the limit");
    }

    /// The outline as the plain rule gives it, every unit edge from a set of
    /// them: what the faster gathering must match.
    fn reference(blocks: &HashSet<[i32; 3]>) -> Vec<Segment> {
        let across = |axis: usize| [(1, 2), (0, 2), (0, 1)][axis];
        let mut corners: HashSet<(usize, [i32; 3])> = HashSet::new();
        for &b in blocks {
            for axis in 0..3 {
                let (u, v) = across(axis);
                for (du, dv) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let mut c = b;
                    c[u] += du;
                    c[v] += dv;
                    corners.insert((axis, c));
                }
            }
        }
        let mut lines: std::collections::BTreeMap<(usize, i32, i32), Vec<i32>> =
            std::collections::BTreeMap::new();
        for (axis, c) in corners {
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
        for ((axis, cu, cv), mut w) in lines {
            w.sort_unstable();
            let (u, v) = across(axis);
            let corner = |t: i32| {
                let mut p = [0; 3];
                p[axis] = t;
                p[u] = cu;
                p[v] = cv;
                p
            };
            let mut run = w[0];
            for i in 1..=w.len() {
                if i == w.len() || w[i] != w[i - 1] + 1 {
                    out.push([corner(run), corner(w[i - 1] + 1)]);
                    if i < w.len() {
                        run = w[i];
                    }
                }
            }
        }
        out.sort_unstable();
        out
    }

    #[test]
    fn the_outline_matches_the_plain_rule_on_rough_shapes_in_both_lookups() {
        // Rough ground with overhangs and holes, around negative coordinates,
        // from a fixed pseudo-random sequence.
        let mut seed = 0x2545_f491_u32;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed
        };
        let mut set = HashSet::new();
        for x in -20..20 {
            for z in -20..20 {
                for y in -3..(next() % 6) as i32 {
                    if next() % 7 != 0 {
                        set.insert([x, y, z]);
                    }
                }
            }
        }
        let want = reference(&set);
        assert!(want.len() > 1000, "a rough shape: {}", want.len());
        assert_eq!(units(&segments(&outline(&set, usize::MAX).unwrap())), units(&want), "with bits");
        // Far apart, the bounds are too large for bits and the set is asked.
        let mut spread = set.clone();
        spread.insert([3_000_000, 0, 3_000_000]);
        assert!(matches!(Occupancy::new(&spread), Occupancy::Set(_)));
        let mut want = want;
        want.extend(reference(&HashSet::from([[3_000_000, 0, 3_000_000]])));
        want.sort_unstable();
        assert_eq!(units(&segments(&outline(&spread, usize::MAX).unwrap())), units(&want), "with the set");
    }

    #[test]
    fn too_many_edges_outline_coarser_cells_that_enclose_the_blocks() {
        // A checkerboard floor: every block a corner, so its own outline is huge.
        let set: HashSet<[i32; 3]> = (0..32)
            .flat_map(|x| (0..32).map(move |z| [x, 0, z]))
            .filter(|p| (p[0] + p[2]) % 2 == 0)
            .collect();
        let fine = outline(&set, usize::MAX).unwrap().len();
        let (edges, step) = fitted_outline(&set, 100).unwrap();
        let lines = segments(&edges);
        assert!(step > 1 && lines.len() <= 100, "step {step}, {} segments, {fine} at step 1", lines.len());
        // The cells cover the floor: 32 x 32 blocks, one cell tall.
        assert!(lines.contains(&[[0, 0, 0], [32, 0, 0]]), "{lines:?}");
        assert!(lines.contains(&[[0, step, 32], [32, step, 32]]), "{lines:?}");
        assert_eq!(fitted_outline(&set, usize::MAX).unwrap().1, 1, "with room, the blocks themselves");
    }

    #[test]
    fn a_lasso_is_outlined_around_exactly_the_columns_it_selects() {
        let points = vec![[0, 0], [6, 0], [0, 6]];
        let (edges, step) = prism_outline(&points, 64, 66, usize::MAX).unwrap();
        assert_eq!(step, 1);
        let region = Region::Prism { points: points.clone(), min_y: 64, max_y: 66 };
        let columns: HashSet<[i32; 3]> = (-2..9)
            .flat_map(|x| (-2..9).map(move |z| [x, 0, z]))
            .filter(|&[x, _, z]| region.contains([x, 64, z]))
            .collect();
        // At the bottom and top, the same edges as the selected columns' own
        // outline, stretched over the heights.
        let flat = |lines: Vec<Segment>| lines.into_iter().filter(|s| s[0][1] == s[1][1]).collect::<Vec<_>>();
        let want: Vec<Segment> = flat(segments(&outline(&columns, usize::MAX).unwrap()))
            .into_iter()
            .map(|s| s.map(|[x, y, z]| [x, if y == 0 { 64 } else { 67 }, z]))
            .collect();
        assert_eq!(units(&flat(segments(&edges))), units(&want));
        // Uprights only beside the three corners, from bottom to top.
        let uprights: Vec<Segment> = segments(&edges).into_iter().filter(|s| s[0][1] != s[1][1]).collect();
        assert!(!uprights.is_empty() && uprights.len() <= 3 * 4, "{uprights:?}");
        for [a, b] in &uprights {
            assert_eq!((a[1], b[1]), (64, 67));
            assert!(points.iter().any(|p| (a[0] - p[0]).abs() <= 1 && (a[2] - p[1]).abs() <= 1), "{a:?}");
        }
        // The hypotenuse's columns are selected, so the outline steps around
        // them: its side runs along x 4, past column 3, 3.
        assert!(columns.contains(&[3, 0, 3]));
        assert!(
            segments(&edges).iter().any(|s| s[0][1] == 64
                && s[0][0] == 4
                && s[1][0] == 4
                && s[0][2] <= 3
                && s[1][2] >= 4),
            "the footprint's side runs along x 4 past column 3, 3"
        );
        assert!(prism_outline(&[], 0, 0, 10).is_none());
    }
}
