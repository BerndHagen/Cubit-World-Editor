//! Picking: the block a ray from the camera hits first, tested against the
//! boxes of the model elements the mesher draws at that position.

use cubit_assets::{BlockKind, Dir};
use cubit_chunk::BlockState;

use crate::{Mesher, WorldSource, choose, position_seed};

/// What a ray hit.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    /// The block's coordinates.
    pub block: [i32; 3],
    /// The side of the hit box the ray entered through.
    pub face: Dir,
    pub state: BlockState,
    /// Distance from the ray's origin, in blocks.
    pub distance: f64,
    /// The block's hit boxes, relative to the block: its outline.
    pub boxes: Vec<[[f32; 3]; 2]>,
}

/// Which blocks a ray stops at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PickOptions {
    /// Stop at water and lava, as at full blocks. Off, rays pass through them
    /// as they do in the game.
    pub fluids: bool,
}

const FULL: [[f32; 3]; 2] = [[0.0; 3], [1.0; 3]];

impl Mesher {
    /// The first block the ray from `origin` along `direction` hits within
    /// `max_distance` blocks. `direction` need not be normalised.
    ///
    /// Model blocks are hit by their element boxes, using the same weighted
    /// alternative the mesher draws there. Blocks without model faces, such
    /// as chests, signs and barriers, are hit as full blocks so they can be
    /// found although the view does not draw them.
    pub fn pick(
        &self,
        source: &WorldSource,
        origin: [f64; 3],
        direction: [f64; 3],
        max_distance: f64,
        options: PickOptions,
    ) -> Option<Hit> {
        let length = direction.iter().map(|d| d * d).sum::<f64>().sqrt();
        // Zero, NaN and infinite lengths give no direction.
        if !length.is_normal() || !max_distance.is_finite() {
            return None;
        }
        let dir = direction.map(|d| d / length);
        // Amanatides and Woo: step from block to block along the ray.
        let mut cell = origin.map(|o| o.floor() as i64);
        let step = dir.map(|d| if d > 0.0 { 1i64 } else { -1 });
        let delta = dir.map(|d| if d == 0.0 { f64::INFINITY } else { 1.0 / d.abs() });
        let mut next = [0, 1, 2].map(|a| {
            if dir[a] == 0.0 {
                f64::INFINITY
            } else {
                let edge = if dir[a] > 0.0 { cell[a] as f64 + 1.0 } else { cell[a] as f64 };
                (edge - origin[a]) / dir[a]
            }
        });
        let mut entered = 0.0;
        while entered <= max_distance {
            if let Some(hit) = self.hit_block(source, cell, origin, dir, options)
                && hit.distance <= max_distance
            {
                return Some(hit);
            }
            let axis = if next[0] <= next[1] && next[0] <= next[2] {
                0
            } else if next[1] <= next[2] {
                1
            } else {
                2
            };
            entered = next[axis];
            cell[axis] += step[axis];
            next[axis] += delta[axis];
        }
        None
    }

    fn hit_block(
        &self,
        source: &WorldSource,
        cell: [i64; 3],
        origin: [f64; 3],
        dir: [f64; 3],
        options: PickOptions,
    ) -> Option<Hit> {
        let [x, y, z] = [0, 1, 2].map(|a| i32::try_from(cell[a]).ok());
        let (x, y, z) = (x?, y?, z?);
        let (state, boxes) = self.hit_boxes(source, [x, y, z], options)?;
        let local = [origin[0] - f64::from(x), origin[1] - f64::from(y), origin[2] - f64::from(z)];
        let (distance, face) =
            boxes.iter().filter_map(|b| ray_box(local, dir, b)).min_by(|a, b| a.0.total_cmp(&b.0))?;
        Some(Hit { block: [x, y, z], face, state, distance, boxes })
    }

    /// The block at a position, with every property, and the boxes a ray can
    /// hit it by, relative to the block; `None` where nothing can be hit.
    pub fn hit_boxes(
        &self,
        source: &WorldSource,
        [x, y, z]: [i32; 3],
        options: PickOptions,
    ) -> Option<(BlockState, Vec<[[f32; 3]; 2]>)> {
        let chunk = source.chunk(x.div_euclid(16), z.div_euclid(16))?;
        let stored = chunk.block(x.rem_euclid(16) as usize, y, z.rem_euclid(16) as usize)?;
        let state = cubit_registry::complete(stored, chunk.data_version());
        let info = self.info(&state);
        let boxes: Vec<[[f32; 3]; 2]> = match info.baked.kind {
            BlockKind::Air => return None,
            BlockKind::Fluid => {
                if !options.fluids {
                    return None;
                }
                vec![FULL]
            }
            BlockKind::NoModel => vec![FULL],
            BlockKind::Model => {
                let seed = position_seed(x, y, z);
                let mut boxes = Vec::new();
                for (g, group) in info.baked.parts.iter().enumerate() {
                    if let Some(alt) = choose(group, seed.rotate_left(g as u32 * 7)) {
                        boxes.extend_from_slice(&alt.boxes);
                    }
                }
                boxes
            }
        };
        (!boxes.is_empty()).then(|| (state.into_owned(), boxes))
    }
}

/// Where a ray enters a box, by the slab method: the distance and the side.
/// A ray starting inside the box hits it at distance 0 on the side it faces.
fn ray_box(origin: [f64; 3], dir: [f64; 3], b: &[[f32; 3]; 2]) -> Option<(f64, Dir)> {
    let mut near = f64::NEG_INFINITY;
    let mut far = f64::INFINITY;
    let mut axis = 0;
    for a in 0..3 {
        let (lo, hi) = (f64::from(b[0][a]), f64::from(b[1][a]));
        if dir[a] == 0.0 {
            if origin[a] < lo || origin[a] > hi {
                return None;
            }
            continue;
        }
        let (t0, t1) = {
            let (t0, t1) = ((lo - origin[a]) / dir[a], (hi - origin[a]) / dir[a]);
            if t0 <= t1 { (t0, t1) } else { (t1, t0) }
        };
        if t0 > near {
            near = t0;
            axis = a;
        }
        far = far.min(t1);
    }
    if near > far || far < 0.0 {
        return None;
    }
    let face = match (axis, dir[axis] > 0.0) {
        (0, true) => Dir::West,
        (0, false) => Dir::East,
        (1, true) => Dir::Down,
        (1, false) => Dir::Up,
        (_, true) => Dir::North,
        (_, false) => Dir::South,
    };
    Some((near.max(0.0), face))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ray_enters_a_box_through_the_side_it_faces() {
        let slab = [[0.0, 0.0, 0.0], [1.0, 0.5, 1.0]];
        // From above, straight down: the top at y 0.5, 1.5 blocks away.
        assert_eq!(ray_box([0.5, 2.0, 0.5], [0.0, -1.0, 0.0], &slab), Some((1.5, Dir::Up)));
        // From the west, level with the slab: its west side.
        assert_eq!(ray_box([-1.0, 0.25, 0.5], [1.0, 0.0, 0.0], &slab), Some((1.0, Dir::West)));
        // Over the slab's top half, where a full block would be: a miss.
        assert_eq!(ray_box([-1.0, 0.75, 0.5], [1.0, 0.0, 0.0], &slab), None);
        // Pointing away.
        assert_eq!(ray_box([0.5, 2.0, 0.5], [0.0, 1.0, 0.0], &slab), None);
    }
}
