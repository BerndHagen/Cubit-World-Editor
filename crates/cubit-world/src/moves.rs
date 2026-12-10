//! Moving the viewpoint through a world as WorldEdit's navigation does: up
//! or down a floor, through a wall, onto the block under the cursor.
//!
//! A place to stand is a block that stops movement with room above its top
//! for a player (1.8 blocks) in blocks that do not. Heights here are of the
//! feet: a bottom slab at y 63 gives feet at 63.5. What stops movement is
//! the game's own collision, [`cubit_registry::collision`]; a block that is
//! not generated stops nothing.

use cubit_registry::Collision;

/// A player's height in blocks.
pub const PLAYER_HEIGHT: f64 = 1.8;

/// The block a coordinate lies in.
#[allow(clippy::cast_possible_truncation)] // Clamped to the range of i32 first; a NaN becomes 0.
pub fn block(v: f64) -> i32 {
    v.floor().clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32
}

/// The feet height of standing on the block at `y`, when there is room
/// above it; `collision(y)` is the collision of the block at height `y` in
/// the column.
fn stand_on_block(y: i32, collision: &impl Fn(i32) -> Collision) -> Option<f64> {
    let floor = collision(y);
    if !floor.blocks_movement() {
        return None;
    }
    let feet = f64::from(y) + f64::from(floor.top()) / 16.0;
    // Every block the player's body reaches into above the floor block must be free.
    let head = block((feet + PLAYER_HEIGHT).ceil());
    ((y + 1)..head).all(|b| !collision(b).blocks_movement()).then_some(feet)
}

/// Up a floor from feet at `feet`: through the open space the feet are in,
/// through the ceiling above it, onto the first place to stand above that.
/// `None` when nothing is above, or nowhere to stand up to `max_y`.
pub fn floor_above(feet: f64, max_y: i32, collision: impl Fn(i32) -> Collision) -> Option<f64> {
    let mut y = block(feet);
    // The open space the feet are in.
    while y <= max_y && !collision(y).blocks_movement() {
        y += 1;
    }
    if y > max_y {
        return None;
    }
    // Through the ceiling: the first block of it that has room above is the floor above.
    while y <= max_y {
        if let Some(stand) = stand_on_block(y, &collision) {
            return Some(stand);
        }
        y += 1;
    }
    None
}

/// Down a floor from feet at `feet`: below the floor under the feet, onto
/// the first place to stand further down. `None` when there is none above
/// `min_y`.
pub fn floor_below(feet: f64, min_y: i32, collision: impl Fn(i32) -> Collision) -> Option<f64> {
    let mut y = block(feet - 1e-6);
    // Down to the floor the feet are on (or over, when flying).
    while y >= min_y && !collision(y).blocks_movement() {
        y -= 1;
    }
    // Through it, then down to the next block with room above.
    while y >= min_y && collision(y).blocks_movement() {
        y -= 1;
    }
    while y >= min_y {
        if let Some(stand) = stand_on_block(y, &collision) {
            return Some(stand);
        }
        y -= 1;
    }
    None
}

/// Onto the block at `y` the cursor points at: on it when there is room,
/// else on the first place to stand above it. `None` when there is none up
/// to `max_y`.
pub fn stand_above(y: i32, max_y: i32, collision: impl Fn(i32) -> Collision) -> Option<f64> {
    (y..=max_y).find_map(|b| stand_on_block(b, &collision))
}

/// Through the wall in front of eyes at `eye` looking along `direction`:
/// to the first point beyond the first block in the way where the eyes and
/// the body below them (down to `eye_height`) are in blocks that stop
/// nothing. `None` when nothing is in the way within `max_distance`, or no
/// room beyond it.
pub fn through(
    eye: [f64; 3],
    direction: [f64; 3],
    eye_height: f64,
    max_distance: f64,
    collision: impl Fn([i32; 3]) -> Collision,
) -> Option<[f64; 3]> {
    let length = direction.iter().map(|d| d * d).sum::<f64>().sqrt();
    if !length.is_finite() || length <= 0.0 {
        return None;
    }
    let dir = direction.map(|d| d / length);
    let cell = |p: [f64; 3]| p.map(block);
    let free = |p: [f64; 3]| {
        let [x, top, z] = cell(p);
        let feet = block(p[1] - eye_height);
        (feet..=top).all(|y| !collision([x, y, z]).blocks_movement())
    };
    let blocked = |p: [f64; 3]| collision(cell(p)).blocks_movement();
    const STEP: f64 = 0.25;
    let mut in_wall = false;
    // Exact in binary: quarter steps add up without drift.
    let mut t = 0.0;
    while t < max_distance {
        t += STEP;
        let p = [eye[0] + dir[0] * t, eye[1] + dir[1] * t, eye[2] + dir[2] * t];
        if !in_wall {
            in_wall = blocked(p);
        } else if free(p) {
            // The middle of the block, so the view does not start in its edge.
            let [x, _, z] = cell(p);
            return Some([f64::from(x) + 0.5, p[1], f64::from(z) + 0.5]);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A column from a picture, lowest block first: '#' full, '_' a bottom
    /// slab, '|' a fence, '.' nothing.
    fn column(blocks: &str) -> impl Fn(i32) -> Collision + '_ {
        move |y| match usize::try_from(y).ok().and_then(|i| blocks.as_bytes().get(i)) {
            Some(b'#') => Collision::Full,
            Some(b'_') => Collision::Partial { top: 8 },
            Some(b'|') => Collision::Partial { top: 24 },
            _ => Collision::None,
        }
    }

    #[test]
    fn up_and_down_a_floor() {
        // Ground at 0-1, a room 2-4, a ceiling 5-6, the floor above it, a roof at 10.
        let house = "##...##...#..";
        assert_eq!(floor_above(2.0, 20, column(house)), Some(7.0), "on the ceiling, in the room above");
        assert_eq!(floor_above(7.0, 20, column(house)), Some(11.0), "on the roof");
        assert_eq!(floor_above(11.0, 20, column(house)), None, "nothing above the roof");
        assert_eq!(floor_below(11.0, 0, column(house)), Some(7.0));
        assert_eq!(floor_below(7.0, 0, column(house)), Some(2.0));
        assert_eq!(floor_below(2.0, 0, column(house)), None, "nothing below the ground");
        // Flying high above the roof: down onto the floor under the roof.
        assert_eq!(floor_below(16.5, 0, column(house)), Some(7.0));
        // A room too low to stand in is passed by.
        assert_eq!(floor_above(2.0, 20, column("##..#.#....")), Some(7.0));
    }

    #[test]
    fn slabs_and_fences_set_the_feet() {
        assert_eq!(stand_above(1, 10, column("#_...")), Some(1.5));
        // A fence top at 1.5: the body reaches into blocks 2 to 3.
        assert_eq!(stand_above(1, 10, column("#|...")), Some(2.5));
        assert_eq!(
            stand_above(1, 10, column("#|.#....")),
            Some(4.0),
            "no room above the fence: onto the block above"
        );
    }

    #[test]
    fn through_a_wall() {
        // A wall at x 5 to 6 along the x axis, the ground at y 63.
        let world = |[x, y, _]: [i32; 3]| {
            if y <= 63 || (5..=6).contains(&x) { Collision::Full } else { Collision::None }
        };
        let eye = [0.5, 65.62, 0.5];
        let to = through(eye, [1.0, 0.0, 0.0], 1.62, 64.0, world).unwrap();
        assert_eq!(to, [7.5, 65.62, 0.5]);
        assert_eq!(through(eye, [-1.0, 0.0, 0.0], 1.62, 64.0, world), None, "nothing in the way");
        let thick = |[x, y, _]: [i32; 3]| if y <= 63 || x >= 5 { Collision::Full } else { Collision::None };
        assert_eq!(through(eye, [1.0, 0.0, 0.0], 1.62, 64.0, thick), None, "no room beyond");
    }
}
