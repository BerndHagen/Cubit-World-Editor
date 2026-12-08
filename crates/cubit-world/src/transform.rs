//! Turning and mirroring blocks: positions within a copied box, and block
//! states, so that a pasted structure faces the way it was turned.
//!
//! A [`Transform`] mirrors first, then turns about the vertical axis, as the
//! game does when it places a structure. Block states follow from their
//! properties: `facing`, `axis`, `rotation` (signs, banners, heads), the
//! four sides (`north` … `west`: fences, walls, panes, vines, redstone),
//! rail `shape`, stair `shape`, door `hinge`, chest `type` and `orientation`
//! (jigsaws, crafters).
//!
//! The result is the geometric one, which is what the game's own
//! `BlockState.rotate` and `mirror` give for every state of 26.3 but these
//! (checked against the game's code for every state by
//! `tools/registry/transforms.mjs`):
//!
//! - fire and chorus plants: the game leaves their sides as they were;
//! - anvils: the game does not mirror them (they look the same either way);
//! - stairs mirrored across their facing: the game keeps the corner's hand,
//!   which is wrong until the game fits the stairs to their neighbours;
//! - double chests mirrored: the game keeps each half's `type`, which would
//!   make two left halves.
//!
//! Before 1.20 the game also failed to turn bee nests, beehives, bells,
//! chiseled bookshelves and decorated pots, turned straight rails by a
//! quarter when asked for a half turn, and in 1.14 did not mirror jigsaws;
//! Cubit turns them properly in every version.

use cubit_chunk::BlockState;

/// A quarter turn about the vertical axis, seen from above.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Rotation {
    #[default]
    None,
    /// North becomes east.
    Clockwise90,
    Clockwise180,
    /// North becomes west.
    Counterclockwise90,
}

impl Rotation {
    /// Quarter turns clockwise, 0 to 3.
    pub fn quarters(self) -> u8 {
        match self {
            Self::None => 0,
            Self::Clockwise90 => 1,
            Self::Clockwise180 => 2,
            Self::Counterclockwise90 => 3,
        }
    }

    pub fn from_quarters(q: i32) -> Self {
        match q.rem_euclid(4) {
            1 => Self::Clockwise90,
            2 => Self::Clockwise180,
            3 => Self::Counterclockwise90,
            _ => Self::None,
        }
    }
}

/// A mirror image across a vertical plane.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Mirror {
    #[default]
    None,
    /// North and south swap: z is negated. The game's `LEFT_RIGHT`.
    NorthSouth,
    /// East and west swap: x is negated. The game's `FRONT_BACK`.
    EastWest,
}

/// Mirror, then turn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Transform {
    pub mirror: Mirror,
    pub rotation: Rotation,
}

const SIDES: [&str; 4] = ["north", "east", "south", "west"];

impl Transform {
    pub const IDENTITY: Self = Self { mirror: Mirror::None, rotation: Rotation::None };

    pub fn new(rotation: Rotation, mirror: Mirror) -> Self {
        Self { mirror, rotation }
    }

    pub fn is_identity(self) -> bool {
        self == Self::IDENTITY
    }

    /// A direction's name (`north` … `west`, `up`, `down`) after the
    /// transform; any other text is returned as it is.
    pub fn direction(self, d: &str) -> &'static str {
        let index = match d {
            "north" => 0,
            "east" => 1,
            "south" => 2,
            "west" => 3,
            "up" => return "up",
            "down" => return "down",
            _ => return "",
        };
        let mirrored = match (self.mirror, index) {
            (Mirror::NorthSouth, 0) => 2,
            (Mirror::NorthSouth, 2) => 0,
            (Mirror::EastWest, 1) => 3,
            (Mirror::EastWest, 3) => 1,
            (_, i) => i,
        };
        SIDES[(mirrored + usize::from(self.rotation.quarters())) % 4]
    }

    /// A vector's x and z after the transform; y stays.
    pub fn vector(self, [x, y, z]: [i32; 3]) -> [i32; 3] {
        let (x, z) = match self.mirror {
            Mirror::None => (x, z),
            Mirror::NorthSouth => (x, -z),
            Mirror::EastWest => (-x, z),
        };
        // Clockwise seen from above, with x east and z south: north (0, -1) becomes east (1, 0).
        let (x, z) = match self.rotation {
            Rotation::None => (x, z),
            Rotation::Clockwise90 => (-z, x),
            Rotation::Clockwise180 => (-x, -z),
            Rotation::Counterclockwise90 => (z, -x),
        };
        [x, y, z]
    }

    /// The transform that undoes this one.
    pub fn inverse(self) -> Inverse {
        Inverse(self)
    }

    /// A box's size after the transform: x and z swap for a quarter turn.
    pub fn size(self, [sx, sy, sz]: [u32; 3]) -> [u32; 3] {
        if self.rotation.quarters() % 2 == 1 { [sz, sy, sx] } else { [sx, sy, sz] }
    }

    /// Where a position within a box of `size` (0 to size - 1 on each axis)
    /// lands within the transformed box, whose lowest corner is again 0.
    pub fn in_box(self, local: [i32; 3], size: [u32; 3]) -> [i32; 3] {
        let p = self.vector(local);
        let offset = self.box_offset(size);
        [p[0] - offset[0], p[1], p[2] - offset[2]]
    }

    /// The lowest corner of the transformed box before it is moved back to 0.
    fn box_offset(self, size: [u32; 3]) -> [i32; 3] {
        let far = size.map(|s| i32::try_from(s).unwrap_or(i32::MAX) - 1);
        let a = self.vector([0, 0, 0]);
        let b = self.vector(far);
        [a[0].min(b[0]), 0, a[2].min(b[2])]
    }

    /// A position, in blocks with fractions, within a box of `size` (0 to
    /// the size on each axis), after the transform, within the transformed
    /// box: where an entity lands. A block's cell lands on the cell
    /// [`Transform::in_box`] gives.
    pub fn point_in_box(self, [x, y, z]: [f64; 3], size: [u32; 3]) -> [f64; 3] {
        let turn = |x: f64, z: f64| -> (f64, f64) {
            let (x, z) = match self.mirror {
                Mirror::None => (x, z),
                Mirror::NorthSouth => (x, -z),
                Mirror::EastWest => (-x, z),
            };
            match self.rotation {
                Rotation::None => (x, z),
                Rotation::Clockwise90 => (-z, x),
                Rotation::Clockwise180 => (-x, -z),
                Rotation::Counterclockwise90 => (z, -x),
            }
        };
        let (px, pz) = turn(x, z);
        let (ax, az) = turn(0.0, 0.0);
        let (bx, bz) = turn(f64::from(size[0]), f64::from(size[2]));
        [px - ax.min(bx), y, pz - az.min(bz)]
    }

    /// An entity's yaw (degrees; 0 faces south, 90 west) after the
    /// transform, as the game turns and mirrors entities.
    pub fn yaw(self, yaw: f32) -> f32 {
        let mirrored = match self.mirror {
            Mirror::None => yaw,
            Mirror::NorthSouth => 180.0 - yaw,
            Mirror::EastWest => -yaw,
        };
        let turned = mirrored + 90.0 * f32::from(self.rotation.quarters());
        // Within -180 to 180, as the game keeps it.
        let wrapped = (turned + 180.0).rem_euclid(360.0) - 180.0;
        if wrapped == -180.0 { 180.0 } else { wrapped }
    }

    /// The block state after the transform. Blocks without properties that
    /// depend on direction come back as they are.
    pub fn state(self, state: &BlockState) -> BlockState {
        if self.is_identity() || state.properties.is_empty() {
            return state.clone();
        }
        let mirrored = self.mirror != Mirror::None;
        let swap_hand = |v: &str| -> Option<&'static str> {
            Some(match v {
                "left" => "right",
                "right" => "left",
                "inner_left" => "inner_right",
                "inner_right" => "inner_left",
                "outer_left" => "outer_right",
                "outer_right" => "outer_left",
                _ => return None,
            })
        };
        let all_sides = SIDES.iter().all(|s| state.property(s).is_some());
        let mut out = state.clone();
        for (key, value) in &mut out.properties {
            let original = state.property(key).unwrap_or_default();
            let new: Option<String> = match key.as_str() {
                "facing" => Some(self.direction(original)).filter(|d| !d.is_empty()).map(str::to_owned),
                "axis" if self.rotation.quarters() % 2 == 1 => match original {
                    "x" => Some("z".into()),
                    "z" => Some("x".into()),
                    _ => None,
                },
                "rotation" => original.parse::<i32>().ok().filter(|r| (0..16).contains(r)).map(|r| {
                    // 0 faces south, counting clockwise in sixteenths.
                    let r = match self.mirror {
                        Mirror::None => r,
                        Mirror::NorthSouth => 8 - r,
                        Mirror::EastWest => 16 - r,
                    };
                    (r + 4 * i32::from(self.rotation.quarters())).rem_euclid(16).to_string()
                }),
                "shape" => self
                    .rail_shape(original)
                    .map(str::to_owned)
                    .or_else(|| if mirrored { swap_hand(original).map(str::to_owned) } else { None }),
                "hinge" | "type" if mirrored => swap_hand(original).map(str::to_owned),
                "orientation" => original.split_once('_').and_then(|(front, top)| {
                    let (f, t) = (self.direction(front), self.direction(top));
                    (!f.is_empty() && !t.is_empty()).then(|| format!("{f}_{t}"))
                }),
                side if all_sides && SIDES.contains(&side) => {
                    // This side takes the value of the side that turns into it.
                    let from = SIDES.iter().find(|s| self.direction(s) == side).copied().unwrap_or(side);
                    Some(state.property(from).unwrap_or_default().to_owned())
                }
                _ => None,
            };
            if let Some(new) = new {
                *value = new;
            }
        }
        out
    }

    /// A rail's shape after the transform, or `None` for any other shape.
    fn rail_shape(self, shape: &str) -> Option<&'static str> {
        if let Some(d) = shape.strip_prefix("ascending_") {
            return Some(match self.direction(d) {
                "north" => "ascending_north",
                "east" => "ascending_east",
                "south" => "ascending_south",
                "west" => "ascending_west",
                _ => return None,
            });
        }
        let (a, b) = shape.split_once('_')?;
        let (a, b) = (self.direction(a), self.direction(b));
        let has = |d: &str| a == d || b == d;
        Some(if has("north") && has("south") {
            "north_south"
        } else if has("east") && has("west") {
            "east_west"
        } else if has("south") && has("east") {
            "south_east"
        } else if has("south") && has("west") {
            "south_west"
        } else if has("north") && has("west") {
            "north_west"
        } else if has("north") && has("east") {
            "north_east"
        } else {
            return None;
        })
    }
}

/// A transform undone: maps positions of the transformed box back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Inverse(Transform);

impl Inverse {
    /// The position within the original box of `size` that lands on
    /// `target` within the transformed box.
    pub fn in_box(self, target: [i32; 3], size: [u32; 3]) -> [i32; 3] {
        let t = self.0;
        let offset = t.box_offset(size);
        let [x, y, z] = [target[0] + offset[0], target[1], target[2] + offset[2]];
        // Undo the turn, then the mirror (each mirror is its own inverse).
        let (x, z) = match t.rotation {
            Rotation::None => (x, z),
            Rotation::Clockwise90 => (z, -x),
            Rotation::Clockwise180 => (-x, -z),
            Rotation::Counterclockwise90 => (-z, x),
        };
        let (x, z) = match t.mirror {
            Mirror::None => (x, z),
            Mirror::NorthSouth => (x, -z),
            Mirror::EastWest => (-x, z),
        };
        [x, y, z]
    }
}

#[cfg(test)]
#[allow(clippy::cast_possible_truncation, reason = "test positions are small")]
mod tests {
    use super::*;

    fn state(s: &str) -> BlockState {
        s.parse().unwrap()
    }

    const ALL: [Transform; 12] = {
        let r = [Rotation::None, Rotation::Clockwise90, Rotation::Clockwise180, Rotation::Counterclockwise90];
        let m = [Mirror::None, Mirror::NorthSouth, Mirror::EastWest];
        let mut out = [Transform::IDENTITY; 12];
        let mut i = 0;
        while i < 12 {
            out[i] = Transform { rotation: r[i % 4], mirror: m[i / 4] };
            i += 1;
        }
        out
    };

    #[test]
    fn positions_land_in_the_transformed_box_and_come_back() {
        let size = [3, 2, 5];
        for t in ALL {
            let out = t.size(size);
            let mut seen = std::collections::HashSet::new();
            for x in 0..3 {
                for y in 0..2 {
                    for z in 0..5 {
                        let p = t.in_box([x, y, z], size);
                        assert!(
                            (0..out[0] as i32).contains(&p[0]) && (0..out[2] as i32).contains(&p[2]),
                            "{t:?} {p:?}"
                        );
                        assert!(seen.insert(p));
                        assert_eq!(t.inverse().in_box(p, size), [x, y, z], "{t:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn points_land_with_their_cells_and_yaw_turns_with_the_entity() {
        let size = [3, 2, 5];
        for t in ALL {
            for (x, z) in [(0, 0), (2, 4), (1, 3)] {
                let cell = t.in_box([x, 0, z], size);
                let p = t.point_in_box([f64::from(x) + 0.5, 0.0, f64::from(z) + 0.5], size);
                assert_eq!([p[0].floor() as i32, p[2].floor() as i32], [cell[0], cell[2]], "{t:?}");
            }
        }
        let cw = Transform::new(Rotation::Clockwise90, Mirror::None);
        // Facing north (180) turns to east (-90).
        assert_eq!(cw.yaw(180.0), -90.0);
        assert_eq!(Transform::new(Rotation::None, Mirror::NorthSouth).yaw(0.0), 180.0);
        assert_eq!(Transform::new(Rotation::None, Mirror::EastWest).yaw(90.0), -90.0);
    }

    #[test]
    fn a_quarter_turn_moves_the_north_west_corner_to_the_north_east() {
        let t = Transform::new(Rotation::Clockwise90, Mirror::None);
        // In a box 3 wide (x) and 5 deep (z), turned clockwise: 5 wide, 3 deep.
        assert_eq!(t.size([3, 1, 5]), [5, 1, 3]);
        assert_eq!(t.in_box([0, 0, 0], [3, 1, 5]), [4, 0, 0]);
        assert_eq!(t.direction("north"), "east");
    }

    #[test]
    fn states_turn_with_the_block() {
        let cw = Transform::new(Rotation::Clockwise90, Mirror::None);
        assert_eq!(
            cw.state(&state("oak_stairs[facing=north,half=top,shape=inner_left]")),
            state("oak_stairs[facing=east,half=top,shape=inner_left]")
        );
        assert_eq!(cw.state(&state("oak_log[axis=x]")), state("oak_log[axis=z]"));
        assert_eq!(cw.state(&state("oak_sign[rotation=0]")), state("oak_sign[rotation=4]"));
        assert_eq!(
            cw.state(&state("oak_fence[east=false,north=true,south=false,west=false]")),
            state("oak_fence[east=true,north=false,south=false,west=false]")
        );
        assert_eq!(cw.state(&state("rail[shape=north_east]")), state("rail[shape=south_east]"));
        assert_eq!(cw.state(&state("rail[shape=ascending_north]")), state("rail[shape=ascending_east]"));
        assert_eq!(cw.state(&state("jigsaw[orientation=north_up]")), state("jigsaw[orientation=east_up]"));
        let ns = Transform::new(Rotation::None, Mirror::NorthSouth);
        assert_eq!(ns.state(&state("oak_sign[rotation=0]")), state("oak_sign[rotation=8]"));
        assert_eq!(
            ns.state(&state("oak_door[facing=north,hinge=left]")),
            state("oak_door[facing=south,hinge=right]")
        );
        assert_eq!(ns.state(&state("chest[facing=east,type=left]")), state("chest[facing=east,type=right]"));
        assert_eq!(ns.state(&state("stone")), state("stone"));
        // A slab's type is no hand.
        assert_eq!(ns.state(&state("oak_slab[type=top]")), state("oak_slab[type=top]"));
    }
}
