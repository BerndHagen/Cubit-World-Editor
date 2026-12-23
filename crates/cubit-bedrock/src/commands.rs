//! Commands between the editions: a Java command as the Bedrock command that
//! does the same.
//!
//! Only what surely does the same is translated. A command, an argument or a
//! selector Bedrock has not, or that means something else there, leaves the
//! whole command as it was written, and [`to_bedrock`] says what stood in
//! the way: half a command would do something nobody wrote. What each
//! translation relies on was asked of the Bedrock server; the gate
//! `tools/gate/convert-commands.mjs` has both games run them.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::sync::OnceLock;

use cubit_chunk::BlockState;
use cubit_nbt::{Compound, Tag, snbt};
use cubit_registry::bedrock::{self as table, BedrockState, Value};

use crate::text::{PLAIN, Part, bedrock_parts, bedrock_text};

/// A translated command, or what of it Bedrock has not.
type Made = Result<String, String>;

/// What Bedrock has instead of a Java command, and what of its look is lost.
#[derive(Debug, PartialEq, Eq)]
pub struct Command {
    pub text: String,
    /// Whether a text in it loses a style, a click or a hover.
    pub plainer: bool,
}

/// A Java command (in the form since 1.13) as Bedrock's; the error names
/// what stands in the way.
pub fn to_bedrock(java: &str) -> Result<Command, String> {
    let java = java.trim();
    let java = java.strip_prefix('/').unwrap_or(java);
    let mut t = Translator { plainer: false };
    let text = t.command(java).map_err(|why| if is_old(java) { OLD.to_owned() } else { why })?;
    Ok(Command { text, plainer: t.plainer })
}

/// Why a command in the form of before 1.13 stays as it is: the game did not
/// bring them into the new form either, so newer versions refuse them too.
pub const OLD: &str = "the form of before 1.13";

/// Whether a command that could not be read is in the form of before 1.13.
fn is_old(java: &str) -> bool {
    const VERBS: [&str; 9] = [
        "achievement",
        "blockdata",
        "entitydata",
        "replaceitem",
        "stats",
        "testfor",
        "testforblock",
        "testforblocks",
        "toggledownfall",
    ];
    let words: Vec<&str> = java.split_whitespace().collect();
    let Some((verb, rest)) = words.split_first() else { return false };
    let numeral = |w: &&str| w.parse::<i32>().is_ok();
    let word = |i: usize| rest.get(i);
    // `@p[r=3]`, `@a[score_x_min=1]`, `@e[c=1]`, `@a[m=2]`.
    let old_selector = |w: &&str| {
        w.starts_with('@')
            && w.split(['[', ',', ']'])
                .skip(1)
                .filter_map(|a| a.split_once('='))
                .any(|(k, _)| matches!(k, "r" | "rm" | "c" | "m" | "l" | "lm") || k.starts_with("score_"))
    };
    // `minecraft:267`, and entities as before 1.11: `ArmorStand`.
    let old_name = |w: &&str| w.strip_prefix("minecraft:").is_some_and(|n| n.parse::<u32>().is_ok());
    VERBS.contains(verb)
        || rest.iter().any(|w| old_selector(w) || old_name(w))
        || match *verb {
            "execute" => word(0).is_some_and(|w| w.starts_with('@')),
            "effect" => word(0).is_some_and(|w| !matches!(*w, "give" | "clear")),
            "gamemode" => word(0).is_some_and(|w| numeral(w) || matches!(*w, "s" | "c" | "a" | "sp")),
            "give" => word(1).is_some_and(numeral) || word(3).is_some_and(numeral),
            "clear" => word(2).is_some_and(numeral) && word(3).is_some_and(numeral),
            "setblock" => word(4).is_some_and(numeral),
            "fill" => word(7).is_some_and(numeral),
            "summon" => word(0).is_some_and(|w| w.contains(|c: char| c.is_ascii_uppercase())),
            _ => false,
        }
}

fn no<T>(what: impl Into<String>) -> Result<T, String> {
    Err(what.into())
}

fn short(id: &str) -> &str {
    id.strip_prefix("minecraft:").unwrap_or(id)
}

fn full(id: &str) -> String {
    if id.contains(':') { id.to_owned() } else { format!("minecraft:{id}") }
}

/// Splits at every `by` outside quotes and brackets; `None` where those do not close.
fn split(text: &str, by: impl Fn(char) -> bool) -> Option<Vec<&str>> {
    let (mut out, mut from, mut depth, mut quote, mut escaped) = (Vec::new(), 0, 0i32, None, false);
    for (i, c) in text.char_indices() {
        match quote {
            Some(_) if escaped => escaped = false,
            Some(_) if c == '\\' => escaped = true,
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None => match c {
                '"' | '\'' => quote = Some(c),
                '[' | '{' => depth += 1,
                ']' | '}' => depth -= 1,
                _ if depth == 0 && by(c) => {
                    out.push(&text[from..i]);
                    from = i + c.len_utf8();
                }
                _ => {}
            },
        }
        if depth < 0 {
            return None;
        }
    }
    out.push(&text[from..]);
    (depth == 0 && quote.is_none()).then_some(out)
}

/// The words of a command, read one after another.
struct Words<'a> {
    text: &'a str,
}

impl<'a> Words<'a> {
    fn next(&mut self) -> Option<&'a str> {
        self.text = self.text.trim_start();
        if self.text.is_empty() {
            return None;
        }
        // To the first space outside quotes and brackets; a word that never closes one ends at a space.
        let spaces = || self.text.char_indices().filter(|(_, c)| c.is_whitespace()).map(|(i, _)| i);
        let closed = |i: &usize| split(&self.text[..*i], |_| false).is_some();
        let end = match spaces().chain([self.text.len()]).find(closed) {
            Some(end) => end,
            None => spaces().next().unwrap_or(self.text.len()),
        };
        let (word, rest) = self.text.split_at(end);
        self.text = rest;
        Some(word)
    }

    fn need(&mut self, what: &str) -> Result<&'a str, String> {
        self.next().ok_or_else(|| format!("a command without its {what}"))
    }

    fn rest(&mut self) -> &'a str {
        std::mem::take(&mut self.text).trim()
    }

    /// The command must end here.
    fn end(&mut self) -> Result<(), String> {
        match self.next() {
            None => Ok(()),
            Some(_) => no("an argument Bedrock's command has not"),
        }
    }
}

/// A number as Bedrock reads it, which has a digit before the point.
fn number(text: &str) -> Made {
    let (sign, digits) = match text.strip_prefix('-') {
        Some(d) => ("-", d),
        None => ("", text.strip_prefix('+').unwrap_or(text)),
    };
    let well = !digits.is_empty()
        && digits.chars().all(|c| c.is_ascii_digit() || c == '.')
        && digits.matches('.').count() <= 1
        && digits != ".";
    if !well {
        return no("a number written otherwise");
    }
    let whole = if digits.starts_with('.') { "0" } else { "" };
    let digits = digits.strip_suffix('.').unwrap_or(digits);
    Ok(format!("{sign}{whole}{digits}"))
}

fn whole(text: &str) -> Made {
    match text.parse::<i32>() {
        Ok(n) => Ok(n.to_string()),
        Err(_) => no("a number that is not whole"),
    }
}

/// A coordinate or an angle: a number, or one from where the command runs.
fn coordinate(text: &str) -> Made {
    match text.chars().next() {
        Some(c @ ('~' | '^')) if text.len() == 1 => Ok(c.to_string()),
        Some(c @ ('~' | '^')) => Ok(format!("{c}{}", number(&text[1..])?)),
        _ => number(text),
    }
}

fn place(w: &mut Words<'_>) -> Made {
    let mut out = Vec::with_capacity(3);
    for _ in 0..3 {
        out.push(coordinate(w.need("place")?)?);
    }
    Ok(out.join(" "))
}

/// A range such as `2..5`, `..5` or `2`, as its two ends.
fn range(text: &str) -> Result<(Option<String>, Option<String>), String> {
    let end = |t: &str| if t.is_empty() { Ok(None) } else { number(t).map(Some) };
    let (from, to) = match text.split_once("..") {
        Some((a, b)) => (end(a)?, end(b)?),
        None => {
            let n = end(text)?;
            (n.clone(), n)
        }
    };
    if from.is_none() && to.is_none() {
        return no("a range without an end");
    }
    Ok((from, to))
}

/// Ticks of a time such as `5s`, `1d` or `20`.
fn ticks(text: &str) -> Made {
    let (n, each) = match text.chars().last() {
        Some('d') => (&text[..text.len() - 1], 24_000.0),
        Some('s') => (&text[..text.len() - 1], 20.0),
        Some('t') => (&text[..text.len() - 1], 1.0),
        _ => (text, 1.0),
    };
    let n: f64 = number(n)?.parse().map_err(|_| "a time written otherwise".to_owned())?;
    let n = (n * each).round();
    if !(0.0..=f64::from(i32::MAX)).contains(&n) {
        return no("a time below nothing");
    }
    #[allow(clippy::cast_possible_truncation)]
    Ok((n as i32).to_string())
}

/// A name as an argument: quoted unless Bedrock reads it bare.
fn named(name: &str) -> String {
    let bare = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-');
    if name.chars().all(bare) && name.chars().next().is_some_and(|c| c.is_ascii_alphanumeric() || c == '_') {
        name.to_owned()
    } else {
        quoted(name)
    }
}

fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// A word that may be in quotes, without them.
fn unquoted(word: &str) -> String {
    for q in ['"', '\''] {
        if word.len() >= 2 && word.starts_with(q) && word.ends_with(q) {
            let mut out = String::new();
            let mut chars = word[1..word.len() - 1].chars();
            while let Some(c) = chars.next() {
                out.extend(if c == '\\' { chars.next() } else { Some(c) });
            }
            return out;
        }
    }
    word.to_owned()
}

/// The Bedrock name of a Java entity type; an error where Bedrock tells
/// several Java types apart otherwise (a boat's wood).
fn entity_type(java: &str) -> Made {
    if java.starts_with('#') {
        return no("a tag of entity types");
    }
    let java = full(java);
    if java == "minecraft:player" {
        return Ok(java);
    }
    let known = table::entity_of_java(&java).filter(|t| t.variant.is_none()).and_then(|t| t.bedrock);
    match known {
        Some(b) if table::entity_types().iter().filter(|t| t.bedrock == Some(b)).count() == 1 => {
            Ok(b.to_owned())
        }
        _ => no(format!("entity {java}")),
    }
}

/// A selector or a name.
fn target(word: &str) -> Made {
    if !word.starts_with('@') {
        let name = unquoted(word);
        let uuid = name.len() == 36 && name.matches('-').count() == 4;
        return if uuid { no("an entity by its UUID") } else { Ok(named(&name)) };
    }
    let (who, args) = word.split_at(word.len().min(2));
    if !matches!(who, "@p" | "@a" | "@r" | "@e" | "@s" | "@n") {
        return no("a selector Bedrock has not");
    }
    if args.is_empty() {
        return Ok(who.to_owned());
    }
    let inner =
        args.strip_prefix('[').and_then(|a| a.strip_suffix(']')).ok_or("a selector written otherwise")?;
    let mut who = who.to_owned();
    let mut out: Vec<String> = Vec::new();
    let (mut limit, mut sort, mut volume) = (None, None, [None, None, None]);
    for arg in split(inner, |c| c == ',').ok_or("a selector written otherwise")? {
        if arg.trim().is_empty() {
            continue;
        }
        let (key, value) = arg.split_once('=').ok_or("a selector written otherwise")?;
        let (key, value) = (key.trim(), value.trim());
        let (not, plain) = match value.strip_prefix('!') {
            Some(v) => ("!", v.trim()),
            None => ("", value),
        };
        let mut ends = |low: &str, high: &str| -> Result<(), String> {
            let (from, to) = range(value)?;
            out.extend(from.map(|n| format!("{low}={n}")));
            out.extend(to.map(|n| format!("{high}={n}")));
            Ok(())
        };
        match key {
            "x" | "y" | "z" => out.push(format!("{key}={}", number(value)?)),
            "dx" => volume[0] = Some(number(value)?),
            "dy" => volume[1] = Some(number(value)?),
            "dz" => volume[2] = Some(number(value)?),
            "distance" => ends("rm", "r")?,
            "level" => ends("lm", "l")?,
            "x_rotation" | "y_rotation" => {
                // A range over the back of the head, which Bedrock takes for an empty one.
                if let (Some(a), Some(b)) = range(value)?
                    && a.parse::<f64>().unwrap_or(0.0) > b.parse::<f64>().unwrap_or(0.0)
                {
                    return no("a range of angles past 180");
                }
                let axis = &key[..1];
                ends(&format!("r{axis}m"), &format!("r{axis}"))?;
            }
            "limit" => limit = Some(whole(value)?),
            "sort" => sort = Some(value),
            "gamemode" => out.push(format!("m={not}{}", gamemode(plain)?)),
            "name" => out.push(format!("name={not}{}", named(&unquoted(plain)))),
            "tag" if plain.is_empty() => out.push(format!("tag={not}")),
            "tag" => out.push(format!("tag={not}{}", named(plain))),
            "type" => out.push(format!("type={not}{}", entity_type(plain)?)),
            "scores" => {
                let scores = value
                    .strip_prefix('{')
                    .and_then(|v| v.strip_suffix('}'))
                    .ok_or("scores written otherwise")?;
                let mut wanted = Vec::new();
                for s in scores.split(',').filter(|s| !s.trim().is_empty()) {
                    let (name, r) = s.split_once('=').ok_or("scores written otherwise")?;
                    let name = name.trim();
                    range(r.trim())?;
                    if named(name) != name {
                        return no("an objective's name in a selector");
                    }
                    wanted.push(format!("{name}={}", r.trim()));
                }
                out.push(format!("scores={{{}}}", wanted.join(",")));
            }
            other => return no(format!("the selector's {other}=")),
        }
    }
    if volume.iter().any(Option::is_some) {
        for (key, v) in ["dx", "dy", "dz"].into_iter().zip(volume) {
            out.push(format!("{key}={}", v.unwrap_or_else(|| "0".to_owned())));
        }
    }
    match sort {
        None | Some("nearest" | "arbitrary") => out.extend(limit.map(|n| format!("c={n}"))),
        Some("furthest") => out.extend(limit.map(|n| format!("c=-{n}"))),
        Some("random") if matches!(who.as_str(), "@a" | "@p" | "@r") => {
            let all = who == "@a" && limit.is_none();
            if !all {
                "@r".clone_into(&mut who);
                out.extend(limit.map(|n| format!("c={n}")));
            }
        }
        Some(_) => return no("the selector's sort=random of entities"),
    }
    Ok(if out.is_empty() { who } else { format!("{who}[{}]", out.join(",")) })
}

fn gamemode(name: &str) -> Made {
    match name {
        "survival" | "creative" | "adventure" | "spectator" => Ok(name.to_owned()),
        _ => no("a game mode by another name"),
    }
}

// ----- Blocks

/// Every Java state with its Bedrock state, by Java block and by Bedrock block.
struct Blocks {
    java: HashMap<String, Vec<usize>>,
    bedrock: HashMap<&'static str, Vec<usize>>,
    states: Vec<(BlockState, BedrockState)>,
}

fn blocks() -> &'static Blocks {
    static TABLE: OnceLock<Blocks> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut out = Blocks { java: HashMap::new(), bedrock: HashMap::new(), states: Vec::new() };
        for text in table::java_states() {
            let Ok(java) = text.parse::<BlockState>() else { continue };
            let Some(bedrock) = table::bedrock_state(&java) else { continue };
            let n = out.states.len();
            out.java.entry(java.name.clone()).or_default().push(n);
            out.bedrock.entry(bedrock.name).or_default().push(n);
            out.states.push((java, bedrock));
        }
        out
    })
}

fn state_text(name: &str, properties: &[(&'static str, Value)]) -> String {
    let props: Vec<String> = properties
        .iter()
        .map(|(k, v)| match v {
            Value::Byte(b) => format!("\"{k}\"={}", *b != 0),
            Value::Int(n) => format!("\"{k}\"={n}"),
            Value::String(s) => format!("\"{k}\"=\"{s}\""),
        })
        .collect();
    if props.is_empty() { name.to_owned() } else { format!("{name} [{}]", props.join(",")) }
}

/// A Java block as written: its name, and the properties it says.
fn java_block(word: &str) -> Result<BlockState, String> {
    if word.starts_with('#') {
        return no("a tag of blocks");
    }
    if word.contains('{') {
        return no("a block's data");
    }
    let mut state: BlockState = full(word).parse().map_err(|_| "a block written otherwise".to_owned())?;
    for (k, v) in &mut state.properties {
        *k = k.trim().to_owned();
        *v = v.trim().to_owned();
    }
    Ok(state)
}

/// The Bedrock block to place for a Java one.
fn placed(word: &str) -> Made {
    let java = java_block(word)?;
    let name = short(&java.name);
    // Their colour, turn or plant is in the block entity in Bedrock, which a command cannot say.
    let kept_beside = ["_bed", "_banner", "_head", "_skull", "shulker_box"].iter().any(|e| name.ends_with(e))
        || name.starts_with("potted_");
    let wet = java.property("waterlogged") == Some("true");
    let complete = cubit_registry::complete(&java, table::JAVA_DATA_VERSION);
    let known = cubit_registry::state_problem(table::JAVA_DATA_VERSION, &java).is_none();
    let made = table::bedrock_state(&complete).filter(|b| table::in_game(b.name) && has_block_word(b.name));
    match made {
        Some(b) if known && !kept_beside && !wet => Ok(state_text(b.name, &b.properties)),
        _ => no(format!("block {}", java.name)),
    }
}

/// The Bedrock block that is there wherever a Java one of such properties
/// is, and nowhere else: its name and the properties all of them share.
fn sought(word: &str) -> Made {
    let java = java_block(word)?;
    if java.name == "minecraft:air" {
        return Ok(java.name);
    }
    let all = blocks();
    let fits = |s: &BlockState| java.properties.iter().all(|(k, v)| s.property(k) == Some(v));
    let of = all.java.get(&java.name).map(Vec::as_slice).unwrap_or_default();
    let wanted: HashSet<usize> = of.iter().copied().filter(|n| fits(&all.states[*n].0)).collect();
    let mut found = wanted.iter().map(|n| &all.states[*n].1);
    let apart = || format!("a test for block {}", java.name);
    let first = found.next().ok_or_else(apart)?;
    let mut shared = first.properties.clone();
    for b in found {
        if b.name != first.name {
            return Err(apart());
        }
        shared.retain(|p| b.properties.contains(p));
    }
    // Another block, or another state of it, that would pass such a test too.
    let others = || all.bedrock[first.name].iter().filter(|n| !wanted.contains(n)).map(|n| &all.states[*n].1);
    if others().any(|o| shared.iter().all(|p| o.properties.contains(p))) {
        return Err(apart());
    }
    if others().next().is_none() {
        shared.clear();
    }
    if !has_block_word(first.name) {
        return Err(apart());
    }
    Ok(state_text(first.name, &shared))
}

// ----- Items

/// An item as Bedrock's name and number.
fn item(word: &str) -> Result<(&'static str, i64), String> {
    if word.contains('{') && !word.contains('[') {
        return no("an item's data");
    }
    if word.starts_with('#') || word.starts_with('*') {
        return no("a tag of items");
    }
    let (id, components) = match word.split_once('[') {
        Some((id, c)) => (id, c.strip_suffix(']').ok_or("an item written otherwise")?),
        None => (word, ""),
    };
    let mut set = Compound::new();
    for c in split(components, |c| c == ',').ok_or("an item written otherwise")? {
        if c.trim().is_empty() {
            continue;
        }
        let (key, value) = c.split_once('=').ok_or("an item's data")?;
        set.insert(full(key.trim()), snbt::parse(value.trim()).map_err(|_| "an item's data".to_owned())?);
    }
    let mut stack = Compound::new();
    stack.insert("id", Tag::String(full(id).into()));
    stack.insert("count", Tag::Int(1));
    stack.insert("components", Tag::Compound(set));
    let mut lost = Vec::new();
    let made =
        crate::convert::bedrock_stack(&stack, &mut lost).ok_or_else(|| format!("item {}", full(id)))?;
    if made.get_str("Name") == Some("minecraft:written_book") {
        return no("item minecraft:written_book");
    }
    if !lost.is_empty() || made.get_compound("tag").is_some_and(|t| !t.is_empty()) {
        return no("an item's data");
    }
    let name = made.get_str("Name").and_then(|n| table::items().iter().find(|i| i.id == n));
    let name = name.ok_or_else(|| format!("item {}", full(id)))?;
    Ok((name.id, made.get_i64("Damage").unwrap_or(0)))
}

/// Bedrock's slot for a Java one; a player's where `player`.
fn slot(java: &str, block: bool) -> Made {
    let (kind, n) = match java.rsplit_once('.') {
        Some((k, n)) => match n.parse::<u32>() {
            Ok(n) => (k, Some(n)),
            Err(_) => (java, None),
        },
        None => (java, None),
    };
    Ok(match (kind, n) {
        ("container", Some(n)) if block => format!("slot.container {n}"),
        _ if block => return no(format!("slot {java}")),
        ("weapon" | "weapon.mainhand", None) => "slot.weapon.mainhand 0".to_owned(),
        ("weapon.offhand", None) => "slot.weapon.offhand 0".to_owned(),
        ("armor.head" | "armor.chest" | "armor.legs" | "armor.feet", None) => format!("slot.{java} 0"),
        ("hotbar", Some(n)) if n < 9 => format!("slot.hotbar {n}"),
        ("inventory", Some(n)) if n < 27 => format!("slot.inventory {n}"),
        ("enderchest", Some(n)) if n < 27 => format!("slot.enderchest {n}"),
        _ => return no(format!("slot {java}")),
    })
}

// ----- The commands

fn json_text(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c if u32::from(c) < 0x20 => _ = write!(out, "\\u{:04x}", u32::from(c)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

struct Translator {
    plainer: bool,
}

impl Translator {
    fn command(&mut self, java: &str) -> Made {
        let mut w = Words { text: java };
        let name = w.need("name")?;
        let name = short(name);
        let w = &mut w;
        let made = match name {
            "execute" => return self.execute(w),
            "say" => format!("say {}", said(w.rest())?),
            "me" => format!("me {}", said(w.rest())?),
            "tell" | "msg" | "w" => format!("tell {} {}", target(w.need("target")?)?, said(w.rest())?),
            "tellraw" => {
                let to = target(w.need("target")?)?;
                format!("tellraw {to} {}", self.raw_text(w.rest())?)
            }
            "title" => self.title(w)?,
            "give" => {
                let to = target(w.need("target")?)?;
                let (name, number) = item(w.need("item")?)?;
                let count = w.next().map_or(Ok("1".to_owned()), whole)?;
                format!("give {to} {name} {count} {number}")
            }
            "clear" => clear(w)?,
            "item" => {
                let kind = (w.need("verb")?, w.need("holder")?);
                match kind {
                    ("replace", "entity") => replace_item(w, false, true)?,
                    ("replace", "block") => replace_item(w, true, true)?,
                    _ => return no("item modify"),
                }
            }
            "replaceitem" => match w.need("holder")? {
                "entity" => replace_item(w, false, false)?,
                "block" => replace_item(w, true, false)?,
                _ => return no("an argument Bedrock's command has not"),
            },
            "setblock" => {
                let at = place(w)?;
                let block = placed(w.need("block")?)?;
                let how = match w.next() {
                    None => "replace",
                    Some(m @ ("destroy" | "keep" | "replace")) => m,
                    Some(m) => return no(format!("setblock {m}")),
                };
                format!("setblock {at} {block} {how}")
            }
            "fill" => {
                let (from, to) = (place(w)?, place(w)?);
                let block = placed(w.need("block")?)?;
                let how = match w.next() {
                    None => "replace".to_owned(),
                    Some("replace") => match w.next() {
                        Some(filter) => format!("replace {}", sought(filter)?),
                        None => "replace".to_owned(),
                    },
                    Some(m @ ("destroy" | "hollow" | "keep" | "outline")) => m.to_owned(),
                    Some(m) => return no(format!("fill {m}")),
                };
                format!("fill {from} {to} {block} {how}")
            }
            "clone" => {
                let boxed = [place(w)?, place(w)?, place(w)?].join(" ");
                let mode = |m: Option<&str>| match m {
                    None => Ok("normal"),
                    Some("normal") => Ok("normal"),
                    Some("force") => Ok("force"),
                    Some("move") => Ok("move"),
                    Some(m) => no(format!("clone {m}")),
                };
                match w.next() {
                    None => format!("clone {boxed}"),
                    Some(m @ ("replace" | "masked")) => format!("clone {boxed} {m} {}", mode(w.next())?),
                    Some("filtered") => {
                        let block = sought(w.need("block")?)?;
                        format!("clone {boxed} filtered {} {block}", mode(w.next())?)
                    }
                    Some(m) => return no(format!("clone {m}")),
                }
            }
            "summon" => {
                let word = w.need("entity")?;
                let kind = entity_type(word)?;
                let kind = summoned(&kind).ok_or_else(|| format!("summoning {}", full(word)))?;
                match w.text.trim() {
                    "" => format!("summon {kind}"),
                    _ => format!("summon {kind} {}", place(w)?),
                }
            }
            "kill" => match w.next() {
                Some(t) => format!("kill {}", target(t)?),
                None => "kill @s".to_owned(),
            },
            "tp" | "teleport" => teleport(w)?,
            "effect" => effect(w)?,
            "enchant" => {
                let to = target(w.need("target")?)?;
                let id = full(w.need("enchantment")?);
                let e = table::enchantment_of_java(&id).ok_or_else(|| format!("enchantment {id}"))?;
                format!("enchant {to} {} {}", e.name, w.next().map_or(Ok("1".to_owned()), whole)?)
            }
            "experience" | "xp" => experience(w)?,
            "gamemode" => {
                let mode = gamemode(w.need("mode")?)?;
                format!("gamemode {mode} {}", target(w.next().unwrap_or("@s"))?)
            }
            "difficulty" => match w.need("difficulty")? {
                d @ ("peaceful" | "easy" | "normal" | "hard") => format!("difficulty {d}"),
                _ => return no("a difficulty by another name"),
            },
            "gamerule" => gamerule(w)?,
            "time" => time(w)?,
            "weather" => {
                let kind = w.need("weather")?;
                if !matches!(kind, "clear" | "rain" | "thunder") {
                    return no("a weather by another name");
                }
                // A bare number was seconds before 1.19.4 and is ticks since.
                match w.next() {
                    None => format!("weather {kind}"),
                    Some(t) if t.ends_with(['s', 'd', 't']) => format!("weather {kind} {}", ticks(t)?),
                    Some(_) => return no("a weather's length without its unit"),
                }
            }
            "tag" => {
                let to = target(w.need("target")?)?;
                match w.need("verb")? {
                    "list" => format!("tag {to} list"),
                    v @ ("add" | "remove") => format!("tag {to} {v} {}", named(w.need("tag")?)),
                    _ => return no("an argument Bedrock's command has not"),
                }
            }
            "scoreboard" => self.scoreboard(w)?,
            "setworldspawn" => match w.text.trim() {
                "" => "setworldspawn".to_owned(),
                _ => format!("setworldspawn {}", place(w)?),
            },
            "spawnpoint" => match w.next() {
                None => "spawnpoint".to_owned(),
                Some(t) if w.text.trim().is_empty() => format!("spawnpoint {}", target(t)?),
                Some(t) => format!("spawnpoint {} {}", target(t)?, place(w)?),
            },
            "spreadplayers" => {
                let mut out = vec!["spreadplayers".to_owned()];
                for what in ["place", "place"] {
                    out.push(coordinate(w.need(what)?)?);
                }
                out.push(number(w.need("distance")?)?);
                out.push(number(w.need("range")?)?);
                match w.need("teams")? {
                    // Bedrock has no teams, so nobody is in one.
                    "true" | "false" => out.push(target(w.need("target")?)?),
                    m => return no(format!("spreadplayers {m}")),
                }
                out.join(" ")
            }
            "ride" => {
                let who = target(w.need("target")?)?;
                match w.need("verb")? {
                    "mount" => format!("ride {who} start_riding {}", target(w.need("vehicle")?)?),
                    "dismount" => format!("ride {who} stop_riding"),
                    _ => return no("an argument Bedrock's command has not"),
                }
            }
            "damage" => {
                format!("damage {} {}", target(w.need("target")?)?, whole(w.need("amount")?)?)
            }
            "recipe" => recipe(w)?,
            "stopsound" => format!("stopsound {}", target(w.need("target")?)?),
            "kick" => {
                let who = target(w.need("target")?)?;
                format!("kick {who} {}", w.rest()).trim_end().to_owned()
            }
            "list" => "list".to_owned(),
            other => return no(other),
        };
        w.end()?;
        Ok(made)
    }

    fn execute(&mut self, w: &mut Words<'_>) -> Made {
        let mut out = String::from("execute");
        while let Some(sub) = w.next() {
            let part = match sub {
                "run" => {
                    let command = self.command(w.rest())?;
                    return Ok(format!("{out} run {command}"));
                }
                "as" | "at" => target(w.need("target")?)?,
                "align" => match w.need("axes")? {
                    a if !a.is_empty() && a.chars().all(|c| "xyz".contains(c)) => a.to_owned(),
                    _ => return no("axes written otherwise"),
                },
                "anchored" => anchor(w)?.to_owned(),
                "in" => match short(w.need("dimension")?) {
                    "overworld" => "overworld".to_owned(),
                    "the_nether" => "nether".to_owned(),
                    "the_end" => "the_end".to_owned(),
                    _ => return no("a dimension of its own"),
                },
                "facing" => {
                    if w.text.trim_start().starts_with("entity ") {
                        w.next();
                        let who = target(w.need("target")?)?;
                        format!("entity {who} {}", anchor(w)?)
                    } else {
                        place(w)?
                    }
                }
                "positioned" | "rotated" => {
                    let rest = w.text.trim_start();
                    if rest.starts_with("as ") {
                        w.next();
                        format!("as {}", target(w.need("target")?)?)
                    } else if rest.starts_with("over ") {
                        return no("execute positioned over");
                    } else if sub == "positioned" {
                        place(w)?
                    } else {
                        format!("{} {}", coordinate(w.need("angle")?)?, coordinate(w.need("angle")?)?)
                    }
                }
                "if" | "unless" => condition(w)?,
                other => return no(format!("execute {other}")),
            };
            let _ = write!(out, " {sub} {part}");
        }
        // Without a command it is a test, whose last word is a condition.
        Ok(out)
    }

    fn title(&mut self, w: &mut Words<'_>) -> Made {
        let to = target(w.need("target")?)?;
        Ok(match w.need("verb")? {
            v @ ("clear" | "reset") => format!("title {to} {v}"),
            "times" => {
                let mut out = format!("title {to} times");
                for _ in 0..3 {
                    let _ = write!(out, " {}", ticks(w.need("time")?)?);
                }
                out
            }
            v @ ("title" | "subtitle" | "actionbar") => {
                format!("titleraw {to} {v} {}", self.raw_text(w.rest())?)
            }
            _ => return no("an argument Bedrock's command has not"),
        })
    }

    fn scoreboard(&mut self, w: &mut Words<'_>) -> Made {
        let of = |w: &mut Words<'_>| -> Made {
            let word = w.need("score holder")?;
            if word == "*" { Ok(word.to_owned()) } else { target(word) }
        };
        let kind = (w.need("part")?, w.need("verb")?);
        Ok(match kind {
            ("objectives", "list") => "scoreboard objectives list".to_owned(),
            ("objectives", "add") => {
                let name = named(w.need("objective")?);
                let criterion = w.need("criterion")?;
                if criterion != "dummy" {
                    return no(format!("the criterion {}", criterion.split(':').next().unwrap_or_default()));
                }
                match w.rest() {
                    "" => format!("scoreboard objectives add {name} dummy"),
                    shown => {
                        let shown = component(shown)?;
                        let (text, lost) = bedrock_text(&shown, PLAIN);
                        self.plainer |= lost;
                        format!("scoreboard objectives add {name} dummy {}", quoted(&text))
                    }
                }
            }
            ("objectives", "remove") => {
                format!("scoreboard objectives remove {}", named(w.need("objective")?))
            }
            ("objectives", "setdisplay") => {
                let slot = match w.need("slot")? {
                    s @ ("list" | "sidebar") => s,
                    "below_name" | "belowName" => "belowname",
                    _ => return no("a team's sidebar"),
                };
                let what = w.next().map(|o| format!(" {}", named(o))).unwrap_or_default();
                format!("scoreboard objectives setdisplay {slot}{what}")
            }
            ("players", v @ ("set" | "add" | "remove")) => {
                let who = of(w)?;
                let (what, n) = (named(w.need("objective")?), whole(w.need("score")?)?);
                format!("scoreboard players {v} {who} {what} {n}")
            }
            ("players", "reset") => {
                let who = of(w)?;
                let what = w.next().map(|o| format!(" {}", named(o))).unwrap_or_default();
                format!("scoreboard players reset {who}{what}")
            }
            ("players", "list") => match w.next() {
                Some(t) => format!("scoreboard players list {}", target(t)?),
                None => "scoreboard players list".to_owned(),
            },
            ("players", "operation") => {
                let (who, what) = (of(w)?, named(w.need("objective")?));
                let how = match w.need("operation")? {
                    o @ ("+=" | "-=" | "*=" | "/=" | "%=" | "=" | "<" | ">" | "><") => o,
                    _ => return no("an operation by another name"),
                };
                let (from, other) = (of(w)?, named(w.need("objective")?));
                format!("scoreboard players operation {who} {what} {how} {from} {other}")
            }
            (part, verb) => return no(format!("scoreboard {part} {verb}")),
        })
    }

    /// A text component as Bedrock's raw text.
    fn raw_text(&mut self, text: &str) -> Made {
        let (parts, lost) = bedrock_parts(&component(text)?).ok_or("a text the game puts in itself")?;
        self.plainer |= lost;
        let mut out = Vec::new();
        for part in parts {
            out.push(match part {
                Part::Text(t) => format!("{{\"text\":{}}}", json_text(&t)),
                Part::Selector(s) => format!("{{\"selector\":{}}}", json_text(&target(&s)?)),
                Part::Score { name, objective } => {
                    let who = if name == "*" { name } else { target(&name)? };
                    // A name in quotes only where a command is read.
                    let who = unquoted(&who);
                    format!(
                        "{{\"score\":{{\"name\":{},\"objective\":{}}}}}",
                        json_text(&who),
                        json_text(&objective)
                    )
                }
            });
        }
        Ok(format!("{{\"rawtext\":[{}]}}", out.join(",")))
    }
}

/// A text component as a command has it: SNBT since 1.21.5, JSON before,
/// which reads as SNBT.
fn component(text: &str) -> Result<Tag, String> {
    snbt::parse_mixed(text).map_err(|_| "a text written otherwise".to_owned())
}

fn anchor(w: &mut Words<'_>) -> Result<&'static str, String> {
    match w.need("anchor")? {
        "eyes" => Ok("eyes"),
        "feet" => Ok("feet"),
        _ => no("an anchor by another name"),
    }
}

fn condition(w: &mut Words<'_>) -> Made {
    Ok(match w.need("condition")? {
        "entity" => format!("entity {}", target(w.need("target")?)?),
        "block" => format!("block {} {}", place(w)?, sought(w.need("block")?)?),
        "blocks" => {
            let boxed = [place(w)?, place(w)?, place(w)?].join(" ");
            match w.need("mode")? {
                m @ ("all" | "masked") => format!("blocks {boxed} {m}"),
                _ => return no("a mode by another name"),
            }
        }
        "score" => {
            let (who, what) = (target(w.need("score holder")?)?, named(w.need("objective")?));
            match w.need("comparison")? {
                "matches" => {
                    let r = w.need("range")?;
                    range(r)?;
                    format!("score {who} {what} matches {r}")
                }
                c @ ("<" | "<=" | "=" | ">=" | ">") => {
                    let (other, of) = (target(w.need("score holder")?)?, named(w.need("objective")?));
                    format!("score {who} {what} {c} {other} {of}")
                }
                _ => return no("a comparison by another name"),
            }
        }
        other => return no(format!("execute if {other}")),
    })
}

/// A message, the selectors in it translated.
fn said(text: &str) -> Made {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('@') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let mut chars = rest.chars().skip(1);
        let known = chars.next().is_some_and(|c| "paresn".contains(c));
        let next = chars.next();
        if !known || next.is_some_and(|c| c.is_alphanumeric() || c == '_') {
            // An at sign of the text; Bedrock looks for a selector behind every one.
            return no("an @ in a message");
        }
        let end = if next == Some('[') {
            rest.char_indices()
                .filter(|(_, c)| *c == ']')
                .map(|(i, _)| i + 1)
                .find(|i| split(&rest[..*i], |_| false).is_some())
                .ok_or("a selector written otherwise")?
        } else {
            2
        };
        out.push_str(&target(&rest[..end])?);
        rest = &rest[end..];
    }
    out.push_str(rest);
    Ok(out)
}

fn clear(w: &mut Words<'_>) -> Made {
    let Some(who) = w.next() else { return Ok("clear @s".to_owned()) };
    let who = target(who)?;
    let Some(what) = w.next() else { return Ok(format!("clear {who}")) };
    if what == "*" {
        return match w.next() {
            None => Ok(format!("clear {who}")),
            Some(_) => no("a number of any items"),
        };
    }
    if what.contains(['[', '{', '#']) {
        return no("a test of an item's data");
    }
    let (name, number) = item(what)?;
    // Where the number tells items apart (a bed's colour) it is said, else any will do.
    let apart = table::items().iter().filter(|i| i.id == name).count() > 1
        || (name == "minecraft:filled_map" && number > 0);
    let number = if apart { number } else { -1 };
    Ok(match w.next() {
        Some(most) => format!("clear {who} {name} {number} {}", whole(most)?),
        None => format!("clear {who} {name} {number}"),
    })
}

fn replace_item(w: &mut Words<'_>, block: bool, with: bool) -> Made {
    let whom =
        if block { format!("block {}", place(w)?) } else { format!("entity {}", target(w.need("target")?)?) };
    let slot = slot(w.need("slot")?, block)?;
    if with && w.need("source")? != "with" {
        return no("item replace from");
    }
    let what = w.need("item")?;
    let (name, number) = match short(what) {
        "air" => ("air", 0),
        _ => item(what)?,
    };
    let count = w.next().map_or(Ok("1".to_owned()), whole)?;
    Ok(format!("replaceitem {whom} {slot} {name} {count} {number}"))
}

fn teleport(w: &mut Words<'_>) -> Made {
    let is_place =
        |t: &str| t.starts_with(['~', '^', '-', '.']) || t.starts_with(|c: char| c.is_ascii_digit());
    let first = w.need("target")?;
    let left = Words { text: w.text }.count();
    // A place takes three words, a target one, whatever it is called.
    if is_place(first) && left == 2 {
        let at = [coordinate(first)?, coordinate(w.need("place")?)?, coordinate(w.need("place")?)?];
        return Ok(format!("tp {}", at.join(" ")));
    }
    let who = target(first)?;
    if left == 0 {
        return Ok(format!("tp {who}"));
    }
    if left == 1 {
        return Ok(format!("tp {who} {}", target(w.need("target")?)?));
    }
    let at = place(w)?;
    let Some(next) = w.next() else { return Ok(format!("tp {who} {at}")) };
    if next != "facing" {
        let pitch = coordinate(w.need("angle")?)?;
        return Ok(format!("tp {who} {at} {} {pitch}", coordinate(next)?));
    }
    if w.text.trim_start().starts_with("entity ") {
        w.next();
        let seen = target(w.need("target")?)?;
        if w.next().is_some_and(|a| a != "feet") {
            return no("tp facing an entity's eyes");
        }
        return Ok(format!("tp {who} {at} facing {seen}"));
    }
    Ok(format!("tp {who} {at} facing {}", place(w)?))
}

fn effect(w: &mut Words<'_>) -> Made {
    let name = |id: &str| -> Made {
        match short(id) {
            "hero_of_the_village" => Ok("village_hero".to_owned()),
            n if crate::effects::knows(n) => Ok(n.to_owned()),
            _ => no(format!("effect {}", full(id))),
        }
    };
    Ok(match w.need("verb")? {
        "clear" => {
            let who = target(w.next().unwrap_or("@s"))?;
            match w.next() {
                Some(e) => format!("effect {who} clear {}", name(e)?),
                None => format!("effect {who} clear"),
            }
        }
        "give" => {
            let mut out = format!("effect {} {}", target(w.need("target")?)?, name(w.need("effect")?)?);
            if let Some(length) = w.next() {
                let length = if length == "infinite" { length.to_owned() } else { whole(length)? };
                let _ = write!(out, " {length}");
            }
            if let Some(strength) = w.next() {
                let _ = write!(out, " {}", whole(strength)?);
            }
            match w.next() {
                Some(hidden @ ("true" | "false")) => _ = write!(out, " {hidden}"),
                None => {}
                Some(_) => return no("an argument Bedrock's command has not"),
            }
            out
        }
        _ => return no("an effect as before 1.13"),
    })
}

fn experience(w: &mut Words<'_>) -> Made {
    if w.need("verb")? != "add" {
        return no("experience but for add");
    }
    let who = target(w.need("target")?)?;
    let n = whole(w.need("amount")?)?;
    match w.next() {
        None | Some("points") if n.starts_with('-') => no("taking experience points"),
        None | Some("points") => Ok(format!("xp {n} {who}")),
        Some("levels") => Ok(format!("xp {n}L {who}")),
        Some(_) => no("an argument Bedrock's command has not"),
    }
}

fn gamerule(w: &mut Words<'_>) -> Made {
    let java = w.need("rule")?;
    let (key, opposite) = cubit_registry::rule(java);
    let found = table::game_rules().iter().find(|r| cubit_registry::rule(r.info.id).0 == key);
    let Some(rule) = found else { return no(format!("the game rule {java}")) };
    let Some(value) = w.next() else { return Ok(format!("gamerule {}", rule.info.id)) };
    let value = match (value, opposite) {
        ("true", true) => "false".to_owned(),
        ("false", true) => "true".to_owned(),
        ("true" | "false", _) => value.to_owned(),
        _ => whole(value)?,
    };
    let is_flag = matches!(value.as_str(), "true" | "false");
    if is_flag != (rule.info.kind == cubit_registry::RuleKind::Bool) {
        return no(format!("the game rule {java}"));
    }
    Ok(format!("gamerule {} {value}", rule.info.id))
}

fn time(w: &mut Words<'_>) -> Made {
    Ok(match (w.need("verb")?, w.need("time")?) {
        // As numbers: Bedrock's own words go on to the next day.
        ("set", "day") => "time set 1000".to_owned(),
        ("set", "noon") => "time set 6000".to_owned(),
        ("set", "night") => "time set 13000".to_owned(),
        ("set", "midnight") => "time set 18000".to_owned(),
        (v @ ("set" | "add"), t) => format!("time {v} {}", ticks(t)?),
        ("query", t @ ("daytime" | "gametime" | "day")) => format!("time query {t}"),
        _ => return no("a time by another name"),
    })
}

fn recipe(w: &mut Words<'_>) -> Made {
    let verb = match w.need("verb")? {
        v @ ("give" | "take") => v,
        _ => return no("an argument Bedrock's command has not"),
    };
    let who = target(w.need("target")?)?;
    let what = w.need("recipe")?;
    if what == "*" {
        return Ok(format!("recipe {verb} {who} *"));
    }
    match table::recipes().iter().find(|(java, _)| *java == short(what)).map(|(_, b)| b.as_slice()) {
        Some([one]) => Ok(format!("recipe {verb} {who} {one}")),
        _ => no(format!("recipe {}", full(what))),
    }
}

/// What Bedrock's `summon` calls an entity type; `None` for one it does not
/// make (asked of the server, as is [`has_block_word`]).
fn summoned(bedrock: &str) -> Option<&str> {
    const NOT: [&str; 18] = [
        "area_effect_cloud",
        "breeze_wind_charge_projectile",
        "dragon_fireball",
        "ender_pearl",
        "eye_of_ender_signal",
        "falling_block",
        "fireball",
        "fishing_hook",
        "item",
        "leash_knot",
        "lingering_potion",
        "llama_spit",
        "ominous_item_spawner",
        "painting",
        "player",
        "shulker_bullet",
        "small_fireball",
        "wither_skull",
    ];
    match short(bedrock) {
        "villager_v2" => Some("minecraft:villager"),
        "zombie_villager_v2" => Some("minecraft:zombie_villager"),
        "thrown_trident" => None,
        name => (!NOT.contains(&name)).then_some(bedrock),
    }
}

/// Whether Bedrock's commands know a block of the game by its name.
fn has_block_word(bedrock: &str) -> bool {
    let name = short(bedrock);
    !(matches!(name, "end_gateway" | "moving_block")
        || name.ends_with("_concrete_double_slab")
        || name.ends_with("_wool_double_slab"))
}

impl Words<'_> {
    fn count(mut self) -> usize {
        std::iter::from_fn(|| self.next()).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn made(java: &str) -> String {
        match to_bedrock(java) {
            Ok(c) => c.text,
            Err(why) => format!("! {why}"),
        }
    }

    #[test]
    fn commands_are_bedrock_s_where_they_do_the_same() {
        for (java, bedrock) in [
            (
                "/execute as @a[distance=..5,limit=1,sort=furthest] at @s run tp @s ~ ~.5 ~",
                "execute as @a[r=5,c=-1] at @s run tp @s ~ ~0.5 ~",
            ),
            (
                "execute in the_nether if block ~ ~-1 ~ torch",
                "execute in nether if block ~ ~-1 ~ minecraft:torch [\"torch_facing_direction\"=\"top\"]",
            ),
            (
                "execute if block 0 1 2 lever[powered=true]",
                "execute if block 0 1 2 minecraft:lever [\"open_bit\"=true]",
            ),
            ("give @p red_bed 2", "give @p minecraft:bed 2 14"),
            ("give @p potion[potion_contents={potion:\"swiftness\"}]", "give @p minecraft:potion 1 14"),
            ("clear @a red_bed", "clear @a minecraft:bed 14"),
            ("clear @a diamond 3", "clear @a minecraft:diamond -1 3"),
            (
                "scoreboard players operation #a x += $b y",
                "scoreboard players operation \"#a\" x += \"$b\" y",
            ),
            ("time set day", "time set 1000"),
            ("gamerule minecraft:keep_inventory true", "gamerule keepInventory true"),
            ("effect give @s hero_of_the_village 5 1 true", "effect @s village_hero 5 1 true"),
            (
                "tp @p -3 64 .5 facing entity @e[type=pig,limit=1]",
                "tp @p -3 64 0.5 facing @e[type=minecraft:pig,c=1]",
            ),
            ("say hi @a[tag=a b]!", "say hi @a[tag=\"a b\"]!"),
            ("tell @a don't \"stop", "tell @a don't \"stop"),
            (
                r##"tellraw @a ["",{"text":"Hi ","color":"red"},{"selector":"@p[distance=..3]"},{"score":{"name":"#x","objective":"k"}}]"##,
                r##"tellraw @a {"rawtext":[{"text":"§cHi §r"},{"selector":"@p[r=3]"},{"score":{"name":"#x","objective":"k"}}]}"##,
            ),
        ] {
            assert_eq!(made(java), bedrock);
        }
    }

    #[test]
    fn what_bedrock_has_not_is_named_and_not_half_done() {
        for (java, why) in [
            ("execute as @a store result score a b run seed", "execute store"),
            ("execute as @a run particle flame", "particle"),
            ("kill @e[nbt={a:1b}]", "the selector's nbt="),
            ("give @p stick[custom_data={a:1}]", "an item's data"),
            ("setblock 0 0 0 chest{Items:[]}", "a block's data"),
            ("setblock 0 0 0 red_bed", "block minecraft:red_bed"),
            ("setblock 0 0 0 stone[a=b]", "block minecraft:stone"),
            ("execute if block 0 0 0 water", "a test for block minecraft:water"),
            ("summon creeper ~ ~ ~ {powered:1b}", "an argument Bedrock's command has not"),
            ("gamemode 1 @p", OLD),
            ("execute @p ~ ~ ~ say hi", OLD),
            ("testfor @a[r=3]", OLD),
            ("/tp @a[score_x_min=1] 1 2 3", OLD),
            ("setblock 1 2 3 wool 14", OLD),
            ("give @p minecraft:267", OLD),
            ("effect @p 1 20", OLD),
            ("summon ArmorStand ~ ~ ~", OLD),
            ("setblock ~ ~ ~ nothing_known", "block minecraft:nothing_known"),
            (r#"tellraw @a {"translate":"block.minecraft.stone"}"#, "a text the game puts in itself"),
            ("give", "a command without its target"),
            ("", "a command without its name"),
        ] {
            assert_eq!(made(java), format!("! {why}"), "{java}");
        }
    }

    #[test]
    fn no_text_stops_it() {
        for text in [
            "@",
            "tp [",
            "execute if",
            "say @a[",
            "tellraw @a {",
            "fill 1 2",
            "title @a times ü s",
            "ü",
            "tag @a add",
        ] {
            let _ = to_bedrock(text);
        }
    }
}
