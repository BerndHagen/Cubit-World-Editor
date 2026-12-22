//! The shapes blocks take from the blocks beside them: fences, panes and
//! walls that join, the corners of stairs, where redstone and tripwire lead,
//! double chests, the blocks fire clings to.
//!
//! The game works these out as a block is placed or its neighbours change,
//! and since 1.13 stores them (Bedrock since some way into 1.26). An older
//! world does not say them: there each fence would stand as a post alone.
//! [`settled`] gives a block the shape the game gives it, by the rules of the
//! game's code and what that code says of each state's sides
//! (`data/5023.sides.txt`, `tools/registry/sides.mjs`).
//!
//! It reads the blocks around as they are stored: what one needs of
//! another's shape (a stair's corner beside a fence, the wall on a wall) is
//! worked out on the way.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::OnceLock;

use cubit_chunk::BlockState;

use crate::{Collision, RENAMES, block_tag, collision, complete};

/// The horizontal directions clockwise, each with its step along x and z.
const AROUND: [(&str, i32, i32); 4] = [("north", 0, -1), ("east", 1, 0), ("south", 0, 1), ("west", -1, 0)];

/// The bits of the table, as `tools/registry/java/cubit/tools/Sides.java` sets them.
const STURDY_UP: u16 = 1 << 4;
const COVERS_POST: u16 = 1 << 5;
const COVERS_NORTH: u16 = 1 << 6;
const CONDUCTOR: u16 = 1 << 10;
const SIGNAL: u16 = 1 << 11;
const JOINS_NOTHING: u16 = 1 << 12;
const BURNS: u16 = 1 << 13;

/// The version whose blocks the table has.
const TABLE_VERSION: i32 = 5023;
/// Walls have arms of two heights and redstone runs straight on since 20w06a, 1.16.
const WALL_HEIGHTS: i32 = 2504;

struct Entry {
    keys: Vec<&'static str>,
    by_values: HashMap<String, u16>,
    alone: u16,
}

fn table() -> &'static HashMap<&'static str, Entry> {
    static TABLE: OnceLock<HashMap<&'static str, Entry>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let bits = |t: &str| u16::from_str_radix(t, 16).unwrap_or(0);
        let line = |l: &'static str| {
            let (id, rest) = l.split_once(' ')?;
            let entry = match rest.split_once(' ') {
                None => Entry { keys: Vec::new(), by_values: HashMap::new(), alone: bits(rest) },
                Some((keys, values)) => Entry {
                    keys: keys.split(',').collect(),
                    by_values: values
                        .split(' ')
                        .filter_map(|v| v.rsplit_once(':'))
                        .map(|(v, b)| (v.to_owned(), bits(b)))
                        .collect(),
                    alone: 0,
                },
            };
            Some((id, entry))
        };
        include_str!("../data/5023.sides.txt")
            .lines()
            .filter(|l| !l.starts_with('#'))
            .filter_map(line)
            .collect()
    })
}

/// What a state is to the blocks beside it. One the table does not know,
/// such as a mod's, is as its collision has it.
fn sides(state: &BlockState, version: i32) -> u16 {
    let renamed = RENAMES.iter().find(|(old, _)| *old == state.name).map(|(_, new)| *new);
    let table = table();
    let Some(entry) = table.get(state.name.as_str()).or_else(|| renamed.and_then(|n| table.get(n))) else {
        return if collision(state, version) == Collision::Full { 0x7FF } else { 0 };
    };
    if entry.keys.is_empty() {
        return entry.alone;
    }
    let full = complete(state, TABLE_VERSION);
    let mut values = String::new();
    for k in &entry.keys {
        if !values.is_empty() {
            values.push(',');
        }
        // Before 1.16 a wall's arm was there or not.
        values.push_str(match full.property(k) {
            Some("true") if is_wall(&state.name) && *k != "up" => "low",
            Some("false") if is_wall(&state.name) && *k != "up" => "none",
            v => v.unwrap_or(""),
        });
    }
    entry.by_values.get(&values).copied().unwrap_or(0)
}

fn is_wall(name: &str) -> bool {
    name.ends_with("_wall")
}

fn is_fence(name: &str) -> bool {
    name.ends_with("_fence")
}

fn is_gate(name: &str) -> bool {
    name.ends_with("_fence_gate")
}

fn is_pane(name: &str) -> bool {
    name.ends_with("glass_pane") || name.ends_with("_bars")
}

fn is_stairs(name: &str) -> bool {
    name.ends_with("_stairs")
}

fn is_chest(name: &str) -> bool {
    matches!(name, "minecraft:chest" | "minecraft:trapped_chest")
}

/// Whether a block's shape may depend on those beside it: the others
/// [`settled`] leaves as they are.
pub fn joins(name: &str) -> bool {
    is_fence(name)
        || is_pane(name)
        || is_wall(name)
        || is_stairs(name)
        || is_gate(name)
        || is_chest(name)
        || matches!(
            name,
            "minecraft:redstone_wire"
                | "minecraft:tripwire"
                | "minecraft:repeater"
                | "minecraft:chorus_plant"
                | "minecraft:grass_block"
                | "minecraft:podzol"
                | "minecraft:mycelium"
                | "minecraft:pumpkin_stem"
                | "minecraft:melon_stem"
                | "minecraft:fire"
        )
}

/// The blocks of a world, each with every property; `None` where there are none.
pub type Blocks<'a> = dyn Fn([i32; 3]) -> Option<&'a BlockState> + 'a;

/// Whose rules a world's blocks join by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rules {
    /// The data version of the form its blocks are read in.
    pub version: i32,
    /// A Java world of before 1.13, which says no double chest and no fruit
    /// on a stem either.
    pub flattened: bool,
    /// Bedrock's, read as Java's: a wall has a post where four arms meet.
    pub bedrock: bool,
}

/// The shape the block at a place takes from those around it; `None` where
/// it has it already.
pub fn settled(blocks: &Blocks<'_>, at: [i32; 3], rules: Rules) -> Option<BlockState> {
    let state = blocks(at)?;
    let Rules { version, flattened, bedrock } = rules;
    match (View { blocks, version, flattened, bedrock }).shaped(at, state) {
        Cow::Owned(s) if s != *state => Some(s),
        _ => None,
    }
}

#[derive(Clone, Copy)]
struct View<'b, 'a> {
    blocks: &'b Blocks<'a>,
    version: i32,
    flattened: bool,
    bedrock: bool,
}

fn facing(state: &BlockState) -> Option<usize> {
    let f = state.property("facing")?;
    AROUND.iter().position(|(n, ..)| *n == f)
}

fn step([x, y, z]: [i32; 3], way: usize) -> [i32; 3] {
    let (_, dx, dz) = AROUND[way % 4];
    [x + dx, y, z + dz]
}

fn up([x, y, z]: [i32; 3]) -> [i32; 3] {
    [x, y + 1, z]
}

fn down([x, y, z]: [i32; 3]) -> [i32; 3] {
    [x, y - 1, z]
}

fn with(state: &BlockState, changes: &[(&str, &str)]) -> BlockState {
    let mut s = state.clone();
    for (key, value) in changes {
        match s.properties.iter_mut().find(|(k, _)| k == key) {
            Some((_, v)) if v != value => (*value).clone_into(v),
            Some(_) => {}
            None => s.properties.push(((*key).to_owned(), (*value).to_owned())),
        }
    }
    s
}

fn yes(b: bool) -> &'static str {
    if b { "true" } else { "false" }
}

impl<'a> View<'_, 'a> {
    fn raw(&self, at: [i32; 3]) -> Option<&'a BlockState> {
        (self.blocks)(at)
    }

    fn named(&self, at: [i32; 3], is: impl Fn(&str) -> bool) -> bool {
        self.raw(at).is_some_and(|s| is(&s.name))
    }

    /// What the block at a place is to those beside it, in the shape it has.
    fn sides(&self, at: [i32; 3]) -> u16 {
        let Some(state) = self.raw(at) else { return 0 };
        // Of all that join only stairs have sides that hold another.
        if is_stairs(&state.name) {
            return sides(&self.stairs(at, state), self.version);
        }
        sides(state, self.version)
    }

    /// Whether the block beside `at` that way holds what joins it, with its side towards it.
    fn holds(&self, at: [i32; 3], way: usize) -> bool {
        let bits = self.sides(step(at, way));
        bits & JOINS_NOTHING == 0 && bits & (1 << ((way + 2) % 4)) != 0
    }

    /// Whether a fence gate stands beside `at` that way, its ends towards it.
    fn gate_end(&self, at: [i32; 3], way: usize) -> bool {
        let beside = self.raw(step(at, way));
        beside.is_some_and(|s| is_gate(&s.name) && facing(s).is_some_and(|f| f % 2 != way % 2))
    }

    fn shaped<'s>(&self, at: [i32; 3], state: &'s BlockState) -> Cow<'s, BlockState> {
        let name = state.name.as_str();
        let four = |joined: [bool; 4]| {
            let each: Vec<(&str, &str)> =
                AROUND.iter().zip(joined).map(|((way, ..), j)| (*way, yes(j))).collect();
            Cow::Owned(with(state, &each))
        };
        if is_stairs(name) {
            return Cow::Owned(self.stairs(at, state));
        }
        if is_fence(name) {
            let nether = name == "minecraft:nether_brick_fence";
            let same = |n: &str| is_fence(n) && (n == "minecraft:nether_brick_fence") == nether;
            return four(
                [0, 1, 2, 3]
                    .map(|w| self.named(step(at, w), same) || self.gate_end(at, w) || self.holds(at, w)),
            );
        }
        if is_pane(name) {
            let other = |n: &str| is_pane(n) || is_wall(n);
            return four([0, 1, 2, 3].map(|w| self.named(step(at, w), other) || self.holds(at, w)));
        }
        if is_wall(name) {
            return Cow::Owned(self.wall(at, state));
        }
        if is_gate(name) {
            let Some(f) = facing(state) else { return Cow::Borrowed(state) };
            let wall = self.named(step(at, f + 1), is_wall) || self.named(step(at, f + 3), is_wall);
            return Cow::Owned(with(state, &[("in_wall", yes(wall))]));
        }
        match name {
            "minecraft:redstone_wire" => Cow::Owned(self.wire(at, state)),
            "minecraft:tripwire" => four([0, 1, 2, 3].map(|w| {
                self.raw(step(at, w)).is_some_and(|s| {
                    s.name == "minecraft:tripwire"
                        || s.name == "minecraft:tripwire_hook" && facing(s) == Some((w + 2) % 4)
                })
            })),
            "minecraft:repeater" => {
                let Some(f) = facing(state) else { return Cow::Borrowed(state) };
                let locks = |w: usize| {
                    self.raw(step(at, w)).is_some_and(|s| {
                        matches!(s.name.as_str(), "minecraft:repeater" | "minecraft:comparator")
                            && s.property("powered") == Some("true")
                            && facing(s) == Some(w % 4)
                    })
                };
                Cow::Owned(with(state, &[("locked", yes(locks(f + 1) || locks(f + 3)))]))
            }
            "minecraft:chorus_plant" => {
                let plant = |n: &str| matches!(n, "minecraft:chorus_plant" | "minecraft:chorus_flower");
                let sides = four([0, 1, 2, 3].map(|w| self.named(step(at, w), plant)));
                let below = self.named(down(at), |n| plant(n) || n == "minecraft:end_stone");
                let above = self.named(up(at), plant);
                Cow::Owned(with(&sides, &[("down", yes(below)), ("up", yes(above))]))
            }
            "minecraft:grass_block" | "minecraft:podzol" | "minecraft:mycelium" => {
                let snow = |n: &str| {
                    matches!(n, "minecraft:snow" | "minecraft:snow_block" | "minecraft:powder_snow")
                };
                Cow::Owned(with(state, &[("snowy", yes(self.named(up(at), snow)))]))
            }
            // On ground that holds or feeds it fire stands; elsewhere it clings to what burns around it.
            "minecraft:fire" => {
                let burns = |p: [i32; 3]| self.sides(p) & BURNS != 0;
                let ground = self.sides(down(at)) & (STURDY_UP | BURNS) != 0;
                let sides = four([0, 1, 2, 3].map(|w| !ground && burns(step(at, w))));
                Cow::Owned(with(&sides, &[("up", yes(!ground && burns(up(at))))]))
            }
            _ if self.flattened && is_chest(name) => {
                let Some(f) = facing(state).filter(|_| state.property("type") == Some("single")) else {
                    return Cow::Borrowed(state);
                };
                let half = |w: usize| {
                    self.raw(step(at, w)).is_some_and(|s| s.name == state.name && facing(s) == Some(f))
                };
                match (half(f + 1), half(f + 3)) {
                    (true, _) => Cow::Owned(with(state, &[("type", "left")])),
                    (_, true) => Cow::Owned(with(state, &[("type", "right")])),
                    _ => Cow::Borrowed(state),
                }
            }
            "minecraft:pumpkin_stem" | "minecraft:melon_stem" if self.flattened => {
                let kind = name.trim_start_matches("minecraft:").trim_end_matches("_stem");
                let fruit = |n: &str| n.strip_prefix("minecraft:") == Some(kind);
                let ripe = state.property("age") == Some("7");
                let to = (0..4).find(|w| ripe && self.named(step(at, *w), fruit));
                let Some(way) = to else { return Cow::Borrowed(state) };
                let attached = BlockState::new(format!("minecraft:attached_{kind}_stem"));
                Cow::Owned(with(&attached, &[("facing", AROUND[way].0)]))
            }
            _ => Cow::Borrowed(state),
        }
    }

    /// A stair's corner, from the stairs before and behind it.
    fn stairs(&self, at: [i32; 3], state: &BlockState) -> BlockState {
        let Some(f) = facing(state) else { return state.clone() };
        let half = state.property("half");
        // The way other stairs of its half face across it.
        let across = |way: usize| {
            let s = self.raw(step(at, way)).filter(|s| is_stairs(&s.name) && s.property("half") == half)?;
            facing(s).filter(|o| o % 2 != f % 2)
        };
        // Not where the stairs beside go on as this one does.
        let free = |way: usize| {
            !self
                .raw(step(at, way))
                .is_some_and(|s| is_stairs(&s.name) && s.property("half") == half && facing(s) == Some(f))
        };
        let left = (f + 3) % 4;
        let shape = if let Some(o) = across(f).filter(|o| free(o + 2)) {
            if o == left { "outer_left" } else { "outer_right" }
        } else if let Some(o) = across(f + 2).filter(|o| free(*o)) {
            if o == left { "inner_left" } else { "inner_right" }
        } else {
            "straight"
        };
        with(state, &[("shape", shape)])
    }

    fn wall(&self, at: [i32; 3], state: &BlockState) -> BlockState {
        let joined = [0, 1, 2, 3].map(|w| {
            self.named(step(at, w), |n| is_wall(n) || is_pane(n)) || self.gate_end(at, w) || self.holds(at, w)
        });
        let [n, e, s, w] = joined;
        let above = self.raw(up(at));
        if self.version < WALL_HEIGHTS {
            let straight = (n && s && !e && !w) || (e && w && !n && !s);
            let covered = above.is_some_and(|a| !a.name.ends_with("air"));
            let mut each: Vec<(&str, &str)> =
                AROUND.iter().zip(joined).map(|((way, ..), j)| (*way, yes(j))).collect();
            each.push(("up", yes(!straight || covered)));
            return with(state, &each);
        }
        // What stands on it as it is stored: the game shapes the blocks of a
        // section from the bottom up, so the one above is not shaped yet.
        let covers = above.map_or(0, |a| sides(a, self.version));
        let arms: [&str; 4] = [0, 1, 2, 3].map(|i| match (joined[i], covers & (COVERS_NORTH << i) != 0) {
            (false, _) => "none",
            (true, false) => "low",
            (true, true) => "tall",
        });
        let tall = |i: usize| arms[i] == "tall" && arms[i + 2] == "tall";
        let posted = |a: &BlockState| is_wall(&a.name) && a.property("up") == Some("true");
        // Bedrock puts a post where four arms meet too.
        let crossing = self.bedrock && n && e;
        let post = if above.is_some_and(posted) || n != s || e != w || !(n || e) || crossing {
            true
        } else if tall(0) || tall(1) {
            false
        } else {
            covers & COVERS_POST != 0
                || above.is_some_and(|a| {
                    block_tag("wall_post_override", self.version).is_some_and(|t| t.contains(a.name.as_str()))
                })
        };
        let mut each: Vec<(&str, &str)> = AROUND.iter().zip(arms).map(|((way, ..), a)| (*way, a)).collect();
        each.push(("up", yes(post)));
        with(state, &each)
    }

    /// Where a redstone wire leads: beside it, and over edges up and down.
    fn wire(&self, at: [i32; 3], state: &BlockState) -> BlockState {
        let takes = |p: [i32; 3], way: Option<usize>| {
            self.raw(p).is_some_and(|s| match s.name.as_str() {
                "minecraft:redstone_wire" => true,
                "minecraft:repeater" => way.zip(facing(s)).is_some_and(|(w, f)| w % 2 == f % 2),
                "minecraft:observer" => way.is_some() && way == facing(s),
                _ => way.is_some() && sides(s, self.version) & SIGNAL != 0,
            })
        };
        let climbs = self.sides(up(at)) & CONDUCTOR == 0;
        let mut to = [0, 1, 2, 3].map(|w| {
            let beside = step(at, w);
            let stands = self.sides(beside) & STURDY_UP != 0
                || self.named(beside, |n| n == "minecraft:hopper" || n.ends_with("_trapdoor"));
            if climbs && stands && takes(up(beside), None) {
                return if self.sides(beside) & (1 << ((w + 2) % 4)) != 0 { "up" } else { "side" };
            }
            let falls = self.sides(beside) & CONDUCTOR == 0 && takes(down(beside), None);
            if takes(beside, Some(w)) || falls { "side" } else { "none" }
        });
        // A wire joined on one side alone runs straight on since 1.16, and
        // one joined to nothing is a cross, where the game shapes it.
        if self.version >= WALL_HEIGHTS {
            let [n, e, s, w] = to.map(|t| t != "none");
            for (i, open) in
                [(0, !n && !e && !w), (1, !e && !n && !s), (2, !s && !e && !w), (3, !w && !n && !s)]
            {
                if open {
                    to[i] = "side";
                }
            }
        }
        let each: Vec<(&str, &str)> = AROUND.iter().zip(to).map(|((way, ..), t)| (*way, t)).collect();
        with(state, &each)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i32 = TABLE_VERSION;
    const THEN: i32 = 1631;

    /// The block at the middle of those given, settled.
    fn middle(version: i32, all: &[([i32; 3], &str)]) -> BlockState {
        let map: HashMap<[i32; 3], BlockState> =
            all.iter().map(|(p, s)| (*p, complete(&s.parse().unwrap(), version).into_owned())).collect();
        let get = |p: [i32; 3]| map.get(&p);
        settled(&get, [0; 3], Rules { version, flattened: version == THEN, bedrock: false })
            .unwrap_or_else(|| map[&[0; 3]].clone())
    }

    fn sides_of(s: &BlockState) -> [&str; 4] {
        ["north", "east", "south", "west"].map(|k| s.property(k).unwrap())
    }

    #[test]
    fn fences_join_fences_gates_and_whole_sides() {
        let f = middle(
            THEN,
            &[
                ([0, 0, 0], "oak_fence"),
                ([0, 0, -1], "birch_fence"),
                ([1, 0, 0], "stone"),
                ([0, 0, 1], "oak_leaves"),
                ([-1, 0, 0], "nether_brick_fence"),
            ],
        );
        assert_eq!(sides_of(&f), ["true", "true", "false", "false"]);
        let gates = [
            ([0, 0, 0], "oak_fence"),
            ([1, 0, 0], "oak_fence_gate[facing=north]"),
            ([0, 0, 1], "oak_fence_gate[facing=north]"),
        ];
        assert_eq!(sides_of(&middle(THEN, &gates)), ["false", "true", "false", "false"]);
        // The back of a stair holds it, its front does not; a top slab neither.
        let stairs = [
            ([0, 0, 0], "oak_fence"),
            ([1, 0, 0], "oak_stairs[facing=west]"),
            ([-1, 0, 0], "oak_stairs[facing=west]"),
            ([0, 0, 1], "stone_slab[type=top]"),
        ];
        assert_eq!(sides_of(&middle(NOW, &stairs)), ["false", "true", "false", "false"]);
        assert!(
            settled(&|_| None, [0; 3], Rules { version: NOW, flattened: false, bedrock: false }).is_none()
        );
    }

    #[test]
    fn panes_join_panes_bars_and_walls() {
        let p = [
            ([0, 0, 0], "glass_pane"),
            ([0, 0, -1], "iron_bars"),
            ([0, 0, 1], "cobblestone_wall"),
            ([1, 0, 0], "oak_fence"),
            ([-1, 0, 0], "glass"),
        ];
        assert_eq!(sides_of(&middle(NOW, &p)), ["true", "false", "true", "true"]);
    }

    #[test]
    fn stairs_turn_corners() {
        let shape = |all: &[([i32; 3], &str)]| middle(NOW, all).property("shape").unwrap().to_owned();
        let own = ([0, 0, 0], "oak_stairs[facing=north]");
        assert_eq!(shape(&[own, ([0, 0, -1], "stone_stairs[facing=east]")]), "outer_right");
        assert_eq!(shape(&[own, ([0, 0, -1], "stone_stairs[facing=west]")]), "outer_left");
        assert_eq!(shape(&[own, ([0, 0, 1], "stone_stairs[facing=east]")]), "inner_right");
        assert_eq!(shape(&[own, ([0, 0, 1], "stone_stairs[facing=east,half=top]")]), "straight");
        // Stairs going on beside it keep it straight.
        let on = [own, ([0, 0, -1], "stone_stairs[facing=east]"), ([-1, 0, 0], "oak_stairs[facing=north]")];
        assert_eq!(shape(&on), "straight");
    }

    #[test]
    fn walls_have_posts_and_tall_arms() {
        let row = [([0, 0, 0], "cobblestone_wall"), ([1, 0, 0], "cobblestone_wall"), ([-1, 0, 0], "stone")];
        let s = middle(NOW, &row);
        assert_eq!((sides_of(&s), s.property("up")), (["none", "low", "none", "low"], Some("false")));
        let under = [row[0], row[1], row[2], ([0, 1, 0], "stone")];
        let s = middle(NOW, &under);
        assert_eq!((sides_of(&s), s.property("up")), (["none", "tall", "none", "tall"], Some("false")));
        let s = middle(THEN, &under);
        assert_eq!((sides_of(&s), s.property("up")), (["false", "true", "false", "true"], Some("true")));
        let torch = [row[0], row[1], row[2], ([0, 1, 0], "torch")];
        assert_eq!(middle(NOW, &torch).property("up"), Some("true"));
    }

    #[test]
    fn redstone_leads_beside_up_and_down() {
        let w = [
            ([0, 0, 0], "redstone_wire"),
            ([1, 0, 0], "stone"),
            ([1, 1, 0], "redstone_wire"),
            ([-1, -1, 0], "redstone_wire"),
            ([0, 0, 1], "repeater[facing=east]"),
        ];
        assert_eq!(sides_of(&middle(NOW, &w)), ["none", "up", "none", "side"]);
        let one = [([0, 0, 0], "redstone_wire"), ([1, 0, 0], "redstone_torch")];
        assert_eq!(sides_of(&middle(NOW, &one)), ["none", "side", "none", "side"]);
        assert_eq!(sides_of(&middle(THEN, &one)), ["none", "side", "none", "none"]);
    }

    #[test]
    fn old_double_chests_and_stems() {
        let c = [([0, 0, 0], "chest[facing=north]"), ([1, 0, 0], "chest[facing=north]")];
        assert_eq!(middle(THEN, &c).property("type"), Some("left"));
        assert_eq!(middle(NOW, &c).property("type"), Some("single"), "newer worlds say it");
        let other = [c[0], ([1, 0, 0], "trapped_chest[facing=north]")];
        assert_eq!(middle(THEN, &other).property("type"), Some("single"));
        let s = middle(THEN, &[([0, 0, 0], "melon_stem[age=7]"), ([0, 0, 1], "melon")]);
        assert_eq!(s, "minecraft:attached_melon_stem[facing=south]".parse().unwrap());
    }

    #[test]
    fn fire_clings_to_what_burns() {
        let wall =
            [([0, 0, 0], "fire"), ([1, 0, 0], "oak_planks"), ([0, 0, 1], "stone"), ([0, 1, 0], "oak_log")];
        let f = middle(THEN, &wall);
        assert_eq!((sides_of(&f), f.property("up")), (["false", "true", "false", "false"], Some("true")));
        // On sturdy ground, and on ground that burns, it stands.
        for ground in ["netherrack", "oak_leaves"] {
            let f = middle(THEN, &[wall[0], wall[1], wall[3], ([0, -1, 0], ground)]);
            assert_eq!((sides_of(&f), f.property("up")), (["false"; 4], Some("false")), "{ground}");
        }
    }

    #[test]
    fn every_block_that_joins_is_known() {
        for name in crate::blocks(NOW).keys().filter(|n| joins(n)) {
            assert!(table().contains_key(name), "{name}");
        }
    }
}
