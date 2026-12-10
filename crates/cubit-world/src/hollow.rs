//! Hollowing, as WorldEdit's `//hollow`: what is solid in a region keeps a
//! shell `thickness` blocks thick towards the outside, and everything it
//! encloses is replaced.
//!
//! The outside is everything beyond the region, and every block of the
//! region reached from there through blocks that stop nothing (air, water,
//! grass). So a region solid to its edges becomes a box with walls on the
//! region's faces, where WorldEdit would empty it.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};

/// The most blocks a region to hollow may span: 64 million, 8 MB a grid.
pub const HOLLOW_MAX: u64 = 64_000_000;
/// The thickest shell.
pub const THICKNESS_MAX: u32 = 32;

/// One bit per block of a box, set from several threads at once.
#[derive(Debug)]
pub struct Grid {
    min: [i32; 3],
    size: [usize; 3],
    words: Vec<AtomicU64>,
}

impl Grid {
    /// A grid over the box from `min` to `max`, both included, all clear.
    ///
    /// # Panics
    /// When `max` is below `min` on an axis.
    pub fn new(min: [i32; 3], max: [i32; 3]) -> Self {
        let size = [0, 1, 2].map(|a| usize::try_from(max[a] - min[a] + 1).expect("max is not below min"));
        let cells = size[0] * size[1] * size[2];
        Self { min, size, words: (0..cells.div_ceil(64)).map(|_| AtomicU64::new(0)).collect() }
    }

    fn index(&self, p: [i32; 3]) -> Option<usize> {
        let mut at = [0usize; 3];
        for a in 0..3 {
            let d = usize::try_from(p[a] - self.min[a]).ok()?;
            if d >= self.size[a] {
                return None;
            }
            at[a] = d;
        }
        Some((at[1] * self.size[2] + at[2]) * self.size[0] + at[0])
    }

    /// Whether the block is set; false outside the box.
    pub fn get(&self, p: [i32; 3]) -> bool {
        self.index(p).is_some_and(|i| self.words[i / 64].load(Ordering::Relaxed) >> (i % 64) & 1 == 1)
    }

    /// Sets the block; one outside the box is ignored.
    pub fn set(&self, p: [i32; 3]) {
        if let Some(i) = self.index(p) {
            self.words[i / 64].fetch_or(1 << (i % 64), Ordering::Relaxed);
        }
    }

    /// Every block of the box, lowest y first.
    fn positions(&self) -> impl Iterator<Item = [i32; 3]> + '_ {
        let [sx, sy, sz] = self.size.map(|s| i32::try_from(s).unwrap_or(i32::MAX));
        (0..sy).flat_map(move |y| {
            (0..sz)
                .flat_map(move |z| (0..sx).map(move |x| [self.min[0] + x, self.min[1] + y, self.min[2] + z]))
        })
    }
}

const NEIGHBOURS: [[i32; 3]; 6] = [[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]];

fn add(p: [i32; 3], d: [i32; 3]) -> [i32; 3] {
    [p[0] + d[0], p[1] + d[1], p[2] + d[2]]
}

/// The blocks of the region to replace: those `inside` that are neither
/// reached from the outside through blocks that are not `solid`, nor within
/// `thickness` blocks of what is. Both grids span the same box.
pub fn interior(inside: &Grid, solid: &Grid, thickness: u32) -> Grid {
    let open = |p: [i32; 3]| inside.get(p) && !solid.get(p);
    let max = add(inside.min, inside.size.map(|s| i32::try_from(s).unwrap_or(i32::MAX) - 1));
    // Reached from the outside: open blocks with a neighbour beyond the region, then through open ones.
    let kept = Grid::new(inside.min, max);
    let mut queue: VecDeque<[i32; 3]> = VecDeque::new();
    for p in inside.positions() {
        if open(p) && NEIGHBOURS.iter().any(|&d| !inside.get(add(p, d))) {
            kept.set(p);
            queue.push_back(p);
        }
    }
    while let Some(p) = queue.pop_front() {
        for d in NEIGHBOURS {
            let n = add(p, d);
            if open(n) && !kept.get(n) {
                kept.set(n);
                queue.push_back(n);
            }
        }
    }
    // The shell: `thickness` layers of the rest, inwards from the outside.
    let outside = |p: [i32; 3]| !inside.get(p) || kept.get(p);
    let mut layer: Vec<[i32; 3]> = inside
        .positions()
        .filter(|&p| !outside(p) && NEIGHBOURS.iter().any(|&d| outside(add(p, d))))
        .collect();
    for _ in 0..thickness.max(1) {
        for &p in &layer {
            kept.set(p);
        }
        let mut next = Vec::new();
        for &p in &layer {
            for d in NEIGHBOURS {
                let n = add(p, d);
                if inside.get(n) && !kept.get(n) {
                    next.push(n);
                }
            }
        }
        next.sort_unstable();
        next.dedup();
        layer = next;
    }
    let out = Grid::new(inside.min, max);
    for p in inside.positions() {
        if inside.get(p) && !kept.get(p) {
            out.set(p);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(g: &Grid) -> usize {
        g.positions().filter(|&p| g.get(p)).count()
    }

    /// A box region of `n` blocks a side with a solid cube from `a` to `b` in it.
    fn scene(n: i32, a: i32, b: i32) -> (Grid, Grid) {
        let inside = Grid::new([0; 3], [n - 1; 3]);
        let solid = Grid::new([0; 3], [n - 1; 3]);
        for p in inside.positions() {
            inside.set(p);
            if p.iter().all(|&c| (a..=b).contains(&c)) {
                solid.set(p);
            }
        }
        (inside, solid)
    }

    #[test]
    fn a_cube_keeps_its_shell() {
        // A 5 x 5 x 5 cube in air: a shell of one leaves the 3 x 3 x 3 inside.
        let (inside, solid) = scene(9, 2, 6);
        let hollow = interior(&inside, &solid, 1);
        assert_eq!(count(&hollow), 27);
        assert!(hollow.get([4, 4, 4]) && !hollow.get([2, 4, 4]) && !hollow.get([0, 0, 0]));
        assert_eq!(count(&interior(&inside, &solid, 2)), 1, "two thick leaves the centre");
        assert_eq!(count(&interior(&inside, &solid, 3)), 0);
    }

    #[test]
    fn a_region_solid_to_its_edges_keeps_walls_on_its_faces() {
        let (inside, solid) = scene(5, 0, 4);
        assert_eq!(count(&interior(&inside, &solid, 1)), 27);
    }

    #[test]
    fn an_air_pocket_inside_is_replaced_and_an_opening_lets_the_outside_in() {
        // A hollow 5 x 5 x 5 box (walls one thick) inside the region: its air is enclosed.
        let (inside, solid) = scene(7, 1, 5);
        let walls = Grid::new([0; 3], [6; 3]);
        for p in inside.positions() {
            if solid.get(p) && p.iter().any(|&c| c == 1 || c == 5) {
                walls.set(p);
            }
        }
        assert_eq!(count(&interior(&inside, &walls, 1)), 27, "the enclosed air is the interior");
        // A hole in a wall: the air inside is reached from outside and kept.
        let holed = Grid::new([0; 3], [6; 3]);
        for p in walls.positions() {
            if walls.get(p) && p != [3, 3, 1] {
                holed.set(p);
            }
        }
        assert_eq!(count(&interior(&inside, &holed, 1)), 0);
    }
}
