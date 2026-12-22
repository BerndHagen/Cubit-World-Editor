//! Stringified NBT, as the game's commands and `/data get` write it:
//! `{name: "Steve", Health: 20.0f, Pos: [1.5d, 64.0d, -3.0d], Ids: [I; 1, 2]}`.
//!
//! [`to_snbt`] writes a tag in the game's notation: numbers with their
//! type's suffix (`b`, `s`, `L`, `f`, `d`, none for int), keys bare where
//! the game leaves them bare, strings in double quotes. [`parse`] reads the
//! notation back, also the forms the game accepts since 1.21.5 (`true`,
//! `false`, `_` in numbers, hexadecimal and binary, unsigned suffixes). A
//! parsed tag written back is what the game would write, so a value shown
//! can be edited and read again without loss.

use crate::{Compound, List, Tag, TagKind};

/// The game's notation of `tag`.
pub fn to_snbt(tag: &Tag) -> String {
    let mut out = String::new();
    write(&mut out, tag);
    out
}

fn bare(key: &str) -> bool {
    !key.is_empty() && key.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '+'))
}

fn quote(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// A float or double as the shortest text that reads back to the same
/// value, always with a point, so it is not taken for an int.
fn decimal(text: String) -> String {
    if text.contains(['.', 'e', 'E', 'N', 'i']) { text } else { format!("{text}.0") }
}

fn write(out: &mut String, tag: &Tag) {
    match tag {
        Tag::Byte(v) => out.push_str(&format!("{v}b")),
        Tag::Short(v) => out.push_str(&format!("{v}s")),
        Tag::Int(v) => out.push_str(&v.to_string()),
        Tag::Long(v) => out.push_str(&format!("{v}L")),
        Tag::Float(v) => out.push_str(&format!("{}f", decimal(v.to_string()))),
        Tag::Double(v) => out.push_str(&format!("{}d", decimal(v.to_string()))),
        Tag::String(s) => quote(out, &s.to_string_lossy()),
        Tag::ByteArray(v) => array(out, 'B', v.iter().map(|b| format!("{b}b"))),
        Tag::IntArray(v) => array(out, 'I', v.iter().map(ToString::to_string)),
        Tag::LongArray(v) => array(out, 'L', v.iter().map(|l| format!("{l}L"))),
        Tag::List(l) => {
            out.push('[');
            for (i, item) in l.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                write(out, item);
            }
            out.push(']');
        }
        Tag::Compound(c) => {
            out.push('{');
            for (i, (k, v)) in c.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                let k = k.to_string_lossy();
                if bare(&k) {
                    out.push_str(&k);
                } else {
                    quote(out, &k);
                }
                out.push_str(": ");
                write(out, v);
            }
            out.push('}');
        }
    }
}

fn array(out: &mut String, kind: char, items: impl Iterator<Item = String>) {
    out.push('[');
    out.push(kind);
    out.push(';');
    for (i, item) in items.enumerate() {
        out.push_str(if i == 0 { " " } else { ", " });
        out.push_str(&item);
    }
    out.push(']');
}

/// Reads the game's notation of one value. The error says where it stopped and why.
pub fn parse(text: &str) -> Result<Tag, String> {
    whole(text, false)
}

/// The same, a list of several kinds allowed as in the games since 1.21.5,
/// which keep each value that is no compound in one, under an empty name.
/// A text component in a command is often such a list.
pub fn parse_mixed(text: &str) -> Result<Tag, String> {
    whole(text, true)
}

fn whole(text: &str, mixed: bool) -> Result<Tag, String> {
    let mut p = Parser { s: text.as_bytes(), text, i: 0, depth: 0, mixed };
    let tag = p.value()?;
    p.ws();
    if p.i != p.s.len() {
        return Err(p.err("text after the value"));
    }
    Ok(tag)
}

struct Parser<'a> {
    s: &'a [u8],
    text: &'a str,
    i: usize,
    depth: usize,
    /// Whether a list may hold several kinds.
    mixed: bool,
}

impl Parser<'_> {
    fn err(&self, why: &str) -> String {
        format!("{why} at character {}", self.text[..self.i.min(self.text.len())].chars().count() + 1)
    }

    fn ws(&mut self) {
        while self.s.get(self.i).is_some_and(u8::is_ascii_whitespace) {
            self.i += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.s.get(self.i).copied()
    }

    fn eat(&mut self, c: u8) -> bool {
        self.ws();
        if self.peek() == Some(c) {
            self.i += 1;
            true
        } else {
            false
        }
    }

    fn expect(&mut self, c: u8) -> Result<(), String> {
        if self.eat(c) { Ok(()) } else { Err(self.err(&format!("expected '{}'", c as char))) }
    }

    fn value(&mut self) -> Result<Tag, String> {
        self.ws();
        self.depth += 1;
        if self.depth > crate::MAX_DEPTH {
            return Err(self.err("nested too deeply"));
        }
        let tag = match self.peek() {
            Some(b'{') => self.compound().map(Tag::Compound),
            Some(b'[') => self.list(),
            Some(b'"' | b'\'') => self.quoted().map(|s| Tag::String(s.as_str().into())),
            Some(_) => self.word(),
            None => Err(self.err("expected a value")),
        };
        self.depth -= 1;
        tag
    }

    fn compound(&mut self) -> Result<Compound, String> {
        self.expect(b'{')?;
        let mut c = Compound::new();
        if self.eat(b'}') {
            return Ok(c);
        }
        loop {
            self.ws();
            let key = match self.peek() {
                Some(b'"' | b'\'') => self.quoted()?,
                _ => match self.bare_word() {
                    Some(k) => k,
                    None => return Err(self.err("expected a key")),
                },
            };
            self.expect(b':')?;
            let v = self.value()?;
            c.insert(key.as_str(), v);
            if self.eat(b'}') {
                return Ok(c);
            }
            self.expect(b',')?;
        }
    }

    fn list(&mut self) -> Result<Tag, String> {
        self.expect(b'[')?;
        // A typed array: [B; ...], [I; ...], [L; ...].
        let at = self.i;
        if let Some(kind @ (b'B' | b'I' | b'L')) = self.peek()
            && self.s.get(self.i + 1) == Some(&b';')
        {
            self.i += 2;
            let mut items = Vec::new();
            if !self.eat(b']') {
                loop {
                    items.push(self.value()?);
                    if self.eat(b']') {
                        break;
                    }
                    self.expect(b',')?;
                }
            }
            let whole = |t: &Tag| t.as_i64().filter(|_| !matches!(t, Tag::Float(_) | Tag::Double(_)));
            let bad = || format!("an array of {} holds whole numbers that fit", kind as char);
            return match kind {
                b'B' => items
                    .iter()
                    .map(|t| whole(t).and_then(|n| i8::try_from(n).ok()))
                    .collect::<Option<Vec<_>>>()
                    .map(Tag::ByteArray)
                    .ok_or_else(bad),
                b'I' => items
                    .iter()
                    .map(|t| whole(t).and_then(|n| i32::try_from(n).ok()))
                    .collect::<Option<Vec<_>>>()
                    .map(Tag::IntArray)
                    .ok_or_else(bad),
                _ => items.iter().map(whole).collect::<Option<Vec<_>>>().map(Tag::LongArray).ok_or_else(bad),
            };
        }
        self.i = at;
        let mut items = Vec::new();
        if !self.eat(b']') {
            loop {
                items.push(self.value()?);
                if self.eat(b']') {
                    break;
                }
                self.expect(b',')?;
            }
        }
        if self.mixed && items.iter().any(|t| t.kind() != items[0].kind()) {
            for item in items.iter_mut().filter(|t| t.as_compound().is_none()) {
                let mut c = Compound::new();
                c.insert("", item.clone());
                *item = Tag::Compound(c);
            }
        }
        List::from_items(items).map(Tag::List).map_err(|_| self.err("a list holds one kind of value"))
    }

    /// The character an escape gives by its number: `digits` of base 16
    /// behind it, or for `\u` two such where the first is half of a pair.
    /// Leaves `i` so that the two characters of a plain escape end it.
    fn code(&mut self, digits: usize) -> Result<char, String> {
        let at = |p: &Self, from: usize| {
            let hex = p.text.get(from..from + digits)?;
            hex.bytes().all(|b| b.is_ascii_hexdigit()).then(|| u32::from_str_radix(hex, 16).ok())?
        };
        let bad = |p: &Self| p.err("an escape the game does not know");
        let first = at(self, self.i + 2).ok_or_else(|| bad(self))?;
        self.i += digits;
        if digits == 4 && (0xd800..0xdc00).contains(&first) {
            let low = (self.text.get(self.i + 2..self.i + 4) == Some("\\u"))
                .then(|| at(self, self.i + 4))
                .flatten()
                .filter(|l| (0xdc00..0xe000).contains(l))
                .ok_or_else(|| bad(self))?;
            self.i += 2 + digits;
            return char::from_u32(0x1_0000 + ((first - 0xd800) << 10) + (low - 0xdc00))
                .ok_or_else(|| bad(self));
        }
        char::from_u32(first).ok_or_else(|| bad(self))
    }

    fn quoted(&mut self) -> Result<String, String> {
        let q = self.peek().ok_or_else(|| self.err("expected a string"))?;
        self.i += 1;
        let start = self.i;
        let mut out = String::new();
        let mut from = start;
        while let Some(c) = self.peek() {
            if c == q {
                out.push_str(&self.text[from..self.i]);
                self.i += 1;
                return Ok(out);
            }
            if c == b'\\' {
                out.push_str(&self.text[from..self.i]);
                let e = self.s.get(self.i + 1).copied().ok_or_else(|| self.err("an escape at the end"))?;
                out.push(match e {
                    b'n' => '\n',
                    b't' => '\t',
                    b'r' => '\r',
                    b'\\' => '\\',
                    b'"' => '"',
                    b'\'' => '\'',
                    b's' => ' ',
                    b'b' => '\u{8}',
                    b'f' => '\u{c}',
                    b'x' => self.code(2)?,
                    b'u' => self.code(4)?,
                    b'U' => self.code(8)?,
                    _ => return Err(self.err("an escape the game does not know")),
                });
                self.i += 2;
                from = self.i;
                continue;
            }
            self.i += 1;
        }
        Err(self.err("a string without its closing quote"))
    }

    fn bare_word(&mut self) -> Option<String> {
        let start = self.i;
        while self.peek().is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.' | b'+'))
        {
            self.i += 1;
        }
        (self.i > start).then(|| self.text[start..self.i].to_owned())
    }

    /// A bare word: a number with its suffix, `true` or `false`, else a string.
    fn word(&mut self) -> Result<Tag, String> {
        let start = self.i;
        let Some(word) = self.bare_word() else { return Err(self.err("expected a value")) };
        match word.as_str() {
            "true" => return Ok(Tag::Byte(1)),
            "false" => return Ok(Tag::Byte(0)),
            _ => {}
        }
        match number(&word) {
            Some(Ok(tag)) => Ok(tag),
            Some(Err(why)) => {
                self.i = start;
                Err(self.err(&why))
            }
            None => Ok(Tag::String(word.as_str().into())),
        }
    }
}

/// A number with its type, or `None` for a word that is not one.
fn number(word: &str) -> Option<Result<Tag, String>> {
    let lower = word.to_ascii_lowercase();
    let (negative, body) = match lower.strip_prefix('-') {
        Some(b) => (true, b),
        None => (false, lower.strip_prefix('+').unwrap_or(&lower)),
    };
    if !body.starts_with(|c: char| c.is_ascii_digit() || c == '.') {
        return None;
    }
    // Hexadecimal and binary whole numbers, from 1.21.5.
    let (radix, digits) = match body {
        b if b.starts_with("0x") => (16, &b[2..]),
        b if b.starts_with("0b")
            && b.len() > 2
            && b[2..].chars().all(|c| matches!(c, '0' | '1' | '_' | 's' | 'u' | 'b' | 'l' | 'i')) =>
        {
            (2, &b[2..])
        }
        b => (10, b),
    };
    let digits = digits.replace('_', "");
    let fits = |n: i128, lo: i128, hi: i128, kind: &str| {
        if (lo..=hi).contains(&n) { Ok(n) } else { Err(format!("{word} does not fit a {kind}")) }
    };
    let whole = |d: &str| -> Option<i128> {
        let d = d.trim_start_matches(['s', 'u']).trim_end_matches(['s', 'u']);
        i128::from_str_radix(d, radix).ok().map(|n| if negative { -n } else { n })
    };
    if radix == 10 {
        for (suffix, float) in [("f", true), ("d", false)] {
            if let Some(d) = digits.strip_suffix(suffix)
                && let Ok(x) = d.parse::<f64>()
            {
                let x = if negative { -x } else { x };
                #[allow(clippy::cast_possible_truncation)] // A float is what was asked for.
                return Some(Ok(if float { Tag::Float(x as f32) } else { Tag::Double(x) }));
            }
        }
        if digits.contains(['.', 'e']) {
            return digits.parse::<f64>().ok().map(|x| Ok(Tag::Double(if negative { -x } else { x })));
        }
    }
    let typed = [("b", 1u8), ("s", 2), ("l", 8), ("i", 4)];
    for (suffix, size) in typed {
        if let Some(d) = digits.strip_suffix(suffix)
            && let Some(n) = whole(d)
        {
            #[allow(clippy::cast_possible_truncation)] // Each is checked to fit first.
            return Some(match size {
                1 => fits(n, i128::from(i8::MIN), i128::from(i8::MAX), "byte").map(|n| Tag::Byte(n as i8)),
                2 => {
                    fits(n, i128::from(i16::MIN), i128::from(i16::MAX), "short").map(|n| Tag::Short(n as i16))
                }
                8 => fits(n, i128::from(i64::MIN), i128::from(i64::MAX), "long").map(|n| Tag::Long(n as i64)),
                _ => fits(n, i128::from(i32::MIN), i128::from(i32::MAX), "int").map(|n| Tag::Int(n as i32)),
            });
        }
    }
    let n = whole(&digits)?;
    #[allow(clippy::cast_possible_truncation)] // Checked to fit first.
    Some(fits(n, i128::from(i32::MIN), i128::from(i32::MAX), "int").map(|n| Tag::Int(n as i32)))
}

/// The kind of a value in words, as Cubit shows it: "Byte", "Int array".
pub fn kind_name(kind: TagKind) -> &'static str {
    match kind {
        TagKind::End => "Nothing",
        TagKind::Byte => "Byte",
        TagKind::Short => "Short",
        TagKind::Int => "Int",
        TagKind::Long => "Long",
        TagKind::Float => "Float",
        TagKind::Double => "Double",
        TagKind::ByteArray => "Byte array",
        TagKind::String => "Text",
        TagKind::List => "List",
        TagKind::Compound => "Compound",
        TagKind::IntArray => "Int array",
        TagKind::LongArray => "Long array",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_as_the_game_does_and_reads_back() {
        let tag = parse(r#"{name: "Ste\"ve", Health: 20.0f, "a key": 1b, Pos: [1.5d, 64.0d], Ids: [I; 1, -2], L: [L; 3L], B: [B; 1b], n: 7, s: 3s, t: 9L, e: [], c: {}}"#).unwrap();
        let text = to_snbt(&tag);
        assert_eq!(
            text,
            r#"{name: "Ste\"ve", Health: 20.0f, "a key": 1b, Pos: [1.5d, 64.0d], Ids: [I; 1, -2], L: [L; 3L], B: [B; 1b], n: 7, s: 3s, t: 9L, e: [], c: {}}"#
        );
        assert_eq!(parse(&text).unwrap(), tag, "read back the same");
    }

    #[test]
    fn reads_the_forms_the_game_accepts() {
        assert_eq!(parse(r#""\u00a7a\ud83d\ude00\x41""#).unwrap(), Tag::String("§a😀A".into()));
        assert!(parse(r#""\ud83dx""#).is_err() && parse(r#""\u00g7""#).is_err());
        assert!(parse(r#"["", {a: 1}]"#).is_err());
        assert_eq!(parse_mixed(r#"["", {a: 1}]"#).unwrap(), parse(r#"[{"": ""}, {a: 1}]"#).unwrap());
        assert_eq!(parse("true").unwrap(), Tag::Byte(1));
        assert_eq!(parse("1.5").unwrap(), Tag::Double(1.5));
        assert_eq!(parse("2F").unwrap(), Tag::Float(2.0));
        assert_eq!(parse("-0x10").unwrap(), Tag::Int(-16));
        assert_eq!(parse("1_000L").unwrap(), Tag::Long(1000));
        assert_eq!(parse("'single \"quoted\"'").unwrap(), Tag::String("single \"quoted\"".into()));
        assert_eq!(parse("stone").unwrap(), Tag::String("stone".into()));
        assert!(parse("minecraft:stone").is_err(), "a colon needs quotes, as in the game");
        assert_eq!(parse("1e3").unwrap(), Tag::Double(1000.0));
    }

    #[test]
    fn refuses_what_the_game_refuses() {
        assert!(parse("128b").is_err(), "beyond a byte");
        assert!(parse("[1, 2b]").is_err(), "a list of two kinds");
        assert!(parse("[B; 300]").is_err());
        assert!(parse("{a: 1").is_err());
        assert!(parse("\"open").is_err());
        assert!(parse("{a: 1} x").is_err());
        assert!(parse("2147483648").is_err(), "beyond an int");
    }
}
