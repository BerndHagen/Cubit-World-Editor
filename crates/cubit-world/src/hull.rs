//! Convex hulls of blocks: what WorldEdit's `//sel convex` selects. A hull
//! holds each block whose centre lies inside the smallest convex solid
//! around the centres of its corner blocks, or on its surface.

use crate::stage::Selection;

/// The most corners a hull is made from.
pub const HULL_POINTS: usize = 64;

type V = [i64; 3];

/// A convex hull, as the half spaces it is the meeting of: `n . p <= d` for
/// each. Corners are whole blocks, so every test is exact.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hull {
    corners: Vec<[i32; 3]>,
    sides: Vec<(V, i64)>,
    bounds: Selection,
}

fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: V, b: V) -> V {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn dot(a: V, b: V) -> i64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The direction in its smallest whole numbers, so products stay small.
fn reduced(v: V) -> V {
    let gcd = |mut a: i64, mut b: i64| {
        while b != 0 {
            (a, b) = (b, a % b);
        }
        a.abs()
    };
    let g = gcd(gcd(v[0], v[1]), v[2]);
    if g > 1 { v.map(|c| c / g) } else { v }
}

impl Hull {
    /// The hull of 1 to [`HULL_POINTS`] blocks that reach at most 4,096
    /// blocks along each axis; `None` for none, too many or farther apart.
    pub fn around(corners: &[[i32; 3]]) -> Option<Self> {
        let first = *corners.first()?;
        if corners.len() > HULL_POINTS {
            return None;
        }
        let (mut min, mut max) = (first, first);
        for p in corners {
            for i in 0..3 {
                min[i] = min[i].min(p[i]);
                max[i] = max[i].max(p[i]);
            }
        }
        if (0..3).any(|i| i64::from(max[i]) - i64::from(min[i]) >= 4096) {
            return None;
        }
        // From the first corner: small numbers, whose products stay exact.
        let origin = first.map(i64::from);
        let points: Vec<V> = corners.iter().map(|p| sub(p.map(i64::from), origin)).collect();
        let mut sides: Vec<(V, i64)> = Vec::new();
        // A side with every corner on or behind it.
        let mut add = |n: V, at: V| {
            let n = reduced(n);
            let d = dot(n, at);
            if n != [0; 3] && points.iter().all(|p| dot(n, *p) <= d) && !sides.contains(&(n, d)) {
                sides.push((n, d));
            }
        };
        let mut flat: Option<V> = None;
        let mut along: Option<V> = None;
        for (i, &a) in points.iter().enumerate() {
            for (j, &b) in points.iter().enumerate().skip(i + 1) {
                let ab = sub(b, a);
                if ab != [0; 3] {
                    along = Some(reduced(ab));
                }
                for &c in &points[j + 1..] {
                    let n = reduced(cross(ab, sub(c, a)));
                    if n != [0; 3] {
                        flat = Some(n);
                        add(n, a);
                        add(n.map(|v| -v), a);
                    }
                }
            }
        }
        if let Some(n) = flat {
            // When every corner is on one plane, the triangles give only the
            // plane itself: its edges close the hull within it.
            if points.iter().all(|p| dot(n, sub(*p, points[0])) == 0) {
                for (i, &a) in points.iter().enumerate() {
                    for &b in &points[i + 1..] {
                        let out = cross(n, sub(b, a));
                        add(out, a);
                        add(out.map(|v| -v), a);
                    }
                }
            }
        } else if let Some(d) = along {
            // Corners on one line: the line, its ends held by the bounds.
            let axis = [0, 1, 2].into_iter().min_by_key(|&i| d[i].abs()).unwrap_or(0);
            let mut e = [0; 3];
            e[axis] = 1;
            let u = reduced(cross(d, e));
            let v = reduced(cross(d, u));
            for n in [u, v] {
                add(n, points[0]);
                add(n.map(|c| -c), points[0]);
            }
        }
        Some(Self { corners: corners.to_vec(), sides, bounds: Selection { min, max } })
    }

    pub fn corners(&self) -> &[[i32; 3]] {
        &self.corners
    }

    pub fn bounds(&self) -> Selection {
        self.bounds
    }

    pub fn contains(&self, p: [i32; 3]) -> bool {
        if !(0..3).all(|i| (self.bounds.min[i]..=self.bounds.max[i]).contains(&p[i])) {
            return false;
        }
        let q = sub(p.map(i64::from), self.corners[0].map(i64::from));
        self.sides.iter().all(|(n, d)| dot(*n, q) <= *d)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(h: &Hull) -> usize {
        let b = h.bounds();
        let mut n = 0;
        for y in b.min[1]..=b.max[1] {
            for z in b.min[2]..=b.max[2] {
                n += (b.min[0]..=b.max[0]).filter(|&x| h.contains([x, y, z])).count();
            }
        }
        n
    }

    #[test]
    fn a_boxs_corners_hold_the_box_and_inner_points_change_nothing() {
        let mut corners = Vec::new();
        for x in [-3, 4] {
            for y in [60, 70] {
                for z in [10, 15] {
                    corners.push([x, y, z]);
                }
            }
        }
        corners.push([0, 65, 12]);
        corners.push([4, 60, 15]);
        let h = Hull::around(&corners).unwrap();
        assert_eq!(count(&h), 8 * 11 * 6);
    }

    #[test]
    fn a_tetrahedron_holds_the_blocks_under_its_slope() {
        // x + y + z <= 4 from the origin: the tetrahedral number of 5.
        let at = [100, -60, -30_000_000];
        let corner = |d: [i32; 3]| [at[0] + d[0], at[1] + d[1], at[2] + d[2]];
        let h =
            Hull::around(&[corner([0; 3]), corner([4, 0, 0]), corner([0, 4, 0]), corner([0, 0, 4])]).unwrap();
        assert_eq!(count(&h), 35);
        assert!(h.contains(corner([2, 1, 1])) && !h.contains(corner([2, 2, 1])));
    }

    #[test]
    fn flat_hulls_lines_and_points_hold_their_own_blocks() {
        let flat = Hull::around(&[[0, 5, 0], [4, 5, 0], [0, 5, 4]]).unwrap();
        assert_eq!(count(&flat), 15);
        // A slanted line: the blocks whose centres lie on it.
        let line = Hull::around(&[[0, 0, 0], [6, 3, 0], [2, 1, 0]]).unwrap();
        assert_eq!(count(&line), 4);
        assert!(line.contains([4, 2, 0]) && !line.contains([3, 1, 0]));
        assert_eq!(count(&Hull::around(&[[7, 7, 7]]).unwrap()), 1);
        assert!(Hull::around(&[]).is_none());
        assert!(Hull::around(&[[0, 0, 0], [5000, 0, 0]]).is_none());
    }
}
