//! Java's styled text in the form Bedrock shows: codes of `§` and a letter
//! within the text, which hold until the next `§r`.
//!
//! Bedrock has Java's sixteen colours by the same codes and eleven more,
//! named for materials; a colour of any other value takes the closest. Bold,
//! italic and obfuscated text have codes; underlined and struck text have
//! none (their letters in Java are two of Bedrock's materials), nor have
//! clicks, hovers and fonts.

use cubit_nbt::{Compound, List, Tag};

/// Every colour: its code, Java's name where it has one, and its value.
const COLOURS: [(char, &str, u32); 27] = [
    ('0', "black", 0x00_0000),
    ('1', "dark_blue", 0x00_00aa),
    ('2', "dark_green", 0x00_aa00),
    ('3', "dark_aqua", 0x00_aaaa),
    ('4', "dark_red", 0xaa_0000),
    ('5', "dark_purple", 0xaa_00aa),
    ('6', "gold", 0xff_aa00),
    ('7', "gray", 0xaa_aaaa),
    ('8', "dark_gray", 0x55_5555),
    ('9', "blue", 0x55_55ff),
    ('a', "green", 0x55_ff55),
    ('b', "aqua", 0x55_ffff),
    ('c', "red", 0xff_5555),
    ('d', "light_purple", 0xff_55ff),
    ('e', "yellow", 0xff_ff55),
    ('f', "white", 0xff_ffff),
    ('g', "", 0xdd_d605),
    ('h', "", 0xe3_d4d1),
    ('i', "", 0xce_caca),
    ('j', "", 0x44_3a3b),
    ('m', "", 0x97_1607),
    ('n', "", 0xb4_684d),
    ('p', "", 0xde_b12d),
    ('q', "", 0x47_a036),
    ('s', "", 0x2c_baa8),
    ('t', "", 0x21_497b),
    ('u', "", 0x9a_5cc6),
];

/// How a stretch of text looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Style {
    colour: Option<char>,
    bold: bool,
    italic: bool,
    obfuscated: bool,
}

/// An item's own name is shown in italics, unless it says otherwise.
pub const ITEM_NAME: Style = Style { colour: None, bold: false, italic: true, obfuscated: false };
/// A line of lore, in purple italics.
pub const LORE: Style = Style { colour: Some('5'), bold: false, italic: true, obfuscated: false };
/// Text without a look of its own: a sign's, a book's, an entity's name.
pub const PLAIN: Style = Style { colour: None, bold: false, italic: false, obfuscated: false };

fn colour_of(name: &str) -> Option<char> {
    if let Some(value) = name.strip_prefix('#').and_then(|h| u32::from_str_radix(h, 16).ok()) {
        let parts = |v: u32| [v >> 16 & 255, v >> 8 & 255, v & 255];
        let apart = |c: u32| -> u32 {
            parts(c).into_iter().zip(parts(value)).map(|(a, b)| a.abs_diff(b).pow(2)).sum()
        };
        return COLOURS.iter().min_by_key(|(.., c)| apart(*c)).map(|(code, ..)| *code);
    }
    COLOURS.iter().find(|(_, n, _)| !n.is_empty() && *n == name).map(|(code, ..)| *code)
}

/// A stretch of a text the game puts together as it shows it.
#[derive(Debug, PartialEq, Eq)]
pub enum Part {
    Text(String),
    /// The names of who a selector finds.
    Selector(String),
    /// Somebody's score.
    Score {
        name: String,
        objective: String,
    },
}

struct Writer {
    /// What came before `out`, where the text is wanted in parts.
    parts: Option<Vec<Part>>,
    /// Whether it held what the game puts in itself and has no part for.
    unknown: bool,
    out: String,
    base: Style,
    now: Style,
    /// Whether a line began since the last codes: they are said again in it.
    fresh: bool,
    /// Whether something was left out: a style without a code, a text the
    /// game puts in itself.
    lost: bool,
}

impl Writer {
    /// Adds a stretch of text of a style, with the codes that need saying.
    fn write(&mut self, text: &str, style: Style) {
        // Java's own codes for struck and underlined text are colours here.
        let text = if text.contains("§m") || text.contains("§n") {
            self.lost = true;
            text.replace("§m", "").replace("§n", "")
        } else {
            text.to_owned()
        };
        for (i, line) in text.split('\n').enumerate() {
            if i > 0 {
                self.out.push('\n');
                self.fresh = true;
            }
            if line.is_empty() {
                continue;
            }
            self.say(style);
            self.out.push_str(line);
        }
    }

    /// The codes of a style, where it is not the one already said.
    fn say(&mut self, style: Style) {
        let again = std::mem::take(&mut self.fresh) && self.now != self.base;
        if style != self.now || again {
            if self.now != self.base || self.base != Style::default() {
                self.out.push_str("§r");
            }
            if let Some(c) = style.colour {
                self.out.extend(['§', c]);
            }
            for (on, code) in [(style.bold, 'l'), (style.italic, 'o'), (style.obfuscated, 'k')] {
                if on {
                    self.out.extend(['§', code]);
                }
            }
            self.now = style;
        }
    }

    /// A part the game puts in; whether that is what `c` is.
    fn put_in(&mut self, c: &Compound, style: Style) -> bool {
        if self.parts.is_none() {
            return false;
        }
        let part = if let Some(s) = c.get_str("selector") {
            Part::Selector(s.to_owned())
        } else if let Some(s) = c.get_compound("score") {
            let (Some(name), Some(objective)) = (s.get_str("name"), s.get_str("objective")) else {
                self.unknown = true;
                return true;
            };
            Part::Score { name: name.to_owned(), objective: objective.to_owned() }
        } else {
            // A translation, a key, a place in the world's data: by names Bedrock has not.
            self.unknown |= ["translate", "keybind", "nbt", "object", "sprite", "player"]
                .iter()
                .any(|k| c.contains_key(k));
            return self.unknown;
        };
        self.say(style);
        let before = std::mem::take(&mut self.out);
        if let Some(parts) = &mut self.parts {
            if !before.is_empty() {
                parts.push(Part::Text(before));
            }
            parts.push(part);
        }
        true
    }

    fn part(&mut self, t: &Tag, style: Style) {
        match t {
            Tag::String(s) => self.write(&s.to_string_lossy(), style),
            Tag::Compound(c) => self.styled(c, style),
            // The first of a list gives the others its style.
            Tag::List(l) => {
                let mut parts = l.iter();
                let Some(first) = parts.next() else { return };
                let style = match first {
                    Tag::Compound(c) => self.style(c, style),
                    _ => style,
                };
                self.part(first, style);
                parts.for_each(|p| self.part(p, style));
            }
            _ => self.lost = true,
        }
    }

    fn styled(&mut self, c: &Compound, around: Style) {
        let style = self.style(c, around);
        // A list of mixed kinds wraps its plain parts under an empty name.
        if let Some(inner) = c.get("") {
            self.part(inner, style);
        }
        if self.put_in(c, style) {
        } else if let Some(text) = c.get_str("text") {
            self.write(text, style);
        } else if let Some(text) = c.get_str("fallback") {
            self.lost = true;
            self.write(text, style);
        }
        for part in c.get_list("extra").into_iter().flat_map(List::iter) {
            self.part(part, style);
        }
    }

    fn style(&mut self, c: &Compound, around: Style) -> Style {
        let mut style = around;
        for (k, v) in c.iter() {
            // Older versions took it in quotes too, as many maps have it.
            let on = v.as_i64() == Some(1) || v.as_str().is_some_and(|s| s.eq_ignore_ascii_case("true"));
            match k.to_string_lossy().as_ref() {
                "color" => match v.as_str().and_then(colour_of) {
                    Some(code) => style.colour = Some(code),
                    // A name Java does not have either.
                    None => self.lost = true,
                },
                "bold" => style.bold = on,
                "italic" => style.italic = on,
                "obfuscated" => style.obfuscated = on,
                "text" | "extra" | "fallback" | "type" | "" => {}
                "selector" | "score" if self.parts.is_some() => {}
                "underlined" | "strikethrough" if !on => {}
                _ => self.lost = true,
            }
        }
        style
    }
}

/// A Java text component (since 1.21.5 NBT: a string, a compound with `text`
/// and `extra`, or a list) as Bedrock's text, shown where text looks like
/// `base` on its own; and whether it held what Bedrock's text cannot say.
pub fn bedrock_text(t: &Tag, base: Style) -> (String, bool) {
    let mut w = Writer {
        parts: None,
        unknown: false,
        out: String::new(),
        base,
        now: base,
        fresh: false,
        lost: false,
    };
    w.part(t, base);
    (w.out, w.lost)
}

/// A Java text component of a command as Bedrock's raw text has it: in
/// stretches, and whether a style or a click was left out; `None` where the
/// game is to put in what Bedrock has not (a translation by its key).
pub fn bedrock_parts(t: &Tag) -> Option<(Vec<Part>, bool)> {
    let mut w = Writer {
        parts: Some(Vec::new()),
        unknown: false,
        out: String::new(),
        base: PLAIN,
        now: PLAIN,
        fresh: false,
        lost: false,
    };
    w.part(t, PLAIN);
    let mut parts = w.parts.take().unwrap_or_default();
    if !w.out.is_empty() || parts.is_empty() {
        parts.push(Part::Text(w.out));
    }
    (!w.unknown).then_some((parts, w.lost))
}

/// The lines of a sign as one text, without the empty ones at its end.
pub fn bedrock_lines<'t>(lines: impl Iterator<Item = &'t Tag>) -> (String, bool) {
    let mut w = Writer {
        parts: None,
        unknown: false,
        out: String::new(),
        base: PLAIN,
        now: PLAIN,
        fresh: false,
        lost: false,
    };
    for (i, line) in lines.enumerate() {
        if i > 0 {
            w.out.push('\n');
            w.fresh = true;
        }
        w.part(line, PLAIN);
    }
    (w.out.trim_end_matches('\n').to_owned(), w.lost)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(snbt: &str, base: Style) -> (String, bool) {
        bedrock_text(&cubit_nbt::snbt::parse(snbt).unwrap(), base)
    }

    #[test]
    fn styles_become_codes() {
        let plain = |s: &str| (s.to_owned(), false);
        assert_eq!(text(r#""Plain""#, PLAIN), plain("Plain"));
        assert_eq!(text(r#"{text: "Shop", color: "gold", bold: 1b}"#, PLAIN), plain("§6§lShop"));
        assert_eq!(
            text(
                r#"{text: "a", extra: [{text: "b", color: "red"}, {text: "c", bold: 1b}, {text: "d"}]}"#,
                PLAIN
            ),
            plain("a§cb§r§lc§rd")
        );
        // The first of a list styles the rest.
        assert_eq!(text(r#"[{text: "x", color: "aqua"}, {text: "y"}]"#, PLAIN), plain("§bxy"));
        // Any colour: the closest there is.
        assert_eq!(text(r##"{text: "x", color: "#FE5454"}"##, PLAIN), plain("§cx"));
        assert_eq!(text(r##"{text: "x", color: "#995CC5"}"##, PLAIN), plain("§ux"));
    }

    #[test]
    fn a_sign_s_lines_each_say_their_style() {
        let Tag::List(lines) = cubit_nbt::snbt::parse(
            r#"[{text: "Shop", color: "red"}, {text: "open", color: "red"}, {text: "9-5"}, {text: ""}]"#,
        )
        .unwrap() else {
            unreachable!()
        };
        assert_eq!(bedrock_lines(lines.iter()), ("§cShop\n§r§copen\n§r9-5".to_owned(), false));
    }

    #[test]
    fn a_name_looks_as_its_place_shows_it_unless_it_says_otherwise() {
        assert_eq!(text(r#""Blade""#, ITEM_NAME).0, "Blade");
        assert_eq!(text(r#"{text: "Blade", italic: 0b}"#, ITEM_NAME).0, "§rBlade");
        assert_eq!(text(r#"{text: "Blade", color: "red"}"#, ITEM_NAME).0, "§r§c§oBlade");
        assert_eq!(text(r#"{text: "Old", color: "gray", italic: 0b}"#, LORE).0, "§r§7Old");
        assert_eq!(text(r#"{text: "Old"}"#, LORE).0, "Old");
    }

    #[test]
    fn what_has_no_code_is_told() {
        assert_eq!(text(r#"{text: "a", underlined: 1b}"#, PLAIN), ("a".to_owned(), true));
        assert_eq!(text(r#"{text: "a", underlined: "true"}"#, PLAIN), ("a".to_owned(), true));
        assert_eq!(text(r#"{text: "a", bold: "true", italic: "false"}"#, PLAIN), ("§la".to_owned(), false));
        assert_eq!(text(r#"{text: "a", underlined: 0b}"#, PLAIN), ("a".to_owned(), false));
        assert_eq!(text(r#""§nold§r way""#, PLAIN), ("old§r way".to_owned(), true));
        assert_eq!(text(r#"{translate: "block.minecraft.stone"}"#, PLAIN), (String::new(), true));
        assert_eq!(text(r#"{translate: "a.b", fallback: "Stone"}"#, PLAIN), ("Stone".to_owned(), true));
    }
}
