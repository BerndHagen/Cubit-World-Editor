//! The game's natural features: boulders, ice spikes, ore veins, geodes,
//! coral, lakes and more, one at a place or scattered over a region.
//!
//! The sizes, the blocks and what a feature may replace are those of the
//! game's own definitions (`data/minecraft/worldgen/feature/*.json` in
//! 26.3); the shapes are written anew and compared with features the
//! game's server placed, block by block and 192 of each kind
//! (`tools/gate/features.mjs`).
//!
//! A feature is worked out whole before any of it is set, and features set
//! one after the other see the ones before them.

use std::collections::{BTreeMap, HashSet};

use cubit_chunk::BlockState;

use crate::region::Region;
use crate::terrain::{Blocks, Planned, draw};
use crate::tree::Draws;

type Pos = [i32; 3];

/// Blocks read around the place of a feature: to its sides, above and below.
pub(crate) const REACH: [i32; 3] = [17, 24, 24];

/// What a feature is.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Shape {
    Boulder,
    IceSpike,
    /// A round patch in the ground: radius from, to, and layers up and down.
    Patch {
        block: &'static str,
        radius: (i32, i32),
        half: i32,
        into: &'static [&'static str],
    },
    /// A vein in the rock; `deep` its block in deepslate.
    Vein {
        block: &'static str,
        deep: Option<&'static str>,
        size: i32,
        into: &'static [&'static str],
    },
    Glowstone,
    Geode,
    Columns {
        reach: (i32, i32),
        height: (i32, i32),
    },
    Blob {
        block: &'static str,
    },
    Coral,
    Lake {
        fluid: &'static str,
    },
    /// Blocks heaped on the ground, each as likely as its weight says.
    Pile {
        blocks: &'static [(&'static str, i32)],
        turned: bool,
    },
    /// A trunk lying beside its stump.
    Fallen {
        log: &'static str,
        length: (i32, i32),
        vines: bool,
    },
    EndIsland,
    Kelp,
    Bamboo,
    Cactus,
    SugarCane,
}

/// Where a feature is put.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    /// On the ground.
    Ground,
    /// On the ground under water.
    Seabed,
    /// Inside rock.
    Rock,
    /// Under a roof.
    Roof,
    /// In the air.
    Air,
}

/// A kind of feature: what it is called and where it goes.
#[derive(Clone, Copy, Debug)]
pub struct KindInfo {
    /// As the command line and the app name it.
    pub id: &'static str,
    pub name: &'static str,
    pub group: &'static str,
    pub spot: Spot,
    /// The block shown for it, which a version needs to have; without `minecraft:`.
    pub block: &'static str,
    shape: Shape,
}

const SOIL: &[&str] = &["dirt", "grass_block"];
const ICY: &[&str] = &["dirt", "grass_block", "podzol", "coarse_dirt", "mycelium", "snow_block", "ice"];
const STONE: &[&str] = &["stone", "granite", "diorite", "andesite", "tuff", "deepslate"];
const NETHER: &[&str] = &["netherrack"];

const fn k(
    id: &'static str,
    name: &'static str,
    group: &'static str,
    spot: Spot,
    block: &'static str,
    shape: Shape,
) -> KindInfo {
    KindInfo { id, name, group, spot, block, shape }
}

const fn vein(
    id: &'static str,
    name: &'static str,
    block: &'static str,
    deep: Option<&'static str>,
    size: i32,
    into: &'static [&'static str],
) -> KindInfo {
    k(id, name, "Veins", Spot::Rock, block, Shape::Vein { block, deep, size, into })
}

/// Every kind, in the order a list shows them.
pub const KINDS: [KindInfo; 44] = [
    k("boulder", "Boulder", "On the ground", Spot::Ground, "mossy_cobblestone", Shape::Boulder),
    k("ice_spike", "Ice spike", "On the ground", Spot::Ground, "packed_ice", Shape::IceSpike),
    k("lava_lake", "Lava lake", "On the ground", Spot::Ground, "lava", Shape::Lake { fluid: "lava" }),
    k("pond", "Pond", "On the ground", Spot::Ground, "water", Shape::Lake { fluid: "water" }),
    k(
        "basalt_columns",
        "Basalt columns",
        "On the ground",
        Spot::Ground,
        "basalt",
        Shape::Columns { reach: (1, 1), height: (1, 4) },
    ),
    k(
        "large_basalt_columns",
        "Large basalt columns",
        "On the ground",
        Spot::Ground,
        "basalt",
        Shape::Columns { reach: (2, 3), height: (5, 10) },
    ),
    k(
        "ice_disk",
        "Ice patch",
        "Patches",
        Spot::Ground,
        "packed_ice",
        Shape::Patch { block: "packed_ice", radius: (2, 3), half: 1, into: ICY },
    ),
    k(
        "sand_disk",
        "Sand patch",
        "Patches",
        Spot::Ground,
        "sand",
        Shape::Patch { block: "sand", radius: (2, 6), half: 2, into: SOIL },
    ),
    k(
        "gravel_disk",
        "Gravel patch",
        "Patches",
        Spot::Ground,
        "gravel",
        Shape::Patch { block: "gravel", radius: (2, 5), half: 2, into: SOIL },
    ),
    k(
        "clay_disk",
        "Clay patch",
        "Patches",
        Spot::Ground,
        "clay",
        Shape::Patch { block: "clay", radius: (2, 3), half: 1, into: &["dirt", "clay"] },
    ),
    k(
        "hay_pile",
        "Hay pile",
        "Piles",
        Spot::Ground,
        "hay_block",
        Shape::Pile { blocks: &[("hay_block", 1)], turned: true },
    ),
    k(
        "pumpkin_pile",
        "Pumpkin pile",
        "Piles",
        Spot::Ground,
        "pumpkin",
        Shape::Pile { blocks: &[("pumpkin", 19), ("jack_o_lantern", 1)], turned: false },
    ),
    k(
        "melon_pile",
        "Melon pile",
        "Piles",
        Spot::Ground,
        "melon",
        Shape::Pile { blocks: &[("melon", 1)], turned: false },
    ),
    k(
        "ice_pile",
        "Ice pile",
        "Piles",
        Spot::Ground,
        "blue_ice",
        Shape::Pile { blocks: &[("blue_ice", 1), ("packed_ice", 5)], turned: false },
    ),
    k(
        "fallen_oak",
        "Fallen oak",
        "Plants",
        Spot::Ground,
        "oak_log",
        Shape::Fallen { log: "oak_log", length: (4, 7), vines: true },
    ),
    k(
        "fallen_birch",
        "Fallen birch",
        "Plants",
        Spot::Ground,
        "birch_log",
        Shape::Fallen { log: "birch_log", length: (5, 8), vines: false },
    ),
    k(
        "fallen_spruce",
        "Fallen spruce",
        "Plants",
        Spot::Ground,
        "spruce_log",
        Shape::Fallen { log: "spruce_log", length: (6, 10), vines: false },
    ),
    k(
        "fallen_jungle",
        "Fallen jungle tree",
        "Plants",
        Spot::Ground,
        "jungle_log",
        Shape::Fallen { log: "jungle_log", length: (4, 11), vines: true },
    ),
    k("bamboo", "Bamboo", "Plants", Spot::Ground, "bamboo", Shape::Bamboo),
    k("cactus", "Cactus", "Plants", Spot::Ground, "cactus", Shape::Cactus),
    k("sugar_cane", "Sugar cane", "Plants", Spot::Ground, "sugar_cane", Shape::SugarCane),
    k("coral", "Coral", "Under water", Spot::Seabed, "brain_coral_block", Shape::Coral),
    k("kelp", "Kelp", "Under water", Spot::Seabed, "kelp", Shape::Kelp),
    k("geode", "Amethyst geode", "In the rock", Spot::Rock, "amethyst_block", Shape::Geode),
    k("basalt_blob", "Basalt blob", "In the rock", Spot::Rock, "basalt", Shape::Blob { block: "basalt" }),
    k(
        "blackstone_blob",
        "Blackstone blob",
        "In the rock",
        Spot::Rock,
        "blackstone",
        Shape::Blob { block: "blackstone" },
    ),
    k("glowstone", "Glowstone", "Under a roof", Spot::Roof, "glowstone", Shape::Glowstone),
    k("end_island", "Small End island", "In the air", Spot::Air, "end_stone", Shape::EndIsland),
    vein("coal_vein", "Coal", "coal_ore", Some("deepslate_coal_ore"), 17, STONE),
    vein("copper_vein", "Copper", "copper_ore", Some("deepslate_copper_ore"), 10, STONE),
    vein("iron_vein", "Iron", "iron_ore", Some("deepslate_iron_ore"), 9, STONE),
    vein("gold_vein", "Gold", "gold_ore", Some("deepslate_gold_ore"), 9, STONE),
    vein("redstone_vein", "Redstone", "redstone_ore", Some("deepslate_redstone_ore"), 8, STONE),
    vein("lapis_vein", "Lapis lazuli", "lapis_ore", Some("deepslate_lapis_ore"), 7, STONE),
    vein("diamond_vein", "Diamond", "diamond_ore", Some("deepslate_diamond_ore"), 8, STONE),
    vein("emerald_vein", "Emerald", "emerald_ore", Some("deepslate_emerald_ore"), 3, STONE),
    vein("quartz_vein", "Nether quartz", "nether_quartz_ore", None, 14, NETHER),
    vein("nether_gold_vein", "Nether gold", "nether_gold_ore", None, 10, NETHER),
    vein("dirt_vein", "Dirt", "dirt", None, 33, STONE),
    vein("gravel_vein", "Gravel", "gravel", None, 33, STONE),
    vein("granite_vein", "Granite", "granite", None, 64, STONE),
    vein("diorite_vein", "Diorite", "diorite", None, 64, STONE),
    vein("andesite_vein", "Andesite", "andesite", None, 64, STONE),
    vein("tuff_vein", "Tuff", "tuff", None, 64, STONE),
];

impl KindInfo {
    /// The kind of an id such as `ice_spike`.
    pub fn parse(id: &str) -> Option<&'static Self> {
        KINDS.iter().find(|k| k.id == id)
    }

    /// Whether a version has its block.
    pub fn in_version(&self, data_version: i32) -> bool {
        cubit_registry::knows(data_version, &format!("minecraft:{}", self.block))
    }
}

fn plus(p: Pos, d: Pos) -> Pos {
    [p[0] + d[0], p[1] + d[1], p[2] + d[2]]
}

const SIDES: [Pos; 4] = [[0, 0, -1], [1, 0, 0], [0, 0, 1], [-1, 0, 0]];
const SIDE_NAMES: [&str; 4] = ["north", "east", "south", "west"];
const FACES: [Pos; 6] = [[0, 0, -1], [1, 0, 0], [0, 0, 1], [-1, 0, 0], [0, 1, 0], [0, -1, 0]];
const FACE_NAMES: [&str; 6] = ["north", "east", "south", "west", "up", "down"];

/// Blocks no feature breaks: the game's `#features_cannot_replace`.
const KEPT: [&str; 8] = [
    "bedrock",
    "spawner",
    "chest",
    "end_portal_frame",
    "reinforced_deepslate",
    "trial_spawner",
    "vault",
    "end_portal",
];

/// A feature being made: what it sets is kept apart until it is whole.
struct Site<'b> {
    b: &'b mut Blocks,
    r: Draws,
    made: BTreeMap<Pos, BlockState>,
}

impl Site<'_> {
    /// The block's name without `minecraft:`; none where nothing was read.
    fn name(&self, p: Pos) -> Option<String> {
        if let Some(s) = self.made.get(&p) {
            return Some(plain(&s.name).to_owned());
        }
        let i = self.b.slot(p).filter(|i| self.b.known[*i])?;
        Some(plain(&self.b.palette[usize::from(self.b.states[i])].name).to_owned())
    }

    fn is(&self, p: Pos, names: &[&str]) -> bool {
        self.name(p).is_some_and(|n| names.contains(&n.as_str()))
    }

    fn air(&self, p: Pos) -> bool {
        self.is(p, &["air", "cave_air", "void_air"])
    }

    /// Air, or a plant or snow that gives way.
    fn open(&self, p: Pos) -> bool {
        self.name(p).is_some_and(|n| gives_way(&n))
    }

    fn water(&self, p: Pos) -> bool {
        self.is(p, &["water", "seagrass", "tall_seagrass"])
    }

    fn solid(&self, p: Pos) -> bool {
        if let Some(s) = self.made.get(&p) {
            return crate::terrain::kind_of(s, self.b.data_version).solid;
        }
        let i = self.b.slot(p).filter(|i| self.b.known[*i]);
        i.is_some_and(|i| self.b.kinds[usize::from(self.b.states[i])].solid)
    }

    fn set(&mut self, p: Pos, block: &str) {
        self.state(p, BlockState::new(format!("minecraft:{block}")));
    }

    fn state(&mut self, p: Pos, state: BlockState) {
        if self.b.slot(p).is_some_and(|i| self.b.known[i]) {
            self.made.insert(p, state);
        }
    }

    fn below(&mut self, n: i32) -> i32 {
        self.r.below(n)
    }

    fn within(&mut self, (a, b): (i32, i32)) -> i32 {
        a + self.r.below(b - a + 1)
    }

    fn unit(&mut self) -> f64 {
        self.r.unit()
    }

    /// The first two of a shuffled list are as good as any two of it.
    fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            let j = usize::try_from(self.below(i32::try_from(i + 1).unwrap_or(1))).unwrap_or(0);
            items.swap(i, j);
        }
    }
}

fn plain(name: &str) -> &str {
    name.strip_prefix("minecraft:").unwrap_or(name)
}

fn gives_way(name: &str) -> bool {
    matches!(
        name,
        "air"
            | "cave_air"
            | "void_air"
            | "snow"
            | "grass"
            | "short_grass"
            | "tall_grass"
            | "fern"
            | "large_fern"
            | "dead_bush"
            | "vine"
            | "leaf_litter"
            | "bush"
            | "short_dry_grass"
            | "tall_dry_grass"
            | "crimson_roots"
            | "warped_roots"
            | "nether_sprouts"
    )
}

fn with(block: &str, properties: &[(&str, &str)]) -> BlockState {
    BlockState {
        name: format!("minecraft:{block}"),
        properties: properties.iter().map(|(k, v)| ((*k).into(), (*v).into())).collect(),
    }
}

/// Makes a feature at `at`: over the ground for one that stands on it, the
/// block itself for one in the rock or the air, below the roof for one that
/// hangs. What it set; `None` where it has no place.
fn make(b: &mut Blocks, kind: &KindInfo, at: Pos, seed: u64) -> Option<BTreeMap<Pos, BlockState>> {
    let mut s = Site { b, r: Draws::at(seed, at), made: BTreeMap::new() };
    let done = match kind.shape {
        Shape::Boulder => boulder(&mut s, at),
        Shape::IceSpike => ice_spike(&mut s, at),
        Shape::Patch { block, radius, half, into } => patch(&mut s, at, block, radius, half, into),
        Shape::Vein { block, deep, size, into } => ore(&mut s, at, block, deep, size, into),
        Shape::Glowstone => glowstone(&mut s, at),
        Shape::Geode => geode(&mut s, at),
        Shape::Columns { reach, height } => columns(&mut s, at, reach, height),
        Shape::Blob { block } => blob(&mut s, at, block),
        Shape::Coral => coral(&mut s, at),
        Shape::Lake { fluid } => lake(&mut s, at, fluid),
        Shape::Pile { blocks, turned } => pile(&mut s, at, blocks, turned),
        Shape::Fallen { log, length, vines } => fallen(&mut s, at, log, length, vines),
        Shape::EndIsland => end_island(&mut s, at),
        Shape::Kelp => kelp(&mut s, at),
        Shape::Bamboo => bamboo(&mut s, at),
        Shape::Cactus => cactus(&mut s, at),
        Shape::SugarCane => sugar_cane(&mut s, at),
    };
    let made = s.made;
    if !done || made.is_empty() {
        return None;
    }
    for (p, state) in &made {
        let v = b.intern(state);
        if let Some(i) = b.slot(*p) {
            b.states[i] = v;
        }
    }
    Some(made)
}

/// Three round lumps, each a little off the one before.
fn boulder(s: &mut Site<'_>, at: Pos) -> bool {
    let mut c = at;
    for _ in 0..3 {
        let [a, b, d] = [s.below(2), s.below(2), s.below(2)];
        let r = f64::from(a + b + d) * 0.333 + 0.5;
        for p in cube(c, [a, b, d]) {
            if distance(p, c) <= r * r {
                s.set(p, "mossy_cobblestone");
            }
        }
        c = plus(c, [s.below(2) - 1, -s.below(2), s.below(2) - 1]);
    }
    true
}

fn cube(c: Pos, [a, b, d]: Pos) -> Vec<Pos> {
    let mut out = Vec::new();
    for y in -b..=b {
        for z in -d..=d {
            for x in -a..=a {
                out.push(plus(c, [x, y, z]));
            }
        }
    }
    out
}

/// The square of how far two blocks are apart.
fn distance(p: Pos, q: Pos) -> f64 {
    (0..3).map(|i| f64::from(p[i] - q[i]).powi(2)).sum()
}

#[allow(clippy::cast_possible_truncation)] // Small numbers, rounded.
fn ceil(v: f64) -> i32 {
    v.ceil() as i32
}

#[allow(clippy::cast_possible_truncation)]
fn floor(v: f64) -> i32 {
    v.floor() as i32
}

fn ice_spike(s: &mut Site<'_>, at: Pos) -> bool {
    const INTO: [&str; 7] = ["air", "cave_air", "dirt", "snow_block", "ice", "snow", "grass_block"];
    // From the ground's own block up.
    let mut c = plus(at, [0, s.below(4) - 1, 0]);
    let height = s.below(4) + 7;
    let wide = height / 4 + s.below(2);
    if wide > 1 && s.below(60) == 0 {
        c[1] += 10 + s.below(30);
    }
    for up in 0..height {
        let r = (1.0 - f64::from(up) / f64::from(height)) * f64::from(wide);
        let l = ceil(r);
        for x in -l..=l {
            for z in -l..=l {
                let (dx, dz) = (f64::from(x.abs()) - 0.25, f64::from(z.abs()) - 0.25);
                if (x != 0 || z != 0) && dx * dx + dz * dz > r * r {
                    continue;
                }
                if (x.abs() == l || z.abs() == l) && s.unit() > 0.75 {
                    continue;
                }
                for y in [up, -up] {
                    let p = plus(c, [x, y, z]);
                    if (y == up || (up != 0 && l > 1)) && s.is(p, &INTO) {
                        s.set(p, "packed_ice");
                    }
                }
            }
        }
    }
    // Its foot goes down to where the land is, not below y 50.
    let foot = (wide - 1).clamp(0, 1);
    for x in -foot..=foot {
        for z in -foot..=foot {
            let mut p = plus(c, [x, -1, z]);
            let mut left = if x.abs() == 1 && z.abs() == 1 { s.below(5) } else { 50 };
            while p[1] > 50
                && s.is(
                    p,
                    &["air", "cave_air", "dirt", "snow_block", "ice", "snow", "grass_block", "packed_ice"],
                )
            {
                s.set(p, "packed_ice");
                p[1] -= 1;
                left -= 1;
                if left <= 0 {
                    p[1] -= s.below(5) + 1;
                    left = s.below(5);
                }
            }
        }
    }
    true
}

fn patch(s: &mut Site<'_>, at: Pos, block: &str, radius: (i32, i32), half: i32, into: &[&str]) -> bool {
    let r = s.within(radius);
    for x in -r..=r {
        for z in -r..=r {
            if x * x + z * z > r * r {
                continue;
            }
            for y in -half..=half {
                let p = plus(at, [x, y, z]);
                if s.is(p, into) {
                    // Sand over nothing would fall.
                    let hangs = block == "sand" && s.air(plus(p, [0, -1, 0]));
                    s.set(p, if hangs { "sandstone" } else { block });
                }
            }
        }
    }
    true
}

/// A string of round lumps along a line, thickest in the middle.
fn ore(s: &mut Site<'_>, at: Pos, block: &str, deep: Option<&str>, size: i32, into: &[&str]) -> bool {
    let turn = s.unit() * std::f64::consts::PI;
    let long = f64::from(size) / 8.0;
    let end = |sign: f64, y: i32| {
        [
            f64::from(at[0]) + sign * turn.sin() * long,
            f64::from(at[1] + y - 2),
            f64::from(at[2]) + sign * turn.cos() * long,
        ]
    };
    let (a, b) = (end(1.0, s.below(3)), end(-1.0, s.below(3)));
    let mut lumps: Vec<([f64; 3], f64)> = Vec::new();
    for n in 0..size {
        let t = f64::from(n) / f64::from(size);
        let c = [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t);
        let thick = s.unit() * f64::from(size) / 16.0;
        lumps.push((c, (((std::f64::consts::PI * t).sin() + 1.0) * thick + 1.0) / 2.0));
    }
    let mut placed = HashSet::new();
    for (c, r) in lumps {
        let [lo, hi] = [-r, r].map(|r| [0, 1, 2].map(|i: usize| floor(c[i] + r)));
        for x in lo[0]..=hi[0] {
            for y in lo[1]..=hi[1] {
                for z in lo[2]..=hi[2] {
                    let p = [x, y, z];
                    let d: f64 = (0..3).map(|i| ((f64::from(p[i]) + 0.5 - c[i]) / r).powi(2)).sum();
                    if d >= 1.0 || !placed.insert(p) || !s.is(p, into) {
                        continue;
                    }
                    let in_deep = s.is(p, &["deepslate", "tuff"]);
                    s.set(p, deep.filter(|_| in_deep).unwrap_or(block));
                }
            }
        }
    }
    true
}

fn glowstone(s: &mut Site<'_>, at: Pos) -> bool {
    if !s.air(at) || !s.is(plus(at, [0, 1, 0]), &["netherrack", "basalt", "blackstone"]) {
        return false;
    }
    s.set(at, "glowstone");
    for _ in 0..1500 {
        let p = plus(at, [s.below(8) - s.below(8), -s.below(12), s.below(8) - s.below(8)]);
        if s.air(p) && FACES.iter().filter(|d| s.is(plus(p, **d), &["glowstone"])).count() == 1 {
            s.set(p, "glowstone");
        }
    }
    true
}

/// Gradient noise over a few steps to every side: at each corner of a grid a
/// slope in one of twelve directions, blended between them.
struct Bumps([u8; 125]);

impl Bumps {
    fn new(r: &mut Draws) -> Self {
        Self([0; 125].map(|_: u8| u8::try_from(r.below(12)).unwrap_or(0)))
    }

    /// The noise at a place from 0 to 4 to every side, mostly within 0.7 of 0.
    fn at(&self, p: [f64; 3]) -> f64 {
        const SLOPES: [[f64; 3]; 12] = [
            [1.0, 1.0, 0.0],
            [-1.0, 1.0, 0.0],
            [1.0, -1.0, 0.0],
            [-1.0, -1.0, 0.0],
            [1.0, 0.0, 1.0],
            [-1.0, 0.0, 1.0],
            [1.0, 0.0, -1.0],
            [-1.0, 0.0, -1.0],
            [0.0, 1.0, 1.0],
            [0.0, -1.0, 1.0],
            [0.0, 1.0, -1.0],
            [0.0, -1.0, -1.0],
        ];
        let corner = p.map(|v| floor(v).clamp(0, 3));
        let within = [0, 1, 2].map(|i| p[i] - f64::from(corner[i]));
        let ease = within.map(|t| t * t * t * (t * (t * 6.0 - 15.0) + 10.0));
        let mut sum = 0.0;
        for n in 0..8 {
            let step = [n & 1, n >> 1 & 1, n >> 2 & 1];
            let c = plus(corner, step);
            let slope =
                SLOPES[usize::from(self.0[usize::try_from((c[1] * 5 + c[2]) * 5 + c[0]).unwrap_or(0)])];
            let rise: f64 = (0..3).map(|i| slope[i] * (within[i] - f64::from(step[i]))).sum();
            let share: f64 = (0..3).map(|i| if step[i] == 1 { ease[i] } else { 1.0 - ease[i] }).product();
            sum += rise * share;
        }
        sum
    }
}

/// Layers around a few points: air, amethyst, calcite, smooth basalt; a
/// crack through them, mostly, and buds on the budding blocks.
fn geode(s: &mut Site<'_>, at: Pos) -> bool {
    let n = s.within((3, 4));
    let part = f64::from(n) / 6.0;
    let [hollow, inner, middle, outer] =
        [1.7, 2.2 + part, 3.2 + part, 4.2 + part].map(|v: f64| 1.0 / v.sqrt());
    let split = 1.0 / (2.0 + s.unit() / 2.0 + if n > 3 { part } else { 0.0 }).sqrt();
    let cracked = s.unit() < 0.95;
    let mut points = Vec::new();
    for _ in 0..n {
        let d = [s.within((4, 6)), s.within((4, 6)), s.within((4, 6))];
        points.push((d, f64::from(s.within((1, 2)))));
    }
    let mut crack: Vec<Pos> = Vec::new();
    if cracked {
        let far = n * 2 + 1;
        let [x, z] = [[far, 0], [0, far], [far, far], [0, 0]][usize::try_from(s.below(4)).unwrap_or(0)];
        crack = [7, 5, 1].map(|y| [x, y, z]).to_vec();
    }
    // The game waves the layers with noise of 0.05 whose bumps are 16 blocks
    // apart, on a grid that lies somewhere else in every world.
    let waves = [(); 2].map(|()| {
        let bumps = Bumps::new(&mut s.r);
        let shift = [(); 3].map(|()| s.r.unit());
        (shift, bumps)
    });
    let noise = |p: Pos| {
        let at = |shift: [f64; 3]| [0, 1, 2].map(|i| f64::from(p[i] + 16) / 16.0 + shift[i]);
        waves.iter().map(|(shift, bumps)| bumps.at(at(*shift))).sum::<f64>() * 0.05 / 1.2
    };
    let mut budding = Vec::new();
    for d in cube([0, 0, 0], [16, 16, 16]) {
        let wave = noise(d);
        let near: f64 = points.iter().map(|(q, o)| 1.0 / (distance(d, *q) + o).sqrt() + wave).sum();
        if near < outer {
            continue;
        }
        let gap: f64 = crack.iter().map(|q| 1.0 / (distance(d, *q) + 2.0).sqrt() + wave).sum();
        let p = plus(at, d);
        if s.name(p).is_none_or(|n| KEPT.contains(&n.as_str())) {
            continue;
        }
        if (cracked && gap >= split && near < hollow) || near >= hollow {
            s.set(p, "air");
        } else if near >= inner {
            if s.unit() < 0.083 {
                s.set(p, "budding_amethyst");
                if s.unit() < 0.35 {
                    budding.push(p);
                }
            } else {
                s.set(p, "amethyst_block");
            }
        } else {
            s.set(p, if near >= middle { "calcite" } else { "smooth_basalt" });
        }
    }
    for p in budding {
        const BUDS: [&str; 4] =
            ["small_amethyst_bud", "medium_amethyst_bud", "large_amethyst_bud", "amethyst_cluster"];
        let bud = BUDS[usize::try_from(s.below(4)).unwrap_or(0)];
        let place = (0..6).find(|&i| s.is(plus(p, FACES[i]), &["air", "water"]));
        if let Some(i) = place {
            s.state(plus(p, FACES[i]), with(bud, &[("facing", FACE_NAMES[i]), ("waterlogged", "false")]));
        }
    }
    true
}

/// Columns of basalt, lower the farther they stand from the middle.
fn columns(s: &mut Site<'_>, at: Pos, reach: (i32, i32), height: (i32, i32)) -> bool {
    if !s.open(at) || s.open(plus(at, [0, -1, 0])) {
        return false;
    }
    let tall = s.within(height);
    let dense = s.unit() < 0.9;
    let around = tall.min(if dense { 5 } else { 8 });
    for _ in 0..if dense { 50 } else { 15 } {
        let c = plus(at, [s.within((-around, around)), 0, s.within((-around, around))]);
        let high = tall - (c[0] - at[0]).abs() - (c[2] - at[2]).abs();
        if high < 0 {
            continue;
        }
        let r = s.within(reach);
        for x in -r..=r {
            for z in -r..=r {
                let far = x.abs() + z.abs();
                let mut p = plus(c, [x, 0, z]);
                // The ground there, no farther down or up than the column is out.
                let mut found = false;
                if s.open(p) {
                    for _ in 0..far {
                        if !s.open(plus(p, [0, -1, 0])) {
                            found = true;
                            break;
                        }
                        p[1] -= 1;
                    }
                } else {
                    for _ in 0..far {
                        if s.open(p) {
                            found = true;
                            break;
                        }
                        p[1] += 1;
                    }
                }
                if !found {
                    continue;
                }
                for _ in 0..=(high - far / 2).max(-1) {
                    if s.open(p) {
                        s.state(p, with("basalt", &[("axis", "y")]));
                    } else if !s.is(p, &["basalt"]) {
                        break;
                    }
                    p[1] += 1;
                }
            }
        }
    }
    true
}

fn blob(s: &mut Site<'_>, at: Pos, block: &str) -> bool {
    let r = [s.within((3, 7)), s.within((3, 7)), s.within((3, 7))];
    let most = r[0].max(r[1]).max(r[2]);
    for p in cube(at, r) {
        let far: i32 = (0..3).map(|i| (p[i] - at[i]).abs()).sum();
        if far <= most && s.is(p, NETHER) {
            s.set(p, block);
        }
    }
    true
}

const CORALS: [&str; 5] = ["tube", "brain", "bubble", "fire", "horn"];

fn wet(state: &str, more: &[(&str, &str)]) -> BlockState {
    let mut p = more.to_vec();
    p.push(("waterlogged", "true"));
    with(state, &p)
}

/// A block of coral with what grows on it; false where there is no water for it.
fn coral_block(s: &mut Site<'_>, p: Pos, kind: &str) -> bool {
    let over = plus(p, [0, 1, 0]);
    let grown = s.name(p).is_some_and(|n| n.contains("_coral") && !n.ends_with("_block"));
    if !(s.water(p) || grown) || !s.water(over) {
        return false;
    }
    s.set(p, &format!("{kind}_coral_block"));
    if s.unit() < 0.25 {
        let kind = CORALS[usize::try_from(s.below(5)).unwrap_or(0)];
        let fan = if s.below(2) == 0 { "coral" } else { "coral_fan" };
        s.state(over, wet(&format!("{kind}_{fan}"), &[]));
    } else if s.unit() < 0.05 {
        let n = (s.below(4) + 1).to_string();
        s.state(over, wet("sea_pickle", &[("pickles", &n)]));
    }
    for i in 0..4 {
        if s.unit() < 0.2 {
            let q = plus(p, SIDES[i]);
            if s.water(q) {
                let kind = CORALS[usize::try_from(s.below(5)).unwrap_or(0)];
                s.state(q, wet(&format!("{kind}_coral_wall_fan"), &[("facing", SIDE_NAMES[i])]));
            }
        }
    }
    true
}

/// One of three forms: a tree, a claw, or a hollow box without its edges.
fn coral(s: &mut Site<'_>, at: Pos) -> bool {
    let kind = CORALS[usize::try_from(s.below(5)).unwrap_or(0)];
    match s.below(3) {
        0 => {
            let mut p = at;
            for _ in 0..=s.below(3) {
                if !coral_block(s, p, kind) {
                    return true;
                }
                p[1] += 1;
            }
            let mut sides = [0, 1, 2, 3];
            s.shuffle(&mut sides);
            let arms = usize::try_from(s.below(3) + 2).unwrap_or(2);
            for &side in &sides[..arms] {
                let mut q = plus(p, SIDES[side]);
                let long = s.below(5) + 2;
                let mut straight = 0;
                for n in 0..long {
                    if !coral_block(s, q, kind) {
                        break;
                    }
                    straight += 1;
                    q[1] += 1;
                    if n == 0 || straight >= 2 && s.unit() < 0.25 {
                        q = plus(q, SIDES[side]);
                        straight = 0;
                    }
                }
            }
        }
        1 => {
            if !coral_block(s, at, kind) {
                return false;
            }
            let ahead = usize::try_from(s.below(4)).unwrap_or(0);
            let fingers = usize::try_from(s.below(2) + 2).unwrap_or(2);
            let mut sides = [ahead, (ahead + 1) % 4, (ahead + 3) % 4];
            s.shuffle(&mut sides);
            for &side in &sides[..fingers] {
                let mut q = plus(at, SIDES[side]);
                let steps = s.below(2) + 1;
                // The middle finger runs ahead; one beside it goes out or up first.
                let (first, long) = if side == ahead {
                    (SIDES[ahead], s.below(3) + 2)
                } else {
                    q[1] += 1;
                    (if s.below(2) == 0 { SIDES[side] } else { [0, 1, 0] }, s.below(3) + 3)
                };
                let mut last = q;
                for _ in 0..steps {
                    if !coral_block(s, q, kind) {
                        break;
                    }
                    last = q;
                    q = plus(q, first);
                }
                q = plus(last, [0, 1, 0]);
                for _ in 0..long {
                    q = plus(q, SIDES[ahead]);
                    if !coral_block(s, q, kind) {
                        break;
                    }
                    if s.unit() < 0.25 {
                        q[1] += 1;
                    }
                }
            }
        }
        _ => {
            let size = [s.within((3, 5)), s.within((3, 5)), s.within((3, 5))];
            let sunk = s.below(3) + 1;
            for x in 0..=size[0] {
                for y in 0..=size[1] {
                    for z in 0..=size[2] {
                        let d = [x, y, z];
                        let walls = (0..3).filter(|&i| d[i] == 0 || d[i] == size[i]).count();
                        if walls == 1 && s.unit() < 0.9 {
                            coral_block(s, plus(at, [x, y - sunk, z]), kind);
                        }
                    }
                }
            }
        }
    }
    true
}

/// A hollow of a few round lumps, its lower half full, its walls stone.
fn lake(s: &mut Site<'_>, at: Pos, fluid: &str) -> bool {
    let base = plus(at, [-8, -4, -8]);
    let mut hole = vec![false; 16 * 16 * 8];
    let cell = |x: i32, y: i32, z: i32| usize::try_from((x * 16 + z) * 8 + y).unwrap_or(0);
    for _ in 0..s.below(4) + 4 {
        let size = [s.unit() * 6.0 + 3.0, s.unit() * 4.0 + 2.0, s.unit() * 6.0 + 3.0];
        let c = [
            s.unit() * (16.0 - size[0] - 2.0) + 1.0 + size[0] / 2.0,
            s.unit() * (8.0 - size[1] - 4.0) + 2.0 + size[1] / 2.0,
            s.unit() * (16.0 - size[2] - 2.0) + 1.0 + size[2] / 2.0,
        ];
        for x in 1..15 {
            for z in 1..15 {
                for y in 1..7 {
                    let d: f64 = [x, y, z]
                        .iter()
                        .enumerate()
                        .map(|(i, v)| ((f64::from(*v) - c[i]) / (size[i] / 2.0)).powi(2))
                        .sum();
                    if d < 1.0 {
                        hole[cell(x, y, z)] = true;
                    }
                }
            }
        }
    }
    let wall = |x: i32, y: i32, z: i32| {
        !hole[cell(x, y, z)]
            && FACES.iter().any(|d| {
                let q = plus([x, y, z], *d);
                (0..16).contains(&q[0])
                    && (0..8).contains(&q[1])
                    && (0..16).contains(&q[2])
                    && hole[cell(q[0], q[1], q[2])]
            })
    };
    let mut cells = Vec::new();
    for x in 0..16 {
        for z in 0..16 {
            for y in 0..8 {
                cells.push([x, y, z]);
            }
        }
    }
    // Not where it would run out, nor where its top would be under a liquid.
    for &[x, y, z] in &cells {
        let p = plus(base, [x, y, z]);
        if !wall(x, y, z) {
            continue;
        }
        let liquid = s.is(p, &["water", "lava"]);
        if (y >= 4 && liquid) || (y < 4 && !s.solid(p) && !s.is(p, &[fluid])) {
            return false;
        }
    }
    for &[x, y, z] in &cells {
        let p = plus(base, [x, y, z]);
        if hole[cell(x, y, z)] && s.name(p).is_some_and(|n| !KEPT.contains(&n.as_str())) {
            s.set(p, if y >= 4 { "air" } else { fluid });
        }
    }
    for &[x, y, z] in &cells {
        let p = plus(base, [x, y, z]);
        // Only lava bakes its shore to stone.
        if fluid == "lava" && wall(x, y, z) && (y < 4 || s.below(2) != 0) && s.solid(p) {
            let kept = s
                .name(p)
                .is_some_and(|n| KEPT.contains(&n.as_str()) || n.ends_with("_leaves") || n.ends_with("_log"));
            if !kept {
                s.set(p, "stone");
            }
        }
    }
    true
}

fn pile(s: &mut Site<'_>, at: Pos, blocks: &[(&str, i32)], turned: bool) -> bool {
    let (wide, deep) = (s.below(2) + 2, s.below(2) + 2);
    let all: i32 = blocks.iter().map(|b| b.1).sum();
    for y in 0..=1 {
        for z in -deep..=deep {
            for x in -wide..=wide {
                let p = plus(at, [x, y, z]);
                let near = f64::from(x * x + z * z) <= s.unit() * 10.0 - s.unit() * 6.0;
                if !(near || s.unit() < 0.031) || !s.open(p) || !s.solid(plus(p, [0, -1, 0])) {
                    continue;
                }
                let mut n = s.below(all);
                let block = blocks.iter().find(|b| {
                    n -= b.1;
                    n < 0
                });
                let block = block.map_or(blocks[0].0, |b| b.0);
                if turned {
                    let axis = ["x", "y", "z"][usize::try_from(s.below(3)).unwrap_or(0)];
                    s.state(p, with(block, &[("axis", axis)]));
                } else {
                    s.set(p, block);
                }
            }
        }
    }
    true
}

fn fallen(s: &mut Site<'_>, at: Pos, log: &str, length: (i32, i32), vines: bool) -> bool {
    if !s.open(at) || !s.solid(plus(at, [0, -1, 0])) {
        return false;
    }
    s.state(at, with(log, &[("axis", "y")]));
    if vines {
        for i in 0..4 {
            let p = plus(at, SIDES[i]);
            if s.below(3) > 0 && s.air(p) {
                let back = SIDE_NAMES[(i + 2) % 4];
                s.state(p, with("vine", &[(back, "true")]));
            }
        }
    }
    let side = usize::try_from(s.below(4)).unwrap_or(0);
    let long = s.within(length) - 2;
    let d = SIDES[side];
    let gap = 2 + s.below(2);
    let mut p = plus(at, [d[0] * gap, 0, d[2] * gap]);
    // The trunk lies on the ground there, a step up or some down.
    p[1] += 1;
    for _ in 0..6 {
        if s.open(p) && s.solid(plus(p, [0, -1, 0])) {
            break;
        }
        p[1] -= 1;
    }
    let row: Vec<Pos> = (0..long).map(|n| plus(p, [d[0] * n, 0, d[2] * n])).collect();
    let mut over = 0;
    for q in &row {
        if !s.open(*q) {
            return true;
        }
        over = if s.solid(plus(*q, [0, -1, 0])) { 0 } else { over + 1 };
        if over > 2 {
            return true;
        }
    }
    let axis = if side.is_multiple_of(2) { "z" } else { "x" };
    for q in row {
        s.state(q, with(log, &[("axis", axis)]));
        if s.unit() < 0.1 && s.air(plus(q, [0, 1, 0])) {
            let cap = if s.below(3) < 2 { "red_mushroom" } else { "brown_mushroom" };
            s.set(plus(q, [0, 1, 0]), cap);
        }
    }
    true
}

fn end_island(s: &mut Site<'_>, at: Pos) -> bool {
    let mut r = f64::from(s.below(3)) + 4.0;
    let mut y = 0;
    while r > 0.5 {
        for x in floor(-r)..=ceil(r) {
            for z in floor(-r)..=ceil(r) {
                if f64::from(x * x + z * z) <= (r + 1.0) * (r + 1.0) {
                    s.set(plus(at, [x, y, z]), "end_stone");
                }
            }
        }
        r -= f64::from(s.below(2)) + 0.5;
        y -= 1;
    }
    true
}

fn kelp(s: &mut Site<'_>, at: Pos) -> bool {
    let tall = s.below(10) + 1;
    let room = (0..tall).take_while(|&y| s.water(plus(at, [0, y, 0])) && s.water(plus(at, [0, y + 1, 0])));
    let tall = i32::try_from(room.count()).unwrap_or(0);
    for y in 0..tall - 1 {
        s.set(plus(at, [0, y, 0]), "kelp_plant");
    }
    if tall > 0 {
        let age = (s.below(4) + 20).to_string();
        s.state(plus(at, [0, tall - 1, 0]), with("kelp", &[("age", &age)]));
    }
    tall > 0
}

fn bamboo(s: &mut Site<'_>, at: Pos) -> bool {
    if !s.open(at) {
        return false;
    }
    let tall = s.below(12) + 6;
    if s.unit() < 0.2 {
        let r = s.below(4) + 1;
        for x in -r..=r {
            for z in -r..=r {
                if x * x + z * z <= r * r {
                    // The top soil there, about as high.
                    let top = (-2..=2).rev().map(|y| plus(at, [x, y, z])).find(|p| !s.open(*p));
                    if let Some(p) = top.filter(|p| s.is(*p, &["dirt", "grass_block", "coarse_dirt"])) {
                        s.state(p, with("podzol", &[("snowy", "false")]));
                    }
                }
            }
        }
    }
    let room = (0..tall).take_while(|&y| s.open(plus(at, [0, y, 0]))).count();
    let top = i32::try_from(room).unwrap_or(0) - 1;
    let stalk =
        |leaves: &str, stage: &str| with("bamboo", &[("age", "1"), ("leaves", leaves), ("stage", stage)]);
    for y in 0..=top {
        let state = match top - y {
            _ if top < 3 => stalk("none", "0"),
            0 => stalk("large", "1"),
            1 => stalk("large", "0"),
            2 => stalk("small", "0"),
            _ => stalk("none", "0"),
        };
        s.state(plus(at, [0, y, 0]), state);
    }
    true
}

fn cactus(s: &mut Site<'_>, at: Pos) -> bool {
    let tall = 1 + {
        let n = s.below(3) + 1;
        s.below(n)
    };
    for y in 0..tall {
        let p = plus(at, [0, y, 0]);
        if !s.open(p) || SIDES.iter().any(|d| s.solid(plus(p, *d))) {
            return y > 0;
        }
        s.state(p, with("cactus", &[("age", "0")]));
    }
    let over = plus(at, [0, tall, 0]);
    if cubit_registry::knows(s.b.data_version, "minecraft:cactus_flower") && s.below(4) == 0 && s.air(over) {
        s.set(over, "cactus_flower");
    }
    true
}

fn sugar_cane(s: &mut Site<'_>, at: Pos) -> bool {
    let ground = plus(at, [0, -1, 0]);
    // It dies without water beside its ground.
    if !SIDES.iter().any(|d| s.water(plus(ground, *d)) || s.is(plus(ground, *d), &["frosted_ice"])) {
        return false;
    }
    let tall = 2 + {
        let n = s.below(3) + 1;
        s.below(n)
    };
    for y in 0..tall {
        let p = plus(at, [0, y, 0]);
        if !s.open(p) {
            return y > 0;
        }
        s.state(p, with("sugar_cane", &[("age", "0")]));
    }
    true
}

/// Ground a plant of the game stays on.
fn stands_on(shape: Shape, ground: &str) -> bool {
    let soil = matches!(
        ground,
        "dirt" | "grass_block" | "podzol" | "coarse_dirt" | "mycelium" | "rooted_dirt" | "moss_block" | "mud"
    );
    match shape {
        Shape::Bamboo => soil || matches!(ground, "sand" | "red_sand" | "gravel" | "suspicious_sand"),
        Shape::Cactus => matches!(ground, "sand" | "red_sand" | "suspicious_sand"),
        Shape::SugarCane => soil || matches!(ground, "sand" | "red_sand"),
        Shape::Kelp => !matches!(ground, "magma_block"),
        Shape::Columns { .. } => !matches!(
            ground,
            "lava" | "bedrock" | "magma_block" | "soul_sand" | "nether_bricks" | "chest" | "spawner"
        ),
        _ => true,
    }
}

/// Features over a region.
#[derive(Clone, Debug, PartialEq)]
pub struct Features {
    /// The kinds, each as likely as the next.
    pub kinds: Vec<&'static KindInfo>,
    /// The share of the region's columns one is tried at, from 0 to 1.
    pub density: f64,
    /// Another number, other features; the same one always makes the same.
    pub seed: u64,
    /// Where they are put.
    pub ground: Region,
    /// One where it was asked for, tried ten times.
    pub single: bool,
}

impl PartialEq for KindInfo {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

/// What scattering features sets: in each column drawn one of the kinds, at
/// the place in the region it is for.
pub(crate) fn scatter(f: &Features, b: &mut Blocks) -> Planned {
    const SEEDS: [u64; 2] = [0x0066_6561_7475_7265, 0x0070_6C61_6365_0000];
    let kinds: Vec<&KindInfo> = f.kinds.iter().copied().filter(|k| k.in_version(b.data_version)).collect();
    let mut set: BTreeMap<Pos, BlockState> = BTreeMap::new();
    if kinds.is_empty() {
        return Planned::default();
    }
    for ([x, z], heights) in b.columns() {
        if !f.single && draw(f.seed ^ SEEDS[0], [x, 0, z]) >= f.density {
            continue;
        }
        let mut draws = Draws::at(f.seed ^ SEEDS[1], [x, 0, z]);
        let kind = kinds[usize::try_from(draws.below(i32::try_from(kinds.len()).unwrap_or(1))).unwrap_or(0)];
        let Some(at) = place(b, kind, [x, z], &heights, f.single, &mut draws) else { continue };
        let tries = if f.single { 10 } else { 1 };
        let made = (0..tries).find_map(|n| make(b, kind, at, f.seed ^ n));
        set.extend(made.into_iter().flatten());
    }
    Planned { blocks: set.into_iter().collect(), data: Vec::new() }
}

/// Where in a column of the region a kind goes.
fn place(
    b: &Blocks,
    kind: &KindInfo,
    [x, z]: [i32; 2],
    heights: &[i32],
    single: bool,
    draws: &mut Draws,
) -> Option<Pos> {
    let look = |y: i32| {
        let i = b.slot([x, y, z]).filter(|i| b.known[*i])?;
        let s = usize::from(b.states[i]);
        Some((plain(&b.palette[s].name).to_owned(), b.kinds[s]))
    };
    let (low, high) = (*heights.first()?, *heights.last()?);
    let open = |y: i32| look(y).is_some_and(|(n, _)| gives_way(&n));
    let wet =
        |y: i32| look(y).is_some_and(|(n, _)| matches!(n.as_str(), "water" | "seagrass" | "tall_seagrass"));
    match kind.spot {
        Spot::Ground | Spot::Seabed => {
            let seabed = kind.spot == Spot::Seabed;
            // A patch lies in the ground under water as well as on dry land.
            let under = seabed || matches!(kind.shape, Shape::Patch { .. });
            let free = |y: i32| (!seabed && open(y)) || (under && wet(y));
            let lowest = if single { low - 2 } else { low };
            (lowest..=high)
                .rev()
                .find(|&y| free(y + 1) && look(y).is_some_and(|(_, k)| k.solid && !k.air))
                .filter(|&y| look(y).is_some_and(|(n, _)| single || stands_on(kind.shape, &n)))
                .map(|y| [x, y + 1, z])
        }
        Spot::Rock => {
            let y =
                heights[usize::try_from(draws.below(i32::try_from(heights.len()).unwrap_or(1))).unwrap_or(0)];
            look(y).filter(|(_, k)| k.solid).map(|_| [x, y, z])
        }
        Spot::Roof => (low..=high)
            .find(|&y| open(y - 1) && look(y).is_some_and(|(_, k)| k.solid))
            .map(|y| [x, y - 1, z]),
        // Clicked on a block, it floats over it.
        Spot::Air if single => Some([x, high + 8, z]),
        Spot::Air => {
            let y =
                heights[usize::try_from(draws.below(i32::try_from(heights.len()).unwrap_or(1))).unwrap_or(0)];
            open(y).then_some([x, y, z])
        }
    }
}

/// One feature in the surroundings `tools/gate/feature-samples.mjs` gives
/// the game's: `ground` below the place, `medium` at it and above, a roof
/// `roof` blocks up. What is not as it was; `None` where none was made.
#[doc(hidden)]
pub fn sample(
    kind: &KindInfo,
    seed: u64,
    data_version: i32,
    ground: &str,
    medium: &str,
    roof: Option<i32>,
) -> Option<Vec<(Pos, BlockState)>> {
    let mut b = Blocks::new([-24, -26, -24], [24, 34, 24], data_version);
    let [g, m, r] =
        [ground, medium, "netherrack"].map(|n| b.intern(&BlockState::new(format!("minecraft:{n}"))));
    for y in -26..=34 {
        for z in -24..=24 {
            for x in -24..=24 {
                let Some(i) = b.slot([x, y, z]) else { continue };
                b.states[i] = if Some(y) == roof {
                    r
                } else if y < 0 {
                    g
                } else {
                    m
                };
                b.known[i] = true;
            }
        }
    }
    let made = make(&mut b, kind, [0, 0, 0], seed)?;
    let was = |p: &Pos| {
        if Some(p[1]) == roof {
            "netherrack"
        } else if p[1] < 0 {
            ground
        } else {
            medium
        }
    };
    Some(made.into_iter().filter(|(p, s)| plain(&s.name) != was(p)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::Selection;

    /// A box of 80 by 80 blocks, stone up to y 63 with a lake of water in a
    /// quarter of it, a roof of netherrack over another at y 90.
    fn land(data_version: i32) -> Blocks {
        let mut b = Blocks::new([0, 0, 0], [79, 110, 79], data_version);
        let ids = ["stone", "water", "netherrack", "air", "grass_block"]
            .map(|n| b.intern(&BlockState::new(format!("minecraft:{n}"))));
        for y in 0..=110 {
            for z in 0..80 {
                for x in 0..80 {
                    let Some(i) = b.slot([x, y, z]) else { continue };
                    let lake = x < 40 && z < 40;
                    b.states[i] = match y {
                        ..=49 => ids[0],
                        50..=62 => ids[usize::from(lake)],
                        63 if lake => ids[1],
                        63 => ids[4],
                        90 if x >= 40 && z >= 40 => ids[2],
                        _ => ids[3],
                    };
                    b.known[i] = true;
                    b.inside[i] = y >= 40;
                }
            }
        }
        b
    }

    fn all(density: f64, seed: u64) -> Features {
        let ground = Region::Box(Selection::between([0, 40, 0], [79, 110, 79]));
        Features { kinds: KINDS.iter().collect(), density, seed, ground, single: false }
    }

    #[test]
    fn features_go_where_they_belong_and_the_same_seed_makes_the_same() {
        let made = scatter(&all(0.05, 7), &mut land(5023)).blocks;
        assert!(!made.is_empty());
        assert_eq!(made, scatter(&all(0.05, 7), &mut land(5023)).blocks);
        assert_ne!(made, scatter(&all(0.05, 8), &mut land(5023)).blocks);
        let of = |name: &str| made.iter().filter(|(_, s)| plain(&s.name).contains(name)).collect::<Vec<_>>();
        assert!(
            !of("coral_block").is_empty() && of("coral_block").iter().all(|(p, _)| p[0] < 40 && p[2] < 40)
        );
        assert!(!of("glowstone").is_empty() && of("glowstone").iter().all(|(p, _)| p[1] < 90 && p[1] > 63));
        assert!(!of("_ore").is_empty() && of("_ore").iter().all(|(p, _)| p[1] < 64));
        // Every state is one the version has, with all it says of itself.
        for (p, s) in &made {
            assert_eq!(cubit_registry::state_problem(5023, s), None, "{s} at {p:?}");
        }
    }

    #[test]
    fn a_version_gets_only_kinds_it_has_blocks_for() {
        let has = |id: &str, v: i32| KindInfo::parse(id).unwrap().in_version(v);
        assert!(has("boulder", 1631) && has("coral", 1631) && has("bamboo", 1976));
        let answers =
            [has("geode", 2586), has("geode", 2730), has("bamboo", 1631), has("basalt_columns", 1631)];
        assert_eq!(answers, [false, true, false, false]);
        for version in [1631, 2586, 3465, 5023] {
            for (p, s) in scatter(&all(0.03, 1), &mut land(version)).blocks {
                assert_eq!(cubit_registry::state_problem(version, &s), None, "{version}: {s} at {p:?}");
            }
        }
        let mut ids: Vec<_> = KINDS.iter().map(|k| k.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), KINDS.len(), "each kind has an id of its own");
    }

    #[test]
    fn nothing_the_game_keeps_is_broken() {
        let mut b = land(5023);
        let chest = b.intern(&BlockState::new("minecraft:chest"));
        for p in [[60, 45, 20], [60, 50, 20], [62, 47, 22]] {
            let i = b.slot(p).unwrap();
            b.states[i] = chest;
        }
        let geode = KindInfo::parse("geode").unwrap();
        let made = make(&mut b, geode, [60, 47, 20], 3).unwrap();
        assert!(made.len() > 300);
        assert!([[60, 45, 20], [60, 50, 20], [62, 47, 22]].iter().all(|p| !made.contains_key(p)));
    }
}
