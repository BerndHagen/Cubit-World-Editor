//! What a script says of itself in the comments at its top:
//!
//! ```js
//! // @name Scatter lamps
//! // @about Puts lamps on the ground, each so far from the next.
//! // @setting lamp block lantern The lamp
//! // @setting apart integer 8 2..64 Blocks between lamps
//! // @setting how choice rows|random How they stand
//! ```
//!
//! A setting is its name in the script (`settings.lamp`), its kind, what it
//! is at first and its words; a number may have the least and the most it
//! takes, a choice names its choices, the first of them chosen. The app
//! makes a form of them, and the command line takes them as `name=value`.

use crate::ScriptError;

/// A script's own words, and what it asks for.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Head {
    pub name: Option<String>,
    pub about: Option<String>,
    pub settings: Vec<Setting>,
}

/// One thing a script asks for before it runs.
#[derive(Clone, Debug, PartialEq)]
pub struct Setting {
    /// Its name in the script.
    pub key: String,
    /// In words, for the form.
    pub label: String,
    pub kind: Kind,
}

/// What a setting takes, and what it is at first.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Number {
        value: f64,
        least: Option<f64>,
        most: Option<f64>,
        whole: bool,
    },
    Text(String),
    YesNo(bool),
    Choice(Vec<String>),
    /// A block state, such as `oak_log[axis=x]`.
    Block(String),
    /// Blocks with their shares, such as `3 stone, cobblestone`.
    Blocks(String),
    Biome(String),
}

impl Kind {
    /// Its name in a script's head.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Number { whole: true, .. } => "integer",
            Self::Number { .. } => "number",
            Self::Text(_) => "text",
            Self::YesNo(_) => "yesno",
            Self::Choice(_) => "choice",
            Self::Block(_) => "block",
            Self::Blocks(_) => "blocks",
            Self::Biome(_) => "biome",
        }
    }

    /// What it is at first, as a text.
    pub fn first(&self) -> String {
        match self {
            Self::Number { value, .. } => crate::value::number_text(*value),
            Self::Text(t) | Self::Block(t) | Self::Blocks(t) | Self::Biome(t) => t.clone(),
            Self::YesNo(b) => if *b { "yes" } else { "no" }.to_owned(),
            Self::Choice(all) => all.first().cloned().unwrap_or_default(),
        }
    }

    /// Why a value is none this takes; `None` for a good one.
    pub fn problem(&self, value: &str) -> Option<String> {
        match self {
            Self::Number { least, most, whole, .. } => {
                let n = crate::value::text_number(value);
                if value.trim().is_empty() || !n.is_finite() {
                    Some("a number is needed".to_owned())
                } else if *whole && n.fract() != 0.0 {
                    Some("a whole number is needed".to_owned())
                } else if let Some(least) = least.filter(|least| n < *least) {
                    Some(format!("it is at least {}", crate::value::number_text(least)))
                } else {
                    let most = most.filter(|most| n > *most)?;
                    Some(format!("it is at most {}", crate::value::number_text(most)))
                }
            }
            Self::YesNo(_) if !matches!(value, "yes" | "no") => Some("it is yes or no".to_owned()),
            Self::Choice(all) if !all.iter().any(|c| c == value) => {
                Some(format!("it is one of {}", all.join(", ")))
            }
            _ => None,
        }
    }
}

impl Head {
    /// Reads the head of a script: the `//` comments before its first statement.
    pub fn read(source: &str) -> Result<Self, ScriptError> {
        let mut head = Self::default();
        for (i, line) in source.lines().enumerate() {
            let line = line.trim().trim_start_matches('\u{feff}');
            if line.is_empty() {
                continue;
            }
            let Some(comment) = line.strip_prefix("//") else { break };
            let Some(tag) = comment.trim().strip_prefix('@') else { continue };
            let (tag, rest) = tag.split_once(char::is_whitespace).unwrap_or((tag, ""));
            let rest = rest.trim();
            let fail = |why: String| ScriptError::new(why, crate::at(u32::try_from(i + 1).unwrap_or(0), 1));
            match tag {
                "name" => head.name = Some(rest.to_owned()).filter(|r| !r.is_empty()),
                "about" => {
                    // Several lines are one text.
                    let about = head.about.get_or_insert_default();
                    if !about.is_empty() && !rest.is_empty() {
                        about.push(' ');
                    }
                    about.push_str(rest);
                }
                "setting" => {
                    let s = setting(rest).map_err(fail)?;
                    if head.settings.iter().any(|o| o.key == s.key) {
                        return Err(fail(format!("the setting {} is there twice", s.key)));
                    }
                    head.settings.push(s);
                }
                _ => {}
            }
        }
        Ok(head)
    }
}

/// `key kind first [least..most] words`; a first value with blanks stands in quotes.
fn setting(text: &str) -> Result<Setting, String> {
    let mut rest = text;
    let mut word = || -> Option<String> {
        let t = rest.trim_start();
        let (word, left) = if let Some(quoted) = t.strip_prefix('"') {
            quoted.split_once('"')?
        } else {
            t.split_once(char::is_whitespace).unwrap_or((t, ""))
        };
        rest = left;
        (!word.is_empty() || t.starts_with('"')).then(|| word.to_owned())
    };
    let key = word().ok_or("a setting has a name, a kind, a first value and its words")?;
    let good = key.starts_with(|c: char| c.is_alphabetic() || c == '_' || c == '$')
        && key.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '$');
    if !good {
        return Err(format!("{key} cannot be a setting's name: letters, digits and _ can"));
    }
    let name = word().ok_or_else(|| format!("the setting {key} has no kind"))?;
    let first = word().ok_or_else(|| format!("the setting {key} has no first value"))?;
    let kind = match name.as_str() {
        "number" | "integer" => {
            let value = crate::value::text_number(&first);
            let (mut least, mut most) = (None, None);
            let range = rest.trim_start();
            let (range, words) = range.split_once(char::is_whitespace).unwrap_or((range, ""));
            if let Some((a, b)) = range.split_once("..") {
                let bound = |t: &str| {
                    let n = crate::value::text_number(t);
                    if t.is_empty() {
                        Ok(None)
                    } else if n.is_finite() {
                        Ok(Some(n))
                    } else {
                        Err(format!("{t} is no number"))
                    }
                };
                (least, most) = (bound(a)?, bound(b)?);
                rest = words;
            }
            Kind::Number { value, least, most, whole: name == "integer" }
        }
        "text" => Kind::Text(first.clone()),
        "yesno" => Kind::YesNo(first == "yes"),
        "choice" => Kind::Choice(first.split('|').map(str::to_owned).collect()),
        "block" => Kind::Block(first.clone()),
        "blocks" => Kind::Blocks(first.clone()),
        "biome" => Kind::Biome(first.clone()),
        other => {
            return Err(format!(
                "{other} is no kind of setting: block, blocks, biome, number, integer, text, yesno and choice are"
            ));
        }
    };
    let given = if let Kind::Choice(all) = &kind { all[0].clone() } else { first };
    if let Some(problem) = kind.problem(&given) {
        return Err(format!("the setting {key} begins with {given}: {problem}"));
    }
    let label = Some(rest.trim()).filter(|l| !l.is_empty()).unwrap_or(&key).to_owned();
    Ok(Setting { key, label, kind })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_head_is_read() {
        let head = Head::read(
            "// @name Lamps\n// @about One.\n// @about Two.\n\n// @setting lamp block lantern The lamp\n\
             // @setting apart integer 8 2..64 Blocks between\n// @setting how choice rows|random\n\
             // @setting words text \"a b\" Words\nlet x = 1;\n// @name Not this",
        )
        .unwrap();
        assert_eq!((head.name.as_deref(), head.about.as_deref()), (Some("Lamps"), Some("One. Two.")));
        assert_eq!(head.settings.len(), 4);
        assert_eq!(
            head.settings[0],
            Setting { key: "lamp".into(), label: "The lamp".into(), kind: Kind::Block("lantern".into()) }
        );
        let apart = &head.settings[1].kind;
        assert_eq!((apart.problem("9"), apart.problem("1")), (None, Some("it is at least 2".into())));
        assert_eq!(apart.problem("2.5").as_deref(), Some("a whole number is needed"));
        assert_eq!((head.settings[2].label.as_str(), head.settings[2].kind.first()), ("how", "rows".into()));
        assert_eq!(head.settings[3].kind.first(), "a b");
    }

    #[test]
    fn a_wrong_head_says_where() {
        let e = Head::read("// @name x\n// @setting a colour red").unwrap_err();
        assert_eq!(e.line, 2);
        assert!(e.message.contains("no kind of setting"), "{e}");
        assert!(Head::read("// @setting n integer 5 6..9 N").unwrap_err().message.contains("at least 6"));
    }
}
