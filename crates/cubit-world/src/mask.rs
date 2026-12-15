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
//! | `=y<64` | where the expression of x, y and z is above 0; it takes the rest of the text |
//!
//! A list may have spaces around its commas. Names of other namespaces than
//! `minecraft:` are taken as written, as the game's tables do not hold them.
//!
//! Masks are matched against the world as it is before the operation, so
//! an operation's own blocks never change what its mask matches. `%` picks
//! by position, the same blocks each time, so a preview shows what the
//! apply does.

use std::collections::HashSet;
use std::fmt;

use cubit_chunk::BlockState;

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
fn position_noise([x, y, z]: [i32; 3], salt: u64) -> f64 {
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
        let mut parser = Parser { data_version, salt: 0 };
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

    /// How far beside a block the mask looks: 1 for `~` and `#surface`, else 0.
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
            | Self::Expression(_) => false,
        }
    }

    fn reach(&self) -> i32 {
        match self {
            Self::Surface => 1,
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
            Self::Expression(e) => at.is_some_and(|p| e.eval(p) > 0.0),
        }
    }
}

struct Parser {
    data_version: i32,
    /// Each `%` mask picks its own blocks.
    salt: u64,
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

impl Parser {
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
                terms.push(self.prefixed(prefixes, Node::Expression(Expr::parse(expr)?))?);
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
                "region" | "sel" | "selection" | "dregion" | "dsel" | "dselection" | "clipboard" => {
                    fail(format!("\"#{word}\" is not built: operations already change only the selection."))
                }
                _ if cubit_registry::block_tag(word, self.data_version).is_some() => {
                    fail(format!("\"#{word}\": a block tag takes two #, as ##{word}."))
                }
                _ => fail(format!(
                    "\"#{word}\" is not a mask; there are #existing, #solid, #fullcube and #surface, and tags such as ##logs."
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
        // A mod's block: which there are and what they take, only the mod knows.
        if !state.name.starts_with("minecraft:") {
            return Ok(Node::State(state));
        }
        let Some(info) = cubit_registry::blocks(self.data_version).get(state.name.as_str()) else {
            return fail(format!("\"{text}\" is not a block of this world's game version."));
        };
        for (k, v) in &state.properties {
            match info.properties.iter().find(|(name, _)| name == k) {
                None => return fail(format!("{} has no property {k}.", state.name)),
                Some((_, values)) if !values.contains(&v.as_str()) => {
                    return fail(format!("{} has no {k}={v}; it takes {}.", state.name, values.join(", ")));
                }
                Some(_) => {}
            }
        }
        Ok(Node::State(state))
    }
}

/// The expression of a term such as `!=y<64`, `>=y<64`: its prefixes then `=`.
fn expression_after_prefixes(text: &str) -> Option<&str> {
    let start = text.find(|c: char| !matches!(c, '!' | '>' | '<' | '~'))?;
    (start > 0).then(|| text[start..].strip_prefix('=')).flatten()
}

// ----- Expressions -------------------------------------------------------

/// An expression of x, y and z, as WorldEdit's expressions write it: Java's
/// operators with `^` for powers, `~=` for nearly equal and `!` after a
/// number for its factorial; true is above 0.
#[derive(Clone, Debug, PartialEq)]
pub struct Expr(Ex);

#[derive(Clone, Debug, PartialEq)]
enum Ex {
    Number(f64),
    Var(usize),
    Unary(char, Box<Ex>),
    Factorial(Box<Ex>),
    Binary(&'static str, Box<Ex>, Box<Ex>),
    Ternary(Box<Ex>, Box<Ex>, Box<Ex>),
    Call(&'static str, Vec<Ex>),
}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(f64),
    Ident(String),
    Op(&'static str),
}

const OPERATORS: &[&str] = &[
    "<<", ">>", "<=", ">=", "==", "!=", "~=", "&&", "||", "+", "-", "*", "/", "%", "^", "<", ">", "!", "~",
    "?", ":", "(", ")", ",", "=",
];

const FUNCTIONS: &[(&str, usize)] = &[
    ("abs", 1),
    ("acos", 1),
    ("asin", 1),
    ("atan2", 2),
    ("atan", 1),
    ("cbrt", 1),
    ("ceil", 1),
    ("cos", 1),
    ("cosh", 1),
    ("exp", 1),
    ("floor", 1),
    ("ln", 1),
    ("log", 1),
    ("log10", 1),
    ("rint", 1),
    ("round", 1),
    ("sin", 1),
    ("sinh", 1),
    ("sqrt", 1),
    ("tan", 1),
    ("tanh", 1),
    ("random", 0),
    ("randint", 1),
];

fn tokens(text: &str) -> Result<Vec<Tok>, MaskError> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < text.len() {
        let c = bytes[i] as char;
        if c.is_ascii_whitespace() {
            i += 1;
        } else if c.is_ascii_digit() || (c == '.' && bytes.get(i + 1).is_some_and(u8::is_ascii_digit)) {
            let start = i;
            while i < text.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
                i += 1;
            }
            if i < text.len() && matches!(bytes[i], b'e' | b'E') {
                let mut j = i + 1;
                if j < text.len() && matches!(bytes[j], b'+' | b'-') {
                    j += 1;
                }
                if j < text.len() && bytes[j].is_ascii_digit() {
                    i = j;
                    while i < text.len() && bytes[i].is_ascii_digit() {
                        i += 1;
                    }
                }
            }
            let n = text[start..i]
                .parse()
                .map_err(|_| MaskError(format!("\"{}\" is not a number.", &text[start..i])))?;
            out.push(Tok::Num(n));
        } else if c.is_ascii_alphabetic() || c == '_' {
            let start = i;
            while i < text.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            out.push(Tok::Ident(text[start..i].to_owned()));
        } else if let Some(op) = OPERATORS.iter().find(|o| text[i..].starts_with(**o)) {
            out.push(Tok::Op(op));
            i += op.len();
        } else {
            let c = text[i..].chars().next().unwrap_or(c);
            return fail(match c {
                ';' | '{' | '}' => {
                    "A mask's expression is one expression: statements and blocks are not built.".to_owned()
                }
                _ => format!("\"{c}\" cannot be in an expression."),
            });
        }
    }
    Ok(out)
}

struct ExprParser {
    toks: Vec<Tok>,
    at: usize,
}

impl ExprParser {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.at)
    }

    fn eat(&mut self, op: &str) -> bool {
        if matches!(self.peek(), Some(Tok::Op(o)) if *o == op) {
            self.at += 1;
            true
        } else {
            false
        }
    }

    fn ternary(&mut self) -> Result<Ex, MaskError> {
        let cond = self.binary(0)?;
        if self.eat("?") {
            let yes = self.ternary()?;
            if !self.eat(":") {
                return fail("A ? in an expression needs its :.");
            }
            let no = self.ternary()?;
            return Ok(Ex::Ternary(Box::new(cond), Box::new(yes), Box::new(no)));
        }
        if self.eat("=") {
            return fail("A mask's expression compares with ==; = would set a variable, which is not built.");
        }
        Ok(cond)
    }

    fn binary(&mut self, level: usize) -> Result<Ex, MaskError> {
        const LEVELS: &[&[&str]] = &[
            &["||"],
            &["&&"],
            &["==", "!=", "~="],
            &["<", ">", "<=", ">="],
            &["<<", ">>"],
            &["+", "-"],
            &["*", "/", "%"],
        ];
        if level == LEVELS.len() {
            return self.unary();
        }
        let mut left = self.binary(level + 1)?;
        while let Some(Tok::Op(op)) = self.peek() {
            let op = *op;
            if !LEVELS[level].contains(&op) {
                break;
            }
            self.at += 1;
            let right = self.binary(level + 1)?;
            left = Ex::Binary(op, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn unary(&mut self) -> Result<Ex, MaskError> {
        for op in ["-", "+", "!", "~"] {
            if self.eat(op) {
                let inner = self.unary()?;
                return Ok(if op == "+" {
                    inner
                } else {
                    Ex::Unary(op.chars().next().unwrap_or('-'), Box::new(inner))
                });
            }
        }
        self.power()
    }

    fn power(&mut self) -> Result<Ex, MaskError> {
        let base = self.postfix()?;
        if self.eat("^") {
            let exponent = self.unary()?;
            return Ok(Ex::Binary("^", Box::new(base), Box::new(exponent)));
        }
        Ok(base)
    }

    fn postfix(&mut self) -> Result<Ex, MaskError> {
        let mut e = self.primary()?;
        while self.eat("!") {
            e = Ex::Factorial(Box::new(e));
        }
        Ok(e)
    }

    fn primary(&mut self) -> Result<Ex, MaskError> {
        let tok = self.peek().cloned();
        self.at += 1;
        match tok {
            Some(Tok::Num(n)) => Ok(Ex::Number(n)),
            Some(Tok::Op("(")) => {
                let e = self.ternary()?;
                if !self.eat(")") {
                    return fail("A ( in the expression is not closed.");
                }
                Ok(e)
            }
            Some(Tok::Ident(name)) => {
                if self.eat("(") {
                    let mut args = Vec::new();
                    if !self.eat(")") {
                        loop {
                            args.push(self.ternary()?);
                            if self.eat(")") {
                                break;
                            }
                            if !self.eat(",") {
                                return fail(format!("The arguments of {name} need commas and a closing )."));
                            }
                        }
                    }
                    return call(&name, args);
                }
                match name.as_str() {
                    "x" => Ok(Ex::Var(0)),
                    "y" => Ok(Ex::Var(1)),
                    "z" => Ok(Ex::Var(2)),
                    "e" => Ok(Ex::Number(std::f64::consts::E)),
                    "pi" => Ok(Ex::Number(std::f64::consts::PI)),
                    "true" => Ok(Ex::Number(1.0)),
                    "false" => Ok(Ex::Number(0.0)),
                    "if" | "while" | "for" | "do" | "return" | "break" | "continue" => fail(format!(
                        "\"{name}\": a mask's expression is one expression; statements are not built."
                    )),
                    _ => fail(format!(
                        "\"{name}\" is not known in an expression: it has x, y, z, e, pi, true and false."
                    )),
                }
            }
            Some(Tok::Op(op)) => fail(format!("\"{op}\" cannot stand here in the expression.")),
            None => fail("The expression ends too soon."),
        }
    }
}

fn call(name: &str, args: Vec<Ex>) -> Result<Ex, MaskError> {
    if let Some((f, arity)) = FUNCTIONS.iter().find(|(f, _)| *f == name) {
        if args.len() != *arity {
            return fail(format!(
                "{name} takes {arity} {}.",
                if *arity == 1 { "argument" } else { "arguments" }
            ));
        }
        return Ok(Ex::Call(f, args));
    }
    if let Some(f) = ["max", "min"].into_iter().find(|f| *f == name) {
        if !(2..=3).contains(&args.len()) {
            return fail(format!("{name} takes 2 or 3 arguments."));
        }
        return Ok(Ex::Call(f, args));
    }
    fail(match name {
        "query" | "queryAbs" | "queryRel" => {
            format!(
                "{name} asks for blocks by their numbers before 1.13, which these worlds do not have; use a block mask with > < or ~."
            )
        }
        "perlin" | "voronoi" | "ridgedmulti" | "megabuf" | "gmegabuf" | "closest" | "gclosest" | "rotate"
        | "swap" => {
            format!("{name} is not built for masks.")
        }
        _ => format!("\"{name}\" is not a function of expressions."),
    })
}

fn truth(v: f64) -> bool {
    v > 0.0
}

fn flag(b: bool) -> f64 {
    if b { 1.0 } else { 0.0 }
}

#[allow(clippy::cast_possible_truncation)]
fn int(v: f64) -> i32 {
    v as i32
}

impl Expr {
    /// An expression from its text, without the `=` before it.
    pub fn parse(text: &str) -> Result<Self, MaskError> {
        if text.trim().is_empty() {
            return fail("An expression is missing after =, such as =y<64.");
        }
        let mut p = ExprParser { toks: tokens(text)?, at: 0 };
        let e = p.ternary()?;
        if p.at < p.toks.len() {
            return fail("The expression has more after its end; join parts with && or ||.");
        }
        Ok(Self(e))
    }

    /// Its value at a position.
    pub fn eval(&self, at: [i32; 3]) -> f64 {
        self.0.eval(at)
    }
}

impl Ex {
    #[allow(clippy::float_cmp)]
    fn eval(&self, at: [i32; 3]) -> f64 {
        match self {
            Self::Number(n) => *n,
            Self::Var(i) => f64::from(at[*i]),
            Self::Unary(op, e) => {
                let v = e.eval(at);
                match op {
                    '-' => -v,
                    '!' => flag(!truth(v)),
                    _ => f64::from(!int(v)),
                }
            }
            Self::Factorial(e) => {
                let v = e.eval(at).round();
                if v < 0.0 {
                    f64::NAN
                } else if v > 170.0 {
                    f64::INFINITY
                } else {
                    (1..=int(v)).map(f64::from).product()
                }
            }
            Self::Binary(op, a, b) => {
                let a = a.eval(at);
                // && and || look at their right side only when it decides.
                match *op {
                    "&&" => return flag(truth(a) && truth(b.eval(at))),
                    "||" => return flag(truth(a) || truth(b.eval(at))),
                    _ => {}
                }
                let b = b.eval(at);
                match *op {
                    "+" => a + b,
                    "-" => a - b,
                    "*" => a * b,
                    "/" => a / b,
                    "%" => a % b,
                    "^" => a.powf(b),
                    "<<" => f64::from(int(a).wrapping_shl(int(b).cast_unsigned())),
                    ">>" => f64::from(int(a).wrapping_shr(int(b).cast_unsigned())),
                    "<" => flag(a < b),
                    ">" => flag(a > b),
                    "<=" => flag(a <= b),
                    ">=" => flag(a >= b),
                    // Exactly, as Java compares.
                    "==" => flag(a == b),
                    "!=" => flag(a != b),
                    // WorldEdit's "near": equal to within 1e-7.
                    _ => flag((a - b).abs() < 1e-7),
                }
            }
            Self::Ternary(c, yes, no) => {
                if truth(c.eval(at)) {
                    yes.eval(at)
                } else {
                    no.eval(at)
                }
            }
            Self::Call(f, args) => {
                let v: Vec<f64> = args.iter().map(|a| a.eval(at)).collect();
                let x = v.first().copied().unwrap_or(0.0);
                match *f {
                    "abs" => x.abs(),
                    "acos" => x.acos(),
                    "asin" => x.asin(),
                    "atan2" => x.atan2(v[1]),
                    "atan" => x.atan(),
                    "cbrt" => x.cbrt(),
                    "ceil" => x.ceil(),
                    "cos" => x.cos(),
                    "cosh" => x.cosh(),
                    "exp" => x.exp(),
                    "floor" => x.floor(),
                    "ln" | "log" => x.ln(),
                    "log10" => x.log10(),
                    "rint" => x.round_ties_even(),
                    // Java's Math.round: halves up.
                    "round" => (x + 0.5).floor(),
                    "sin" => x.sin(),
                    "sinh" => x.sinh(),
                    "sqrt" => x.sqrt(),
                    "tan" => x.tan(),
                    "tanh" => x.tanh(),
                    "max" => v.iter().copied().fold(f64::NEG_INFINITY, f64::max),
                    "min" => v.iter().copied().fold(f64::INFINITY, f64::min),
                    // By position, so a preview and its apply pick the same.
                    "random" => position_noise(at, 0x5EED),
                    _ => (position_noise(at, 0x5EED) * x.max(0.0)).floor(),
                }
            }
        }
    }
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
        let e = |t: &str| Expr::parse(t).unwrap().eval([2, 3, 4]);
        assert!((e("2^3^2") - 512.0).abs() < 1e-9);
        assert!((e("-2^2") + 4.0).abs() < 1e-9);
        assert!((e("3! + 1") - 7.0).abs() < 1e-9);
        assert!((e("x != 2 ? 10 : 20") - 20.0).abs() < 1e-9);
        assert!((e("max(x, y, z) + min(1, 2)") - 5.0).abs() < 1e-9);
        assert!((e("1 << 4 >> 1") - 8.0).abs() < 1e-9);
        assert!((e("~0") + 1.0).abs() < 1e-9);
        assert!((e("7 % 3 + 1.5e1") - 16.0).abs() < 1e-9);
        assert!((e("sqrt(16) + abs(-1) + floor(2.7) + round(2.5) + rint(2.5)") - 12.0).abs() < 1e-9);
        assert!((e("0.1 + 0.2 ~= 0.3")).abs() > 0.5);
        assert!((0.0..1.0).contains(&e("random()")));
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
        assert!(err("=queryRel(0,-1,0,0,0)").contains("before 1.13"));
        assert!(err("=perlin(1,x,y,z,1,1,1)").contains("not built"));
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
