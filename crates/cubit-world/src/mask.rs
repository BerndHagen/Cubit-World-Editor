//! Masks: which blocks an operation may change, in WorldEdit's mask
//! language (<https://worldedit.enginehub.org/en/latest/usage/general/masks/>).
//!
//! Masks separated by spaces must all match; masks separated by commas,
//! any of them. `!` before a mask matches what it does not.
//!
//! | Mask | Matches |
//! |---|---|
//! | `stone`, `oak_log[axis=y]` | the block, with the properties given (others any) |
//! | `##logs` | a block of the tag, as the world's game version has it |
//! | `#existing` | any block but air (air, cave air, void air) |
//! | `#solid` | a block that stops movement |
//! | `#fullcube` | a block whose collision is a whole cube |
//! | `#surface`, `#exposed` | a block that is not air with air on a face |
//! | `>mask` | a block above one the mask matches |
//! | `<mask` | a block below one the mask matches |
//! | `~mask` | a block beside, above or below one the mask matches |
//! | `%50` | half the blocks, by their position |
//! | `$plains` | a block in the biome |
//! | `^[open=false]` | a block whose properties named are those values, or that lacks them |
//! | `^=[open=false]` | a block whose properties named are those values |
//! | `#region`, `#selection`, `#sel` | the blocks of the selection |
//! | `#dregion`, `#dselection`, `#dsel` | the same, for a mask that is kept: of the selection as it is later on |
//! | `#clipboard`, `#copy` | a block as the copy has it at its place, where it was copied; beyond the copy, air |
//! | `=y<64` | where the expression of x, y and z is above 0; it takes the rest of the text |
//!
//! A list may have spaces around its commas. Names of other namespaces than
//! `minecraft:` are taken as written, as the game's tables do not hold them.
//!
//! Masks are matched against the world as it is before the operation, so
//! an operation's own blocks never change what its mask matches. `%` picks
//! by position, the same blocks each time, so a preview shows what the
//! apply does.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::{Arc, RwLock};

use cubit_chunk::BlockState;

use crate::clipboard::Clipboard;
use crate::expr::{Expr, Seen};
use crate::region::{ChunkTest, Region};

/// The blocks around the one a mask is matched at: the world as it is
/// before the operation, staged edits included.
pub trait Around {
    /// The block at a position, with every property; `None` where no chunk
    /// or section holds one.
    fn block(&self, at: [i32; 3]) -> Option<BlockState>;
    /// The biome at a position, by name; `None` where the chunk keeps none.
    fn biome(&self, at: [i32; 3]) -> Option<String>;
}

/// Nothing around: for masks that look only at the block itself.
#[derive(Clone, Copy, Debug)]
pub struct Alone;

impl Around for Alone {
    fn block(&self, _: [i32; 3]) -> Option<BlockState> {
        None
    }
    fn biome(&self, _: [i32; 3]) -> Option<String> {
        None
    }
}

/// Why a mask's text is not a mask.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MaskError(pub String);

impl fmt::Display for MaskError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for MaskError {}

fn fail<T>(why: impl Into<String>) -> Result<T, MaskError> {
    Err(MaskError(why.into()))
}

/// What a mask may name beside blocks.
#[derive(Clone, Debug, Default)]
pub struct Named {
    /// What is selected as the mask is read: `#region`.
    pub region: Option<Region>,
    /// What is selected as the mask is used: `#dregion`.
    pub region_now: Option<Region>,
    /// What was copied, in the form of the world's version: `#clipboard`.
    pub clipboard: Option<Arc<Clipboard>>,
}

type Tests = HashMap<(i32, i32), Arc<ChunkTest>>;

/// A region with its tests, each made once for the many blocks of a chunk.
#[derive(Clone, Debug)]
struct Selected {
    region: Arc<Region>,
    tests: Arc<RwLock<Tests>>,
}

impl PartialEq for Selected {
    fn eq(&self, other: &Self) -> bool {
        self.region == other.region
    }
}

impl Selected {
    fn contains(&self, p: [i32; 3]) -> bool {
        if let Region::Box(s) = &*self.region {
            return (0..3).all(|i| (s.min[i]..=s.max[i]).contains(&p[i]));
        }
        let key = (p[0].div_euclid(16), p[2].div_euclid(16));
        let known = self.tests.read().unwrap_or_else(std::sync::PoisonError::into_inner).get(&key).cloned();
        let test = known.unwrap_or_else(|| {
            let made = Arc::new(self.region.chunk_test(key.0, key.1));
            let mut tests = self.tests.write().unwrap_or_else(std::sync::PoisonError::into_inner);
            tests.entry(key).or_insert(made).clone()
        });
        test.contains(p)
    }
}

/// Which blocks an operation may change.
#[derive(Clone, Debug, PartialEq)]
pub struct Mask {
    node: Node,
    /// The game version tags and collisions are taken from.
    data_version: i32,
}

#[derive(Clone, Debug, PartialEq)]
enum Node {
    /// A block, matching the properties it gives.
    State(BlockState),
    /// The blocks of a tag.
    Names(HashSet<String>),
    Existing,
    Solid,
    FullCube,
    Surface,
    /// Properties that must have these values where the block has them
    /// (`strict`: and that it must have).
    Properties {
        values: Vec<(String, String)>,
        strict: bool,
    },
    Biome(String),
    /// A share of the blocks, in millionths, picked by position and `salt`.
    Random {
        millionths: u32,
        salt: u64,
    },
    /// The block at an offset matches.
    Offset([i32; 3], Box<Node>),
    /// A block beside, above or below matches.
    Adjacent(Box<Node>),
    Not(Box<Node>),
    All(Vec<Node>),
    Any(Vec<Node>),
    Expression(Expr),
    Region(Selected),
    /// The block is the copy's at that place of the world it was copied from.
    Clipboard(Arc<Clipboard>),
}

const NEIGHBOURS: [[i32; 3]; 6] = [[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]];

fn is_air(b: &BlockState) -> bool {
    matches!(b.name.as_str(), "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air")
}

fn add([a, b, c]: [i32; 3], [d, e, f]: [i32; 3]) -> [i32; 3] {
    [a + d, b + e, c + f]
}

/// A number from 0 to 1 for a position, the same each time.
#[allow(clippy::cast_precision_loss)]
pub(crate) fn position_noise([x, y, z]: [i32; 3], salt: u64) -> f64 {
    let mut h = salt
        ^ (u64::from(x.cast_unsigned())).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (u64::from(y.cast_unsigned())).wrapping_mul(0xC2B2_AE3D_27D4_EB4F)
        ^ (u64::from(z.cast_unsigned())).wrapping_mul(0x1656_67B1_9E37_79F9);
    h ^= h >> 30;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= h >> 27;
    h = h.wrapping_mul(0x94D0_49BB_1331_11EB);
    h ^= h >> 31;
    (h >> 11) as f64 / (1u64 << 53) as f64
}

impl Mask {
    /// Any of the blocks, each matching the properties it gives.
    pub fn new(states: Vec<BlockState>) -> Self {
        Self { node: Node::Any(states.into_iter().map(Node::State).collect()), data_version: 0 }
    }

    /// A mask from its text, for a world at `data_version`, whose blocks,
    /// tags and biomes it may name.
    pub fn parse(text: &str, data_version: i32) -> Result<Self, MaskError> {
        Self::parse_with(text, data_version, &Named::default())
    }

    /// The same, for a mask that may name the selection and the copy.
    pub fn parse_with(text: &str, data_version: i32, named: &Named) -> Result<Self, MaskError> {
        let mut parser = Parser { data_version, salt: 0, named };
        let node = parser.all(text.trim())?;
        Ok(Self { node, data_version })
    }

    /// A mask matching where any of `masks` match.
    pub fn any(masks: Vec<Mask>) -> Self {
        let data_version = masks.iter().map(|m| m.data_version).max().unwrap_or(0);
        Self { node: Node::Any(masks.into_iter().map(|m| m.node).collect()), data_version }
    }

    /// A mask matching where all of `masks` match.
    pub fn all(masks: Vec<Mask>) -> Self {
        let data_version = masks.iter().map(|m| m.data_version).max().unwrap_or(0);
        Self { node: Node::All(masks.into_iter().map(|m| m.node).collect()), data_version }
    }

    /// Whether the mask looks at the block alone: then [`Mask::matches`]
    /// decides it, and a palette can be matched once for all its blocks.
    pub fn by_state(&self) -> bool {
        self.node.by_state()
    }

    /// How far beside a block the mask looks: 1 for `~`, `#surface` and an
    /// expression that asks for blocks, which may lie anywhere; else 0.
    pub fn reach(&self) -> i32 {
        self.node.reach()
    }

    /// Whether the mask matches a block, with every property, by itself.
    /// For a mask that looks around the block or at its position
    /// ([`Mask::by_state`] false) use [`Mask::matches_at`]: here such parts
    /// match nothing.
    pub fn matches(&self, block: &BlockState) -> bool {
        self.node.matches(self, &Alone, None, block)
    }

    /// Whether the mask matches `block`, with every property, at `at`, with
    /// the blocks around it.
    pub fn matches_at(&self, around: &dyn Around, at: [i32; 3], block: &BlockState) -> bool {
        self.node.matches(self, around, Some(at), block)
    }
}

impl Node {
    fn by_state(&self) -> bool {
        match self {
            Self::State(_)
            | Self::Names(_)
            | Self::Existing
            | Self::Solid
            | Self::FullCube
            | Self::Properties { .. } => true,
            Self::Not(n) => n.by_state(),
            Self::All(v) | Self::Any(v) => v.iter().all(Node::by_state),
            Self::Surface
            | Self::Biome(_)
            | Self::Random { .. }
            | Self::Offset(..)
            | Self::Adjacent(_)
            | Self::Region(_)
            | Self::Clipboard(_)
            | Self::Expression(_) => false,
        }
    }

    fn reach(&self) -> i32 {
        match self {
            Self::Surface => 1,
            Self::Expression(e) => i32::from(e.asks()),
            Self::Adjacent(n) => 1 + n.reach(),
            Self::Offset(_, n) | Self::Not(n) => n.reach(),
            Self::All(v) | Self::Any(v) => v.iter().map(Node::reach).max().unwrap_or(0),
            _ => 0,
        }
    }

    fn matches(&self, mask: &Mask, around: &dyn Around, at: Option<[i32; 3]>, block: &BlockState) -> bool {
        let looks = |node: &Node, d: [i32; 3]| {
            at.is_some_and(|p| {
                let q = add(p, d);
                around.block(q).is_some_and(|b| node.matches(mask, around, Some(q), &b))
            })
        };
        match self {
            Self::State(s) => {
                s.name == block.name
                    && s.properties.iter().all(|(k, v)| block.property(k) == Some(v.as_str()))
            }
            Self::Names(names) => names.contains(&block.name),
            Self::Existing => !is_air(block),
            Self::Solid => cubit_registry::collision(block, mask.data_version).blocks_movement(),
            Self::FullCube => {
                cubit_registry::collision(block, mask.data_version) == cubit_registry::Collision::Full
            }
            Self::Surface => {
                !is_air(block)
                    && at.is_some_and(|p| {
                        NEIGHBOURS.iter().any(|d| around.block(add(p, *d)).is_some_and(|b| is_air(&b)))
                    })
            }
            Self::Properties { values, strict } => values.iter().all(|(k, v)| match block.property(k) {
                Some(have) => have == v,
                None => !strict,
            }),
            Self::Biome(name) => at.and_then(|p| around.biome(p)).is_some_and(|b| &b == name),
            Self::Random { millionths, salt } => {
                at.is_some_and(|p| position_noise(p, *salt) * 1_000_000.0 < f64::from(*millionths))
            }
            Self::Offset(d, n) => looks(n, *d),
            Self::Adjacent(n) => NEIGHBOURS.iter().any(|d| looks(n, *d)),
            Self::Not(n) => !n.matches(mask, around, at, block),
            Self::All(v) => v.iter().all(|n| n.matches(mask, around, at, block)),
            Self::Any(v) => v.iter().any(|n| n.matches(mask, around, at, block)),
            Self::Expression(e) => at.is_some_and(|p| {
                let seen = Seen { around, version: mask.data_version, frame: None };
                e.eval_in(p, Some(seen)) > 0.0
            }),
            Self::Region(selected) => at.is_some_and(|p| selected.contains(p)),
            Self::Clipboard(copy) => at.is_some_and(|p| {
                let o = copy.origin();
                match copy.block([p[0] - o[0], p[1] - o[1], p[2] - o[2]]) {
                    Some(b) => b == block,
                    None => block.name == "minecraft:air",
                }
            }),
        }
    }
}

struct Parser<'a> {
    data_version: i32,
    /// Each `%` mask picks its own blocks.
    salt: u64,
    named: &'a Named,
}

/// Splits at `sep` outside brackets and parentheses.
fn split_outside(text: &str, sep: impl Fn(char) -> bool) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut start = 0;
    for (i, c) in text.char_indices() {
        match c {
            '[' | '(' => depth += 1,
            ']' | ')' => depth -= 1,
            c if depth == 0 && sep(c) => {
                out.push(&text[start..i]);
                start = i + c.len_utf8();
            }
            _ => {}
        }
    }
    out.push(&text[start..]);
    out
}

/// Where the first of the masks separated by spaces ends. A space beside a
/// comma parts a list's blocks (`stone, dirt`), not two masks.
fn term_end(text: &str) -> usize {
    let mut end = 0;
    for part in split_outside(text, char::is_whitespace) {
        let (before, part_end) = (&text[..end], end + part.len());
        let joined = part.is_empty() || before.trim_end().ends_with(',') || part.starts_with(',');
        if end > 0 && !joined {
            return before.trim_end().len();
        }
        // Past the part and the space after it.
        end = part_end + text[part_end..].chars().next().map_or(0, char::len_utf8);
    }
    text.trim_end().len()
}

impl Parser<'_> {
    /// Masks separated by spaces, an expression taking the rest of the text.
    fn all(&mut self, text: &str) -> Result<Node, MaskError> {
        if text.is_empty() {
            return fail("Name the blocks, such as stone or ##logs.");
        }
        let mut terms = Vec::new();
        let mut rest = text;
        while !rest.is_empty() {
            if let Some(expr) = rest.strip_prefix('=').or_else(|| expression_after_prefixes(rest)) {
                // `=` takes the rest of the text, prefixes before it included.
                let prefixes = &rest[..rest.len() - expr.len() - 1];
                terms.push(self.prefixed(prefixes, Node::Expression(condition(expr)?))?);
                break;
            }
            let end = term_end(rest);
            terms.push(self.term(&rest[..end])?);
            rest = rest[end..].trim_start();
        }
        Ok(if terms.len() == 1 { terms.remove(0) } else { Node::All(terms) })
    }

    /// Applies prefixes such as `!` and `>` to a node, the last one first.
    fn prefixed(&self, prefixes: &str, mut node: Node) -> Result<Node, MaskError> {
        for c in prefixes.chars().rev() {
            node = match c {
                '!' => Node::Not(Box::new(node)),
                '>' => Node::Offset([0, -1, 0], Box::new(node)),
                '<' => Node::Offset([0, 1, 0], Box::new(node)),
                '~' => Node::Adjacent(Box::new(node)),
                other => return fail(format!("\"{other}\" cannot come before an expression")),
            };
        }
        Ok(node)
    }

    /// One mask: prefixes, then blocks separated by commas.
    fn term(&mut self, text: &str) -> Result<Node, MaskError> {
        let mut chars = text.chars();
        let first = chars.next();
        let wrap = |n: Node, f: fn(Box<Node>) -> Node| f(Box::new(n));
        match first {
            Some('!') => Ok(wrap(self.term(chars.as_str())?, Node::Not)),
            // `>stone` matches blocks above stone: the stone is below.
            Some('>') => Ok(Node::Offset([0, -1, 0], Box::new(self.term(chars.as_str())?))),
            Some('<') => Ok(Node::Offset([0, 1, 0], Box::new(self.term(chars.as_str())?))),
            Some('~') => Ok(wrap(self.term(chars.as_str())?, Node::Adjacent)),
            Some(_) => {
                let items = split_outside(text, |c| c == ',');
                let mut nodes =
                    items.into_iter().map(|i| self.item(i.trim())).collect::<Result<Vec<_>, _>>()?;
                Ok(if nodes.len() == 1 { nodes.remove(0) } else { Node::Any(nodes) })
            }
            None => fail("A mask is missing after ! > < or ~."),
        }
    }

    #[allow(clippy::unused_self)]
    fn selected(&self, word: &str, region: Option<&Region>) -> Result<Node, MaskError> {
        match region {
            Some(region) => {
                Ok(Node::Region(Selected { region: Arc::new(region.clone()), tests: Arc::default() }))
            }
            None => fail(format!("\"#{word}\" is what is selected, and nothing is.")),
        }
    }

    fn item(&mut self, text: &str) -> Result<Node, MaskError> {
        if text.is_empty() {
            return fail("A block is missing between commas.");
        }
        if let Some(tag) = text.strip_prefix("##") {
            let tag = tag.strip_prefix('*').unwrap_or(tag);
            return match cubit_registry::block_tag(tag, self.data_version) {
                Some(blocks) => Ok(Node::Names(blocks.iter().map(|b| (*b).to_owned()).collect())),
                None => fail(format!(
                    "\"##{tag}\" is not a block tag of this world's game version, such as ##logs."
                )),
            };
        }
        if let Some(word) = text.strip_prefix('#') {
            return match word {
                "existing" => Ok(Node::Existing),
                "solid" => Ok(Node::Solid),
                "fullcube" => Ok(Node::FullCube),
                "surface" | "exposed" => Ok(Node::Surface),
                "region" | "sel" | "selection" => self.selected(word, self.named.region.as_ref()),
                "dregion" | "dsel" | "dselection" => self.selected(word, self.named.region_now.as_ref()),
                "clipboard" | "copy" => match &self.named.clipboard {
                    Some(copy) => Ok(Node::Clipboard(Arc::clone(copy))),
                    None => fail(format!("\"#{word}\" is what was copied, and nothing has been copied yet.")),
                },
                _ if cubit_registry::block_tag(word, self.data_version).is_some() => {
                    fail(format!("\"#{word}\": a block tag takes two #, as ##{word}."))
                }
                _ => fail(format!(
                    "\"#{word}\" is not a mask; there are #existing, #solid, #fullcube, #surface, #region and #clipboard, and tags such as ##logs."
                )),
            };
        }
        if let Some(share) = text.strip_prefix('%') {
            let share: f64 =
                share.parse().ok().filter(|s: &f64| (0.0..=100.0).contains(s)).ok_or_else(|| {
                    MaskError(format!("\"{text}\": a share is % and a number from 0 to 100, such as %50."))
                })?;
            self.salt += 1;
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let millionths = (share * 10_000.0).round() as u32;
            return Ok(Node::Random { millionths, salt: self.salt });
        }
        if let Some(biome) = text.strip_prefix('$') {
            let name = if biome.contains(':') { biome.to_owned() } else { format!("minecraft:{biome}") };
            let biomes = cubit_registry::biomes(self.data_version);
            if name.starts_with("minecraft:") && !biomes.names().contains(&name.as_str()) {
                return fail(format!(
                    "\"${biome}\" is not a biome of this world's game version, such as $plains."
                ));
            }
            return Ok(Node::Biome(name));
        }
        if let Some(props) = text.strip_prefix('^') {
            let (strict, props) = match props.strip_prefix('=') {
                Some(p) => (true, p),
                None => (false, props),
            };
            let inner = props.strip_prefix('[').and_then(|p| p.strip_suffix(']')).ok_or_else(|| {
                MaskError(format!("\"{text}\": properties go in brackets, such as ^[open=false]."))
            })?;
            let values = inner
                .split(',')
                .map(|p| {
                    p.split_once('=')
                        .map(|(k, v)| (k.trim().to_owned(), v.trim().to_owned()))
                        .filter(|(k, v)| !k.is_empty() && !v.is_empty())
                        .ok_or_else(|| MaskError(format!("\"{p}\" is not a property, such as open=false.")))
                })
                .collect::<Result<Vec<_>, _>>()?;
            return Ok(Node::Properties { values, strict });
        }
        let plain: String = text.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_lowercase();
        let state: BlockState = plain.parse().map_err(|e| {
            MaskError(format!("\"{text}\" is not a block, such as stone or oak_log[axis=y]: {e}"))
        })?;
        if let Some(problem) = cubit_registry::state_problem(self.data_version, &state) {
            // An unknown block is named as typed.
            return fail(if cubit_registry::knows(self.data_version, &state.name) {
                problem
            } else {
                format!("\"{text}\" is not a block of this world's game version.")
            });
        }
        Ok(Node::State(state))
    }
}

/// An expression that says whether a block matches, the text after its `=`.
fn condition(text: &str) -> Result<Expr, MaskError> {
    if text.trim().is_empty() {
        return fail("An expression is missing after =, such as =y<64.");
    }
    let e = Expr::parse(text).map_err(|e| MaskError(e.0))?;
    if e.only_sets() {
        return fail("A mask's expression compares with ==; a single = only sets a variable.");
    }
    Ok(e)
}

/// The expression of a term such as `!=y<64`, `>=y<64`: its prefixes then `=`.
fn expression_after_prefixes(text: &str) -> Option<&str> {
    let start = text.find(|c: char| !matches!(c, '!' | '>' | '<' | '~'))?;
    (start > 0).then(|| text[start..].strip_prefix('=')).flatten()
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    const V: i32 = 5023;

    fn state(text: &str) -> BlockState {
        text.parse().expect("a state")
    }

    /// A few blocks at positions; air elsewhere; one biome.
    struct World(HashMap<[i32; 3], BlockState>);

    impl Around for World {
        fn block(&self, at: [i32; 3]) -> Option<BlockState> {
            Some(self.0.get(&at).cloned().unwrap_or_else(|| state("air")))
        }
        fn biome(&self, at: [i32; 3]) -> Option<String> {
            Some(if at[1] < 0 { "minecraft:deep_dark" } else { "minecraft:plains" }.to_owned())
        }
    }

    fn at(mask: &str, world: &World, p: [i32; 3]) -> bool {
        let m = Mask::parse(mask, V).expect(mask);
        let here = world.block(p).expect("a block");
        let here = cubit_registry::complete(&here, V);
        m.matches_at(world, p, &here)
    }

    #[test]
    fn blocks_lists_negation_and_intersection() {
        let m = Mask::parse("stone,oak_log[axis=y]", V).unwrap();
        assert!(m.by_state());
        assert!(m.matches(&state("minecraft:stone")));
        assert!(m.matches(&state("minecraft:oak_log[axis=y]")));
        assert!(!m.matches(&state("minecraft:oak_log[axis=x]")));
        // ! negates the whole list after it.
        let not = Mask::parse("!dirt,stone", V).unwrap();
        assert!(!not.matches(&state("minecraft:dirt")) && !not.matches(&state("minecraft:stone")));
        assert!(not.matches(&state("minecraft:glass")));
        // Spaces: both must match.
        let both = Mask::parse("##logs ^[axis=x]", V).unwrap();
        assert!(both.matches(&state("minecraft:birch_log[axis=x]")));
        assert!(!both.matches(&state("minecraft:birch_log[axis=y]")));
        assert!(!both.matches(&state("minecraft:stone")));
    }

    #[test]
    fn lists_may_have_spaces_around_commas() {
        for list in [
            "stone, oak_log[axis=y]",
            "stone ,oak_log[axis=y]",
            "stone , oak_log[ axis = y ]",
            "Stone,  Oak_Log[axis=y]  ",
        ] {
            let m = Mask::parse(list, V).expect(list);
            assert_eq!(m, Mask::parse("stone,oak_log[axis=y]", V).unwrap(), "{list}");
        }
        // A space without a comma still parts two masks, before and after a list too.
        let m = Mask::parse("##logs, stone !birch_log, spruce_log  ^[axis=x]", V).unwrap();
        assert_eq!(m, Mask::parse("##logs,stone !birch_log,spruce_log ^[axis=x]", V).unwrap());
        assert!(
            m.matches(&state("minecraft:oak_log[axis=x]"))
                && !m.matches(&state("minecraft:birch_log[axis=x]"))
        );
        assert!(Mask::parse("stone, =y<3", V).is_err());
    }

    #[test]
    fn blocks_and_biomes_of_mods_are_taken_as_written() {
        let m = Mask::parse("mymod:crate[lit=true],stone", V).unwrap();
        assert!(m.matches(&state("mymod:crate[lit=true]")) && !m.matches(&state("mymod:crate[lit=false]")));
        assert!(Mask::parse("$mymod:meadow", V).is_ok());
    }

    #[test]
    fn tags_and_kinds_of_block() {
        let logs = Mask::parse("##logs", V).unwrap();
        assert!(logs.matches(&state("minecraft:stripped_spruce_wood[axis=y]")));
        assert!(!logs.matches(&state("minecraft:oak_planks")));
        let existing = Mask::parse("#existing", V).unwrap();
        assert!(
            !existing.matches(&state("minecraft:cave_air"))
                && existing.matches(&state("minecraft:water[level=0]"))
        );
        let solid = Mask::parse("#solid", V).unwrap();
        assert!(solid.matches(&state("minecraft:stone")));
        assert!(
            !solid.matches(&state("minecraft:water[level=0]"))
                && !solid.matches(&state("minecraft:short_grass"))
        );
        let full = Mask::parse("#fullcube", V).unwrap();
        assert!(full.matches(&state("minecraft:stone")));
        assert!(!full.matches(&cubit_registry::complete(&state("minecraft:oak_slab"), V)));
        // Lenient properties match blocks without them; strict ones do not.
        assert!(Mask::parse("^[open=false]", V).unwrap().matches(&state("minecraft:stone")));
        assert!(!Mask::parse("^=[open=false]", V).unwrap().matches(&state("minecraft:stone")));
        assert!(Mask::parse("^=[open=false]", V).unwrap().matches(&state("minecraft:oak_door[open=false]")));
    }

    #[test]
    fn offsets_neighbours_surface_and_biomes() {
        let mut blocks = HashMap::new();
        blocks.insert([0, 0, 0], state("minecraft:stone"));
        blocks.insert([0, 1, 0], state("minecraft:oak_planks"));
        blocks.insert([5, -3, 5], state("minecraft:stone"));
        let w = World(blocks);
        // The planks stand on stone: above stone, so >stone matches them.
        assert!(at(">stone", &w, [0, 1, 0]));
        assert!(!at(">stone", &w, [0, 0, 0]));
        // The stone is below the planks.
        assert!(at("<oak_planks", &w, [0, 0, 0]));
        assert!(
            at("~oak_planks", &w, [0, 0, 0])
                && at("~oak_planks", &w, [1, 1, 0])
                && !at("~oak_planks", &w, [1, 0, 0])
        );
        assert!(at("#surface", &w, [0, 0, 0]) && !at("#surface", &w, [3, 0, 0]));
        assert!(at("$deep_dark", &w, [5, -3, 5]) && !at("$plains", &w, [5, -3, 5]));
        assert!(at("stone !$plains", &w, [5, -3, 5]) && !at("stone !$plains", &w, [0, 0, 0]));
        assert!(!Mask::parse(">stone", V).unwrap().by_state());
        assert_eq!(Mask::parse("~#surface", V).unwrap().reach(), 2);
    }

    #[test]
    fn shares_pick_by_position_the_same_each_time() {
        let w = World(HashMap::new());
        let picked = (0..10_000).filter(|i| at("%30", &w, [*i, 64, i / 7])).count();
        assert!((2_700..3_300).contains(&picked), "{picked} of 10,000");
        assert_eq!(at("%30", &w, [12, 64, 1]), at("%30", &w, [12, 64, 1]));
        assert!(at("%100", &w, [3, 3, 3]) && !at("%0", &w, [3, 3, 3]));
    }

    #[test]
    fn expressions_of_the_position() {
        let w = World(HashMap::new());
        assert!(at("=y<64", &w, [0, 63, 0]) && !at("=y<64", &w, [0, 64, 0]));
        // Spaces belong to the expression, which takes the rest of the text.
        assert!(at("air =x*x + z*z <= 25 && y == 10", &w, [3, 10, 4]));
        assert!(!at("air =x*x + z*z <= 25 && y == 10", &w, [3, 10, 5]));
        assert!(at("!=y>=0", &w, [0, -1, 0]));
        // Statements, as in WorldEdit's: the last one's value decides.
        assert!(at("=d = x*x + z*z; d < 10", &w, [3, 0, 0]));
        assert!(!at("=d = x*x + z*z; d < 10", &w, [3, 0, 2]));
    }

    #[test]
    fn the_selection_and_the_copy_are_masks() {
        let mut w = World(HashMap::new());
        w.0.insert([1, 64, 1], state("minecraft:stone"));
        w.0.insert([2, 64, 1], state("minecraft:dirt"));
        let (stone, air) = (state("minecraft:stone"), state("minecraft:air"));
        // Copied at 1 64 1: stone, then air where dirt stands now.
        let copy = Clipboard::new([2, 1, 1], vec![stone, air], vec![0, 1], vec![], vec![], [1, 64, 1], V);
        let triangle = Region::Prism { points: vec![[0, 0], [20, 0], [0, 20]], min_y: 60, max_y: 70 };
        let named = Named {
            region: Some(triangle),
            region_now: Some(Region::Box(crate::stage::Selection::between([2, 64, 1], [2, 64, 1]))),
            clipboard: Some(Arc::new(copy)),
        };
        let at = |mask: &str, p: [i32; 3]| {
            let m = Mask::parse_with(mask, V, &named).expect(mask);
            assert!(!m.by_state());
            m.matches_at(&w, p, &w.block(p).expect("a block"))
        };
        assert!(at("#region", [1, 64, 1]) && at("#sel", [18, 60, 1]));
        assert!(!at("#region", [18, 64, 18]) && !at("#region", [1, 71, 1]));
        assert!(at("#dregion", [2, 64, 1]) && !at("#dsel", [1, 64, 1]));
        // Just outside the selection, beside it.
        assert!(at("!#region ~#region", [1, 71, 1]) && !at("!#region ~#region", [1, 72, 1]));
        assert!(at("#clipboard", [1, 64, 1]) && !at("#copy", [2, 64, 1]));
        assert!(at("#clipboard", [9, 64, 1]), "beyond the copy is air, as here");
    }

    #[test]
    fn an_expression_looks_at_blocks_beside_it() {
        let mut w = World(HashMap::new());
        w.0.insert([0, 63, 0], state("minecraft:stone"));
        assert!(at("=queryRel(0, -1, 0, 1, 0)", &w, [0, 64, 0]));
        assert!(!at("=queryRel(0, -1, 0, 1, 0)", &w, [1, 64, 0]));
        assert_eq!(Mask::parse("=queryRel(0, -1, 0, 1, 0)", V).unwrap().reach(), 1);
    }

    #[test]
    fn mistakes_are_named() {
        let err = |t: &str| Mask::parse(t, V).unwrap_err().0;
        assert!(err("").contains("Name the blocks"));
        assert!(err("stnoe").contains("not a block of this world's game version"));
        assert!(err("oak_log[axis=w]").contains("has no axis=w; it takes y, x, z"));
        assert!(err("##nologs").contains("not a block tag"));
        assert!(err("#logs").contains("##logs"));
        assert!(err("#wet").contains("#existing"));
        assert!(err("%150").contains("0 to 100"));
        assert!(err("$moon").contains("not a biome"));
        assert!(err("^[open]").contains("not a property"));
        assert!(err("=y=3").contains("=="));
        assert!(err("=query(0, -1, 0)").contains("takes a place"));
        assert!(err("#region").contains("nothing is") && err("!#copy").contains("nothing has been copied"));
        let noise = if cfg!(feature = "noise") { "7 arguments" } else { "not built into" };
        assert!(err("=perlin(1,x,y,z,1,1)").contains(noise));
        assert!(err("=y<").contains("ends too soon"));
        assert!(err("=y<3 z").contains("&&"));
        assert!(err("=w>1").contains("not known"));
        assert!(err("stone,,dirt").contains("missing"));
        // Copper ores are not a tag before 1.17.
        assert!(Mask::parse("##copper_ores", 2586).is_err() && Mask::parse("##copper_ores", 2730).is_ok());
    }

    #[test]
    fn lists_of_states_are_masks_as_before() {
        let m = Mask::new(vec![state("minecraft:stone"), state("minecraft:oak_log[axis=x]")]);
        assert!(
            m.by_state()
                && m.matches(&state("minecraft:oak_log[axis=x]"))
                && !m.matches(&state("minecraft:oak_log[axis=y]"))
        );
        assert!(
            Mask::any(vec![Mask::parse("dirt", V).unwrap(), m.clone()]).matches(&state("minecraft:dirt"))
        );
        assert!(!Mask::all(vec![Mask::parse("dirt", V).unwrap(), m]).matches(&state("minecraft:dirt")));
    }
}
