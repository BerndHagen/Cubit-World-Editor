//! JSON as the game's lenient parser reads it.

use crate::Json;

/// Arrays and objects within each other Gson reads at most.
const DEEPEST: usize = 255;

/// Reads `text` as Gson's `JsonParser.parseString` does, with which the game
/// reads the texts of old signs, books and names: beside JSON it takes
/// names and words without quotes (`[Private]` is a list of one word), single
/// quotes, comments, `;` for `,`, `=` and `=>` for `:`, and a value left
/// out of a list as null. An error where Gson refuses it.
pub fn parse_lenient(text: &str) -> Result<Json, String> {
    read(text, false)
}

/// [`parse_lenient`] for a text component: a bare number or truth value in a
/// list is the word it is written as (`[5.00]` a list of `"5.00"`), as the
/// game showed it before 1.20.3. Later versions take none there. The numbers
/// of an entity's `id` stay numbers.
pub fn parse_lenient_text(text: &str) -> Result<Json, String> {
    read(text, true)
}

fn read(text: &str, words: bool) -> Result<Json, String> {
    let mut chars: Vec<char> = text.chars().collect();
    if chars.first() == Some(&'\u{feff}') {
        chars.remove(0);
    }
    let mut reader = Reader { chars, at: 0, words };
    // A line some web services put before their JSON, which Gson skips.
    if reader.token()?.is_some() {
        reader.at -= 1;
    }
    if reader.chars[reader.at..].starts_with(&[')', ']', '}', '\'', '\n']) {
        reader.at += 5;
    }
    // Nothing but space and comments is null.
    if reader.token()?.is_none() {
        return Ok(Json::Null);
    }
    reader.at -= 1;
    let value = reader.value(0, false)?;
    // Behind the value Gson is strict again, taking space but no comment;
    // behind a null it does not look.
    let rest = &reader.chars[reader.at..];
    if value != Json::Null && !rest.iter().all(|c| matches!(c, ' ' | '\n' | '\r' | '\t')) {
        return Err("more after the value".to_owned());
    }
    Ok(value)
}

struct Reader {
    chars: Vec<char>,
    at: usize,
    /// Whether a bare number in a list is a word.
    words: bool,
}

/// Whether a word without quotes goes on with this character.
fn in_word(c: char) -> bool {
    !matches!(
        c,
        '/' | '\\' | ';' | '#' | '=' | '{' | '}' | '[' | ']' | ':' | ',' | ' ' | '\t' | '\u{c}' | '\r' | '\n'
    )
}

impl Reader {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.at).copied()
    }

    /// The next character that is neither space nor in a comment, taken.
    fn token(&mut self) -> Result<Option<char>, String> {
        loop {
            let Some(c) = self.peek() else { return Ok(None) };
            self.at += 1;
            match c {
                ' ' | '\n' | '\r' | '\t' => {}
                '#' => self.skip_line(),
                '/' if self.peek() == Some('/') => self.skip_line(),
                '/' if self.peek() == Some('*') => {
                    let rest = &self.chars[self.at + 1..];
                    let end = rest.windows(2).position(|w| w == ['*', '/']).ok_or("an open comment")?;
                    self.at += end + 3;
                }
                c => return Ok(Some(c)),
            }
        }
    }

    fn skip_line(&mut self) {
        while let Some(c) = self.peek() {
            self.at += 1;
            if matches!(c, '\n' | '\r') {
                break;
            }
        }
    }

    /// A value; in a list, one left out is null.
    fn value(&mut self, depth: usize, in_list: bool) -> Result<Json, String> {
        let c = self.token()?.ok_or("the text ends early")?;
        match c {
            ']' | ';' | ',' if in_list => {
                self.at -= 1;
                Ok(Json::Null)
            }
            '"' | '\'' => self.quoted(c).map(Json::String),
            '[' | '{' if depth == DEEPEST => Err("nested too deep".to_owned()),
            '[' => self.list(depth + 1),
            '{' => self.object(depth + 1),
            c if in_word(c) => {
                self.at -= 1;
                let word = self.word();
                Ok(match word_value(&word) {
                    Json::Number(_) | Json::Bool(_) if in_list && self.words => Json::String(word),
                    value => value,
                })
            }
            c => Err(format!("{c:?} where a value should be")),
        }
    }

    fn list(&mut self, depth: usize) -> Result<Json, String> {
        let mut items = Vec::new();
        if self.token()?.ok_or("an open list")? == ']' {
            return Ok(Json::Array(items));
        }
        self.at -= 1;
        loop {
            items.push(self.value(depth, true)?);
            match self.token()? {
                Some(']') => return Ok(Json::Array(items)),
                Some(',' | ';') => {}
                _ => return Err("an open list".to_owned()),
            }
        }
    }

    fn object(&mut self, depth: usize) -> Result<Json, String> {
        let mut entries: Vec<(String, Json)> = Vec::new();
        loop {
            let name = match self.token()?.ok_or("an open object")? {
                c @ ('"' | '\'') => self.quoted(c)?,
                '}' if entries.is_empty() => return Ok(Json::Object(entries)),
                c if in_word(c) => {
                    self.at -= 1;
                    self.word()
                }
                c => return Err(format!("{c:?} where a name should be")),
            };
            match self.token()? {
                Some(':') => {}
                Some('=') => self.at += usize::from(self.peek() == Some('>')),
                _ => return Err("a name without a value".to_owned()),
            }
            let words = self.words;
            self.words = words && name != "id";
            let value = self.value(depth, false)?;
            self.words = words;
            match entries.iter_mut().find(|(n, _)| *n == name) {
                Some((_, v)) => *v = value,
                None => entries.push((name, value)),
            }
            match self.token()? {
                Some('}') => return Ok(Json::Object(entries)),
                Some(',' | ';') => {}
                _ => return Err("an open object".to_owned()),
            }
        }
    }

    fn word(&mut self) -> String {
        let from = self.at;
        while self.peek().is_some_and(in_word) {
            self.at += 1;
        }
        self.chars[from..self.at].iter().collect()
    }

    fn quoted(&mut self, quote: char) -> Result<String, String> {
        // By UTF-16 units, as an escape may be half a character.
        let mut units: Vec<u16> = Vec::new();
        loop {
            let c = self.peek().ok_or("an open string")?;
            self.at += 1;
            if c == quote {
                return Ok(String::from_utf16_lossy(&units));
            }
            let c = if c == '\\' { self.escape()? } else { Ok(c) };
            match c {
                Ok(c) => units.extend_from_slice(c.encode_utf16(&mut [0; 2])),
                Err(unit) => units.push(unit),
            }
        }
    }

    /// What follows a backslash: a character, or a UTF-16 unit by its number.
    fn escape(&mut self) -> Result<Result<char, u16>, String> {
        let c = self.peek().ok_or("an open escape")?;
        self.at += 1;
        Ok(Ok(match c {
            'u' => {
                let digits: String = self.chars.iter().skip(self.at).take(4).collect();
                if digits.len() != 4 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Err("a broken \\u escape".to_owned());
                }
                self.at += 4;
                return Ok(Err(u16::from_str_radix(&digits, 16).map_err(|e| e.to_string())?));
            }
            't' => '\t',
            'b' => '\u{8}',
            'n' => '\n',
            'r' => '\r',
            'f' => '\u{c}',
            '\n' | '\'' | '"' | '\\' | '/' => c,
            c => return Err(format!("no escape \\{c}")),
        }))
    }
}

/// A word without quotes: a keyword in any case, a number written as JSON
/// writes one, or text.
fn word_value(word: &str) -> Json {
    if word.eq_ignore_ascii_case("true") {
        return Json::Bool(true);
    }
    if word.eq_ignore_ascii_case("false") {
        return Json::Bool(false);
    }
    if word.eq_ignore_ascii_case("null") {
        return Json::Null;
    }
    match word.parse::<f64>() {
        Ok(n) if is_number(word) => Json::Number(n),
        _ => Json::String(word.to_owned()),
    }
}

/// Whether JSON's grammar takes `word` as a number: no `+` before it, no
/// zero before other digits, digits on both sides of a point.
fn is_number(word: &str) -> bool {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let word = word.strip_prefix('-').unwrap_or(word);
    let (mantissa, exponent) = match word.split_once(['e', 'E']) {
        Some((m, e)) => (m, Some(e.strip_prefix(['+', '-']).unwrap_or(e))),
        None => (word, None),
    };
    let (whole, fraction) = match mantissa.split_once('.') {
        Some((w, f)) => (w, Some(f)),
        None => (mantissa, None),
    };
    digits(whole)
        && (whole == "0" || !whole.starts_with('0'))
        && fraction.is_none_or(digits)
        && exponent.is_none_or(digits)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As Gson 2.14 reads them; tools/gate/lenient-json.mjs asks it about many more.
    #[test]
    fn reads_what_the_game_s_parser_takes() {
        let read = |s: &str| parse_lenient(s).ok().map(|j| j.to_string());
        for (text, want) in [
            ("[Private]", r#"["Private"]"#),
            ("[a,]", r#"["a",null]"#),
            ("[ 12; 'b' ]", r#"[12,"b"]"#),
            ("{text=>x,bold:TRUE}", r#"{"text":"x","bold":true}"#),
            ("[007]", r#"["007"]"#),
            ("[]", "[]"),
            ("/* only this */", "null"),
        ] {
            assert_eq!(read(text).as_deref(), Some(want), "{text}");
        }
        for refused in ["[Buy it]", "[a", "lock your chest", "[a] // b", r#""\x""#, "{a}", "[=]"] {
            assert_eq!(read(refused), None, "{refused}");
        }
    }

    #[test]
    fn a_bare_number_in_a_list_of_text_is_a_word() {
        let read = |s: &str| parse_lenient_text(s).unwrap().to_string();
        assert_eq!(read("[5.00,TRUE,x]"), r#"["5.00","TRUE","x"]"#);
        assert_eq!(
            read(r#"{"text":5,"bold":true,"extra":[1e2]}"#),
            r#"{"text":5,"bold":true,"extra":["1e2"]}"#
        );
        assert_eq!(
            read(r#"{"hoverEvent":{"contents":{"id":[1,-2,3,4]}}}"#),
            r#"{"hoverEvent":{"contents":{"id":[1,-2,3,4]}}}"#
        );
    }
}
