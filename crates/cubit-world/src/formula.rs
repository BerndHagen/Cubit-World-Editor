//! Shapes and deformations by formula, WorldEdit's `//generate`,
//! `//generatebiome` and `//deform`: an expression ([`crate::expr`])
//! computed for each block in a frame of coordinates laid over the
//! selection.

use std::sync::Arc;

use cubit_chunk::BlockState;

use crate::clipboard::Clipboard;
use crate::expr::{Computed, Expr, Seen};
use crate::mask::Around;
use crate::stage::Selection;

/// What x, y and z mean to a formula.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Origin {
    /// -1 to 1 from one side of the selection's box to the other
    /// (WorldEdit's default); an axis one block long has only 0.
    Scaled,
    /// Blocks from the middle of the selection's box (`-c`).
    Centre,
    /// The world's own coordinates (`-r`).
    World,
    /// Blocks from a place (`-o`, where it is the player's).
    At([f64; 3]),
}

/// Coordinates laid over a selection: a block's are `(block - zero) / unit`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    zero: [f64; 3],
    unit: [f64; 3],
}

impl Frame {
    pub fn over(selection: &Selection, origin: Origin) -> Self {
        let (min, max) = (selection.min.map(f64::from), selection.max.map(f64::from));
        let centre = [0, 1, 2].map(|i| (min[i] + max[i]) * 0.5);
        match origin {
            Origin::World => Self { zero: [0.0; 3], unit: [1.0; 3] },
            Origin::At(zero) => Self { zero, unit: [1.0; 3] },
            Origin::Centre => Self { zero: centre, unit: [1.0; 3] },
            Origin::Scaled => {
                let half = [0, 1, 2].map(|i| if max[i] > min[i] { max[i] - centre[i] } else { 1.0 });
                Self { zero: centre, unit: half }
            }
        }
    }

    /// A block's coordinates.
    pub fn of(&self, block: [i32; 3]) -> [f64; 3] {
        [0, 1, 2].map(|i| (f64::from(block[i]) - self.zero[i]) / self.unit[i])
    }

    /// The block nearest to coordinates; `None` where they are no number or
    /// beyond any world.
    pub fn block(&self, at: [f64; 3]) -> Option<[i32; 3]> {
        let v = [0, 1, 2].map(|i| (at[i] * self.unit[i] + self.zero[i] + 0.5).floor());
        #[allow(clippy::cast_possible_truncation)] // Within the bound tested.
        v.iter().all(|v| v.abs() <= 40_000_000.0).then(|| v.map(|v| v as i32))
    }
}

/// A shape by formula: the blocks for which the expression is above 0.
#[derive(Clone, Debug, PartialEq)]
pub struct Formula {
    expr: Expr,
    frame: Frame,
    /// Only its blocks with a side against one outside it (`-h`).
    hollow: bool,
}

impl Formula {
    pub fn new(expr: Expr, frame: Frame, hollow: bool) -> Arc<Self> {
        Arc::new(Self { expr, frame, hollow })
    }

    /// Whether the formula looks at the world's blocks (`query`): then only
    /// [`Formula::made`] decides which it takes.
    pub fn asks(&self) -> bool {
        self.expr.asks()
    }

    /// Whether the formula knows the blocks by `type` and `data`, and may
    /// choose them itself.
    pub fn numbered(&self) -> bool {
        self.expr.numbered()
    }

    /// Whether what a program computed is inside the solid shape. A value
    /// that is no number (the root of a negative one) counts, as WorldEdit
    /// has it, which leaves out only values of 0 and less; a program without
    /// a result holds nothing.
    fn held(computed: Option<Computed>) -> Option<Computed> {
        computed.filter(|c| c.value > 0.0 || c.value.is_nan())
    }

    fn solid(&self, p: [i32; 3]) -> bool {
        Self::held(self.expr.run(self.frame.of(p), p)).is_some()
    }

    /// The blocks beside one, asked in WorldEdit's order.
    const SIDES: [[i32; 3]; 6] = [[1, 0, 0], [-1, 0, 0], [0, 0, 1], [0, 0, -1], [0, 1, 0], [0, -1, 0]];

    fn outside(p: [i32; 3], solid: impl Fn([i32; 3]) -> bool) -> bool {
        Self::SIDES.iter().any(|d| !solid([p[0] + d[0], p[1] + d[1], p[2] + d[2]]))
    }

    /// Whether the shape holds a block. Hollow, the formula is asked beyond
    /// the selection too, so a shape cut off by it stays open there.
    pub fn contains(&self, p: [i32; 3]) -> bool {
        self.solid(p) && (!self.hollow || Self::outside(p, |q| self.solid(q)))
    }

    /// The same in a world the formula may look at, and which block it sets
    /// where it chose one: `Some(None)` is `default`, the one it was to set.
    /// `default` is nothing for a shape that sets no blocks.
    pub(crate) fn made(
        &self,
        p: [i32; 3],
        around: &dyn Around,
        version: i32,
        default: &dyn Fn([i32; 3]) -> Option<BlockState>,
    ) -> Option<Option<BlockState>> {
        let numbers = |p| match default(p).and_then(|b| crate::numbers::of(&b, version)) {
            Some(n) => [f64::from(n >> 4), f64::from(n & 15)],
            None => [-1.0, -1.0],
        };
        let run = |p: [i32; 3], numbers| {
            let seen = Seen { around, version, frame: Some(&self.frame) };
            Self::held(self.expr.run_in(self.frame.of(p), p, numbers, Some(seen)))
        };
        let had = numbers(p);
        let made = run(p, had)?;
        if self.hollow && !Self::outside(p, |q| run(q, numbers(q)).is_some()) {
            return None;
        }
        let whole = |v: [f64; 2]| v.map(f64::trunc);
        // A number no block has leaves the block it was to set.
        Some(
            (whole(made.numbers) != whole(had))
                .then(|| crate::numbers::block(made.numbers, version))
                .flatten(),
        )
    }
}

/// A deformation: where each block of the selection is taken from.
#[derive(Clone, Debug, PartialEq)]
pub struct Deformation {
    pub expr: Expr,
    pub frame: Frame,
    /// Taken from a copy, not from the world (`-l`).
    pub copy: Option<Copied>,
}

/// A copy blocks are taken from, with its own coordinates laid over it: as
/// WorldEdit has it, -1 to 1 run across the copy as they do across the
/// selection, and the world's are those of where it was copied.
#[derive(Clone, Debug, PartialEq)]
pub struct Copied {
    pub clipboard: Arc<Clipboard>,
    frame: Frame,
}

impl Copied {
    pub fn new(clipboard: Arc<Clipboard>, origin: Origin) -> Self {
        let min = clipboard.origin();
        let size = clipboard.size().map(|s| i32::try_from(s).unwrap_or(i32::MAX).max(1));
        let max = [0, 1, 2].map(|i| min[i].saturating_add(size[i] - 1));
        // A place given is the player's in the world; in the copy it is its lowest corner.
        let origin = match origin {
            Origin::At(_) => Origin::At(min.map(f64::from)),
            other => other,
        };
        Self { frame: Frame::over(&Selection { min, max }, origin), clipboard }
    }
}

impl Deformation {
    /// The block that comes to `p`: the one nearest to where the program
    /// leaves x, y and z. `None` where that is nowhere.
    /// The world is there for a program that looks at it. For a
    /// deformation of a copy the block is a position in the copy.
    pub fn source(&self, p: [i32; 3], seen: Option<(&dyn Around, i32)>) -> Option<[i32; 3]> {
        let seen = seen.map(|(around, version)| Seen { around, version, frame: Some(&self.frame) });
        let at = self.expr.run_in(self.frame.of(p), p, [0.0; 2], seen)?.at;
        match &self.copy {
            None => self.frame.block(at),
            Some(copy) => {
                let min = copy.clipboard.origin();
                copy.frame.block(at).map(|b| [0, 1, 2].map(|i| b[i] - min[i]))
            }
        }
    }
}

/// Copies of a region turned evenly about an upright axis, WorldEdit's
/// `//revolve`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Revolution {
    /// How many stand around the axis, the region itself the first.
    pub count: u32,
    /// The axis, x and z: a whole number is the middle of that block, a half
    /// the border to the next.
    pub axis: [f64; 2],
}

/// The most copies of a [`Revolution`].
pub const REVOLVE_MAX: u32 = 360;

impl Revolution {
    /// How far copy `i` is turned: the cosine and sine, exact for quarter
    /// turns, and the quarter turns nearest to it, for the blocks' states.
    fn turn(self, i: u32) -> (f64, f64, i32) {
        if (4 * i).is_multiple_of(self.count) {
            let quarters = i32::try_from(4 * i / self.count).unwrap_or(0);
            let (c, s) = [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)]
                [usize::try_from(quarters.rem_euclid(4)).unwrap_or(0)];
            return (c, s, quarters);
        }
        let part = f64::from(i) / f64::from(self.count);
        let (s, c) = (part * std::f64::consts::TAU).sin_cos();
        #[allow(clippy::cast_possible_truncation)] // 0 to 4.
        let quarters = (part * 4.0).round() as i32;
        (c, s, quarters)
    }

    /// The blocks that copies of it would bring to `p`, with each copy's
    /// quarter turns, the last copy first, as it is laid over the others.
    /// Each block is looked for backwards from its new place, so a copy at
    /// an odd angle has no holes.
    pub fn sources(self, p: [i32; 3]) -> impl Iterator<Item = ([i32; 3], i32)> {
        let (dx, dz) = (f64::from(p[0]) - self.axis[0], f64::from(p[2]) - self.axis[1]);
        (1..self.count).rev().map(move |i| {
            let (c, s, quarters) = self.turn(i);
            let (x, z) = (self.axis[0] + dx * c + dz * s, self.axis[1] - dx * s + dz * c);
            // Nothing is farther from the axis than `p`: inside i32.
            #[allow(clippy::cast_possible_truncation)]
            let near = |v: f64| (v + 0.5).floor() as i32;
            ([near(x), p[1], near(z)], quarters)
        })
    }

    /// The box every copy of `from` lies in.
    pub fn bounds(self, from: &Selection) -> Selection {
        let far = |i: usize, axis: f64| {
            (f64::from(from.min[i]) - axis).abs().max((f64::from(from.max[i]) - axis).abs())
        };
        let r = far(0, self.axis[0]).hypot(far(2, self.axis[1])) + 1.0;
        #[allow(clippy::cast_possible_truncation)] // Worlds are 60 million blocks across.
        let span = |axis: f64| ((axis - r).floor() as i32, (axis + r).ceil() as i32);
        let ((x0, x1), (z0, z1)) = (span(self.axis[0]), span(self.axis[1]));
        Selection { min: [x0, from.min[1], z0], max: [x1, from.max[1], z1] }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_lie_over_the_selection_as_worldedits_flags_have_them() {
        let s = Selection::between([10, 60, -4], [20, 60, 5]);
        let scaled = Frame::over(&s, Origin::Scaled);
        assert_eq!(scaled.of([10, 60, -4]), [-1.0, 0.0, -1.0]);
        assert_eq!(scaled.of([20, 61, 5]), [1.0, 1.0, 1.0], "a flat axis counts in blocks");
        assert_eq!(scaled.block([1.0, 0.0, 1.0]), Some([20, 60, 5]));
        assert_eq!(Frame::over(&s, Origin::Centre).of([16, 60, 1]), [1.0, 0.0, 0.5]);
        assert_eq!(Frame::over(&s, Origin::World).of([16, 60, 1]), [16.0, 60.0, 1.0]);
        assert_eq!(Frame::over(&s, Origin::At([16.0, 60.0, 0.0])).of([16, 62, 1]), [0.0, 2.0, 1.0]);
        // The nearest block, halves up.
        assert_eq!(Frame::over(&s, Origin::World).block([1.5, -1.5, 2.49]), Some([2, -1, 2]));
        assert_eq!(scaled.block([f64::NAN, 0.0, 0.0]), None);
        assert_eq!(scaled.block([1e12, 0.0, 0.0]), None);
    }

    #[test]
    fn a_hollow_formula_keeps_what_touches_the_outside() {
        let s = Selection::between([0, 0, 0], [10, 10, 10]);
        let ball = |hollow| {
            let e = Expr::parse("x*x + y*y + z*z < 25").unwrap();
            Formula::new(e, Frame::over(&s, Origin::Centre), hollow)
        };
        let count = |f: &Formula| (0..1331).filter(|i| f.contains([i % 11, i / 11 % 11, i / 121])).count();
        let (solid, hollow) = (count(&ball(false)), count(&ball(true)));
        assert!(hollow < solid && hollow > 100);
        assert!(ball(false).contains([5, 5, 5]) && !ball(true).contains([5, 5, 5]));
        assert!(ball(true).contains([5, 5, 9]));
    }

    #[test]
    fn quarter_turns_are_exact_and_the_last_copy_lies_on_top() {
        let four = Revolution { count: 4, axis: [0.0, 0.0] };
        // North of the axis: copy 1 comes from the west (turned clockwise), 3 from the east.
        let all: Vec<_> = four.sources([0, 64, -5]).collect();
        assert_eq!(all, vec![([5, 64, 0], 3), ([0, 64, 5], 2), ([-5, 64, 0], 1)]);
        let b = four.bounds(&Selection::between([3, 60, -1], [5, 70, 1]));
        assert!(b.min[0] <= -5 && b.max[2] >= 5 && b.min[1] == 60 && b.max[1] == 70);
        // About the border between blocks 0 and 1, in both directions.
        let two = Revolution { count: 2, axis: [0.5, 0.5] };
        assert_eq!(two.sources([3, 0, 3]).next(), Some(([-2, 0, -2], 2)));
    }
}
