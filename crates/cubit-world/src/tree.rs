//! Trees: growing one at a place, as the game grows it.
//!
//! The game describes a tree by a trunk, a crown and decorations, each with
//! its numbers (`data/minecraft/worldgen/feature/*.json` in 26.3, where the
//! numbers here are from). This module has the same parts, written anew:
//! what they make was compared with trees the game grew, block by block and
//! 192 of each kind (`tools/gate/trees.mjs`).
//!
//! A tree grows only where it has room: the space its trunk and crown take
//! is looked through first, as the game does, and nothing is set where a
//! block stands in the way. Leaves replace plants, water and other leaves,
//! though never leaves somebody placed (`persistent`). Every leaf gets its
//! distance to the nearest log, so the game lets none of them decay.
//!
//! Left out on purpose: bee nests (they need bees), the moss a pale oak
//! lays on the ground around it, and leaf litter.

use std::collections::{BTreeMap, HashMap, VecDeque};

use cubit_chunk::BlockState;

use crate::region::Region;
use crate::terrain::{Blocks, Planned, draw};

type Pos = [i32; 3];

/// Blocks read around the place a tree grows at: to its sides, above and below.
pub(crate) const REACH: [i32; 3] = [12, 40, 16];

/// A kind of tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    Oak,
    LargeOak,
    SwampOak,
    Birch,
    TallBirch,
    Spruce,
    Pine,
    LargeSpruce,
    LargePine,
    Jungle,
    SmallJungle,
    JungleBush,
    LargeJungle,
    Acacia,
    DarkOak,
    PaleOak,
    Cherry,
    Azalea,
    Mangrove,
    TallMangrove,
    RedPoplar,
    OrangePoplar,
    YellowPoplar,
    RedMushroom,
    BrownMushroom,
    CrimsonFungus,
    WarpedFungus,
    Chorus,
}

/// What a kind is called, and the blocks a version needs to have for it.
#[derive(Clone, Copy, Debug)]
pub struct KindInfo {
    pub kind: Kind,
    /// As the command line and the app name it.
    pub id: &'static str,
    pub name: &'static str,
    /// Trunk and crown, without `minecraft:`.
    pub trunk: &'static str,
    pub crown: &'static str,
}

/// Every kind, in the order a list shows them.
pub const KINDS: [KindInfo; 28] = {
    const fn k(
        kind: Kind,
        id: &'static str,
        name: &'static str,
        trunk: &'static str,
        crown: &'static str,
    ) -> KindInfo {
        KindInfo { kind, id, name, trunk, crown }
    }
    [
        k(Kind::Oak, "oak", "Oak", "oak_log", "oak_leaves"),
        k(Kind::LargeOak, "large_oak", "Large oak", "oak_log", "oak_leaves"),
        k(Kind::SwampOak, "swamp_oak", "Swamp oak", "oak_log", "oak_leaves"),
        k(Kind::Birch, "birch", "Birch", "birch_log", "birch_leaves"),
        k(Kind::TallBirch, "tall_birch", "Tall birch", "birch_log", "birch_leaves"),
        k(Kind::Spruce, "spruce", "Spruce", "spruce_log", "spruce_leaves"),
        k(Kind::Pine, "pine", "Pine", "spruce_log", "spruce_leaves"),
        k(Kind::LargeSpruce, "large_spruce", "Large spruce", "spruce_log", "spruce_leaves"),
        k(Kind::LargePine, "large_pine", "Large pine", "spruce_log", "spruce_leaves"),
        k(Kind::Jungle, "jungle", "Jungle tree", "jungle_log", "jungle_leaves"),
        k(Kind::SmallJungle, "small_jungle", "Jungle tree without vines", "jungle_log", "jungle_leaves"),
        k(Kind::JungleBush, "jungle_bush", "Jungle bush", "jungle_log", "oak_leaves"),
        k(Kind::LargeJungle, "large_jungle", "Large jungle tree", "jungle_log", "jungle_leaves"),
        k(Kind::Acacia, "acacia", "Acacia", "acacia_log", "acacia_leaves"),
        k(Kind::DarkOak, "dark_oak", "Dark oak", "dark_oak_log", "dark_oak_leaves"),
        k(Kind::PaleOak, "pale_oak", "Pale oak", "pale_oak_log", "pale_oak_leaves"),
        k(Kind::Cherry, "cherry", "Cherry", "cherry_log", "cherry_leaves"),
        k(Kind::Azalea, "azalea", "Azalea", "oak_log", "azalea_leaves"),
        k(Kind::Mangrove, "mangrove", "Mangrove", "mangrove_log", "mangrove_leaves"),
        k(Kind::TallMangrove, "tall_mangrove", "Tall mangrove", "mangrove_log", "mangrove_leaves"),
        k(Kind::RedPoplar, "red_poplar", "Red poplar", "poplar_log", "red_poplar_leaves"),
        k(Kind::OrangePoplar, "orange_poplar", "Orange poplar", "poplar_log", "orange_poplar_leaves"),
        k(Kind::YellowPoplar, "yellow_poplar", "Yellow poplar", "poplar_log", "yellow_poplar_leaves"),
        k(Kind::RedMushroom, "red_mushroom", "Huge red mushroom", "mushroom_stem", "red_mushroom_block"),
        k(
            Kind::BrownMushroom,
            "brown_mushroom",
            "Huge brown mushroom",
            "mushroom_stem",
            "brown_mushroom_block",
        ),
        k(Kind::CrimsonFungus, "crimson_fungus", "Huge crimson fungus", "crimson_stem", "nether_wart_block"),
        k(Kind::WarpedFungus, "warped_fungus", "Huge warped fungus", "warped_stem", "warped_wart_block"),
        k(Kind::Chorus, "chorus", "Chorus plant", "chorus_plant", "chorus_flower"),
    ]
};

impl Kind {
    pub fn info(self) -> &'static KindInfo {
        KINDS.iter().find(|k| k.kind == self).unwrap_or(&KINDS[0])
    }

    /// The kind of an id such as `large_oak`.
    pub fn parse(id: &str) -> Option<Self> {
        KINDS.iter().find(|k| k.id == id).map(|k| k.kind)
    }

    /// Whether a version has its blocks.
    pub fn in_version(self, data_version: i32) -> bool {
        let info = self.info();
        [info.trunk, info.crown]
            .iter()
            .all(|b| cubit_registry::knows(data_version, &format!("minecraft:{b}")))
    }

    /// Whether the game has this kind growing on the block, by its name without `minecraft:`.
    pub(crate) fn grows_on(self, ground: &str) -> bool {
        const SOIL: [&str; 12] = [
            "dirt",
            "grass_block",
            "podzol",
            "coarse_dirt",
            "mycelium",
            "rooted_dirt",
            "moss_block",
            "pale_moss_block",
            "mud",
            "muddy_mangrove_roots",
            "farmland",
            "clay",
        ];
        let nylium = matches!(ground, "crimson_nylium" | "warped_nylium");
        match self {
            Self::Chorus => ground == "end_stone",
            Self::CrimsonFungus => ground == "crimson_nylium",
            Self::WarpedFungus => ground == "warped_nylium",
            Self::RedMushroom | Self::BrownMushroom => nylium || (ground != "clay" && SOIL.contains(&ground)),
            Self::Mangrove | Self::TallMangrove => SOIL.contains(&ground),
            _ => ground != "clay" && SOIL.contains(&ground),
        }
    }
}

/// Draws for one tree, the same for the same seed.
pub(crate) struct Draws(u64);

impl Draws {
    /// The draws of a tree at a place.
    pub fn at(seed: u64, p: Pos) -> Self {
        let mut d = Self(seed ^ 0x7472_6565_7365_6564);
        for v in p {
            d.0 ^= u64::from(v.cast_unsigned());
            d.next();
        }
        d
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A whole number from 0 up to, not including, `n`.
    pub fn below(&mut self, n: i32) -> i32 {
        let n = u64::from(n.max(1).unsigned_abs());
        i32::try_from((u128::from(self.next()) * u128::from(n)) >> 64).unwrap_or(0)
    }

    /// A whole number from `a` to `b`, both included.
    fn within(&mut self, a: i32, b: i32) -> i32 {
        a + self.below(b - a + 1)
    }

    /// From 0 up to 1.
    pub fn unit(&mut self) -> f64 {
        #[allow(clippy::cast_precision_loss)] // 53 bits are what a double holds.
        let f = (self.next() >> 11) as f64 / (1u64 << 53) as f64;
        f
    }

    fn chance(&mut self, p: f64) -> bool {
        self.unit() < p
    }

    fn side(&mut self) -> usize {
        usize::try_from(self.below(4)).unwrap_or(0)
    }

    fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            let j = usize::try_from(self.below(i32::try_from(i + 1).unwrap_or(1))).unwrap_or(0);
            items.swap(i, j);
        }
    }
}

/// North, east, south, west: opposite sides are two apart.
const SIDES: [[i32; 2]; 4] = [[0, -1], [1, 0], [0, 1], [-1, 0]];
const SIDE_NAMES: [&str; 4] = ["north", "east", "south", "west"];

fn up(p: Pos, n: i32) -> Pos {
    [p[0], p[1] + n, p[2]]
}

fn to(p: Pos, side: usize, n: i32) -> Pos {
    [p[0] + SIDES[side][0] * n, p[1], p[2] + SIDES[side][1] * n]
}

fn plus(p: Pos, d: Pos) -> Pos {
    [p[0] + d[0], p[1] + d[1], p[2] + d[2]]
}

/// The axis a log lies along when it goes to a side.
fn axis_of(side: usize) -> char {
    if side.is_multiple_of(2) { 'z' } else { 'x' }
}

/// What a block is to a growing tree.
#[derive(Clone, Copy, Debug, Default)]
struct Class {
    air: bool,
    /// A trunk or leaves may take its place.
    yields: bool,
    log: bool,
    leaves: bool,
    /// Leaves somebody placed.
    kept: bool,
    water: bool,
    vine: bool,
    /// A mangrove's roots and trunk grow through it.
    rooty: bool,
}

/// Plants and the like that give way to a tree: the game's
/// `#replaceable_by_trees`, and snow on the ground, which a tree grown in
/// the game never meets.
const YIELDING: [&str; 33] = [
    "snow",
    "grass",
    "short_grass",
    "fern",
    "dead_bush",
    "vine",
    "glow_lichen",
    "sunflower",
    "lilac",
    "rose_bush",
    "peony",
    "tall_grass",
    "large_fern",
    "hanging_roots",
    "pitcher_plant",
    "water",
    "seagrass",
    "tall_seagrass",
    "bush",
    "firefly_bush",
    "warped_roots",
    "nether_sprouts",
    "crimson_roots",
    "leaf_litter",
    "short_dry_grass",
    "tall_dry_grass",
    "shelf_mushroom",
    "pale_moss_carpet",
    "red_mushroom",
    "brown_mushroom",
    "crimson_fungus",
    "warped_fungus",
    "wither_rose",
];
const FLOWERS: [&str; 15] = [
    "dandelion",
    "poppy",
    "blue_orchid",
    "allium",
    "azure_bluet",
    "red_tulip",
    "orange_tulip",
    "white_tulip",
    "pink_tulip",
    "oxeye_daisy",
    "cornflower",
    "lily_of_the_valley",
    "torchflower",
    "open_eyeblossom",
    "closed_eyeblossom",
];

fn class_of(state: &BlockState) -> Class {
    let name = state.name.strip_prefix("minecraft:").unwrap_or(&state.name);
    let air = matches!(name, "air" | "cave_air" | "void_air");
    let leaves = name.ends_with("_leaves");
    let sapling = name.ends_with("_sapling") || name == "mangrove_propagule";
    let log = name.ends_with("_log")
        || name.ends_with("_wood")
        || matches!(name, "crimson_stem" | "warped_stem")
        || name.ends_with("_hyphae");
    Class {
        air,
        yields: air || leaves || sapling || YIELDING.contains(&name) || FLOWERS.contains(&name),
        log,
        leaves,
        kept: leaves && state.property("persistent") == Some("true"),
        water: name == "water",
        vine: name == "vine",
        rooty: matches!(
            name,
            "mud" | "muddy_mangrove_roots" | "mangrove_roots" | "moss_carpet" | "vine" | "snow"
        ) || sapling,
    }
}

/// How much room a tree asks for at each height: blocks to every side of its trunk.
#[derive(Clone, Copy)]
enum Room {
    /// Below `limit` from the ground `lower`, above it `upper`; with `least`, a
    /// trunk with less room is cut to it, down to that height.
    Two { limit: i32, lower: i32, upper: i32, least: Option<i32> },
    /// None at the foot, 1 in the middle, 2 at the top.
    Three,
}

impl Room {
    const PLAIN: Self = Self::Two { limit: 1, lower: 0, upper: 1, least: None };

    fn at(self, height: i32, y: i32) -> i32 {
        match self {
            Self::Two { limit, lower, upper, .. } => {
                if y < limit {
                    lower
                } else {
                    upper
                }
            }
            Self::Three => match y {
                _ if y < 1 => 0,
                _ if y >= height - 1 => 2,
                _ => 1,
            },
        }
    }
}

/// Where a crown sits: on the trunk or the end of a branch.
#[derive(Clone, Copy, Debug)]
struct Top {
    at: Pos,
    /// Added to the crown's radius.
    wider: i32,
    /// On a trunk two blocks wide.
    double: bool,
}

#[derive(Clone, Copy)]
enum Crown {
    Blob { radius: i32, height: i32 },
    Fancy,
    Bush,
    Spruce,
    Pine,
    LargePine { least: i32, most: i32 },
    LargeJungle,
    Acacia,
    DarkOak,
    Spread { tries: i32 },
    Cherry,
}

/// A tree growing: what it sets is kept apart from the world until it is whole.
pub(crate) struct Growth<'b> {
    b: &'b mut Blocks,
    classes: &'b mut Vec<Class>,
    draws: Draws,
    made: BTreeMap<Pos, u16>,
    logs: Vec<Pos>,
    leaves: Vec<Pos>,
    trunk: BlockState,
    crown: BlockState,
}

/// What the blocks read are to trees, worked out once for every state among them.
#[derive(Default)]
pub(crate) struct Classes(Vec<Class>);

/// Grows a tree in `b` with its foot at `at`, the block over the ground;
/// `None` where it has no room. What it set, in `b` too.
pub(crate) fn grow(
    b: &mut Blocks,
    classes: &mut Classes,
    kind: Kind,
    at: Pos,
    seed: u64,
) -> Option<Vec<(Pos, BlockState)>> {
    let info = kind.info();
    let state = |n: &str| BlockState::new(format!("minecraft:{n}"));
    let mut g = Growth {
        draws: Draws::at(seed, at),
        b,
        classes: &mut classes.0,
        made: BTreeMap::new(),
        logs: Vec::new(),
        leaves: Vec::new(),
        trunk: state(info.trunk),
        crown: state(info.crown),
    };
    let grown = match kind {
        Kind::RedMushroom => g.mushroom(at, true),
        Kind::BrownMushroom => g.mushroom(at, false),
        Kind::CrimsonFungus => g.fungus(at, true),
        Kind::WarpedFungus => g.fungus(at, false),
        Kind::Chorus => g.chorus(at),
        _ => g.tree(kind, at),
    };
    if !grown || g.made.is_empty() {
        return None;
    }
    g.distances();
    let made = std::mem::take(&mut g.made);
    let mut out = Vec::with_capacity(made.len());
    for (p, s) in made {
        let Some(i) = b.slot(p) else { continue };
        // The other half of a tall plant the tree took a half of.
        let was = &b.palette[usize::from(b.states[i])];
        let other = match was.property("half") {
            Some("lower") if class_of(was).yields => Some(up(p, 1)),
            Some("upper") if class_of(was).yields => Some(up(p, -1)),
            _ => None,
        };
        if let Some(q) = other
            && let Some(j) = b.slot(q)
            && b.palette[usize::from(b.states[j])].name == was.name
        {
            b.states[j] = 0;
            out.push((q, BlockState::new("minecraft:air")));
        }
        b.states[i] = s;
        out.push((p, b.palette[usize::from(s)].clone()));
    }
    Some(out)
}

/// Trees over a region's ground.
#[derive(Clone, Debug, PartialEq)]
pub struct Forest {
    /// The kinds, each as likely as the next; a place gets one that grows on its ground.
    pub kinds: Vec<Kind>,
    /// The share of the ground's columns a tree is tried at, from 0 to 1.
    pub density: f64,
    /// Another number, other trees; the same one always grows the same.
    pub seed: u64,
    /// The columns looked at, and how high and low the ground may lie.
    pub ground: Region,
    /// One tree where it was asked for: on any ground, tried ten times, as
    /// WorldEdit's tree tool does.
    pub single: bool,
}

/// What a forest sets. In each column drawn, the region's highest block
/// that is no plant is the ground; under a roof or another tree's leaves
/// nothing grows. Trees grow one after the other, each with the ones before
/// in its way.
pub(crate) fn forest(forest: &Forest, b: &mut Blocks) -> Planned {
    const SEEDS: [u64; 2] = [0x0066_6F72_6573_7400, 0x006B_696E_6400];
    let mut classes = Classes::default();
    let mut set: BTreeMap<Pos, BlockState> = BTreeMap::new();
    for ([x, z], heights) in b.columns() {
        if !forest.single && draw(forest.seed ^ SEEDS[0], [x, 0, z]) >= forest.density {
            continue;
        }
        let (Some(&low), Some(&high)) = (heights.first(), heights.last()) else { continue };
        let look = |b: &Blocks, y: i32| {
            let i = b.slot([x, y, z]).filter(|i| b.known[*i])?;
            let state = &b.palette[usize::from(b.states[i])];
            let c = class_of(state);
            Some((c.yields && !c.leaves && !c.water, state.name.clone()))
        };
        if !look(b, high + 1).is_some_and(|(open, _)| open) {
            continue;
        }
        let ground = (low - if forest.single { 2 } else { 0 }..=high)
            .rev()
            .find_map(|y| look(b, y).filter(|(open, _)| !open).map(|(_, name)| (y, name)));
        let Some((y, name)) = ground else { continue };
        let name = name.strip_prefix("minecraft:").unwrap_or(&name);
        let growing: Vec<Kind> = forest
            .kinds
            .iter()
            .copied()
            .filter(|k| {
                (forest.single && !name.ends_with("_leaves") || k.grows_on(name))
                    && k.in_version(b.data_version)
            })
            .collect();
        let mut draws = Draws::at(forest.seed ^ SEEDS[1], [x, 0, z]);
        let Some(&kind) =
            growing.get(usize::try_from(draws.below(i32::try_from(growing.len()).unwrap_or(1))).unwrap_or(0))
        else {
            continue;
        };
        let tries = if forest.single { 10 } else { 1 };
        let tree = (0..tries).find_map(|n| grow(b, &mut classes, kind, [x, y + 1, z], forest.seed ^ n));
        set.extend(tree.into_iter().flatten());
    }
    // Where crowns meet, a leaf may be nearer to the other tree's logs.
    let logs: Vec<Pos> = set.iter().filter(|(_, s)| class_of(s).log).map(|(p, _)| *p).collect();
    let near = nearest(&logs, |p| set.get(p).is_some_and(|s| class_of(s).leaves));
    for (p, n) in near {
        if let Some(s) = set.get_mut(&p) {
            set_distance(s, n);
        }
    }
    Planned { blocks: set.into_iter().collect(), data: Vec::new() }
}

/// How far each leaf is from the nearest of the logs, through leaves, as
/// the game counts it; those farther than 6 are not among them.
fn nearest(logs: &[Pos], leaf: impl Fn(&Pos) -> bool) -> HashMap<Pos, u8> {
    let mut far: HashMap<Pos, u8> = HashMap::new();
    let mut queue: VecDeque<(Pos, u8)> = logs.iter().map(|p| (*p, 0)).collect();
    while let Some((p, n)) = queue.pop_front() {
        if n == 6 {
            continue;
        }
        for d in [[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]] {
            let q = plus(p, d);
            if leaf(&q) && !far.contains_key(&q) {
                far.insert(q, n + 1);
                queue.push_back((q, n + 1));
            }
        }
    }
    far
}

fn set_distance(state: &mut BlockState, n: u8) {
    for (k, v) in &mut state.properties {
        if k == "distance" {
            *v = n.to_string();
        }
    }
}

/// A tree of a kind on open, level ground, around `[0, 0, 0]`, the block
/// its foot takes: what it looks like, for a gate or a picture. `None`
/// where this seed's tree did not grow.
pub fn sample(kind: Kind, seed: u64, data_version: i32) -> Option<Vec<(Pos, BlockState)>> {
    let mut b = Blocks::new([-REACH[0], -4, -REACH[0]], [REACH[0], REACH[1], REACH[0]], data_version);
    let ground = match kind {
        Kind::Chorus => "minecraft:end_stone",
        Kind::CrimsonFungus => "minecraft:crimson_nylium",
        Kind::WarpedFungus => "minecraft:warped_nylium",
        Kind::RedMushroom | Kind::BrownMushroom => "minecraft:mycelium",
        Kind::Mangrove | Kind::TallMangrove => "minecraft:mud",
        _ => "minecraft:grass_block",
    };
    let (ground, dirt) = (b.intern(&BlockState::new(ground)), b.intern(&BlockState::new("minecraft:dirt")));
    b.known.fill(true);
    for x in -REACH[0]..=REACH[0] {
        for z in -REACH[0]..=REACH[0] {
            for y in -4..0 {
                if let Some(i) = b.slot([x, y, z]) {
                    b.states[i] = if y == -1 { ground } else { dirt };
                }
            }
        }
    }
    grow(&mut b, &mut Classes::default(), kind, [0, 0, 0], seed)
}

#[allow(clippy::cast_possible_truncation)] // Places within a tree.
fn whole(v: f64) -> i32 {
    v.floor() as i32
}

impl Growth<'_> {
    // ----- The blocks around

    fn state(&self, p: Pos) -> Option<u16> {
        self.made.get(&p).copied().or_else(|| {
            let i = self.b.slot(p)?;
            self.b.known[i].then(|| self.b.states[i])
        })
    }

    /// What is at a place; outside the blocks read, above the world or in a
    /// chunk the game has not made, something that does not give way.
    fn class(&mut self, p: Pos) -> Class {
        let Some(s) = self.state(p) else { return Class::default() };
        for i in self.classes.len()..self.b.palette.len() {
            let class = class_of(&self.b.palette[i]);
            self.classes.push(class);
        }
        self.classes[usize::from(s)]
    }

    fn air(&mut self, p: Pos) -> bool {
        self.class(p).air
    }

    fn yields(&mut self, p: Pos) -> bool {
        self.class(p).yields
    }

    fn free(&mut self, p: Pos) -> bool {
        let c = self.class(p);
        c.yields || c.log
    }

    fn set(&mut self, p: Pos, state: &BlockState) {
        if self.b.slot(p).is_some_and(|i| self.b.known[i]) {
            let s = self.b.intern(state);
            self.made.insert(p, s);
        }
    }

    /// Sets a decoration where the version has its block.
    fn adorn(&mut self, p: Pos, name: &str, properties: &[(&str, &str)]) {
        let name = format!("minecraft:{name}");
        if cubit_registry::knows(self.b.data_version, &name) {
            self.set(p, &with(&name, properties));
        }
    }

    fn log(&mut self, p: Pos) -> bool {
        self.log_along(p, 'y')
    }

    fn log_along(&mut self, p: Pos, axis: char) -> bool {
        let c = self.class(p);
        if !(c.yields || c.rooty && self.trunk.name == "minecraft:mangrove_log") {
            return false;
        }
        let trunk = with(&self.trunk.name.clone(), &[("axis", &axis.to_string())]);
        self.set(p, &trunk);
        self.logs.push(p);
        true
    }

    fn log_if_free(&mut self, p: Pos) {
        if self.free(p) {
            self.log(p);
        }
    }

    fn leaf(&mut self, p: Pos) -> bool {
        let c = self.class(p);
        if !c.yields || c.kept {
            return false;
        }
        // One leaf in four of an azalea flowers.
        let flowers = self.crown.name == "minecraft:azalea_leaves" && self.draws.below(4) == 3;
        let name = if flowers { "minecraft:flowering_azalea_leaves" } else { &self.crown.name.clone() };
        let wet = cubit_registry::default_properties(self.b.data_version, name)
            .is_some_and(|d| d.iter().any(|(k, _)| *k == "waterlogged"));
        let mut properties = vec![("distance", "7"), ("persistent", "false")];
        if wet {
            properties.push(("waterlogged", if c.water { "true" } else { "false" }));
        }
        let state = with(name, &properties);
        self.set(p, &state);
        self.leaves.push(p);
        true
    }

    /// Dirt under a trunk, where grass would not keep or the ground falls away.
    fn foot(&mut self, p: Pos) {
        let Some(s) = self.state(p) else { return };
        let name = self.b.palette[usize::from(s)].name.clone();
        // Under a wide trunk on a slope there may be nothing at all.
        if matches!(name.as_str(), "minecraft:grass_block" | "minecraft:mycelium" | "minecraft:farmland")
            || self.yields(p)
        {
            self.set(p, &BlockState::new("minecraft:dirt"));
        }
    }

    fn wide_foot(&mut self, at: Pos) {
        for d in WIDE {
            self.foot(plus(at, [d[0], -1, d[1]]));
        }
    }

    /// How high a trunk of `height` has room to grow: all of it, or up to what stands in the way.
    fn room(&mut self, at: Pos, height: i32, room: Room, vines: bool) -> i32 {
        for y in 0..=height + 1 {
            let r = room.at(height, y);
            for x in -r..=r {
                for z in -r..=r {
                    let c = self.class(plus(at, [x, y, z]));
                    if !(c.yields || c.log) || (c.vine && !vines) {
                        return y - 2;
                    }
                }
            }
        }
        height
    }

    // ----- Trees

    #[allow(clippy::too_many_lines)] // One line or two for every kind.
    fn tree(&mut self, kind: Kind, at: Pos) -> bool {
        use Kind as K;
        // The least height, and two draws on top of it.
        let (base, a, b) = match kind {
            K::Oak => (4, 2, 0),
            K::LargeOak => (3, 11, 0),
            K::SwampOak => (5, 3, 0),
            K::Birch => (5, 2, 0),
            K::TallBirch => (5, 2, 6),
            K::Spruce => (5, 2, 1),
            K::Pine => (6, 4, 0),
            K::LargeSpruce | K::LargePine => (13, 2, 14),
            K::Jungle | K::SmallJungle => (4, 8, 0),
            K::JungleBush => (1, 0, 0),
            K::LargeJungle => (10, 2, 19),
            K::Acacia => (5, 2, 2),
            K::DarkOak | K::PaleOak => (6, 2, 1),
            K::Cherry => (7, 1, 0),
            K::Azalea => (4, 2, 0),
            K::Mangrove => (2, 1, 4),
            K::TallMangrove => (4, 1, 9),
            _ => (7, 4, 0),
        };
        let height = base + self.draws.below(a + 1) + self.draws.below(b + 1);
        let poplar = matches!(kind, K::RedPoplar | K::OrangePoplar | K::YellowPoplar);
        let crown = match kind {
            K::Oak | K::Birch | K::TallBirch | K::Jungle | K::SmallJungle => {
                Crown::Blob { radius: 2, height: 3 }
            }
            K::SwampOak => Crown::Blob { radius: 3, height: 3 },
            K::LargeOak => Crown::Fancy,
            K::JungleBush => Crown::Bush,
            K::Spruce => Crown::Spruce,
            K::Pine => Crown::Pine,
            K::LargeSpruce => Crown::LargePine { least: 13, most: 17 },
            K::LargePine => Crown::LargePine { least: 3, most: 7 },
            K::LargeJungle => Crown::LargeJungle,
            K::Acacia => Crown::Acacia,
            K::DarkOak | K::PaleOak => Crown::DarkOak,
            K::Cherry => Crown::Cherry,
            K::Azalea => Crown::Spread { tries: 50 },
            _ => Crown::Spread { tries: 70 },
        };
        let room = match kind {
            K::Oak | K::SwampOak | K::Birch | K::TallBirch | K::Jungle | K::SmallJungle | K::Azalea => {
                Room::PLAIN
            }
            K::LargeOak => Room::Two { limit: 0, lower: 0, upper: 0, least: Some(4) },
            K::JungleBush => Room::Two { limit: 0, lower: 0, upper: 0, least: None },
            K::Spruce | K::Pine | K::Mangrove => Room::Two { limit: 2, lower: 0, upper: 2, least: None },
            K::TallMangrove => Room::Two { limit: 3, lower: 0, upper: 2, least: None },
            K::LargeSpruce | K::LargePine | K::LargeJungle => {
                Room::Two { limit: 1, lower: 1, upper: 2, least: None }
            }
            K::DarkOak | K::PaleOak => Room::Three,
            _ => Room::Two { limit: 1, lower: 0, upper: 2, least: None },
        };
        let vines = !matches!(
            kind,
            K::SwampOak | K::JungleBush | K::LargeJungle | K::LargePine | K::LargeSpruce | K::Azalea
        );
        // The crown's height and radius are drawn before the trunk grows.
        let deep = match crown {
            Crown::Blob { height, .. } => height,
            Crown::Fancy | Crown::DarkOak => 4,
            Crown::Bush | Crown::LargeJungle | Crown::Spread { .. } => 2,
            Crown::Spruce => (height - self.draws.within(1, 2)).max(4),
            Crown::Pine => self.draws.within(3, 4),
            Crown::LargePine { least, most } => self.draws.within(least, most),
            Crown::Acacia => 0,
            Crown::Cherry => 5,
        };
        let radius = match crown {
            Crown::Blob { radius, .. } => radius,
            Crown::Fancy | Crown::Bush | Crown::LargeJungle | Crown::Acacia => 2,
            Crown::Spruce => self.draws.within(2, 3),
            Crown::Pine => 1 + self.draws.below((height - deep + 1).max(1)),
            Crown::LargePine { .. } | Crown::DarkOak => 0,
            Crown::Spread { .. } => 3,
            Crown::Cherry => 4,
        };
        let mangrove = matches!(kind, K::Mangrove | K::TallMangrove);
        let foot = match kind {
            K::Mangrove => up(at, self.draws.within(1, 3)),
            K::TallMangrove => up(at, self.draws.within(3, 7)),
            _ => at,
        };
        let mut free = self.room(foot, height, room, vines);
        if free < height {
            match room {
                Room::Two { least: Some(least), .. } if free >= least => {}
                _ => return false,
            }
        }
        free = free.min(height);
        if mangrove && !self.roots(at, foot) {
            return false;
        }
        if poplar {
            return self.poplar(foot, free);
        }
        let tops = match kind {
            K::LargeOak => self.fancy_trunk(foot, free),
            K::LargeSpruce | K::LargePine => self.wide_trunk(foot, free),
            K::LargeJungle => self.jungle_trunk(foot, free),
            K::Acacia => self.forking_trunk(foot, free),
            K::DarkOak | K::PaleOak => self.dark_trunk(foot, free),
            K::Cherry => self.cherry_trunk(foot, free),
            K::Azalea => self.bending_trunk(foot, free),
            K::Mangrove => self.branching_trunk(foot, free, 4),
            K::TallMangrove => self.branching_trunk(foot, free, 6),
            _ => {
                self.foot(up(foot, -1));
                for y in 0..free {
                    self.log(up(foot, y));
                }
                vec![Top { at: up(foot, free), wider: 0, double: false }]
            }
        };
        for top in tops {
            self.crown(crown, top, deep, radius);
        }
        // Crowns overlap: each place once, from the lowest up.
        for places in [&mut self.logs, &mut self.leaves] {
            places.sort_by_key(|p| [p[1], p[0], p[2]]);
            places.dedup();
        }
        match kind {
            K::SwampOak => self.leaf_vines(0.25),
            K::Jungle => {
                self.cocoa();
                self.trunk_vines();
                self.leaf_vines(0.25);
            }
            K::LargeJungle => {
                self.trunk_vines();
                self.leaf_vines(0.25);
            }
            K::LargeSpruce | K::LargePine => self.podzol(),
            K::Mangrove | K::TallMangrove => {
                self.leaf_vines(0.125);
                self.propagules();
            }
            K::PaleOak => self.hanging_moss(),
            _ => {}
        }
        true
    }

    fn wide_trunk(&mut self, at: Pos, height: i32) -> Vec<Top> {
        self.wide_foot(at);
        for y in 0..height {
            self.log_if_free(up(at, y));
            if y < height - 1 {
                for d in &WIDE[1..] {
                    self.log_if_free(plus(at, [d[0], y, d[1]]));
                }
            }
        }
        vec![Top { at: up(at, height), wider: 0, double: true }]
    }

    fn jungle_trunk(&mut self, at: Pos, height: i32) -> Vec<Top> {
        let mut tops = self.wide_trunk(at, height);
        let mut y = height - 2 - self.draws.below(4);
        while y > height / 2 {
            let turn = self.draws.unit() * std::f64::consts::TAU;
            let mut out = [0, 0];
            for i in 0..5 {
                // Towards zero, as the game rounds it.
                #[allow(clippy::cast_possible_truncation)]
                let along = |v: f64| (1.5 + v * f64::from(i)) as i32;
                out = [along(turn.cos()), along(turn.sin())];
                self.log(plus(at, [out[0], y - 3 + i / 2, out[1]]));
            }
            tops.push(Top { at: plus(at, [out[0], y, out[1]]), wider: -2, double: false });
            y -= 2 + self.draws.below(4);
        }
        tops
    }

    fn forking_trunk(&mut self, at: Pos, height: i32) -> Vec<Top> {
        self.foot(up(at, -1));
        let mut tops = Vec::new();
        let side = self.draws.side();
        let bend = height - self.draws.below(4) - 1;
        let mut out = 3 - self.draws.below(3);
        let mut p = at;
        let mut top = None;
        for y in 0..height {
            if y >= bend && out > 0 {
                p = to(p, side, 1);
                out -= 1;
            }
            let q = [p[0], at[1] + y, p[2]];
            if self.log(q) {
                top = Some(up(q, 1));
            }
        }
        tops.extend(top.map(|at| Top { at, wider: 1, double: false }));
        let other = self.draws.side();
        if other != side {
            let mut y = bend - self.draws.below(2) - 1;
            let mut left = 1 + self.draws.below(3);
            let (mut p, mut top) = (at, None);
            while y < height && left > 0 {
                if y >= 1 {
                    p = to(p, other, 1);
                    let q = [p[0], at[1] + y, p[2]];
                    if self.log(q) {
                        top = Some(up(q, 1));
                    }
                }
                y += 1;
                left -= 1;
            }
            tops.extend(top.map(|at| Top { at, wider: 0, double: false }));
        }
        tops
    }

    fn dark_trunk(&mut self, at: Pos, height: i32) -> Vec<Top> {
        self.wide_foot(at);
        let side = self.draws.side();
        let bend = height - self.draws.below(4);
        let mut out = 2 - self.draws.below(3);
        let mut p = at;
        let top = at[1] + height - 1;
        for y in 0..height {
            if y >= bend && out > 0 {
                p = to(p, side, 1);
                out -= 1;
            }
            let q = [p[0], at[1] + y, p[2]];
            let c = self.class(q);
            if c.air || c.leaves {
                for d in WIDE {
                    self.log(plus(q, [d[0], 0, d[1]]));
                }
            }
        }
        let mut tops = vec![Top { at: [p[0], top, p[2]], wider: 0, double: true }];
        for dx in -1..=2 {
            for dz in -1..=2 {
                let beside = !(0..=1).contains(&dx) || !(0..=1).contains(&dz);
                if beside && self.draws.below(3) == 0 {
                    for n in 0..self.draws.below(3) + 2 {
                        self.log([at[0] + dx, top - n - 1, at[2] + dz]);
                    }
                    tops.push(Top { at: [at[0] + dx, top, at[2] + dz], wider: 0, double: false });
                }
            }
        }
        tops
    }

    fn bending_trunk(&mut self, at: Pos, height: i32) -> Vec<Top> {
        let side = self.draws.side();
        let last = height - 1;
        if cubit_registry::knows(self.b.data_version, "minecraft:rooted_dirt") {
            self.set(up(at, -1), &BlockState::new("minecraft:rooted_dirt"));
        } else {
            self.foot(up(at, -1));
        }
        let (mut p, mut tops) = (at, Vec::new());
        for y in 0..=last {
            if y + 1 >= last + self.draws.below(2) {
                p = to(p, side, 1);
            }
            self.log(p);
            if y >= 3 {
                tops.push(Top { at: p, wider: 0, double: false });
            }
            p = up(p, 1);
        }
        for _ in 0..=self.draws.within(1, 2) {
            self.log(p);
            tops.push(Top { at: p, wider: 0, double: false });
            p = to(p, side, 1);
        }
        tops
    }

    /// A mangrove's trunk: at each height one time in two a branch, `steps` at most.
    fn branching_trunk(&mut self, at: Pos, height: i32, steps: i32) -> Vec<Top> {
        let mut tops = Vec::new();
        for y in 0..height {
            let here = up(at, y);
            if self.log(here) && y < height - 1 && self.draws.chance(0.5) {
                let side = self.draws.side();
                let long = self.draws.below(2);
                let start = (long - self.draws.below(2) - 1).max(0);
                let mut left = self.draws.within(1, steps);
                let (mut p, mut h, mut end) = (here, start, here[1] + start);
                while h < height && left > 0 {
                    if h >= 1 {
                        p = to(p, side, 1);
                        let q = [p[0], here[1] + h, p[2]];
                        end = q[1];
                        if self.log(q) {
                            end += 1;
                        }
                        tops.push(Top { at: q, wider: 0, double: false });
                    }
                    h += 1;
                    left -= 1;
                }
                if end - here[1] > 1 {
                    let q = [p[0], end, p[2]];
                    tops.push(Top { at: q, wider: 0, double: false });
                    tops.push(Top { at: up(q, -2), wider: 0, double: false });
                }
            }
            if y == height - 1 {
                tops.push(Top { at: up(here, 1), wider: 0, double: false });
            }
        }
        tops
    }

    fn cherry_trunk(&mut self, at: Pos, height: i32) -> Vec<Top> {
        self.foot(up(at, -1));
        let first = (height - 1 + self.draws.within(-4, -3)).max(0);
        let mut second = (height - 1 - 4).max(0);
        if second >= first {
            second += 1;
        }
        let branches = self.draws.within(1, 3);
        let trunk = match branches {
            3 => height,
            2 => first.max(second) + 1,
            _ => first + 1,
        };
        for y in 0..trunk {
            self.log(up(at, y));
        }
        let mut tops = Vec::new();
        if branches == 3 {
            tops.push(Top { at: up(at, trunk), wider: 0, double: false });
        }
        let side = self.draws.side();
        tops.push(self.cherry_branch(at, height, side, first, first < trunk - 1));
        if branches >= 2 {
            tops.push(self.cherry_branch(at, height, (side + 2) % 4, second, second < trunk - 1));
        }
        tops
    }

    fn cherry_branch(&mut self, at: Pos, height: i32, side: usize, from: i32, below_top: bool) -> Top {
        let mut p = up(at, from);
        let end = height - 1 + self.draws.within(-1, 0);
        let longer = below_top || end < from;
        let far = self.draws.within(2, 4) + i32::from(longer);
        let goal = up(to(at, side, far), end);
        for _ in 0..if longer { 2 } else { 1 } {
            p = to(p, side, 1);
            self.log_along(p, axis_of(side));
        }
        let step = if goal[1] > p[1] { 1 } else { -1 };
        loop {
            let left: i32 = (0..3).map(|a| (goal[a] - p[a]).abs()).sum();
            if left == 0 {
                return Top { at: up(goal, 1), wider: 0, double: false };
            }
            let upright = self.draws.unit() < f64::from((goal[1] - p[1]).abs()) / f64::from(left);
            p = if upright { up(p, step) } else { to(p, side, 1) };
            self.log_along(p, if upright { 'y' } else { axis_of(side) });
        }
    }

    /// A large oak: boughs from the trunk to crowns spread through a ball.
    fn fancy_trunk(&mut self, at: Pos, free: i32) -> Vec<Top> {
        let h = free + 2;
        let trunk = whole(f64::from(h) * 0.618);
        self.foot(up(at, -1));
        let per_layer = whole(1.382 + (f64::from(h) / 13.0).powi(2)).min(1);
        let trunk_top = at[1] + trunk;
        let mut y = h - 5;
        // Each crown with the height its bough leaves the trunk at.
        let mut tops = vec![(up(at, y), trunk_top)];
        while y >= 0 {
            let wide = bough_reach(h, y);
            if wide >= 0.0 {
                for _ in 0..per_layer {
                    let far = wide * (self.draws.unit() + 0.328);
                    let turn = self.draws.unit() * std::f64::consts::TAU;
                    let p = plus(at, [whole(far * turn.sin() + 0.5), y - 1, whole(far * turn.cos() + 0.5)]);
                    if self.limb(p, up(p, 5), false) {
                        let (dx, dz) = (f64::from(at[0] - p[0]), f64::from(at[2] - p[2]));
                        let slope = f64::from(p[1]) - dx.hypot(dz) * 0.381;
                        #[allow(clippy::cast_possible_truncation)] // Towards zero, as the game does.
                        let from =
                            if slope > f64::from(trunk_top) { trunk_top } else { slope.floor() as i32 };
                        if self.limb([at[0], from, at[2]], p, false) {
                            tops.push((p, from));
                        }
                    }
                }
            }
            y -= 1;
        }
        self.limb(at, up(at, trunk), true);
        let carries = |from: i32| f64::from(from - at[1]) >= f64::from(h) * 0.2;
        for &(p, from) in &tops {
            let start = [at[0], from, at[2]];
            if start != p && carries(from) {
                self.limb(start, p, true);
            }
        }
        tops.into_iter()
            .filter(|(_, from)| carries(*from))
            .map(|(at, _)| Top { at, wider: 0, double: false })
            .collect()
    }

    /// Logs from one place to another, or without `set` whether there is room for them.
    fn limb(&mut self, a: Pos, b: Pos, set: bool) -> bool {
        if !set && a == b {
            return true;
        }
        let d = [0, 1, 2].map(|i| b[i] - a[i]);
        let n = d.iter().map(|v| v.abs()).max().unwrap_or(0);
        for j in 0..=n {
            let p =
                [0, 1, 2].map(|i| a[i] + whole(0.5 + f64::from(j) * f64::from(d[i]) / f64::from(n.max(1))));
            if set {
                let (dx, dz) = ((p[0] - a[0]).abs(), (p[2] - a[2]).abs());
                let axis = match dx.max(dz) {
                    0 => 'y',
                    m if m == dx => 'x',
                    _ => 'z',
                };
                self.log_along(p, axis);
            } else if !self.free(p) {
                return false;
            }
        }
        true
    }

    // ----- Crowns

    fn crown(&mut self, crown: Crown, top: Top, deep: i32, radius: i32) {
        let Top { at, wider, double } = top;
        match crown {
            Crown::Blob { .. } => {
                for y in (-deep..=0).rev() {
                    // Towards zero: the layer over the trunk is as wide as the one below it.
                    self.row(at, (radius + wider - 1 - y / 2).max(0), y, double, |g, x, z, r| {
                        x == r && z == r && (g.draws.below(2) == 0 || y == 0)
                    });
                }
            }
            Crown::Fancy => {
                for y in (4 - deep..=4).rev() {
                    let r = radius + i32::from(y != 4 && y != 4 - deep);
                    self.row(at, r, y, double, |_, x, z, r| {
                        let sq = |v: i32| (f64::from(v) + 0.5).powi(2);
                        sq(x) + sq(z) > f64::from(r * r)
                    });
                }
            }
            Crown::Bush => {
                for y in (1 - deep..=1).rev() {
                    self.row(at, radius + wider - 1 - y, y, double, |g, x, z, r| {
                        x == r && z == r && g.draws.below(2) == 0
                    });
                }
            }
            Crown::Spruce => {
                let start = self.draws.below(3);
                let (mut r, mut next, mut again) = (self.draws.below(2), 1, 0);
                for y in (-deep..=start).rev() {
                    self.row(at, r, y, double, |_, x, z, r| x == r && z == r && r > 0);
                    if r >= next {
                        r = again;
                        again = 1;
                        next = (next + 1).min(radius + wider);
                    } else {
                        r += 1;
                    }
                }
            }
            Crown::Pine => {
                let mut r = 0;
                for y in (1 - deep..=1).rev() {
                    self.row(at, r, y, double, |_, x, z, r| x == r && z == r && r > 0);
                    if r >= 1 && y == 2 - deep {
                        r -= 1;
                    } else if r < radius + wider {
                        r += 1;
                    }
                }
            }
            Crown::LargePine { .. } => {
                let mut last = 0;
                for y in at[1] - deep..=at[1] {
                    let down = at[1] - y;
                    let r = radius + wider + whole(f64::from(down) / f64::from(deep) * 3.5);
                    let here = if down > 0 && r == last && y.rem_euclid(2) == 0 { r + 1 } else { r };
                    self.row([at[0], y, at[2]], here, 0, double, round);
                    last = r;
                }
            }
            Crown::LargeJungle => {
                let layers = if double { deep } else { 1 + self.draws.below(2) };
                for y in (-layers..=0).rev() {
                    self.row(at, radius + wider + 1 - y, y, double, round);
                }
            }
            Crown::Acacia => {
                let corner = |_: &mut Self, x: i32, z: i32, r: i32| x == r && z == r && r > 0;
                self.row(at, radius + wider, -1, double, corner);
                self.row(at, radius - 1, 0, double, |_, x, z, _| (x > 1 || z > 1) && x != 0 && z != 0);
                self.row(at, radius + wider - 1, 0, double, |_, x, z, _| {
                    (x > 1 || z > 1) && x != 0 && z != 0
                });
            }
            Crown::DarkOak => self.dark_crown(at, radius, double),
            Crown::Spread { tries } => {
                for _ in 0..tries {
                    let d = &mut self.draws;
                    let off = [
                        d.below(radius) - d.below(radius),
                        d.below(deep) - d.below(deep),
                        d.below(radius) - d.below(radius),
                    ];
                    self.leaf(plus(at, off));
                }
            }
            Crown::Cherry => {
                let r = radius + wider - 1;
                self.cherry_row(at, r - 2, deep - 3, double);
                self.cherry_row(at, r - 1, deep - 4, double);
                for y in (0..=deep - 5).rev() {
                    self.cherry_row(at, r, y, double);
                }
                self.hanging_row(at, r, -1, double);
                self.hanging_row(at, r - 1, -2, double);
            }
        }
    }

    /// A layer of leaves, `r` blocks to each side (one more on a wide
    /// trunk), without those `skip` leaves out: asked with how far each is
    /// from the trunk.
    fn row(
        &mut self,
        at: Pos,
        r: i32,
        y: i32,
        double: bool,
        mut skip: impl FnMut(&mut Self, i32, i32, i32) -> bool,
    ) {
        let far = |v: i32| if double { v.abs().min((v - 1).abs()) } else { v.abs() };
        for x in -r..=r + i32::from(double) {
            for z in -r..=r + i32::from(double) {
                if !skip(self, far(x), far(z), r) {
                    self.leaf(plus(at, [x, y, z]));
                }
            }
        }
    }

    fn dark_crown(&mut self, at: Pos, radius: i32, double: bool) {
        if !double {
            self.row(at, radius + 2, -1, false, |_, x, z, r| x == r && z == r);
            self.row(at, radius + 1, 0, false, |_, _, _, _| false);
            return;
        }
        self.row(at, radius + 2, -1, true, |_, _, _, _| false);
        // The widest layer lacks its four outermost corners.
        let r = radius + 3;
        for x in -r..=r + 1 {
            for z in -r..=r + 1 {
                if !((x == -r || x >= r) && (z == -r || z >= r)) {
                    self.leaf(plus(at, [x, 0, z]));
                }
            }
        }
        self.row(at, radius + 2, 1, true, |_, x, z, r| x + z > r * 2 - 2);
        if self.draws.below(2) == 0 {
            self.row(at, radius, 2, true, |_, _, _, _| false);
        }
    }

    fn cherry_row(&mut self, at: Pos, r: i32, y: i32, double: bool) {
        self.row(at, r, y, double, |g, x, z, r| {
            if y == -1 && (x == r || z == r) && g.draws.chance(0.25) {
                return true;
            }
            let corner = x == r && z == r;
            if r > 2 {
                corner || (x + z > r * 2 - 2 && g.draws.chance(0.25))
            } else {
                corner && g.draws.chance(0.25)
            }
        });
    }

    /// A layer with leaves hanging from its edge.
    fn hanging_row(&mut self, at: Pos, r: i32, y: i32, double: bool) {
        self.cherry_row(at, r, y, double);
        let wide = i32::from(double);
        let below = up(at, -1);
        for side in 0..4 {
            let turned = (side + 1) % 4;
            let out = if matches!(turned, 1 | 2) { r + wide } else { r };
            let mut p = to(to(up(at, y - 1), turned, out), side, -r);
            for _ in -r..r + wide {
                let over = self.class(up(p, 1)).leaves;
                if over && self.hang(p, below, 1.0 / 6.0) {
                    self.hang(up(p, -1), below, 1.0 / 3.0);
                }
                p = to(p, side, 1);
            }
        }
    }

    fn hang(&mut self, p: Pos, from: Pos, chance: f64) -> bool {
        let far: i32 = (0..3).map(|a| (p[a] - from[a]).abs()).sum();
        far < 7 && self.draws.chance(chance) && self.leaf(p)
    }

    // ----- Poplars

    /// A poplar: a straight trunk in a crown of four-sided layers, turned a
    /// little one way or the other, with short branches.
    fn poplar(&mut self, at: Pos, height: i32) -> bool {
        self.foot(up(at, -1));
        for y in 0..height {
            self.log(up(at, y));
        }
        let top = height - 1;
        // 5 and 6 five times as often as 7 and 8.
        let size = match self.draws.below(12) {
            0..5 => 5,
            5..10 => 6,
            10 => 7,
            _ => 8,
        };
        let layers = self.draws.within(5, 6);
        let turned = if self.draws.below(2) == 0 { 1 } else { -1 };
        // The branches under the crown, then those in its widest layer.
        let mut sides = [0, 1, 2, 3];
        self.draws.shuffle(&mut sides);
        let few = usize::try_from(self.draws.within(1, 4)).unwrap_or(1);
        for &side in &sides[..few] {
            self.log_along(to(up(at, top - 4), side, 1), axis_of(side));
        }
        for side in 0..4 {
            for out in 1..=size - 5 {
                self.log_along(to(up(at, top + layers - 7), side, out), axis_of(side));
            }
        }
        let widest = layers - 3;
        for i in 0..=layers {
            let past = i - widest;
            let r = match i {
                0 => 2,
                1 => size - 2,
                _ if past <= 0 => size - 1,
                _ => size - 1 - past,
            };
            let reach = r + 1 + i32::from(past >= 2);
            for x in -r..=r {
                for z in -r..=r {
                    let far = x.abs() + z.abs();
                    let (limit, edge) = if x == 0 || z == 0 {
                        (r, r)
                    } else if (x > 0) == (z * turned > 0) {
                        (reach, reach)
                    } else {
                        (r, r)
                    };
                    if far < edge || (far == limit && !self.draws.chance(0.15)) {
                        self.leaf(plus(at, [x, top - 4 + i, z]));
                    }
                }
            }
        }
        self.logs.sort_by_key(|p| p[1]);
        if self.draws.chance(0.35) {
            self.shelf_mushrooms(at);
        }
        true
    }

    /// One to three shelf mushrooms on the trunk, in the open under the crown.
    fn shelf_mushrooms(&mut self, at: Pos) {
        let mut places: Vec<(Pos, usize)> = Vec::new();
        for p in self.logs.clone() {
            for side in 0..4 {
                let q = to(p, side, 1);
                if (p[0], p[2]) == (at[0], at[2]) && self.air(q) {
                    places.push((q, side));
                }
            }
        }
        self.draws.shuffle(&mut places);
        let many = match self.draws.below(9) {
            0..5 => 1,
            5..8 => 2,
            _ => 3,
        };
        for (q, side) in places.into_iter().take(many) {
            let age = self.draws.below(2).to_string();
            self.adorn(q, "shelf_mushroom", &[("age", &age), ("facing", SIDE_NAMES[side])]);
        }
    }

    // ----- Mangrove roots

    fn roots(&mut self, at: Pos, foot: Pos) -> bool {
        let mut p = at;
        while p[1] < foot[1] {
            if !self.takes_root(p) {
                return false;
            }
            p = up(p, 1);
        }
        let mut all = vec![up(foot, -1)];
        for side in 0..4 {
            let mut found = Vec::new();
            if !self.root(to(foot, side, 1), side, foot, &mut found, 0) {
                return false;
            }
            all.extend(found);
            all.push(to(foot, side, 1));
        }
        for p in all {
            let muddy = self.state(p).is_some_and(|s| {
                matches!(
                    self.b.palette[usize::from(s)].name.as_str(),
                    "minecraft:mud" | "minecraft:muddy_mangrove_roots"
                )
            });
            if muddy {
                self.adorn(p, "muddy_mangrove_roots", &[]);
            } else if self.takes_root(p) {
                let wet = self.class(p).water;
                self.adorn(p, "mangrove_roots", &[("waterlogged", if wet { "true" } else { "false" })]);
                let over = up(p, 1);
                if self.draws.chance(0.5) && self.air(over) {
                    self.adorn(over, "moss_carpet", &[]);
                }
            }
        }
        true
    }

    fn takes_root(&mut self, p: Pos) -> bool {
        let c = self.class(p);
        c.yields || c.rooty
    }

    /// Follows a root from `p` outwards and down, until it is held by the
    /// ground; false where it gets too long.
    fn root(&mut self, p: Pos, side: usize, foot: Pos, found: &mut Vec<Pos>, n: usize) -> bool {
        const LONGEST: usize = 15;
        const WIDEST: i32 = 8;
        if n == LONGEST || found.len() > LONGEST {
            return false;
        }
        let (below, beside) = (up(p, -1), to(p, side, 1));
        let far: i32 = (0..3).map(|a| (p[a] - foot[a]).abs()).sum();
        let next: Vec<Pos> = if far > WIDEST - 3 && far <= WIDEST {
            if self.draws.chance(0.2) { vec![below, up(beside, -1)] } else { vec![below] }
        } else if far > WIDEST || self.draws.chance(0.2) || self.draws.below(2) == 1 {
            vec![below]
        } else {
            vec![beside]
        };
        for q in next {
            if self.takes_root(q) {
                found.push(q);
                if !self.root(q, side, foot, found, n + 1) {
                    return false;
                }
            }
        }
        true
    }

    // ----- Decorations

    fn vine(&mut self, p: Pos, held: usize) {
        self.set(p, &with("minecraft:vine", &[(SIDE_NAMES[held], "true")]));
    }

    fn trunk_vines(&mut self) {
        for p in self.logs.clone() {
            for side in [3, 1, 0, 2] {
                let q = to(p, side, 1);
                if self.draws.below(3) > 0 && self.air(q) {
                    self.vine(q, (side + 2) % 4);
                }
            }
        }
    }

    fn leaf_vines(&mut self, chance: f64) {
        for p in self.leaves.clone() {
            for side in [3, 1, 0, 2] {
                let mut q = to(p, side, 1);
                if self.draws.chance(chance) && self.air(q) {
                    self.vine(q, (side + 2) % 4);
                    for _ in 0..4 {
                        q = up(q, -1);
                        if !self.air(q) {
                            break;
                        }
                        self.vine(q, (side + 2) % 4);
                    }
                }
            }
        }
    }

    fn cocoa(&mut self) {
        if !self.draws.chance(0.2) {
            return;
        }
        let Some(lowest) = self.logs.first().map(|p| p[1]) else { return };
        for p in self.logs.clone().into_iter().filter(|p| p[1] - lowest <= 2) {
            for side in 0..4 {
                let q = to(p, side, 1);
                if self.draws.chance(0.25) && self.air(q) {
                    let age = self.draws.below(3).to_string();
                    // It faces the log it hangs on.
                    self.set(
                        q,
                        &with("minecraft:cocoa", &[("age", &age), ("facing", SIDE_NAMES[(side + 2) % 4])]),
                    );
                }
            }
        }
    }

    /// Podzol in rounds about a large spruce's foot.
    fn podzol(&mut self) {
        let Some(lowest) = self.logs.first().map(|p| p[1]) else { return };
        for p in self.logs.clone().into_iter().filter(|p| p[1] == lowest) {
            for d in [[-1, -1], [2, -1], [-1, 2], [2, 2]] {
                self.podzol_round(plus(p, [d[0], 0, d[1]]));
            }
            for _ in 0..5 {
                let n = self.draws.below(64);
                let (x, z) = (n % 8, n / 8);
                if x == 0 || x == 7 || z == 0 || z == 7 {
                    self.podzol_round(plus(p, [x - 3, 0, z - 3]));
                }
            }
        }
    }

    fn podzol_round(&mut self, at: Pos) {
        for x in -2i32..=2 {
            for z in -2i32..=2 {
                if x.abs() == 2 && z.abs() == 2 {
                    continue;
                }
                for y in (-3..=2).rev() {
                    let p = plus(at, [x, y, z]);
                    let Some(s) = self.state(p) else { continue };
                    let name = self.b.palette[usize::from(s)].name.as_str();
                    if matches!(
                        name,
                        "minecraft:grass_block"
                            | "minecraft:dirt"
                            | "minecraft:podzol"
                            | "minecraft:coarse_dirt"
                            | "minecraft:mycelium"
                            | "minecraft:rooted_dirt"
                            | "minecraft:moss_block"
                            | "minecraft:mud"
                    ) {
                        self.set(p, &BlockState::new("minecraft:podzol"));
                        break;
                    }
                    if !self.air(p) && y < 0 {
                        break;
                    }
                }
            }
        }
    }

    /// Propagules under a mangrove's leaves, none right beside another.
    fn propagules(&mut self) {
        let mut leaves = self.leaves.clone();
        self.draws.shuffle(&mut leaves);
        let mut taken: Vec<Pos> = Vec::new();
        for p in leaves {
            let q = up(p, -1);
            let near =
                taken.iter().any(|t| t[1] == q[1] && (t[0] - q[0]).abs() <= 1 && (t[2] - q[2]).abs() <= 1);
            if !near && self.draws.chance(0.14) && self.air(q) && self.air(up(q, -1)) {
                let age = self.draws.below(5).to_string();
                self.adorn(q, "mangrove_propagule", &[("age", &age), ("hanging", "true")]);
                taken.push(q);
            }
        }
    }

    /// Moss hanging from a pale oak's trunk and leaves.
    fn hanging_moss(&mut self) {
        if !cubit_registry::knows(self.b.data_version, "minecraft:pale_hanging_moss") {
            return;
        }
        for (places, chance) in [(self.logs.clone(), 0.4), (self.leaves.clone(), 0.15)] {
            for p in places {
                let mut q = up(p, -1);
                if self.draws.chance(chance) && self.air(q) {
                    while self.air(up(q, -1)) && !self.draws.chance(0.5) {
                        self.adorn(q, "pale_hanging_moss", &[("tip", "false")]);
                        q = up(q, -1);
                    }
                    self.adorn(q, "pale_hanging_moss", &[("tip", "true")]);
                }
            }
        }
    }

    /// Each leaf's distance to the nearest log, through leaves, as the game counts it: at most 7.
    fn distances(&mut self) {
        let leaves: std::collections::HashSet<Pos> = self.leaves.iter().copied().collect();
        for (p, n) in nearest(&self.logs, |p| leaves.contains(p)) {
            let Some(s) = self.made.get(&p) else { continue };
            let mut state = self.b.palette[usize::from(*s)].clone();
            // A log may have taken the leaf's place.
            if state.name.ends_with("_leaves") {
                set_distance(&mut state, n);
                self.set(p, &state);
            }
        }
    }

    // ----- Mushrooms, fungi and chorus

    fn mushroom(&mut self, at: Pos, red: bool) -> bool {
        let mut height = self.draws.below(3) + 4;
        if self.draws.below(12) == 0 {
            height *= 2;
        }
        for y in 0..=height {
            // Room for the cap: none at the foot of a red one, the brown one's 3 above it.
            let r = match y {
                _ if y <= 3 => 0,
                _ if red && y < height && y >= height - 3 => 2,
                _ if red && y == height => 1,
                _ if red => 0,
                _ => 3,
            };
            for x in -r..=r {
                for z in -r..=r {
                    let c = self.class(plus(at, [x, y, z]));
                    if !c.air && !c.leaves && !(y == 0 && c.yields) {
                        return false;
                    }
                }
            }
        }
        let name = self.crown.name.clone();
        let yes = |b: bool| if b { "true" } else { "false" };
        let cap = |g: &mut Self, p: Pos, [n, e, s, w, u]: [bool; 5]| {
            let sides = [
                ("down", "false"),
                ("east", yes(e)),
                ("north", yes(n)),
                ("south", yes(s)),
                ("up", yes(u)),
                ("west", yes(w)),
            ];
            let state = with(&name, &sides);
            g.set(p, &state);
        };
        if red {
            for y in height - 3..=height {
                let r: i32 = if y < height { 2 } else { 1 };
                for x in -r..=r {
                    for z in -r..=r {
                        let (ex, ez) = (x.abs() == r, z.abs() == r);
                        if y >= height || ex != ez {
                            cap(self, plus(at, [x, y, z]), [z < 0, x > 0, z > 0, x < 0, y >= height - 1]);
                        }
                    }
                }
            }
        } else {
            for x in -3i32..=3 {
                for z in -3i32..=3 {
                    let (ex, ez) = (x.abs() == 3, z.abs() == 3);
                    if ex && ez {
                        continue;
                    }
                    let side = |edge: bool, other: bool, near: bool| edge || (other && near);
                    cap(
                        self,
                        plus(at, [x, height, z]),
                        [
                            side(z == -3, ex, z == -2),
                            side(x == 3, ez, x == 2),
                            side(z == 3, ex, z == 2),
                            side(x == -3, ez, x == -2),
                            true,
                        ],
                    );
                }
            }
        }
        let stem = with(
            "minecraft:mushroom_stem",
            &[
                ("down", "false"),
                ("east", "true"),
                ("north", "true"),
                ("south", "true"),
                ("up", "false"),
                ("west", "true"),
            ],
        );
        for y in 0..height {
            self.set(up(at, y), &stem);
        }
        true
    }

    fn fungus(&mut self, at: Pos, crimson: bool) -> bool {
        let mut height = self.draws.within(4, 13);
        if self.draws.below(12) == 0 {
            height *= 2;
        }
        if at[1] + height + 1 > self.b.min[1] + i32::try_from(self.b.size[1]).unwrap_or(0) - 1 {
            return false;
        }
        for y in 0..height {
            let p = up(at, y);
            if self.yields(p) {
                let stem = with(&self.trunk.name.clone(), &[("axis", "y")]);
                self.set(p, &stem);
            }
        }
        let deep = (self.draws.below(1 + height / 3) + 5).min(height);
        let start = height - deep;
        for y in start..=height {
            let mut r: i32 = if y < height - self.draws.below(3) { 2 } else { 1 };
            if deep > 8 && y < start + 4 {
                r = 3;
            }
            for x in -r..=r {
                for z in -r..=r {
                    let (ex, ez) = (x.abs() == r, z.abs() == r);
                    let inside = !ex && !ez && y != height;
                    let p = plus(at, [x, y, z]);
                    if !self.yields(p) || self.class(p).log {
                        continue;
                    }
                    if y < start + 3 {
                        if !inside {
                            self.hat_rim(p, crimson);
                        }
                    } else {
                        let (light, hat, vines) = match (inside, ex && ez) {
                            (true, _) => (0.1, 0.2, 0.1),
                            (_, true) => (0.01, 0.7, 0.083),
                            _ => (5.0e-4, 0.98, 0.07),
                        };
                        if self.draws.chance(light) {
                            self.adorn(p, "shroomlight", &[]);
                        } else if self.draws.chance(hat) {
                            let hat = self.crown.clone();
                            self.set(p, &hat);
                            if self.draws.chance(if crimson { vines } else { 0.0 }) {
                                self.weeping_vines(p);
                            }
                        }
                    }
                }
            }
        }
        true
    }

    /// The lower edge of a fungus's hat: what hangs from the layer above goes on, the rest is sparse.
    fn hat_rim(&mut self, p: Pos, crimson: bool) {
        let hat = self.crown.clone();
        let below = self.state(up(p, -1)).map(|s| self.b.palette[usize::from(s)].name.clone());
        if below.as_deref() == Some(hat.name.as_str()) {
            self.set(p, &hat);
        } else if self.draws.chance(0.15) {
            self.set(p, &hat);
            if crimson && self.draws.below(11) == 0 {
                self.weeping_vines(p);
            }
        }
    }

    fn weeping_vines(&mut self, from: Pos) {
        let mut p = up(from, -1);
        if !self.air(p) {
            return;
        }
        let mut long = self.draws.within(1, 5);
        if self.draws.below(7) == 0 {
            long *= 2;
        }
        for n in 0..=long {
            if self.air(p) {
                if n == long || !self.air(up(p, -1)) {
                    let age = self.draws.within(23, 25).to_string();
                    self.adorn(p, "weeping_vines", &[("age", &age)]);
                    break;
                }
                self.adorn(p, "weeping_vines_plant", &[]);
            }
            p = up(p, -1);
        }
    }

    fn chorus(&mut self, at: Pos) -> bool {
        if !self.air(at) {
            return false;
        }
        let mut plants = vec![at];
        self.set(at, &BlockState::new("minecraft:chorus_plant"));
        self.chorus_branch(at, at, 0, &mut plants);
        // Each piece joins the pieces, flowers and end stone at its sides.
        for p in plants {
            let joined = |g: &Self, q: Pos, down: bool| {
                g.state(q).is_some_and(|s| match g.b.palette[usize::from(s)].name.as_str() {
                    "minecraft:chorus_plant" | "minecraft:chorus_flower" => true,
                    "minecraft:end_stone" => down,
                    _ => false,
                })
            };
            let mut sides: Vec<(&str, &str)> = Vec::new();
            for (q, name) in [
                (up(p, -1), "down"),
                (to(p, 1, 1), "east"),
                (to(p, 0, 1), "north"),
                (to(p, 2, 1), "south"),
                (up(p, 1), "up"),
                (to(p, 3, 1), "west"),
            ] {
                sides.push((name, if joined(self, q, name == "down") { "true" } else { "false" }));
            }
            self.set(p, &with("minecraft:chorus_plant", &sides));
        }
        true
    }

    fn alone(&mut self, p: Pos, but: Option<usize>) -> bool {
        (0..4).all(|side| Some(side) == but || self.air(to(p, side, 1)))
    }

    fn chorus_branch(&mut self, at: Pos, root: Pos, depth: i32, plants: &mut Vec<Pos>) {
        let plant = BlockState::new("minecraft:chorus_plant");
        let tall = self.draws.below(4) + 1 + i32::from(depth == 0);
        for y in 0..tall {
            let p = up(at, y + 1);
            if !self.alone(p, None) {
                return;
            }
            self.set(p, &plant);
            plants.push(p);
        }
        let mut branched = false;
        if depth < 4 {
            for _ in 0..self.draws.below(4) + i32::from(depth == 0) {
                let side = self.draws.side();
                let p = to(up(at, tall), side, 1);
                if (p[0] - root[0]).abs() < 8
                    && (p[2] - root[2]).abs() < 8
                    && self.air(p)
                    && self.air(up(p, -1))
                    && self.alone(p, Some((side + 2) % 4))
                {
                    branched = true;
                    self.set(p, &plant);
                    plants.push(p);
                    self.chorus_branch(p, root, depth + 1, plants);
                }
            }
        }
        if !branched {
            let end = up(at, tall);
            plants.retain(|p| *p != end);
            self.set(end, &with("minecraft:chorus_flower", &[("age", "5")]));
        }
    }
}

/// The four columns of a trunk two blocks wide, its corner first.
const WIDE: [[i32; 2]; 4] = [[0, 0], [1, 0], [1, 1], [0, 1]];

/// What a large tree's round layers leave out.
fn round(_: &mut Growth<'_>, x: i32, z: i32, r: i32) -> bool {
    x + z >= 7 || x * x + z * z > r * r
}

/// How far boughs of a large oak reach at a height; negative where it has none.
fn bough_reach(height: i32, y: i32) -> f64 {
    let (h, y) = (f64::from(height), f64::from(y));
    if y < h * 0.3 {
        return -1.0;
    }
    let half = h / 2.0;
    let off = half - y;
    if off == 0.0 {
        half * 0.5
    } else if off.abs() >= half {
        0.0
    } else {
        (half * half - off * off).sqrt() * 0.5
    }
}

fn with(name: &str, properties: &[(&str, &str)]) -> BlockState {
    BlockState {
        name: name.to_owned(),
        properties: properties.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::Selection;

    const DV: i32 = 5023;

    /// Grass at y 0 over dirt, all of it known, the region its whole width from y -2 to `top`.
    fn meadow(side: i32, top: i32) -> Blocks {
        let mut b = Blocks::new([-12, -16, -12], [side + 12, top + 40, side + 12], DV);
        let grass = b.intern(&BlockState::new("minecraft:grass_block"));
        let dirt = b.intern(&BlockState::new("minecraft:dirt"));
        b.known.fill(true);
        for x in -12..=side + 12 {
            for z in -12..=side + 12 {
                for y in -16..=0 {
                    let i = b.slot([x, y, z]).unwrap();
                    b.states[i] = if y == 0 { grass } else { dirt };
                }
                for y in -2..=top {
                    let i = b.slot([x, y, z]).unwrap();
                    b.inside[i] = (0..side).contains(&x) && (0..side).contains(&z);
                }
            }
        }
        b
    }

    fn woods(kinds: &[Kind], density: f64, single: bool) -> Forest {
        let ground = Region::Box(Selection { min: [0; 3], max: [0; 3] });
        Forest { kinds: kinds.to_vec(), density, seed: 3, ground, single }
    }

    fn put(b: &mut Blocks, p: Pos, name: &str) {
        let s = b.intern(&name.parse::<BlockState>().unwrap());
        let i = b.slot(p).unwrap();
        b.states[i] = s;
    }

    #[test]
    fn every_kind_grows_and_no_leaf_is_left_to_decay() {
        for info in &KINDS {
            let grown: Vec<_> = (0..40).filter_map(|seed| sample(info.kind, seed, DV)).collect();
            assert!(grown.len() >= 25, "{}: {} of 40", info.id, grown.len());
            for tree in &grown {
                // Azaleas and mangroves scatter leaves that may hang free, in the game too.
                if matches!(info.kind, Kind::Azalea | Kind::Mangrove | Kind::TallMangrove) {
                    continue;
                }
                let alone = tree.iter().filter(|(_, s)| s.property("distance") == Some("7")).count();
                assert_eq!(alone, 0, "{}: leaves too far from a log", info.id);
            }
            assert_eq!(sample(info.kind, 5, DV), sample(info.kind, 5, DV), "the same seed, the same tree");
        }
    }

    #[test]
    fn a_kind_is_there_only_in_versions_with_its_blocks() {
        assert!(Kind::Oak.in_version(1631) && !Kind::Cherry.in_version(2586));
        assert!(Kind::Cherry.in_version(3465) && Kind::YellowPoplar.in_version(DV));
        for info in &KINDS {
            assert!(info.kind.in_version(DV), "{}", info.id);
            assert_eq!(Kind::parse(info.id), Some(info.kind));
        }
    }

    #[test]
    fn a_forest_keeps_off_stone_and_roofs_and_out_of_what_is_built() {
        let mut b = meadow(40, 3);
        // A path of stone, and a roof of planks over a corner, its floor grass.
        for x in 0..40 {
            put(&mut b, [x, 0, 20], "minecraft:stone");
        }
        for x in 0..10 {
            for z in 0..10 {
                put(&mut b, [x, 4, z], "minecraft:oak_planks");
            }
        }
        let planted = forest(&woods(&[Kind::Oak, Kind::Birch], 0.2, false), &mut b);
        let trunks: Vec<Pos> =
            planted.blocks.iter().filter(|(p, s)| p[1] == 1 && class_of(s).log).map(|(p, _)| *p).collect();
        assert!((10..=160).contains(&trunks.len()), "{} trees", trunks.len());
        let kinds: std::collections::HashSet<&str> =
            planted.blocks.iter().filter(|(_, s)| class_of(s).log).map(|(_, s)| s.name.as_str()).collect();
        assert_eq!(kinds.len(), 2, "both kinds");
        for p in &trunks {
            assert_ne!(p[2], 20, "none on the path");
            assert!(p[0] >= 10 || p[2] >= 10, "none under the roof");
        }
        let built = planted
            .blocks
            .iter()
            .find(|(p, _)| p[1] == 4 && (0..10).contains(&p[0]) && (0..10).contains(&p[2]));
        assert_eq!(built, None, "the roof is whole");
        let far = planted.blocks.iter().filter(|(_, s)| class_of(s).leaves);
        assert!(far.clone().count() > 300 && far.clone().all(|(_, s)| s.property("distance") != Some("7")));
    }

    #[test]
    fn no_tree_reaches_into_what_the_game_has_not_made() {
        let mut b = meadow(20, 3);
        for x in 10..=32 {
            for z in -12..=32 {
                for y in -16..=43 {
                    let i = b.slot([x, y, z]).unwrap();
                    b.known[i] = false;
                }
            }
        }
        let planted = forest(&woods(&[Kind::Oak], 0.3, false), &mut b);
        let logs = planted.blocks.iter().filter(|(_, s)| class_of(s).log).count();
        assert!(logs > 8 && planted.blocks.iter().all(|(p, _)| p[0] < 10), "{logs} logs");
    }

    #[test]
    fn one_tree_grows_where_it_is_asked_for_and_takes_the_grass_there() {
        let mut b = meadow(1, 0);
        put(&mut b, [0, 0, 0], "minecraft:stone");
        put(&mut b, [0, 1, 0], "minecraft:tall_grass[half=lower]");
        put(&mut b, [0, 2, 0], "minecraft:tall_grass[half=upper]");
        let one = forest(&woods(&[Kind::Oak], 0.0, true), &mut b);
        let at = |p: Pos| one.blocks.iter().find(|(q, _)| *q == p).map(|(_, s)| s.name.as_str());
        assert_eq!(at([0, 1, 0]), Some("minecraft:oak_log"));
        assert_eq!(at([0, 2, 0]), Some("minecraft:oak_log"), "no half of the tall grass left");
        assert_eq!(at([0, 0, 0]), None, "the stone stays");
    }
}
