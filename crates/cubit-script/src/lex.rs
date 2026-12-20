//! A script's text as tokens.

use crate::{ScriptError, at};

/// A token and where it stands.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Token {
    pub kind: Kind,
    /// Line and column ([`at`]).
    pub at: u32,
    /// Whether a line ends before it: a statement may end there without `;`.
    pub newline: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Kind {
    Number(f64),
    Text(String),
    /// The text pieces of a template, and the tokens of each `${...}` between them.
    Template(Vec<String>, Vec<Vec<Token>>),
    Name(String),
    /// A word of the language: not a variable's name.
    Word(&'static str),
    Sign(&'static str),
    End,
}

const WORDS: [&str; 43] = [
    "async",
    "await",
    "break",
    "case",
    "catch",
    "class",
    "const",
    "continue",
    "debugger",
    "default",
    "delete",
    "do",
    "else",
    "enum",
    "export",
    "extends",
    "false",
    "finally",
    "for",
    "function",
    "if",
    "import",
    "in",
    "instanceof",
    "let",
    "new",
    "null",
    "return",
    "super",
    "switch",
    "this",
    "throw",
    "true",
    "try",
    "typeof",
    "var",
    "void",
    "while",
    "with",
    "yield",
    "static",
    "implements",
    "interface",
];

/// Longest first, so the first that matches is the one meant.
const SIGNS: [&str; 59] = [
    ">>>=", "...", "===", "!==", "**=", "<<=", ">>=", ">>>", "&&=", "||=", "??=", "=>", "==", "!=", "<=",
    ">=", "&&", "||", "??", "?.", "++", "--", "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=", "<<", ">>",
    "**", "{", "}", "(", ")", "[", "]", ";", ",", "<", ">", "+", "-", "*", "/", "%", "&", "|", "^", "!", "~",
    "?", ":", "=", ".", "#", "@",
];

struct Lexer<'a> {
    text: &'a str,
    /// The byte the next token starts at, its line and the byte the line starts at.
    i: usize,
    line: u32,
    line_start: usize,
    /// How deep in templates within templates it is.
    depth: usize,
}

/// The tokens of a script, the last [`Kind::End`].
pub(crate) fn lex(text: &str) -> Result<Vec<Token>, ScriptError> {
    let mut lexer = Lexer { text, i: 0, line: 1, line_start: 0, depth: 0 };
    lexer.until(false)
}

impl Lexer<'_> {
    fn here(&self) -> u32 {
        let line = &self.text.as_bytes()[self.line_start..self.i.min(self.text.len())];
        // Beyond what a place holds it need not be counted.
        let starts = line.iter().take(5_000).filter(|b| **b & 0xC0 != 0x80).count();
        at(self.line, u32::try_from(starts + 1).unwrap_or(u32::MAX))
    }

    fn fail(&self, message: impl Into<String>) -> ScriptError {
        ScriptError::new(message, self.here())
    }

    fn peek(&self) -> Option<char> {
        self.text[self.i..].chars().next()
    }

    fn step(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.i += c.len_utf8();
        if c == '\n' {
            self.line += 1;
            self.line_start = self.i;
        }
        Some(c)
    }

    /// The tokens up to the end, or with `inside` up to the `}` that ends a template's `${`.
    fn until(&mut self, inside: bool) -> Result<Vec<Token>, ScriptError> {
        let mut out = Vec::new();
        let mut open = 0usize;
        let mut newline = false;
        loop {
            newline |= self.blanks()?;
            let at = self.here();
            let Some(c) = self.peek() else {
                if inside {
                    return Err(self.fail("a template's ${ has no }"));
                }
                out.push(Token { kind: Kind::End, at, newline: true });
                return Ok(out);
            };
            let kind = match c {
                '0'..='9' => self.number()?,
                '.' if self.text[self.i + 1..].starts_with(|c: char| c.is_ascii_digit()) => self.number()?,
                '"' | '\'' => self.quoted(c)?,
                '`' => self.template()?,
                c if c.is_alphabetic() || c == '_' || c == '$' => self.name(),
                _ => {
                    let rest = &self.text[self.i..];
                    let sign = SIGNS.iter().find(|s| {
                        // `a?.5:b` is a choice, not a chain.
                        rest.starts_with(**s)
                            && !(**s == "?." && rest[2..].starts_with(|c: char| c.is_ascii_digit()))
                    });
                    let Some(sign) = sign else {
                        return Err(self.fail(format!("{c} has no meaning here")));
                    };
                    self.i += sign.len();
                    match *sign {
                        "}" if inside && open == 0 => {
                            out.push(Token { kind: Kind::End, at, newline: true });
                            return Ok(out);
                        }
                        "{" => open += 1,
                        "}" => open = open.saturating_sub(1),
                        _ => {}
                    }
                    Kind::Sign(sign)
                }
            };
            out.push(Token { kind, at, newline });
            newline = false;
        }
    }

    /// Passes blanks and comments; whether a line ended among them.
    fn blanks(&mut self) -> Result<bool, ScriptError> {
        let mut newline = false;
        loop {
            let rest = &self.text[self.i..];
            if rest.starts_with("//") {
                while self.peek().is_some_and(|c| c != '\n') {
                    self.step();
                }
            } else if rest.starts_with("/*") {
                let start = self.here();
                self.i += 2;
                loop {
                    if self.text[self.i..].starts_with("*/") {
                        self.i += 2;
                        break;
                    }
                    match self.step() {
                        Some('\n') => newline = true,
                        Some(_) => {}
                        None => return Err(ScriptError::new("a comment /* has no */", start)),
                    }
                }
            } else {
                match self.peek() {
                    Some(c) if c.is_whitespace() || c == '\u{feff}' => {
                        newline |= c == '\n';
                        self.step();
                    }
                    _ => return Ok(newline),
                }
            }
        }
    }

    fn name(&mut self) -> Kind {
        let start = self.i;
        while self.peek().is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '$') {
            self.step();
        }
        let name = &self.text[start..self.i];
        match WORDS.iter().find(|w| **w == name) {
            Some(w) => Kind::Word(w),
            None => Kind::Name(name.to_owned()),
        }
    }

    fn number(&mut self) -> Result<Kind, ScriptError> {
        let rest = &self.text[self.i..];
        let radix = match rest.get(..2) {
            Some("0x" | "0X") => 16,
            Some("0b" | "0B") => 2,
            Some("0o" | "0O") => 8,
            _ => 10,
        };
        let digits = |text: &str, radix: u32| {
            text.find(|c: char| !c.is_digit(radix) && c != '_').unwrap_or(text.len())
        };
        let value = if radix == 10 {
            let mut n = digits(rest, 10);
            if rest[n..].starts_with('.') {
                n += 1 + digits(&rest[n + 1..], 10);
            }
            if let Some(power) = rest[n..].strip_prefix(['e', 'E']) {
                let sign = usize::from(power.starts_with(['+', '-']));
                let len = digits(&power[sign..], 10);
                if len > 0 {
                    n += 1 + sign + len;
                }
            }
            let value = rest[..n].replace('_', "").parse().map_err(|_| self.fail("that is not a number"))?;
            self.i += n;
            value
        } else {
            let n = digits(&rest[2..], radix);
            if n == 0 {
                return Err(self.fail("that is not a number"));
            }
            self.i += 2 + n;
            crate::value::whole_number(&rest[2..2 + n], radix)
        };
        if self.peek().is_some_and(|c| c.is_alphanumeric() || c == '_') {
            return Err(self.fail("a number ends before a letter"));
        }
        Ok(Kind::Number(value))
    }

    /// What a `\` in a text stands for; nothing where it joins two lines.
    fn escape(&mut self) -> Result<Option<char>, ScriptError> {
        let Some(c) = self.step() else { return Err(self.fail("a text has no end")) };
        Ok(Some(match c {
            'n' => '\n',
            't' => '\t',
            'r' => '\r',
            'b' => '\u{8}',
            'f' => '\u{c}',
            'v' => '\u{b}',
            '0' if !self.peek().is_some_and(|c| c.is_ascii_digit()) => '\0',
            '\r' => {
                if self.peek() == Some('\n') {
                    self.step();
                }
                return Ok(None);
            }
            '\n' => return Ok(None),
            'x' => self.hex(2)?,
            'u' if self.peek() == Some('{') => {
                self.step();
                let rest = &self.text[self.i..];
                let n = rest.find('}').ok_or_else(|| self.fail("\\u{ has no }"))?;
                let c = u32::from_str_radix(&rest[..n], 16).ok().and_then(char::from_u32);
                self.i += n + 1;
                c.ok_or_else(|| self.fail("that is no character"))?
            }
            'u' => self.hex(4)?,
            other => other,
        }))
    }

    fn hex(&mut self, digits: usize) -> Result<char, ScriptError> {
        let digits = self.text.get(self.i..self.i + digits);
        let code = digits.and_then(|t| u32::from_str_radix(t, 16).ok()).and_then(char::from_u32);
        let code = code.ok_or_else(|| self.fail("that is no character"))?;
        self.i += digits.map_or(0, str::len);
        Ok(code)
    }

    fn quoted(&mut self, quote: char) -> Result<Kind, ScriptError> {
        let start = self.here();
        self.step();
        let mut out = String::new();
        loop {
            match self.step() {
                Some(c) if c == quote => return Ok(Kind::Text(out)),
                Some('\\') => out.extend(self.escape()?),
                None | Some('\n') => return Err(ScriptError::new("a text has no end on its line", start)),
                Some(c) => out.push(c),
            }
        }
    }

    fn template(&mut self) -> Result<Kind, ScriptError> {
        let start = self.here();
        self.depth += 1;
        if self.depth > 50 {
            return Err(self.fail("templates stand too deep in one another"));
        }
        self.step();
        let (mut texts, mut parts) = (Vec::new(), Vec::new());
        let mut text = String::new();
        loop {
            match self.step() {
                Some('`') => {
                    self.depth -= 1;
                    texts.push(text);
                    return Ok(Kind::Template(texts, parts));
                }
                Some('\\') => text.extend(self.escape()?),
                Some('$') if self.peek() == Some('{') => {
                    self.step();
                    parts.push(self.until(true)?);
                    texts.push(std::mem::take(&mut text));
                }
                Some('\r') => {}
                Some(c) => text.push(c),
                None => return Err(ScriptError::new("a template ` has no end", start)),
            }
        }
    }
}
