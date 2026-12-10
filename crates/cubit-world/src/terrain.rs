//! Terrain brushes: erode, dilate and morph, raise and lower, gravity,
//! snow, splatter and heightmaps, as WorldEdit's brushes of those names do
//! them, on the region a stroke covers.
//!
//! WorldEdit applies a brush once per click, to a sphere or cylinder around
//! the block clicked. Cubit's stroke covers the region its tip passed over,
//! and a terrain brush works on that whole region at once: the same rules,
//! with "in the sphere" read as "in the stroke's region". Each works out its
//! result from the blocks as they are before it, then sets them, as
//! WorldEdit's do (they read the world and write afterwards):
//!
//! - **Morph** (`/brush morph`; erode is 2, 1, 5, 1 and dilate 5, 1, 2, 1):
//!   `erode passes` times, every solid block of the region with at least
//!   `erode faces` of its six neighbours air or liquid becomes the most
//!   common of those neighbours (the first found in the order north, east,
//!   south, west, up, down, on a tie); then `dilate passes` times, every air
//!   or liquid block with at least `dilate faces` solid neighbours becomes
//!   the most common of them. Each pass reads the result of the one before.
//! - **Raise** and **lower** (`/brush raise`, `/brush lower`: deform
//!   `y-=1` and `y+=1`): each block of the region becomes the one below it
//!   (raise) or above it (lower).
//! - **Gravity** (`/brush gravity`): in each column of the region, from the
//!   bottom up, every block that is not air falls onto the lowest air below
//!   it; liquids fall too.
//! - **Snow** (`/brush snow`, from WorldEdit's snow simulator): on each
//!   column's highest ground (a block something cannot move through, or
//!   water), still water freezes to ice and a layer of snow goes on top,
//!   where the game lets snow lie; with `stack`, snow already there grows a
//!   layer, a seventh layer becoming a snow block.
//! - **Splatter** (`/brush splatter`): each block of the region becomes the
//!   pattern by chance, sure at the stroke's line and rarer away from it:
//!   kept when a draw from 0 to 1 is at most `(d / r)² × decay / 5`, `d` the
//!   distance to the nearest point of the stroke. The draws come from the
//!   operation's seed, so a preview and its result are the same.
//! - **Heightmap** (`/brush heightmap`): a grey picture laid over the
//!   square around the point clicked raises each column by its brightness
//!   times the intensity (its surface block repeated upwards), or with
//!   `erase` cuts it down; `flatten` keeps it to the height of the point.
//!
//! What moves takes its block's data with it, as WorldEdit's raise, lower
//! and gravity do: a chest keeps its contents. A block raised into the
//! region from below it is a copy and comes without data, so nothing is
//! doubled. Morph, snow, splatter and heightmaps set blocks only.

use std::collections::HashMap;

use cubit_chunk::BlockState;
use cubit_nbt::Compound;

use crate::stage::Pattern;

/// The largest box of blocks a terrain brush reads at once: 32 million.
pub const TERRAIN_MAX: u64 = 32 << 20;

/// What a terrain stroke does.
#[derive(Clone, Debug, PartialEq)]
pub enum Terrain {
    Morph {
        erode_faces: u8,
        erode_passes: u8,
        dilate_faces: u8,
        dilate_passes: u8,
    },
    Raise,
    Lower,
    Gravity,
    Snow {
        stack: bool,
    },
    /// `decay` from 0 to 10, as WorldEdit's; `points` the stroke's line, `radius` its tip.
    Splatter {
        pattern: Pattern,
        decay: u8,
        seed: u64,
        points: Vec<[i32; 3]>,
        radius: f64,
    },
    Heightmap(Heightmap),
}

impl Terrain {
    /// True when blocks move and take their data with them.
    pub(crate) fn moves_data(&self) -> bool {
        matches!(self, Self::Raise | Self::Lower | Self::Gravity)
    }
}

/// A grey picture for the heightmap brush.
#[derive(Clone, Debug, PartialEq)]
pub struct Heightmap {
    /// Brightness from 0 to 255, row by row, `width` wide.
    pub grey: std::sync::Arc<Vec<u8>>,
    pub width: u32,
    pub height: u32,
    pub intensity: f64,
    pub erase: bool,
    pub flatten: bool,
    /// The point clicked, and the square's half width.
    pub centre: [i32; 3],
    pub size: i32,
}

impl Heightmap {
    /// The picture's brightness from 0 to 1 at column `x`, `z` of a square
    /// `side` wide: the picture scaled to the square, nearest pixel.
    fn at(&self, x: i32, z: i32, side: i32) -> f64 {
        if self.width == 0 || self.height == 0 || side <= 0 {
            return 0.0;
        }
        let px = (i64::from(x) * i64::from(self.width) / i64::from(side)).clamp(0, i64::from(self.width) - 1);
        let pz =
            (i64::from(z) * i64::from(self.height) / i64::from(side)).clamp(0, i64::from(self.height) - 1);
        let i = usize::try_from(pz * i64::from(self.width) + px).unwrap_or(0);
        f64::from(self.grey.get(i).copied().unwrap_or(0)) / 255.0
    }
}

/// The blocks a terrain brush reads: a box of states as indices into a
/// palette, which blocks of it the stroke's region holds, and the data of
/// the blocks that have some.
pub(crate) struct Blocks {
    pub min: [i32; 3],
    pub size: [usize; 3],
    pub palette: Vec<BlockState>,
    pub index: HashMap<BlockState, u16>,
    pub states: Vec<u16>,
    pub inside: Vec<bool>,
    pub data: HashMap<[i32; 3], Compound>,
    /// Per palette entry: air, liquid, something to stand on, and its
    /// collision, worked out once.
    pub kinds: Vec<Kind>,
    pub data_version: i32,
}

/// What a block is to the brushes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Kind {
    pub air: bool,
    pub liquid: bool,
    /// Something cannot move through it (WorldEdit's "solid").
    pub solid: bool,
    /// Snow lies on it, as the game's snow layer decides.
    pub holds_snow: bool,
}

pub(crate) fn kind_of(state: &BlockState, data_version: i32) -> Kind {
    let name = state.name.as_str();
    let air = matches!(name, "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air");
    let liquid = matches!(name, "minecraft:water" | "minecraft:lava" | "minecraft:bubble_column");
    let collision = cubit_registry::collision(state, data_version);
    // The game's snow layer survives on a block whose top face is whole, on
    // honey, soul sand and mud, never on ice, packed ice or a barrier; a
    // stack of 8 layers holds another. A block whose top the table cannot
    // tell is whole gets no snow, rather than snow the game would drop.
    let holds_snow = match name {
        "minecraft:ice" | "minecraft:packed_ice" | "minecraft:barrier" => false,
        "minecraft:honey_block" | "minecraft:soul_sand" | "minecraft:mud" => true,
        "minecraft:snow" => state.property("layers") == Some("8"),
        _ => collision == cubit_registry::Collision::Full,
    };
    Kind { air, liquid, solid: collision.blocks_movement(), holds_snow }
}

impl Blocks {
    pub fn new(min: [i32; 3], max: [i32; 3], data_version: i32) -> Self {
        let size = [0, 1, 2].map(|a| usize::try_from(max[a] - min[a] + 1).unwrap_or(0));
        let n = size[0] * size[1] * size[2];
        let mut b = Self {
            min,
            size,
            palette: Vec::new(),
            index: HashMap::new(),
            states: vec![0; n],
            inside: vec![false; n],
            data: HashMap::new(),
            kinds: Vec::new(),
            data_version,
        };
        b.intern(&BlockState::new("minecraft:air"));
        b
    }

    /// The palette index of a state, completed to all its properties so
    /// that states stored in short forms compare as the game reads them.
    pub fn intern(&mut self, state: &BlockState) -> u16 {
        if let Some(&i) = self.index.get(state) {
            return i;
        }
        let complete = cubit_registry::complete(state, self.data_version).into_owned();
        if let Some(&i) = self.index.get(&complete) {
            self.index.insert(state.clone(), i);
            return i;
        }
        let i = u16::try_from(self.palette.len()).unwrap_or(u16::MAX);
        self.kinds.push(kind_of(&complete, self.data_version));
        self.index.insert(state.clone(), i);
        self.index.insert(complete.clone(), i);
        self.palette.push(complete);
        i
    }

    pub fn slot(&self, p: [i32; 3]) -> Option<usize> {
        let mut at = [0usize; 3];
        for a in 0..3 {
            let d = p[a] - self.min[a];
            if d < 0 || usize::try_from(d).ok()? >= self.size[a] {
                return None;
            }
            at[a] = usize::try_from(d).ok()?;
        }
        Some((at[1] * self.size[2] + at[2]) * self.size[0] + at[0])
    }

    fn top(&self) -> i32 {
        self.min[1] + i32::try_from(self.size[1]).unwrap_or(0) - 1
    }

    /// Every position of the region, bottom to top.
    fn region(&self) -> impl Iterator<Item = [i32; 3]> + '_ {
        let [sx, sy, sz] = self.size.map(|s| i32::try_from(s).unwrap_or(0));
        (0..sy)
            .flat_map(move |y| {
                (0..sz).flat_map(move |z| {
                    (0..sx).map(move |x| [self.min[0] + x, self.min[1] + y, self.min[2] + z])
                })
            })
            .filter(|&p| self.slot(p).is_some_and(|i| self.inside[i]))
    }

    /// The region's columns, each with the heights it holds, bottom first.
    fn columns(&self) -> Vec<([i32; 2], Vec<i32>)> {
        let mut cols: HashMap<[i32; 2], Vec<i32>> = HashMap::new();
        for p in self.region() {
            cols.entry([p[0], p[2]]).or_default().push(p[1]);
        }
        let mut out: Vec<_> = cols.into_iter().collect();
        out.sort_by_key(|(k, _)| *k);
        out
    }
}

/// What a terrain brush sets: blocks, and data that moves with a block,
/// with whether that block stays as it was (only its data changes).
#[derive(Default, Debug)]
pub(crate) struct Planned {
    pub blocks: Vec<([i32; 3], BlockState)>,
    pub data: Vec<([i32; 3], Compound, bool)>,
}

const FACES: [[i32; 3]; 6] = [[0, 0, -1], [1, 0, 0], [0, 0, 1], [-1, 0, 0], [0, 1, 0], [0, -1, 0]];

/// Works out what `terrain` sets in `b`.
pub(crate) fn plan(terrain: &Terrain, b: &mut Blocks) -> Planned {
    match terrain {
        Terrain::Morph { erode_faces, erode_passes, dilate_faces, dilate_passes } => {
            morph(b, *erode_faces, *erode_passes, *dilate_faces, *dilate_passes)
        }
        Terrain::Raise => shift(b, -1),
        Terrain::Lower => shift(b, 1),
        Terrain::Gravity => gravity(b),
        Terrain::Snow { stack } => snow(b, *stack),
        Terrain::Splatter { pattern, decay, seed, points, radius } => {
            splatter(b, pattern, *decay, *seed, points, *radius)
        }
        Terrain::Heightmap(h) => heightmap(b, h),
    }
}

fn changes(b: &Blocks, next: &[u16]) -> Planned {
    let mut out = Planned::default();
    for p in b.region() {
        let i = b.slot(p).unwrap_or(0);
        if next[i] != b.states[i] {
            out.blocks.push((p, b.palette[usize::from(next[i])].clone()));
        }
    }
    out
}

fn morph(b: &Blocks, erode_faces: u8, erode_passes: u8, dilate_faces: u8, dilate_passes: u8) -> Planned {
    let mut cur = b.states.clone();
    let region: Vec<[i32; 3]> = b.region().collect();
    // Erode works on solids, counting air and liquid around them; dilate the other way round.
    let passes = std::iter::repeat_n((true, erode_faces), usize::from(erode_passes))
        .chain(std::iter::repeat_n((false, dilate_faces), usize::from(dilate_passes)));
    for (erode, min_faces) in passes {
        let mut next = cur.clone();
        for &p in &region {
            let i = b.slot(p).unwrap_or(0);
            let open = |s: u16| {
                let k = b.kinds[usize::from(s)];
                k.air || k.liquid
            };
            if open(cur[i]) == erode {
                continue;
            }
            let mut freq: Vec<(u16, u32)> = Vec::new();
            let (mut total, mut high, mut highest) = (0u32, 0u32, cur[i]);
            for d in FACES {
                // A neighbour outside the box read is unknown: it counts as nothing.
                let Some(j) = b.slot([p[0] + d[0], p[1] + d[1], p[2] + d[2]]) else { continue };
                let a = cur[j];
                if open(a) != erode {
                    continue;
                }
                total += 1;
                let f = match freq.iter_mut().find(|(s, _)| *s == a) {
                    Some((_, n)) => {
                        *n += 1;
                        *n
                    }
                    None => {
                        freq.push((a, 1));
                        1
                    }
                };
                if f > high {
                    high = f;
                    highest = a;
                }
            }
            if total >= u32::from(min_faces) {
                next[i] = highest;
            }
        }
        cur = next;
    }
    changes(b, &cur)
}

/// Raise (`from` -1: each block takes the one below it) or lower (+1).
fn shift(b: &Blocks, from: i32) -> Planned {
    let mut out = Planned::default();
    for p in b.region() {
        let i = b.slot(p).unwrap_or(0);
        let source = [p[0], p[1] + from, p[2]];
        // A source outside the box read (beyond the world's height) is unknown: the block stays.
        let Some(j) = b.slot(source) else { continue };
        let s = b.states[j];
        let moved_data = b.data.get(&source);
        let source_inside = b.slot(source).is_some_and(|j| b.inside[j]);
        if s != b.states[i] {
            out.blocks.push((p, b.palette[usize::from(s)].clone()));
        }
        // Data moves with its block within the region; a copy from outside comes without.
        if let Some(d) = moved_data
            && source_inside
        {
            out.data.push((p, d.clone(), s == b.states[i]));
        }
    }
    out
}

fn gravity(b: &Blocks) -> Planned {
    let mut out = Planned::default();
    for ([x, z], ys) in b.columns() {
        let mut lowest_air: Option<i32> = None;
        let mut column: Vec<(i32, u16, Option<Compound>)> = Vec::new();
        let mut removed: Vec<i32> = Vec::new();
        for &y in &ys {
            let s = b.states[b.slot([x, y, z]).unwrap_or(0)];
            if b.kinds[usize::from(s)].air {
                lowest_air.get_or_insert(y);
                continue;
            }
            let Some(to) = lowest_air else { continue };
            // The next air is the block above where this one lands, within the column's part of the region.
            lowest_air = ys.iter().copied().find(|&h| h > to);
            removed.retain(|&r| r != to);
            column.push((to, s, b.data.get(&[x, y, z]).cloned()));
            removed.push(y);
        }
        for (y, s, data) in column {
            out.blocks.push(([x, y, z], b.palette[usize::from(s)].clone()));
            if let Some(d) = data {
                out.data.push(([x, y, z], d, false));
            }
        }
        for y in removed {
            out.blocks.push(([x, y, z], BlockState::new("minecraft:air")));
        }
    }
    out
}

fn snow(b: &mut Blocks, stack: bool) -> Planned {
    let mut out = Planned::default();
    let top = b.top();
    for ([x, z], _) in b.columns() {
        // The column's ground: its highest block of the box read that is
        // ground, from the top down (WorldEdit's layer visitor).
        let ground = (b.min[1]..=top).rev().find(|&y| {
            let s = b.states[b.slot([x, y, z]).unwrap_or(0)];
            let name = b.palette[usize::from(s)].name.as_str();
            let k = b.kinds[usize::from(s)];
            if k.air || (stack && name == "minecraft:snow") {
                return false;
            }
            name == "minecraft:water" || k.solid
        });
        let Some(y) = ground else { continue };
        let here = b.palette[usize::from(b.states[b.slot([x, y, z]).unwrap_or(0)])].clone();
        if here.name == "minecraft:water" {
            if here.property("level").is_none_or(|l| l == "0") {
                out.blocks.push(([x, y, z], BlockState::new("minecraft:ice")));
            }
            continue;
        }
        if y >= top {
            continue;
        }
        let above_at = [x, y + 1, z];
        let above = b.palette[usize::from(b.states[b.slot(above_at).unwrap_or(0)])].clone();
        let above_kind = kind_of(&above, b.data_version);
        if stack && above.name == "minecraft:snow" {
            let layers: u8 = above.property("layers").and_then(|l| l.parse().ok()).unwrap_or(1);
            let next =
                if layers >= 7 { BlockState::new("minecraft:snow_block") } else { snow_layers(layers + 1) };
            out.blocks.push((above_at, next));
            continue;
        }
        if !above_kind.air {
            continue;
        }
        let below = b.states[b.slot([x, y, z]).unwrap_or(0)];
        if !b.kinds[usize::from(below)].holds_snow {
            continue;
        }
        out.blocks.push((above_at, snow_layers(1)));
    }
    out
}

fn snow_layers(n: u8) -> BlockState {
    BlockState { name: "minecraft:snow".to_owned(), properties: vec![("layers".to_owned(), n.to_string())] }
}

/// A draw from 0 to 1 for a block, the same for the same seed and block.
fn draw(seed: u64, p: [i32; 3]) -> f64 {
    let mut h = seed ^ 0x9E37_79B9_7F4A_7C15;
    for v in p {
        h ^= u64::from(v.cast_unsigned());
        h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
        h ^= h >> 31;
    }
    h = h.wrapping_mul(0x94D0_49BB_1331_11EB);
    h ^= h >> 29;
    #[allow(clippy::cast_precision_loss)] // 53 bits are what a double holds.
    let f = (h >> 11) as f64 / (1u64 << 53) as f64;
    f
}

fn splatter(
    b: &Blocks,
    pattern: &Pattern,
    decay: u8,
    seed: u64,
    points: &[[i32; 3]],
    radius: f64,
) -> Planned {
    let mut out = Planned::default();
    // The stroke's points by cell of the tip's size, to find the nearest quickly.
    #[allow(clippy::cast_possible_truncation)] // Radii are at most 64.
    let cell = (radius.ceil() as i32).max(1);
    let mut grid: HashMap<[i32; 3], Vec<[i32; 3]>> = HashMap::new();
    for &p in points {
        grid.entry(p.map(|v| v.div_euclid(cell))).or_default().push(p);
    }
    let decay = f64::from(decay.min(10)) / 10.0;
    for p in b.region() {
        let key = p.map(|v| v.div_euclid(cell));
        let mut best = f64::INFINITY;
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    for q in grid.get(&[key[0] + dx, key[1] + dy, key[2] + dz]).into_iter().flatten() {
                        let d: f64 = (0..3).map(|a| f64::from(p[a] - q[a]).powi(2)).sum();
                        best = best.min(d);
                    }
                }
            }
        }
        let ratio = if radius > 0.0 { best / (radius * radius) } else { 0.0 };
        // WorldEdit's splatter mask: replaced when a draw is above ratio × decay × 2.
        if draw(seed, p) > ratio * decay * 2.0 {
            let state = pattern.pick(p);
            let i = b.slot(p).unwrap_or(0);
            if *state != b.palette[usize::from(b.states[i])] {
                out.blocks.push((p, state.clone()));
            }
        }
    }
    out
}

fn heightmap(b: &Blocks, h: &Heightmap) -> Planned {
    let mut out = Planned::default();
    let side = h.size * 2 + 1;
    let (bottom, top) = (b.min[1], b.top());
    for off_x in -h.size..=h.size {
        for off_z in -h.size..=h.size {
            let (x, z) = (h.centre[0] + off_x, h.centre[2] + off_z);
            if b.slot([x, bottom, z]).is_none() {
                continue;
            }
            // The column's highest solid block, or the bottom when it has none (WorldEdit's highest terrain block).
            let surface = (bottom..=top)
                .rev()
                .find(|&y| b.kinds[usize::from(b.states[b.slot([x, y, z]).unwrap_or(0)])].solid)
                .unwrap_or(bottom);
            let height = h.at(off_x + h.size, off_z + h.size, side) * h.intensity;
            let base = b.states[b.slot([x, surface, z]).unwrap_or(0)];
            let mut y = 0.0;
            while y < height {
                #[allow(clippy::cast_possible_truncation)] // Heights are within the world's.
                let k = y as i32;
                if h.erase {
                    let at = surface - k;
                    if (!h.flatten || at > h.centre[1]) && at >= bottom {
                        let i = b.slot([x, at, z]).unwrap_or(0);
                        if !b.kinds[usize::from(b.states[i])].air {
                            out.blocks.push(([x, at, z], BlockState::new("minecraft:air")));
                        }
                    }
                } else {
                    let at = surface + k;
                    if (!h.flatten || at <= h.centre[1]) && at <= top {
                        let i = b.slot([x, at, z]).unwrap_or(0);
                        if b.states[i] != base {
                            out.blocks.push(([x, at, z], b.palette[usize::from(base)].clone()));
                        }
                    }
                }
                y += 1.0;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const DV: i32 = 4671;

    /// A box of `stone` up to `ground`, air above, the whole box the region.
    fn ground(min: [i32; 3], max: [i32; 3], ground: i32) -> Blocks {
        let mut b = Blocks::new(min, max, DV);
        let stone = b.intern(&BlockState::new("minecraft:stone"));
        for y in min[1]..=max[1] {
            for z in min[2]..=max[2] {
                for x in min[0]..=max[0] {
                    let i = b.slot([x, y, z]).unwrap();
                    b.inside[i] = true;
                    if y <= ground {
                        b.states[i] = stone;
                    }
                }
            }
        }
        b
    }

    fn set(b: &mut Blocks, p: [i32; 3], name: &str) {
        let s = b.intern(&name.parse::<BlockState>().unwrap());
        let i = b.slot(p).unwrap();
        b.states[i] = s;
    }

    fn names(p: &Planned) -> Vec<([i32; 3], String)> {
        let mut v: Vec<_> = p.blocks.iter().map(|(at, s)| (*at, s.to_string())).collect();
        v.sort();
        v
    }

    #[test]
    fn erode_takes_a_lone_spike_and_dilate_fills_a_pit() {
        let mut b = ground([0, 0, 0], [4, 4, 4], 1);
        set(&mut b, [2, 2, 2], "minecraft:stone");
        // Erode preset (2, 1, 5, 1): the spike has 5 open faces, so it goes; nothing else changes.
        let e = morph(&b, 2, 1, 5, 1);
        assert_eq!(names(&e), [([2, 2, 2], "minecraft:air".to_owned())]);
        let mut b = ground([0, 0, 0], [4, 4, 4], 1);
        set(&mut b, [2, 1, 2], "minecraft:air");
        // Dilate preset (5, 1, 2, 1): the pit has 5 solid faces, so it fills with stone.
        let d = morph(&b, 5, 1, 2, 1);
        assert_eq!(names(&d), [([2, 1, 2], "minecraft:stone".to_owned())]);
    }

    #[test]
    fn morph_reads_each_pass_from_the_one_before() {
        // A 1-wide spike two high: one erode pass takes only its top (4 open
        // faces beside the lower one's 4 and the top's 5, threshold 5).
        let mut b = ground([0, 0, 0], [4, 5, 4], 1);
        set(&mut b, [2, 2, 2], "minecraft:stone");
        set(&mut b, [2, 3, 2], "minecraft:stone");
        assert_eq!(names(&morph(&b, 5, 1, 9, 0)), [([2, 3, 2], "minecraft:air".to_owned())]);
        // Two passes take both: the second sees the first's result.
        assert_eq!(morph(&b, 5, 2, 9, 0).blocks.len(), 2);
    }

    #[test]
    fn raise_and_lower_move_the_ground_one_block() {
        let b = ground([0, 0, 0], [0, 4, 0], 1);
        assert_eq!(names(&shift(&b, -1)), [([0, 2, 0], "minecraft:stone".to_owned())]);
        assert_eq!(names(&shift(&b, 1)), [([0, 1, 0], "minecraft:air".to_owned())]);
    }

    #[test]
    fn gravity_drops_blocks_onto_the_lowest_air_keeping_their_order() {
        let mut b = ground([0, 0, 0], [0, 6, 0], 0);
        set(&mut b, [0, 3, 0], "minecraft:sand");
        set(&mut b, [0, 5, 0], "minecraft:gravel");
        let p = gravity(&b);
        assert_eq!(
            names(&p),
            [
                ([0, 1, 0], "minecraft:sand".to_owned()),
                ([0, 2, 0], "minecraft:gravel".to_owned()),
                ([0, 3, 0], "minecraft:air".to_owned()),
                ([0, 5, 0], "minecraft:air".to_owned()),
            ]
        );
    }

    #[test]
    fn snow_lies_where_the_game_keeps_it_and_water_freezes() {
        let mut b = ground([0, 0, 0], [3, 3, 0], 1);
        set(&mut b, [1, 1, 0], "minecraft:water");
        set(&mut b, [2, 1, 0], "minecraft:ice");
        set(&mut b, [3, 1, 0], "minecraft:oak_fence");
        let p = snow(&mut b, false);
        assert_eq!(
            names(&p),
            [([0, 2, 0], "minecraft:snow[layers=1]".to_owned()), ([1, 1, 0], "minecraft:ice".to_owned())],
            "none on ice or a fence"
        );
        // Stacking grows a layer; a seventh becomes a snow block.
        set(&mut b, [0, 2, 0], "minecraft:snow[layers=3]");
        set(&mut b, [1, 2, 0], "minecraft:snow[layers=7]");
        set(&mut b, [1, 1, 0], "minecraft:stone");
        let p = snow(&mut b, true);
        let n = names(&p);
        assert!(n.contains(&([0, 2, 0], "minecraft:snow[layers=4]".to_owned())), "{n:?}");
        assert!(n.contains(&([1, 2, 0], "minecraft:snow_block".to_owned())), "{n:?}");
    }

    #[test]
    fn splatter_is_sure_at_the_line_and_the_same_for_the_same_seed() {
        let b = ground([-4, 0, -4], [4, 0, 4], -1);
        let pattern = Pattern::single(BlockState::new("minecraft:stone"));
        let one = splatter(&b, &pattern, 10, 7, &[[0, 0, 0]], 4.0);
        assert!(one.blocks.iter().any(|(p, _)| *p == [0, 0, 0]), "the centre always");
        assert!(one.blocks.len() < 81, "not every block at decay 10");
        let again = splatter(&b, &pattern, 10, 7, &[[0, 0, 0]], 4.0);
        assert_eq!(names(&one), names(&again), "a preview is its result");
        assert_eq!(splatter(&b, &pattern, 0, 7, &[[0, 0, 0]], 4.0).blocks.len(), 81, "decay 0 fills it");
    }

    #[test]
    fn a_heightmap_raises_by_brightness() {
        let b = ground([-1, 0, -1], [1, 10, 1], 2);
        let white = Heightmap {
            grey: std::sync::Arc::new(vec![255; 9]),
            width: 3,
            height: 3,
            intensity: 4.0,
            erase: false,
            flatten: false,
            centre: [0, 2, 0],
            size: 1,
        };
        // Height 4 from the surface block (y 2) up: 2..5 set, the surface already stone.
        let p = heightmap(&b, &white);
        assert_eq!(p.blocks.len(), 9 * 3);
        let erase = Heightmap { erase: true, intensity: 2.0, ..white.clone() };
        assert_eq!(heightmap(&b, &erase).blocks.len(), 9 * 2, "the surface and the one below");
        let flat = Heightmap { flatten: true, centre: [0, 3, 0], ..white };
        assert_eq!(heightmap(&b, &flat).blocks.len(), 9, "only up to the point's height");
    }
}
